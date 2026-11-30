//! Local certificate authority and server certificate for the SMTP listener.
//!
//! Sage may require STARTTLS/TLS and validate the certificate. The app therefore generates its own CA (constrained,
//! via name constraints, to `localhost` / `127.0.0.1`, so even if the CA key leaked it could not sign for other
//! sites) and a server certificate with SAN localhost, 127.0.0.1 and ::1. The user installs the CA in the Windows
//! certificate store; the CA private key stays in the app data folder.

use std::path::Path;
use std::sync::Arc;

use rcgen::{
    BasicConstraints, CertificateParams, CidrSubnet, DnType, ExtendedKeyUsagePurpose, GeneralSubtree, IsCa, Issuer, KeyPair, KeyUsagePurpose,
    NameConstraints, SanType,
};
use rustls_pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use tokio_rustls::rustls::ServerConfig;

#[derive(Debug, thiserror::Error)]
pub enum TlsError {
    #[error("certificate generation: {0}")]
    Rcgen(#[from] rcgen::Error),
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    #[error("tls config: {0}")]
    Rustls(#[from] tokio_rustls::rustls::Error),
}

pub struct TlsMaterial {
    pub server_config: Arc<ServerConfig>,
    /// PEM of the CA certificate (what the user installs in the Windows store).
    pub ca_pem: String,
    /// Where the CA certificate file lives.
    pub ca_path: std::path::PathBuf,
    /// DER of the server certificate currently served (for checks and diagnostics).
    pub leaf_der: Vec<u8>,
}

fn ca_params() -> Result<CertificateParams, TlsError> {
    let mut p = CertificateParams::new(Vec::<String>::new())?;
    p.distinguished_name.push(DnType::CommonName, "MailBridge local CA");
    p.distinguished_name.push(DnType::OrganizationName, "MailBridge");
    p.is_ca = IsCa::Ca(BasicConstraints::Constrained(0));
    p.key_usages = vec![KeyUsagePurpose::KeyCertSign, KeyUsagePurpose::CrlSign];
    p.name_constraints = Some(NameConstraints {
        permitted_subtrees: vec![
            GeneralSubtree::DnsName("localhost".into()),
            GeneralSubtree::IpAddress(CidrSubnet::from_v4_prefix([127, 0, 0, 1], 32)),
            GeneralSubtree::IpAddress(CidrSubnet::from_v6_prefix([0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1], 128)),
        ],
        excluded_subtrees: vec![],
    });
    // 10 years.
    p.not_before = rcgen::date_time_ymd(2024, 1, 1);
    p.not_after = rcgen::date_time_ymd(2044, 1, 1);
    Ok(p)
}

/// Loads the CA from `dir` (creating it on first run) and issues a fresh server certificate signed by it.
pub fn load_or_create(dir: &Path) -> Result<TlsMaterial, TlsError> {
    std::fs::create_dir_all(dir)?;
    let ca_cert_path = dir.join("ca.pem");
    let ca_key_path = dir.join("ca.key.pem");

    let (ca_pem, ca_key) = if ca_cert_path.exists() && ca_key_path.exists() {
        (std::fs::read_to_string(&ca_cert_path)?, KeyPair::from_pem(&std::fs::read_to_string(&ca_key_path)?)?)
    } else {
        let key = KeyPair::generate()?;
        let cert = ca_params()?.self_signed(&key)?;
        std::fs::write(&ca_key_path, key.serialize_pem())?;
        std::fs::write(&ca_cert_path, cert.pem())?;
        (cert.pem(), key)
    };
    let issuer = Issuer::from_ca_cert_pem(&ca_pem, ca_key)?;

    let mut leaf = CertificateParams::new(vec!["localhost".to_string()])?;
    leaf.subject_alt_names.push(SanType::IpAddress("127.0.0.1".parse().expect("literal ip")));
    leaf.subject_alt_names.push(SanType::IpAddress("::1".parse().expect("literal ip")));
    leaf.distinguished_name.push(DnType::CommonName, "localhost");
    // Strict validators (OpenSSL strict mode, Python 3.13+) refuse a non-self-signed certificate without it.
    leaf.use_authority_key_identifier_extension = true;
    leaf.key_usages = vec![KeyUsagePurpose::DigitalSignature, KeyUsagePurpose::KeyEncipherment];
    leaf.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
    leaf.not_before = rcgen::date_time_ymd(2024, 1, 1);
    leaf.not_after = rcgen::date_time_ymd(2036, 1, 1);
    let leaf_key = KeyPair::generate()?;
    let leaf_cert = leaf.signed_by(&leaf_key, &issuer)?;

    let leaf_der = leaf_cert.der().to_vec();
    let chain = vec![CertificateDer::from(leaf_der.clone())];
    let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(leaf_key.serialize_der()));
    let provider = Arc::new(tokio_rustls::rustls::crypto::ring::default_provider());
    let server_config = ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()?
        .with_no_client_auth()
        .with_single_cert(chain, key)?;

    Ok(TlsMaterial { server_config: Arc::new(server_config), ca_pem, ca_path: ca_cert_path, leaf_der })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ca_is_created_once_and_reused() {
        let dir = tempfile::tempdir().unwrap();
        let a = load_or_create(dir.path()).unwrap();
        let b = load_or_create(dir.path()).unwrap();
        assert_eq!(a.ca_pem, b.ca_pem, "the CA must be stable across runs");
        assert!(a.ca_pem.contains("BEGIN CERTIFICATE"));
    }

    fn has_oid(der: &[u8], oid: &[u8]) -> bool {
        der.windows(oid.len()).any(|w| w == oid)
    }

    #[test]
    fn the_server_certificate_carries_the_extensions_strict_clients_require() {
        let dir = tempfile::tempdir().unwrap();
        let m = load_or_create(dir.path()).unwrap();
        assert!(has_oid(&m.leaf_der, &[0x55, 0x1d, 0x23]), "Authority Key Identifier (2.5.29.35)");
        assert!(has_oid(&m.leaf_der, &[0x55, 0x1d, 0x11]), "Subject Alternative Name (2.5.29.17)");
        assert!(has_oid(&m.leaf_der, &[0x55, 0x1d, 0x25]), "Extended Key Usage (2.5.29.37)");
    }
}
