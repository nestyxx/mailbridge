//! Autorité de certification locale et certificat serveur des écouteurs SMTP.
//!
//! Le logiciel qui envoie par MailBridge peut exiger STARTTLS/TLS et vérifier le certificat. L'application génère donc sa propre
//! autorité, restreinte par des **contraintes de nom** pour que, même si sa clé fuitait, elle ne puisse signer pour aucun autre
//! site :
//!
//! * l'autorité *locale* (par défaut) n'autorise que `localhost`, `127.0.0.1` et `::1` ;
//! * l'autorité *réseau* (utilisée quand le serveur écoute aussi sur le réseau local) autorise en plus le nom de cet ordinateur
//!   et les plages d'adresses privées (10/8, 172.16/12, 192.168/16) : jamais une adresse publique.
//!
//! L'utilisateur installe l'autorité dans le magasin de certificats de Windows (ou sur les autres ordinateurs pour l'autorité réseau) ; la
//! clé privée de l'autorité reste dans le dossier de données de l'application.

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
    #[error("génération du certificat : {0}")]
    Rcgen(#[from] rcgen::Error),
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    #[error("configuration TLS : {0}")]
    Rustls(#[from] tokio_rustls::rustls::Error),
}

pub const LOCAL_CA_SUBJECT: &str = "MailBridge local CA";
pub const NETWORK_CA_SUBJECT: &str = "MailBridge network CA";

pub struct TlsMaterial {
    pub server_config: Arc<ServerConfig>,
    /// PEM du certificat de l'autorité (ce que l'utilisateur installe dans le magasin Windows).
    pub ca_pem: String,
    /// Où se trouve le fichier du certificat de l'autorité.
    pub ca_path: std::path::PathBuf,
    /// Nom courant de l'autorité (pour la retrouver dans le magasin Windows).
    pub ca_subject: String,
    /// DER du certificat serveur actuellement présenté (pour les vérifications et les diagnostics).
    pub leaf_der: Vec<u8>,
}

/// Le nom de cet ordinateur et sa principale adresse IPv4 privée (celle qui sert à joindre le réseau local), s'il y en a une.
pub fn lan_identity() -> (Option<String>, Vec<IpAddr>) {
    let name = std::env::var("COMPUTERNAME").or_else(|_| std::env::var("HOSTNAME")).ok().map(|n| n.trim().to_ascii_lowercase()).filter(|n| !n.is_empty() && n.is_ascii());
    // Connecter une socket UDP n'envoie rien : cela demande seulement au système quelle adresse locale serait utilisée.
    let ip = std::net::UdpSocket::bind("0.0.0.0:0").ok().and_then(|s| s.connect("192.0.2.1:9").ok().map(|_| s)).and_then(|s| s.local_addr().ok()).map(|a| a.ip()).filter(|ip| ip.is_ipv4() && !ip.is_loopback());
    (name, ip.into_iter().collect())
}

struct Kind {
    stem: &'static str,
    subject: &'static str,
    dns: Vec<String>,
    ips: Vec<IpAddr>,
    /// Sous-arbres que l'autorité autorise (en plus des noms du certificat qu'elle émet).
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
    // 10 ans.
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
    // Les validateurs stricts (mode strict d'OpenSSL, Python 3.13+) refusent sans lui un certificat qui n'est pas auto-signé.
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

/// Charge l'autorité locale depuis `dir` (en la créant au premier lancement) et émet un nouveau certificat serveur signé par elle.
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

/// Pareil pour l'autorité réseau, utilisée quand le serveur écoute sur le réseau local : le certificat nomme aussi cet ordinateur
/// et son adresse privée, et l'autorité n'autorise que le nom de cet ordinateur et les plages privées.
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
