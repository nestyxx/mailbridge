//! Outil de développement : liste les derniers événements transactionnels Brevo pour un destinataire, avec la clé d'API stockée par MailBridge
//! pour un profil. N'affiche que le type d'événement, l'identifiant de message, la date et l'objet.
//!
//! Usage : cargo run -p mailbridge-core --example brevo_probe -- <chemin de la base> <nom ou identifiant du profil> <e-mail du destinataire>

#[cfg(windows)]
fn main() {
    use mailbridge_core::model::TransportConfig;
    use mailbridge_core::secrets::{KeyringSecrets, SecretStore};
    use mailbridge_core::store::Store;

    let args: Vec<String> = std::env::args().skip(1).collect();
    let [db, who, email] = args.as_slice() else {
        eprintln!("usage: brevo_probe <db path> <profile> <recipient>");
        std::process::exit(2);
    };
    let store = Store::open(std::path::Path::new(db)).expect("open database");
    let profile = store.list_profiles().unwrap().into_iter().find(|p| p.name.eq_ignore_ascii_case(who) || p.smtp_login.eq_ignore_ascii_case(who)).expect("no such profile");
    let TransportConfig::Brevo { api_secret_ref: Some(r), .. } = &profile.transport else { panic!("this profile has no Brevo API key") };
    let key = KeyringSecrets::new("MailBridge").get(r).expect("API key missing from the Credential Manager");
    println!("API key present: {} characters", key.len());
    let rt = tokio::runtime::Runtime::new().unwrap();
    rt.block_on(async {
        let http = reqwest::Client::new();
        let resp = http
            .get("https://api.brevo.com/v3/smtp/statistics/events")
            .header("api-key", &key)
            .header("accept", "application/json")
            .query(&[("email", email.as_str()), ("limit", "20"), ("sort", "desc"), ("days", "2")])
            .send()
            .await
            .expect("request");
        let status = resp.status();
        let body: serde_json::Value = resp.json().await.unwrap_or_default();
        println!("HTTP {status}");
        if !status.is_success() {
            println!("{body}");
            return;
        }
        for e in body["events"].as_array().cloned().unwrap_or_default() {
            println!("{:>12}  {}  messageId={}  subject={}", e["event"].as_str().unwrap_or(""), e["date"].as_str().unwrap_or(""), e["messageId"].as_str().unwrap_or(""), e["subject"].as_str().unwrap_or(""));
        }
    });
}

#[cfg(not(windows))]
fn main() {
    eprintln!("this tool needs the Windows Credential Manager");
}
