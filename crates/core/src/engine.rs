//! The engine ties everything together: store, secrets, local SMTP server, send worker, Microsoft 365 accounts.
//! The Tauri shell only forwards UI commands to it.

use std::collections::{HashMap, VecDeque};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};

use crate::backend::{local_secret_key, QueueBackend};
use crate::brevo;
use crate::graph::{GraphArchiver, GraphClient, GraphTransport, MeInfo, TokenProvider};
use crate::model::*;
use crate::oauth::{self, OAuthConfig, OAuthError};
use crate::providers::{Archiver, ProviderError, Providers, Transport};
use crate::secrets::{generate_password, random_token, SecretStore};
use crate::smtp::{self, Diagnostics, ListenerSpec, ServerHandle, ServerOptions};
use crate::smtp_out::SmtpOut;
use crate::store::Store;
use crate::worker::{system_clock, Clock, Worker};
use crate::{export, tls, trust};

// ---------------------------------------------------------------------------------------------- settings

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Listen on 587 (STARTTLS). Sage's port list offers 465 and 587.
    pub listen_587: bool,
    /// Listen on 465 (implicit TLS).
    pub listen_465: bool,
    /// Listen on 25 (STARTTLS), for software that only knows the historical port.
    pub listen_25: bool,
    /// Entra application (client) ID of the public client used for Microsoft 365 sign-in.
    pub client_id: String,
    pub tenant: String,
    /// Raw MIME is dropped after this many days (history keeps the metadata). 0 = keep forever.
    pub purge_days: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Self { listen_587: true, listen_465: true, listen_25: false, client_id: String::new(), tenant: "organizations".into(), purge_days: 90 }
    }
}

/// Port overrides (tests use port 0 for ephemeral ports).
#[derive(Debug, Clone, Copy)]
pub struct Ports {
    pub submission: u16,
    pub smtps: u16,
    pub smtp: u16,
}
impl Default for Ports {
    fn default() -> Self {
        Self { submission: 587, smtps: 465, smtp: 25 }
    }
}

pub struct EngineConfig {
    pub data_dir: PathBuf,
    pub secrets: Arc<dyn SecretStore>,
    pub ports: Ports,
    /// Overridable for tests.
    pub graph_base: String,
    pub authority: String,
}

impl EngineConfig {
    pub fn new(data_dir: PathBuf, secrets: Arc<dyn SecretStore>) -> Self {
        Self { data_dir, secrets, ports: Ports::default(), graph_base: crate::graph::GRAPH_BASE.into(), authority: oauth::DEFAULT_AUTHORITY.into() }
    }
}

// ---------------------------------------------------------------------------------------------- diagnostics

/// Ring buffer of the SMTP dialogue (content-free by construction, see `smtp`).
#[derive(Default)]
pub struct DiagBuffer {
    lines: Mutex<VecDeque<String>>,
    enabled: AtomicBool,
}

impl DiagBuffer {
    pub fn set_enabled(&self, on: bool) {
        self.enabled.store(on, Ordering::Relaxed);
    }
    pub fn enabled(&self) -> bool {
        self.enabled.load(Ordering::Relaxed)
    }
    pub fn lines(&self) -> Vec<String> {
        self.lines.lock().map(|l| l.iter().cloned().collect()).unwrap_or_default()
    }
    pub fn clear(&self) {
        if let Ok(mut l) = self.lines.lock() {
            l.clear();
        }
    }
}

impl Diagnostics for DiagBuffer {
    fn event(&self, line: &str) {
        if !self.enabled() {
            return;
        }
        if let Ok(mut l) = self.lines.lock() {
            if l.len() >= 1000 {
                l.pop_front();
            }
            l.push_back(format!("{} {line}", crate::time::iso((system_clock())())));
        }
    }
}

// ---------------------------------------------------------------------------------------------- M365 accounts

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct M365Data {
    pub client_id: String,
    pub tenant: String,
    pub address: String,
    pub display_name: String,
    pub upn: String,
    pub aliases: Vec<String>,
    /// Delegated / shared mailboxes added by the user and verified by a probe.
    pub mailboxes: Vec<String>,
}

impl M365Data {
    pub fn all_mailboxes(&self) -> Vec<String> {
        std::iter::once(self.address.clone()).chain(self.aliases.iter().cloned()).chain(self.mailboxes.iter().cloned()).collect()
    }
}

fn refresh_key(account_id: &str) -> String {
    format!("m365/{account_id}/refresh-token")
}

/// Access tokens for connected Microsoft 365 accounts: cached in memory, refreshed from the stored refresh token.
pub struct M365Tokens {
    http: reqwest::Client,
    store: Arc<Store>,
    secrets: Arc<dyn SecretStore>,
    authority: String,
    cache: Mutex<HashMap<String, (String, i64)>>,
    clock: Clock,
}

#[async_trait]
impl TokenProvider for M365Tokens {
    async fn access_token(&self, account_id: &str) -> Result<String, ProviderError> {
        let now = (self.clock)();
        if let Some((tok, exp)) = self.cache.lock().ok().and_then(|c| c.get(account_id).cloned()) {
            if exp - now > 120 {
                return Ok(tok);
            }
        }
        let account = self.store.get_account(account_id).ok().flatten().ok_or_else(|| ProviderError::Permanent("Microsoft 365 account no longer exists".into()))?;
        let data: M365Data = serde_json::from_value(account.data).map_err(|e| ProviderError::Permanent(format!("corrupt account data: {e}")))?;
        let rt = self.secrets.get(&refresh_key(account_id)).ok_or_else(|| ProviderError::Permanent("Microsoft 365 account is not connected: reconnect it in the Accounts tab".into()))?;
        let cfg = OAuthConfig { authority: self.authority.clone(), ..OAuthConfig::m365(&data.client_id, &data.tenant) };
        match oauth::refresh(&self.http, &cfg, &rt, now).await {
            Ok(t) => {
                if let Some(new_rt) = &t.refresh_token {
                    let _ = self.secrets.set(&refresh_key(account_id), new_rt);
                }
                if let Ok(mut c) = self.cache.lock() {
                    c.insert(account_id.to_string(), (t.access_token.clone(), t.expires_at));
                }
                Ok(t.access_token)
            }
            Err(OAuthError::ReauthRequired) => Err(ProviderError::Permanent("Microsoft 365 sign-in expired or revoked: reconnect the account in the Accounts tab".into())),
            Err(OAuthError::Failed(e)) => Err(ProviderError::Temporary(format!("Microsoft 365 token refresh failed: {e}"))),
        }
    }
}

struct StaticToken(String);
#[async_trait]
impl TokenProvider for StaticToken {
    async fn access_token(&self, _: &str) -> Result<String, ProviderError> {
        Ok(self.0.clone())
    }
}

// ---------------------------------------------------------------------------------------------- providers

struct RealProviders {
    store: Arc<Store>,
    secrets: Arc<dyn SecretStore>,
    graph: Arc<GraphClient>,
}

impl RealProviders {
    fn m365(&self, account_id: &str) -> Result<M365Data, ProviderError> {
        let a = self.store.get_account(account_id).ok().flatten().ok_or_else(|| ProviderError::Permanent("Microsoft 365 account no longer exists".into()))?;
        serde_json::from_value(a.data).map_err(|e| ProviderError::Permanent(format!("corrupt account data: {e}")))
    }
    fn secret(&self, key: &str) -> Result<String, ProviderError> {
        self.secrets.get(key).ok_or_else(|| ProviderError::Permanent("a credential is missing from the secret store: edit the profile and enter it again".into()))
    }
}

impl Providers for RealProviders {
    fn transport(&self, profile: &Profile) -> Result<Box<dyn Transport>, ProviderError> {
        match &profile.transport {
            TransportConfig::Smtp { host, port, security, username, secret_ref } => {
                let password = if username.is_empty() { String::new() } else { self.secret(secret_ref)? };
                Ok(Box::new(SmtpOut { host: host.clone(), port: *port, security: *security, username: username.clone(), password, extract_id: false }))
            }
            TransportConfig::Brevo { smtp_login, smtp_secret_ref, .. } => Ok(Box::new(SmtpOut::brevo(smtp_login, &self.secret(smtp_secret_ref)?))),
            TransportConfig::Graph { account_id, mailbox, mode } => {
                let data = self.m365(account_id)?;
                Ok(Box::new(GraphTransport { client: self.graph.clone(), account_id: account_id.clone(), mailbox: mailbox.clone(), mode: *mode, signed_in: data.address }))
            }
        }
    }

    fn archiver(&self, copy: &CopyConfig) -> Result<Box<dyn Archiver>, ProviderError> {
        self.m365(&copy.account_id)?;
        Ok(Box::new(GraphArchiver { client: self.graph.clone(), account_id: copy.account_id.clone(), mailbox: copy.mailbox.clone() }))
    }
}

// ---------------------------------------------------------------------------------------------- engine

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum ConnectState {
    Pending,
    Done { account_id: String, address: String },
    Failed { message: String },
}

#[derive(Debug, Clone, Serialize)]
pub struct ListenerStatus {
    pub label: String,
    pub address: Option<String>,
    pub error: Option<String>,
}

/// Secrets typed in the profile form. `None` keeps the stored value.
#[derive(Debug, Default, Deserialize)]
pub struct ProfileSecrets {
    pub smtp_password: Option<String>,
    pub brevo_smtp_key: Option<String>,
    pub brevo_api_key: Option<String>,
}

pub struct Engine {
    pub store: Arc<Store>,
    pub secrets: Arc<dyn SecretStore>,
    pub diag: Arc<DiagBuffer>,
    pub data_dir: PathBuf,
    pub ca_path: PathBuf,
    clock: Clock,
    http: reqwest::Client,
    tokens: Arc<M365Tokens>,
    graph: Arc<GraphClient>,
    wake: Arc<tokio::sync::Notify>,
    smtp: Mutex<Option<ServerHandle>>,
    listeners: Mutex<Vec<ListenerStatus>>,
    tls: Arc<tokio_rustls::rustls::ServerConfig>,
    ports: Ports,
    connects: Mutex<HashMap<String, ConnectState>>,
    authority: String,
}

#[derive(Debug, thiserror::Error)]
pub enum EngineError {
    #[error("{0}")]
    Invalid(String),
    #[error("{0}")]
    Other(String),
}
impl From<crate::store::StoreError> for EngineError {
    fn from(e: crate::store::StoreError) -> Self {
        match e {
            crate::store::StoreError::NotFound => EngineError::Invalid("nothing to do for this message in its current state".into()),
            e => EngineError::Other(e.to_string()),
        }
    }
}
type Res<T> = Result<T, EngineError>;
fn invalid<T>(m: &str) -> Res<T> {
    Err(EngineError::Invalid(m.into()))
}

/// A synthetic message for a profile: same shape as what Sage would submit.
pub fn test_message(p: &Profile, to: &str, now: i64) -> NewMessage {
    let from = &p.sender_email;
    let lines = [
        format!("From: {from}"),
        format!("To: {to}"),
        format!("Subject: MailBridge test ({})", p.name),
        format!("Date: {}", crate::time::iso(now)),
        format!("Message-ID: <test-{}@mailbridge.local>", random_token(8)),
        "MIME-Version: 1.0".to_string(),
        "Content-Type: text/plain; charset=utf-8".to_string(),
        String::new(),
        format!("This is a test message sent by MailBridge (profile {}).", p.name),
        String::new(),
    ];
    let raw = lines.join("\r\n");
    let info = crate::mimeinfo::inspect(raw.as_bytes());
    NewMessage { profile_id: p.id.clone(), mail_from: from.clone(), recipients: vec![to.into()], subject: info.subject, header_from: info.from, message_id: info.message_id, attachments: 0, raw: raw.into_bytes(), copy_required: p.copy.is_some() }
}

impl Engine {
    /// Opens the database, issues the certificates, starts the worker and the SMTP listeners.
    pub async fn start(cfg: EngineConfig) -> Res<Arc<Engine>> {
        std::fs::create_dir_all(&cfg.data_dir).map_err(|e| EngineError::Other(e.to_string()))?;
        let store = Arc::new(Store::open(&cfg.data_dir.join("mailbridge.db"))?);
        let material = tls::load_or_create(&cfg.data_dir.join("tls")).map_err(|e| EngineError::Other(e.to_string()))?;
        let clock = system_clock();
        let http = reqwest::Client::builder().timeout(Duration::from_secs(60)).build().map_err(|e| EngineError::Other(e.to_string()))?;
        let tokens = Arc::new(M365Tokens { http: http.clone(), store: store.clone(), secrets: cfg.secrets.clone(), authority: cfg.authority.clone(), cache: Mutex::new(HashMap::new()), clock: clock.clone() });
        let graph = Arc::new(GraphClient { http: http.clone(), base: cfg.graph_base.clone(), tokens: tokens.clone() });
        let providers = Arc::new(RealProviders { store: store.clone(), secrets: cfg.secrets.clone(), graph: graph.clone() });
        let worker = Arc::new(Worker { store: store.clone(), providers, wake: Arc::new(tokio::sync::Notify::new()), clock: clock.clone() });
        let wake = worker.wake.clone();
        worker.spawn();

        let engine = Arc::new(Engine {
            store,
            secrets: cfg.secrets,
            diag: Arc::new(DiagBuffer::default()),
            data_dir: cfg.data_dir,
            ca_path: material.ca_path,
            clock,
            http,
            tokens,
            graph,
            wake,
            smtp: Mutex::new(None),
            listeners: Mutex::new(vec![]),
            tls: material.server_config,
            ports: cfg.ports,
            connects: Mutex::new(HashMap::new()),
            authority: cfg.authority,
        });
        engine.restart_listeners().await;
        if let Ok(s) = engine.settings() {
            if s.purge_days > 0 {
                let _ = engine.store.purge_raw((engine.clock)() - i64::from(s.purge_days) * 86_400);
            }
        }
        Ok(engine)
    }

    // ---- settings and listeners

    pub fn settings(&self) -> Res<Settings> {
        Ok(self.store.get_setting("settings")?.and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default())
    }

    pub async fn save_settings(&self, s: Settings) -> Res<Vec<ListenerStatus>> {
        self.store.set_setting("settings", &serde_json::to_string(&s).map_err(|e| EngineError::Other(e.to_string()))?)?;
        Ok(self.restart_listeners().await)
    }

    pub fn listeners(&self) -> Vec<ListenerStatus> {
        self.listeners.lock().map(|l| l.clone()).unwrap_or_default()
    }

    async fn restart_listeners(&self) -> Vec<ListenerStatus> {
        if let Some(old) = self.smtp.lock().ok().and_then(|mut g| g.take()) {
            old.shutdown();
            drop(old);
            tokio::time::sleep(Duration::from_millis(50)).await; // let the sockets close before rebinding
        }
        let s = self.settings().unwrap_or_default();
        let lo = |port: u16| SocketAddr::from(([127, 0, 0, 1], port));
        let mut specs = vec![];
        let mut labels = vec![];
        if s.listen_587 {
            specs.push(ListenerSpec { addr: lo(self.ports.submission), implicit_tls: false });
            labels.push("587 · STARTTLS");
        }
        if s.listen_465 {
            specs.push(ListenerSpec { addr: lo(self.ports.smtps), implicit_tls: true });
            labels.push("465 · TLS");
        }
        if s.listen_25 {
            specs.push(ListenerSpec { addr: lo(self.ports.smtp), implicit_tls: false });
            labels.push("25 · STARTTLS");
        }
        let backend = Arc::new(QueueBackend { store: self.store.clone(), secrets: self.secrets.clone(), wake: self.wake.clone(), clock: self.clock.clone() });
        let opts = ServerOptions { tls: Some(self.tls.clone()), ..Default::default() };
        let handle = smtp::start(&specs, opts, backend, self.diag.clone()).await;
        let status: Vec<ListenerStatus> = handle
            .bound
            .iter()
            .zip(labels)
            .map(|((_, r), label)| match r {
                Ok(a) => ListenerStatus { label: label.into(), address: Some(a.to_string()), error: None },
                Err(e) => ListenerStatus { label: label.into(), address: None, error: Some(e.clone()) },
            })
            .collect();
        if let Ok(mut g) = self.smtp.lock() {
            *g = Some(handle);
        }
        if let Ok(mut l) = self.listeners.lock() {
            *l = status.clone();
        }
        status
    }

    // ---- profiles

    pub fn local_password(&self, profile_id: &str) -> Option<String> {
        self.secrets.get(&local_secret_key(profile_id))
    }

    pub fn regenerate_local_password(&self, profile_id: &str) -> Res<String> {
        if self.store.get_profile(profile_id)?.is_none() {
            return invalid("unknown profile");
        }
        let pw = generate_password();
        self.secrets.set(&local_secret_key(profile_id), &pw).map_err(EngineError::Other)?;
        Ok(pw)
    }

    /// Creates or updates a profile. An empty `id` creates one (and generates its local SMTP password).
    pub fn save_profile(&self, mut p: Profile, sec: ProfileSecrets) -> Res<Profile> {
        p.name = p.name.trim().to_string();
        p.smtp_login = p.smtp_login.trim().to_string();
        p.sender_email = p.sender_email.trim().to_string();
        if p.name.is_empty() {
            return invalid("the profile needs a name");
        }
        if p.smtp_login.is_empty() || p.smtp_login.contains(char::is_whitespace) {
            return invalid("the local SMTP login must not be empty or contain spaces");
        }
        if !p.sender_email.contains('@') {
            return invalid("the sender address looks invalid");
        }
        let is_new = p.id.is_empty();
        if is_new {
            p.id = random_token(9);
        }
        let id = p.id.clone();
        match &mut p.transport {
            TransportConfig::Smtp { host, port, username, secret_ref, .. } => {
                if host.trim().is_empty() || *port == 0 {
                    return invalid("SMTP server and port are required");
                }
                *secret_ref = format!("smtp/{id}");
                if let Some(pw) = &sec.smtp_password {
                    self.secrets.set(secret_ref, pw).map_err(EngineError::Other)?;
                } else if !username.is_empty() && self.secrets.get(secret_ref).is_none() {
                    return invalid("enter the SMTP password");
                }
            }
            TransportConfig::Brevo { smtp_login, smtp_secret_ref, api_secret_ref } => {
                if smtp_login.trim().is_empty() {
                    return invalid("enter the Brevo SMTP login");
                }
                *smtp_secret_ref = format!("brevo-smtp/{id}");
                if let Some(k) = &sec.brevo_smtp_key {
                    self.secrets.set(smtp_secret_ref, k).map_err(EngineError::Other)?;
                } else if self.secrets.get(smtp_secret_ref).is_none() {
                    return invalid("enter the Brevo SMTP key");
                }
                match &sec.brevo_api_key {
                    Some(k) if !k.is_empty() => {
                        let r = format!("brevo-api/{id}");
                        self.secrets.set(&r, k).map_err(EngineError::Other)?;
                        *api_secret_ref = Some(r);
                    }
                    Some(_) => {
                        if let Some(r) = api_secret_ref.take() {
                            let _ = self.secrets.delete(&r);
                        }
                    }
                    None => {}
                }
            }
            TransportConfig::Graph { account_id, mailbox, mode } => {
                let data = self.m365_data(account_id)?;
                if !data.all_mailboxes().iter().any(|m| m.eq_ignore_ascii_case(mailbox)) {
                    return invalid("this mailbox is not known for the selected account: add it in the Accounts tab first");
                }
                // Sending from a delegated mailbox is never "own mailbox": it needs Send As or Send on Behalf.
                if *mode == GraphSendMode::Own && !data.address.eq_ignore_ascii_case(mailbox) && !data.aliases.iter().any(|a| a.eq_ignore_ascii_case(mailbox)) {
                    *mode = GraphSendMode::SendAs;
                }
                if p.copy.is_some() {
                    return invalid("a Microsoft 365 profile already saves into Sent Items: the extra copy is only for other transports");
                }
            }
        }
        if let Some(c) = &p.copy {
            let data = self.m365_data(&c.account_id)?;
            if !data.all_mailboxes().iter().any(|m| m.eq_ignore_ascii_case(&c.mailbox)) {
                return invalid("the copy mailbox is not known for the selected account: add it in the Accounts tab first");
            }
        }
        self.store.upsert_profile(&p).map_err(|e| match e {
            crate::store::StoreError::Db(rusqlite::Error::SqliteFailure(f, _)) if f.code == rusqlite::ErrorCode::ConstraintViolation => EngineError::Invalid("another profile already uses this SMTP login".into()),
            e => EngineError::Other(e.to_string()),
        })?;
        if is_new || self.secrets.get(&local_secret_key(&id)).is_none() {
            self.secrets.set(&local_secret_key(&id), &generate_password()).map_err(EngineError::Other)?;
        }
        Ok(p)
    }

    pub fn delete_profile(&self, id: &str) -> Res<()> {
        self.store.delete_profile(id)?;
        for key in [local_secret_key(id), format!("smtp/{id}"), format!("brevo-smtp/{id}"), format!("brevo-api/{id}")] {
            let _ = self.secrets.delete(&key);
        }
        Ok(())
    }

    /// Queues a synthetic message through the normal pipeline (transport, then copy if configured).
    pub fn enqueue_test(&self, profile_id: &str, to: &str) -> Res<i64> {
        let p = self.store.get_profile(profile_id)?.ok_or_else(|| EngineError::Invalid("unknown profile".into()))?;
        if !to.contains('@') {
            return invalid("enter a valid test recipient");
        }
        let id = self.store.insert_message(&test_message(&p, to, (self.clock)()), (self.clock)())?;
        self.wake.notify_one();
        Ok(id)
    }

    // ---- history actions

    pub fn resend(&self, id: i64) -> Res<()> {
        self.store.resend_transport(id, (self.clock)(), true)?;
        self.wake.notify_one();
        Ok(())
    }

    pub fn redo_copy(&self, id: i64) -> Res<()> {
        self.store.redo_copy(id, (self.clock)())?;
        self.wake.notify_one();
        Ok(())
    }

    pub fn history_csv(&self, profile_id: Option<&str>, text: Option<&str>) -> Res<String> {
        Ok(export::messages_csv(&self.store.list_messages(profile_id, text, 100_000)?))
    }

    /// Looks up the Brevo delivery status of a message (needs the profile's API key).
    pub async fn refresh_brevo_status(&self, id: i64) -> Res<Option<String>> {
        let m = self.store.get_message(id)?.ok_or_else(|| EngineError::Invalid("unknown message".into()))?;
        let p = self.store.get_profile(&m.profile_id)?.ok_or_else(|| EngineError::Invalid("unknown profile".into()))?;
        let TransportConfig::Brevo { api_secret_ref: Some(r), .. } = &p.transport else {
            return invalid("this profile has no Brevo API key: add one to see delivery statuses");
        };
        let Some(pid) = m.provider_message_id else { return invalid("this message has no Brevo message id yet") };
        let key = self.secrets.get(r).ok_or_else(|| EngineError::Invalid("the Brevo API key is missing: edit the profile".into()))?;
        let status = brevo::message_status(&self.http, brevo::API_BASE, &key, &pid).await.map_err(EngineError::Other)?;
        if let Some(s) = &status {
            self.store.set_provider_status(id, s)?;
        }
        Ok(status)
    }

    // ---- Microsoft 365 accounts

    pub fn m365_data(&self, account_id: &str) -> Res<M365Data> {
        let a = self.store.get_account(account_id)?.ok_or_else(|| EngineError::Invalid("unknown Microsoft 365 account".into()))?;
        serde_json::from_value(a.data).map_err(|e| EngineError::Other(e.to_string()))
    }

    /// Starts a browser sign-in. Returns `(attempt_id, url_to_open)`; poll `connect_state(attempt_id)`.
    pub async fn connect_m365_begin(self: &Arc<Self>) -> Res<(String, String)> {
        let s = self.settings()?;
        if s.client_id.trim().is_empty() {
            return invalid("enter the Entra application (client) ID in Settings first (see docs/entra-app-registration.md)");
        }
        let cfg = OAuthConfig { authority: self.authority.clone(), ..OAuthConfig::m365(s.client_id.trim(), s.tenant.trim()) };
        let pending = oauth::begin(&cfg).await.map_err(|e| EngineError::Other(e.to_string()))?;
        let url = pending.auth_url.clone();
        let attempt = random_token(9);
        self.connects.lock().map_err(|_| EngineError::Other("lock".into()))?.insert(attempt.clone(), ConnectState::Pending);
        let (me, attempt_id) = (self.clone(), attempt.clone());
        tokio::spawn(async move {
            let result = me.finish_connect(cfg, pending).await;
            let state = match result {
                Ok((account_id, address)) => ConnectState::Done { account_id, address },
                Err(message) => ConnectState::Failed { message },
            };
            if let Ok(mut c) = me.connects.lock() {
                c.insert(attempt_id, state);
            }
        });
        Ok((attempt, url))
    }

    async fn finish_connect(&self, cfg: OAuthConfig, pending: oauth::PendingAuth) -> Result<(String, String), String> {
        let code = pending.wait_for_code(Duration::from_secs(300)).await?;
        let now = (self.clock)();
        let tokens = oauth::exchange_code(&self.http, &cfg, &code, now).await.map_err(|e| e.to_string())?;
        let refresh = tokens.refresh_token.clone().ok_or("Microsoft did not return a refresh token (is the offline_access permission granted?)")?;
        let one_shot = GraphClient { http: self.http.clone(), base: self.graph.base.clone(), tokens: Arc::new(StaticToken(tokens.access_token.clone())) };
        let me: MeInfo = one_shot.me("tmp").await.map_err(|e| e.to_string())?;
        // Reconnecting the same user updates the existing account (and keeps its delegated mailboxes).
        let existing = self.store.list_accounts().map_err(|e| e.to_string())?.into_iter().find(|a| a.kind == "m365" && serde_json::from_value::<M365Data>(a.data.clone()).map(|d| d.upn.eq_ignore_ascii_case(&me.user_principal_name)).unwrap_or(false));
        let (id, mailboxes) = match &existing {
            Some(a) => (a.id.clone(), serde_json::from_value::<M365Data>(a.data.clone()).map(|d| d.mailboxes).unwrap_or_default()),
            None => (format!("m365-{}", random_token(6)), vec![]),
        };
        let data = M365Data { client_id: cfg.client_id.clone(), tenant: cfg.tenant.clone(), address: me.address.clone(), display_name: me.display_name.clone(), upn: me.user_principal_name.clone(), aliases: me.aliases.clone(), mailboxes };
        self.secrets.set(&refresh_key(&id), &refresh).map_err(|e| e.to_string())?;
        if let Ok(mut c) = self.tokens.cache.lock() {
            c.remove(&id);
        }
        self.store.upsert_account(&Account { id: id.clone(), kind: "m365".into(), label: format!("{} ({})", me.display_name, me.address), data: serde_json::to_value(&data).map_err(|e| e.to_string())? }).map_err(|e| e.to_string())?;
        Ok((id, me.address))
    }

    pub fn connect_state(&self, attempt: &str) -> Option<ConnectState> {
        self.connects.lock().ok()?.get(attempt).cloned()
    }

    /// Adds a delegated / shared mailbox after probing it (reads its Sent Items folder).
    pub async fn add_mailbox(&self, account_id: &str, address: &str) -> Res<()> {
        let address = address.trim();
        if !address.contains('@') {
            return invalid("enter a valid mailbox address");
        }
        let mut data = self.m365_data(account_id)?;
        if data.all_mailboxes().iter().any(|m| m.eq_ignore_ascii_case(address)) {
            return invalid("this mailbox is already listed");
        }
        self.graph.probe_mailbox(account_id, address).await.map_err(|e| EngineError::Invalid(e.to_string()))?;
        data.mailboxes.push(address.to_string());
        let a = self.store.get_account(account_id)?.ok_or_else(|| EngineError::Invalid("unknown account".into()))?;
        self.store.upsert_account(&Account { data: serde_json::to_value(&data).map_err(|e| EngineError::Other(e.to_string()))?, ..a })?;
        Ok(())
    }

    pub fn remove_mailbox(&self, account_id: &str, address: &str) -> Res<()> {
        let mut data = self.m365_data(account_id)?;
        let in_use = self.store.list_profiles()?.iter().any(|p| {
            matches!(&p.transport, TransportConfig::Graph { account_id: a, mailbox, .. } if a == account_id && mailbox.eq_ignore_ascii_case(address))
                || p.copy.as_ref().is_some_and(|c| c.account_id == account_id && c.mailbox.eq_ignore_ascii_case(address))
        });
        if in_use {
            return invalid("a profile still uses this mailbox");
        }
        data.mailboxes.retain(|m| !m.eq_ignore_ascii_case(address));
        let a = self.store.get_account(account_id)?.ok_or_else(|| EngineError::Invalid("unknown account".into()))?;
        self.store.upsert_account(&Account { data: serde_json::to_value(&data).map_err(|e| EngineError::Other(e.to_string()))?, ..a })?;
        Ok(())
    }

    /// Re-probes a mailbox and reports the explicit reason when it fails (missing right, wrong address...).
    pub async fn probe_mailbox(&self, account_id: &str, address: &str) -> Res<()> {
        self.graph.probe_mailbox(account_id, address).await.map_err(|e| EngineError::Invalid(e.to_string()))
    }

    /// Explicit user action: sends a test message from a mailbox.
    pub async fn send_mailbox_test(&self, account_id: &str, mailbox: &str, to: &str) -> Res<()> {
        self.graph.send_test(account_id, mailbox, to).await.map_err(|e| EngineError::Invalid(e.to_string()))
    }

    pub fn disconnect_account(&self, account_id: &str) -> Res<()> {
        let in_use = self.store.list_profiles()?.iter().any(|p| matches!(&p.transport, TransportConfig::Graph { account_id: a, .. } if a == account_id) || p.copy.as_ref().is_some_and(|c| c.account_id == account_id));
        if in_use {
            return invalid("a profile still uses this account: change or delete it first");
        }
        self.store.delete_account(account_id)?;
        let _ = self.secrets.delete(&refresh_key(account_id));
        Ok(())
    }

    /// Whether the account can still obtain a token (false = reconnect needed).
    pub async fn account_connected(&self, account_id: &str) -> bool {
        self.tokens.access_token(account_id).await.is_ok()
    }

    // ---- certificate

    pub fn ca_installed(&self) -> (bool, bool) {
        (trust::is_installed(trust::Scope::CurrentUser), trust::is_installed(trust::Scope::LocalMachine))
    }

    pub fn install_ca(&self, machine: bool) -> Res<()> {
        trust::install(&self.ca_path, if machine { trust::Scope::LocalMachine } else { trust::Scope::CurrentUser }).map_err(EngineError::Other)
    }
}
