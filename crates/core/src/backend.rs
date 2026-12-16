//! Liaison entre le serveur SMTP et la file : authentifie les identifiants locaux auprès des profils d'envoi et
//! met en file les messages acceptés.

use std::sync::Arc;

use async_trait::async_trait;
use tokio::sync::Notify;

use crate::graph;
use crate::mimeinfo;
use crate::model::{transport_size_limit, NewMessage, TransportConfig};
use crate::secrets::SecretStore;
use crate::smtp::{Backend, Submission};
use crate::store::Store;
use crate::worker::Clock;

/// Clé, dans le coffre de secrets, du mot de passe SMTP local d'un profil (celui saisi dans Sage, généré par l'application).
pub fn local_secret_key(profile_id: &str) -> String {
    format!("local-smtp/{profile_id}")
}

fn constant_time_eq(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    let mut diff = (a.len() ^ b.len()) as u8;
    for i in 0..a.len().max(b.len()) {
        diff |= a.get(i).copied().unwrap_or(0) ^ b.get(i).copied().unwrap_or(0);
    }
    diff == 0
}

pub struct QueueBackend {
    pub store: Arc<Store>,
    pub secrets: Arc<dyn SecretStore>,
    pub wake: Arc<Notify>,
    pub clock: Clock,
}

#[async_trait]
impl Backend for QueueBackend {
    async fn authenticate(&self, login: &str, password: &str) -> bool {
        let Ok(Some(profile)) = self.store.profile_by_login(login) else { return false };
        if !profile.enabled {
            return false;
        }
        let ok = match self.secrets.get(&local_secret_key(&profile.id)) {
            Some(expected) => constant_time_eq(&expected, password),
            None => false,
        };
        if ok {
            // Permet à l'interface d'afficher « dernière connexion de Sage » : le moyen le plus rapide de savoir si le client est bien configuré.
            let _ = self.store.set_setting(&format!("last_login/{}", profile.id), &(self.clock)().to_string());
        }
        ok
    }

    async fn size_limit(&self, login: &str) -> Option<(usize, String)> {
        let profile = self.store.profile_by_login(login).ok()??;
        transport_size_limit(&profile.transport).map(|(n, who)| (n, who.to_string()))
    }

    async fn submit(&self, s: Submission) -> Result<String, String> {
        let profile = self.store.profile_by_login(&s.login).map_err(|e| e.to_string())?.ok_or("profil inconnu")?;
        // « Forcer l'expéditeur » : l'identité du profil remplace ce que le logiciel met dans From (et dans l'enveloppe).
        // En-têtes avec accents bruts (Sage écrit l'objet en Windows-1252) : recodés en RFC 2047 pour que l'objet arrive intact.
        let donnees = mimeinfo::encoder_en_tetes(&s.data);
        let (data, mail_from) = if profile.force_sender && profile.sender_email.contains('@') {
            (mimeinfo::rewrite_from(&donnees, profile.sender_name.as_deref(), &profile.sender_email), profile.sender_email.clone())
        } else {
            (donnees, s.mail_from)
        };
        // Copie cachée systématique : destinataires d'enveloppe supplémentaires (personne ne les voit). Un profil Graph lit ses destinataires dans
        // le message lui-même, il reçoit donc un en-tête Bcc à la place.
        let mut recipients = s.recipients;
        let extra: Vec<String> = profile.bcc.iter().filter(|b| b.contains('@') && !recipients.iter().any(|r| r.eq_ignore_ascii_case(b))).cloned().collect();
        let data = if !extra.is_empty() && matches!(profile.transport, TransportConfig::Graph { .. }) { graph::prepend_header(&data, "Bcc", &extra.join(", ")) } else { data };
        recipients.extend(extra);
        let info = mimeinfo::inspect(&data);
        let id = self
            .store
            .insert_message(
                &NewMessage {
                    profile_id: profile.id.clone(),
                    mail_from,
                    recipients,
                    subject: info.subject,
                    header_from: info.from,
                    message_id: info.message_id,
                    attachments: info.attachments,
                    raw: data,
                    copy_required: profile.copy.is_some(),
                },
                (self.clock)(),
            )
            .map_err(|e| e.to_string())?;
        self.wake.notify_one();
        Ok(id.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::*;
    use crate::secrets::MemorySecrets;
    use crate::worker::system_clock;

    fn backend(copy: bool, enabled: bool) -> QueueBackend {
        let store = Arc::new(Store::open_in_memory().unwrap());
        store
            .upsert_profile(&Profile {
                id: "p1".into(),
                name: "P".into(),
                smtp_login: "Contact@Example.Test".into(),
                transport: TransportConfig::Smtp { host: "h".into(), port: 587, security: SmtpSecurity::StartTls, username: "u".into(), secret_ref: "r".into() },
                sender_email: "s@example.test".into(),
                sender_name: None,
                force_sender: false,
                bcc: vec![],
                daily_limit: None,
                copy: copy.then(|| CopyConfig { account_id: "a".into(), mailbox: "m@example.test".into() }),
                enabled,
            })
            .unwrap();
        let secrets = Arc::new(MemorySecrets::default());
        secrets.set(&local_secret_key("p1"), "pw-123").unwrap();
        QueueBackend { store, secrets, wake: Arc::new(Notify::new()), clock: system_clock() }
    }

    #[tokio::test]
    async fn authentication_uses_the_profile_secret_and_login_is_case_insensitive() {
        let b = backend(false, true);
        assert!(b.authenticate("contact@example.test", "pw-123").await);
        assert!(!b.authenticate("contact@example.test", "pw-124").await);
        assert!(!b.authenticate("someone@example.test", "pw-123").await);
        assert!(!backend(false, false).authenticate("contact@example.test", "pw-123").await, "disabled profile");
        // Une connexion réussie est mémorisée, une connexion échouée ne l'est pas.
        assert!(b.store.get_setting("last_login/p1").unwrap().is_some());
        let b2 = backend(false, true);
        assert!(!b2.authenticate("contact@example.test", "wrong").await);
        assert!(b2.store.get_setting("last_login/p1").unwrap().is_none());
    }

    #[tokio::test]
    async fn submission_is_queued_with_metadata_and_copy_flag() {
        let b = backend(true, true);
        let raw = b"From: Billing <billing@example.test>\r\nSubject: Invoice 9\r\nMessage-ID: <z@example.test>\r\n\r\nhello".to_vec();
        let id = b
            .submit(Submission { login: "contact@example.test".into(), mail_from: "billing@example.test".into(), recipients: vec!["c@example.test".into()], data: raw })
            .await
            .unwrap();
        let m = b.store.get_message(id.parse().unwrap()).unwrap().unwrap();
        assert_eq!(m.subject, "Invoice 9");
        assert_eq!(m.header_from, "billing@example.test");
        assert_eq!(m.copy_status, CopyStatus::Pending);
        assert_eq!(m.transport_status, TransportStatus::Queued);
    }

    #[tokio::test]
    async fn un_objet_avec_accent_brut_de_sage_est_stocke_recode_et_lisible() {
        let b = backend(true, true);
        // Sage écrit l'objet en Windows-1252 (octet 0xE8), le corps est déclaré iso-8859-1.
        let raw = b"From: Billing <billing@example.test>\r\nSUBJECT: Derni\xe8re relance - Facture en attente FB7620\r\nContent-Type: text/plain; charset=\"iso-8859-1\"\r\nContent-Transfer-Encoding: 8bit\r\n\r\nPi\xe8ce jointe".to_vec();
        let id = b.submit(Submission { login: "contact@example.test".into(), mail_from: "billing@example.test".into(), recipients: vec!["c@example.test".into()], data: raw }).await.unwrap();
        let m = b.store.get_message(id.parse().unwrap()).unwrap().unwrap();
        assert_eq!(m.subject, "Dernière relance - Facture en attente FB7620", "l'historique affiche le bon objet");
        let stocke = b.store.raw_message(m.id).unwrap().unwrap();
        let fin_tete = stocke.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
        assert!(stocke[..fin_tete].is_ascii(), "ce qui part au fournisseur a des en-têtes ASCII purs");
        assert!(stocke.ends_with(b"\r\n\r\nPi\xe8ce jointe"), "le corps n'est pas modifié");
    }

    #[tokio::test]
    async fn force_sender_rewrites_the_from_header_and_the_envelope() {
        let b = backend(false, true);
        let mut p = b.store.get_profile("p1").unwrap().unwrap();
        p.force_sender = true;
        p.sender_email = "documents@example.test".into();
        p.sender_name = Some("Billing".into());
        b.store.upsert_profile(&p).unwrap();
        let raw = b"From: someone@elsewhere.test\r\nSubject: Invoice\r\n\r\nhello".to_vec();
        let id = b.submit(Submission { login: "contact@example.test".into(), mail_from: "someone@elsewhere.test".into(), recipients: vec!["c@example.test".into()], data: raw }).await.unwrap();
        let m = b.store.get_message(id.parse().unwrap()).unwrap().unwrap();
        assert_eq!(m.mail_from, "documents@example.test");
        assert_eq!(m.header_from, "documents@example.test");
        let stored = String::from_utf8(b.store.raw_message(m.id).unwrap().unwrap()).unwrap();
        assert!(stored.contains("Reply-To: someone@elsewhere.test") && stored.ends_with("\r\n\r\nhello"), "{stored}");
    }

    #[tokio::test]
    async fn bcc_is_added_to_the_envelope_only_and_never_twice() {
        let b = backend(false, true);
        let mut p = b.store.get_profile("p1").unwrap().unwrap();
        p.bcc = vec!["archive@example.test".into(), "C@example.test".into(), "not-an-address".into()];
        b.store.upsert_profile(&p).unwrap();
        let raw = b"From: a@example.test\r\nSubject: S\r\n\r\nbody".to_vec();
        let id = b.submit(Submission { login: "contact@example.test".into(), mail_from: "a@example.test".into(), recipients: vec!["c@example.test".into()], data: raw.clone() }).await.unwrap();
        let m = b.store.get_message(id.parse().unwrap()).unwrap().unwrap();
        assert_eq!(m.recipients, ["c@example.test", "archive@example.test"], "already-present address skipped, invalid one ignored");
        assert_eq!(b.store.raw_message(m.id).unwrap().unwrap(), raw, "no Bcc header leaks the copy for an SMTP transport");
    }

    #[tokio::test]
    async fn bcc_becomes_a_header_for_a_graph_profile() {
        let b = backend(false, true);
        let mut p = b.store.get_profile("p1").unwrap().unwrap();
        p.transport = TransportConfig::Graph { account_id: "a".into(), mailbox: "m@example.test".into(), mode: crate::model::GraphSendMode::SendAs };
        p.bcc = vec!["archive@example.test".into()];
        b.store.upsert_profile(&p).unwrap();
        let id = b.submit(Submission { login: "contact@example.test".into(), mail_from: "a@example.test".into(), recipients: vec!["c@example.test".into()], data: b"Subject: S\r\n\r\nbody".to_vec() }).await.unwrap();
        let raw = String::from_utf8(b.store.raw_message(id.parse().unwrap()).unwrap().unwrap()).unwrap();
        assert!(raw.starts_with("Bcc: archive@example.test\r\n"), "{raw}");
    }

    #[test]
    fn constant_time_compare() {
        assert!(constant_time_eq("abc", "abc"));
        assert!(!constant_time_eq("abc", "abd"));
        assert!(!constant_time_eq("abc", "abcd"));
    }
}
