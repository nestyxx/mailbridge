//! Local SMTP submission server.
//!
//! Accepts mail from legacy software (Sage...) on 127.0.0.1: STARTTLS on the submission port, implicit TLS on the
//! SMTPS port. Authentication is mandatory (the login selects the sending profile). The diagnostic sink receives the
//! protocol dialogue (EHLO, STARTTLS, AUTH, MAIL FROM, SIZE...) but NEVER message content or passwords.

use std::io;
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use base64::Engine;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Semaphore;
use tokio::task::JoinHandle;
use tokio_rustls::rustls::ServerConfig;
use tokio_rustls::TlsAcceptor;

/// A message accepted from the client, ready to be queued.
#[derive(Debug, Clone)]
pub struct Submission {
    pub login: String,
    pub mail_from: String,
    pub recipients: Vec<String>,
    pub data: Vec<u8>,
}

#[async_trait]
pub trait Backend: Send + Sync {
    /// True if the local credentials are valid.
    async fn authenticate(&self, login: &str, password: &str) -> bool;
    /// Queues the message. `Err` makes the server answer with a temporary failure (451).
    async fn submit(&self, submission: Submission) -> Result<String, String>;
    /// Largest message the profile of this login can send, with the provider's name (None = no known limit).
    async fn size_limit(&self, _login: &str) -> Option<(usize, String)> {
        None
    }
}

pub trait Diagnostics: Send + Sync {
    fn event(&self, line: &str);
}

pub struct NoDiagnostics;
impl Diagnostics for NoDiagnostics {
    fn event(&self, _line: &str) {}
}

/// Who may connect. Listening on the local network never means listening to the Internet: in `PrivateOnly` mode only
/// loopback, private (10/8, 172.16/12, 192.168/16), link-local and unique-local peers are served.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PeerFilter {
    #[default]
    Any,
    PrivateOnly,
}

/// True for loopback, private, link-local and unique-local addresses.
pub fn is_private_peer(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_loopback() || v4.is_private() || v4.is_link_local(),
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return is_private_peer(IpAddr::V4(v4));
            }
            let first = v6.segments()[0];
            v6.is_loopback() || (first & 0xffc0) == 0xfe80 || (first & 0xfe00) == 0xfc00
        }
    }
}

impl PeerFilter {
    pub fn allows(self, ip: IpAddr) -> bool {
        self == PeerFilter::Any || is_private_peer(ip)
    }
}

pub struct ServerOptions {
    pub hostname: String,
    pub max_size: usize,
    pub tls: Option<Arc<ServerConfig>>,
    pub idle_timeout: Duration,
    pub peer_filter: PeerFilter,
}

impl Default for ServerOptions {
    fn default() -> Self {
        Self { hostname: "localhost".into(), max_size: 50 * 1024 * 1024, tls: None, idle_timeout: Duration::from_secs(300), peer_filter: PeerFilter::Any }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct ListenerSpec {
    pub addr: SocketAddr,
    /// TLS from the first byte (port 465) instead of STARTTLS (port 587).
    pub implicit_tls: bool,
}

pub struct ServerHandle {
    /// For each requested listener: the bound address, or the reason why it could not be bound.
    pub bound: Vec<(ListenerSpec, Result<SocketAddr, String>)>,
    tasks: Vec<JoinHandle<()>>,
}

impl ServerHandle {
    pub fn shutdown(&self) {
        for t in &self.tasks {
            t.abort();
        }
    }
}

impl Drop for ServerHandle {
    fn drop(&mut self) {
        self.shutdown();
    }
}

struct Ctx {
    opts: ServerOptions,
    backend: Arc<dyn Backend>,
    diag: Arc<dyn Diagnostics>,
}

/// Binds every listener and starts accepting. A listener that cannot bind (port in use...) is reported in
/// `ServerHandle::bound` and does not prevent the others from starting.
pub async fn start(listeners: &[ListenerSpec], opts: ServerOptions, backend: Arc<dyn Backend>, diag: Arc<dyn Diagnostics>) -> ServerHandle {
    let ctx = Arc::new(Ctx { opts, backend, diag });
    let limit = Arc::new(Semaphore::new(32));
    let mut bound = Vec::new();
    let mut tasks = Vec::new();
    for spec in listeners {
        match TcpListener::bind(spec.addr).await {
            Ok(listener) => {
                let local = listener.local_addr().unwrap_or(spec.addr);
                ctx.diag.event(&format!("listening on {local} implicit_tls={}", spec.implicit_tls));
                bound.push((*spec, Ok(local)));
                let (ctx, limit, implicit) = (ctx.clone(), limit.clone(), spec.implicit_tls);
                tasks.push(tokio::spawn(async move {
                    loop {
                        let Ok((tcp, peer)) = listener.accept().await else { continue };
                        let Ok(permit) = limit.clone().acquire_owned().await else { return };
                        let ctx = ctx.clone();
                        tokio::spawn(async move {
                            let _permit = permit;
                            let local_port = tcp.local_addr().map(|a| a.port()).unwrap_or(0);
                            ctx.diag.event(&format!("connection from {peer} on port {local_port}"));
                            if let Err(e) = connection(tcp, peer, implicit, &ctx).await {
                                ctx.diag.event(&format!("connection from {peer} ended with error: {e}"));
                            }
                        });
                    }
                }));
            }
            Err(e) => {
                ctx.diag.event(&format!("cannot listen on {}: {e}", spec.addr));
                bound.push((*spec, Err(e.to_string())));
            }
        }
    }
    ServerHandle { bound, tasks }
}

enum Outcome<S> {
    Done,
    StartTls(S),
}

async fn connection(tcp: TcpStream, peer: SocketAddr, implicit: bool, ctx: &Ctx) -> io::Result<()> {
    if !ctx.opts.peer_filter.allows(peer.ip()) {
        ctx.diag.event(&format!("connection from {} refused: not a local or private network address", peer.ip()));
        return Ok(());
    }
    if implicit {
        let Some(cfg) = ctx.opts.tls.clone() else {
            ctx.diag.event("implicit TLS listener but no certificate configured");
            return Ok(());
        };
        let tls = match TlsAcceptor::from(cfg).accept(tcp).await {
            Ok(t) => t,
            Err(e) => {
                ctx.diag.event(&format!("TLS handshake failed from {peer}: {e}"));
                return Ok(());
            }
        };
        ctx.diag.event("TLS handshake ok (implicit)");
        run(tls, peer, true, true, ctx).await?;
        return Ok(());
    }
    match run(tcp, peer, false, true, ctx).await? {
        Outcome::Done => Ok(()),
        Outcome::StartTls(tcp) => {
            let cfg = ctx.opts.tls.clone().expect("STARTTLS only offered with a certificate");
            match TlsAcceptor::from(cfg).accept(tcp).await {
                Ok(tls) => {
                    ctx.diag.event("STARTTLS handshake ok");
                    run(tls, peer, true, false, ctx).await?;
                }
                Err(e) => ctx.diag.event(&format!("STARTTLS handshake failed from {peer}: {e}")),
            }
            Ok(())
        }
    }
}

/// Reads one line (up to `limit` bytes). `Ok(None)` on EOF, error on timeout.
async fn read_line<S: AsyncRead + Unpin>(r: &mut BufReader<S>, limit: u64, idle: Duration) -> io::Result<Option<Vec<u8>>> {
    let mut buf = Vec::new();
    let n = tokio::time::timeout(idle, (&mut *r).take(limit).read_until(b'\n', &mut buf))
        .await
        .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "idle timeout"))??;
    if n == 0 {
        return Ok(None);
    }
    if !buf.ends_with(b"\n") {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "line too long"));
    }
    Ok(Some(buf))
}

async fn say<S: AsyncRead + AsyncWrite + Unpin>(r: &mut BufReader<S>, text: &str) -> io::Result<()> {
    // One single write per reply (and per multi-line reply, see `say_lines`): simple clients (Sage 50) read one reply
    // per read() call, so a reply split over several TCP segments / TLS records desynchronises them.
    let mut buf = Vec::with_capacity(text.len() + 2);
    buf.extend_from_slice(text.as_bytes());
    buf.extend_from_slice(b"\r\n");
    let w = r.get_mut();
    w.write_all(&buf).await?;
    w.flush().await
}

/// Multi-line reply (`250-a`, `250-b`, `250 c`) sent in one write.
async fn say_lines<S: AsyncRead + AsyncWrite + Unpin>(r: &mut BufReader<S>, code: &str, lines: &[String]) -> io::Result<()> {
    let mut buf = Vec::new();
    for (i, l) in lines.iter().enumerate() {
        buf.extend_from_slice(format!("{code}{}{l}\r\n", if i + 1 == lines.len() { ' ' } else { '-' }).as_bytes());
    }
    let w = r.get_mut();
    w.write_all(&buf).await?;
    w.flush().await
}

fn trim_eol(line: &[u8]) -> &[u8] {
    let l = line.strip_suffix(b"\n").unwrap_or(line);
    l.strip_suffix(b"\r").unwrap_or(l)
}

/// Extracts `<addr>` from the text after `FROM:` / `TO:`, plus the remaining parameters.
fn parse_path(rest: &str) -> Option<(String, String)> {
    let rest = rest.trim_start();
    let start = rest.find('<')?;
    let end = rest[start..].find('>')? + start;
    Some((rest[start + 1..end].trim().to_string(), rest[end + 1..].trim().to_string()))
}

fn domain_of(addr: &str) -> &str {
    addr.rsplit_once('@').map(|(_, d)| d).unwrap_or("(none)")
}

fn b64(s: &str) -> Option<String> {
    let bytes = base64::engine::general_purpose::STANDARD.decode(s.trim()).ok()?;
    String::from_utf8(bytes).ok()
}

async fn run<S>(io: S, peer: SocketAddr, tls_active: bool, greet: bool, ctx: &Ctx) -> io::Result<Outcome<S>>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let idle = ctx.opts.idle_timeout;
    let mut r = BufReader::new(io);
    if greet {
        say(&mut r, &format!("220 {} ESMTP MailBridge ready", ctx.opts.hostname)).await?;
    }
    let auth_allowed = tls_active || peer.ip().is_loopback();
    let mut login: Option<String> = None;
    let mut mail_from: Option<String> = None;
    let mut rcpts: Vec<String> = Vec::new();
    let mut bad = 0u32;
    let mut auth_failures = 0u32;

    loop {
        let Some(line) = read_line(&mut r, 4096, idle).await? else { return Ok(Outcome::Done) };
        let text = String::from_utf8_lossy(trim_eol(&line)).to_string();
        let (verb, rest) = text.split_once(' ').map(|(v, r)| (v, r.trim())).unwrap_or((text.as_str(), ""));
        match verb.to_ascii_uppercase().as_str() {
            "EHLO" | "HELO" => {
                ctx.diag.event(&format!("{} client={rest:?} tls={tls_active}", verb.to_ascii_uppercase()));
                mail_from = None;
                rcpts.clear();
                if verb.eq_ignore_ascii_case("HELO") {
                    say(&mut r, &format!("250 {}", ctx.opts.hostname)).await?;
                } else {
                    let mut lines = vec![format!("{} greets {}", ctx.opts.hostname, rest), format!("SIZE {}", ctx.opts.max_size), "8BITMIME".into()];
                    if ctx.opts.tls.is_some() && !tls_active {
                        lines.push("STARTTLS".into());
                    }
                    if auth_allowed {
                        lines.push("AUTH PLAIN LOGIN".into());
                    }
                    lines.push("HELP".into());
                    say_lines(&mut r, "250", &lines).await?;
                }
            }
            "STARTTLS" => {
                if tls_active {
                    say(&mut r, "503 5.5.1 TLS already active").await?;
                } else if ctx.opts.tls.is_none() {
                    ctx.diag.event("STARTTLS requested but no certificate configured");
                    say(&mut r, "454 4.7.0 TLS not available").await?;
                } else {
                    ctx.diag.event("STARTTLS requested");
                    say(&mut r, "220 2.0.0 Ready to start TLS").await?;
                    return Ok(Outcome::StartTls(r.into_inner()));
                }
            }
            "AUTH" => {
                if !auth_allowed {
                    say(&mut r, "538 5.7.11 Encryption required for authentication").await?;
                    continue;
                }
                if login.is_some() {
                    say(&mut r, "503 5.5.1 Already authenticated").await?;
                    continue;
                }
                let (mech, initial) = rest.split_once(' ').map(|(m, i)| (m, Some(i.trim()))).unwrap_or((rest, None));
                let mech = mech.to_ascii_uppercase();
                let creds: Option<(String, String)> = match mech.as_str() {
                    "PLAIN" => {
                        let blob = match initial {
                            Some(i) if !i.is_empty() => i.to_string(),
                            _ => {
                                say(&mut r, "334 ").await?;
                                match read_line(&mut r, 4096, idle).await? {
                                    Some(l) => String::from_utf8_lossy(trim_eol(&l)).to_string(),
                                    None => return Ok(Outcome::Done),
                                }
                            }
                        };
                        b64(&blob).and_then(|d| {
                            let mut parts = d.split('\0');
                            let _authzid = parts.next()?;
                            Some((parts.next()?.to_string(), parts.next()?.to_string()))
                        })
                    }
                    "LOGIN" => {
                        let user = match initial {
                            Some(i) if !i.is_empty() => Some(i.to_string()),
                            _ => {
                                say(&mut r, "334 VXNlcm5hbWU6").await?;
                                read_line(&mut r, 4096, idle).await?.map(|l| String::from_utf8_lossy(trim_eol(&l)).to_string())
                            }
                        };
                        say(&mut r, "334 UGFzc3dvcmQ6").await?;
                        let pass = read_line(&mut r, 4096, idle).await?.map(|l| String::from_utf8_lossy(trim_eol(&l)).to_string());
                        match (user.as_deref().and_then(b64), pass.as_deref().and_then(b64)) {
                            (Some(u), Some(p)) => Some((u, p)),
                            _ => None,
                        }
                    }
                    other => {
                        ctx.diag.event(&format!("AUTH mechanism not supported: {other}"));
                        say(&mut r, "504 5.5.4 Unrecognized authentication type").await?;
                        continue;
                    }
                };
                let ok = match &creds {
                    Some((u, p)) => ctx.backend.authenticate(u, p).await,
                    None => false,
                };
                let shown = creds.as_ref().map(|(u, _)| u.as_str()).unwrap_or("(undecodable)");
                ctx.diag.event(&format!("AUTH {mech} login={shown:?} result={}", if ok { "ok" } else { "failed" }));
                if ok {
                    login = creds.map(|(u, _)| u);
                    say(&mut r, "235 2.7.0 Authentication successful").await?;
                } else {
                    auth_failures += 1;
                    // Small delay against brute force, even though we only listen on loopback by default.
                    tokio::time::sleep(Duration::from_millis(300)).await;
                    say(&mut r, "535 5.7.8 Authentication credentials invalid").await?;
                    if auth_failures >= 3 {
                        say(&mut r, "421 4.7.0 Too many failed attempts").await?;
                        return Ok(Outcome::Done);
                    }
                }
            }
            "MAIL" => {
                let Some(login) = login.as_ref() else {
                    ctx.diag.event("MAIL before AUTH (client does not authenticate?)");
                    say(&mut r, "530 5.7.0 Authentication required").await?;
                    continue;
                };
                let _ = login;
                let Some(after) = rest.to_ascii_uppercase().strip_prefix("FROM:").map(|_| rest[5..].to_string()) else {
                    say(&mut r, "501 5.5.4 Syntax: MAIL FROM:<address>").await?;
                    continue;
                };
                let Some((addr, params)) = parse_path(&after) else {
                    say(&mut r, "501 5.1.7 Bad sender address syntax").await?;
                    continue;
                };
                let declared = params.split_whitespace().find_map(|p| p.to_ascii_uppercase().strip_prefix("SIZE=").and_then(|n| n.parse::<usize>().ok()));
                ctx.diag.event(&format!("MAIL FROM domain={} size={}", domain_of(&addr), declared.map(|n| n.to_string()).unwrap_or_else(|| "(none)".into())));
                if declared.is_some_and(|n| n > ctx.opts.max_size) {
                    say(&mut r, "552 5.3.4 Message size exceeds limit").await?;
                    continue;
                }
                if let (Some(n), Some((max, who))) = (declared, ctx.backend.size_limit(login).await) {
                    if n > max {
                        ctx.diag.event(&format!("MAIL rejected: {n} bytes exceed the {who} limit"));
                        say(&mut r, &format!("552 5.3.4 Message too large for {who} (limit {} MB)", max / 1024 / 1024)).await?;
                        continue;
                    }
                }
                mail_from = Some(addr);
                rcpts.clear();
                say(&mut r, "250 2.1.0 Ok").await?;
            }
            "RCPT" => {
                if mail_from.is_none() {
                    say(&mut r, "503 5.5.1 Need MAIL first").await?;
                    continue;
                }
                let Some(after) = rest.to_ascii_uppercase().strip_prefix("TO:").map(|_| rest[3..].to_string()) else {
                    say(&mut r, "501 5.5.4 Syntax: RCPT TO:<address>").await?;
                    continue;
                };
                match parse_path(&after) {
                    Some((addr, _)) if !addr.is_empty() && rcpts.len() < 500 => {
                        rcpts.push(addr);
                        say(&mut r, "250 2.1.5 Ok").await?;
                    }
                    _ => say(&mut r, "501 5.1.3 Bad recipient address").await?,
                }
            }
            "DATA" => {
                let (Some(from), false) = (mail_from.clone(), rcpts.is_empty()) else {
                    say(&mut r, "503 5.5.1 Need MAIL and RCPT first").await?;
                    continue;
                };
                say(&mut r, "354 End data with <CR><LF>.<CR><LF>").await?;
                let mut data = Vec::new();
                let mut too_big = false;
                let provider_limit = ctx.backend.size_limit(login.as_deref().unwrap_or("")).await;
                let max_data = provider_limit.as_ref().map_or(ctx.opts.max_size, |(m, _)| (*m).min(ctx.opts.max_size));
                loop {
                    let Some(l) = read_line(&mut r, 65_536, idle).await? else { return Ok(Outcome::Done) };
                    if trim_eol(&l) == b"." {
                        break;
                    }
                    let l = l.strip_prefix(b".").filter(|_| l.starts_with(b"..")).unwrap_or(&l);
                    if data.len() + l.len() > max_data {
                        too_big = true; // keep reading until the terminator to stay in sync, but stop storing
                    } else if !too_big {
                        data.extend_from_slice(l);
                    }
                }
                if too_big {
                    ctx.diag.event("DATA rejected: size limit exceeded");
                    match provider_limit {
                        Some((max, who)) if max <= ctx.opts.max_size => say(&mut r, &format!("552 5.3.4 Message too large for {who} (limit {} MB)", max / 1024 / 1024)).await?,
                        _ => say(&mut r, "552 5.3.4 Message size exceeds limit").await?,
                    }
                } else {
                    let size = data.len();
                    let sub = Submission { login: login.clone().unwrap_or_default(), mail_from: from, recipients: std::mem::take(&mut rcpts), data };
                    match ctx.backend.submit(sub).await {
                        Ok(id) => {
                            ctx.diag.event(&format!("DATA accepted size={size} queued_as={id}"));
                            say(&mut r, &format!("250 2.0.0 Ok: queued as {id}")).await?;
                        }
                        Err(e) => {
                            ctx.diag.event(&format!("DATA refused (temporary): {e}"));
                            say(&mut r, "451 4.3.0 Temporary failure, please retry later").await?;
                        }
                    }
                }
                mail_from = None;
                rcpts.clear();
            }
            "RSET" => {
                mail_from = None;
                rcpts.clear();
                say(&mut r, "250 2.0.0 Ok").await?;
            }
            "NOOP" => say(&mut r, "250 2.0.0 Ok").await?,
            "VRFY" => say(&mut r, "252 2.5.2 Cannot VRFY user").await?,
            "HELP" => say(&mut r, "214 2.0.0 MailBridge local submission server").await?,
            "QUIT" => {
                say(&mut r, "221 2.0.0 Bye").await?;
                return Ok(Outcome::Done);
            }
            "" => {}
            other => {
                bad += 1;
                ctx.diag.event(&format!("unknown command {:?}", other.chars().take(12).collect::<String>()));
                say(&mut r, "500 5.5.2 Command not recognized").await?;
                if bad >= 10 {
                    return Ok(Outcome::Done);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn private_peers_are_recognised_and_public_ones_are_not() {
        for ok in ["127.0.0.1", "10.1.2.3", "172.16.0.9", "172.31.255.255", "192.168.1.20", "169.254.3.4", "::1", "fe80::1", "fd12:3456::1", "::ffff:192.168.0.5"] {
            assert!(is_private_peer(ok.parse().unwrap()), "{ok} should be allowed");
        }
        for no in ["8.8.8.8", "172.32.0.1", "172.15.0.1", "193.168.0.1", "2001:db8::1", "::ffff:8.8.8.8"] {
            assert!(!is_private_peer(no.parse().unwrap()), "{no} must be refused");
        }
        assert!(PeerFilter::Any.allows("8.8.8.8".parse().unwrap()));
        assert!(!PeerFilter::PrivateOnly.allows("8.8.8.8".parse().unwrap()));
    }

    /// Records every write call: what reaches the socket as one write leaves as one TCP segment / TLS record.
    #[derive(Default)]
    struct Recorder {
        writes: Vec<Vec<u8>>,
    }
    impl AsyncRead for Recorder {
        fn poll_read(self: std::pin::Pin<&mut Self>, _: &mut std::task::Context<'_>, _: &mut tokio::io::ReadBuf<'_>) -> std::task::Poll<io::Result<()>> {
            std::task::Poll::Ready(Ok(()))
        }
    }
    impl AsyncWrite for Recorder {
        fn poll_write(mut self: std::pin::Pin<&mut Self>, _: &mut std::task::Context<'_>, buf: &[u8]) -> std::task::Poll<io::Result<usize>> {
            self.writes.push(buf.to_vec());
            std::task::Poll::Ready(Ok(buf.len()))
        }
        fn poll_flush(self: std::pin::Pin<&mut Self>, _: &mut std::task::Context<'_>) -> std::task::Poll<io::Result<()>> {
            std::task::Poll::Ready(Ok(()))
        }
        fn poll_shutdown(self: std::pin::Pin<&mut Self>, _: &mut std::task::Context<'_>) -> std::task::Poll<io::Result<()>> {
            std::task::Poll::Ready(Ok(()))
        }
    }

    /// Sage 50 reads one reply per read() call: a reply (even a multi-line EHLO) must leave in ONE write, otherwise
    /// the client takes "250-SIZE ..." for the answer to its next command ("Envoi d'e-mail impossible").
    #[tokio::test]
    async fn each_reply_leaves_in_a_single_write() {
        let mut r = BufReader::new(Recorder::default());
        let lines: Vec<String> = ["host greets x", "SIZE 100", "8BITMIME", "AUTH PLAIN LOGIN", "HELP"].iter().map(|l| l.to_string()).collect();
        say_lines(&mut r, "250", &lines).await.unwrap();
        say(&mut r, "334 VXNlcm5hbWU6").await.unwrap();
        let writes = &r.get_ref().writes;
        assert_eq!(writes.len(), 2, "{writes:?}");
        assert_eq!(writes[0], b"250-host greets x\r\n250-SIZE 100\r\n250-8BITMIME\r\n250-AUTH PLAIN LOGIN\r\n250 HELP\r\n");
        assert_eq!(writes[1], b"334 VXNlcm5hbWU6\r\n");
    }
}
