use std::env;
use std::error::Error;
use std::net::SocketAddr;
use std::path::PathBuf;
use tokio::net::TcpListener;
use trove_hub::{build_app, HubConfig};

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    let password = env::var("TROVE_HUB_PASSWORD").map_err(|_| {
        "TROVE_HUB_PASSWORD is required. Set it in the environment or docker-compose.yml."
    })?;
    let data_dir = PathBuf::from(env::var("TROVE_DATA_DIR").unwrap_or_else(|_| "./data".into()));
    let bind: String = env::var("TROVE_BIND").unwrap_or_else(|_| "0.0.0.0".into());
    let port: u16 = env::var("TROVE_PORT")
        .ok()
        .and_then(|p| p.parse().ok())
        .unwrap_or(8080);
    let secure_cookies = env::var("TROVE_COOKIE_SECURE")
        .map(|v| matches!(v.as_str(), "1" | "true" | "TRUE" | "yes" | "on"))
        .unwrap_or(false);

    let public_url = env::var("TROVE_PUBLIC_URL")
        .ok()
        .map(|v| v.trim().trim_end_matches('/').to_string())
        .filter(|v| !v.is_empty());
    let webhook_urls: Vec<String> = env::var("TROVE_WEBHOOK_URLS")
        .ok()
        .map(|raw| {
            raw.split(',')
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect()
        })
        .unwrap_or_default();

    let app = build_app(HubConfig {
        data_dir: data_dir.clone(),
        password,
        secure_cookies,
        public_url,
        webhook_urls,
    })?;

    let addr: SocketAddr = format!("{bind}:{port}").parse()?;
    let listener = TcpListener::bind(addr).await?;
    println!("Trove Hub listening on http://{addr}");
    println!("Data directory: {}", data_dir.display());
    println!("Web login: set by TROVE_HUB_PASSWORD; secure cookies: {secure_cookies}");
    println!("Put this behind HTTPS (Caddy/reverse proxy) before exposing it beyond localhost.");

    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await?;
    Ok(())
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let terminate = async {
        if let Ok(mut signal) =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            signal.recv().await;
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();
    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }
}
