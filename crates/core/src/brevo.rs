//! Brevo delivery events: optional, only used to display a status in the history.
//! Sending itself goes through SMTP (`smtp_out::SmtpOut::brevo`).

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

/// Priority of an event: the most advanced / most significant status wins.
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

/// Human label shown in the history.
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

/// Status of a message from its Brevo events, or `None` when Brevo knows nothing about it yet.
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
        return Err(format!("Brevo API answered {status}"));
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
}
