//! ChatGPT sign-in for the ChatGPT transcription provider.
//!
//! Hanasu runs the browser sign-in itself: it opens the OpenAI login page, receives the
//! authorization code on a loopback listener, and keeps the refresh token in the system
//! credential store. Access tokens stay in memory. When the loopback ports are taken, it
//! falls back to a code that the user types into OpenAI's page.

use crate::settings;
use reqwest::blocking::Client;
use reqwest::{StatusCode, Url};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use zeroize::Zeroizing;

pub const TRANSCRIPTION_URL: &str = "https://chatgpt.com/backend-api/transcribe";
/// The text route that the Codex CLI uses with the same sign-in. It is undocumented.
pub const RESPONSES_URL: &str = "https://chatgpt.com/backend-api/codex/responses";
pub const TEXT_MODEL: &str = "gpt-6-luna";
pub const SIGN_IN: &str = "Sign in with ChatGPT from Hanasu's setup screen.";

const ISSUER: &str = "https://auth.openai.com";
const CLIENT_ID: &str = "app_EMoamEEZ73f0CkXaXp7hrann";
// The sign-in service only redirects to these loopback ports.
const PORTS: [u16; 2] = [1455, 1457];
const SCOPE: &str = "openid profile email offline_access";
const STORED_SESSION: &str = "chatgpt-session";
const SIGN_IN_TIMEOUT: Duration = Duration::from_secs(600);
const CODE_TIMEOUT: Duration = Duration::from_secs(900);
const REFRESH_MARGIN: u64 = 300;
const STORE_ERROR: &str =
    "Couldn't access your saved ChatGPT sign-in. Check that your system keyring is available.";
const NETWORK_ERROR: &str = "Couldn't reach ChatGPT sign-in. Check your connection and try again.";
const START_ERROR: &str = "Couldn't start ChatGPT sign-in. Try again.";
const PORT_ERROR: &str = "Another app is using the ChatGPT sign-in ports, and OpenAI didn't provide a sign-in code. Close Codex or restart your computer, then try again.";
const EXCHANGE_ERROR: &str = "ChatGPT didn't complete the sign-in. Try again.";

pub struct Credentials {
    pub token: Zeroizing<String>,
    pub workspace_id: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SetupError {
    SignInRequired,
    Other(&'static str),
}

impl SetupError {
    pub fn message(self) -> &'static str {
        match self {
            Self::SignInRequired => SIGN_IN,
            Self::Other(message) => message,
        }
    }
}

impl From<&'static str> for SetupError {
    fn from(message: &'static str) -> Self {
        Self::Other(message)
    }
}

/// Who is signed in, as far as ChatGPT provides it.
#[derive(Clone, Serialize)]
pub struct Account {
    name: Option<String>,
    email: Option<String>,
}

struct Session {
    token: Zeroizing<String>,
    account_id: String,
    account: Account,
    expires: u64,
}

// One lock covers the cache and the stored refresh token, which is single-use.
static SESSION: Mutex<Option<Session>> = Mutex::new(None);

fn session() -> MutexGuard<'static, Option<Session>> {
    SESSION
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs())
}

/// Returns the signed-in account.
pub fn check_login() -> Result<Account, SetupError> {
    current(false).map(|(_, account)| account)
}

/// Returns a token for the transcription request. `refresh` forces a new one.
pub fn credentials(refresh: bool) -> Result<Credentials, SetupError> {
    current(refresh).map(|(credentials, _)| credentials)
}

fn current(refresh: bool) -> Result<(Credentials, Account), SetupError> {
    let mut session = session();
    if !refresh
        && let Some(active) = session.as_ref()
        && active.expires > now() + REFRESH_MARGIN
    {
        return Ok(active.credentials());
    }
    let stored = settings::read_secret(STORED_SESSION)
        .map_err(|_| STORE_ERROR)?
        .ok_or(SetupError::SignInRequired)?;
    let response = client()?
        .post(format!("{ISSUER}/oauth/token"))
        .json(&serde_json::json!({
            "client_id": CLIENT_ID,
            "grant_type": "refresh_token",
            "refresh_token": stored.as_str(),
        }))
        .send()
        .map_err(|_| NETWORK_ERROR)?;
    if matches!(
        response.status(),
        StatusCode::BAD_REQUEST | StatusCode::UNAUTHORIZED
    ) {
        // The refresh token expired, was revoked, or was already used.
        *session = None;
        let _ = settings::remove_secret(STORED_SESSION);
        return Err(SetupError::SignInRequired);
    }
    if !response.status().is_success() {
        return Err("ChatGPT sign-in is temporarily unavailable. Try again shortly.".into());
    }
    let tokens: Tokens = response.json().map_err(|_| EXCHANGE_ERROR)?;
    let active = tokens.into_session(Some(stored.as_str()))?;
    let result = active.credentials();
    *session = Some(active);
    Ok(result)
}

/// Revokes the saved sign-in where possible and always forgets it locally.
pub fn logout() -> Result<(), SetupError> {
    let mut session = session();
    *session = None;
    let stored = settings::read_secret(STORED_SESSION).map_err(|_| STORE_ERROR)?;
    if let Some(stored) = stored {
        if let Ok(client) = client() {
            let _ = client
                .post(format!("{ISSUER}/oauth/revoke"))
                .json(&serde_json::json!({
                    "token": stored.as_str(),
                    "token_type_hint": "refresh_token",
                    "client_id": CLIENT_ID,
                }))
                .send();
        }
        settings::remove_secret(STORED_SESSION).map_err(|_| STORE_ERROR)?;
    }
    Ok(())
}

impl Session {
    fn credentials(&self) -> (Credentials, Account) {
        (
            Credentials {
                token: self.token.clone(),
                workspace_id: self.account_id.clone(),
            },
            self.account.clone(),
        )
    }
}

#[derive(Deserialize)]
struct Tokens {
    #[serde(default, deserialize_with = "secret")]
    access_token: Option<Zeroizing<String>>,
    #[serde(default, deserialize_with = "secret")]
    refresh_token: Option<Zeroizing<String>>,
    #[serde(default, deserialize_with = "secret")]
    id_token: Option<Zeroizing<String>>,
}

fn secret<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<Zeroizing<String>>, D::Error> {
    Option::<String>::deserialize(deserializer).map(|value| value.map(Zeroizing::new))
}

impl Tokens {
    /// Saves a replacement refresh token before the access token is used.
    fn into_session(self, previous: Option<&str>) -> Result<Session, SetupError> {
        let token = self
            .access_token
            .filter(|token| valid_header(token))
            .ok_or(EXCHANGE_ERROR)?;
        let claims = read_claims(&token).ok_or(EXCHANGE_ERROR)?;
        let account_id = claims
            .auth
            .chatgpt_account_id
            .filter(|id| valid_header(id))
            .ok_or("This ChatGPT account has no workspace Hanasu can use. Try another account.")?;
        let (name, id_email) = self
            .id_token
            .as_deref()
            .and_then(|token| read_claims(token))
            .map_or((None, None), |claims| (claims.name, claims.email));
        let account = Account {
            name: name.filter(|name| !name.trim().is_empty()),
            email: claims
                .profile
                .email
                .or(id_email)
                .filter(|email| !email.trim().is_empty()),
        };
        match self.refresh_token {
            Some(replacement) if previous != Some(replacement.as_str()) => {
                settings::save_secret(STORED_SESSION, &replacement).map_err(|_| STORE_ERROR)?;
            }
            None if previous.is_none() => return Err(EXCHANGE_ERROR.into()),
            _ => {}
        }
        Ok(Session {
            token,
            account_id,
            account,
            expires: claims.exp,
        })
    }
}

#[derive(Deserialize)]
struct Claims {
    exp: u64,
    #[serde(rename = "https://api.openai.com/auth", default)]
    auth: AuthClaims,
    #[serde(rename = "https://api.openai.com/profile", default)]
    profile: ProfileClaims,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    email: Option<String>,
}

#[derive(Default, Deserialize)]
struct AuthClaims {
    #[serde(default)]
    chatgpt_account_id: Option<String>,
}

#[derive(Default, Deserialize)]
struct ProfileClaims {
    #[serde(default)]
    email: Option<String>,
}

/// Reads a token's claims. The sign-in service verified them; Hanasu only routes by them.
fn read_claims(token: &str) -> Option<Claims> {
    let payload = Zeroizing::new(decode_base64url(token.split('.').nth(1)?)?);
    serde_json::from_slice(&payload).ok()
}

fn valid_header(value: &str) -> bool {
    !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_graphic())
}

fn client() -> Result<Client, &'static str> {
    Client::builder()
        .user_agent(concat!(
            env!("CARGO_PKG_NAME"),
            "/",
            env!("CARGO_PKG_VERSION")
        ))
        .connect_timeout(Duration::from_secs(4))
        .timeout(Duration::from_secs(20))
        .https_only(true)
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| NETWORK_ERROR)
}

/// A sign-in in progress. Dropping it stops waiting for the browser.
pub struct SignIn {
    cancelled: Arc<AtomicBool>,
}

impl Drop for SignIn {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }
}

/// The page to open in the browser, and the code to type there if it needs one.
pub struct SignInPage {
    pub url: String,
    pub code: Option<String>,
}

/// Starts a sign-in on a background thread. `open` receives the page for the browser,
/// then `done` the outcome. Neither runs once the sign-in is dropped.
pub fn sign_in(
    open: impl FnOnce(SignInPage) + Send + 'static,
    done: impl FnOnce(Result<Account, SetupError>) + Send + 'static,
) -> Result<SignIn, &'static str> {
    let cancelled = Arc::new(AtomicBool::new(false));
    let stop = cancelled.clone();
    std::thread::Builder::new()
        .name("chatgpt-sign-in".into())
        .spawn(move || {
            let open = |page| {
                if !stop.load(Ordering::Relaxed) {
                    open(page);
                }
            };
            let result = match bind_port() {
                Some((listener, port)) => browser_sign_in(&listener, port, open, &stop),
                // Another app or Windows itself holds both ports.
                None => code_sign_in(open, &stop),
            };
            if let Some(result) = result
                && !stop.load(Ordering::Relaxed)
            {
                done(result);
            }
        })
        .map_err(|_| START_ERROR)?;
    Ok(SignIn { cancelled })
}

fn bind_port() -> Option<(TcpListener, u16)> {
    let bind = || {
        PORTS
            .iter()
            .find_map(|&port| Some((TcpListener::bind(("127.0.0.1", port)).ok()?, port)))
    };
    bind().or_else(|| {
        // An unfinished Codex sign-in keeps its port, and gives it up when asked.
        PORTS.into_iter().for_each(release_port);
        (0..5).find_map(|_| {
            std::thread::sleep(Duration::from_millis(200));
            bind()
        })
    })
}

fn release_port(port: u16) {
    let timeout = Duration::from_millis(500);
    let Ok(mut stream) = TcpStream::connect_timeout(&([127, 0, 0, 1], port).into(), timeout) else {
        return;
    };
    let _ = stream.set_read_timeout(Some(timeout));
    let _ = stream.set_write_timeout(Some(timeout));
    let _ = write!(
        stream,
        "GET /cancel HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n"
    );
    let _ = stream.read(&mut [0; 64]);
}

fn browser_sign_in(
    listener: &TcpListener,
    port: u16,
    open: impl FnOnce(SignInPage),
    cancelled: &AtomicBool,
) -> Option<Result<Account, SetupError>> {
    let (Ok(()), Some(verifier), Some(state)) = (
        listener.set_nonblocking(true),
        random_token(),
        random_token(),
    ) else {
        return Some(Err(START_ERROR.into()));
    };
    let redirect = format!("http://127.0.0.1:{port}/auth/callback");
    open(SignInPage {
        url: authorize_url(&redirect, &verifier, &state),
        code: None,
    });
    wait_for_browser(listener, &redirect, &verifier, &state, cancelled)
}

#[derive(Deserialize)]
struct DeviceCode {
    device_auth_id: String,
    #[serde(alias = "usercode")]
    user_code: String,
    /// Seconds between checks, sent as text.
    #[serde(default)]
    interval: String,
}

#[derive(Deserialize)]
struct DeviceGrant {
    #[serde(default, deserialize_with = "secret")]
    authorization_code: Option<Zeroizing<String>>,
    #[serde(default, deserialize_with = "secret")]
    code_verifier: Option<Zeroizing<String>>,
}

/// Signs in with a short code typed into OpenAI's page, which needs no local port.
fn code_sign_in(
    open: impl FnOnce(SignInPage),
    cancelled: &AtomicBool,
) -> Option<Result<Account, SetupError>> {
    let client = match client() {
        Ok(client) => client,
        Err(error) => return Some(Err(error.into())),
    };
    let api = format!("{ISSUER}/api/accounts/deviceauth");
    let Ok(response) = client
        .post(format!("{api}/usercode"))
        .json(&serde_json::json!({ "client_id": CLIENT_ID }))
        .send()
    else {
        return Some(Err(NETWORK_ERROR.into()));
    };
    let device = response
        .error_for_status()
        .and_then(|response| response.json::<DeviceCode>());
    let Ok(device) = device else {
        return Some(Err(PORT_ERROR.into()));
    };
    open(SignInPage {
        url: format!("{ISSUER}/codex/device"),
        code: Some(device.user_code.clone()),
    });
    let interval = Duration::from_secs(device.interval.trim().parse().unwrap_or(5).clamp(1, 30));
    let until = Instant::now() + CODE_TIMEOUT;
    let mut check_at = Instant::now() + interval;
    loop {
        if cancelled.load(Ordering::Relaxed) {
            return None;
        }
        if Instant::now() >= until {
            return Some(Err(
                "The sign-in code expired. Return to Hanasu to try again.".into(),
            ));
        }
        if Instant::now() < check_at {
            std::thread::sleep(Duration::from_millis(100));
            continue;
        }
        check_at = Instant::now() + interval;
        let Ok(response) = client
            .post(format!("{api}/token"))
            .json(&serde_json::json!({
                "device_auth_id": device.device_auth_id,
                "user_code": device.user_code,
            }))
            .send()
        else {
            // The connection may come back before the code expires.
            continue;
        };
        match response.status() {
            // The code hasn't been entered yet.
            StatusCode::FORBIDDEN | StatusCode::NOT_FOUND => {}
            status if status.is_success() => {
                return Some(match response.json::<DeviceGrant>() {
                    Ok(DeviceGrant {
                        authorization_code: Some(code),
                        code_verifier: Some(verifier),
                    }) => exchange(
                        &code,
                        &format!("{ISSUER}/deviceauth/callback"),
                        &verifier,
                    ),
                    _ => Err(EXCHANGE_ERROR.into()),
                });
            }
            _ => return Some(Err(EXCHANGE_ERROR.into())),
        }
    }
}

fn authorize_url(redirect: &str, verifier: &str, state: &str) -> String {
    let challenge = encode_base64url(&Sha256::digest(verifier.as_bytes()));
    Url::parse_with_params(
        &format!("{ISSUER}/oauth/authorize"),
        [
            ("response_type", "code"),
            ("client_id", CLIENT_ID),
            ("redirect_uri", redirect),
            ("scope", SCOPE),
            ("code_challenge", challenge.as_str()),
            ("code_challenge_method", "S256"),
            ("id_token_add_organizations", "true"),
            ("codex_cli_simplified_flow", "true"),
            ("state", state),
            ("originator", "codex_cli_rs"),
        ],
    )
    .expect("the sign-in URL is valid")
    .into()
}

fn random_token() -> Option<Zeroizing<String>> {
    let mut bytes = Zeroizing::new([0u8; 32]);
    getrandom::fill(bytes.as_mut_slice()).ok()?;
    Some(Zeroizing::new(encode_base64url(bytes.as_slice())))
}

fn wait_for_browser(
    listener: &TcpListener,
    redirect: &str,
    verifier: &str,
    state: &str,
    cancelled: &AtomicBool,
) -> Option<Result<Account, SetupError>> {
    let until = Instant::now() + SIGN_IN_TIMEOUT;
    loop {
        if cancelled.load(Ordering::Relaxed) {
            return None;
        }
        if Instant::now() >= until {
            return Some(Err(
                "Sign-in didn't finish. Return to Hanasu to try again.".into()
            ));
        }
        let Ok((mut stream, _)) = listener.accept() else {
            std::thread::sleep(Duration::from_millis(100));
            continue;
        };
        let Some(line) = request_line(&mut stream) else {
            continue;
        };
        match callback(&line, state) {
            Callback::Other => respond(&mut stream, "404 Not Found", "Not found."),
            Callback::Denied => {
                respond(
                    &mut stream,
                    "200 OK",
                    "Sign-in was cancelled. Return to Hanasu to try again.",
                );
                return Some(Err("ChatGPT sign-in was cancelled. Try again.".into()));
            }
            Callback::Code(code) => {
                let result = exchange(&code, redirect, verifier);
                respond(
                    &mut stream,
                    "200 OK",
                    match &result {
                        Ok(_) => "You're signed in. Close this tab and return to Hanasu.",
                        Err(error) => error.message(),
                    },
                );
                return Some(result);
            }
        }
    }
}

fn request_line(stream: &mut TcpStream) -> Option<String> {
    stream.set_nonblocking(false).ok()?;
    stream
        .set_read_timeout(Some(Duration::from_secs(2)))
        .ok()?;
    let mut request = Zeroizing::new(Vec::new());
    let mut chunk = Zeroizing::new([0u8; 1024]);
    while !request.windows(2).any(|window| window == b"\r\n") && request.len() < 8192 {
        match stream.read(chunk.as_mut_slice()) {
            Ok(0) | Err(_) => break,
            Ok(count) => request.extend_from_slice(&chunk[..count]),
        }
    }
    let end = request.windows(2).position(|window| window == b"\r\n")?;
    String::from_utf8(request[..end].to_vec()).ok()
}

#[derive(Debug, PartialEq, Eq)]
enum Callback {
    Code(String),
    Denied,
    Other,
}

/// Accepts only the redirect that carries this sign-in's state value.
fn callback(request_line: &str, state: &str) -> Callback {
    let mut parts = request_line.split(' ');
    let (Some("GET"), Some(target)) = (parts.next(), parts.next()) else {
        return Callback::Other;
    };
    let Ok(url) = Url::parse(&format!("http://127.0.0.1{target}")) else {
        return Callback::Other;
    };
    if url.path() != "/auth/callback" {
        return Callback::Other;
    }
    let value = |name: &str| {
        url.query_pairs()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.into_owned())
    };
    if value("state").as_deref() != Some(state) {
        return Callback::Other;
    }
    match value("code").filter(|code| !code.is_empty()) {
        Some(code) => Callback::Code(code),
        None => Callback::Denied,
    }
}

fn respond(stream: &mut TcpStream, status: &str, message: &str) {
    let body = format!(
        "<!doctype html><meta charset=\"utf-8\"><title>Hanasu</title>\
         <body style=\"font:16px system-ui;margin:15vh auto;max-width:28em;padding:0 1em\">\
         <h1 style=\"font-size:1.4em\">Hanasu</h1><p>{message}</p>"
    );
    let _ = write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\n\
         Cache-Control: no-store\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.flush();
}

fn exchange(code: &str, redirect: &str, verifier: &str) -> Result<Account, SetupError> {
    let response = client()?
        .post(format!("{ISSUER}/oauth/token"))
        .form(&[
            ("grant_type", "authorization_code"),
            ("code", code),
            ("redirect_uri", redirect),
            ("client_id", CLIENT_ID),
            ("code_verifier", verifier),
        ])
        .send()
        .map_err(|_| NETWORK_ERROR)?;
    if !response.status().is_success() {
        return Err(EXCHANGE_ERROR.into());
    }
    let tokens: Tokens = response.json().map_err(|_| EXCHANGE_ERROR)?;
    let mut session = session();
    let active = tokens.into_session(None)?;
    let account = active.account.clone();
    *session = Some(active);
    Ok(account)
}

const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

fn encode_base64url(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let group = chunk
            .iter()
            .enumerate()
            .fold(0u32, |group, (index, &byte)| {
                group | (u32::from(byte) << (16 - 8 * index))
            });
        for index in 0..=chunk.len() {
            text.push(ALPHABET[((group >> (18 - 6 * index)) & 63) as usize] as char);
        }
    }
    text
}

fn decode_base64url(text: &str) -> Option<Vec<u8>> {
    let text = text.trim_end_matches('=').as_bytes();
    if text.len() % 4 == 1 {
        return None;
    }
    let mut bytes = Vec::with_capacity(text.len() * 3 / 4);
    for chunk in text.chunks(4) {
        let mut group = 0u32;
        for (index, symbol) in chunk.iter().enumerate() {
            let value = ALPHABET.iter().position(|letter| letter == symbol)?;
            group |= (value as u32) << (18 - 6 * index);
        }
        for index in 0..chunk.len() - 1 {
            bytes.push((group >> (16 - 8 * index)) as u8);
        }
    }
    Some(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64url_matches_the_pkce_reference_and_round_trips() {
        // RFC 7636, appendix B.
        let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        assert_eq!(
            encode_base64url(&Sha256::digest(verifier.as_bytes())),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
        for bytes in [&b""[..], b"a", b"ab", b"abc", b"\xff\xfe\xfd\xfc"] {
            assert_eq!(decode_base64url(&encode_base64url(bytes)).unwrap(), bytes);
        }
        assert_eq!(decode_base64url("a"), None);
        assert_eq!(decode_base64url("a+b/"), None);
    }

    #[test]
    fn authorize_url_requests_a_pkce_code_for_the_loopback_redirect() {
        let url = Url::parse(&authorize_url(
            "http://127.0.0.1:1455/auth/callback",
            "verifier",
            "expected state",
        ))
        .unwrap();
        let value = |name: &str| {
            url.query_pairs()
                .find(|(key, _)| key == name)
                .map(|(_, value)| value.into_owned())
        };
        assert_eq!(url.origin().ascii_serialization(), ISSUER);
        assert_eq!(url.path(), "/oauth/authorize");
        assert_eq!(
            value("redirect_uri").unwrap(),
            "http://127.0.0.1:1455/auth/callback"
        );
        assert_eq!(value("state").unwrap(), "expected state");
        assert_eq!(value("code_challenge_method").unwrap(), "S256");
        assert_eq!(
            value("code_challenge").unwrap(),
            encode_base64url(&Sha256::digest(b"verifier"))
        );
        assert!(!url.as_str().contains("verifier"));
    }

    #[test]
    fn callback_requires_the_matching_state() {
        let line = |target: &str| format!("GET {target} HTTP/1.1");
        assert_eq!(
            callback(&line("/auth/callback?code=abc%2B1&state=s1"), "s1"),
            Callback::Code("abc+1".into())
        );
        assert_eq!(
            callback(&line("/auth/callback?code=abc&state=other"), "s1"),
            Callback::Other
        );
        assert_eq!(
            callback(&line("/auth/callback?code=abc"), "s1"),
            Callback::Other
        );
        assert_eq!(
            callback(&line("/auth/callback?error=access_denied&state=s1"), "s1"),
            Callback::Denied
        );
        assert_eq!(callback(&line("/favicon.ico"), "s1"), Callback::Other);
        assert_eq!(
            callback("POST /auth/callback?code=abc&state=s1 HTTP/1.1", "s1"),
            Callback::Other
        );
    }

    #[test]
    fn claims_provide_the_workspace_expiry_name_and_email() {
        let payload = encode_base64url(
            br#"{"exp":1234,"name":"Example Person","https://api.openai.com/auth":{"chatgpt_account_id":"workspace-1"},"https://api.openai.com/profile":{"email":"person@example.com"}}"#,
        );
        let claims = read_claims(&format!("header.{payload}.signature")).unwrap();
        assert_eq!(claims.exp, 1234);
        assert_eq!(claims.name.as_deref(), Some("Example Person"));
        assert_eq!(claims.auth.chatgpt_account_id.as_deref(), Some("workspace-1"));
        assert_eq!(claims.profile.email.as_deref(), Some("person@example.com"));
        assert!(read_claims("not a token").is_none());
    }

    #[test]
    fn device_code_reads_the_service_response() {
        let device: DeviceCode = serde_json::from_str(
            r#"{"device_auth_id":"d1","user_code":"AB12-CD34","interval":"5","expires_at":"x"}"#,
        )
        .unwrap();
        assert_eq!(device.user_code, "AB12-CD34");
        assert_eq!(device.interval, "5");
    }

    #[test]
    fn busy_port_is_asked_to_release() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            request_line(&mut stream).unwrap()
        });
        release_port(port);
        assert_eq!(server.join().unwrap(), "GET /cancel HTTP/1.1");
    }
}
