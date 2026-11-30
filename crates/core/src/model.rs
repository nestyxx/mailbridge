//! Data model shared by the store, the pipeline and the UI.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SmtpSecurity {
    StartTls,
    Implicit,
    None,
}

/// How a Graph message is attributed when the mailbox is not the signed-in account.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GraphSendMode {
    /// Own mailbox (the signed-in account).
    Own,
    /// "Send As": recipients see the shared mailbox only.
    SendAs,
    /// "Send on Behalf": recipients see "user on behalf of mailbox".
    OnBehalf,
}

/// Transport configuration. Secrets are never stored here, only references (`*_ref`) into the secret store.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TransportConfig {
    Smtp {
        host: String,
        port: u16,
        security: SmtpSecurity,
        username: String,
        secret_ref: String,
    },
    Brevo {
        smtp_login: String,
        smtp_secret_ref: String,
        /// Optional API key (reference) used only to read delivery events.
        api_secret_ref: Option<String>,
    },
    Graph {
        account_id: String,
        mailbox: String,
        mode: GraphSendMode,
    },
}

impl TransportConfig {
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Smtp { .. } => "smtp",
            Self::Brevo { .. } => "brevo",
            Self::Graph { .. } => "graph",
        }
    }
}

/// Optional copy into an Exchange Online "Sent Items" folder after a successful send.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CopyConfig {
    pub account_id: String,
    pub mailbox: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Profile {
    pub id: String,
    pub name: String,
    /// Local SMTP login (routing key, unique, case-insensitive).
    pub smtp_login: String,
    pub transport: TransportConfig,
    pub sender_email: String,
    pub sender_name: Option<String>,
    pub copy: Option<CopyConfig>,
    pub enabled: bool,
    /// Rewrite the `From:` header (and the envelope sender) with `sender_email` / `sender_name`, whatever the client sends.
    /// Useful when the software sends with an address the provider does not accept (unverified Brevo sender...).
    #[serde(default)]
    pub force_sender: bool,
    /// Addresses that silently receive a copy of every message (envelope only: nobody sees them). For a Microsoft 365
    /// profile a `Bcc:` header is added instead, since Graph reads the recipients from the message.
    #[serde(default)]
    pub bcc: Vec<String>,
    /// Maximum number of messages delivered per rolling 24 hours; the following ones wait. `None` = unlimited.
    #[serde(default)]
    pub daily_limit: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TransportStatus {
    Queued,
    Sending,
    Sent,
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CopyStatus {
    NotRequired,
    Pending,
    Copying,
    Done,
    Failed,
}

macro_rules! str_enum {
    ($t:ident { $($v:ident => $s:literal),* $(,)? }) => {
        impl $t {
            pub fn as_str(self) -> &'static str { match self { $(Self::$v => $s),* } }
            pub fn parse(s: &str) -> Option<Self> { match s { $($s => Some(Self::$v),)* _ => None } }
        }
    };
}
str_enum!(TransportStatus { Queued => "queued", Sending => "sending", Sent => "sent", Failed => "failed" });
str_enum!(CopyStatus { NotRequired => "not_required", Pending => "pending", Copying => "copying", Done => "done", Failed => "failed" });

/// A message as listed in the history (the raw MIME is stored separately and loaded on demand).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MessageRecord {
    pub id: i64,
    pub profile_id: String,
    pub received_at: i64,
    pub mail_from: String,
    pub recipients: Vec<String>,
    pub subject: String,
    pub header_from: String,
    pub message_id: String,
    pub size: i64,
    pub attachments: i64,
    pub transport_status: TransportStatus,
    pub transport_attempts: i64,
    pub transport_next_at: i64,
    pub transport_error: Option<String>,
    pub provider_message_id: Option<String>,
    pub sent_at: Option<i64>,
    pub copy_status: CopyStatus,
    pub copy_attempts: i64,
    pub copy_next_at: i64,
    pub copy_error: Option<String>,
    pub copied_at: Option<i64>,
    pub provider_status: Option<String>,
}

/// Data needed to enqueue a message.
#[derive(Debug, Clone)]
pub struct NewMessage {
    pub profile_id: String,
    pub mail_from: String,
    pub recipients: Vec<String>,
    pub subject: String,
    pub header_from: String,
    pub message_id: String,
    pub attachments: i64,
    pub raw: Vec<u8>,
    pub copy_required: bool,
}

/// An account (connection to a provider). Non-secret data only; tokens live in the secret store.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Account {
    pub id: String,
    /// "m365", "brevo", "smtp", "gmail".
    pub kind: String,
    pub label: String,
    /// Free-form non-secret JSON (tenant, client id, signed-in address, delegated mailboxes...).
    pub data: serde_json::Value,
}

/// Largest message (raw MIME, attachments already base64) the provider of a transport accepts: Brevo SMTP 20 MB,
/// Exchange Online (default send limit) 35 MB. A generic SMTP relay has no known limit.
pub fn transport_size_limit(t: &TransportConfig) -> Option<(usize, &'static str)> {
    match t {
        TransportConfig::Brevo { .. } => Some((20 * 1024 * 1024, "Brevo")),
        TransportConfig::Graph { .. } => Some((35 * 1024 * 1024, "Microsoft 365")),
        TransportConfig::Smtp { .. } => None,
    }
}
