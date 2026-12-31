use axum::body::Body;
use axum::http::{header, Method, Request, Response, StatusCode};
use axum::Router;
use http_body_util::BodyExt;
use std::path::Path;
use tower::ServiceExt;
use trove_core::hlc::now_millis;
use trove_core::{HubPairingCode, TrustBundle, Vault};
use trove_hub::{build_app, HubConfig};

const PASSWORD: &str = "test-password-123";

fn build(dir: &Path, secure_cookies: bool) -> Router {
    build_app(HubConfig {
        data_dir: dir.join("data"),
        password: PASSWORD.into(),
        secure_cookies,
        public_url: Some("http://hub.test".into()),
        webhook_urls: vec![],
    })
    .unwrap()
}

async fn send(app: &Router, req: Request<Body>) -> Response<Body> {
    app.clone().oneshot(req).await.unwrap()
}

async fn body_string(res: Response<Body>) -> String {
    let bytes = res.into_body().collect().await.unwrap().to_bytes();
    String::from_utf8_lossy(&bytes).to_string()
}

async fn body_bytes(res: Response<Body>) -> Vec<u8> {
    res.into_body().collect().await.unwrap().to_bytes().to_vec()
}

fn cookie_from(res: &Response<Body>) -> String {
    res.headers()
        .get(header::SET_COOKIE)
        .expect("set-cookie")
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_string()
}

fn get(path: &str, cookie: Option<&str>) -> Request<Body> {
    let mut b = Request::builder()
        .method(Method::GET)
        .uri(path)
        .header(header::HOST, "hub.test");
    if let Some(c) = cookie {
        b = b.header(header::COOKIE, c);
    }
    b.body(Body::empty()).unwrap()
}

fn post_json(path: &str, cookie: Option<&str>, body: &str) -> Request<Body> {
    let mut b = Request::builder()
        .method(Method::POST)
        .uri(path)
        .header(header::HOST, "hub.test")
        .header(header::CONTENT_TYPE, "application/json");
    if let Some(c) = cookie {
        b = b.header(header::COOKIE, c);
    }
    b.body(Body::from(body.to_string())).unwrap()
}

fn post_form(path: &str, cookie: Option<&str>, body: &str) -> Request<Body> {
    let mut b = Request::builder()
        .method(Method::POST)
        .uri(path)
        .header(header::HOST, "hub.test")
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded");
    if let Some(c) = cookie {
        b = b.header(header::COOKIE, c);
    }
    b.body(Body::from(body.to_string())).unwrap()
}

async fn login(app: &Router) -> String {
    let res = send(
        app,
        post_form("/login", None, &format!("password={PASSWORD}")),
    )
    .await;
    assert_eq!(res.status(), StatusCode::SEE_OTHER);
    assert_eq!(res.headers().get(header::LOCATION).unwrap(), "/");
    cookie_from(&res)
}

fn multipart_upload(filename: &str, content_type: &str, bytes: &[u8]) -> (String, Vec<u8>) {
    let boundary = "----troveboundary123456";
    let mut body = Vec::new();
    body.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"files\"; filename=\"{filename}\"\r\nContent-Type: {content_type}\r\n\r\n"
        )
        .as_bytes(),
    );
    body.extend_from_slice(bytes);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    (format!("multipart/form-data; boundary={boundary}"), body)
}

fn extract_hash(html: &str) -> String {
    let start = html.find("/files/").expect("download link") + "/files/".len();
    let candidate = &html[start..];
    let hash: String = candidate.chars().take(64).collect();
    assert_eq!(hash.len(), 64, "expected a 64-char content hash in {html}");
    assert!(hash.chars().all(|c| c.is_ascii_hexdigit()));
    hash
}

#[tokio::test]
async fn health_login_redirect_and_bad_password() {
    let dir = tempfile::tempdir().unwrap();
    let app = build(dir.path(), false);

    let health = send(&app, get("/api/health", None)).await;
    assert_eq!(health.status(), StatusCode::OK);
    let health_body = body_string(health).await;
    assert!(health_body.contains("\"status\":\"ok\""));
    assert!(health_body.contains("trove-hub"));

    let root = send(&app, get("/", None)).await;
    assert_eq!(root.status(), StatusCode::SEE_OTHER);
    assert_eq!(root.headers().get(header::LOCATION).unwrap(), "/login");

    let login_page = send(&app, get("/login", None)).await;
    assert_eq!(login_page.status(), StatusCode::OK);
    assert!(body_string(login_page).await.contains("Sign in"));

    let wrong = send(&app, post_form("/login", None, "password=nope")).await;
    assert_eq!(wrong.status(), StatusCode::UNAUTHORIZED);
    assert!(body_string(wrong).await.contains("didn't match"));

    let ok = send(
        &app,
        post_form("/login", None, &format!("password={PASSWORD}")),
    )
    .await;
    assert_eq!(ok.status(), StatusCode::SEE_OTHER);
    let cookie_header = ok
        .headers()
        .get(header::SET_COOKIE)
        .unwrap()
        .to_str()
        .unwrap()
        .to_string();
    assert!(cookie_header.contains("HttpOnly"));
    assert!(cookie_header.contains("SameSite=Strict"));
    assert!(!cookie_header.contains("Secure"));
    let cookie = cookie_from(&ok);
    let root = send(&app, get("/", Some(&cookie))).await;
    assert_eq!(root.status(), StatusCode::OK);
    assert!(body_string(root).await.contains("Trove"));
}

#[tokio::test]
async fn secure_cookie_flag_is_honoured() {
    let dir = tempfile::tempdir().unwrap();
    let app = build(dir.path(), true);
    let res = send(
        &app,
        post_form("/login", None, &format!("password={PASSWORD}")),
    )
    .await;
    let cookie_header = res
        .headers()
        .get(header::SET_COOKIE)
        .unwrap()
        .to_str()
        .unwrap();
    assert!(cookie_header.contains("; Secure"));
}

#[tokio::test]
async fn full_web_flow_upload_organize_download_and_persist() {
    let dir = tempfile::tempdir().unwrap();
    let app = build(dir.path(), false);
    let cookie = login(&app).await;

    // Empty library renders the empty state.
    let home = body_string(send(&app, get("/", Some(&cookie))).await).await;
    assert!(home.contains("Your Hub is ready"));

    // Upload a screenshot; it is auto-filed under Screenshots.
    let bytes = b"\x89PNG\r\n\x1a\nfake-screenshot-bytes-for-the-hub-test";
    let (content_type, multipart_body) =
        multipart_upload("Screenshot 2026-12-30 at 10.42.18.png", "image/png", bytes);
    let upload = Request::builder()
        .method(Method::POST)
        .uri("/upload")
        .header(header::HOST, "hub.test")
        .header(header::COOKIE, &cookie)
        .header(header::CONTENT_TYPE, content_type)
        .body(Body::from(multipart_body))
        .unwrap();
    let res = send(&app, upload).await;
    assert_eq!(res.status(), StatusCode::SEE_OTHER);
    assert_eq!(res.headers().get(header::LOCATION).unwrap(), "/");

    let home = body_string(send(&app, get("/", Some(&cookie))).await).await;
    assert!(home.contains("Screenshot 2026-12-30 at 10.42.18.png"));
    assert!(home.contains("cat-screenshots"));
    assert!(home.contains("screenshot"));
    assert!(home.contains("1 files"));
    let hash = extract_hash(&home);

    // Download is byte-identical and marked as an attachment.
    let download = send(&app, get(&format!("/files/{hash}/download"), Some(&cookie))).await;
    assert_eq!(download.status(), StatusCode::OK);
    assert_eq!(
        download.headers().get(header::CONTENT_TYPE).unwrap(),
        "image/png"
    );
    assert!(download
        .headers()
        .get(header::CONTENT_DISPOSITION)
        .unwrap()
        .to_str()
        .unwrap()
        .starts_with("attachment;"));
    assert_eq!(body_bytes(download).await, bytes);

    // Raw preview is sandboxed.
    let raw = send(&app, get(&format!("/files/{hash}/raw"), Some(&cookie))).await;
    assert_eq!(raw.status(), StatusCode::OK);
    assert_eq!(
        raw.headers().get("content-security-policy").unwrap(),
        "sandbox"
    );
    assert_eq!(body_bytes(raw).await, bytes);

    // Unauthenticated download redirects to login.
    let noauth = send(&app, get(&format!("/files/{hash}/download"), None)).await;
    assert_eq!(noauth.status(), StatusCode::SEE_OTHER);
    assert_eq!(noauth.headers().get(header::LOCATION).unwrap(), "/login");

    // Rename, tag, manual category, star.
    let res = send(
        &app,
        post_form(
            &format!("/files/{hash}/rename"),
            Some(&cookie),
            "name=Renamed%20shot.png",
        ),
    )
    .await;
    assert_eq!(res.status(), StatusCode::SEE_OTHER);
    let res = send(
        &app,
        post_form(
            &format!("/files/{hash}/tag"),
            Some(&cookie),
            "tag=Design&present=true",
        ),
    )
    .await;
    assert_eq!(res.status(), StatusCode::SEE_OTHER);
    let res = send(
        &app,
        post_form(
            &format!("/files/{hash}/category"),
            Some(&cookie),
            "category=photos",
        ),
    )
    .await;
    assert_eq!(res.status(), StatusCode::SEE_OTHER);
    let res = send(
        &app,
        post_form(
            &format!("/files/{hash}/star"),
            Some(&cookie),
            "starred=true",
        ),
    )
    .await;
    assert_eq!(res.status(), StatusCode::SEE_OTHER);

    let detail = body_string(send(&app, get(&format!("/files/{hash}"), Some(&cookie))).await).await;
    assert!(detail.contains("Renamed shot.png"));
    assert!(detail.contains("Design ×") || detail.contains("design ×"));
    assert!(detail.contains("manual override: Photos"));
    assert!(detail.contains("Unstar"));

    // Removing a tag via the tag cloud is a manual hide (screenshot tag is auto).
    let res = send(
        &app,
        post_form(
            &format!("/files/{hash}/tag"),
            Some(&cookie),
            "tag=screenshot&present=false",
        ),
    )
    .await;
    assert_eq!(res.status(), StatusCode::SEE_OTHER);
    let detail = body_string(send(&app, get(&format!("/files/{hash}"), Some(&cookie))).await).await;
    assert!(detail.contains("Auto category: Screenshots"));
    assert!(detail.contains("manual override: Photos"));
    assert!(!detail.contains("screenshot ×"));

    // Moving to Trash hides it from the library but keeps it in Trash.
    let res = send(
        &app,
        post_form(
            &format!("/files/{hash}/trash"),
            Some(&cookie),
            "trashed=true",
        ),
    )
    .await;
    assert_eq!(res.status(), StatusCode::SEE_OTHER);
    let home = body_string(send(&app, get("/", Some(&cookie))).await).await;
    assert!(!home.contains("Renamed shot.png"));
    let trash = body_string(send(&app, get("/?trash=1", Some(&cookie))).await).await;
    assert!(trash.contains("Renamed shot.png"));
    assert!(trash.contains("cat-photos"));

    // Restore, then sign out and verify the old session is gone.
    let res = send(
        &app,
        post_form(
            &format!("/files/{hash}/trash"),
            Some(&cookie),
            "trashed=false",
        ),
    )
    .await;
    assert_eq!(res.status(), StatusCode::SEE_OTHER);
    let res = send(&app, post_form("/logout", Some(&cookie), "")).await;
    assert_eq!(res.status(), StatusCode::SEE_OTHER);
    let after_logout = send(&app, get("/", Some(&cookie))).await;
    assert_eq!(after_logout.status(), StatusCode::SEE_OTHER);
    assert_eq!(
        after_logout.headers().get(header::LOCATION).unwrap(),
        "/login"
    );

    // Reopen the same data directory: ledger and files survive a Hub restart.
    let app2 = build(dir.path(), false);
    let cookie2 = login(&app2).await;
    let home2 = body_string(send(&app2, get("/", Some(&cookie2))).await).await;
    assert!(home2.contains("Renamed shot.png"));
    assert!(home2.contains("cat-photos"));
    assert!(home2.contains("design"));
    let download2 = send(
        &app2,
        get(&format!("/files/{hash}/download"), Some(&cookie2)),
    )
    .await;
    assert_eq!(body_bytes(download2).await, bytes);
    let devices = body_string(send(&app2, get("/devices", Some(&cookie2))).await).await;
    assert!(devices.contains("Trove Hub"));
    assert!(devices.contains("Vault ID"));
}

#[tokio::test]
async fn remote_pairing_needs_admin_approval_and_returns_trust_bundle() {
    let dir = tempfile::tempdir().unwrap();
    let app = build(dir.path(), false);
    let cookie = login(&app).await;

    // Admin creates a one-time invite.
    let res = send(&app, post_json("/api/v1/admin/invites", Some(&cookie), "")).await;
    assert_eq!(res.status(), StatusCode::OK);
    let invite: serde_json::Value = serde_json::from_str(&body_string(res).await).unwrap();
    let nonce = invite["nonce"].as_str().unwrap().to_string();
    let code = invite["code"].as_str().unwrap().to_string();
    assert!(code.starts_with("trove-pair:v3:"));
    let parsed = HubPairingCode::from_code(&code).unwrap();
    assert_eq!(parsed.hub_url, "http://hub.test");
    assert_eq!(parsed.invite.nonce, nonce);

    // The Devices page shows the invite as a scannable QR plus the text code.
    let invite_html = body_string(
        send(
            &app,
            get(&format!("/devices?invite={nonce}"), Some(&cookie)),
        )
        .await,
    )
    .await;
    assert!(invite_html.contains("class=\"qr\""));
    assert!(invite_html.contains("<svg"));
    assert!(invite_html.contains("scan this QR code"));
    assert!(invite_html.contains("id=\"pair-code\""));
    assert!(invite_html.contains("id=\"pairing-state\""));
    assert!(invite_html.contains("/api/v1/admin/state"));

    // The live-state endpoint starts with no pending request; anonymous access is rejected.
    let state_before: serde_json::Value = serde_json::from_str(
        &body_string(send(&app, get("/api/v1/admin/state", Some(&cookie))).await).await,
    )
    .unwrap();
    assert_eq!(state_before["pending"], 0);
    let state_fp_before = state_before["fingerprint"].as_str().unwrap().to_string();
    let state_unauth = send(&app, get("/api/v1/admin/state", None)).await;
    assert_eq!(state_unauth.status(), StatusCode::SEE_OTHER);

    // A new device joins the vault locally from the invite and claims it.
    let mut device = Vault::join(
        dir.path().join("device"),
        &parsed.invite,
        "CLI Phone",
        "cli",
        now_millis(),
    )
    .unwrap();
    let request = serde_json::json!({
        "code": code,
        "device": device.identity().public(),
        "name": "CLI Phone",
        "platform": "cli",
    })
    .to_string();
    let res = send(&app, post_json("/api/v1/pair/request", None, &request)).await;
    assert_eq!(res.status(), StatusCode::ACCEPTED);
    let claimed: serde_json::Value = serde_json::from_str(&body_string(res).await).unwrap();
    assert_eq!(claimed["status"], "pending");

    // The live-state fingerprint changes as soon as the request arrives, which is
    // what makes the Devices page reload itself without a manual refresh.
    let state_pending: serde_json::Value = serde_json::from_str(
        &body_string(send(&app, get("/api/v1/admin/state", Some(&cookie))).await).await,
    )
    .unwrap();
    assert_eq!(state_pending["pending"], 1);
    assert_ne!(
        state_pending["fingerprint"].as_str().unwrap(),
        state_fp_before
    );

    // Claiming the same invite twice is rejected.
    let res = send(&app, post_json("/api/v1/pair/request", None, &request)).await;
    assert_eq!(res.status(), StatusCode::BAD_REQUEST);

    // Not approved yet: status is pending and the device is not trusted.
    let status: serde_json::Value = serde_json::from_str(
        &body_string(send(&app, get(&format!("/api/v1/pair/status/{nonce}"), None)).await).await,
    )
    .unwrap();
    assert_eq!(status["status"], "pending");

    // The Devices page shows the pending request.
    let devices_html = body_string(send(&app, get("/devices", Some(&cookie))).await).await;
    assert!(devices_html.contains("Waiting for approval"));
    assert!(devices_html.contains("CLI Phone"));

    // Approval requires an admin session.
    let unauth = send(
        &app,
        post_json(&format!("/api/v1/admin/pair/{nonce}/approve"), None, ""),
    )
    .await;
    assert_eq!(unauth.status(), StatusCode::SEE_OTHER); // redirected to /login

    let res = send(
        &app,
        post_json(
            &format!("/api/v1/admin/pair/{nonce}/approve"),
            Some(&cookie),
            "",
        ),
    )
    .await;
    assert_eq!(res.status(), StatusCode::OK);

    // The device polls, receives the signed trust bundle, and trusts the Hub.
    let status: serde_json::Value = serde_json::from_str(
        &body_string(send(&app, get(&format!("/api/v1/pair/status/{nonce}"), None)).await).await,
    )
    .unwrap();
    assert_eq!(status["status"], "approved");
    let bundle: TrustBundle = serde_json::from_value(status["trust_bundle"].clone()).unwrap();
    device.apply_trust_bundle(&bundle).unwrap();
    let devices = device.devices();
    assert_eq!(devices.len(), 2);
    assert!(devices.iter().any(|d| d.name == "Trove Hub"));
    assert!(devices.iter().any(|d| d.name == "CLI Phone" && d.is_self));
    assert_eq!(device.inviter().unwrap().device_id, bundle.issued_by);

    // Devices page now lists it as a trusted device, no longer pending, with a Remove action.
    let device_id = device.self_device_id().to_string();
    let remove_action = format!("/devices/{device_id}/remove");
    let devices_html = body_string(send(&app, get("/devices", Some(&cookie))).await).await;
    assert!(devices_html.contains("CLI Phone"));
    assert!(!devices_html.contains("Waiting for approval"));
    assert!(devices_html.contains(&remove_action));
    assert!(devices_html.contains("Trusted devices"));

    // Revoking requires an admin session.
    let unauth = send(
        &app,
        post_json(
            &format!("/api/v1/admin/devices/{device_id}/revoke"),
            None,
            "",
        ),
    )
    .await;
    assert_eq!(unauth.status(), StatusCode::SEE_OTHER);

    // Admin removes the device via the API; it moves to Removed and loses its Remove action.
    let res = send(
        &app,
        post_json(
            &format!("/api/v1/admin/devices/{device_id}/revoke"),
            Some(&cookie),
            "",
        ),
    )
    .await;
    assert_eq!(res.status(), StatusCode::OK);
    let devices_html = body_string(send(&app, get("/devices", Some(&cookie))).await).await;
    assert!(devices_html.contains("Removed devices"));
    assert!(devices_html.contains("CLI Phone"));
    assert!(devices_html.contains("Removed</span>"));
    assert!(!devices_html.contains(&remove_action));
    assert!(!devices_html.contains("Waiting for approval"));

    // Unknown devices are a 404; the Hub refuses to remove itself.
    let unknown = send(
        &app,
        post_json(
            "/api/v1/admin/devices/00000000000000000000000000000000/revoke",
            Some(&cookie),
            "",
        ),
    )
    .await;
    assert_eq!(unknown.status(), StatusCode::NOT_FOUND);
    let hub_id = device
        .inviter()
        .expect("device trusts Hub")
        .device_id
        .clone();
    let self_revoke = send(
        &app,
        post_json(
            &format!("/api/v1/admin/devices/{hub_id}/revoke"),
            Some(&cookie),
            "",
        ),
    )
    .await;
    assert_eq!(self_revoke.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn sessions_survive_hub_restart_and_logout_persists() {
    let dir = tempfile::tempdir().unwrap();
    let app = build(dir.path(), false);
    let cookie = login(&app).await;
    let raw_token = cookie.strip_prefix("trove_session=").unwrap();
    assert_eq!(
        send(&app, get("/", Some(&cookie))).await.status(),
        StatusCode::OK
    );

    // Only the hash of the session token is persisted to the data volume.
    let stored = std::fs::read_to_string(dir.path().join("data/sessions.json")).unwrap();
    assert!(!stored.contains(raw_token));
    assert!(stored.contains("trove_session") == false);
    assert!(stored.contains(raw_token) == false);

    // Simulate a Hub redeploy/restart: a fresh app over the same data dir must accept the old cookie.
    let restarted = build(dir.path(), false);
    assert_eq!(
        send(&restarted, get("/", Some(&cookie))).await.status(),
        StatusCode::OK
    );
    let devices = send(&restarted, get("/devices", Some(&cookie))).await;
    assert_eq!(devices.status(), StatusCode::OK);

    // Logout is persisted too: even after another restart the old cookie is rejected.
    let logout = send(&restarted, post_form("/logout", Some(&cookie), "")).await;
    assert_eq!(logout.status(), StatusCode::SEE_OTHER);
    let restarted_again = build(dir.path(), false);
    let after = send(&restarted_again, get("/", Some(&cookie))).await;
    assert_eq!(after.status(), StatusCode::SEE_OTHER);
    assert_eq!(after.headers().get(header::LOCATION).unwrap(), "/login");
}

#[tokio::test]
async fn cross_origin_mutations_are_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let app = build(dir.path(), false);
    let cookie = login(&app).await;

    // Upload one file so we have a valid hash to mutate.
    let (content_type, multipart_body) = multipart_upload("note.txt", "text/plain", b"hello");
    let req = Request::builder()
        .method(Method::POST)
        .uri("/upload")
        .header(header::HOST, "hub.test")
        .header(header::COOKIE, &cookie)
        .header(header::CONTENT_TYPE, content_type)
        .body(Body::from(multipart_body))
        .unwrap();
    assert_eq!(send(&app, req).await.status(), StatusCode::SEE_OTHER);
    let home = body_string(send(&app, get("/", Some(&cookie))).await).await;
    let hash = extract_hash(&home);

    let req = Request::builder()
        .method(Method::POST)
        .uri(format!("/files/{hash}/rename"))
        .header(header::HOST, "hub.test")
        .header(header::COOKIE, &cookie)
        .header(header::ORIGIN, "https://evil.example")
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Body::from("name=owned.txt"))
        .unwrap();
    let res = send(&app, req).await;
    assert_eq!(res.status(), StatusCode::FORBIDDEN);

    // A same-origin Origin header is accepted.
    let req = Request::builder()
        .method(Method::POST)
        .uri(format!("/files/{hash}/rename"))
        .header(header::HOST, "hub.test")
        .header(header::COOKIE, &cookie)
        .header(header::ORIGIN, "http://hub.test")
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Body::from("name=kept.txt"))
        .unwrap();
    let res = send(&app, req).await;
    assert_eq!(res.status(), StatusCode::SEE_OTHER);
}

async fn read_http_request(stream: &mut tokio::net::TcpStream) -> String {
    use tokio::io::AsyncReadExt;
    let mut data = Vec::new();
    let mut buf = [0u8; 4096];
    loop {
        let n = stream.read(&mut buf).await.unwrap_or(0);
        if n == 0 {
            break;
        }
        data.extend_from_slice(&buf[..n]);
        if let Some(pos) = data.windows(4).position(|w| w == b"\r\n\r\n") {
            let head = String::from_utf8_lossy(&data[..pos]).to_ascii_lowercase();
            if let Some(line) = head.lines().find(|l| l.starts_with("content-length:")) {
                let len: usize = line.split(':').nth(1).unwrap().trim().parse().unwrap_or(0);
                if data.len() >= pos + 4 + len {
                    break;
                }
            } else if data.len() > pos + 4 {
                break;
            }
        }
    }
    String::from_utf8_lossy(&data).to_string()
}

#[tokio::test]
async fn webhook_api_persists_and_fires_on_upload() {
    use tokio::io::AsyncWriteExt;
    use tokio::net::TcpListener;
    use tokio::sync::oneshot;

    let dir = tempfile::tempdir().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let (tx, rx) = oneshot::channel::<String>();
    let server = tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        let request = read_http_request(&mut stream).await;
        let body = request
            .split_once("\r\n\r\n")
            .map(|(_, body)| body.to_string())
            .unwrap_or_default();
        let _ = tx.send(body);
        let _ = stream
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok")
            .await;
    });

    let app = build(dir.path(), false);
    let cookie = login(&app).await;

    // Invalid URLs are rejected; valid ones are persisted and listed.
    let bad = send(
        &app,
        post_json(
            "/api/v1/admin/webhooks",
            Some(&cookie),
            r#"{"url":"ftp://nope"}"#,
        ),
    )
    .await;
    assert_eq!(bad.status(), StatusCode::BAD_REQUEST);

    let hook_url = format!("http://{addr}/hook");
    let add = send(
        &app,
        post_json(
            "/api/v1/admin/webhooks",
            Some(&cookie),
            &format!(r#"{{"url":"{hook_url}"}}"#),
        ),
    )
    .await;
    assert_eq!(add.status(), StatusCode::OK);
    let listed = body_string(send(&app, get("/api/v1/admin/webhooks", Some(&cookie))).await).await;
    assert!(listed.contains(&hook_url), "listed webhooks: {listed}");
    let devices_page = body_string(send(&app, get("/devices", Some(&cookie))).await).await;
    assert!(devices_page.contains("Webhooks"));
    assert!(devices_page.contains(&hook_url));
    assert!(dir.path().join("data/webhooks.json").exists());

    // Uploading a file emits a files.added webhook.
    let (content_type, multipart_body) = multipart_upload(
        "webhook-test.txt",
        "text/plain",
        b"hub webhook payload test",
    );
    let upload = Request::builder()
        .method(Method::POST)
        .uri("/upload")
        .header(header::HOST, "hub.test")
        .header(header::COOKIE, &cookie)
        .header(header::CONTENT_TYPE, content_type)
        .body(Body::from(multipart_body))
        .unwrap();
    let res = send(&app, upload).await;
    assert_eq!(res.status(), StatusCode::SEE_OTHER);
    let body = tokio::time::timeout(std::time::Duration::from_secs(5), rx)
        .await
        .expect("webhook request timed out")
        .expect("webhook body");
    assert!(
        body.contains("\"event\":\"files.added\""),
        "payload: {body}"
    );
    assert!(body.contains("webhook-test.txt"), "payload: {body}");
    assert!(body.contains("\"vault_id\""), "payload: {body}");
    server.await.unwrap();

    let remove = Request::builder()
        .method(Method::DELETE)
        .uri("/api/v1/admin/webhooks")
        .header(header::HOST, "hub.test")
        .header(header::COOKIE, &cookie)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(format!(r#"{{"url":"{hook_url}"}}"#)))
        .unwrap();
    let removed = send(&app, remove).await;
    assert_eq!(removed.status(), StatusCode::OK);
    let listed = body_string(send(&app, get("/api/v1/admin/webhooks", Some(&cookie))).await).await;
    assert!(
        !listed.contains(&hook_url),
        "webhook still listed: {listed}"
    );
}

#[tokio::test]
async fn text_and_link_notes_preview_in_detail() {
    let dir = tempfile::tempdir().unwrap();
    let app = build(dir.path(), false);
    let cookie = login(&app).await;

    let note = b"# Example Article\n\nhttps://example.com/article\n";
    let (content_type, multipart_body) = multipart_upload("Example Article.md", "text/markdown", note);
    let upload = Request::builder()
        .method(Method::POST)
        .uri("/upload")
        .header(header::HOST, "hub.test")
        .header(header::COOKIE, &cookie)
        .header(header::CONTENT_TYPE, content_type)
        .body(Body::from(multipart_body))
        .unwrap();
    let res = send(&app, upload).await;
    assert_eq!(res.status(), StatusCode::SEE_OTHER);

    let home = body_string(send(&app, get("/", Some(&cookie))).await).await;
    assert!(home.contains("Example Article.md"));
    let hash = extract_hash(&home);
    let detail = body_string(send(&app, get(&format!("/files/{hash}"), Some(&cookie))).await).await;
    assert!(detail.contains("preview-text"), "detail missing text preview: {detail}");
    assert!(detail.contains("https://example.com/article"));
    assert!(
        detail.contains("href=\"https://example.com/article\""),
        "link note URL is not clickable: {detail}"
    );
}

