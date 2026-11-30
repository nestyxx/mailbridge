//! Outbound SMTP transport (generic relay, and Brevo which is a preset of it).

use async_trait::async_trait;
use lettre::address::Envelope;
use lettre::transport::smtp::authentication::Credentials;
use lettre::{Address, AsyncSmtpTransport, AsyncTransport, Tokio1Executor};

use crate::model::SmtpSecurity;
use crate::providers::{Outgoing, ProviderError, SendOutcome, Transport};

pub const BREVO_HOST: &str = "smtp-relay.brevo.com";
pub const BREVO_PORT: u16 = 587;

pub struct SmtpOut {
    pub host: String,
    pub port: u16,
    pub security: SmtpSecurity,
    pub username: String,
    pub password: String,
    /// Extract a provider message id from the final server reply (Brevo: `<id@smtp-relay...>`).
    pub extract_id: bool,
}

impl SmtpOut {
    pub fn brevo(login: &str, smtp_key: &str) -> Self {
        Self { host: BREVO_HOST.into(), port: BREVO_PORT, security: SmtpSecurity::StartTls, username: login.into(), password: smtp_key.into(), extract_id: true }
    }

    fn build(&self) -> Result<AsyncSmtpTransport<Tokio1Executor>, ProviderError> {
        let builder = match self.security {
            SmtpSecurity::StartTls => AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(&self.host),
            SmtpSecurity::Implicit => AsyncSmtpTransport::<Tokio1Executor>::relay(&self.host),
            SmtpSecurity::None => Ok(AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(&self.host)),
        }
        .map_err(|e| ProviderError::Permanent(format!("SMTP configuration: {e}")))?;
        let builder = builder.port(self.port);
        let builder = if self.username.is_empty() { builder } else { builder.credentials(Credentials::new(self.username.clone(), self.password.clone())) };
        Ok(builder.build())
    }
}

impl SmtpOut {
    /// Connects, negotiates TLS and authenticates, without sending anything.
    pub async fn test(&self) -> Result<(), ProviderError> {
        let transport = self.build()?;
        match transport.test_connection().await {
            Ok(true) => Ok(()),
            Ok(false) => Err(ProviderError::Permanent("the server did not answer correctly".into())),
            Err(e) if e.is_permanent() => Err(ProviderError::Permanent(e.to_string())),
            Err(e) => Err(ProviderError::Temporary(e.to_string())),
        }
    }
}

/// `<id@host>` token of a reply, if any.
pub fn extract_message_id(reply: &str) -> Option<String> {
    let start = reply.find('<')?;
    let end = reply[start..].find('>')? + start;
    let id = &reply[start..=end];
    (id.len() > 2).then(|| id.to_string())
}

#[async_trait]
impl Transport for SmtpOut {
    async fn send(&self, msg: &Outgoing<'_>) -> Result<SendOutcome, ProviderError> {
        let parse = |a: &str| a.parse::<Address>().map_err(|e| ProviderError::Permanent(format!("invalid address {a:?}: {e}")));
        let from = if msg.mail_from.is_empty() { None } else { Some(parse(msg.mail_from)?) };
        let to = msg.recipients.iter().map(|r| parse(r)).collect::<Result<Vec<_>, _>>()?;
        let envelope = Envelope::new(from, to).map_err(|e| ProviderError::Permanent(format!("envelope: {e}")))?;
        let transport = self.build()?;
        match transport.send_raw(&envelope, msg.raw).await {
            Ok(resp) => {
                let text = resp.message().collect::<Vec<_>>().join(" ");
                Ok(SendOutcome { provider_message_id: if self.extract_id { extract_message_id(&text) } else { None } })
            }
            Err(e) if e.is_permanent() => Err(ProviderError::Permanent(e.to_string())),
            Err(e) => Err(ProviderError::Temporary(e.to_string())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_brevo_style_ids() {
        assert_eq!(extract_message_id("2.0.0 OK queued as <abc123@smtp-relay.mailin.fr>").as_deref(), Some("<abc123@smtp-relay.mailin.fr>"));
        assert_eq!(extract_message_id("2.0.0 OK"), None);
        assert_eq!(extract_message_id("<>"), None);
    }
}
