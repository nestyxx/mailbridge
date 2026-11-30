//! Local certificate authority and server certificate for the SMTP listeners.
//!
//! The software that sends through MailBridge may require STARTTLS/TLS and validate the certificate. The app therefore
//! generates its own CA, restricted by **name constraints** so that even if its key leaked it could not sign for other
//! sites:
//!
//! * the *local* CA (default) only allows `localhost`, `127.0.0.1` and `::1`;
//! * the *network* CA (used when the server also listens on the local network) additionally allows this computer's name
//!   and the private address ranges (10/8, 172.16/12, 192.168/16): never a public address.
//!
//! The user installs the CA in the Windows certificate store (or on the other computers for the network CA); the CA
//! private key stays in the app data folder.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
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

pub const LOCAL_CA_SUBJECT: &str = "MailBridge local CA";
pub const NETWORK_CA_SUBJECT: &str = "MailBridge network CA";

pub struct TlsMaterial {
    pub server_config: Arc<ServerConfig>,
    /// PEM of the CA certificate (what the user installs in the Windows store).
    pub ca_pem: String,
    /// Where the CA certificate file lives.
    pub ca_path: std::path::PathBuf,
    /// Common name of the CA (to find it in the Windows store).
    pub ca_subject: String,
    /// DER of the server certificate currently served (for checks and diagnostics).
    pub leaf_der: Vec<u8>,
}

/// This computer's name and its main private IPv4 address (the one used to reach the local network), if any.
pub fn lan_identity() -> (Option<String>, Vec<IpAddr>) {
    let name = std::env::var("COMPUTERNAME").or_else(|_| std::env::var("HOSTNAME")).ok().map(|n| n.trim().to_ascii_lowercase()).filter(|n| !n.is_empty() && n.is_ascii());
    // Connecting a UDP socket sends nothing: it only asks the OS which local address would be used.
    let ip = std::net::UdpSocket::bind("0.0.0.0:0").ok().and_then(|s| s.connect("192.0.2.1:9").ok().map(|_| s)).and_then(|s| s.local_addr().ok()).map(|a| a.ip()).filter(|ip| ip.is_ipv4() && !ip.is_loopback());
    (name, ip.into_iter().collect())
}

struct Kind {
    stem: &'static str,
    subject: &'static str,
    dns: Vec<String>,
    ips: Vec<IpAddr>,
    /// Subtrees the CA allows (in addition to the names of the certificate it issues).
    ranges: Vec<GeneralSubtree>,
}

fn loopback_subtrees() -> Vec<GeneralSubtree> {
    vec![
        GeneralSubtree::DnsName("localhost".into()),
        GeneralSubtree::IpAddress(CidrSubnet::from_v4_prefix([127, 0, 0, 1], 32)),
        GeneralSubtree::IpAddress(CidrSubnet::from_v6_prefix([0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1], 128)),
    ]
}

fn ca_params(kind: &Kind) -> Result<CertificateParams, TlsError> {
    let mut p = CertificateParams::new(Vec::<String>::new())?;
    p.distinguished_name.push(DnType::CommonName, kind.subject);
    p.distinguished_name.push(DnType::OrganizationName, "MailBridge");
    p.is_ca = IsCa::Ca(BasicConstraints::Constrained(0));
    p.key_usages = vec![KeyUsagePurpose::KeyCertSign, KeyUsagePurpose::CrlSign];
    p.name_constraints = Some(NameConstraints { permitted_subtrees: kind.ranges.clone(), excluded_subtrees: vec![] });
    // 10 years.
    p.not_before = rcgen::date_time_ymd(2024, 1, 1);
    p.not_after = rcgen::date_time_ymd(2044, 1, 1);
    Ok(p)
}

fn load_or_create_kind(dir: &Path, kind: Kind) -> Result<TlsMaterial, TlsError> {
    std::fs::create_dir_all(dir)?;
    let ca_cert_path = dir.join(format!("{}.pem", kind.stem));
    let ca_key_path = dir.join(format!("{}.key.pem", kind.stem));

    let (ca_pem, ca_key) = if ca_cert_path.exists() && ca_key_path.exists() {
        (std::fs::read_to_string(&ca_cert_path)?, KeyPair::from_pem(&std::fs::read_to_string(&ca_key_path)?)?)
    } else {
        let key = KeyPair::generate()?;
        let cert = ca_params(&kind)?.self_signed(&key)?;
        std::fs::write(&ca_key_path, key.serialize_pem())?;
        std::fs::write(&ca_cert_path, cert.pem())?;
        (cert.pem(), key)
    };
    let issuer = Issuer::from_ca_cert_pem(&ca_pem, ca_key)?;

    let mut leaf = CertificateParams::new(kind.dns.clone())?;
    for ip in &kind.ips {
        leaf.subject_alt_names.push(SanType::IpAddress(*ip));
    }
    leaf.distinguished_name.push(DnType::CommonName, kind.dns.first().map(String::as_str).unwrap_or("localhost"));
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

    Ok(TlsMaterial { server_config: Arc::new(server_config), ca_pem, ca_path: ca_cert_path, ca_subject: kind.subject.to_string(), leaf_der })
}

/// Loads the local CA from `dir` (creating it on first run) and issues a fresh server certificate signed by it.
pub fn load_or_create(dir: &Path) -> Result<TlsMaterial, TlsError> {
    load_or_create_kind(
        dir,
        Kind {
            stem: "ca",
            subject: LOCAL_CA_SUBJECT,
            dns: vec!["localhost".into()],
            ips: vec![IpAddr::V4(Ipv4Addr::LOCALHOST), IpAddr::V6(Ipv6Addr::LOCALHOST)],
            ranges: loopback_subtrees(),
        },
    )
}

/// Same for the network CA, used when the server listens on the local network: the certificate also names this computer
/// and its private address, and the CA allows this computer's name and the private ranges only.
pub fn load_or_create_network(dir: &Path) -> Result<TlsMaterial, TlsError> {
    let (name, ips) = lan_identity();
    let mut dns = vec!["localhost".to_string()];
    let mut ranges = loopback_subtrees();
    if let Some(n) = &name {
        dns.push(n.clone());
        ranges.push(GeneralSubtree::DnsName(n.clone()));
    }
    ranges.push(GeneralSubtree::IpAddress(CidrSubnet::from_v4_prefix([10, 0, 0, 0], 8)));
    ranges.push(GeneralSubtree::IpAddress(CidrSubnet::from_v4_prefix([172, 16, 0, 0], 12)));
    ranges.push(GeneralSubtree::IpAddress(CidrSubnet::from_v4_prefix([192, 168, 0, 0], 16)));
    let mut all_ips = vec![IpAddr::V4(Ipv4Addr::LOCALHOST), IpAddr::V6(Ipv6Addr::LOCALHOST)];
    all_ips.extend(ips.into_iter().filter(|ip| matches!(ip, IpAddr::V4(v4) if v4.is_private())));
    load_or_create_kind(dir, Kind { stem: "ca-network", subject: NETWORK_CA_SUBJECT, dns, ips: all_ips, ranges })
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

    #[test]
    fn the_network_ca_is_separate_and_names_this_computer() {
        let dir = tempfile::tempdir().unwrap();
        let local = load_or_create(dir.path()).unwrap();
        let net = load_or_create_network(dir.path()).unwrap();
        assert_ne!(local.ca_pem, net.ca_pem, "two distinct authorities");
        assert_eq!(net.ca_subject, NETWORK_CA_SUBJECT);
        assert!(net.ca_path.ends_with("ca-network.pem"));
        if let (Some(name), _) = lan_identity() {
            assert!(net.leaf_der.windows(name.len()).any(|w| w == name.as_bytes()), "the certificate names {name}");
        }
        assert_eq!(load_or_create_network(dir.path()).unwrap().ca_pem, net.ca_pem, "stable across runs");
    }
}
