//! Provider abstractions. A **transport** delivers the message to its recipients (stage 1). An **archiver** drops a
//! copy in a mailbox "Sent Items" folder without sending anything (stage 2). They are separate traits on purpose:
//! the pipeline can retry one without ever triggering the other.

use async_trait::async_trait;

/// What a transport needs to send: the SMTP envelope and the untouched raw MIME.
pub struct Outgoing<'a> {
    pub mail_from: &'a str,
    pub recipients: &'a [String],
    pub raw: &'a [u8],
}

#[derive(Debug, Clone, PartialEq)]
pub struct SendOutcome {
    /// Identifier returned by the provider, when there is one (Brevo message id, ...).
    pub provider_message_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum ProviderError {
    /// Worth retrying (network, 4xx, throttling).
    #[error("{0}")]
    Temporary(String),
    /// Retrying will not help (authentication refused, 5xx, invalid recipient, missing permission).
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

/// What an archiver needs: the raw MIME plus the real send time (the copy must keep the original date).
pub struct ArchiveRequest<'a> {
    pub raw: &'a [u8],
    /// Unix seconds of the actual send.
    pub sent_at: i64,
}

#[async_trait]
pub trait Archiver: Send + Sync {
    async fn archive(&self, req: &ArchiveRequest<'_>) -> Result<(), ProviderError>;
}

/// Builds providers for a profile. The real implementation reads secrets and accounts; tests inject fakes.
pub trait Providers: Send + Sync {
    fn transport(&self, profile: &crate::model::Profile) -> Result<Box<dyn Transport>, ProviderError>;
    fn archiver(&self, copy: &crate::model::CopyConfig) -> Result<Box<dyn Archiver>, ProviderError>;
}

/// Retry delay in seconds after the `attempt`-th failure (1-based): 1 min, 5 min, 15 min, 1 h, 4 h, 12 h.
/// `None` once the attempts are exhausted.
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
