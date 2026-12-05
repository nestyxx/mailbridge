//! Événements de distribution de Brevo : facultatifs, utilisés seulement pour afficher un statut dans l'historique.
//! L'envoi lui-même passe par SMTP (`smtp_out::SmtpOut::brevo`).

use serde::Deserialize;

pub const API_BASE: &str = "https://api.brevo.com/v3";

#[derive(Deserialize)]
struct Events {
    #[serde(default)]
    events: Vec<Event>,
}

#[derive(Deserialize)]
struct Event {
    event: String,
}

/// Priorité d'un événement : le statut le plus avancé ou le plus significatif l'emporte.
fn rank(event: &str) -> u8 {
    match event {
        "requests" => 1,
        "deferred" => 2,
        "softBounces" => 3,
        "delivered" => 4,
        "opened" | "uniqueOpened" => 5,
        "clicks" => 6,
        "hardBounces" | "invalid" | "blocked" | "spam" | "unsubscribed" | "error" => 7,
        _ => 0,
    }
}

/// Libellé lisible affiché dans l'historique.
pub fn label(event: &str) -> &'static str {
    match event {
        "requests" => "accepted",
        "deferred" => "deferred",
        "softBounces" => "soft bounce",
        "delivered" => "delivered",
        "opened" | "uniqueOpened" => "opened",
        "clicks" => "clicked",
        "hardBounces" => "hard bounce",
        "invalid" => "invalid address",
        "blocked" => "blocked",
        "spam" => "marked as spam",
        "unsubscribed" => "unsubscribed",
        "error" => "error",
        _ => "unknown",
    }
}

/// Texte exploitable pour un appel d'API Brevo en échec. La cause la plus fréquente en pratique est la liste d'adresses IP autorisées de Brevo
/// (« Authorised IPs ») : la clé est valide, mais les requêtes venant d'une adresse inconnue sont refusées par un 401.
pub fn explain_error(status: u16, body: &str) -> String {
    #[derive(Deserialize, Default)]
    struct E {
        message: Option<String>,
    }
    let message = serde_json::from_str::<E>(body).unwrap_or_default().message.unwrap_or_default();
    if message.contains("unrecognised IP address") {
        let ip = message.split("IP address ").nth(1).and_then(|r| r.split_whitespace().next()).unwrap_or("cet ordinateur");
        return format!("Brevo refuse la clé d'API depuis {ip} : cette adresse n'est pas autorisée. Ajoutez-la sur https://app.brevo.com/security/authorised_ips (ou désactivez-y le blocage par IP).");
    }
    match status {
        401 | 403 => format!("Brevo a refusé la clé d'API ({status}). Vérifiez la clé dans le profil. {message}").trim().to_string(),
        429 => "La limite de requêtes de Brevo est atteinte : les statuts seront rafraîchis plus tard.".into(),
        _ => format!("L'API de Brevo a répondu {status}. {message}").trim().to_string(),
    }
}

/// Vérifie une clé d'API auprès du point d'accès du compte. Renvoie l'e-mail du compte en cas de succès.
pub async fn check_api_key(http: &reqwest::Client, api_base: &str, api_key: &str) -> Result<String, String> {
    let resp = http.get(format!("{api_base}/account")).header("api-key", api_key).header("accept", "application/json").send().await.map_err(|e| e.to_string())?;
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(explain_error(status.as_u16(), &text));
    }
    let v: serde_json::Value = serde_json::from_str(&text).unwrap_or_default();
    Ok(v["email"].as_str().unwrap_or("account").to_string())
}

/// Statut d'un message d'après ses événements Brevo, ou `None` quand Brevo ne sait encore rien de lui.
pub async fn message_status(http: &reqwest::Client, api_base: &str, api_key: &str, message_id: &str) -> Result<Option<String>, String> {
    let resp = http
        .get(format!("{api_base}/smtp/statistics/events"))
        .query(&[("messageId", message_id), ("limit", "100")])
        .header("api-key", api_key)
        .header("accept", "application/json")
        .send()
        .await
        .map_err(|e| e.to_string())?;
    let status = resp.status();
    if !status.is_success() {
        let text = resp.text().await.unwrap_or_default();
        return Err(explain_error(status.as_u16(), &text));
    }
    let body: Events = resp.json().await.map_err(|e| e.to_string())?;
    Ok(body.events.iter().map(|e| e.event.as_str()).max_by_key(|e| rank(e)).map(|e| label(e).to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use wiremock::matchers::{header, method, path, query_param};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    #[tokio::test]
    async fn picks_the_most_significant_event() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/smtp/statistics/events"))
            .and(query_param("messageId", "<id@x>"))
            .and(header("api-key", "test-key"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({"events": [{"event": "requests"}, {"event": "delivered"}, {"event": "opened"}]})))
            .mount(&server)
            .await;
        let s = message_status(&reqwest::Client::new(), &server.uri(), "test-key", "<id@x>").await.unwrap();
        assert_eq!(s.as_deref(), Some("opened"));
    }

    #[tokio::test]
    async fn bounce_beats_delivered_and_empty_is_none() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(query_param("messageId", "bounced"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({"events": [{"event": "delivered"}, {"event": "hardBounces"}]})))
            .mount(&server)
            .await;
        Mock::given(method("GET")).and(query_param("messageId", "unknown")).respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({"events": []}))).mount(&server).await;
        let c = reqwest::Client::new();
        assert_eq!(message_status(&c, &server.uri(), "k", "bounced").await.unwrap().as_deref(), Some("hard bounce"));
        assert_eq!(message_status(&c, &server.uri(), "k", "unknown").await.unwrap(), None);
    }

    #[tokio::test]
    async fn api_errors_are_reported() {
        let server = MockServer::start().await;
        Mock::given(method("GET")).respond_with(ResponseTemplate::new(401)).mount(&server).await;
        assert!(message_status(&reqwest::Client::new(), &server.uri(), "bad", "x").await.unwrap_err().contains("401"));
    }

    #[tokio::test]
    async fn api_key_check_returns_the_account_or_the_reason() {
        let server = MockServer::start().await;
        Mock::given(method("GET")).and(path("/account")).and(header("api-key", "good")).respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({"email": "owner@example.test"}))).mount(&server).await;
        Mock::given(method("GET")).and(path("/account")).respond_with(ResponseTemplate::new(401).set_body_json(serde_json::json!({"message": "Key not found"}))).mount(&server).await;
        let c = reqwest::Client::new();
        assert_eq!(check_api_key(&c, &server.uri(), "good").await.unwrap(), "owner@example.test");
        assert!(check_api_key(&c, &server.uri(), "bad").await.unwrap_err().contains("401"));
    }

    #[test]
    fn ip_allow_list_errors_are_explained() {
        let body = r#"{"code":"unauthorized","message":"We have detected you are using an unrecognised IP address 203.0.113.7. If you performed this action make sure to add the new IP address in this link: https://app.brevo.com/security/authorised_ips"}"#;
        let m = explain_error(401, body);
        assert!(m.contains("203.0.113.7") && m.contains("authorised_ips") && m.contains("n'est pas autorisée"), "{m}");
        assert!(explain_error(429, "").contains("limite de requêtes"));
    }
}
