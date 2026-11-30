//! Microsoft Graph: sending raw MIME, copying a message into Sent Items, mailbox probes.
//!
//! * Sending: `POST /users/{mailbox}/sendMail` with the raw MIME (base64, `text/plain`). In MIME mode Exchange saves
//!   the message in Sent Items by itself (the `saveToSentItems` flag only exists for the JSON form).
//! * Copy ("send through Brevo, archive in Exchange"): the MIME is created directly in the `sentitems` folder (it
//!   arrives as a draft), then `PidTagMessageFlags` (0x0E07) is set to "read" so it shows as a normal sent message.
//!   Idempotent: a message already present (same Internet Message-ID) is never duplicated.
//!   **This flow must be validated against a real tenant** (see docs/exchange-copy.md); the `Archiver` trait lets an
//!   IMAP APPEND fallback replace it without touching the pipeline.

use std::sync::Arc;

use async_trait::async_trait;
use base64::Engine;
use serde::Deserialize;

use crate::mimeinfo;
use crate::model::GraphSendMode;
use crate::providers::{ArchiveRequest, Archiver, Outgoing, ProviderError, SendOutcome, Transport};

pub const GRAPH_BASE: &str = "https://graph.microsoft.com/v1.0";

/// Supplies a valid delegated access token for an account (refreshing it when needed).
#[async_trait]
pub trait TokenProvider: Send + Sync {
    async fn access_token(&self, account_id: &str) -> Result<String, ProviderError>;
}

pub struct GraphClient {
    pub http: reqwest::Client,
    pub base: String,
    pub tokens: Arc<dyn TokenProvider>,
}

#[derive(Deserialize, Default)]
struct GraphErrorBody {
    error: Option<GraphErrorInner>,
}
#[derive(Deserialize)]
struct GraphErrorInner {
    code: Option<String>,
    message: Option<String>,
}

/// Turns a Graph error answer into an explicit, actionable message and a retry decision.
pub fn explain_error(status: u16, body: &str) -> ProviderError {
    let parsed: GraphErrorBody = serde_json::from_str(body).unwrap_or_default();
    let code = parsed.error.as_ref().and_then(|e| e.code.clone()).unwrap_or_default();
    let detail = parsed.error.and_then(|e| e.message).unwrap_or_default();
    let detail = detail.lines().next().unwrap_or("").chars().take(200).collect::<String>();
    let code_l = code.to_ascii_lowercase();
    let permanent = |m: String| ProviderError::Permanent(m);
    match status {
        401 => permanent("Microsoft 365 sign-in expired or revoked: reconnect the account in the Accounts tab".into()),
        403 if code_l.contains("sendas") || code_l.contains("senderdenied") => {
            permanent(format!("Send As / Send on Behalf permission missing on this mailbox ({code}). Ask your Exchange admin to grant it to the signed-in user."))
        }
        403 => permanent(format!("Access denied ({code}). The signed-in user needs access to this mailbox (Full Access to read, Send As or Send on Behalf to send). {detail}")),
        404 => permanent(format!("Mailbox or item not found ({code}). Check the mailbox address. {detail}")),
        400 | 413 | 422 => permanent(format!("Microsoft 365 refused the message ({code}). {detail}")),
        429 | 500 | 502 | 503 | 504 => ProviderError::Temporary(format!("Microsoft 365 temporarily unavailable ({status} {code})")),
        s => ProviderError::Temporary(format!("Microsoft 365 answered {s} ({code}). {detail}")),
    }
}

fn b64(raw: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(raw)
}

/// Percent-encodes everything except unreserved characters and `@` (valid in a path segment and in a query value).
fn enc(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~' | b'@') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

impl GraphClient {
    pub fn new(tokens: Arc<dyn TokenProvider>) -> Self {
        Self { http: reqwest::Client::new(), base: GRAPH_BASE.into(), tokens }
    }

    async fn call(&self, account_id: &str, req: reqwest::RequestBuilder) -> Result<(u16, String), ProviderError> {
        let token = self.tokens.access_token(account_id).await?;
        let resp = req.bearer_auth(token).send().await.map_err(|e| ProviderError::Temporary(format!("network: {e}")))?;
        let status = resp.status().as_u16();
        let body = resp.text().await.unwrap_or_default();
        if (200..300).contains(&status) {
            Ok((status, body))
        } else {
            Err(explain_error(status, &body))
        }
    }

    async fn post_mime(&self, account_id: &str, url: String, raw: &[u8]) -> Result<(u16, String), ProviderError> {
        self.call(account_id, self.http.post(url).header("Content-Type", "text/plain").body(b64(raw))).await
    }

    async fn json(&self, account_id: &str, req: reqwest::RequestBuilder, body: serde_json::Value) -> Result<(u16, String), ProviderError> {
        self.call(account_id, req.json(&body)).await
    }

    /// Signed-in user: display name, primary address and aliases (when Graph returns them).
    pub async fn me(&self, account_id: &str) -> Result<MeInfo, ProviderError> {
        let (_, body) = self.call(account_id, self.http.get(format!("{}/me?$select=displayName,mail,userPrincipalName,proxyAddresses", self.base))).await?;
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Me {
            display_name: Option<String>,
            mail: Option<String>,
            user_principal_name: String,
            #[serde(default)]
            proxy_addresses: Vec<String>,
        }
        let me: Me = serde_json::from_str(&body).map_err(|e| ProviderError::Permanent(format!("unreadable /me answer: {e}")))?;
        let address = me.mail.clone().unwrap_or_else(|| me.user_principal_name.clone());
        let aliases = me
            .proxy_addresses
            .iter()
            .filter_map(|p| p.strip_prefix("smtp:").or_else(|| p.strip_prefix("SMTP:")))
            .filter(|a| !a.eq_ignore_ascii_case(&address))
            .map(String::from)
            .collect();
        Ok(MeInfo { display_name: me.display_name.unwrap_or_default(), address, user_principal_name: me.user_principal_name, aliases })
    }

    /// Checks that a (delegated / shared) mailbox can be reached: reads its Sent Items folder.
    pub async fn probe_mailbox(&self, account_id: &str, mailbox: &str) -> Result<(), ProviderError> {
        self.call(account_id, self.http.get(format!("{}/users/{}/mailFolders/sentitems?$select=id", self.base, enc(mailbox)))).await.map(|_| ())
    }

    /// Sends a small test message from `mailbox` to `to` (explicit user action, never automatic).
    pub async fn send_test(&self, account_id: &str, mailbox: &str, to: &str) -> Result<(), ProviderError> {
        let mime = format!(
            "From: {mailbox}\r\nTo: {to}\r\nSubject: MailBridge test\r\nMIME-Version: 1.0\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nThis is a test message sent by MailBridge.\r\n"
        );
        self.post_mime(account_id, format!("{}/users/{}/sendMail", self.base, enc(mailbox)), mime.as_bytes()).await.map(|_| ())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct MeInfo {
    pub display_name: String,
    pub address: String,
    pub user_principal_name: String,
    pub aliases: Vec<String>,
}

/// Prepends a header to a raw message (headers are never otherwise modified).
pub fn prepend_header(raw: &[u8], name: &str, value: &str) -> Vec<u8> {
    let mut out = format!("{name}: {value}\r\n").into_bytes();
    out.extend_from_slice(raw);
    out
}

/// True if the header section already contains `name`.
pub fn has_header(raw: &[u8], name: &str) -> bool {
    let head_end = raw.windows(4).position(|w| w == b"\r\n\r\n").unwrap_or(raw.len());
    let head = String::from_utf8_lossy(&raw[..head_end]).to_ascii_lowercase();
    let needle = format!("{}:", name.to_ascii_lowercase());
    head.lines().any(|l| l.starts_with(&needle))
}

// ------------------------------------------------------------------ transport

pub struct GraphTransport {
    pub client: Arc<GraphClient>,
    pub account_id: String,
    /// Mailbox the message is sent from (`/users/{mailbox}/sendMail`).
    pub mailbox: String,
    pub mode: GraphSendMode,
    /// Signed-in user, used for the `Sender:` header in "send on behalf" mode.
    pub signed_in: String,
}

#[async_trait]
impl Transport for GraphTransport {
    async fn send(&self, msg: &Outgoing<'_>) -> Result<SendOutcome, ProviderError> {
        let url = format!("{}/users/{}/sendMail", self.client.base, enc(&self.mailbox));
        let body = if self.mode == GraphSendMode::OnBehalf && !has_header(msg.raw, "Sender") {
            prepend_header(msg.raw, "Sender", &self.signed_in)
        } else {
            msg.raw.to_vec()
        };
        self.client.post_mime(&self.account_id, url, &body).await?;
        // sendMail answers 202 with no body: Graph gives no message id.
        Ok(SendOutcome { provider_message_id: None })
    }
}

// ------------------------------------------------------------------ archiver (copy to Sent Items)

pub struct GraphArchiver {
    pub client: Arc<GraphClient>,
    pub account_id: String,
    pub mailbox: String,
}

fn iso(secs: i64) -> String {
    // Civil-from-days (H. Hinnant), UTC.
    let (days, rem) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z", rem / 3600, (rem % 3600) / 60, rem % 60)
}

#[derive(Deserialize)]
struct Created {
    id: String,
}
#[derive(Deserialize)]
struct Listing {
    #[serde(default)]
    value: Vec<Existing>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Existing {
    id: String,
    #[serde(default)]
    is_draft: bool,
}

#[async_trait]
impl Archiver for GraphArchiver {
    async fn archive(&self, req: &ArchiveRequest<'_>) -> Result<(), ProviderError> {
        let c = &self.client;
        let (base, mb) = (c.base.as_str(), enc(&self.mailbox));
        let message_id = mimeinfo::inspect(req.raw).message_id;

        // 1. Idempotence: is this message already in Sent Items?
        let mut existing: Option<Existing> = None;
        if !message_id.is_empty() {
            let filter = enc(&format!("internetMessageId eq '{}'", message_id.replace('\'', "''")));
            let (_, body) = c.call(&self.account_id, c.http.get(format!("{base}/users/{mb}/mailFolders/sentitems/messages?$filter={filter}&$select=id,isDraft&$top=1"))).await?;
            existing = serde_json::from_str::<Listing>(&body).ok().and_then(|l| l.value.into_iter().next());
            if let Some(e) = &existing {
                if !e.is_draft {
                    return Ok(()); // already archived (earlier attempt succeeded but its answer was lost)
                }
            }
        }

        // 2. Create from the raw MIME (arrives as a draft), unless a draft from a previous attempt is there.
        let id = match existing {
            Some(e) => e.id,
            None => {
                let (_, body) = c.post_mime(&self.account_id, format!("{base}/users/{mb}/mailFolders/sentitems/messages"), req.raw).await?;
                serde_json::from_str::<Created>(&body).map_err(|e| ProviderError::Permanent(format!("unreadable create answer: {e}")))?.id
            }
        };

        // 3. PidTagMessageFlags = MSGFLAG_READ (no UNSENT bit): it becomes a normal sent message, not a draft.
        let patch = c.http.patch(format!("{base}/users/{mb}/messages/{}", enc(&id)));
        c.json(&self.account_id, patch, serde_json::json!({"singleValueExtendedProperties": [{"id": "Integer 0x0E07", "value": "1"}]})).await?;

        // 4. Best effort: keep the original send time (PidTagClientSubmitTime, PidTagMessageDeliveryTime).
        let when = iso(req.sent_at);
        let patch = c.http.patch(format!("{base}/users/{mb}/messages/{}", enc(&id)));
        let _ = c
            .json(&self.account_id, patch, serde_json::json!({"singleValueExtendedProperties": [{"id": "SystemTime 0x0039", "value": when}, {"id": "SystemTime 0x0E06", "value": when}]}))
            .await;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wiremock::matchers::{body_string, body_string_contains, header, method, path, path_regex};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    struct FixedToken;
    #[async_trait]
    impl TokenProvider for FixedToken {
        async fn access_token(&self, _: &str) -> Result<String, ProviderError> {
            Ok("TOKEN".into())
        }
    }

    fn client(server: &MockServer) -> Arc<GraphClient> {
        Arc::new(GraphClient { http: reqwest::Client::new(), base: server.uri(), tokens: Arc::new(FixedToken) })
    }

    const RAW: &[u8] = b"From: s@example.test\r\nTo: r@example.test\r\nSubject: Hi\r\nMessage-ID: <abc@example.test>\r\n\r\nbody";

    #[test]
    fn errors_are_explicit_and_classified() {
        let e = explain_error(403, r#"{"error":{"code":"ErrorSendAsDenied","message":"x"}}"#);
        assert!(matches!(&e, ProviderError::Permanent(m) if m.contains("Send As")));
        assert!(matches!(explain_error(401, ""), ProviderError::Permanent(m) if m.contains("reconnect")));
        assert!(explain_error(429, "").is_temporary());
        assert!(explain_error(503, "").is_temporary());
        assert!(matches!(explain_error(404, r#"{"error":{"code":"ErrorInvalidUser"}}"#), ProviderError::Permanent(_)));
    }

    #[test]
    fn header_helpers() {
        assert!(has_header(RAW, "from") && !has_header(RAW, "Sender"));
        assert!(!has_header(b"Subject: x\r\n\r\nSender: in body", "Sender"), "only the header section counts");
        assert!(prepend_header(RAW, "Sender", "u@example.test").starts_with(b"Sender: u@example.test\r\nFrom:"));
    }

    #[test]
    fn iso_dates() {
        assert_eq!(iso(0), "1970-01-01T00:00:00Z");
        assert_eq!(iso(1_700_000_000), "2023-11-14T22:13:20Z");
    }

    #[tokio::test]
    async fn sends_base64_mime_as_text_plain_with_bearer_token() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/users/shared@example.test/sendMail"))
            .and(header("authorization", "Bearer TOKEN"))
            .and(header("content-type", "text/plain"))
            .and(body_string(b64(RAW)))
            .respond_with(ResponseTemplate::new(202))
            .expect(1)
            .mount(&server)
            .await;
        let t = GraphTransport { client: client(&server), account_id: "a".into(), mailbox: "shared@example.test".into(), mode: GraphSendMode::SendAs, signed_in: "me@example.test".into() };
        let out = t.send(&Outgoing { mail_from: "s@example.test", recipients: &["r@example.test".into()], raw: RAW }).await.unwrap();
        assert_eq!(out.provider_message_id, None);
    }

    #[tokio::test]
    async fn on_behalf_adds_the_sender_header() {
        let server = MockServer::start().await;
        Mock::given(method("POST")).and(body_string(b64(&prepend_header(RAW, "Sender", "me@example.test")))).respond_with(ResponseTemplate::new(202)).expect(1).mount(&server).await;
        let t = GraphTransport { client: client(&server), account_id: "a".into(), mailbox: "boss@example.test".into(), mode: GraphSendMode::OnBehalf, signed_in: "me@example.test".into() };
        t.send(&Outgoing { mail_from: "", recipients: &[], raw: RAW }).await.unwrap();
    }

    #[tokio::test]
    async fn missing_send_as_right_is_reported_explicitly() {
        let server = MockServer::start().await;
        Mock::given(method("POST")).respond_with(ResponseTemplate::new(403).set_body_json(serde_json::json!({"error": {"code": "ErrorSendAsDenied", "message": "denied"}}))).mount(&server).await;
        let t = GraphTransport { client: client(&server), account_id: "a".into(), mailbox: "x@example.test".into(), mode: GraphSendMode::SendAs, signed_in: "me@example.test".into() };
        let e = t.send(&Outgoing { mail_from: "", recipients: &[], raw: RAW }).await.unwrap_err();
        assert!(matches!(e, ProviderError::Permanent(m) if m.contains("Send As")));
    }

    #[tokio::test]
    async fn archive_creates_the_message_then_clears_the_draft_flag() {
        let server = MockServer::start().await;
        Mock::given(method("GET")).and(path("/users/box@example.test/mailFolders/sentitems/messages")).respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({"value": []}))).expect(1).mount(&server).await;
        Mock::given(method("POST"))
            .and(path("/users/box@example.test/mailFolders/sentitems/messages"))
            .and(header("content-type", "text/plain"))
            .and(body_string(b64(RAW)))
            .respond_with(ResponseTemplate::new(201).set_body_json(serde_json::json!({"id": "MSG1"})))
            .expect(1)
            .mount(&server)
            .await;
        Mock::given(method("PATCH")).and(path("/users/box@example.test/messages/MSG1")).and(body_string_contains("Integer 0x0E07")).respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({}))).expect(1).mount(&server).await;
        Mock::given(method("PATCH")).and(path("/users/box@example.test/messages/MSG1")).and(body_string_contains("SystemTime 0x0039")).and(body_string_contains("2023-11-14T22:13:20Z")).respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({}))).expect(1).mount(&server).await;
        let a = GraphArchiver { client: client(&server), account_id: "a".into(), mailbox: "box@example.test".into() };
        a.archive(&ArchiveRequest { raw: RAW, sent_at: 1_700_000_000 }).await.unwrap();
    }

    #[tokio::test]
    async fn archive_is_idempotent_when_the_message_is_already_there() {
        let server = MockServer::start().await;
        Mock::given(method("GET")).and(path_regex("/messages$")).respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({"value": [{"id": "OLD", "isDraft": false}]}))).mount(&server).await;
        Mock::given(method("POST")).respond_with(ResponseTemplate::new(500)).expect(0).mount(&server).await;
        let a = GraphArchiver { client: client(&server), account_id: "a".into(), mailbox: "box@example.test".into() };
        a.archive(&ArchiveRequest { raw: RAW, sent_at: 0 }).await.unwrap();
    }

    #[tokio::test]
    async fn archive_completes_a_draft_left_by_a_previous_attempt_without_duplicating() {
        let server = MockServer::start().await;
        Mock::given(method("GET")).and(path_regex("/messages$")).respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({"value": [{"id": "DRAFT1", "isDraft": true}]}))).mount(&server).await;
        Mock::given(method("POST")).respond_with(ResponseTemplate::new(500)).expect(0).mount(&server).await;
        Mock::given(method("PATCH")).and(path("/users/box@example.test/messages/DRAFT1")).respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({}))).mount(&server).await;
        let a = GraphArchiver { client: client(&server), account_id: "a".into(), mailbox: "box@example.test".into() };
        a.archive(&ArchiveRequest { raw: RAW, sent_at: 0 }).await.unwrap();
    }

    #[tokio::test]
    async fn archive_failure_is_an_error_not_a_send() {
        let server = MockServer::start().await;
        Mock::given(method("GET")).respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({"value": []}))).mount(&server).await;
        Mock::given(method("POST")).respond_with(ResponseTemplate::new(403).set_body_json(serde_json::json!({"error": {"code": "ErrorAccessDenied"}}))).mount(&server).await;
        let a = GraphArchiver { client: client(&server), account_id: "a".into(), mailbox: "box@example.test".into() };
        let e = a.archive(&ArchiveRequest { raw: RAW, sent_at: 0 }).await.unwrap_err();
        assert!(matches!(e, ProviderError::Permanent(m) if m.contains("Full Access")));
    }

    #[tokio::test]
    async fn me_lists_aliases_and_probe_reports_missing_access() {
        let server = MockServer::start().await;
        Mock::given(method("GET")).and(path("/me")).respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "displayName": "Test User", "mail": "me@example.test", "userPrincipalName": "me@example.onmicrosoft.test",
            "proxyAddresses": ["SMTP:me@example.test", "smtp:alias@example.test", "x500:/o=foo"]
        }))).mount(&server).await;
        Mock::given(method("GET")).and(path("/users/shared@example.test/mailFolders/sentitems")).respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({"id": "f"}))).mount(&server).await;
        Mock::given(method("GET")).and(path("/users/nope@example.test/mailFolders/sentitems")).respond_with(ResponseTemplate::new(403).set_body_json(serde_json::json!({"error": {"code": "ErrorAccessDenied"}}))).mount(&server).await;
        let c = client(&server);
        let me = c.me("a").await.unwrap();
        assert_eq!((me.address.as_str(), me.aliases.as_slice()), ("me@example.test", ["alias@example.test".to_string()].as_slice()));
        assert!(c.probe_mailbox("a", "shared@example.test").await.is_ok());
        assert!(c.probe_mailbox("a", "nope@example.test").await.is_err());
    }
}
