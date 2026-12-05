//! Outil de développement : met en file un message de test pour un profil d'une base MailBridge existante, puis attend et affiche
//! le résultat. L'application en cours d'exécution (ou tout processus faisant tourner le traitement d'envoi) le distribue avec les vrais identifiants.
//!
//! Usage : cargo run -p mailbridge-core --example queue_test -- <chemin de la base> <nom du profil ou identifiant SMTP> <destinataire>

use std::time::{Duration, Instant};

use mailbridge_core::engine::{test_message, test_message_with_attachment};
use mailbridge_core::model::{CopyStatus, TransportStatus};
use mailbridge_core::store::Store;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (db, who, to, kb) = match args.as_slice() {
        [a, b, c] => (a, b, c, 0usize),
        [a, b, c, k] => (a, b, c, k.parse().expect("attachment size in KB")),
        _ => {
            eprintln!("usage: queue_test <db path> <profile name or login> <recipient> [attachment KB]");
            std::process::exit(2);
        }
    };
    let store = Store::open(std::path::Path::new(db)).expect("open database");
    let profile = store
        .list_profiles()
        .expect("profiles")
        .into_iter()
        .find(|p| p.name.eq_ignore_ascii_case(who) || p.smtp_login.eq_ignore_ascii_case(who))
        .expect("no such profile");
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64;
    let message = if kb > 0 { test_message_with_attachment(&profile, to, now, kb) } else { test_message(&profile, to, now) };
    let id = store.insert_message(&message, now).expect("enqueue");
    println!("queued message {id} for profile {:?} ({}), waiting for the app to deliver it...", profile.name, profile.transport.kind());
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(120) {
        std::thread::sleep(Duration::from_secs(2));
        let m = store.get_message(id).unwrap().unwrap();
        let transport_done = matches!(m.transport_status, TransportStatus::Sent | TransportStatus::Failed);
        let copy_done = matches!(m.copy_status, CopyStatus::NotRequired | CopyStatus::Done | CopyStatus::Failed) || m.transport_status == TransportStatus::Failed;
        if transport_done && copy_done {
            println!("transport: {:?} attempts={} error={:?} provider_id={:?}", m.transport_status, m.transport_attempts, m.transport_error, m.provider_message_id);
            println!("copy:      {:?} attempts={} error={:?}", m.copy_status, m.copy_attempts, m.copy_error);
            return;
        }
    }
    let m = store.get_message(id).unwrap().unwrap();
    println!("timeout. transport={:?} ({:?}) copy={:?} ({:?}) -- is the app running?", m.transport_status, m.transport_error, m.copy_status, m.copy_error);
}
