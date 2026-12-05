//! Microsoft Graph : envoi de MIME brut, copie d'un message dans les Éléments envoyés, vérification des boîtes.
//!
//! * Envoi : `POST /users/{boîte}/sendMail` avec le MIME brut (base64, `text/plain`). En mode MIME, Exchange range tout seul
//!   le message dans les Éléments envoyés (l'indicateur `saveToSentItems` n'existe que pour la forme JSON).
//! * Copie (« envoyer par Brevo, archiver dans Exchange ») : un message est créé dans le dossier `sentitems` à partir de JSON, avec
//!   `PidTagMessageFlags` (0x0E07), l'heure d'envoi d'origine et le Message-ID Internet définis **à la création** (Exchange
//!   ignore les changements ultérieurs des indicateurs, et un message créé depuis du MIME est un brouillon). Validé sur un vrai locataire :
//!   la copie a les mêmes indicateurs qu'un vrai message envoyé (voir docs/exchange-copy.md). Idempotent : un message déjà
//!   présent (même Message-ID Internet) n'est jamais dupliqué.

use std::sync::Arc;

use async_trait::async_trait;
use base64::Engine;
use serde::Deserialize;

use crate::mimeinfo;
use crate::model::GraphSendMode;
use crate::providers::{ArchiveRequest, Archiver, Outgoing, ProviderError, SendOutcome, Transport};

pub const GRAPH_BASE: &str = "https://graph.microsoft.com/v1.0";

/// Fournit un jeton d'accès délégué valide pour un compte (en le renouvelant au besoin).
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

/// Transforme une réponse d'erreur de Graph en message explicite et exploitable, avec une décision de nouvel essai.
pub fn explain_error(status: u16, body: &str) -> ProviderError {
    let parsed: GraphErrorBody = serde_json::from_str(body).unwrap_or_default();
    let code = parsed.error.as_ref().and_then(|e| e.code.clone()).unwrap_or_default();
    let detail = parsed.error.and_then(|e| e.message).unwrap_or_default();
    let detail = detail.lines().next().unwrap_or("").chars().take(200).collect::<String>();
    let code_l = code.to_ascii_lowercase();
    let permanent = |m: String| ProviderError::Permanent(m);
    match status {
        401 => permanent("la connexion Microsoft 365 a expiré ou a été révoquée : reconnectez le compte dans l'onglet Comptes".into()),
        403 if code_l.contains("sendas") || code_l.contains("senderdenied") => {
            permanent(format!("Autorisation « Envoyer en tant que » / « Envoyer de la part de » manquante sur cette boîte ({code}). Demandez à votre administrateur Exchange de l'accorder à l'utilisateur connecté."))
        }
        403 => permanent(format!("Accès refusé ({code}). L'utilisateur connecté doit avoir accès à cette boîte (Contrôle total pour lire, Envoyer en tant que ou Envoyer de la part de pour envoyer). {detail}")),
        404 => permanent(format!("Boîte ou élément introuvable ({code}). Vérifiez l'adresse de la boîte. {detail}")),
        400 | 413 | 422 => permanent(format!("Microsoft 365 a refusé le message ({code}). {detail}")),
        429 | 500 | 502 | 503 | 504 => ProviderError::Temporary(format!("Microsoft 365 est momentanément indisponible ({status} {code})")),
        s => ProviderError::Temporary(format!("Microsoft 365 a répondu {s} ({code}). {detail}")),
    }
}

fn b64(raw: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(raw)
}

/// Encode en pourcentage tout sauf les caractères non réservés et `@` (valable dans un segment de chemin et dans une valeur de requête).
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
        let resp = req.bearer_auth(token).send().await.map_err(|e| ProviderError::Temporary(format!("réseau : {e}")))?;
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

    /// Utilisateur connecté : nom affiché, adresse principale et alias (quand Graph les renvoie).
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
        let me: Me = serde_json::from_str(&body).map_err(|e| ProviderError::Permanent(format!("réponse illisible de /me : {e}")))?;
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

    /// Vérifie qu'une boîte (déléguée / partagée) est joignable : lit son dossier Éléments envoyés.
    pub async fn probe_mailbox(&self, account_id: &str, mailbox: &str) -> Result<(), ProviderError> {
        self.call(account_id, self.http.get(format!("{}/users/{}/mailFolders/sentitems?$select=id", self.base, enc(mailbox)))).await.map(|_| ())
    }

    /// Envoie un petit message de test de `mailbox` à `to` (action explicite de l'utilisateur, jamais automatique).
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

/// Ajoute un en-tête au début d'un message brut (les en-têtes ne sont jamais modifiés autrement).
pub fn prepend_header(raw: &[u8], name: &str, value: &str) -> Vec<u8> {
    let mut out = format!("{name}: {value}\r\n").into_bytes();
    out.extend_from_slice(raw);
    out
}

/// Vrai si la section d'en-têtes contient déjà `name`.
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
    /// Boîte depuis laquelle le message est envoyé (`/users/{boîte}/sendMail`).
    pub mailbox: String,
    pub mode: GraphSendMode,
    /// Utilisateur connecté, utilisé pour l'en-tête `Sender:` en mode « de la part de ».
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
        // sendMail répond 202 sans corps : Graph ne donne pas d'identifiant de message.
        Ok(SendOutcome { provider_message_id: None })
    }
}

// ------------------------------------------------------------------ archiveur (copie dans les Éléments envoyés)

pub struct GraphArchiver {
    pub client: Arc<GraphClient>,
    pub account_id: String,
    pub mailbox: String,
}

use crate::time::iso;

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

/// `PidTagMessageFlags` d'un message envoyé normal tel que l'enregistre Exchange : `MSGFLAG_READ | MSGFLAG_EVERREAD`.
/// (Mesuré sur un vrai message envoyé : 1025. Le bit « non envoyé », 0x8, est ce qui fait afficher un brouillon par Outlook.)
const FLAGS_SENT: i64 = 0x401;
/// `MSGFLAG_HASATTACH`, ajouté quand le message a des pièces jointes (un vrai message envoyé avec une pièce jointe vaut 1041).
const FLAG_HASATTACH: i64 = 0x10;

fn address_list(a: Option<mail_parser::AddressList<'_>>) -> Vec<serde_json::Value> {
    a.map(|a| {
        a.mailboxes()
            .filter_map(|x| {
                let address = x.address()?;
                let mut e = serde_json::json!({ "address": address });
                if let Some(n) = x.name() {
                    e["name"] = serde_json::Value::String(n.to_string());
                }
                Some(serde_json::json!({ "emailAddress": e }))
            })
            .collect()
    })
    .unwrap_or_default()
}

/// Construit le JSON Graph d'un message à partir de son MIME brut, prêt à être créé dans le dossier Éléments envoyés.
///
/// Pourquoi du JSON et pas le MIME brut : un message créé depuis du MIME dans un dossier arrive toujours comme un **brouillon** (indicateur
/// MAPI « non envoyé »), et Exchange ignore les changements ultérieurs de `PidTagMessageFlags`. Les propriétés étendues ne sont prises en
/// compte **qu'à la création**, ce que permet la forme JSON : indicateurs, heure d'envoi d'origine et Message-ID Internet y sont définis
/// tout de suite, si bien que la copie est indiscernable d'un message envoyé par la boîte elle-même.
pub fn mime_to_graph_message(raw: &[u8], sent_at: i64) -> Result<serde_json::Value, String> {
    use mail_parser::MessageParser;
    let msg = MessageParser::default().parse(raw).ok_or("message illisible")?;
    let (content_type, content) = match (msg.body_html(0), msg.body_text(0)) {
        (Some(h), _) => ("html", h.to_string()),
        (None, Some(t)) => ("text", t.to_string()),
        (None, None) => ("text", String::new()),
    };
    let from = address_list(msg.from());
    let mut attachments = vec![];
    {
        use base64::Engine as _;
        for part in msg.attachments() {
            let ctype = part.content_type().map(|c| format!("{}/{}", c.ctype(), c.subtype().unwrap_or("octet-stream"))).unwrap_or_else(|| "application/octet-stream".into());
            let mut att = serde_json::json!({
                "@odata.type": "#microsoft.graph.fileAttachment",
                "name": part.attachment_name().unwrap_or("attachment"),
                "contentType": ctype,
                "contentBytes": base64::engine::general_purpose::STANDARD.encode(part.decoded()),
            });
            if let Some(cid) = part.content_id() {
                att["isInline"] = true.into();
                att["contentId"] = cid.trim_matches(|c| c == '<' || c == '>').into();
            }
            attachments.push(att);
        }
    }
    let flags = FLAGS_SENT | if attachments.is_empty() { 0 } else { FLAG_HASATTACH };
    let when = iso(sent_at);
    let message_id = mimeinfo::inspect(raw).message_id;
    let mut props = vec![
        serde_json::json!({"id": "Integer 0x0E07", "value": flags.to_string()}),
        serde_json::json!({"id": "SystemTime 0x0039", "value": when}),
        serde_json::json!({"id": "SystemTime 0x0E06", "value": when}),
    ];
    if !message_id.is_empty() {
        props.push(serde_json::json!({"id": "String 0x1035", "value": message_id}));
    }
    let mut out = serde_json::json!({
        "subject": msg.subject().unwrap_or(""),
        "body": {"contentType": content_type, "content": content},
        "toRecipients": address_list(msg.to()),
        "ccRecipients": address_list(msg.cc()),
        "bccRecipients": address_list(msg.bcc()),
        "replyTo": address_list(msg.reply_to()),
        "isRead": true,
        "singleValueExtendedProperties": props,
    });
    if let Some(f) = from.first() {
        out["from"] = f.clone();
        out["sender"] = f.clone();
    }
    if !attachments.is_empty() {
        out["attachments"] = serde_json::Value::Array(attachments);
    }
    Ok(out)
}

#[async_trait]
impl Archiver for GraphArchiver {
    async fn archive(&self, req: &ArchiveRequest<'_>) -> Result<(), ProviderError> {
        let c = &self.client;
        let (base, mb) = (c.base.as_str(), enc(&self.mailbox));
        let message_id = mimeinfo::inspect(req.raw).message_id;

        // 1. Idempotence : ce message est-il déjà dans les Éléments envoyés (même Message-ID Internet) ?
        if !message_id.is_empty() {
            let filter = enc(&format!("internetMessageId eq '{}'", message_id.replace('\'', "''")));
            let (_, body) = c.call(&self.account_id, c.http.get(format!("{base}/users/{mb}/mailFolders/sentitems/messages?$filter={filter}&$select=id,isDraft&$top=5"))).await?;
            let found = serde_json::from_str::<Listing>(&body).map(|l| l.value).unwrap_or_default();
            if found.iter().any(|e| !e.is_draft) {
                return Ok(()); // déjà archivé (une tentative précédente a réussi mais sa réponse s'est perdue)
            }
            // Un brouillon portant notre Message-ID ne peut être qu'une copie faite par une version antérieure qui importait du MIME : on le remplace.
            for d in found {
                c.call(&self.account_id, c.http.delete(format!("{base}/users/{mb}/messages/{}", enc(&d.id)))).await?;
            }
        }

        // 2. Créer le message avec ses propriétés MAPI définies à la création.
        let message = mime_to_graph_message(req.raw, req.sent_at).map_err(ProviderError::Permanent)?;
        c.json(&self.account_id, c.http.post(format!("{base}/users/{mb}/mailFolders/sentitems/messages")), message).await?;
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
        assert!(matches!(&e, ProviderError::Permanent(m) if m.contains("Envoyer en tant que")));
        assert!(matches!(explain_error(401, ""), ProviderError::Permanent(m) if m.contains("reconnectez")));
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
        assert!(matches!(e, ProviderError::Permanent(m) if m.contains("Envoyer en tant que")));
    }

    const MIME_ATTACH: &[u8] = b"From: Billing <billing@example.test>\r\nTo: a@example.test\r\nCc: c@example.test\r\nSubject: Invoice 42\r\nMessage-ID: <inv42@example.test>\r\nMIME-Version: 1.0\r\nContent-Type: multipart/mixed; boundary=XX\r\n\r\n--XX\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nHello\r\n--XX\r\nContent-Type: application/pdf; name=\"i.pdf\"\r\nContent-Disposition: attachment; filename=\"i.pdf\"\r\nContent-Transfer-Encoding: base64\r\n\r\nSGVsbG8=\r\n--XX--\r\n";

    fn prop(m: &serde_json::Value, id: &str) -> Option<String> {
        m["singleValueExtendedProperties"].as_array()?.iter().find(|p| p["id"] == id).and_then(|p| p["value"].as_str()).map(String::from)
    }

    #[test]
    fn converts_mime_to_a_sent_message_with_attachments() {
        let m = mime_to_graph_message(MIME_ATTACH, 1_700_000_000).unwrap();
        assert_eq!(m["subject"], "Invoice 42");
        assert_eq!(m["from"]["emailAddress"]["address"], "billing@example.test");
        assert_eq!(m["from"]["emailAddress"]["name"], "Billing");
        assert_eq!(m["toRecipients"][0]["emailAddress"]["address"], "a@example.test");
        assert_eq!(m["ccRecipients"][0]["emailAddress"]["address"], "c@example.test");
        assert_eq!(m["attachments"][0]["name"], "i.pdf");
        assert_eq!(m["attachments"][0]["contentBytes"], "SGVsbG8=");
        // 0x401 = lu + déjà lu, plus 0x10 (pièce jointe) = 1041, la valeur d'un vrai message envoyé avec une pièce jointe.
        assert_eq!(prop(&m, "Integer 0x0E07").as_deref(), Some("1041"));
        assert_eq!(prop(&m, "SystemTime 0x0039").as_deref(), Some("2023-11-14T22:13:20Z"));
        assert_eq!(prop(&m, "String 0x1035").as_deref(), Some("<inv42@example.test>"));
    }

    #[test]
    fn plain_message_gets_the_plain_sent_flags_and_html_wins_over_text() {
        let m = mime_to_graph_message(RAW, 0).unwrap();
        assert_eq!(prop(&m, "Integer 0x0E07").as_deref(), Some("1025"), "no attachment: 1025 like a real sent message");
        assert!(m.get("attachments").is_none());
        let html = b"From: a@example.test\r\nTo: b@example.test\r\nSubject: S\r\nMIME-Version: 1.0\r\nContent-Type: multipart/alternative; boundary=B\r\n\r\n--B\r\nContent-Type: text/plain\r\n\r\ntext part\r\n--B\r\nContent-Type: text/html\r\n\r\n<p>html part</p>\r\n--B--\r\n";
        let m = mime_to_graph_message(html, 0).unwrap();
        assert_eq!(m["body"]["contentType"], "html");
        assert!(m["body"]["content"].as_str().unwrap().contains("html part"));
    }

    #[tokio::test]
    async fn archive_creates_a_sent_message_in_one_call_without_any_patch() {
        let server = MockServer::start().await;
        Mock::given(method("GET")).and(path("/users/box@example.test/mailFolders/sentitems/messages")).respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({"value": []}))).expect(1).mount(&server).await;
        Mock::given(method("POST"))
            .and(path("/users/box@example.test/mailFolders/sentitems/messages"))
            .and(header("content-type", "application/json"))
            .and(body_string_contains("\"value\":\"1025\""))
            .and(body_string_contains("String 0x1035"))
            .and(body_string_contains("2023-11-14T22:13:20Z"))
            .respond_with(ResponseTemplate::new(201).set_body_json(serde_json::json!({"id": "MSG1"})))
            .expect(1)
            .mount(&server)
            .await;
        Mock::given(method("PATCH")).respond_with(ResponseTemplate::new(500)).expect(0).mount(&server).await;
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
    async fn archive_replaces_a_draft_copy_left_by_an_earlier_version() {
        let server = MockServer::start().await;
        Mock::given(method("GET")).and(path_regex("/messages$")).respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({"value": [{"id": "DRAFT1", "isDraft": true}]}))).mount(&server).await;
        Mock::given(method("DELETE")).and(path("/users/box@example.test/messages/DRAFT1")).respond_with(ResponseTemplate::new(204)).expect(1).mount(&server).await;
        Mock::given(method("POST")).and(path("/users/box@example.test/mailFolders/sentitems/messages")).respond_with(ResponseTemplate::new(201).set_body_json(serde_json::json!({"id": "NEW"}))).expect(1).mount(&server).await;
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
        assert!(matches!(e, ProviderError::Permanent(m) if m.contains("Contrôle total")));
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
