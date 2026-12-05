//! Le traitement d'envoi en deux étapes : l'étape 1 distribue (transport), l'étape 2 archive une copie dans les Éléments envoyés d'Exchange.
//! Chaque étape a ses propres tentatives et son propre statut ; l'étape 2 ne peut jamais provoquer un nouveau passage de l'étape 1.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use tokio::sync::Notify;
use tokio::task::JoinHandle;

use crate::model::MessageRecord;
use crate::providers::{backoff_seconds, ArchiveRequest, Outgoing, ProviderError, Providers};
use crate::store::Store;

pub type Clock = Arc<dyn Fn() -> i64 + Send + Sync>;

pub fn system_clock() -> Clock {
    Arc::new(|| std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0))
}

pub struct Worker {
    pub store: Arc<Store>,
    pub providers: Arc<dyn Providers>,
    pub wake: Arc<Notify>,
    pub clock: Clock,
    /// Tant que c'est vrai, rien n'est envoyé ni archivé ; les messages continuent d'être acceptés et mis en file.
    pub paused: Arc<AtomicBool>,
}

impl Worker {
    pub fn new(store: Arc<Store>, providers: Arc<dyn Providers>) -> Self {
        Self { store, providers, wake: Arc::new(Notify::new()), clock: system_clock(), paused: Arc::new(AtomicBool::new(false)) }
    }

    /// Tourne indéfiniment : vide la file, puis dort jusqu'à un réveil (nouveau message) ou quelques secondes (nouveaux essais à échéance).
    pub fn spawn(self: Arc<Self>) -> JoinHandle<()> {
        tokio::spawn(async move {
            let _ = self.store.recover_interrupted();
            loop {
                while self.process_once().await {}
                let _ = tokio::time::timeout(Duration::from_secs(5), self.wake.notified()).await;
            }
        })
    }

    /// Traite au plus un travail de transport et un travail de copie. Renvoie vrai si quelque chose a été traité.
    pub async fn process_once(&self) -> bool {
        if self.paused.load(Ordering::Relaxed) {
            return false;
        }
        let a = self.transport_job().await;
        let b = self.copy_job().await;
        a || b
    }

    fn retry_at(&self, attempts: i64, err: &ProviderError) -> Option<i64> {
        if err.is_temporary() {
            backoff_seconds(attempts).map(|s| (self.clock)() + s)
        } else {
            None
        }
    }

    async fn transport_job(&self) -> bool {
        let now = (self.clock)();
        let Ok(Some(m)) = self.store.claim_transport(now) else { return false };
        if let Some((until, why)) = self.limit_wait(&m, now) {
            let _ = self.store.defer_transport(m.id, until, &why);
            return true;
        }
        let outcome = self.deliver(&m).await;
        let _ = match outcome {
            Ok(id) => self.store.transport_succeeded(m.id, id.as_deref(), (self.clock)()),
            Err(e) => self.store.transport_failed(m.id, &e.to_string(), self.retry_at(m.transport_attempts, &e)),
        };
        true
    }

    /// Limite par profil sur 24 h glissantes : une fois atteinte, le message attend que la plus ancienne distribution comptée sorte de la fenêtre.
    fn limit_wait(&self, m: &MessageRecord, now: i64) -> Option<(i64, String)> {
        let profile = self.store.get_profile(&m.profile_id).ok().flatten()?;
        let limit = profile.daily_limit.filter(|n| *n > 0)? as usize;
        let times = self.store.sent_times_since(&profile.id, now - 86_400).ok()?;
        if times.len() < limit {
            return None;
        }
        let until = times[times.len() - limit] + 86_400;
        Some((until, format!("Limite atteinte ({limit} messages par 24 h) : reprise automatique")))
    }

    async fn deliver(&self, m: &MessageRecord) -> Result<Option<String>, ProviderError> {
        let raw = self.store.raw_message(m.id).ok().flatten().ok_or_else(|| ProviderError::Permanent("le contenu du message n'est plus disponible".into()))?;
        let profile = self.store.get_profile(&m.profile_id).ok().flatten().ok_or_else(|| ProviderError::Permanent("le profil d'envoi n'existe plus".into()))?;
        if !profile.enabled {
            return Err(ProviderError::Permanent("le profil d'envoi est désactivé".into()));
        }
        let transport = self.providers.transport(&profile)?;
        let out = Outgoing { mail_from: &m.mail_from, recipients: &m.recipients, raw: &raw };
        transport.send(&out).await.map(|o| o.provider_message_id)
    }

    async fn copy_job(&self) -> bool {
        let now = (self.clock)();
        let Ok(Some(m)) = self.store.claim_copy(now) else { return false };
        let outcome = self.archive(&m).await;
        let _ = match outcome {
            Ok(()) => self.store.copy_succeeded(m.id, (self.clock)()),
            Err(e) => self.store.copy_failed(m.id, &e.to_string(), self.retry_at(m.copy_attempts, &e)),
        };
        true
    }

    async fn archive(&self, m: &MessageRecord) -> Result<(), ProviderError> {
        let raw = self.store.raw_message(m.id).ok().flatten().ok_or_else(|| ProviderError::Permanent("le contenu du message n'est plus disponible".into()))?;
        let profile = self.store.get_profile(&m.profile_id).ok().flatten().ok_or_else(|| ProviderError::Permanent("le profil d'envoi n'existe plus".into()))?;
        let copy = profile.copy.ok_or_else(|| ProviderError::Permanent("la copie dans les Éléments envoyés n'est plus configurée".into()))?;
        let archiver = self.providers.archiver(&copy)?;
        archiver.archive(&ArchiveRequest { raw: &raw, sent_at: m.sent_at.unwrap_or(m.received_at) }).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::*;
    use crate::providers::{Archiver, SendOutcome, Transport};
    use async_trait::async_trait;
    use std::collections::VecDeque;
    use std::sync::atomic::{AtomicI64, Ordering};
    use std::sync::Mutex;

    type Script<T> = Arc<Mutex<VecDeque<Result<T, ProviderError>>>>;

    struct Fake {
        transport: Script<Option<String>>,
        archive: Script<()>,
        sends: Arc<Mutex<u32>>,
        archives: Arc<Mutex<Vec<i64>>>,
    }
    struct FakeTransport(Fake);
    struct FakeArchiver(Fake);

    impl Clone for Fake {
        fn clone(&self) -> Self {
            Self { transport: self.transport.clone(), archive: self.archive.clone(), sends: self.sends.clone(), archives: self.archives.clone() }
        }
    }

    #[async_trait]
    impl Transport for FakeTransport {
        async fn send(&self, _: &Outgoing<'_>) -> Result<SendOutcome, ProviderError> {
            *self.0.sends.lock().unwrap() += 1;
            self.0.transport.lock().unwrap().pop_front().expect("scripted transport result").map(|id| SendOutcome { provider_message_id: id })
        }
    }
    #[async_trait]
    impl Archiver for FakeArchiver {
        async fn archive(&self, req: &ArchiveRequest<'_>) -> Result<(), ProviderError> {
            self.0.archives.lock().unwrap().push(req.sent_at);
            self.0.archive.lock().unwrap().pop_front().expect("scripted archive result")
        }
    }
    impl Providers for Fake {
        fn transport(&self, _: &Profile) -> Result<Box<dyn Transport>, ProviderError> {
            Ok(Box::new(FakeTransport(self.clone())))
        }
        fn archiver(&self, _: &CopyConfig) -> Result<Box<dyn Archiver>, ProviderError> {
            Ok(Box::new(FakeArchiver(self.clone())))
        }
    }

    struct Rig {
        worker: Worker,
        fake: Fake,
        now: Arc<AtomicI64>,
        id: i64,
    }

    fn rig(copy: bool, transport: Vec<Result<Option<String>, ProviderError>>, archive: Vec<Result<(), ProviderError>>) -> Rig {
        let store = Arc::new(Store::open_in_memory().unwrap());
        store
            .upsert_profile(&Profile {
                id: "p".into(),
                name: "P".into(),
                smtp_login: "login@example.test".into(),
                transport: TransportConfig::Smtp { host: "h".into(), port: 587, security: SmtpSecurity::StartTls, username: "u".into(), secret_ref: "r".into() },
                sender_email: "s@example.test".into(),
                sender_name: None,
                force_sender: false,
                bcc: vec![],
                daily_limit: None,
                copy: copy.then(|| CopyConfig { account_id: "a".into(), mailbox: "box@example.test".into() }),
                enabled: true,
            })
            .unwrap();
        let id = store
            .insert_message(
                &NewMessage {
                    profile_id: "p".into(),
                    mail_from: "s@example.test".into(),
                    recipients: vec!["r@example.test".into()],
                    subject: "S".into(),
                    header_from: "s@example.test".into(),
                    message_id: "<m@x>".into(),
                    attachments: 0,
                    raw: b"Subject: S\r\n\r\nbody".to_vec(),
                    copy_required: copy,
                },
                1_000,
            )
            .unwrap();
        let fake = Fake {
            transport: Arc::new(Mutex::new(transport.into())),
            archive: Arc::new(Mutex::new(archive.into())),
            sends: Arc::new(Mutex::new(0)),
            archives: Arc::new(Mutex::new(vec![])),
        };
        let now = Arc::new(AtomicI64::new(1_000));
        let mut worker = Worker::new(store, Arc::new(fake.clone()));
        let n = now.clone();
        worker.clock = Arc::new(move || n.load(Ordering::SeqCst));
        Rig { worker, fake, now, id }
    }

    fn msg(r: &Rig) -> MessageRecord {
        r.worker.store.get_message(r.id).unwrap().unwrap()
    }

    #[tokio::test]
    async fn happy_path_sends_then_archives_once() {
        let r = rig(true, vec![Ok(Some("<prov@x>".into()))], vec![Ok(())]);
        while r.worker.process_once().await {}
        let m = msg(&r);
        assert_eq!((m.transport_status, m.copy_status), (TransportStatus::Sent, CopyStatus::Done));
        assert_eq!(m.provider_message_id.as_deref(), Some("<prov@x>"));
        assert_eq!(*r.fake.sends.lock().unwrap(), 1);
        assert_eq!(r.fake.archives.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn the_daily_limit_holds_messages_back_then_releases_them() {
        let r = rig(false, vec![Ok(None), Ok(None), Ok(None)], vec![]);
        let mut p = r.worker.store.get_profile("p").unwrap().unwrap();
        p.daily_limit = Some(2);
        r.worker.store.upsert_profile(&p).unwrap();
        let mk = |_t: i64| NewMessage { profile_id: "p".into(), mail_from: "s@example.test".into(), recipients: vec!["r@example.test".into()], subject: "S".into(), header_from: "s@example.test".into(), message_id: "<x@y>".into(), attachments: 0, raw: b"Subject: S\r\n\r\nb".to_vec(), copy_required: false };
        r.worker.store.insert_message(&mk(0), 1_000).unwrap();
        r.worker.store.insert_message(&mk(0), 1_000).unwrap();
        while r.worker.process_once().await {}
        assert_eq!(*r.fake.sends.lock().unwrap(), 2, "only two messages leave");
        let third = r.worker.store.list_messages(None, None, 10).unwrap().into_iter().filter(|m| m.transport_status == TransportStatus::Queued).count();
        assert_eq!(third, 1, "one message is held back");
        let held = r.worker.store.list_messages(None, None, 10).unwrap().into_iter().find(|m| m.transport_status == TransportStatus::Queued).unwrap();
        assert_eq!(held.transport_attempts, 0, "holding back is not an attempt");
        assert!(held.transport_error.unwrap().contains("Limite atteinte"));
        assert!(held.transport_next_at >= 1_000 + 86_400, "released once the oldest delivery is 24 h old");
        r.now.store(1_000 + 86_401, Ordering::SeqCst);
        while r.worker.process_once().await {}
        assert_eq!(*r.fake.sends.lock().unwrap(), 3, "released after 24 h");
    }

    #[tokio::test]
    async fn pausing_holds_everything_back_and_resuming_sends_exactly_once() {
        let r = rig(true, vec![Ok(None)], vec![Ok(())]);
        r.worker.paused.store(true, Ordering::Relaxed);
        assert!(!r.worker.process_once().await, "nothing is processed while paused");
        assert_eq!(msg(&r).transport_status, TransportStatus::Queued);
        assert_eq!(*r.fake.sends.lock().unwrap(), 0);
        r.worker.paused.store(false, Ordering::Relaxed);
        while r.worker.process_once().await {}
        let m = msg(&r);
        assert_eq!((m.transport_status, m.copy_status), (TransportStatus::Sent, CopyStatus::Done));
        assert_eq!(*r.fake.sends.lock().unwrap(), 1);
    }

    #[tokio::test]
    async fn temporary_failure_is_retried_after_backoff() {
        let r = rig(false, vec![Err(ProviderError::Temporary("greylisted".into())), Ok(None)], vec![]);
        assert!(r.worker.process_once().await);
        let m = msg(&r);
        assert_eq!(m.transport_status, TransportStatus::Queued);
        assert_eq!(m.transport_next_at, 1_060, "first retry after 1 minute");
        assert!(!r.worker.process_once().await, "not due yet");
        r.now.store(1_061, Ordering::SeqCst);
        assert!(r.worker.process_once().await);
        assert_eq!(msg(&r).transport_status, TransportStatus::Sent);
        assert_eq!(msg(&r).copy_status, CopyStatus::NotRequired);
    }

    #[tokio::test]
    async fn permanent_failure_fails_immediately_and_nothing_is_archived() {
        let r = rig(true, vec![Err(ProviderError::Permanent("550 no such user".into()))], vec![]);
        while r.worker.process_once().await {}
        let m = msg(&r);
        assert_eq!(m.transport_status, TransportStatus::Failed);
        assert!(m.transport_error.unwrap().contains("550"));
        assert!(r.fake.archives.lock().unwrap().is_empty(), "no copy of a message that was never sent");
    }

    #[tokio::test]
    async fn copy_failures_never_resend_the_message() {
        // La copie échoue à chaque fois, jusqu'à épuisement des tentatives ; l'utilisateur refait alors seulement la copie.
        let archive: Vec<_> = (0..7).map(|_| Err(ProviderError::Temporary("graph 503".into()))).chain([Ok(())]).collect();
        let r = rig(true, vec![Ok(None)], archive);
        for _ in 0..40 {
            r.now.fetch_add(50_000, Ordering::SeqCst); // saute tous les délais d'attente
            if !r.worker.process_once().await && msg(&r).copy_status == CopyStatus::Failed {
                break;
            }
        }
        let m = msg(&r);
        assert_eq!(m.copy_status, CopyStatus::Failed, "copy gave up after the backoff schedule");
        assert_eq!(m.transport_status, TransportStatus::Sent, "transport status untouched");
        assert_eq!(*r.fake.sends.lock().unwrap(), 1, "the recipient got exactly one message");

        // « Refaire seulement la copie ».
        r.worker.store.redo_copy(r.id, r.now.load(Ordering::SeqCst)).unwrap();
        while r.worker.process_once().await {}
        assert_eq!(msg(&r).copy_status, CopyStatus::Done);
        assert_eq!(*r.fake.sends.lock().unwrap(), 1, "still exactly one send");
    }

    #[tokio::test]
    async fn copy_keeps_the_original_send_time() {
        let r = rig(true, vec![Ok(None)], vec![Ok(())]);
        r.now.store(2_000, Ordering::SeqCst);
        assert!(r.worker.process_once().await);
        let sent_at = msg(&r).sent_at.unwrap();
        assert_eq!(*r.fake.archives.lock().unwrap(), vec![sent_at]);
    }

    #[tokio::test]
    async fn disabled_profile_fails_without_calling_the_provider() {
        let r = rig(false, vec![], vec![]);
        let mut p = r.worker.store.get_profile("p").unwrap().unwrap();
        p.enabled = false;
        r.worker.store.upsert_profile(&p).unwrap();
        while r.worker.process_once().await {}
        assert_eq!(msg(&r).transport_status, TransportStatus::Failed);
        assert_eq!(*r.fake.sends.lock().unwrap(), 0);
    }
}
