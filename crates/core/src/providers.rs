//! Abstractions des fournisseurs. Un **transport** remet le message à ses destinataires (étape 1). Un **archiveur** dépose une
//! copie dans le dossier « Éléments envoyés » d'une boîte sans rien envoyer (étape 2). Ce sont volontairement deux traits séparés :
//! le traitement peut réessayer l'un sans jamais déclencher l'autre.

use async_trait::async_trait;

/// Ce dont un transport a besoin pour envoyer : l'enveloppe SMTP et le MIME brut, intact.
pub struct Outgoing<'a> {
    pub mail_from: &'a str,
    pub recipients: &'a [String],
    pub raw: &'a [u8],
}

#[derive(Debug, Clone, PartialEq)]
pub struct SendOutcome {
    /// Identifiant renvoyé par le fournisseur, s'il y en a un (identifiant de message Brevo, …).
    pub provider_message_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum ProviderError {
    /// Vaut la peine d'être réessayé (réseau, 4xx, limitation de débit).
    #[error("{0}")]
    Temporary(String),
    /// Réessayer ne servira à rien (authentification refusée, 5xx, destinataire invalide, autorisation manquante).
    #[error("{0}")]
    Permanent(String),
}

impl ProviderError {
    pub fn is_temporary(&self) -> bool {
        matches!(self, Self::Temporary(_))
    }
}

#[async_trait]
pub trait Transport: Send + Sync {
    async fn send(&self, msg: &Outgoing<'_>) -> Result<SendOutcome, ProviderError>;
}

/// Ce dont un archiveur a besoin : le MIME brut et l'heure d'envoi réelle (la copie doit garder la date d'origine).
pub struct ArchiveRequest<'a> {
    pub raw: &'a [u8],
    /// Secondes Unix de l'envoi réel.
    pub sent_at: i64,
}

#[async_trait]
pub trait Archiver: Send + Sync {
    async fn archive(&self, req: &ArchiveRequest<'_>) -> Result<(), ProviderError>;
}

/// Construit les fournisseurs d'un profil. La vraie implémentation lit les secrets et les comptes ; les tests injectent des faux.
pub trait Providers: Send + Sync {
    fn transport(&self, profile: &crate::model::Profile) -> Result<Box<dyn Transport>, ProviderError>;
    fn archiver(&self, copy: &crate::model::CopyConfig) -> Result<Box<dyn Archiver>, ProviderError>;
}

/// Délai avant nouvel essai, en secondes, après le `attempt`-ième échec (à partir de 1) : 1 min, 5 min, 15 min, 1 h, 4 h, 12 h.
/// `None` une fois les tentatives épuisées.
pub fn backoff_seconds(attempt: i64) -> Option<i64> {
    const STEPS: [i64; 6] = [60, 300, 900, 3_600, 14_400, 43_200];
    usize::try_from(attempt - 1).ok().and_then(|i| STEPS.get(i)).copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backoff_grows_then_stops() {
        assert_eq!(backoff_seconds(1), Some(60));
        assert_eq!(backoff_seconds(3), Some(900));
        assert_eq!(backoff_seconds(6), Some(43_200));
        assert_eq!(backoff_seconds(7), None);
        assert_eq!(backoff_seconds(0), None);
    }
}
