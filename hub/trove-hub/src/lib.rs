use argon2::password_hash::rand_core::OsRng as PwOsRng;
use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::Argon2;
use axum::body::Body;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{DefaultBodyLimit, FromRequestParts, Multipart, Path as AxPath, Query, State};
use axum::http::header::{self, HeaderName, HeaderValue};
use axum::http::request::Parts;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{Html, IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Form, Json, Router};
use futures_util::SinkExt;
use maud::{html, Html as Page, DOCTYPE};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::io::AsyncWriteExt;
use tokio_util::io::ReaderStream;
use trove_core::hlc::now_millis;
use trove_core::sync::{check_hello, message_name, sync_message_frames, SyncMessageAssembler};
use trove_core::{
    BlobReceiver, Category, DevicePublic, DeviceView, FileView, HubPairingCode, NoiseHandshake,
    SecureChannel, SyncMessage, TroveError, TrustBundle, Vault, CHUNK_SIZE,
};

const APP_CSS: &str = include_str!("../assets/app.css");
const ICON_SVG: &str = include_str!("../../../design/app-icon.svg");
const SESSION_COOKIE: &str = "trove_session";
const SESSION_MAX_AGE_SECS: i64 = 30 * 24 * 60 * 60;
const MAX_UPLOAD_BYTES: usize = 8 * 1024 * 1024 * 1024;

#[derive(Clone, Debug)]
pub struct HubConfig {
    pub data_dir: PathBuf,
    pub password: String,
    pub secure_cookies: bool,
    /// Public base URL used in pairing codes; derived from request headers when None.
    pub public_url: Option<String>,
    /// Webhook URLs seeded on first run (env `TROVE_WEBHOOK_URLS`). Persisted in
    /// `/data/webhooks.json` and editable from the Devices page / admin API.
    pub webhook_urls: Vec<String>,
}

#[derive(Clone)]
struct AppState {
    inner: Arc<Inner>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum PairDecision {
    Pending,
    Approved,
    Denied,
}

#[derive(Clone, Debug)]
struct PairingRequest {
    device: DevicePublic,
    name: String,
    platform: String,
    requested_at: u64,
}

#[derive(Clone, Debug)]
struct PairingInviteState {
    code: String,
    expires_at: u64,
    request: Option<PairingRequest>,
    decision: PairDecision,
    trust_bundle: Option<TrustBundle>,
}

struct Inner {
    vault: Mutex<Vault>,
    /// Session key (SHA-256 of the cookie token) -> expiry (unix seconds).
    /// Persisted to `/data/sessions.json` so deploys/restarts do not log browsers out.
    sessions: Mutex<HashMap<String, i64>>,
    sessions_path: PathBuf,
    pairing: Mutex<HashMap<String, PairingInviteState>>,
    sync_lock: tokio::sync::Mutex<()>,
    password_hash: String,
    secure_cookies: bool,
    inbox_dir: PathBuf,
    public_url: Option<String>,
    webhooks: Mutex<Vec<String>>,
    webhooks_path: PathBuf,
}

#[derive(Debug)]
enum HubError {
    NotFound(String),
    Forbidden,
    BadRequest(String),
    Core(TroveError),
    Internal(String),
}

impl From<TroveError> for HubError {
    fn from(value: TroveError) -> Self {
        match value {
            TroveError::NotFound(m) => HubError::NotFound(m),
            other => HubError::Core(other),
        }
    }
}

impl From<std::io::Error> for HubError {
    fn from(value: std::io::Error) -> Self {
        HubError::Internal(value.to_string())
    }
}

impl IntoResponse for HubError {
    fn into_response(self) -> Response {
        let (status, message) = match self {
            HubError::NotFound(m) => (StatusCode::NOT_FOUND, format!("Not found: {m}")),
            HubError::Forbidden => (
                StatusCode::FORBIDDEN,
                "Request origin is not allowed".into(),
            ),
            HubError::BadRequest(m) => (StatusCode::BAD_REQUEST, m),
            HubError::Core(e) => (StatusCode::BAD_REQUEST, e.to_string()),
            HubError::Internal(m) => (StatusCode::INTERNAL_SERVER_ERROR, m),
        };
        (status, Html(error_page(status, &message))).into_response()
    }
}

fn error_page(status: StatusCode, message: &str) -> String {
    format!(
        "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width, initial-scale=1\"><title>{code} · Trove Hub</title><link rel=\"stylesheet\" href=\"/static/app.css\"></head><body><main class=\"error-page\"><div class=\"brand\"><img src=\"/static/icon.svg\" alt=\"\"><span class=\"brand-name\">Trove Hub</span></div><p class=\"error-code\">{code}</p><h1>{title}</h1><p class=\"muted\">{message}</p><a class=\"btn primary\" href=\"/\">Back to library</a></main></body></html>",
        code = status.as_u16(),
        title = status.canonical_reason().unwrap_or("Something went wrong"),
        message = escape_html(message),
    )
}

fn escape_html(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

pub fn build_app(config: HubConfig) -> Result<Router, TroveError> {
    if config.password.is_empty() {
        return Err(TroveError::InvalidData(
            "TROVE_HUB_PASSWORD must not be empty".into(),
        ));
    }
    fs::create_dir_all(&config.data_dir)?;
    let inbox_dir = config.data_dir.join("inbox");
    fs::create_dir_all(&inbox_dir)?;
    let vault = if config.data_dir.join("vault.json").exists() {
        Vault::open(&config.data_dir)?
    } else {
        Vault::create(&config.data_dir, "Trove Hub", "Trove Hub", "hub")?
    };
    let password_hash = hash_password(&config.password).map_err(TroveError::Serialization)?;
    let sessions_path = config.data_dir.join("sessions.json");
    let sessions = load_sessions(&sessions_path);
    let webhooks_path = config.data_dir.join("webhooks.json");
    let webhooks = if webhooks_path.exists() {
        load_webhooks(&webhooks_path)
    } else {
        config.webhook_urls.clone()
    };
    let state = AppState {
        inner: Arc::new(Inner {
            vault: Mutex::new(vault),
            sessions: Mutex::new(sessions),
            sessions_path,
            pairing: Mutex::new(HashMap::new()),
            sync_lock: tokio::sync::Mutex::new(()),
            password_hash,
            secure_cookies: config.secure_cookies,
            inbox_dir,
            public_url: config
                .public_url
                .map(|u| u.trim_end_matches('/').to_string()),
            webhooks: Mutex::new(webhooks),
            webhooks_path,
        }),
    };
    Ok(router(state))
}

fn router(state: AppState) -> Router {
    Router::new()
        .route("/", get(library_page))
        .route("/login", get(login_page).post(login_submit))
        .route("/logout", post(logout))
        .route(
            "/upload",
            post(upload).layer(DefaultBodyLimit::max(MAX_UPLOAD_BYTES)),
        )
        .route("/files/{hash}", get(file_detail))
        .route("/files/{hash}/download", get(download_file))
        .route("/files/{hash}/raw", get(raw_file))
        .route("/files/{hash}/rename", post(rename_file))
        .route("/files/{hash}/tag", post(tag_file))
        .route("/files/{hash}/category", post(category_file))
        .route("/files/{hash}/star", post(star_file))
        .route("/files/{hash}/trash", post(trash_file))
        .route("/devices", get(devices_page))
        .route("/devices/invite", post(create_invite_form))
        .route("/devices/pair/{nonce}/approve", post(approve_pair_form))
        .route("/devices/pair/{nonce}/deny", post(deny_pair_form))
        .route("/devices/{device_id}/remove", post(remove_device_form))
        .route("/webhooks", post(add_webhook_form))
        .route("/webhooks/remove", post(remove_webhook_form))
        .route("/api/health", get(health))
        .route("/api/v1/admin/invites", post(api_create_invite))
        .route("/api/v1/admin/pair/{nonce}/approve", post(api_approve_pair))
        .route("/api/v1/admin/pair/{nonce}/deny", post(api_deny_pair))
        .route(
            "/api/v1/admin/devices/{device_id}/revoke",
            post(api_revoke_device),
        )
        .route("/api/v1/admin/state", get(api_admin_state))
        .route(
            "/api/v1/admin/webhooks",
            get(api_webhooks)
                .post(api_add_webhook)
                .delete(api_remove_webhook),
        )
        .route("/api/v1/pair/request", post(api_pair_request))
        .route("/api/v1/pair/status/{nonce}", get(api_pair_status))
        .route("/ws/sync", get(ws_sync))
        .route("/static/app.css", get(static_css))
        .route("/static/icon.svg", get(static_icon))
        .with_state(state)
}

// ───────────────────────────── webhooks ─────────────────────────────

fn load_webhooks(path: &Path) -> Vec<String> {
    fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str::<Vec<String>>(&s).ok())
        .unwrap_or_default()
}

fn save_webhooks(path: &Path, urls: &[String]) {
    if let Ok(json) = serde_json::to_string_pretty(urls) {
        let _ = fs::write(path, json);
    }
}

fn valid_webhook_url(url: &str) -> bool {
    (url.starts_with("http://") && url.len() > "http://".len())
        || (url.starts_with("https://") && url.len() > "https://".len())
}

fn add_webhook(state: &AppState, raw_url: &str) -> Result<(), HubError> {
    let url = raw_url.trim();
    if !valid_webhook_url(url) {
        return Err(HubError::BadRequest(
            "webhook URL must start with http:// or https://".into(),
        ));
    }
    let mut urls = state
        .inner
        .webhooks
        .lock()
        .unwrap_or_else(|p| p.into_inner());
    if !urls.iter().any(|existing| existing == url) {
        urls.push(url.to_string());
        save_webhooks(&state.inner.webhooks_path, &urls);
    }
    Ok(())
}

fn remove_webhook(state: &AppState, raw_url: &str) -> Result<(), HubError> {
    let url = raw_url.trim();
    let mut urls = state
        .inner
        .webhooks
        .lock()
        .unwrap_or_else(|p| p.into_inner());
    urls.retain(|existing| existing != url);
    save_webhooks(&state.inner.webhooks_path, &urls);
    Ok(())
}

/// POST `files.added` JSON to every configured webhook without blocking sync.
fn emit_files_added(state: &AppState, files: Vec<FileView>) {
    if files.is_empty() {
        return;
    }
    let urls: Vec<String> = state
        .inner
        .webhooks
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clone();
    if urls.is_empty() {
        return;
    }
    let (vault_id, hub_url, device_names) = {
        let vault = state.inner.vault.lock().unwrap_or_else(|p| p.into_inner());
        (
            vault.vault_id().to_string(),
            state.inner.public_url.clone(),
            vault
                .devices()
                .into_iter()
                .map(|d| (d.device_id, d.name))
                .collect::<HashMap<String, String>>(),
        )
    };
    let files_json: Vec<serde_json::Value> = files
        .iter()
        .map(|file| {
            serde_json::json!({
                "name": file.name,
                "content_hash": file.content_hash,
                "category": file.category.as_str(),
                "mime": file.mime,
                "size": file.size,
                "origin_device": file.origin_device,
                "origin_device_name": device_names.get(&file.origin_device).cloned().unwrap_or_default(),
                "origin_platform": file.origin_platform,
                "added_at": file.added_at,
                "captured_at": file.captured_at,
                "local_available": file.local_available,
                "starred": file.starred,
                "trashed": file.trashed,
                "tags": file.tags,
                "auto_tags": file.auto_tags,
            })
        })
        .collect();
    let payload = serde_json::json!({
        "event": "files.added",
        "vault_id": vault_id,
        "hub": hub_url,
        "files": files_json,
        "sent_at": now_millis(),
    });
    tokio::spawn(async move {
        let Ok(client) = reqwest::Client::builder()
            .timeout(Duration::from_secs(8))
            .build()
        else {
            return;
        };
        for url in urls {
            let _ = client.post(&url).json(&payload).send().await;
        }
    });
}

#[derive(Deserialize)]
struct WebhookForm {
    url: String,
}

async fn add_webhook_form(
    State(state): State<AppState>,
    _session: AuthSession,
    headers: HeaderMap,
    Form(form): Form<WebhookForm>,
) -> Result<Redirect, HubError> {
    require_same_origin(&headers)?;
    add_webhook(&state, &form.url)?;
    Ok(Redirect::to("/devices#webhooks"))
}

async fn remove_webhook_form(
    State(state): State<AppState>,
    _session: AuthSession,
    headers: HeaderMap,
    Form(form): Form<WebhookForm>,
) -> Result<Redirect, HubError> {
    require_same_origin(&headers)?;
    remove_webhook(&state, &form.url)?;
    Ok(Redirect::to("/devices#webhooks"))
}

async fn api_webhooks(
    State(state): State<AppState>,
    _session: AuthSession,
) -> Json<serde_json::Value> {
    let webhooks = state
        .inner
        .webhooks
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clone();
    Json(serde_json::json!({ "webhooks": webhooks }))
}

#[derive(Deserialize)]
struct WebhookApiBody {
    url: String,
}

async fn api_add_webhook(
    State(state): State<AppState>,
    _session: AuthSession,
    headers: HeaderMap,
    Json(body): Json<WebhookApiBody>,
) -> Result<Json<serde_json::Value>, HubError> {
    require_same_origin(&headers)?;
    add_webhook(&state, &body.url)?;
    Ok(Json(serde_json::json!({ "status": "ok" })))
}

async fn api_remove_webhook(
    State(state): State<AppState>,
    _session: AuthSession,
    headers: HeaderMap,
    Json(body): Json<WebhookApiBody>,
) -> Result<Json<serde_json::Value>, HubError> {
    require_same_origin(&headers)?;
    remove_webhook(&state, &body.url)?;
    Ok(Json(serde_json::json!({ "status": "ok" })))
}

// ───────────────────────────── auth ─────────────────────────────

struct AuthSession {
    token: String,
}

impl FromRequestParts<AppState> for AuthSession {
    type Rejection = Response;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        if let Some(token) = session_token(&parts.headers) {
            let key = session_key(&token);
            let now = now_secs();
            let sessions = state
                .inner
                .sessions
                .lock()
                .unwrap_or_else(|p| p.into_inner());
            if let Some(expires_at) = sessions.get(&key) {
                if *expires_at > now {
                    return Ok(AuthSession { token: key });
                }
            }
        }
        Err(Redirect::to("/login").into_response())
    }
}

fn session_token(headers: &HeaderMap) -> Option<String> {
    let cookie = headers.get(header::COOKIE)?.to_str().ok()?;
    for part in cookie.split(';') {
        let part = part.trim();
        if let Some(value) = part.strip_prefix(&format!("{SESSION_COOKIE}=")) {
            if !value.is_empty() && value.bytes().all(|b| b.is_ascii_alphanumeric()) {
                return Some(value.to_string());
            }
        }
    }
    None
}

fn hash_password(password: &str) -> Result<String, String> {
    let salt = SaltString::generate(&mut PwOsRng);
    Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .map(|h| h.to_string())
        .map_err(|e| e.to_string())
}

fn verify_password(password: &str, hash: &str) -> bool {
    let Ok(parsed) = PasswordHash::new(hash) else {
        return false;
    };
    Argon2::default()
        .verify_password(password.as_bytes(), &parsed)
        .is_ok()
}

fn new_session_token() -> String {
    let mut bytes = [0u8; 32];
    rand::thread_rng().fill_bytes(&mut bytes);
    hex::encode(bytes)
}

/// Only hashes of session tokens are persisted.
fn session_key(token: &str) -> String {
    trove_core::identity::sha256_hex(token.as_bytes())
}

fn load_sessions(path: &Path) -> HashMap<String, i64> {
    let now = now_secs();
    let loaded: HashMap<String, i64> = fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default();
    loaded.into_iter().filter(|(_, exp)| *exp > now).collect()
}

fn save_sessions(path: &Path, sessions: &HashMap<String, i64>) {
    let Ok(bytes) = serde_json::to_vec(sessions) else {
        return;
    };
    let tmp = path.with_extension("json.tmp");
    if fs::write(&tmp, bytes).is_err() {
        return;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600));
    }
    let _ = fs::rename(&tmp, path);
}

fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn session_cookie(state: &AppState, token: &str) -> String {
    let mut cookie = format!(
        "{SESSION_COOKIE}={token}; HttpOnly; SameSite=Strict; Path=/; Max-Age={SESSION_MAX_AGE_SECS}"
    );
    if state.inner.secure_cookies {
        cookie.push_str("; Secure");
    }
    cookie
}

fn cookie_header(state: &AppState, token: &str) -> HeaderValue {
    HeaderValue::from_str(&session_cookie(state, token)).expect("ascii cookie")
}

/// Basic same-origin check for state-changing requests. Browsers send `Origin`
/// on cross-site POSTs; SameSite=Strict is the primary defence. Requests with
/// no Origin (curl, native clients) are allowed once they carry a session.
fn require_same_origin(headers: &HeaderMap) -> Result<(), HubError> {
    if let Some(origin) = headers.get(header::ORIGIN).and_then(|v| v.to_str().ok()) {
        let authority = origin
            .split_once("://")
            .map(|(_, rest)| rest)
            .unwrap_or(origin)
            .trim_end_matches('/');
        let host = headers
            .get(header::HOST)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        if host.is_empty() || authority != host {
            return Err(HubError::Forbidden);
        }
    }
    Ok(())
}

#[derive(Deserialize)]
struct LoginForm {
    password: String,
}

async fn login_page() -> Page {
    login_html(false)
}

async fn login_submit(State(state): State<AppState>, Form(form): Form<LoginForm>) -> Response {
    if !verify_password(&form.password, &state.inner.password_hash) {
        return (StatusCode::UNAUTHORIZED, login_html(true)).into_response();
    }
    let token = new_session_token();
    let snapshot = {
        let mut sessions = state
            .inner
            .sessions
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        let now = now_secs();
        sessions.retain(|_, expires_at| *expires_at > now);
        sessions.insert(session_key(&token), now + SESSION_MAX_AGE_SECS);
        sessions.clone()
    };
    save_sessions(&state.inner.sessions_path, &snapshot);
    let mut response = Redirect::to("/").into_response();
    response
        .headers_mut()
        .insert(header::SET_COOKIE, cookie_header(&state, &token));
    response
}

async fn logout(
    State(state): State<AppState>,
    session: AuthSession,
    headers: HeaderMap,
) -> Result<Response, HubError> {
    require_same_origin(&headers)?;
    let snapshot = {
        let mut sessions = state
            .inner
            .sessions
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        sessions.remove(&session.token);
        sessions.clone()
    };
    save_sessions(&state.inner.sessions_path, &snapshot);
    let mut response = Redirect::to("/login").into_response();
    response.headers_mut().insert(
        header::SET_COOKIE,
        HeaderValue::from_str(&format!(
            "{SESSION_COOKIE}=; HttpOnly; SameSite=Strict; Path=/; Max-Age=0"
        ))
        .unwrap(),
    );
    Ok(response)
}

// ───────────────────────────── remote pairing ─────────────────────────────

#[derive(Clone, Debug)]
struct InviteCreated {
    nonce: String,
    code: String,
    expires_at: u64,
}

/// Render the pairing code as an inline SVG QR (dark on warm white) for the
/// Devices page. Low error correction keeps the dense long code scannable.
fn pairing_qr_svg(code: &str) -> Option<String> {
    use qrcode::render::svg;
    use qrcode::{EcLevel, QrCode};
    let qr = QrCode::with_error_correction_level(code.as_bytes(), EcLevel::L).ok()?;
    Some(
        qr.render::<svg::Color>()
            .min_dimensions(300, 300)
            .quiet_zone(true)
            .dark_color(svg::Color("#211c16"))
            .light_color(svg::Color("#fffdf8"))
            .build(),
    )
}

fn public_base_url(state: &AppState, headers: &HeaderMap) -> String {
    if let Some(url) = &state.inner.public_url {
        return url.clone();
    }
    let proto = headers
        .get("x-forwarded-proto")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("http");
    let host = headers
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("127.0.0.1:8080");
    format!("{proto}://{host}")
}

fn create_hub_invite(
    state: &AppState,
    headers: &HeaderMap,
    ttl_ms: u64,
) -> Result<InviteCreated, HubError> {
    let now = now_millis();
    let invite = {
        let mut vault = state.inner.vault.lock().unwrap_or_else(|p| p.into_inner());
        vault.create_invite(now, ttl_ms)?
    };
    let hub_url = public_base_url(state, headers);
    let code = HubPairingCode::new(hub_url, invite.clone()).to_code()?;
    {
        let mut pairing = state
            .inner
            .pairing
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        pairing.retain(|_, rec| rec.expires_at > now || rec.request.is_some());
        pairing.insert(
            invite.nonce.clone(),
            PairingInviteState {
                code: code.clone(),
                expires_at: invite.expires_at,
                request: None,
                decision: PairDecision::Pending,
                trust_bundle: None,
            },
        );
    }
    Ok(InviteCreated {
        nonce: invite.nonce,
        code,
        expires_at: invite.expires_at,
    })
}

fn approve_hub_pair(state: &AppState, nonce: &str) -> Result<TrustBundle, HubError> {
    let now = now_millis();
    let request = {
        let pairing = state
            .inner
            .pairing
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        let rec = pairing
            .get(nonce)
            .ok_or_else(|| HubError::NotFound("pairing invite".into()))?;
        if let Some(bundle) = &rec.trust_bundle {
            return Ok(bundle.clone());
        }
        rec.request
            .clone()
            .ok_or_else(|| HubError::BadRequest("no device has claimed this invite yet".into()))?
    };
    let bundle = {
        let mut vault = state.inner.vault.lock().unwrap_or_else(|p| p.into_inner());
        vault.pair_device(
            nonce,
            request.device.clone(),
            &request.name,
            &request.platform,
            now,
        )?;
        vault.trust_bundle(now)?
    };
    {
        let mut pairing = state
            .inner
            .pairing
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        if let Some(rec) = pairing.get_mut(nonce) {
            rec.decision = PairDecision::Approved;
            rec.trust_bundle = Some(bundle.clone());
        }
    }
    Ok(bundle)
}

fn deny_hub_pair(state: &AppState, nonce: &str) -> Result<(), HubError> {
    let mut pairing = state
        .inner
        .pairing
        .lock()
        .unwrap_or_else(|p| p.into_inner());
    let rec = pairing
        .get_mut(nonce)
        .ok_or_else(|| HubError::NotFound("pairing invite".into()))?;
    if rec.decision == PairDecision::Approved {
        return Err(HubError::BadRequest("already approved".into()));
    }
    rec.decision = PairDecision::Denied;
    Ok(())
}

async fn create_invite_form(
    State(state): State<AppState>,
    _session: AuthSession,
    headers: HeaderMap,
) -> Result<Redirect, HubError> {
    require_same_origin(&headers)?;
    let invite = create_hub_invite(&state, &headers, 10 * 60 * 1000)?;
    Ok(Redirect::to(&format!("/devices?invite={}", invite.nonce)))
}

async fn approve_pair_form(
    State(state): State<AppState>,
    _session: AuthSession,
    headers: HeaderMap,
    AxPath(nonce): AxPath<String>,
) -> Result<Redirect, HubError> {
    require_same_origin(&headers)?;
    approve_hub_pair(&state, &nonce)?;
    Ok(Redirect::to("/devices"))
}

async fn deny_pair_form(
    State(state): State<AppState>,
    _session: AuthSession,
    headers: HeaderMap,
    AxPath(nonce): AxPath<String>,
) -> Result<Redirect, HubError> {
    require_same_origin(&headers)?;
    deny_hub_pair(&state, &nonce)?;
    Ok(Redirect::to("/devices"))
}

async fn remove_device_form(
    State(state): State<AppState>,
    _session: AuthSession,
    headers: HeaderMap,
    AxPath(device_id): AxPath<String>,
) -> Result<Redirect, HubError> {
    require_same_origin(&headers)?;
    revoke_device_now(&state, &device_id)?;
    Ok(Redirect::to("/devices"))
}

async fn api_revoke_device(
    State(state): State<AppState>,
    _session: AuthSession,
    headers: HeaderMap,
    AxPath(device_id): AxPath<String>,
) -> Result<Json<serde_json::Value>, HubError> {
    require_same_origin(&headers)?;
    revoke_device_now(&state, &device_id)?;
    Ok(Json(serde_json::json!({
        "status": "revoked",
        "device_id": device_id,
    })))
}

/// Lightweight state fingerprint polled by the Devices page so pairing/removal
/// changes made by devices or another browser tab appear without a manual refresh.
fn admin_state(state: &AppState) -> Result<(String, usize, usize, usize), HubError> {
    let (pending, active, removed) = {
        let vault = state.inner.vault.lock().unwrap_or_else(|p| p.into_inner());
        let devices = vault.devices();
        let active = devices.iter().filter(|d| !d.revoked).count();
        let removed = devices.iter().filter(|d| d.revoked).count();
        drop(vault);
        let pairing = state
            .inner
            .pairing
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        let pending = pairing
            .values()
            .filter(|rec| rec.decision == PairDecision::Pending && rec.request.is_some())
            .count();
        (pending, active, removed)
    };
    let fingerprint = format!("p{pending}-a{active}-r{removed}");
    Ok((fingerprint, pending, active, removed))
}

async fn api_admin_state(
    State(state): State<AppState>,
    _session: AuthSession,
) -> Result<Json<serde_json::Value>, HubError> {
    let (fingerprint, pending, active, removed) = admin_state(&state)?;
    Ok(Json(serde_json::json!({
        "fingerprint": fingerprint,
        "pending": pending,
        "trusted": active,
        "removed": removed,
    })))
}

fn revoke_device_now(state: &AppState, device_id: &str) -> Result<(), HubError> {
    let now = now_millis();
    let mut vault = state.inner.vault.lock().unwrap_or_else(|p| p.into_inner());
    if device_id == vault.self_device_id() {
        return Err(HubError::BadRequest("this Hub cannot remove itself".into()));
    }
    vault.revoke_device(device_id, "removed from Hub devices page", now)?;
    Ok(())
}

async fn api_create_invite(
    State(state): State<AppState>,
    _session: AuthSession,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, HubError> {
    require_same_origin(&headers)?;
    let invite = create_hub_invite(&state, &headers, 10 * 60 * 1000)?;
    Ok(Json(serde_json::json!({
        "code": invite.code,
        "nonce": invite.nonce,
        "expires_at": invite.expires_at,
    })))
}

#[derive(Deserialize)]
struct PairRequestBody {
    code: String,
    device: DevicePublic,
    name: String,
    platform: String,
}

async fn api_pair_request(
    State(state): State<AppState>,
    Json(body): Json<PairRequestBody>,
) -> Result<(StatusCode, Json<serde_json::Value>), HubError> {
    let now = now_millis();
    let parsed =
        HubPairingCode::from_code(&body.code).map_err(|e| HubError::BadRequest(e.to_string()))?;
    parsed
        .invite
        .verify(now)
        .map_err(|e| HubError::BadRequest(e.to_string()))?;
    body.device
        .validate()
        .map_err(|e| HubError::BadRequest(e.to_string()))?;
    if body.name.trim().is_empty() || body.platform.trim().is_empty() {
        return Err(HubError::BadRequest(
            "device name and platform are required".into(),
        ));
    }
    let vault_id = state
        .inner
        .vault
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .vault_id()
        .to_string();
    if parsed.invite.vault != vault_id {
        return Err(HubError::BadRequest(
            "invite belongs to another vault".into(),
        ));
    }
    {
        let mut pairing = state
            .inner
            .pairing
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        let rec = pairing.get_mut(&parsed.invite.nonce).ok_or_else(|| {
            HubError::BadRequest("pairing invite is not active on this Hub".into())
        })?;
        if rec.code != body.code.trim() {
            return Err(HubError::BadRequest(
                "pairing code does not match this Hub's invite".into(),
            ));
        }
        if rec.expires_at <= now {
            return Err(HubError::BadRequest("pairing invite has expired".into()));
        }
        if rec.decision != PairDecision::Pending {
            return Err(HubError::BadRequest(
                "pairing invite is no longer pending".into(),
            ));
        }
        if rec.request.is_some() {
            return Err(HubError::BadRequest(
                "pairing invite was already claimed".into(),
            ));
        }
        rec.request = Some(PairingRequest {
            device: body.device,
            name: body.name.trim().chars().take(64).collect(),
            platform: body.platform.trim().chars().take(32).collect(),
            requested_at: now,
        });
    }
    Ok((
        StatusCode::ACCEPTED,
        Json(serde_json::json!({
            "status": "pending",
            "nonce": parsed.invite.nonce,
        })),
    ))
}

async fn api_pair_status(
    State(state): State<AppState>,
    AxPath(nonce): AxPath<String>,
) -> Result<Json<serde_json::Value>, HubError> {
    let pairing = state
        .inner
        .pairing
        .lock()
        .unwrap_or_else(|p| p.into_inner());
    let rec = pairing
        .get(&nonce)
        .ok_or_else(|| HubError::NotFound("pairing invite".into()))?;
    let payload = match rec.decision {
        PairDecision::Pending => serde_json::json!({ "status": "pending" }),
        PairDecision::Denied => serde_json::json!({ "status": "denied" }),
        PairDecision::Approved => serde_json::json!({
            "status": "approved",
            "trust_bundle": rec.trust_bundle,
        }),
    };
    Ok(Json(payload))
}

async fn api_approve_pair(
    State(state): State<AppState>,
    _session: AuthSession,
    headers: HeaderMap,
    AxPath(nonce): AxPath<String>,
) -> Result<Json<serde_json::Value>, HubError> {
    require_same_origin(&headers)?;
    approve_hub_pair(&state, &nonce)?;
    Ok(Json(serde_json::json!({ "status": "approved" })))
}

async fn api_deny_pair(
    State(state): State<AppState>,
    _session: AuthSession,
    headers: HeaderMap,
    AxPath(nonce): AxPath<String>,
) -> Result<Json<serde_json::Value>, HubError> {
    require_same_origin(&headers)?;
    deny_hub_pair(&state, &nonce)?;
    Ok(Json(serde_json::json!({ "status": "denied" })))
}

// ───────────────────────────── encrypted WSS sync ─────────────────────────────

async fn ws_sync(ws: WebSocketUpgrade, State(state): State<AppState>) -> Response {
    ws.max_message_size(8 * 1024 * 1024)
        .on_upgrade(move |socket| handle_sync_socket(socket, state))
}

async fn handle_sync_socket(mut socket: WebSocket, state: AppState) {
    let _serial = state.inner.sync_lock.lock().await;
    if let Err(e) = run_hub_socket(&mut socket, &state).await {
        eprintln!("hub sync session ended: {e:?}");
    }
    let _ = socket.close().await;
}

async fn recv_ws_binary(socket: &mut WebSocket) -> Result<Option<Vec<u8>>, HubError> {
    loop {
        match socket.recv().await {
            Some(Ok(Message::Binary(bytes))) => {
                // Empty binary frames are proxy keepalives, never valid Noise/sync frames.
                if bytes.is_empty() {
                    continue;
                }
                return Ok(Some(bytes.to_vec()));
            }
            Some(Ok(Message::Ping(_))) | Some(Ok(Message::Pong(_))) => continue,
            Some(Ok(Message::Close(_))) | None => return Ok(None),
            Some(Ok(Message::Text(_))) => {
                return Err(HubError::BadRequest("text frame on binary channel".into()))
            }
            Some(Err(e)) => return Err(HubError::Internal(format!("websocket receive: {e}"))),
        }
    }
}

/// Accumulate a Noise XX handshake message (m1=32, m3=64 bytes for empty
/// payloads) in case a proxy splits the WebSocket binary message.
async fn recv_ws_handshake(
    socket: &mut WebSocket,
    expected_len: usize,
) -> Result<Vec<u8>, HubError> {
    let mut buffer = Vec::with_capacity(expected_len);
    while buffer.len() < expected_len {
        let Some(part) = recv_ws_binary(socket).await? else {
            return Err(HubError::BadRequest(format!(
                "missing noise message (received {} of {} bytes)",
                buffer.len(),
                expected_len
            )));
        };
        buffer.extend_from_slice(&part);
        if buffer.len() > expected_len {
            return Err(HubError::BadRequest(format!(
                "noise handshake frame too large ({} bytes, expected {})",
                buffer.len(),
                expected_len
            )));
        }
    }
    Ok(buffer)
}

async fn send_ws_binary(socket: &mut WebSocket, bytes: Vec<u8>) -> Result<(), HubError> {
    socket
        .send(Message::Binary(bytes.into()))
        .await
        .map_err(|e| HubError::Internal(format!("websocket send: {e}")))
}

async fn send_sync(
    socket: &mut WebSocket,
    channel: &mut SecureChannel,
    message: &SyncMessage,
) -> Result<(), HubError> {
    let plain = message.encode()?;
    for frame in sync_message_frames(&plain) {
        let sealed = channel.seal(&frame)?;
        send_ws_binary(socket, sealed).await?;
    }
    Ok(())
}

async fn recv_sync(
    socket: &mut WebSocket,
    channel: &mut SecureChannel,
) -> Result<Option<SyncMessage>, HubError> {
    let mut assembler = SyncMessageAssembler::new();
    loop {
        let Some(frame) = recv_ws_binary(socket).await? else {
            return Ok(None);
        };
        let plain = channel.open(&frame)?;
        let Some(plain) = assembler.feed(plain)? else {
            continue;
        };
        let message = SyncMessage::decode(&plain)?;
        if let SyncMessage::Error { code, message } = &message {
            return Err(HubError::BadRequest(format!(
                "peer error {code}: {message}"
            )));
        }
        return Ok(Some(message));
    }
}

async fn run_hub_socket(socket: &mut WebSocket, state: &AppState) -> Result<(), HubError> {
    let hub_identity = {
        let vault = state.inner.vault.lock().unwrap_or_else(|p| p.into_inner());
        vault.identity().clone()
    };
    let mut handshake = NoiseHandshake::responder(&hub_identity)?;

    let m1 = recv_ws_handshake(socket, 32).await?;
    handshake.read(&m1)?;
    let m2 = handshake.write(&[])?;
    send_ws_binary(socket, m2).await?;
    let m3 = recv_ws_handshake(socket, 64).await?;
    handshake.read(&m3)?;
    if !handshake.is_finished() {
        return Err(HubError::BadRequest(
            "noise handshake did not finish".into(),
        ));
    }
    let (mut channel, remote_static) = handshake.finish()?;
    let remote_key_hex = hex::encode(&remote_static);

    let device_id = {
        let vault = state.inner.vault.lock().unwrap_or_else(|p| p.into_inner());
        vault
            .device_id_for_noise_key(&remote_key_hex)
            .ok_or_else(|| HubError::Forbidden)?
    };

    let result = hub_sync_session(socket, &mut channel, state, &device_id).await;
    if let Err(e) = &result {
        let message = match e {
            HubError::Forbidden => "device is not trusted or has been revoked".to_string(),
            other => format!("{other:?}"),
        };
        let _ = send_sync(
            socket,
            &mut channel,
            &SyncMessage::Error {
                code: "sync_failed".into(),
                message: message.chars().take(300).collect(),
            },
        )
        .await;
    }
    result
}

async fn hub_sync_session(
    socket: &mut WebSocket,
    channel: &mut SecureChannel,
    state: &AppState,
    expected_device: &str,
) -> Result<(), HubError> {
    let (vault_id, hub_hello) = {
        let vault = state.inner.vault.lock().unwrap_or_else(|p| p.into_inner());
        (vault.vault_id().to_string(), SyncMessage::hello(&vault))
    };

    // 1) Hello exchange.
    let hello = recv_sync(socket, channel)
        .await?
        .ok_or_else(|| HubError::BadRequest("expected hello".into()))?;
    let (_peer_device, peer_clock) = check_hello(&hello, &vault_id, Some(expected_device))?;
    send_sync(socket, channel, &hub_hello).await?;

    // 2) Device -> Hub ledger ops, then Hub -> Device ledger ops.
    let existing_hashes: HashSet<String> = {
        let vault = state.inner.vault.lock().unwrap_or_else(|p| p.into_inner());
        vault
            .list_files(true)
            .into_iter()
            .map(|file| file.content_hash)
            .collect()
    };
    loop {
        let message = recv_sync(socket, channel)
            .await?
            .ok_or_else(|| HubError::BadRequest("connection closed during ledger sync".into()))?;
        match message {
            SyncMessage::Ops { ops } => {
                let mut vault = state.inner.vault.lock().unwrap_or_else(|p| p.into_inner());
                for op in ops {
                    vault.apply_remote(op)?;
                }
            }
            SyncMessage::OpsDone { .. } => break,
            other => {
                return Err(HubError::BadRequest(format!(
                    "expected ops/ops_done, got {}",
                    message_name(&other)
                )))
            }
        }
    }
    let new_hashes: HashSet<String> = {
        let vault = state.inner.vault.lock().unwrap_or_else(|p| p.into_inner());
        vault
            .list_files(true)
            .into_iter()
            .filter(|file| !existing_hashes.contains(&file.content_hash))
            .map(|file| file.content_hash)
            .collect()
    };

    let (ops_to_send, hub_clock, hub_wants) = {
        let vault = state.inner.vault.lock().unwrap_or_else(|p| p.into_inner());
        (
            vault.ops_missing(&peer_clock),
            vault.vector_clock(),
            vault.wanted_blobs(),
        )
    };
    if !ops_to_send.is_empty() {
        send_sync(socket, channel, &SyncMessage::Ops { ops: ops_to_send }).await?;
    }
    send_sync(socket, channel, &SyncMessage::OpsDone { clock: hub_clock }).await?;

    // 3) Hub pulls wanted blobs from the device, then device pulls from Hub.
    send_sync(
        socket,
        channel,
        &SyncMessage::WantedBlobs { files: hub_wants },
    )
    .await?;
    let mut receiver = BlobReceiver::new();
    loop {
        let message = recv_sync(socket, channel).await?.ok_or_else(|| {
            HubError::BadRequest("connection closed while receiving blobs".into())
        })?;
        match message {
            SyncMessage::Manifest { manifest } => {
                let mut vault = state.inner.vault.lock().unwrap_or_else(|p| p.into_inner());
                receiver.on_manifest(&mut vault, manifest)?;
            }
            SyncMessage::Chunk {
                content_hash,
                index,
                data,
            } => {
                let mut vault = state.inner.vault.lock().unwrap_or_else(|p| p.into_inner());
                receiver.on_chunk(&mut vault, &content_hash, index, &data)?;
            }
            SyncMessage::BlobDone { content_hash } => {
                let mut vault = state.inner.vault.lock().unwrap_or_else(|p| p.into_inner());
                receiver.on_done(&mut vault, &content_hash)?;
            }
            SyncMessage::BlobUnavailable { content_hash } => {
                receiver.on_unavailable(&content_hash);
            }
            SyncMessage::PullDone => break,
            other => {
                return Err(HubError::BadRequest(format!(
                    "expected blob frames or pull_done, got {}",
                    message_name(&other)
                )))
            }
        }
    }

    // Emit new-file webhooks once the Hub has pulled the device's blobs too.
    if !new_hashes.is_empty() {
        let added_from_device: Vec<FileView> = {
            let vault = state.inner.vault.lock().unwrap_or_else(|p| p.into_inner());
            vault
                .list_files(true)
                .into_iter()
                .filter(|file| new_hashes.contains(&file.content_hash))
                .collect()
        };
        emit_files_added(state, added_from_device);
    }

    let wanted = recv_sync(socket, channel)
        .await?
        .ok_or_else(|| HubError::BadRequest("expected wanted_blobs".into()))?;
    let device_wants = match wanted {
        SyncMessage::WantedBlobs { files } => files,
        other => {
            return Err(HubError::BadRequest(format!(
                "expected wanted_blobs, got {}",
                message_name(&other)
            )))
        }
    };
    for wanted in device_wants {
        serve_wanted_blob(
            socket,
            channel,
            state,
            &wanted.content_hash,
            &wanted.manifest_hash,
        )
        .await?;
    }
    send_sync(socket, channel, &SyncMessage::PullDone).await?;
    send_sync(socket, channel, &SyncMessage::SyncComplete).await?;
    Ok(())
}

/// Send one file (manifest + chunks + done) or blob_unavailable if the Hub does
/// not currently hold the bytes. Shared by Hub->device serving.
async fn serve_wanted_blob(
    socket: &mut WebSocket,
    channel: &mut SecureChannel,
    state: &AppState,
    content_hash: &str,
    manifest_hash: &str,
) -> Result<(), HubError> {
    let manifest = {
        let vault = state.inner.vault.lock().unwrap_or_else(|p| p.into_inner());
        if !vault.has_blob(content_hash) {
            None
        } else {
            match vault.manifest_for(content_hash) {
                Ok(manifest) if manifest.hash()? == manifest_hash => Some(manifest),
                _ => None,
            }
        }
    };
    let Some(manifest) = manifest else {
        return send_sync(
            socket,
            channel,
            &SyncMessage::BlobUnavailable {
                content_hash: content_hash.to_string(),
            },
        )
        .await;
    };
    send_sync(
        socket,
        channel,
        &SyncMessage::Manifest {
            manifest: manifest.clone(),
        },
    )
    .await?;
    for index in 0..manifest.chunks.len() as u32 {
        let data = {
            let vault = state.inner.vault.lock().unwrap_or_else(|p| p.into_inner());
            vault.read_blob_chunk(&manifest, index)?
        };
        if data.len() > CHUNK_SIZE as usize {
            return Err(HubError::Internal("chunk exceeds configured size".into()));
        }
        send_sync(
            socket,
            channel,
            &SyncMessage::Chunk {
                content_hash: manifest.content_hash.clone(),
                index,
                data,
            },
        )
        .await?;
    }
    send_sync(
        socket,
        channel,
        &SyncMessage::BlobDone {
            content_hash: manifest.content_hash.clone(),
        },
    )
    .await
}

// ───────────────────────────── pages ─────────────────────────────

async fn health() -> Json<serde_json::Value> {
    Json(serde_json::json!({
        "status": "ok",
        "service": "trove-hub",
        "version": env!("CARGO_PKG_VERSION"),
    }))
}

async fn static_css() -> Response {
    (
        [
            (header::CONTENT_TYPE, "text/css; charset=utf-8"),
            (header::CACHE_CONTROL, "public, max-age=300"),
        ],
        APP_CSS,
    )
        .into_response()
}

async fn static_icon() -> Response {
    (
        [
            (header::CONTENT_TYPE, "image/svg+xml"),
            (header::CACHE_CONTROL, "public, max-age=300"),
        ],
        ICON_SVG,
    )
        .into_response()
}

#[derive(Deserialize, Default)]
struct LibraryQuery {
    category: Option<String>,
    q: Option<String>,
    trash: Option<String>,
}

async fn library_page(
    State(state): State<AppState>,
    _session: AuthSession,
    Query(query): Query<LibraryQuery>,
) -> Result<Page, HubError> {
    let trash_view = query.trash.as_deref() == Some("1");
    let selected = query.category.as_deref().and_then(Category::parse);
    let search = query.q.unwrap_or_default().trim().to_string();
    let (vault_name, files, counts, device_names) = {
        let vault = state.inner.vault.lock().unwrap_or_else(|p| p.into_inner());
        let mut counts: HashMap<Category, usize> = HashMap::new();
        for f in vault.list_files(false) {
            *counts.entry(f.category).or_default() += 1;
        }
        let mut files: Vec<FileView> = vault.list_files(true);
        files.retain(|f| if trash_view { f.trashed } else { !f.trashed });
        if let Some(cat) = selected {
            files.retain(|f| f.category == cat);
        }
        if !search.is_empty() {
            let needle = search.to_lowercase();
            files.retain(|f| {
                f.name.to_lowercase().contains(&needle)
                    || f.category.label().to_lowercase().contains(&needle)
                    || f.tags.iter().any(|t| t.to_lowercase().contains(&needle))
                    || f.auto_tags
                        .iter()
                        .any(|t| t.to_lowercase().contains(&needle))
            });
        }
        files.sort_by(|a, b| b.added_at.cmp(&a.added_at).then(a.name.cmp(&b.name)));
        let devices = vault.devices();
        let names: HashMap<String, String> =
            devices.into_iter().map(|d| (d.device_id, d.name)).collect();
        (vault.vault_name().to_string(), files, counts, names)
    };
    Ok(shell(
        "Library",
        "library",
        library_body(
            &vault_name,
            &files,
            &counts,
            selected,
            &search,
            trash_view,
            &device_names,
        ),
    ))
}

#[derive(Deserialize, Default)]
struct DevicesQuery {
    invite: Option<String>,
}

struct PendingPairView {
    nonce: String,
    name: String,
    platform: String,
    requested_at: u64,
}

async fn devices_page(
    State(state): State<AppState>,
    _session: AuthSession,
    Query(query): Query<DevicesQuery>,
) -> Page {
    let (vault_id, vault_name, devices, policy) = {
        let vault = state.inner.vault.lock().unwrap_or_else(|p| p.into_inner());
        (
            vault.vault_id().to_string(),
            vault.vault_name().to_string(),
            vault.devices(),
            vault.policy().clone(),
        )
    };
    let (invite_code, pending) = {
        let pairing = state
            .inner
            .pairing
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        let invite_code = query
            .invite
            .as_ref()
            .and_then(|nonce| pairing.get(nonce))
            .map(|rec| rec.code.clone());
        let mut pending: Vec<PendingPairView> = pairing
            .iter()
            .filter(|(_, rec)| rec.decision == PairDecision::Pending && rec.request.is_some())
            .filter_map(|(nonce, rec)| {
                rec.request.as_ref().map(|req| PendingPairView {
                    nonce: nonce.clone(),
                    name: req.name.clone(),
                    platform: req.platform.clone(),
                    requested_at: req.requested_at,
                })
            })
            .collect();
        pending.sort_by_key(|p| p.requested_at);
        (invite_code, pending)
    };
    let state_fp = admin_state(&state)
        .map(|(fp, _, _, _)| fp)
        .unwrap_or_default();
    let webhooks = state
        .inner
        .webhooks
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clone();
    shell(
        "Devices",
        "devices",
        devices_body(
            &vault_id,
            &vault_name,
            &devices,
            &policy,
            invite_code.as_deref(),
            &pending,
            &state_fp,
            &webhooks,
        ),
    )
}

async fn file_detail(
    State(state): State<AppState>,
    _session: AuthSession,
    AxPath(hash): AxPath<String>,
) -> Result<Page, HubError> {
    let (file, device_name, text_preview) = {
        let vault = state.inner.vault.lock().unwrap_or_else(|p| p.into_inner());
        let file = vault
            .get_file(&hash)
            .ok_or_else(|| HubError::NotFound(hash.clone()))?;
        let name = vault
            .devices()
            .into_iter()
            .find(|d| d.device_id == file.origin_device)
            .map(|d| d.name)
            .unwrap_or_else(|| "Trove Hub".into());
        let preview = if file.local_available && text_previewable(&file) && file.size <= 256 * 1024 {
            vault.read_blob(&file.content_hash).ok().map(|bytes| {
                String::from_utf8_lossy(&bytes)
                    .chars()
                    .take(20_000)
                    .collect::<String>()
            })
        } else {
            None
        };
        (file, name, preview)
    };
    Ok(shell(
        "File",
        "library",
        detail_body(&file, &device_name, text_preview.as_deref()),
    ))
}

// ───────────────────────────── mutations ─────────────────────────────

async fn upload(
    State(state): State<AppState>,
    _session: AuthSession,
    headers: HeaderMap,
    mut multipart: Multipart,
) -> Result<Redirect, HubError> {
    require_same_origin(&headers)?;
    let mut added: Vec<FileView> = Vec::new();
    while let Some(mut field) = multipart
        .next_field()
        .await
        .map_err(|e| HubError::BadRequest(format!("multipart error: {e}")))?
    {
        let Some(original_name) = field.file_name().map(str::to_string) else {
            continue;
        };
        if original_name.trim().is_empty() {
            continue;
        }
        let temp_path = state
            .inner
            .inbox_dir
            .join(format!("{}.upload", hex::encode(rand::random::<[u8; 8]>())));
        {
            let mut file = tokio::fs::File::create(&temp_path).await?;
            while let Some(chunk) = field
                .chunk()
                .await
                .map_err(|e| HubError::BadRequest(format!("upload read error: {e}")))?
            {
                file.write_all(&chunk).await?;
            }
            file.flush().await?;
        }
        let import_result = {
            let mut vault = state.inner.vault.lock().unwrap_or_else(|p| p.into_inner());
            vault.import_file_as(&temp_path, &original_name, "hub", None)
        };
        let _ = fs::remove_file(&temp_path);
        let file = import_result?;
        added.push(file);
    }
    emit_files_added(&state, added);
    Ok(Redirect::to("/"))
}

#[derive(Deserialize)]
struct RenameForm {
    name: String,
}

async fn rename_file(
    State(state): State<AppState>,
    _session: AuthSession,
    headers: HeaderMap,
    AxPath(hash): AxPath<String>,
    Form(form): Form<RenameForm>,
) -> Result<Redirect, HubError> {
    require_same_origin(&headers)?;
    state
        .inner
        .vault
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .rename_file(&hash, &form.name)?;
    Ok(Redirect::to(&format!("/files/{hash}")))
}

#[derive(Deserialize)]
struct TagForm {
    tag: String,
    present: bool,
}

async fn tag_file(
    State(state): State<AppState>,
    _session: AuthSession,
    headers: HeaderMap,
    AxPath(hash): AxPath<String>,
    Form(form): Form<TagForm>,
) -> Result<Redirect, HubError> {
    require_same_origin(&headers)?;
    state
        .inner
        .vault
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .set_tag(&hash, &form.tag, form.present)?;
    Ok(Redirect::to(&format!("/files/{hash}")))
}

#[derive(Deserialize)]
struct CategoryForm {
    category: String,
}

async fn category_file(
    State(state): State<AppState>,
    _session: AuthSession,
    headers: HeaderMap,
    AxPath(hash): AxPath<String>,
    Form(form): Form<CategoryForm>,
) -> Result<Redirect, HubError> {
    require_same_origin(&headers)?;
    let mut vault = state.inner.vault.lock().unwrap_or_else(|p| p.into_inner());
    if form.category == "__auto__" {
        vault.clear_manual_category(&hash)?;
    } else {
        let category = Category::parse(&form.category)
            .ok_or_else(|| HubError::BadRequest("unknown category".into()))?;
        vault.set_manual_category(&hash, category)?;
    }
    Ok(Redirect::to(&format!("/files/{hash}")))
}

#[derive(Deserialize)]
struct StarForm {
    starred: bool,
}

async fn star_file(
    State(state): State<AppState>,
    _session: AuthSession,
    headers: HeaderMap,
    AxPath(hash): AxPath<String>,
    Form(form): Form<StarForm>,
) -> Result<Redirect, HubError> {
    require_same_origin(&headers)?;
    state
        .inner
        .vault
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .set_starred(&hash, form.starred)?;
    Ok(Redirect::to(&format!("/files/{hash}")))
}

#[derive(Deserialize)]
struct TrashForm {
    trashed: bool,
}

async fn trash_file(
    State(state): State<AppState>,
    _session: AuthSession,
    headers: HeaderMap,
    AxPath(hash): AxPath<String>,
    Form(form): Form<TrashForm>,
) -> Result<Redirect, HubError> {
    require_same_origin(&headers)?;
    state
        .inner
        .vault
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .set_trashed(&hash, form.trashed)?;
    let target = if form.trashed {
        "/".to_string()
    } else {
        format!("/files/{hash}")
    };
    Ok(Redirect::to(&target))
}

// ───────────────────────────── file streaming ─────────────────────────────

async fn download_file(
    State(state): State<AppState>,
    _session: AuthSession,
    AxPath(hash): AxPath<String>,
) -> Result<Response, HubError> {
    stream_file(state, hash, false).await
}

async fn raw_file(
    State(state): State<AppState>,
    _session: AuthSession,
    AxPath(hash): AxPath<String>,
) -> Result<Response, HubError> {
    stream_file(state, hash, true).await
}

async fn stream_file(state: AppState, hash: String, inline: bool) -> Result<Response, HubError> {
    let (file, path) = {
        let vault = state.inner.vault.lock().unwrap_or_else(|p| p.into_inner());
        let file = vault
            .get_file(&hash)
            .ok_or_else(|| HubError::NotFound(hash.clone()))?;
        if !file.local_available {
            return Err(HubError::NotFound("file bytes are not on this Hub".into()));
        }
        (file, vault.local_blob_path(&hash)?)
    };
    let length = tokio::fs::metadata(&path).await?.len();
    let tokio_file = tokio::fs::File::open(&path).await?;
    let body = Body::from_stream(ReaderStream::new(tokio_file));
    let mime = HeaderValue::from_str(&file.mime)
        .unwrap_or_else(|_| HeaderValue::from_static("application/octet-stream"));
    let disposition = if inline {
        format!("inline; filename*=UTF-8''{}", percent_encode(&file.name))
    } else {
        format!(
            "attachment; filename=\"{}\"; filename*=UTF-8''{}",
            ascii_fallback(&file.name),
            percent_encode(&file.name)
        )
    };
    let mut response = Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, mime)
        .header(header::CONTENT_LENGTH, length.to_string())
        .header(header::CONTENT_DISPOSITION, disposition)
        .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
        .header(header::CACHE_CONTROL, "private, max-age=0")
        .body(body)
        .map_err(|e| HubError::Internal(e.to_string()))?;
    if inline {
        response.headers_mut().insert(
            HeaderName::from_static("content-security-policy"),
            HeaderValue::from_static("sandbox"),
        );
    }
    Ok(response)
}

fn percent_encode(value: &str) -> String {
    let mut out = String::new();
    for b in value.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(*b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn ascii_fallback(value: &str) -> String {
    let cleaned: String = value
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, ' ' | '.' | '_' | '-' | '(' | ')') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let trimmed = cleaned.trim().trim_matches('.').trim();
    if trimmed.is_empty() || !trimmed.chars().any(|c| c.is_ascii_alphanumeric()) {
        "download".into()
    } else {
        trimmed.chars().take(120).collect()
    }
}

// ───────────────────────────── HTML rendering ─────────────────────────────

fn format_size(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let b = bytes as f64;
    if b >= GB {
        format!("{:.2} GB", b / GB)
    } else if b >= MB {
        format!("{:.1} MB", b / MB)
    } else if b >= KB {
        format!("{:.0} KB", b / KB)
    } else {
        format!("{bytes} B")
    }
}

fn file_glyph_label(file: &FileView) -> String {
    let name = &file.name;
    let ext = name
        .rsplit_once('.')
        .map(|(_, e)| e.to_ascii_uppercase())
        .unwrap_or_default();
    match file.category {
        Category::Media => {
            if file.mime.starts_with("audio/") {
                "AUDIO".into()
            } else {
                "VIDEO".into()
            }
        }
        Category::Archives => "ARCHIVE".into(),
        Category::Documents => {
            if ext.len() >= 2 && ext.len() <= 4 {
                ext
            } else {
                "DOC".into()
            }
        }
        Category::Photos => "PHOTO".into(),
        Category::Screenshots => "SHOT".into(),
        Category::Other => "FILE".into(),
    }
}

fn login_html(error: bool) -> Page {
    html! {
        (DOCTYPE)
        html lang="en" {
            head {
                meta charset="utf-8";
                meta name="viewport" content="width=device-width, initial-scale=1";
                title { "Sign in · Trove Hub" }
                link rel="icon" type="image/svg+xml" href="/static/icon.svg";
                link rel="stylesheet" href="/static/app.css";
            }
            body class="login-body" {
                main class="login-wrap" {
                    div class="login-card" {
                        div class="brand big" {
                            img src="/static/icon.svg" alt="";
                            div {
                                span class="brand-name" { "Trove Hub" }
                                span class="brand-sub" { "Your self-hosted file trove" }
                            }
                        }
                        h1 { "Sign in" }
                        p class="muted" { "This Hub is private. Enter the password set in " code { "TROVE_HUB_PASSWORD" } "." }
                        @if error {
                            div class="alert" role="alert" { "That password didn't match. Try again." }
                        }
                        form method="post" action="/login" class="stack" {
                            label for="password" { "Hub password" }
                            input type="password" id="password" name="password" autocomplete="current-password" required autofocus;
                            button class="btn primary wide" type="submit" { "Sign in" }
                        }
                        p class="fine" { "Served by your own Docker container. No Trove cloud, no account." }
                    }
                }
            }
        }
    }
}

fn shell(title: &str, active: &str, body: Page) -> Page {
    let lib_class = if active == "library" {
        "nav-link on"
    } else {
        "nav-link"
    };
    let dev_class = if active == "devices" {
        "nav-link on"
    } else {
        "nav-link"
    };
    html! {
        (DOCTYPE)
        html lang="en" {
            head {
                meta charset="utf-8";
                meta name="viewport" content="width=device-width, initial-scale=1";
                title { (title) " · Trove Hub" }
                link rel="icon" type="image/svg+xml" href="/static/icon.svg";
                link rel="stylesheet" href="/static/app.css";
            }
            body {
                header class="topbar" {
                    div class="topbar-in" {
                        a class="brand" href="/" {
                            img src="/static/icon.svg" alt="";
                            span class="brand-name" { "Trove" }
                            span class="brand-tag" { "Hub" }
                        }
                        nav class="nav" {
                            a class=(lib_class) href="/" { "Library" }
                            a class=(dev_class) href="/devices" { "Devices" }
                        }
                        form method="post" action="/logout" class="logout" {
                            button class="linklike" type="submit" { "Sign out" }
                        }
                    }
                }
                main class="page" {
                    (body)
                }
            }
        }
    }
}

fn library_body(
    vault_name: &str,
    files: &[FileView],
    counts: &HashMap<Category, usize>,
    selected: Option<Category>,
    search: &str,
    trash_view: bool,
    device_names: &HashMap<String, String>,
) -> Page {
    let total: usize = counts.values().sum();
    let mut tabs: Vec<(String, String, String, String, bool)> = Vec::new();
    tabs.push((
        "All".into(),
        total.to_string(),
        "/".into(),
        if selected.is_none() && !trash_view {
            "chip on".into()
        } else {
            "chip".into()
        },
        selected.is_none() && !trash_view,
    ));
    for cat in Category::ALL {
        let is_on = selected == Some(cat) && !trash_view;
        let href = format!("/?category={}", cat.as_str());
        tabs.push((
            cat.label().into(),
            counts.get(&cat).copied().unwrap_or(0).to_string(),
            href,
            if is_on {
                "chip on".into()
            } else {
                "chip".into()
            },
            is_on,
        ));
    }
    let trash_class = if trash_view {
        "chip on trash-chip"
    } else {
        "chip trash-chip"
    };
    let title = if trash_view {
        "Trash".to_string()
    } else if let Some(cat) = selected {
        cat.label().to_string()
    } else if search.is_empty() {
        vault_name.to_string()
    } else {
        format!("Search: “{search}”")
    };
    let subtitle = if trash_view {
        "Files hidden everywhere until restored or purged.".to_string()
    } else {
        "Stored on this Hub and ready to sync to your devices.".to_string()
    };
    let count_label = if trash_view {
        format!("{} in Trash", files.len())
    } else {
        format!(
            "{} files · {}",
            files.len(),
            format_size(files.iter().map(|f| f.size).sum())
        )
    };
    html! {
        section class="hero-row" {
            div {
                p class="eyebrow" { "Self-hosted hub" }
                h1 { (title) }
                p class="muted" { (subtitle) }
            }
            div class="hero-stats" {
                span class="pill dark" { (count_label) }
                a class="btn" href="/devices" { "Devices" }
            }
        }

        form class="upload-zone" id="dropzone" method="post" action="/upload" enctype="multipart/form-data" {
            div class="upload-copy" {
                span class="upload-icon" { "+" }
                div {
                    b { "Drop files here or choose files" }
                    span { "Screenshots, photos, documents, media, and archives are filed automatically. Up to 8 GB per request." }
                }
            }
            div class="upload-actions" {
                input type="file" id="file-input" name="files" multiple;
                button class="btn primary" type="submit" { "Upload to Hub" }
            }
        }

        form class="toolbar" method="get" action="/" {
            @if let Some(cat) = selected {
                input type="hidden" name="category" value=(cat.as_str());
            }
            @if trash_view {
                input type="hidden" name="trash" value="1";
            }
            div class="chips" {
                @for (label, count, href, class, _on) in &tabs {
                    a class=(class) href=(href) { (label) " " span class="n" { (count) } }
                }
                a class=(trash_class) href="/?trash=1" { "Trash" }
            }
            div class="search" {
                input type="search" name="q" value=(search) placeholder="Search files and tags" aria-label="Search files";
                button class="btn" type="submit" { "Search" }
                @if !search.is_empty() || selected.is_some() || trash_view {
                    a class="btn ghost" href="/" { "Clear" }
                }
            }
        }

        @if files.is_empty() {
            div class="empty" {
                div class="empty-mark" { "∅" }
                @if trash_view {
                    h2 { "Trash is empty" }
                    p { "Files you move to Trash will appear here." }
                    a class="btn" href="/" { "Back to library" }
                } @else if !search.is_empty() {
                    h2 { "No matches" }
                    p { "Nothing matched “" (search) "”. Try a different word or clear the search." }
                    a class="btn" href="/" { "Clear search" }
                } @else {
                    h2 { "Your Hub is ready" }
                    p { "Upload a file above, or save something from a paired device. It will show up here already organized." }
                }
            }
        } @else {
            div class="grid" {
                @for f in files {
                    (file_card(f, device_names))
                }
            }
        }
    }
}

fn file_card(f: &FileView, device_names: &HashMap<String, String>) -> Page {
    let href = format!("/files/{}", f.content_hash);
    let raw = format!("/files/{}/raw", f.content_hash);
    let is_image = f.mime.starts_with("image/");
    let device = device_names
        .get(&f.origin_device)
        .cloned()
        .unwrap_or_else(|| "Trove Hub".into());
    let glyph = file_glyph_label(f);
    let cat_class = format!("cat cat-{}", f.category.as_str());
    html! {
        article class="file-card" {
            a class="thumb" href=(href) {
                @if is_image {
                    img src=(raw) alt="" loading="lazy" onerror="this.style.display='none';this.parentElement.classList.add('noimg')";
                }
                div class="glyph" { span { (glyph) } }
                span class=(cat_class) { (f.category.label()) }
                @if f.starred { span class="star-pin" { "★" } }
            }
            div class="file-info" {
                a class="file-name" href=(href) { (f.name) }
                div class="file-meta" { (format_size(f.size)) " · " (device) }
                div class="tag-row" {
                    @for tag in f.tags.iter().take(4) {
                        span class="tag" { (tag) }
                    }
                }
                @if !f.local_available {
                    span class="cloud-note" { "Metadata only on this Hub" }
                }
            }
        }
    }
}

fn escape_html_text(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Escape text preview content and turn http(s) URLs into clickable links that
/// open in the default browser.
fn linkify_text(text: &str) -> Page {
    let mut out = String::new();
    let mut rest = text;
    loop {
        let lower = rest.to_ascii_lowercase();
        let http = lower.find("http://");
        let https = lower.find("https://");
        let start = match (http, https) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (Some(a), None) => Some(a),
            (None, Some(b)) => Some(b),
            (None, None) => None,
        };
        let Some(start) = start else {
            out.push_str(&escape_html_text(rest));
            break;
        };
        out.push_str(&escape_html_text(&rest[..start]));
        let candidate = &rest[start..];
        let end = candidate
            .char_indices()
            .find(|(_, c)| c.is_whitespace() || matches!(c, '<' | '>' | '"' | '\'' | ')' | ']'))
            .map(|(i, _)| i)
            .unwrap_or(candidate.len());
        let url = candidate[..end].trim_end_matches(['.', ',', ';', ':', '!', '?']);
        if url.len() <= 8 {
            out.push_str(&escape_html_text(&candidate[..end]));
            rest = &candidate[end..];
            continue;
        }
        let escaped = escape_html_text(url);
        out.push_str(&format!(
            "<a href=\"{escaped}\" target=\"_blank\" rel=\"noopener\">{escaped}</a>"
        ));
        rest = &candidate[url.len()..];
    }
    // XSS-SAFETY: every text segment and URL is escaped by `escape_html_text`
    // before being placed inside the anchor markup.
    Page::from_already_escaped(out)
}

fn text_previewable(file: &FileView) -> bool {
    if file.mime.starts_with("text/") {
        return true;
    }
    let ext = file
        .name
        .rsplit_once('.')
        .map(|(_, ext)| ext.to_ascii_lowercase())
        .unwrap_or_default();
    matches!(
        ext.as_str(),
        "md" | "markdown" | "txt" | "json" | "csv" | "yml" | "yaml" | "log"
    )
}

fn detail_body(file: &FileView, device_name: &str, text_preview: Option<&str>) -> Page {
    let hash = &file.content_hash;
    let raw = format!("/files/{hash}/raw");
    let download = format!("/files/{hash}/download");
    let is_image = file.mime.starts_with("image/");
    let is_pdf = file.mime == "application/pdf";
    let glyph = file_glyph_label(file);
    let star_value = if file.starred { "false" } else { "true" };
    let star_label = if file.starred { "Unstar" } else { "Star" };
    let trash_value = if file.trashed { "false" } else { "true" };
    let trash_label = if file.trashed {
        "Restore"
    } else {
        "Move to Trash"
    };
    let trash_class = if file.trashed { "btn" } else { "btn danger" };
    html! {
        div class="crumbs" {
            a href="/" { "← Library" }
            span { "/" }
            span { (file.category.label()) }
        }
        div class="detail-layout" {
            section class="detail-main" {
                div class="preview" {
                    @if is_image {
                        img src=(raw) alt=(file.name);
                    } @else if is_pdf {
                        iframe src=(raw) title=(file.name);
                    } @else if let Some(text) = text_preview {
                        pre class="preview-text" { (linkify_text(text)) }
                    } @else {
                        div class="preview-glyph" {
                            span { (glyph) }
                            p { (file.mime) }
                        }
                    }
                }
                div class="detail-title-row" {
                    div {
                        h1 { (file.name) }
                        p class="muted" { (format_size(file.size)) " · " (file.mime) " · from " (device_name) }
                    }
                    div class="detail-buttons" {
                        a class="btn primary" href=(download) { "Download" }
                        a class="btn" href=(raw) target="_blank" rel="noopener" { "Open raw" }
                    }
                }
                div class="tag-cloud" {
                    @for tag in &file.tags {
                        form method="post" action={"/files/"(hash)"/tag"} class="tag-form" {
                            input type="hidden" name="tag" value=(tag);
                            input type="hidden" name="present" value="false";
                            button class="tag removable" type="submit" title="Remove tag" { (tag) " ×" }
                        }
                    }
                    @if file.tags.is_empty() {
                        span class="muted small" { "No tags yet." }
                    }
                }
                @if file.auto_category != file.category || file.manual_category.is_some() {
                    p class="fine" {
                        "Auto category: " (file.auto_category.label())
                        @if let Some(manual) = file.manual_category {
                            " · manual override: " (manual.label())
                        }
                    }
                }
            }
            aside class="detail-side" {
                div class="panel" {
                    h2 { "Organize" }
                    form method="post" action={"/files/"(hash)"/rename"} class="stack" {
                        label for="name" { "Name" }
                        div class="row" {
                            input type="text" id="name" name="name" value=(file.name) required maxlength="200";
                            button class="btn" type="submit" { "Save" }
                        }
                    }
                    form method="post" action={"/files/"(hash)"/category"} class="stack" {
                        label for="category" { "Category" }
                        div class="row" {
                            select id="category" name="category" {
                                option value="__auto__" selected[file.manual_category.is_none()] { "Automatic (" (file.auto_category.label()) ")" }
                                @for cat in Category::ALL {
                                    option value=(cat.as_str()) selected[file.manual_category == Some(cat)] { (cat.label()) }
                                }
                            }
                            button class="btn" type="submit" { "Apply" }
                        }
                    }
                    form method="post" action={"/files/"(hash)"/tag"} class="stack" {
                        label for="tag" { "Add a tag" }
                        div class="row" {
                            input type="text" id="tag" name="tag" placeholder="e.g. receipt" maxlength="32" required;
                            input type="hidden" name="present" value="true";
                            button class="btn" type="submit" { "Add" }
                        }
                    }
                    div class="row actions-row" {
                        form method="post" action={"/files/"(hash)"/star"} {
                            input type="hidden" name="starred" value=(star_value);
                            button class="btn" type="submit" { (star_label) }
                        }
                        form method="post" action={"/files/"(hash)"/trash"} {
                            input type="hidden" name="trashed" value=(trash_value);
                            button class=(trash_class) type="submit" { (trash_label) }
                        }
                    }
                }
                div class="panel" {
                    h2 { "Details" }
                    dl class="meta-list" {
                        dt { "Size" } dd { (format_size(file.size)) }
                        dt { "Kind" } dd { (file.mime) }
                        dt { "Category" } dd { (file.category.label()) }
                        dt { "Auto category" } dd { (file.auto_category.label()) }
                        dt { "From" } dd { (device_name) }
                        dt { "On Hub" } dd { @if file.local_available { "Yes" } @else { "No — metadata only" } }
                        dt { "Auto tags" } dd { @if file.auto_tags.is_empty() { "—" } @else { (file.auto_tags.join(", ")) } }
                        dt { "SHA-256" } dd { code { (&file.content_hash[..16]) "…" } }
                    }
                }
            }
        }
    }
}

fn devices_body(
    vault_id: &str,
    vault_name: &str,
    devices: &[DeviceView],
    policy: &trove_core::SyncPolicy,
    invite_code: Option<&str>,
    pending: &[PendingPairView],
    state_fp: &str,
    webhooks: &[String],
) -> Page {
    let active: Vec<&DeviceView> = devices.iter().filter(|d| !d.revoked).collect();
    let removed: Vec<&DeviceView> = devices.iter().filter(|d| d.revoked).collect();
    html! {
        span id="pairing-state" data-state=(state_fp) hidden {}
        section class="hero-row" {
            div {
                p class="eyebrow" { "Self-hosted hub" }
                h1 { "Devices" }
                p class="muted" { "The Hub is a peer in " (vault_name) ", with its own keys and storage." }
            }
            div class="hero-stats" {
                span class="pill dark" { (format!("{} trusted devices", devices.iter().filter(|d| !d.revoked).count())) }
            }
        }
        div class="panel wide-panel" {
            h2 { "Pair a device" }
            p class="muted small" style="margin-bottom: 12px" { "Create a one-time code, enter it in Trove on the new device, and approve the request when it appears below. The code expires in 10 minutes and only works once." }
            form method="post" action="/devices/invite" {
                button class="btn primary" type="submit" { "Create pairing code" }
            }
            @if let Some(code) = invite_code {
                div class="pair-code" {
                    p class="eyebrow" { "One-time remote pairing code" }
                    div class="pair-grid" {
                        @if let Some(svg) = pairing_qr_svg(code) {
                            div class="qr" aria-label="Pairing QR code" { (maud::Html::from_already_escaped(svg)) }
                        }
                        div class="pair-details" {
                            p class="pair-hint" { "Open Trove on your phone and scan this QR code, or paste the text code below." }
                            code id="pair-code" { (code) }
                            p class="fine" { "The code expires in 10 minutes and works once. Anyone who scans it can request to join, but nothing is trusted until you approve below." }
                        }
                    }
                }
            }
        }
        @if !pending.is_empty() {
            div class="panel wide-panel pending-panel" {
                h2 { "Waiting for approval" }
                @for p in pending {
                    div class="pending-row" {
                        div {
                            b { (p.name) }
                            span class="muted small" { " · " (p.platform) " · request " (p.nonce.chars().take(8).collect::<String>()) "…" }
                        }
                        div class="row" {
                            form method="post" action={"/devices/pair/"(p.nonce)"/approve"} {
                                button class="btn primary" type="submit" { "Approve" }
                            }
                            form method="post" action={"/devices/pair/"(p.nonce)"/deny"} {
                                button class="btn danger" type="submit" { "Deny" }
                            }
                        }
                    }
                }
            }
        }
        div class="panel wide-panel" {
            h2 { "Vault" }
            dl class="meta-list" {
                dt { "Vault ID" } dd { code { (vault_id) } }
                dt { "Hub policy" } dd { (format!("{:?}", policy.mode)) " · auto-fetch limit " (format_size(policy.max_auto_bytes)) }
                dt { "Inbox" } dd { "Uploads are streamed to a temporary file, hashed in 4 MiB chunks, then published to the content-addressed store." }
                dt { "Device sync" } dd { "Encrypted WSS sync at /ws/sync: Noise XX handshake, ledger ops, then blobs the device or Hub asks for." }
            }
        }
        div class="section-label" {
            h2 { "Trusted devices" }
            span class="muted small" { "Removing a device revokes its key in the signed ledger. It can no longer pair, connect, or sync." }
        }
        div class="device-grid" {
            @for d in &active {
                div class="device-card" {
                    div class="device-icon" { @if d.platform == "hub" { "H" } @else if d.platform == "macos" { "M" } @else { "D" } }
                    div class="device-meta" {
                        b { (d.name) }
                        span class="muted small" { (d.platform) " · " (if d.is_self { "this Hub" } else { "paired device" }) }
                    }
                    @if !d.is_self {
                        form class="remove-form" method="post" action={"/devices/"(d.device_id)"/remove"} onsubmit="return confirm('Remove this device? It will immediately stop syncing with this Hub.');" {
                            button class="btn danger small" type="submit" { "Remove" }
                        }
                    }
                }
            }
        }
        @if !removed.is_empty() {
            div class="section-label removed-label" {
                h2 { "Removed devices" }
                span class="muted small" { "Kept in the ledger history as revoked. They cannot reconnect unless paired again as a new device." }
            }
            div class="device-grid removed-grid" {
                @for d in &removed {
                    div class="device-card revoked" {
                        div class="device-icon" { @if d.platform == "hub" { "H" } @else if d.platform == "macos" { "M" } @else { "D" } }
                        div class="device-meta" {
                            b { (d.name) }
                            span class="muted small" { (d.platform) " · paired device" }
                            span class="revoked-note" { "Removed" }
                        }
                    }
                }
            }
        }
        div class="section-label" id="webhooks" {
            h2 { "Webhooks" }
            span class="muted small" { "The Hub POSTs a files.added JSON event to these URLs whenever a new file lands in the vault (upload or device sync)." }
        }
        div class="device-card" style="display:block" {
            @if webhooks.is_empty() {
                p class="muted small" { "No webhooks configured." }
            }
            @for url in webhooks {
                form class="remove-form" method="post" action="/webhooks/remove" style="display:flex;align-items:center;gap:8px;margin-bottom:8px" {
                    input type="hidden" name="url" value=(url);
                    code class="small" style="word-break:break-all;flex:1" { (url) }
                    button class="btn danger small" type="submit" { "Remove" }
                }
            }
            form method="post" action="/webhooks" style="display:flex;gap:8px;margin-top:10px" {
                input type="text" name="url" placeholder="https://example.com/trove-hook" required style="flex:1;padding:8px;border:1px solid #d9cfbd;border-radius:8px;background:#fff";
                button class="btn" type="submit" { "Add webhook" }
            }
        }
        p class="fine" { "Remote devices pair through the one-time code above and sync over the encrypted WebSocket endpoint using the same ledger format and blob store as this Hub." }
        script {
            (maud::Html::from_already_escaped(
                r#"(function () {
  var marker = document.getElementById('pairing-state');
  if (!marker || !window.fetch) return;
  var initial = marker.getAttribute('data-state');
  function schedule() { setTimeout(poll, 1500); }
  async function poll() {
    try {
      var res = await fetch('/api/v1/admin/state', { credentials: 'same-origin', cache: 'no-store', headers: { 'Accept': 'application/json' } });
      if (res.ok) {
        var data = await res.json();
        if (data && data.fingerprint && data.fingerprint !== initial) {
          window.location.reload();
          return;
        }
      }
    } catch (e) {}
    schedule();
  }
  schedule();
})();"#.to_string()
            ))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn password_hashes_and_verifies() {
        let hash = hash_password("correct horse battery staple").unwrap();
        assert!(verify_password("correct horse battery staple", &hash));
        assert!(!verify_password("wrong", &hash));
        assert_ne!(hash, "correct horse battery staple");
    }

    #[test]
    fn filename_helpers_are_safe() {
        assert_eq!(ascii_fallback("Screenshot 2026.png"), "Screenshot 2026.png");
        assert_eq!(ascii_fallback("../.."), "download");
        assert_eq!(percent_encode("a b.png"), "a%20b.png");
    }

    #[test]
    fn size_formatting() {
        assert_eq!(format_size(512), "512 B");
        assert_eq!(format_size(1536), "2 KB");
        assert_eq!(format_size(2_400_000), "2.3 MB");
    }
}
