//! Tests de bout en bout du serveur SMTP local sur de vraies sockets de la boucle locale (clair, STARTTLS et TLS implicite).

use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use base64::Engine;
use mailbridge_core::smtp::{self, Backend, Diagnostics, ListenerSpec, ServerOptions, Submission};
use mailbridge_core::tls;
use rustls_pki_types::{pem::PemObject, CertificateDer, ServerName};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;
use tokio_rustls::rustls::{ClientConfig, RootCertStore};
use tokio_rustls::TlsConnector;

#[derive(Default)]
struct TestBackend {
    submissions: Mutex<Vec<Submission>>,
    /// Limite du fournisseur pour le profil de test, en octets (None = illimité).
    limit: Mutex<Option<usize>>,
}

#[async_trait]
impl Backend for TestBackend {
    async fn authenticate(&self, login: &str, password: &str) -> bool {
        login == "contact@example.test" && password == "s3cret-local-pw"
    }
    async fn submit(&self, s: Submission) -> Result<String, String> {
        self.submissions.lock().unwrap().push(s);
        Ok("Q1".into())
    }
    async fn size_limit(&self, _login: &str) -> Option<(usize, String)> {
        self.limit.lock().unwrap().map(|n| (n, "Brevo".to_string()))
    }
}

#[derive(Default)]
struct Log(Mutex<Vec<String>>);
impl Diagnostics for Log {
    fn event(&self, line: &str) {
        self.0.lock().unwrap().push(line.to_string());
    }
}

struct Fixture {
    backend: Arc<TestBackend>,
    log: Arc<Log>,
    plain: SocketAddr,
    implicit: SocketAddr,
    ca_pem: String,
    _server: smtp::ServerHandle,
    _dir: tempfile::TempDir,
}

async fn fixture(max_size: usize) -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let material = tls::load_or_create(dir.path()).unwrap();
    let backend = Arc::new(TestBackend::default());
    let log = Arc::new(Log::default());
    let opts = ServerOptions { max_size, tls: Some(material.server_config.clone()), ..Default::default() };
    let specs = [
        ListenerSpec { addr: "127.0.0.1:0".parse().unwrap(), implicit_tls: false },
        ListenerSpec { addr: "127.0.0.1:0".parse().unwrap(), implicit_tls: true },
    ];
    let handle = smtp::start(&specs, opts, backend.clone(), log.clone()).await;
    let plain = handle.bound[0].1.clone().unwrap();
    let implicit = handle.bound[1].1.clone().unwrap();
    Fixture { backend, log, plain, implicit, ca_pem: material.ca_pem, _server: handle, _dir: dir }
}

fn tls_connector(ca_pem: &str) -> TlsConnector {
    let mut roots = RootCertStore::empty();
    roots.add(CertificateDer::from_pem_slice(ca_pem.as_bytes()).unwrap()).unwrap();
    let provider = Arc::new(tokio_rustls::rustls::crypto::ring::default_provider());
    let cfg = ClientConfig::builder_with_provider(provider).with_safe_default_protocol_versions().unwrap().with_root_certificates(roots).with_no_client_auth();
    TlsConnector::from(Arc::new(cfg))
}

struct Client<S> {
    r: BufReader<S>,
}

impl<S: AsyncRead + AsyncWrite + Unpin> Client<S> {
    fn new(s: S) -> Self {
        Self { r: BufReader::new(s) }
    }
    /// Lit une réponse (éventuellement multiligne) et la renvoie assemblée.
    async fn reply(&mut self) -> String {
        let mut all = String::new();
        loop {
            let mut line = String::new();
            self.r.read_line(&mut line).await.unwrap();
            all.push_str(&line);
            if line.len() < 4 || line.as_bytes()[3] == b' ' {
                return all;
            }
        }
    }
    async fn send(&mut self, text: &str) -> String {
        self.r.get_mut().write_all(format!("{text}\r\n").as_bytes()).await.unwrap();
        self.reply().await
    }
    async fn raw(&mut self, bytes: &[u8]) {
        self.r.get_mut().write_all(bytes).await.unwrap();
    }
}

fn plain_auth() -> String {
    format!("AUTH PLAIN {}", base64::engine::general_purpose::STANDARD.encode("\0contact@example.test\0s3cret-local-pw"))
}

async fn submit_message<S: AsyncRead + AsyncWrite + Unpin>(c: &mut Client<S>) {
    assert!(c.send(&plain_auth()).await.starts_with("235"));
    assert!(c.send("MAIL FROM:<document@example.test> SIZE=100").await.starts_with("250"));
    assert!(c.send("RCPT TO:<a@example.test>").await.starts_with("250"));
    assert!(c.send("RCPT TO:<b@example.test>").await.starts_with("250"));
    assert!(c.send("DATA").await.starts_with("354"));
    c.raw(b"Subject: Test\r\n\r\nline one\r\n..dot-stuffed line\r\nlast line\r\n.\r\n").await;
    let r = c.reply().await;
    assert!(r.starts_with("250") && r.contains("Q1"), "got {r}");
}

#[tokio::test]
async fn plain_submission_on_loopback_with_dot_unstuffing() {
    let f = fixture(1_000_000).await;
    let mut c = Client::new(TcpStream::connect(f.plain).await.unwrap());
    assert!(c.reply().await.starts_with("220"));
    let ehlo = c.send("EHLO sage.test").await;
    assert!(ehlo.contains("STARTTLS") && ehlo.contains("AUTH PLAIN LOGIN") && ehlo.contains("SIZE 1000000"), "got {ehlo}");
    submit_message(&mut c).await;
    assert!(c.send("QUIT").await.starts_with("221"));

    let subs = f.backend.submissions.lock().unwrap();
    assert_eq!(subs.len(), 1);
    assert_eq!(subs[0].login, "contact@example.test");
    assert_eq!(subs[0].mail_from, "document@example.test");
    assert_eq!(subs[0].recipients, ["a@example.test", "b@example.test"]);
    assert_eq!(subs[0].data, b"Subject: Test\r\n\r\nline one\r\n.dot-stuffed line\r\nlast line\r\n");
}

#[tokio::test]
async fn auth_is_mandatory_and_bad_password_is_refused() {
    let f = fixture(1_000_000).await;
    let mut c = Client::new(TcpStream::connect(f.plain).await.unwrap());
    c.reply().await;
    c.send("EHLO x").await;
    assert!(c.send("MAIL FROM:<a@example.test>").await.starts_with("530"), "no mail without authentication");
    let bad = base64::engine::general_purpose::STANDARD.encode("\0contact@example.test\0wrong");
    assert!(c.send(&format!("AUTH PLAIN {bad}")).await.starts_with("535"));
    assert!(c.send("MAIL FROM:<a@example.test>").await.starts_with("530"));
    assert!(f.backend.submissions.lock().unwrap().is_empty());
}

#[tokio::test]
async fn auth_login_mechanism_works() {
    let f = fixture(1_000_000).await;
    let b = |s: &str| base64::engine::general_purpose::STANDARD.encode(s);
    let mut c = Client::new(TcpStream::connect(f.plain).await.unwrap());
    c.reply().await;
    c.send("EHLO x").await;
    assert!(c.send("AUTH LOGIN").await.starts_with("334 VXNlcm5hbWU6"));
    assert!(c.send(&b("contact@example.test")).await.starts_with("334 UGFzc3dvcmQ6"));
    assert!(c.send(&b("s3cret-local-pw")).await.starts_with("235"));
}

#[tokio::test]
async fn starttls_then_submission() {
    let f = fixture(1_000_000).await;
    let mut c = Client::new(TcpStream::connect(f.plain).await.unwrap());
    c.reply().await;
    c.send("EHLO x").await;
    assert!(c.send("STARTTLS").await.starts_with("220"));
    let tcp = c.r.into_inner();
    let tls = tls_connector(&f.ca_pem).connect(ServerName::try_from("localhost").unwrap(), tcp).await.expect("handshake with the generated CA");
    let mut c = Client::new(tls);
    let ehlo = c.send("EHLO x").await;
    assert!(!ehlo.contains("STARTTLS"), "STARTTLS ne doit pas être proposé deux fois");
    submit_message(&mut c).await;
    assert_eq!(f.backend.submissions.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn implicit_tls_submission() {
    let f = fixture(1_000_000).await;
    let tcp = TcpStream::connect(f.implicit).await.unwrap();
    let tls = tls_connector(&f.ca_pem).connect(ServerName::try_from("localhost").unwrap(), tcp).await.expect("handshake");
    let mut c = Client::new(tls);
    assert!(c.reply().await.starts_with("220"));
    c.send("EHLO x").await;
    submit_message(&mut c).await;
    assert_eq!(f.backend.submissions.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn oversize_message_is_refused_and_session_stays_usable() {
    let f = fixture(64).await;
    let mut c = Client::new(TcpStream::connect(f.plain).await.unwrap());
    c.reply().await;
    c.send("EHLO x").await;
    c.send(&plain_auth()).await;
    assert!(c.send("MAIL FROM:<a@example.test> SIZE=10000").await.starts_with("552"), "declared size is refused up front");
    assert!(c.send("MAIL FROM:<a@example.test>").await.starts_with("250"));
    c.send("RCPT TO:<b@example.test>").await;
    c.send("DATA").await;
    c.raw(&[b"X".repeat(200), b"\r\n.\r\n".to_vec()].concat()).await;
    assert!(c.reply().await.starts_with("552"));
    assert!(c.send("NOOP").await.starts_with("250"), "protocol must stay in sync after the refusal");
    assert!(f.backend.submissions.lock().unwrap().is_empty());
}

#[tokio::test]
async fn diagnostics_never_contain_passwords_or_content() {
    let f = fixture(1_000_000).await;
    let mut c = Client::new(TcpStream::connect(f.plain).await.unwrap());
    c.reply().await;
    c.send("EHLO sage.test").await;
    submit_message(&mut c).await;
    let log = f.log.0.lock().unwrap().join("\n");
    assert!(log.contains("EHLO") && log.contains("AUTH PLAIN") && log.contains("MAIL FROM") && log.contains("size=100"), "le dialogue est journalisé :\n{log}");
    for secret in ["s3cret-local-pw", "line one", "dot-stuffed", "Subject: Test"] {
        assert!(!log.contains(secret), "diagnostics leaked {secret:?}:\n{log}");
    }
    assert!(!log.contains("document@"), "les adresses sont réduites à leur domaine");
}

#[tokio::test]
async fn a_port_in_use_is_reported_without_stopping_other_listeners() {
    let f = fixture(1_000).await;
    let specs = [
        ListenerSpec { addr: f.plain, implicit_tls: false }, // déjà pris par le montage de test
        ListenerSpec { addr: "127.0.0.1:0".parse().unwrap(), implicit_tls: false },
    ];
    let h = smtp::start(&specs, ServerOptions::default(), f.backend.clone(), f.log.clone()).await;
    assert!(h.bound[0].1.is_err());
    assert!(h.bound[1].1.is_ok());
}

#[tokio::test]
async fn a_message_above_the_provider_limit_is_refused_at_once_with_a_clear_552() {
    let f = fixture(50_000_000).await;
    *f.backend.limit.lock().unwrap() = Some(20 * 1024 * 1024);
    let mut c = Client::new(TcpStream::connect(f.plain).await.unwrap());
    c.reply().await;
    c.send("EHLO sage.test").await;
    assert!(c.send(&plain_auth()).await.starts_with("235"));
    // Taille déclarée (Sage l'annonce) : refusé avant l'envoi de toute donnée.
    let r = c.send("MAIL FROM:<document@example.test> SIZE=30000000").await;
    assert!(r.starts_with("552") && r.contains("Brevo") && r.contains("20 Mo"), "got {r}");
    // Sous la limite : accepté.
    assert!(c.send("MAIL FROM:<document@example.test> SIZE=1000").await.starts_with("250"));
    assert!(f.backend.submissions.lock().unwrap().is_empty());
}

#[tokio::test]
async fn data_above_the_provider_limit_is_refused_even_without_a_declared_size() {
    let f = fixture(50_000_000).await;
    *f.backend.limit.lock().unwrap() = Some(1000);
    let mut c = Client::new(TcpStream::connect(f.plain).await.unwrap());
    c.reply().await;
    c.send("EHLO sage.test").await;
    assert!(c.send(&plain_auth()).await.starts_with("235"));
    assert!(c.send("MAIL FROM:<document@example.test>").await.starts_with("250"));
    assert!(c.send("RCPT TO:<a@example.test>").await.starts_with("250"));
    assert!(c.send("DATA").await.starts_with("354"));
    let body = format!("Subject: big

{}
.
", "x".repeat(2000));
    c.raw(body.as_bytes()).await;
    let r = c.reply().await;
    assert!(r.starts_with("552") && r.contains("Brevo"), "got {r}");
    assert!(f.backend.submissions.lock().unwrap().is_empty());
}
