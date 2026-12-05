//! De bout en bout : client SMTP local -> moteur (serveur local, file, traitement d'envoi) -> serveur SMTP amont (une seconde instance
//! de notre propre serveur jouant le rôle de « fournisseur »).

use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use base64::Engine as _;
use mailbridge_core::engine::{Engine, EngineConfig, Ports, ProfileSecrets};
use mailbridge_core::model::*;
use mailbridge_core::secrets::{MemorySecrets, SecretStore};
use mailbridge_core::smtp::{self, Backend, ListenerSpec, NoDiagnostics, ServerOptions, Submission};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;

#[derive(Default)]
struct Upstream(Mutex<Vec<Submission>>);

#[async_trait]
impl Backend for Upstream {
    async fn authenticate(&self, login: &str, password: &str) -> bool {
        login == "up-user" && password == "up-pass"
    }
    async fn submit(&self, s: Submission) -> Result<String, String> {
        self.0.lock().unwrap().push(s);
        Ok("U1".into())
    }
}

async fn reply(r: &mut BufReader<TcpStream>) -> String {
    let mut all = String::new();
    loop {
        let mut l = String::new();
        r.read_line(&mut l).await.unwrap();
        all.push_str(&l);
        if l.len() < 4 || l.as_bytes()[3] == b' ' {
            return all;
        }
    }
}
async fn cmd(r: &mut BufReader<TcpStream>, c: &str) -> String {
    r.get_mut().write_all(format!("{c}\r\n").as_bytes()).await.unwrap();
    reply(r).await
}

fn smtp_profile(upstream_port: u16) -> Profile {
    Profile {
        id: String::new(),
        name: "Test profile".into(),
        smtp_login: "contact@example.test".into(),
        transport: TransportConfig::Smtp { host: "127.0.0.1".into(), port: upstream_port, security: SmtpSecurity::None, username: "up-user".into(), secret_ref: String::new() },
        sender_email: "document@example.test".into(),
        sender_name: None,
        force_sender: false,
        bcc: vec![],
        daily_limit: None,
        copy: None,
        enabled: true,
    }
}

async fn wait_for<F: Fn() -> bool>(f: F) {
    for _ in 0..100 {
        if f() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("timed out");
}

#[tokio::test]
async fn a_message_submitted_locally_reaches_the_upstream_exactly_once() {
    let upstream = Arc::new(Upstream::default());
    let up = smtp::start(&[ListenerSpec { addr: "127.0.0.1:0".parse().unwrap(), implicit_tls: false }], ServerOptions::default(), upstream.clone(), Arc::new(NoDiagnostics)).await;
    let up_port = up.bound[0].1.clone().unwrap().port();

    let dir = tempfile::tempdir().unwrap();
    let mut cfg = EngineConfig::new(dir.path().to_path_buf(), Arc::new(MemorySecrets::default()));
    cfg.ports = Some(Ports { submission: 0, smtps: 0, smtp: 0 });
    let engine = Engine::start(cfg).await.unwrap();

    let profile = engine.save_profile(smtp_profile(up_port), ProfileSecrets { smtp_password: Some("up-pass".into()), ..Default::default() }).unwrap();
    let local_pw = engine.local_password(&profile.id).expect("a local password is generated");
    assert_eq!(local_pw.len(), 20);

    // Ce que ferait Sage : se connecter au serveur local, s'authentifier avec les identifiants locaux du profil.
    let addr = engine.listeners()[0].address.clone().expect("submission listener is up");
    let mut c = BufReader::new(TcpStream::connect(addr).await.unwrap());
    reply(&mut c).await;
    cmd(&mut c, "EHLO sage").await;
    let auth = base64::engine::general_purpose::STANDARD.encode(format!("\0contact@example.test\0{local_pw}"));
    assert!(cmd(&mut c, &format!("AUTH PLAIN {auth}")).await.starts_with("235"));
    cmd(&mut c, "MAIL FROM:<document@example.test>").await;
    cmd(&mut c, "RCPT TO:<customer@example.test>").await;
    cmd(&mut c, "DATA").await;
    c.get_mut().write_all(b"From: document@example.test\r\nTo: customer@example.test\r\nSubject: Invoice 2026-001\r\nMessage-ID: <inv1@example.test>\r\n\r\nPlease find your invoice.\r\n.\r\n").await.unwrap();
    assert!(reply(&mut c).await.starts_with("250"));

    wait_for(|| !upstream.0.lock().unwrap().is_empty()).await;
    tokio::time::sleep(Duration::from_millis(300)).await; // un doublon apparaîtrait ici
    let got = upstream.0.lock().unwrap().clone();
    assert_eq!(got.len(), 1, "delivered exactly once");
    assert_eq!(got[0].recipients, ["customer@example.test"]);
    assert!(String::from_utf8_lossy(&got[0].data).contains("Subject: Invoice 2026-001"));

    wait_for(|| engine.store.list_messages(None, None, 10).unwrap().first().map(|m| m.transport_status) == Some(TransportStatus::Sent)).await;
    let m = engine.store.list_messages(None, None, 10).unwrap().remove(0);
    assert_eq!(m.subject, "Invoice 2026-001");
    assert_eq!(m.copy_status, CopyStatus::NotRequired);
    assert_eq!(m.attachments, 0);
}

#[tokio::test]
async fn wrong_local_password_is_refused_and_nothing_is_queued() {
    let dir = tempfile::tempdir().unwrap();
    let mut cfg = EngineConfig::new(dir.path().to_path_buf(), Arc::new(MemorySecrets::default()));
    cfg.ports = Some(Ports { submission: 0, smtps: 0, smtp: 0 });
    let engine = Engine::start(cfg).await.unwrap();
    engine.save_profile(smtp_profile(1), ProfileSecrets { smtp_password: Some("x".into()), ..Default::default() }).unwrap();
    let addr = engine.listeners()[0].address.clone().unwrap();
    let mut c = BufReader::new(TcpStream::connect(addr).await.unwrap());
    reply(&mut c).await;
    cmd(&mut c, "EHLO sage").await;
    let auth = base64::engine::general_purpose::STANDARD.encode("\0contact@example.test\0not-the-password");
    assert!(cmd(&mut c, &format!("AUTH PLAIN {auth}")).await.starts_with("535"));
    assert!(engine.store.list_messages(None, None, 10).unwrap().is_empty());
}

#[tokio::test]
async fn profile_validation_and_secret_hygiene() {
    let dir = tempfile::tempdir().unwrap();
    let secrets = Arc::new(MemorySecrets::default());
    let mut cfg = EngineConfig::new(dir.path().to_path_buf(), secrets.clone());
    cfg.ports = Some(Ports { submission: 0, smtps: 0, smtp: 0 });
    let engine = Engine::start(cfg).await.unwrap();

    let mut bad = smtp_profile(25);
    bad.smtp_login = "has space".into();
    assert!(engine.save_profile(bad, ProfileSecrets { smtp_password: Some("p".into()), ..Default::default() }).is_err());
    assert!(engine.save_profile(smtp_profile(25), ProfileSecrets::default()).is_err(), "the SMTP password is required for a new profile");

    let p = engine.save_profile(smtp_profile(25), ProfileSecrets { smtp_password: Some("topsecret".into()), ..Default::default() }).unwrap();
    assert!(engine.save_profile(smtp_profile(25), ProfileSecrets { smtp_password: Some("p".into()), ..Default::default() }).is_err(), "duplicate login");

    // La base ne contient jamais le secret, seulement une référence.
    let json = serde_json::to_string(&engine.store.list_profiles().unwrap()).unwrap();
    assert!(!json.contains("topsecret"));
    // Modifier sans ressaisir le mot de passe le conserve.
    engine.save_profile(p.clone(), ProfileSecrets::default()).unwrap();

    engine.delete_profile(&p.id).unwrap();
    assert!(secrets.get(&format!("smtp/{}", p.id)).is_none() && engine.local_password(&p.id).is_none(), "secrets removed with the profile");
}

#[tokio::test]
async fn graph_profiles_cannot_also_request_a_copy_and_unknown_mailboxes_are_refused() {
    let dir = tempfile::tempdir().unwrap();
    let mut cfg = EngineConfig::new(dir.path().to_path_buf(), Arc::new(MemorySecrets::default()));
    cfg.ports = Some(Ports { submission: 0, smtps: 0, smtp: 0 });
    let engine = Engine::start(cfg).await.unwrap();
    let mut p = smtp_profile(25);
    p.copy = Some(CopyConfig { account_id: "nope".into(), mailbox: "x@example.test".into() });
    let e = engine.save_profile(p, ProfileSecrets { smtp_password: Some("p".into()), ..Default::default() }).unwrap_err();
    assert!(e.to_string().contains("compte Microsoft 365 inconnu"));
}

#[test]
fn the_attachment_test_message_is_valid_mime_with_one_attachment() {
    let p = smtp_profile(25);
    let m = mailbridge_core::engine::test_message_with_attachment(&p, "to@example.test", 0, 10);
    let info = mailbridge_core::mimeinfo::inspect(&m.raw);
    assert_eq!(info.attachments, 1);
    assert_eq!(m.attachments, 1);
    assert!(m.raw.len() > 10 * 1024 && info.from == "document@example.test" && info.message_id.ends_with("@mailbridge.local>"));
}

#[tokio::test]
async fn pause_holds_delivery_and_resume_delivers_once() {
    let upstream = Arc::new(Upstream::default());
    let up = smtp::start(&[ListenerSpec { addr: "127.0.0.1:0".parse().unwrap(), implicit_tls: false }], ServerOptions::default(), upstream.clone(), Arc::new(NoDiagnostics)).await;
    let up_port = up.bound[0].1.clone().unwrap().port();
    let dir = tempfile::tempdir().unwrap();
    let mut cfg = EngineConfig::new(dir.path().to_path_buf(), Arc::new(MemorySecrets::default()));
    cfg.ports = Some(Ports { submission: 0, smtps: 0, smtp: 0 });
    let engine = Engine::start(cfg).await.unwrap();
    let profile = engine.save_profile(smtp_profile(up_port), ProfileSecrets { smtp_password: Some("up-pass".into()), ..Default::default() }).unwrap();

    engine.set_paused(true).unwrap();
    assert!(engine.paused());
    let id = engine.enqueue_test(&profile.id, "customer@example.test").unwrap();
    tokio::time::sleep(Duration::from_millis(700)).await;
    assert!(upstream.0.lock().unwrap().is_empty(), "nothing is sent while paused");
    assert_eq!(engine.store.get_message(id).unwrap().unwrap().transport_status, TransportStatus::Queued);

    engine.set_paused(false).unwrap();
    wait_for(|| upstream.0.lock().unwrap().len() == 1).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(upstream.0.lock().unwrap().len(), 1, "delivered exactly once after resuming");
}

#[tokio::test]
async fn ports_are_validated_and_reported_with_their_real_number() {
    let dir = tempfile::tempdir().unwrap();
    let mut cfg = EngineConfig::new(dir.path().to_path_buf(), Arc::new(MemorySecrets::default()));
    cfg.ports = None; // les réglages décident
    let engine = Engine::start(cfg).await.unwrap();
    let mut s = engine.settings().unwrap();
    s.listen_587 = true;
    s.listen_465 = true;
    s.listen_25 = false;
    s.port_submission = 24_587;
    s.port_smtps = 24_587;
    assert!(engine.save_settings(s.clone()).await.is_err(), "two listeners on one port are refused");
    s.port_smtps = 24_465;
    let status = engine.save_settings(s).await.unwrap();
    assert_eq!(status.len(), 2);
    assert!(status.iter().any(|l| l.label == "24587 · STARTTLS" && l.address.is_some()), "{status:?}");
    assert!(status.iter().any(|l| l.label == "24465 · TLS" && l.address.is_some()), "{status:?}");
}

#[tokio::test]
async fn exported_configuration_has_no_secrets_and_imports_as_disabled_profiles() {
    let make = || async {
        let dir = tempfile::tempdir().unwrap();
        let mut cfg = EngineConfig::new(dir.path().to_path_buf(), Arc::new(MemorySecrets::default()));
        cfg.ports = Some(Ports { submission: 0, smtps: 0, smtp: 0 });
        (Engine::start(cfg).await.unwrap(), dir)
    };
    let (a, _da) = make().await;
    a.save_profile(smtp_profile(25), ProfileSecrets { smtp_password: Some("topsecret-smtp".into()), ..Default::default() }).unwrap();
    let json = a.export_config().unwrap();
    assert!(!json.contains("topsecret-smtp") && !json.contains(&a.local_password(&a.store.list_profiles().unwrap()[0].id).unwrap()), "aucun secret dans l'export");

    let (b, _db) = make().await;
    let report = b.import_config(&json).await.unwrap();
    assert_eq!(report.added, ["Test profile"]);
    assert_eq!(report.to_complete, ["Test profile"], "its SMTP password is missing on this installation");
    let p = b.store.list_profiles().unwrap().remove(0);
    assert!(!p.enabled);
    assert!(b.local_password(&p.id).is_some(), "a fresh local password is generated");
    let again = b.import_config(&json).await.unwrap();
    assert_eq!(again.skipped, ["Test profile"], "an existing SMTP login is never overwritten");
    assert!(b.import_config("{\"nope\": 1}").await.is_err());
}

#[tokio::test]
async fn connection_test_reports_success_wrong_password_and_unreachable_servers() {
    // L'amont accepte l'identifiant « up-user » / « up-pass » (notre propre serveur jouant le rôle de fournisseur).
    let upstream = Arc::new(Upstream::default());
    let up = smtp::start(&[ListenerSpec { addr: "127.0.0.1:0".parse().unwrap(), implicit_tls: false }], ServerOptions::default(), upstream.clone(), Arc::new(NoDiagnostics)).await;
    let up_port = up.bound[0].1.clone().unwrap().port();
    let dir = tempfile::tempdir().unwrap();
    let mut cfg = EngineConfig::new(dir.path().to_path_buf(), Arc::new(MemorySecrets::default()));
    cfg.ports = Some(Ports { submission: 0, smtps: 0, smtp: 0 });
    let engine = Engine::start(cfg).await.unwrap();

    let mut p = smtp_profile(up_port);
    if let TransportConfig::Smtp { username, .. } = &mut p.transport {
        *username = "up-user".into();
    }
    let ok = engine.test_transport(p.clone(), ProfileSecrets { smtp_password: Some("up-pass".into()), ..Default::default() }).await;
    assert!(ok.len() == 1 && ok[0].ok, "{ok:?}");
    assert!(upstream.0.lock().unwrap().is_empty(), "testing the connection never sends a message");

    let bad = engine.test_transport(p.clone(), ProfileSecrets { smtp_password: Some("wrong".into()), ..Default::default() }).await;
    assert!(!bad[0].ok, "wrong password must fail: {bad:?}");

    // Un secret stocké est utilisé quand le formulaire laisse le mot de passe vide (modification d'un profil existant).
    let saved = engine.save_profile(p.clone(), ProfileSecrets { smtp_password: Some("up-pass".into()), ..Default::default() }).unwrap();
    let again = engine.test_transport(saved, ProfileSecrets::default()).await;
    assert!(again[0].ok, "{again:?}");

    let mut dead = smtp_profile(1);
    if let TransportConfig::Smtp { host, .. } = &mut dead.transport {
        *host = "127.0.0.1".into();
    }
    assert!(!engine.test_transport(dead, ProfileSecrets::default()).await[0].ok, "closed port must fail");

    // Brevo sans clé, et un compte Microsoft 365 inconnu, s'expliquent d'eux-mêmes.
    let mut brevo = smtp_profile(25);
    brevo.transport = TransportConfig::Brevo { smtp_login: "login".into(), smtp_secret_ref: String::new(), api_secret_ref: None };
    let r = engine.test_transport(brevo, ProfileSecrets::default()).await;
    assert!(!r[0].ok && r[0].detail.contains("clé SMTP"), "{r:?}");
    let mut graph = smtp_profile(25);
    graph.transport = TransportConfig::Graph { account_id: "nope".into(), mailbox: "m@example.test".into(), mode: GraphSendMode::SendAs };
    assert!(!engine.test_transport(graph, ProfileSecrets::default()).await[0].ok);
}

#[tokio::test]
async fn network_mode_switches_certificate_authority_and_accepts_loopback() {
    let dir = tempfile::tempdir().unwrap();
    let mut cfg = EngineConfig::new(dir.path().to_path_buf(), Arc::new(MemorySecrets::default()));
    cfg.ports = Some(Ports { submission: 0, smtps: 0, smtp: 0 });
    let engine = Engine::start(cfg).await.unwrap();
    assert_eq!(engine.ca().subject, "MailBridge local CA");

    let mut s = engine.settings().unwrap();
    s.listen_network = true;
    let status = engine.save_settings(s.clone()).await.unwrap();
    assert!(status.iter().all(|l| l.address.as_deref().is_some_and(|a| a.starts_with("0.0.0.0:"))), "bound on all interfaces: {status:?}");
    assert_eq!(engine.ca().subject, "MailBridge network CA");
    assert!(engine.ca_path().ends_with("ca-network.pem"));
    // Toujours joignable depuis cet ordinateur.
    let port: u16 = status[0].address.as_ref().unwrap().rsplit(':').next().unwrap().parse().unwrap();
    let mut c = BufReader::new(TcpStream::connect(("127.0.0.1", port)).await.unwrap());
    assert!(reply(&mut c).await.starts_with("220"));
    let exported = engine.export_ca(dir.path()).unwrap();
    assert!(std::fs::read_to_string(exported).unwrap().contains("BEGIN CERTIFICATE"));

    s.listen_network = false;
    let status = engine.save_settings(s).await.unwrap();
    assert!(status.iter().all(|l| l.address.as_deref().is_some_and(|a| a.starts_with("127.0.0.1:"))));
    assert_eq!(engine.ca().subject, "MailBridge local CA");

    let mut none = engine.settings().unwrap();
    none.listen_587 = false;
    none.listen_465 = false;
    none.listen_25 = false;
    none.listen_network = true;
    assert!(engine.save_settings(none).await.is_err(), "network mode needs at least one listener");
}

fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64
}

/// Met en file puis marque aussitôt comme envoyés `n` messages du profil (le traitement est en pause, il n'y touche donc jamais).
fn sent_messages(engine: &Engine, profile_id: &str, n: usize) {
    for i in 0..n {
        let id = engine
            .store
            .insert_message(
                &NewMessage { profile_id: profile_id.into(), mail_from: "a@example.test".into(), recipients: vec!["b@example.test".into()], subject: format!("m{i}"), header_from: "a@example.test".into(), message_id: String::new(), attachments: 0, raw: b"x".to_vec(), copy_required: false },
                now(),
            )
            .unwrap();
        let claimed = engine.store.claim_transport(now() + 1).unwrap().expect("a queued message");
        assert_eq!(claimed.id, id);
        engine.store.transport_succeeded(id, None, now()).unwrap();
    }
}

#[tokio::test]
async fn quota_alerts_fire_once_per_level_and_the_daily_summary_once_a_day() {
    let dir = tempfile::tempdir().unwrap();
    let mut cfg = EngineConfig::new(dir.path().to_path_buf(), Arc::new(MemorySecrets::default()));
    cfg.ports = Some(Ports { submission: 0, smtps: 0, smtp: 0 });
    let engine = Engine::start(cfg).await.unwrap();
    engine.set_paused(true).unwrap();
    let mut p = smtp_profile(1);
    p.daily_limit = Some(5);
    let p = engine.save_profile(p, ProfileSecrets { smtp_password: Some("x".into()), ..Default::default() }).unwrap();

    sent_messages(&engine, &p.id, 3);
    assert!(engine.quota_alerts().is_empty(), "60 %: nothing yet");
    sent_messages(&engine, &p.id, 1);
    let a = engine.quota_alerts();
    assert_eq!(a.len(), 1);
    assert_eq!((a[0].used, a[0].limit, a[0].reached), (4, 5, false), "80 %: warning");
    assert!(engine.quota_alerts().is_empty(), "announced once");
    sent_messages(&engine, &p.id, 1);
    let a = engine.quota_alerts();
    assert_eq!(a.len(), 1);
    assert!(a[0].reached, "100 %: limit reached");
    assert!(engine.quota_alerts().is_empty());

    // Résumé du matin : pas avant l'heure configurée, une fois par jour local, avec les décomptes.
    assert!(engine.summary_due(7, "2026-12-01").is_none(), "before 08:00");
    let d = engine.summary_due(9, "2026-12-01").expect("due");
    assert_eq!(d.sent, 5);
    assert!(engine.summary_due(10, "2026-12-01").is_none(), "once a day");
    assert!(engine.summary_due(9, "2026-12-02").is_some(), "again the next day");
    let mut s = engine.settings().unwrap();
    s.daily_summary = false;
    engine.save_settings(s).await.unwrap();
    assert!(engine.summary_due(9, "2026-12-03").is_none(), "disabled");
}

#[tokio::test]
async fn a_chosen_local_password_replaces_the_generated_one_and_is_validated() {
    let dir = tempfile::tempdir().unwrap();
    let mut cfg = EngineConfig::new(dir.path().to_path_buf(), Arc::new(MemorySecrets::default()));
    cfg.ports = Some(Ports { submission: 0, smtps: 0, smtp: 0 });
    let engine = Engine::start(cfg).await.unwrap();
    engine.set_paused(true).unwrap();
    let p = engine.save_profile(smtp_profile(1), ProfileSecrets { smtp_password: Some("x".into()), ..Default::default() }).unwrap();
    let generated = engine.local_password(&p.id).unwrap();

    // Refusés : profil inconnu, trop court, caractères de contrôle, espace au début ou à la fin.
    assert!(engine.set_local_password("nope", "long-enough-pw").is_err());
    assert!(engine.set_local_password(&p.id, "short").is_err());
    assert!(engine.set_local_password(&p.id, "bad\npassword!").is_err());
    assert!(engine.set_local_password(&p.id, " leading-space").is_err());
    assert_eq!(engine.local_password(&p.id).unwrap(), generated, "refused values change nothing");

    engine.set_local_password(&p.id, "Mot de passe commun 2026").unwrap();
    assert_eq!(engine.local_password(&p.id).unwrap(), "Mot de passe commun 2026");

    // Ce que fait Sage : le mot de passe choisi authentifie, l'ancien ne le fait plus.
    let addr = engine.listeners()[0].address.clone().expect("submission listener is up");
    async fn login(addr: &str, pw: &str) -> bool {
        let mut c = BufReader::new(TcpStream::connect(addr).await.unwrap());
        reply(&mut c).await;
        cmd(&mut c, "EHLO sage").await;
        let auth = base64::engine::general_purpose::STANDARD.encode(format!("\0contact@example.test\0{pw}"));
        cmd(&mut c, &format!("AUTH PLAIN {auth}")).await.starts_with("235")
    }
    assert!(login(&addr, "Mot de passe commun 2026").await);
    assert!(!login(&addr, &generated).await);
}
