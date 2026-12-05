//! Modèle de données partagé par la base, le traitement des envois et l'interface.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SmtpSecurity {
    StartTls,
    Implicit,
    None,
}

/// Comment un message Graph est attribué quand la boîte n'est pas le compte connecté.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GraphSendMode {
    /// Boîte du compte connecté.
    Own,
    /// « Envoyer en tant que » : les destinataires ne voient que la boîte partagée.
    SendAs,
    /// « Envoyer de la part de » : les destinataires voient « utilisateur de la part de boîte ».
    OnBehalf,
}

/// Configuration du transport. Les secrets ne sont jamais stockés ici, seulement des références (`*_ref`) vers le coffre de secrets.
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
        /// Clé d'API facultative (référence) servant uniquement à lire les événements de distribution.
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

/// Copie facultative dans le dossier « Éléments envoyés » d'Exchange Online après un envoi réussi.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CopyConfig {
    pub account_id: String,
    pub mailbox: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Profile {
    pub id: String,
    pub name: String,
    /// Identifiant SMTP local (clé de routage, unique, insensible à la casse).
    pub smtp_login: String,
    pub transport: TransportConfig,
    pub sender_email: String,
    pub sender_name: Option<String>,
    pub copy: Option<CopyConfig>,
    pub enabled: bool,
    /// Réécrit l'en-tête `From:` (et l'expéditeur de l'enveloppe) avec `sender_email` / `sender_name`, quoi que le client envoie.
    /// Utile quand le logiciel envoie avec une adresse que le fournisseur refuse (expéditeur Brevo non validé…).
    #[serde(default)]
    pub force_sender: bool,
    /// Adresses qui reçoivent discrètement une copie de chaque message (enveloppe seulement : personne ne les voit). Pour un profil
    /// Microsoft 365, un en-tête `Bcc:` est ajouté à la place, car Graph lit les destinataires dans le message.
    #[serde(default)]
    pub bcc: Vec<String>,
    /// Nombre maximal de messages remis par période glissante de 24 h ; les suivants attendent. `None` = illimité.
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

/// Un message tel qu'il apparaît dans l'historique (le MIME brut est stocké à part et chargé à la demande).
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

/// Données nécessaires pour mettre un message en file.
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

/// Un compte (connexion à un fournisseur). Données non secrètes seulement ; les jetons sont dans le coffre de secrets.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Account {
    pub id: String,
    /// "m365", "brevo", "smtp", "gmail".
    pub kind: String,
    pub label: String,
    /// JSON libre non secret (locataire, identifiant client, adresse connectée, boîtes déléguées…).
    pub data: serde_json::Value,
}

/// Plus gros message (MIME brut, pièces jointes déjà en base64) accepté par le fournisseur d'un transport : Brevo SMTP 20 Mo,
/// Exchange Online (limite d'envoi par défaut) 35 Mo. Un relais SMTP générique n'a pas de limite connue.
pub fn transport_size_limit(t: &TransportConfig) -> Option<(usize, &'static str)> {
    match t {
        TransportConfig::Brevo { .. } => Some((20 * 1024 * 1024, "Brevo")),
        TransportConfig::Graph { .. } => Some((35 * 1024 * 1024, "Microsoft 365")),
        TransportConfig::Smtp { .. } => None,
    }
}
