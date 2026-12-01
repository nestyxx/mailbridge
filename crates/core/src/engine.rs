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
    /// Also listen on the local network (private addresses only), with a certificate that names this computer.
    pub listen_network: bool,
    /// Entra application (client) ID of the public client used for Microsoft 365 sign-in.
    pub client_id: String,
    pub tenant: String,
    /// Raw MIME is dropped after this many days (history keeps the metadata). 0 = keep forever.
    pub purge_days: u32,
    /// Port of the STARTTLS listener (587 by default).
    pub port_submission: u16,
    /// Port of the implicit-TLS listener (465 by default).
    pub port_smtps: u16,
    /// Port of the optional historical listener (25 by default).
    pub port_smtp: u16,
    /// Desktop notification when a delivery or a copy fails.
    pub notify_failures: bool,
    /// Morning desktop notification summarising the last 24 hours.
    pub daily_summary: bool,
    /// Local hour (0-23) from which the summary is shown, once a day.
    pub summary_hour: u8,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            listen_587: true,
            listen_465: true,
            listen_25: false,
            listen_network: false,
            client_id: String::new(),
            tenant: "organizations".into(),
            purge_days: 90,
            port_submission: 587,
            port_smtps: 465,
            port_smtp: 25,
            notify_failures: true,
            daily_summary: true,
            summary_hour: 8,
        }
    }
}

/// Minimum delay between two background lookups of the same message at Brevo, by age: events arrive within a minute or
/// two, then change rarely (an open, much later a click). Keeps the API usage far below Brevo's rate limits.
pub fn brevo_gap(age_secs: i64, status: Option<&str>) -> i64 {
    let gap = match age_secs {
        a if a < 600 => 120,
        a if a < 3_600 => 300,
        a if a < 86_400 => 1_800,
        _ => 10_800,
    };
    // A message already read only waits for a possible click: no need to ask often.
    if status == Some("opened") {
        gap.max(1_800)
    } else {
        gap
    }
}

/// A profile close to, or at, its 24-hour sending limit.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct QuotaAlert {
    pub profile: String,
    pub used: u32,
    pub limit: u32,
    pub reached: bool,
}

/// What happened during the last 24 hours.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct DaySummary {
    pub sent: u32,
    pub failed: u32,
    pub copy_failed: u32,
    pub bounced: u32,
    pub queued: u32,
}

/// What `export_config` writes and `import_config` reads.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConfigExport {
    pub format: u32,
    pub exported_at: String,
    pub settings: Settings,
    pub profiles: Vec<Profile>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct ImportReport {
    pub added: Vec<String>,
    pub skipped: Vec<String>,
    /// Imported but disabled until their secrets / accounts are entered.
    pub to_complete: Vec<String>,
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
    /// Fixed ports (tests use port 0 for ephemeral ports). `None`: the ports come from the settings.
    pub ports: Option<Ports>,
    /// Overridable for tests.
    pub graph_base: String,
    pub authority: String,
}

impl EngineConfig {
    pub fn new(data_dir: PathBuf, secrets: Arc<dyn SecretStore>) -> Self {
        Self { data_dir, secrets, ports: None, graph_base: crate::graph::GRAPH_BASE.into(), authority: oauth::DEFAULT_AUTHORITY.into() }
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

impl M365Tokens {
    /// For developer tools (examples) that need a token provider without starting the whole engine.
    pub fn new(store: Arc<Store>, secrets: Arc<dyn SecretStore>) -> Self {
        Self { http: reqwest::Client::new(), store, secrets, authority: oauth::DEFAULT_AUTHORITY.into(), cache: Mutex::new(HashMap::new()), clock: system_clock() }
    }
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

/// The certificate authority the server currently relies on (local, or network when listening on the network).
#[derive(Debug, Clone)]
pub struct CaInfo {
    pub path: PathBuf,
    pub subject: String,
}

/// What other computers need to know to reach this server.
#[derive(Debug, Clone, Serialize)]
pub struct NetworkInfo {
    pub hostname: Option<String>,
    pub addresses: Vec<String>,
}

/// Outcome of one step of "test the connection".
#[derive(Debug, Clone, Serialize)]
pub struct CheckResult {
    pub label: String,
    pub ok: bool,
    pub detail: String,
}

pub struct Engine {
    pub store: Arc<Store>,
    pub secrets: Arc<dyn SecretStore>,
    pub diag: Arc<DiagBuffer>,
    pub data_dir: PathBuf,
    ca_local: CaInfo,
    ca: Mutex<CaInfo>,
    clock: Clock,
    http: reqwest::Client,
    tokens: Arc<M365Tokens>,
    graph: Arc<GraphClient>,
    wake: Arc<tokio::sync::Notify>,
    smtp: Mutex<Option<ServerHandle>>,
    listeners: Mutex<Vec<ListenerStatus>>,
    tls: Arc<tokio_rustls::rustls::ServerConfig>,
    ports: Option<Ports>,
    paused: Arc<AtomicBool>,
    connects: Mutex<HashMap<String, ConnectState>>,
    authority: String,
    brevo_error: Mutex<Option<String>>,
    /// When each message was last looked up at Brevo (the background refresh asks less and less often as a message ages).
    brevo_checked: Mutex<HashMap<i64, i64>>,
    /// No background lookup before this instant (set when Brevo answers "rate limit reached").
    brevo_backoff_until: std::sync::atomic::AtomicI64,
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

/// Same as [`test_message`] with a binary attachment of `kb` kilobytes (for realistic tests of invoices with a PDF).
pub fn test_message_with_attachment(p: &Profile, to: &str, now: i64, kb: usize) -> NewMessage {
    use base64::Engine as _;
    let mut m = test_message(p, to, now);
    let boundary = format!("mb-{}", random_token(6));
    let data = base64::engine::general_purpose::STANDARD.encode(vec![b'x'; kb * 1024]);
    let wrapped: Vec<&str> = data.as_bytes().chunks(76).map(|c| std::str::from_utf8(c).unwrap_or("")).collect();
    let (head, _) = String::from_utf8_lossy(&m.raw).split_once("\r\n\r\n").map(|(h, b)| (h.to_string(), b.to_string())).unwrap_or_default();
    let head: Vec<&str> = head.lines().filter(|l| !l.to_ascii_lowercase().starts_with("content-type:")).collect();
    let raw = format!(
        "{}\r\nContent-Type: multipart/mixed; boundary=\"{boundary}\"\r\n\r\n--{boundary}\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nTest message with a {kb} KB attachment.\r\n--{boundary}\r\nContent-Type: application/octet-stream; name=\"facture-test.bin\"\r\nContent-Disposition: attachment; filename=\"facture-test.bin\"\r\nContent-Transfer-Encoding: base64\r\n\r\n{}\r\n--{boundary}--\r\n",
        head.join("\r\n"),
        wrapped.join("\r\n")
    );
    let info = crate::mimeinfo::inspect(raw.as_bytes());
    m.attachments = info.attachments;
    m.raw = raw.into_bytes();
    m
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
        let paused = Arc::new(AtomicBool::new(store.get_setting("paused")?.as_deref() == Some("1")));
        let worker = Arc::new(Worker { store: store.clone(), providers, wake: Arc::new(tokio::sync::Notify::new()), clock: clock.clone(), paused: paused.clone() });
        let wake = worker.wake.clone();
        worker.spawn();

        let engine = Arc::new(Engine {
            store,
            secrets: cfg.secrets,
            diag: Arc::new(DiagBuffer::default()),
            data_dir: cfg.data_dir,
            ca: Mutex::new(CaInfo { path: material.ca_path.clone(), subject: material.ca_subject.clone() }),
            ca_local: CaInfo { path: material.ca_path, subject: material.ca_subject },
            clock,
            http,
            tokens,
            graph,
            wake,
            smtp: Mutex::new(None),
            listeners: Mutex::new(vec![]),
            tls: material.server_config,
            ports: cfg.ports,
            paused,
            connects: Mutex::new(HashMap::new()),
            authority: cfg.authority,
            brevo_error: Mutex::new(None),
            brevo_checked: Mutex::new(HashMap::new()),
            brevo_backoff_until: std::sync::atomic::AtomicI64::new(0),
        });
        engine.restart_listeners().await;
        // Delivery statuses of Brevo messages are refreshed in the background (Brevo reports events a minute or two late).
        let bg = engine.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_secs(15)).await;
            loop {
                bg.poll_brevo_statuses().await;
                tokio::time::sleep(Duration::from_secs(120)).await;
            }
        });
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
        let enabled: Vec<(bool, u16, &str)> = vec![(s.listen_587, s.port_submission, "STARTTLS"), (s.listen_465, s.port_smtps, "TLS"), (s.listen_25, s.port_smtp, "historique")];
        for (on, port, name) in &enabled {
            if *on && *port == 0 {
                return invalid(&format!("the {name} port must be between 1 and 65535"));
            }
        }
        if s.listen_network && !enabled.iter().any(|(on, _, _)| *on) {
            return invalid("enable at least one listener to listen on the network");
        }
        let used: Vec<u16> = enabled.iter().filter(|(on, _, _)| *on).map(|(_, p, _)| *p).collect();
        if (1..used.len()).any(|i| used[..i].contains(&used[i])) {
            return invalid("two listeners cannot use the same port");
        }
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
        let bind_ip: [u8; 4] = if s.listen_network { [0, 0, 0, 0] } else { [127, 0, 0, 1] };
        let lo = |port: u16| SocketAddr::from((bind_ip, port));
        let (p_sub, p_smtps, p_smtp) = match self.ports {
            Some(p) => (p.submission, p.smtps, p.smtp),
            None => (s.port_submission, s.port_smtps, s.port_smtp),
        };
        let mut specs = vec![];
        let mut kinds = vec![];
        if s.listen_587 {
            specs.push(ListenerSpec { addr: lo(p_sub), implicit_tls: false });
            kinds.push("STARTTLS");
        }
        if s.listen_465 {
            specs.push(ListenerSpec { addr: lo(p_smtps), implicit_tls: true });
            kinds.push("TLS");
        }
        if s.listen_25 {
            specs.push(ListenerSpec { addr: lo(p_smtp), implicit_tls: false });
            kinds.push("STARTTLS");
        }
        let backend = Arc::new(QueueBackend { store: self.store.clone(), secrets: self.secrets.clone(), wake: self.wake.clone(), clock: self.clock.clone() });
        // On the network the server presents a certificate that names this computer, signed by the network CA.
        let (tls, ca) = if s.listen_network {
            match tls::load_or_create_network(&self.data_dir.join("tls")) {
                Ok(m) => (m.server_config, CaInfo { path: m.ca_path, subject: m.ca_subject }),
                Err(e) => {
                    self.diag.event(&format!("network certificate unavailable, falling back to the local one: {e}"));
                    (self.tls.clone(), self.ca_local.clone())
                }
            }
        } else {
            (self.tls.clone(), self.ca_local.clone())
        };
        if let Ok(mut g) = self.ca.lock() {
            *g = ca;
        }
        let peer_filter = if s.listen_network { smtp::PeerFilter::PrivateOnly } else { smtp::PeerFilter::Any };
        let opts = ServerOptions { tls: Some(tls), peer_filter, ..Default::default() };
        let handle = smtp::start(&specs, opts, backend, self.diag.clone()).await;
        let status: Vec<ListenerStatus> = handle
            .bound
            .iter()
            .zip(kinds)
            .map(|((spec, r), kind)| match r {
                Ok(a) => ListenerStatus { label: format!("{} · {kind}", a.port()), address: Some(a.to_string()), error: None },
                Err(e) => ListenerStatus { label: format!("{} · {kind}", spec.addr.port()), address: None, error: Some(e.clone()) },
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

    // ---- pause

    pub fn paused(&self) -> bool {
        self.paused.load(Ordering::Relaxed)
    }

    /// Pauses or resumes sending. Messages keep being accepted from the software and queued; nothing leaves while paused.
    pub fn set_paused(&self, on: bool) -> Res<()> {
        self.store.set_setting("paused", if on { "1" } else { "0" })?;
        self.paused.store(on, Ordering::Relaxed);
        self.wake.notify_one();
        Ok(())
    }

    // ---- configuration export / import (no secrets)

    /// The profiles and settings as pretty JSON. Secrets (local passwords, SMTP / API keys, tokens) are never included.
    pub fn export_config(&self) -> Res<String> {
        let doc = ConfigExport { format: 1, exported_at: crate::time::iso((self.clock)()), settings: self.settings()?, profiles: self.store.list_profiles()? };
        serde_json::to_string_pretty(&doc).map_err(|e| EngineError::Other(e.to_string()))
    }

    /// Imports profiles and settings. Existing SMTP logins are skipped. Imported profiles get a new local password and are
    /// created **disabled** when they need a secret or an account that this installation does not have yet.
    pub async fn import_config(&self, json: &str) -> Res<ImportReport> {
        let doc: ConfigExport = serde_json::from_str(json).map_err(|e| EngineError::Invalid(format!("not a MailBridge configuration file: {e}")))?;
        if doc.format != 1 {
            return invalid("unsupported configuration file version");
        }
        let mut report = ImportReport::default();
        let existing = self.store.list_profiles()?;
        for mut p in doc.profiles {
            if existing.iter().any(|e| e.smtp_login.eq_ignore_ascii_case(&p.smtp_login)) {
                report.skipped.push(p.name);
                continue;
            }
            p.id = random_token(9);
            let id = p.id.clone();
            let mut incomplete;
            match &mut p.transport {
                TransportConfig::Smtp { username, secret_ref, .. } => {
                    *secret_ref = format!("smtp/{id}");
                    incomplete = !username.is_empty();
                }
                TransportConfig::Brevo { smtp_secret_ref, api_secret_ref, .. } => {
                    *smtp_secret_ref = format!("brevo-smtp/{id}");
                    *api_secret_ref = None;
                    incomplete = true;
                }
                TransportConfig::Graph { account_id, .. } => {
                    incomplete = self.store.get_account(account_id)?.is_none();
                }
            }
            if p.copy.as_ref().is_some_and(|c| self.store.get_account(&c.account_id).ok().flatten().is_none()) {
                incomplete = true;
            }
            if incomplete {
                p.enabled = false;
                report.to_complete.push(p.name.clone());
            }
            self.store.upsert_profile(&p)?;
            self.secrets.set(&local_secret_key(&id), &generate_password()).map_err(EngineError::Other)?;
            report.added.push(p.name);
        }
        let mut settings = doc.settings;
        // The Entra client id and tenant are kept when the file has none (a file exported before they were configured).
        let current = self.settings()?;
        if settings.client_id.is_empty() {
            settings.client_id = current.client_id;
            settings.tenant = current.tenant;
        }
        self.save_settings(settings).await?;
        Ok(report)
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

    /// Sets the local SMTP password chosen by the user, for software whose configuration is shared between several
    /// computers (Sage 50): every computer running MailBridge must then use the same login and password.
    pub fn set_local_password(&self, profile_id: &str, password: &str) -> Res<()> {
        if self.store.get_profile(profile_id)?.is_none() {
            return invalid("unknown profile");
        }
        let n = password.chars().count();
        if n < 8 {
            return invalid("the password must have at least 8 characters");
        }
        if n > 128 {
            return invalid("the password is too long (128 characters at most)");
        }
        if password.chars().any(|c| c.is_control()) {
            return invalid("the password cannot contain control characters");
        }
        if password.trim() != password {
            return invalid("the password cannot start or end with a space");
        }
        self.secrets.set(&local_secret_key(profile_id), password).map_err(EngineError::Other)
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
        p.bcc = p.bcc.iter().flat_map(|b| b.split([',', ';'])).map(|b| b.trim().to_string()).filter(|b| !b.is_empty()).collect();
        if let Some(bad) = p.bcc.iter().find(|b| !b.contains('@') || b.contains(char::is_whitespace)) {
            return invalid(&format!("the blind copy address {bad:?} looks invalid"));
        }
        p.daily_limit = p.daily_limit.filter(|n| *n > 0);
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

    // ---- connection test

    /// "Test the connection" of a profile as typed in the form (secrets left empty fall back to the stored ones): connects and
    /// authenticates to the transport and checks access to the archive mailbox. Sends nothing.
    pub async fn test_transport(&self, p: Profile, sec: ProfileSecrets) -> Vec<CheckResult> {
        let id = p.id.clone();
        let stored = |prefix: &str| if id.is_empty() { None } else { self.secrets.get(&format!("{prefix}/{id}")) };
        let result = |label: &str, r: Result<String, String>| match r {
            Ok(detail) => CheckResult { label: label.into(), ok: true, detail },
            Err(detail) => CheckResult { label: label.into(), ok: false, detail },
        };
        let mut out = vec![];
        match &p.transport {
            TransportConfig::Smtp { host, port, security, username, .. } => {
                let password = sec.smtp_password.clone().or_else(|| stored("smtp")).unwrap_or_default();
                let t = SmtpOut { host: host.clone(), port: *port, security: *security, username: username.clone(), password, extract_id: false };
                let msg = if username.is_empty() { "connexion établie (sans authentification)" } else { "connexion et authentification réussies" };
                out.push(result(&format!("Serveur SMTP {host}:{port}"), t.test().await.map(|_| msg.to_string()).map_err(|e| e.to_string())));
            }
            TransportConfig::Brevo { smtp_login, .. } => {
                match sec.brevo_smtp_key.clone().or_else(|| stored("brevo-smtp")) {
                    Some(key) => out.push(result("Brevo (SMTP)", SmtpOut::brevo(smtp_login, &key).test().await.map(|_| "connexion et authentification réussies".to_string()).map_err(|e| e.to_string()))),
                    None => out.push(result("Brevo (SMTP)", Err("saisissez la clé SMTP pour tester".into()))),
                }
                if let Some(api) = sec.brevo_api_key.clone().filter(|k| !k.is_empty()).or_else(|| stored("brevo-api")) {
                    out.push(result("Brevo (clé API)", brevo::check_api_key(&self.http, brevo::API_BASE, &api).await.map(|e| format!("clé valable, compte {e}"))));
                }
            }
            TransportConfig::Graph { account_id, mailbox, .. } => {
                out.push(result(&format!("Microsoft 365 : {mailbox}"), self.graph.probe_mailbox(account_id, mailbox).await.map(|_| "accès à la boîte vérifié".to_string()).map_err(|e| e.to_string())));
            }
        }
        if let Some(c) = &p.copy {
            out.push(result(&format!("Archivage : {}", c.mailbox), self.graph.probe_mailbox(&c.account_id, &c.mailbox).await.map(|_| "accès aux Éléments envoyés vérifié".to_string()).map_err(|e| e.to_string())));
        }
        out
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
        match brevo::message_status(&self.http, brevo::API_BASE, &key, &pid).await {
            Ok(status) => {
                self.set_brevo_error(None);
                if let Some(s) = &status {
                    self.store.set_provider_status(id, s)?;
                }
                Ok(status)
            }
            Err(e) => {
                self.set_brevo_error(Some(e.clone()));
                Err(EngineError::Other(e))
            }
        }
    }

    fn set_brevo_error(&self, e: Option<String>) {
        if let Ok(mut g) = self.brevo_error.lock() {
            *g = e;
        }
    }

    /// Why Brevo statuses cannot be refreshed right now (IP not authorised, bad key...), if that is the case.
    pub fn brevo_error(&self) -> Option<String> {
        self.brevo_error.lock().ok().and_then(|g| g.clone())
    }

    /// One pass of the background refresh: messages delivered through Brevo whose status may still change. A message is asked
    /// about often while it is young and rarely afterwards ([`brevo_gap`]); a rate limit from Brevo pauses everything for a while
    /// without any alarm (it is not an error of the account).
    pub async fn poll_brevo_statuses(&self) {
        const FINAL: [&str; 7] = ["clicked", "hard bounce", "invalid address", "blocked", "marked as spam", "unsubscribed", "error"];
        let now = (self.clock)();
        if now < self.brevo_backoff_until.load(Ordering::Relaxed) {
            return;
        }
        let Ok(messages) = self.store.list_sent_since(now - 3 * 86_400) else { return };
        let Ok(profiles) = self.store.list_profiles() else { return };
        let mut keys: HashMap<String, Option<String>> = HashMap::new();
        let mut done = 0;
        for m in messages {
            let status = m.provider_status.as_deref();
            if status.is_some_and(|s| FINAL.contains(&s)) {
                continue;
            }
            let age = now - m.sent_at.unwrap_or(m.received_at);
            // A message that was opened more than a day ago is not worth asking about for a click any more.
            if status == Some("opened") && age > 86_400 {
                continue;
            }
            let last = self.brevo_checked.lock().ok().and_then(|g| g.get(&m.id).copied()).unwrap_or(0);
            if now - last < brevo_gap(age, status) {
                continue;
            }
            let Some(p) = profiles.iter().find(|p| p.id == m.profile_id) else { continue };
            let TransportConfig::Brevo { api_secret_ref: Some(r), .. } = &p.transport else { continue };
            let key = keys.entry(p.id.clone()).or_insert_with(|| self.secrets.get(r)).clone();
            let (Some(key), Some(pid)) = (key, m.provider_message_id.clone()) else { continue };
            if let Ok(mut g) = self.brevo_checked.lock() {
                g.insert(m.id, now);
            }
            match brevo::message_status(&self.http, brevo::API_BASE, &key, &pid).await {
                Ok(status) => {
                    self.set_brevo_error(None);
                    if let Some(st) = status {
                        if m.provider_status.as_deref() != Some(st.as_str()) {
                            let _ = self.store.set_provider_status(m.id, &st);
                        }
                    }
                }
                Err(e) if e.contains("rate limit") => {
                    // Not an account problem: wait, quietly.
                    self.brevo_backoff_until.store(now + 15 * 60, Ordering::Relaxed);
                    self.set_brevo_error(None);
                    return;
                }
                Err(e) => {
                    self.set_brevo_error(Some(e));
                    return; // the same error would repeat for every message
                }
            }
            done += 1;
            if done >= 20 {
                return;
            }
            tokio::time::sleep(Duration::from_millis(700)).await;
        }
    }

    /// When Sage (or any client) last authenticated with this profile's local login.
    pub fn last_login(&self, profile_id: &str) -> Option<i64> {
        self.store.get_setting(&format!("last_login/{profile_id}")).ok().flatten().and_then(|v| v.parse().ok())
    }

    /// Profiles that crossed 80 % or 100 % of their 24-hour limit since the last call (each level is announced once; the
    /// level is forgotten when the usage drops below it, so the next climb is announced again).
    pub fn quota_alerts(&self) -> Vec<QuotaAlert> {
        let now = (self.clock)();
        let mut out = Vec::new();
        for p in self.store.list_profiles().unwrap_or_default() {
            let Some(limit) = p.daily_limit.filter(|l| *l > 0) else { continue };
            let used = self.store.sent_times_since(&p.id, now - 86_400).map(|v| v.len() as u32).unwrap_or(0);
            let level: u8 = if used >= limit { 2 } else if u64::from(used) * 100 >= u64::from(limit) * 80 { 1 } else { 0 };
            let key = format!("quota/{}", p.id);
            let before: u8 = self.store.get_setting(&key).ok().flatten().and_then(|v| v.parse().ok()).unwrap_or(0);
            if level != before {
                let _ = self.store.set_setting(&key, &level.to_string());
            }
            if level > before {
                out.push(QuotaAlert { profile: p.name.clone(), used, limit, reached: level == 2 });
            }
        }
        out
    }

    /// Counts for the last 24 hours (by reception time).
    pub fn day_summary(&self) -> DaySummary {
        let since = (self.clock)() - 86_400;
        let mut d = DaySummary::default();
        for m in self.store.list_messages(None, None, 100_000).unwrap_or_default().into_iter().take_while(|m| m.received_at >= since) {
            match m.transport_status {
                TransportStatus::Sent => d.sent += 1,
                TransportStatus::Failed => d.failed += 1,
                _ => d.queued += 1,
            }
            if m.transport_status == TransportStatus::Sent && m.copy_status == CopyStatus::Failed {
                d.copy_failed += 1;
            }
            if matches!(m.provider_status.as_deref(), Some("hard bounce" | "invalid address" | "blocked" | "marked as spam")) {
                d.bounced += 1;
            }
        }
        d
    }

    /// The morning summary, once per local day, from `summary_hour` on, and only when there was something to report.
    /// `local_hour` / `local_date` come from the caller (the engine has no time-zone knowledge).
    pub fn summary_due(&self, local_hour: u32, local_date: &str) -> Option<DaySummary> {
        let s = self.settings().ok()?;
        if !s.daily_summary || local_hour < u32::from(s.summary_hour.min(23)) {
            return None;
        }
        if self.store.get_setting("summary/last_date").ok().flatten().as_deref() == Some(local_date) {
            return None;
        }
        let _ = self.store.set_setting("summary/last_date", local_date);
        let d = self.day_summary();
        (d != DaySummary::default()).then_some(d)
    }

    /// Failures the user has not been told about yet (for desktop notifications).
    pub fn take_failures(&self) -> Vec<MessageRecord> {
        self.store.take_unnotified_failures().unwrap_or_default()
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

    /// Path and name of the authority in use (the network one when listening on the network).
    pub fn ca(&self) -> CaInfo {
        self.ca.lock().map(|c| c.clone()).unwrap_or_else(|_| self.ca_local.clone())
    }

    pub fn ca_path(&self) -> PathBuf {
        self.ca().path
    }

    pub fn ca_installed(&self) -> (bool, bool) {
        let ca = self.ca();
        (trust::is_installed(trust::Scope::CurrentUser, &ca.subject), trust::is_installed(trust::Scope::LocalMachine, &ca.subject))
    }

    /// This computer's name and private address, to type into the other computers' software.
    pub fn network_info(&self) -> NetworkInfo {
        let (hostname, ips) = tls::lan_identity();
        NetworkInfo { hostname, addresses: ips.iter().map(|i| i.to_string()).collect() }
    }

    /// Copies the certificate authority in use to `dir` as `mailbridge-ca.crt` (to install on the other computers).
    pub fn export_ca(&self, dir: &std::path::Path) -> Res<PathBuf> {
        let dest = dir.join("mailbridge-ca.crt");
        std::fs::copy(self.ca_path(), &dest).map_err(|e| EngineError::Other(e.to_string()))?;
        Ok(dest)
    }

    pub fn install_ca(&self, machine: bool) -> Res<()> {
        let ca = self.ca();
        trust::install(&ca.path, &ca.subject, if machine { trust::Scope::LocalMachine } else { trust::Scope::CurrentUser }).map_err(EngineError::Other)
    }
}

#[cfg(test)]
mod tests {
    use super::brevo_gap;

    #[test]
    fn brevo_lookups_slow_down_as_a_message_ages() {
        assert_eq!(brevo_gap(60, None), 120);
        assert_eq!(brevo_gap(1_800, Some("delivered")), 300);
        assert_eq!(brevo_gap(7_200, Some("delivered")), 1_800);
        assert_eq!(brevo_gap(3 * 86_400, None), 10_800);
        // Read already: only a click may follow, ask at most every 30 minutes even when young.
        assert_eq!(brevo_gap(60, Some("opened")), 1_800);
        let mut last = 0;
        for age in [0, 599, 600, 3_599, 3_600, 86_399, 86_400, 300_000] {
            let g = brevo_gap(age, None);
            assert!(g >= last, "the delay never shrinks with age");
            last = g;
        }
    }
}
