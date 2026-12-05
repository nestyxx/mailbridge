//! Flux OAuth2 « code d'autorisation » avec PKCE pour un **client public** (sans secret client), avec redirection sur la boucle locale :
//! l'application ouvre le navigateur système sur la page de connexion Microsoft, écoute sur 127.0.0.1 la redirection, puis
//! échange le code contre des jetons. Le jeton de renouvellement est gardé dans le coffre de secrets (Gestionnaire d'identifiants).

use std::time::Duration;

use base64::Engine;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use crate::secrets::random_token;

pub const DEFAULT_AUTHORITY: &str = "https://login.microsoftonline.com";

/// Portées déléguées demandées pour Microsoft 365 (Graph).
pub const M365_SCOPES: &[&str] = &["offline_access", "User.Read", "Mail.Send", "Mail.Send.Shared", "Mail.ReadWrite", "Mail.ReadWrite.Shared"];

#[derive(Debug, Clone)]
pub struct OAuthConfig {
    /// ID d'application (client) de l'inscription d'application Entra (client public).
    pub client_id: String,
    /// Identifiant ou domaine du locataire, ou « organizations » / « common ».
    pub tenant: String,
    /// Modifiable pour les tests.
    pub authority: String,
    pub scopes: Vec<String>,
}

impl OAuthConfig {
    pub fn m365(client_id: &str, tenant: &str) -> Self {
        Self { client_id: client_id.into(), tenant: if tenant.is_empty() { "organizations".into() } else { tenant.into() }, authority: DEFAULT_AUTHORITY.into(), scopes: M365_SCOPES.iter().map(|s| s.to_string()).collect() }
    }
    fn endpoint(&self, name: &str) -> String {
        format!("{}/{}/oauth2/v2.0/{name}", self.authority.trim_end_matches('/'), self.tenant)
    }
}

#[derive(Debug, thiserror::Error)]
pub enum OAuthError {
    #[error("connexion expirée ou révoquée : reconnectez le compte")]
    ReauthRequired,
    #[error("{0}")]
    Failed(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct TokenSet {
    pub access_token: String,
    pub refresh_token: Option<String>,
    /// Secondes Unix.
    pub expires_at: i64,
}

#[derive(Deserialize)]
struct TokenResponse {
    access_token: String,
    refresh_token: Option<String>,
    #[serde(default = "default_expiry")]
    expires_in: i64,
}
fn default_expiry() -> i64 {
    3600
}
#[derive(Deserialize)]
struct TokenError {
    error: String,
    #[serde(default)]
    error_description: String,
}

pub fn pkce_challenge(verifier: &str) -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()))
}

/// Une connexion en cours : l'adresse à ouvrir dans le navigateur et l'écouteur qui attend la redirection.
pub struct PendingAuth {
    pub auth_url: String,
    pub redirect_uri: String,
    state: String,
    verifier: String,
    listener: TcpListener,
}

pub struct AuthCode {
    pub code: String,
    pub redirect_uri: String,
    pub verifier: String,
}

/// Démarre une connexion : réserve un port de la boucle locale et construit l'adresse d'autorisation.
pub async fn begin(cfg: &OAuthConfig) -> std::io::Result<PendingAuth> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let port = listener.local_addr()?.port();
    // Entra traite les redirections `http://localhost` comme de la boucle locale et ignore le port pour les comparer à l'inscription.
    let redirect_uri = format!("http://localhost:{port}/");
    let (state, verifier) = (random_token(24), random_token(32));
    let mut url = reqwest::Url::parse(&cfg.endpoint("authorize")).map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidInput, e))?;
    url.query_pairs_mut()
        .append_pair("client_id", &cfg.client_id)
        .append_pair("response_type", "code")
        .append_pair("redirect_uri", &redirect_uri)
        .append_pair("response_mode", "query")
        .append_pair("scope", &cfg.scopes.join(" "))
        .append_pair("state", &state)
        .append_pair("code_challenge", &pkce_challenge(&verifier))
        .append_pair("code_challenge_method", "S256")
        .append_pair("prompt", "select_account");
    Ok(PendingAuth { auth_url: url.to_string(), redirect_uri, state, verifier, listener })
}

const PAGE_OK: &str = "<!doctype html><meta charset=utf-8><title>MailBridge</title><body style=\"font-family:Segoe UI,sans-serif;text-align:center;margin-top:20vh\"><h2>Connexion r\u{e9}ussie</h2><p>Vous pouvez fermer cet onglet et revenir \u{e0} MailBridge.</p></body>";
const PAGE_ERR: &str = "<!doctype html><meta charset=utf-8><title>MailBridge</title><body style=\"font-family:Segoe UI,sans-serif;text-align:center;margin-top:20vh\"><h2>Connexion refus\u{e9}e</h2><p>Revenez \u{e0} MailBridge pour voir le d\u{e9}tail.</p></body>";

fn http_response(status: &str, body: &str) -> String {
    format!("HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\n\r\n{body}", body.len())
}

impl PendingAuth {
    /// Attend la redirection du navigateur (en ignorant les requêtes sans rapport comme le favicon) et valide `state`.
    pub async fn wait_for_code(self, timeout: Duration) -> Result<AuthCode, String> {
        let run = async {
            loop {
                let (mut sock, _) = self.listener.accept().await.map_err(|e| e.to_string())?;
                let mut buf = vec![0u8; 8192];
                let n = tokio::time::timeout(Duration::from_secs(5), sock.read(&mut buf)).await.ok().and_then(|r| r.ok()).unwrap_or(0);
                let head = String::from_utf8_lossy(&buf[..n]).to_string();
                let target = head.lines().next().and_then(|l| l.strip_prefix("GET ")).and_then(|l| l.split(' ').next()).unwrap_or("").to_string();
                let Ok(url) = reqwest::Url::parse(&format!("http://localhost{target}")) else {
                    let _ = sock.write_all(http_response("400 Bad Request", "").as_bytes()).await;
                    continue;
                };
                let q: std::collections::HashMap<_, _> = url.query_pairs().into_owned().collect();
                if !q.contains_key("code") && !q.contains_key("error") {
                    let _ = sock.write_all(http_response("404 Not Found", "").as_bytes()).await;
                    continue;
                }
                let result = if q.get("state").map(String::as_str) != Some(self.state.as_str()) {
                    Err("paramètre state incorrect : la réponse n'appartient pas à cette connexion".to_string())
                } else if let Some(err) = q.get("error") {
                    Err(format!("{err}: {}", q.get("error_description").cloned().unwrap_or_default()))
                } else {
                    Ok(q["code"].clone())
                };
                let _ = sock.write_all(http_response("200 OK", if result.is_ok() { PAGE_OK } else { PAGE_ERR }).as_bytes()).await;
                let _ = sock.shutdown().await;
                return result;
            }
        };
        let code = tokio::time::timeout(timeout, run).await.map_err(|_| "délai de connexion dépassé".to_string())??;
        Ok(AuthCode { code, redirect_uri: self.redirect_uri, verifier: self.verifier })
    }
}

async fn token_request(http: &reqwest::Client, cfg: &OAuthConfig, form: &[(&str, &str)], now: i64) -> Result<TokenSet, OAuthError> {
    let resp = http.post(cfg.endpoint("token")).form(form).send().await.map_err(|e| OAuthError::Failed(e.to_string()))?;
    let status = resp.status();
    let text = resp.text().await.map_err(|e| OAuthError::Failed(e.to_string()))?;
    if status.is_success() {
        let t: TokenResponse = serde_json::from_str(&text).map_err(|e| OAuthError::Failed(format!("réponse de jeton illisible : {e}")))?;
        return Ok(TokenSet { access_token: t.access_token, refresh_token: t.refresh_token, expires_at: now + t.expires_in });
    }
    match serde_json::from_str::<TokenError>(&text) {
        Ok(e) if e.error == "invalid_grant" || e.error == "interaction_required" => Err(OAuthError::ReauthRequired),
        Ok(e) => Err(OAuthError::Failed(format!("{}: {}", e.error, e.error_description.lines().next().unwrap_or("")))),
        Err(_) => Err(OAuthError::Failed(format!("le point d'accès des jetons a répondu {status}"))),
    }
}

pub async fn exchange_code(http: &reqwest::Client, cfg: &OAuthConfig, code: &AuthCode, now: i64) -> Result<TokenSet, OAuthError> {
    token_request(
        http,
        cfg,
        &[
            ("client_id", cfg.client_id.as_str()),
            ("grant_type", "authorization_code"),
            ("code", code.code.as_str()),
            ("redirect_uri", code.redirect_uri.as_str()),
            ("code_verifier", code.verifier.as_str()),
            ("scope", &cfg.scopes.join(" ")),
        ],
        now,
    )
    .await
}

pub async fn refresh(http: &reqwest::Client, cfg: &OAuthConfig, refresh_token: &str, now: i64) -> Result<TokenSet, OAuthError> {
    token_request(
        http,
        cfg,
        &[("client_id", cfg.client_id.as_str()), ("grant_type", "refresh_token"), ("refresh_token", refresh_token), ("scope", &cfg.scopes.join(" "))],
        now,
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use wiremock::matchers::{body_string_contains, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    fn cfg(server: &MockServer) -> OAuthConfig {
        OAuthConfig { authority: server.uri(), ..OAuthConfig::m365("client-123", "contoso.test") }
    }

    #[test]
    fn pkce_matches_rfc7636_vector() {
        assert_eq!(pkce_challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"), "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
    }

    #[tokio::test]
    async fn authorization_url_has_pkce_state_and_all_scopes() {
        let p = begin(&OAuthConfig::m365("client-123", "")).await.unwrap();
        let u = reqwest::Url::parse(&p.auth_url).unwrap();
        assert!(u.path().starts_with("/organizations/oauth2/v2.0/authorize"));
        let q: std::collections::HashMap<_, _> = u.query_pairs().into_owned().collect();
        assert_eq!(q["client_id"], "client-123");
        assert_eq!(q["code_challenge_method"], "S256");
        assert!(q["redirect_uri"].starts_with("http://localhost:"));
        for s in M365_SCOPES {
            assert!(q["scope"].split(' ').any(|x| x == *s), "missing scope {s}");
        }
        assert!(!q.contains_key("client_secret"), "public client: no secret");
    }

    #[tokio::test]
    async fn loopback_receives_the_code_and_ignores_noise() {
        let p = begin(&OAuthConfig::m365("c", "t")).await.unwrap();
        let state = reqwest::Url::parse(&p.auth_url).unwrap().query_pairs().find(|(k, _)| k == "state").unwrap().1.to_string();
        let base = p.redirect_uri.clone();
        let waiter = tokio::spawn(p.wait_for_code(Duration::from_secs(5)));
        let http = reqwest::Client::new();
        assert_eq!(http.get(format!("{base}favicon.ico")).send().await.unwrap().status(), 404);
        let page = http.get(format!("{base}?code=the-code&state={state}")).send().await.unwrap().text().await.unwrap();
        assert!(page.contains("Connexion"));
        let code = waiter.await.unwrap().unwrap();
        assert_eq!(code.code, "the-code");
    }

    #[tokio::test]
    async fn state_mismatch_and_provider_errors_are_rejected() {
        let p = begin(&OAuthConfig::m365("c", "t")).await.unwrap();
        let base = p.redirect_uri.clone();
        let waiter = tokio::spawn(p.wait_for_code(Duration::from_secs(5)));
        reqwest::get(format!("{base}?code=x&state=forged")).await.unwrap();
        assert!(waiter.await.unwrap().err().unwrap().contains("state incorrect"));

        let p = begin(&OAuthConfig::m365("c", "t")).await.unwrap();
        let state = reqwest::Url::parse(&p.auth_url).unwrap().query_pairs().find(|(k, _)| k == "state").unwrap().1.to_string();
        let base = p.redirect_uri.clone();
        let waiter = tokio::spawn(p.wait_for_code(Duration::from_secs(5)));
        reqwest::get(format!("{base}?error=access_denied&error_description=nope&state={state}")).await.unwrap();
        assert!(waiter.await.unwrap().err().unwrap().contains("access_denied"));
    }

    #[tokio::test]
    async fn times_out_when_the_user_never_comes_back() {
        let p = begin(&OAuthConfig::m365("c", "t")).await.unwrap();
        assert!(p.wait_for_code(Duration::from_millis(50)).await.err().unwrap().contains("délai de connexion dépassé"));
    }

    #[tokio::test]
    async fn code_exchange_sends_the_verifier_and_returns_tokens() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/contoso.test/oauth2/v2.0/token"))
            .and(body_string_contains("grant_type=authorization_code"))
            .and(body_string_contains("code_verifier=ver"))
            .and(body_string_contains("client_id=client-123"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({"access_token": "AT", "refresh_token": "RT", "expires_in": 3599})))
            .mount(&server)
            .await;
        let code = AuthCode { code: "abc".into(), redirect_uri: "http://localhost:1/".into(), verifier: "ver".into() };
        let t = exchange_code(&reqwest::Client::new(), &cfg(&server), &code, 1_000).await.unwrap();
        assert_eq!(t, TokenSet { access_token: "AT".into(), refresh_token: Some("RT".into()), expires_at: 4_599 });
    }

    #[tokio::test]
    async fn revoked_refresh_token_asks_for_reauthentication() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .respond_with(ResponseTemplate::new(400).set_body_json(serde_json::json!({"error": "invalid_grant", "error_description": "AADSTS70000 expired"})))
            .mount(&server)
            .await;
        let e = refresh(&reqwest::Client::new(), &cfg(&server), "old", 0).await.unwrap_err();
        assert!(matches!(e, OAuthError::ReauthRequired));
    }
}
