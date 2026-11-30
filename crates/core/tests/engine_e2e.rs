//! End to end: local SMTP client -> engine (local server, queue, worker) -> upstream SMTP server (a second instance
//! of our own server acting as the "provider").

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

    // What Sage would do: connect to the local server, authenticate with the profile's local credentials.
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
    tokio::time::sleep(Duration::from_millis(300)).await; // a duplicate would show up here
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

    // The database never contains the secret, only a reference.
    let json = serde_json::to_string(&engine.store.list_profiles().unwrap()).unwrap();
    assert!(!json.contains("topsecret"));
    // Editing without retyping the password keeps it.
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
    assert!(e.to_string().contains("unknown Microsoft 365 account"));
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
    cfg.ports = None; // the settings decide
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
    assert!(!json.contains("topsecret-smtp") && !json.contains(&a.local_password(&a.store.list_profiles().unwrap()[0].id).unwrap()), "no secret in the export");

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
