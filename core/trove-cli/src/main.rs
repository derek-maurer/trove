use clap::{Parser, Subcommand};
use futures_util::{SinkExt, StreamExt};
use serde_json::json;
use std::error::Error;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{connect_async, MaybeTlsStream, WebSocketStream};
use trove_core::hlc::now_millis;
use trove_core::sync::{check_hello, message_name, sync_message_frames, SyncMessageAssembler};
use trove_core::{
    handshake_in_memory, safety_code, BlobReceiver, Category, DevicePublic, FilePreference,
    HubPairingCode, IngestSignals, NoiseHandshake, SecureChannel, SyncMessage, SyncPolicy,
    TrustBundle, Vault, CORE_VERSION,
};

type Ws = WebSocketStream<MaybeTlsStream<TcpStream>>;

#[derive(Parser, Debug)]
#[command(
    name = "trove-cli",
    version,
    about = "Headless peer and protocol harness for Trove"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand, Debug)]
enum Command {
    /// Print the core version.
    Version,
    /// Pair three simulated peers, sync files through selective-sync rules, and
    /// exercise the Noise XX encrypted channel.
    Demo {
        /// Directory to create the simulated vaults in. A temp directory is used when omitted.
        #[arg(long)]
        dir: Option<PathBuf>,
    },
    /// List the files in a vault directory.
    List {
        #[arg(long)]
        dir: PathBuf,
    },
    /// Create a new local vault.
    Init {
        #[arg(long)]
        dir: PathBuf,
        #[arg(long, default_value = "My Trove")]
        vault_name: String,
        #[arg(long, default_value = "Trove CLI")]
        device_name: String,
        #[arg(long, default_value = "cli")]
        platform: String,
    },
    /// Import a file into a local vault.
    Import {
        #[arg(long)]
        dir: PathBuf,
        #[arg(long)]
        file: PathBuf,
        /// Optional display name; defaults to the file's name.
        #[arg(long)]
        name: Option<String>,
    },
    /// Pair a new vault with a Trove Hub using a one-time Hub pairing code.
    Pair {
        #[arg(long)]
        dir: PathBuf,
        #[arg(long)]
        code_file: PathBuf,
        #[arg(long)]
        name: String,
        #[arg(long, default_value = "cli")]
        platform: String,
        #[arg(long, default_value_t = 120)]
        timeout_secs: u64,
    },
    /// Sync a Hub-paired vault with its Hub over the encrypted WebSocket protocol.
    Sync {
        #[arg(long)]
        dir: PathBuf,
        /// Override the Hub URL saved at pair time.
        #[arg(long)]
        hub: Option<String>,
    },
    /// Listen for one paired LAN peer over Noise-sealed TCP and sync with it.
    LanServe {
        #[arg(long)]
        dir: PathBuf,
        #[arg(long, default_value = "0.0.0.0:47820")]
        bind: String,
        #[arg(long, default_value_t = 120)]
        timeout_secs: u64,
    },
    /// Adopt an existing standalone (local-only) vault into a Hub vault using a
    /// one-time Hub pairing code, preserving local files and metadata.
    Adopt {
        #[arg(long)]
        dir: PathBuf,
        #[arg(long)]
        code_file: PathBuf,
        #[arg(long)]
        name: String,
        #[arg(long, default_value = "cli")]
        platform: String,
        #[arg(long, default_value_t = 120)]
        timeout_secs: u64,
    },
    /// Sync directly with a paired LAN peer over Noise-sealed TCP.
    LanSync {
        #[arg(long)]
        dir: PathBuf,
        /// Peer listener address, e.g. 192.0.2.20:47820
        #[arg(long)]
        address: String,
        /// Trusted device id of the peer (from `list`/`devices` or the paired device).
        #[arg(long)]
        device_id: String,
        #[arg(long, default_value_t = 120)]
        timeout_secs: u64,
    },
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    let cli = Cli::parse();
    match cli.command {
        Command::Version => println!("trove-core {}", CORE_VERSION),
        Command::Demo { dir } => run_demo(dir)?,
        Command::List { dir } => {
            let vault = Vault::open(&dir)?;
            println!("{}", serde_json::to_string_pretty(&vault.list_files(true))?);
        }
        Command::Init {
            dir,
            vault_name,
            device_name,
            platform,
        } => {
            let vault = Vault::create(&dir, &vault_name, &device_name, &platform)?;
            println!(
                "INIT_OK vault_id={} device_id={} dir={}",
                vault.vault_id(),
                vault.self_device_id(),
                dir.display()
            );
        }
        Command::Import { dir, file, name } => {
            let mut vault = Vault::open(&dir)?;
            let view = match name {
                Some(name) => {
                    let bytes = std::fs::read(&file)?;
                    vault.import_bytes(&name, &bytes, "cli", None)?
                }
                None => vault.import_file(&file, "cli", None)?,
            };
            println!(
                "IMPORTED hash={} name={:?} category={} tags={:?} size={}",
                view.content_hash,
                view.name,
                view.category.label(),
                view.tags,
                view.size
            );
        }
        Command::Pair {
            dir,
            code_file,
            name,
            platform,
            timeout_secs,
        } => run_pair(&dir, &code_file, &name, &platform, timeout_secs).await?,
        Command::Sync { dir, hub } => run_sync(&dir, hub).await?,
        Command::Adopt {
            dir,
            code_file,
            name,
            platform,
            timeout_secs,
        } => {
            let code = std::fs::read_to_string(&code_file)?.trim().to_string();
            let result = trove_ffi::adopt_vault_into_hub(
                dir.to_string_lossy().to_string(),
                code,
                name,
                platform,
                timeout_secs,
            )
            .await?;
            println!(
                "ADOPT_OK vault_id={} device_id={} hub={}",
                result.vault_id, result.device_id, result.hub_url
            );
        }
        Command::LanServe {
            dir,
            bind,
            timeout_secs,
        } => {
            let summary =
                trove_ffi::lan_serve_peer(dir.to_string_lossy().to_string(), bind, timeout_secs)
                    .await?;
            println!(
                "LAN_SERVE_OK peer={} ({}) ops_in={} ops_out={} blobs_sent={} blobs_received={} files={} local={}",
                summary.peer_name,
                summary.peer_device_id,
                summary.ops_in,
                summary.ops_out,
                summary.blobs_sent,
                summary.blobs_received,
                summary.files_total,
                summary.files_local
            );
        }
        Command::LanSync {
            dir,
            address,
            device_id,
            timeout_secs,
        } => {
            let summary = trove_ffi::lan_sync_with_peer(
                dir.to_string_lossy().to_string(),
                address,
                device_id,
                timeout_secs,
            )
            .await?;
            println!(
                "LAN_SYNC_OK peer={} ({}) ops_in={} ops_out={} blobs_sent={} blobs_received={} files={} local={}",
                summary.peer_name,
                summary.peer_device_id,
                summary.ops_in,
                summary.ops_out,
                summary.blobs_sent,
                summary.blobs_received,
                summary.files_total,
                summary.files_local
            );
        }
    }
    Ok(())
}

// ───────────────────────────── offline demo ─────────────────────────────

fn pair_three(root: &Path) -> Result<(Vault, Vault, Vault), Box<dyn Error>> {
    let now = now_millis();
    let mut a = Vault::create(
        root.join("mac"),
        "My Trove",
        "My MacBook",
        "macos",
    )?;
    println!("vault {} created on {}", a.vault_id(), a.self_device_name());

    let invite_a = a.create_invite(now, 120_000)?;
    println!("pair code (A -> B): {}...", &invite_a.to_code()?[..34]);
    let mut b = Vault::join(
        root.join("pixel"),
        &invite_a,
        "My Pixel",
        "android",
        now,
    )?;
    a.pair_device(
        &invite_a.nonce,
        b.identity().public(),
        "My Pixel",
        "android",
        now,
    )?;
    a.sync_with(&mut b)?;

    let invite_b = b.create_invite(now + 1, 120_000)?;
    let mut c = Vault::join(
        root.join("iphone"),
        &invite_b,
        "My iPhone",
        "ios",
        now + 1,
    )?;
    b.pair_device(
        &invite_b.nonce,
        c.identity().public(),
        "My iPhone",
        "ios",
        now + 1,
    )?;
    let bundle = b.trust_bundle(now + 1)?;
    c.apply_trust_bundle(&bundle)?;
    b.sync_with(&mut c)?;
    a.sync_with(&mut b)?;
    a.sync_with(&mut c)?;

    println!("paired devices: {}", a.devices().len());
    Ok((a, b, c))
}

fn run_demo(dir: Option<PathBuf>) -> Result<(), Box<dyn Error>> {
    let started = Instant::now();
    let _temp_guard;
    let root = match dir {
        Some(d) => {
            std::fs::create_dir_all(&d)?;
            _temp_guard = None;
            d
        }
        None => {
            let t = tempfile::tempdir()?;
            let p = t.path().to_path_buf();
            _temp_guard = Some(t);
            p
        }
    };

    let (mut a, mut b, mut c) = pair_three(&root)?;

    let mut phone_policy = SyncPolicy::mobile_auto();
    phone_policy.max_auto_bytes = 1024 * 1024;
    b.set_policy(phone_policy)?;

    let screenshot = a.import_bytes(
        "Screenshot 2026-12-30 at 10.42.18.png",
        b"not-a-real-png-but-good-enough-for-the-demo",
        "macos",
        Some(IngestSignals {
            mime: Some("image/png".into()),
            width: Some(1179),
            height: Some(2556),
            has_camera_exif: Some(false),
            ..Default::default()
        }),
    )?;
    a.sync_with(&mut b)?;
    a.sync_with(&mut c)?;
    b.sync_with(&mut c)?;
    println!(
        "screenshot → category={} tags={:?} local(mac/pixel/iphone)={}/{}/{}",
        screenshot.category.label(),
        screenshot.tags,
        a.get_file(&screenshot.content_hash)
            .unwrap()
            .local_available,
        b.get_file(&screenshot.content_hash)
            .unwrap()
            .local_available,
        c.get_file(&screenshot.content_hash)
            .unwrap()
            .local_available
    );

    let big: Vec<u8> = (0..2 * 1024 * 1024).map(|i| (i % 251) as u8).collect();
    let video = a.import_bytes(
        "launch-keynote.mp4",
        &big,
        "macos",
        Some(IngestSignals {
            mime: Some("video/mp4".into()),
            duration_ms: Some(600_000),
            ..Default::default()
        }),
    )?;
    a.sync_with(&mut b)?;
    a.sync_with(&mut c)?;
    b.sync_with(&mut c)?;
    let on_pixel = b.get_file(&video.content_hash).unwrap();
    let on_iphone = c.get_file(&video.content_hash).unwrap();
    println!(
        "large video → category={} pixel.local={} pixel.auto_fetch={} iphone.local={}",
        video.category.label(),
        on_pixel.local_available,
        on_pixel.auto_fetch,
        on_iphone.local_available
    );
    if on_pixel.local_available || on_pixel.auto_fetch {
        return Err("selective sync failed: the phone stored a large Media file".into());
    }
    if !on_iphone.local_available {
        return Err("mac/iphone should have kept the large video".into());
    }

    b.fetch_file(&a, &video.content_hash)?;
    if !b
        .get_file(&video.content_hash)
        .ok_or("video metadata missing after sync")?
        .local_available
    {
        return Err("manual fetch did not produce a local copy".into());
    }
    b.remove_local_copy(&video.content_hash)?;
    if b.get_file(&video.content_hash)
        .ok_or("video metadata missing after remove")?
        .local_available
    {
        return Err("remove_local_copy left the blob in place".into());
    }
    println!("selective sync → pixel metadata kept, bytes on demand, manual fetch/remove works");

    b.pin_file(&screenshot.content_hash)?;
    b.rename_file(&screenshot.content_hash, "Design review screenshot.png")?;
    b.set_tag(&screenshot.content_hash, "Design", true)?;
    b.set_manual_category(&screenshot.content_hash, Category::Photos)?;
    c.set_tag(&screenshot.content_hash, "work", true)?;
    c.set_starred(&screenshot.content_hash, true)?;
    a.sync_with(&mut b)?;
    b.sync_with(&mut c)?;
    a.sync_with(&mut c)?;
    if a.vector_clock() != b.vector_clock() || b.vector_clock() != c.vector_clock() {
        return Err("ledger did not converge".into());
    }
    let final_view = a.get_file(&screenshot.content_hash).unwrap();
    println!(
        "converged → {} ops, name={:?}, category={} (manual={:?}, auto={}), tags={:?}, starred={}",
        a.op_count(),
        final_view.name,
        final_view.category.label(),
        final_view.manual_category.map(|c| c.label()),
        final_view.auto_category.label(),
        final_view.tags,
        final_view.starred
    );
    if final_view.category != Category::Photos
        || final_view.manual_category != Some(Category::Photos)
    {
        return Err("manual category override did not win".into());
    }
    if b.file_preference(&screenshot.content_hash) != FilePreference::Pin {
        return Err("pin preference was not persisted".into());
    }

    let mut secure = handshake_in_memory(a.identity(), b.identity())?;
    let code = safety_code(
        &secure.initiator_remote_static,
        &secure.responder_remote_static,
    );
    let sealed_ping = secure.initiator.seal(b"trove ping")?;
    let opened_ping = secure.responder.open(&sealed_ping)?;
    let sealed_pong = secure.responder.seal(b"pong")?;
    let opened_pong = secure.initiator.open(&sealed_pong)?;
    if opened_ping != b"trove ping" || opened_pong != b"pong" {
        return Err("noise channel round-trip failed".into());
    }
    let mut tampered = sealed_ping.clone();
    tampered[0] ^= 0x01;
    if secure.responder.open(&tampered).is_ok() {
        return Err("noise channel accepted tampered ciphertext".into());
    }
    println!(
        "noise XX → messages {:?} bytes, safety code {code}, sealed ping {} bytes → {} bytes, tamper rejected",
        secure.handshake_message_sizes,
        b"trove ping".len(),
        sealed_ping.len()
    );

    let reopened = Vault::open(b.data_dir())?;
    if reopened.vector_clock() != b.vector_clock()
        || reopened.get_file(&screenshot.content_hash) != b.get_file(&screenshot.content_hash)
    {
        return Err("reopened vault does not match in-memory state".into());
    }
    println!(
        "persistence → reopened pixel vault with {} ops and {} files in {:?}",
        reopened.op_count(),
        reopened.list_files(false).len(),
        started.elapsed()
    );
    println!("DEMO OK");
    Ok(())
}

// ───────────────────────────── Hub pairing ─────────────────────────────

fn hub_url_from_arg(hub: &str) -> String {
    hub.trim().trim_end_matches('/').to_string()
}

async fn run_pair(
    dir: &Path,
    code_file: &Path,
    name: &str,
    platform: &str,
    timeout_secs: u64,
) -> Result<(), Box<dyn Error>> {
    let code = std::fs::read_to_string(code_file)?.trim().to_string();
    let parsed = HubPairingCode::from_code(&code)?;
    let hub_url = hub_url_from_arg(&parsed.hub_url);
    let now = now_millis();
    let vault = Vault::join(dir, &parsed.invite, name, platform, now)?;
    let device = vault.identity().public();
    drop(vault);
    std::fs::write(dir.join("hub_url.txt"), &hub_url)?;

    let client = reqwest::Client::new();
    let resp = client
        .post(format!("{hub_url}/api/v1/pair/request"))
        .json(&json!({
            "code": code,
            "device": device,
            "name": name,
            "platform": platform,
        }))
        .send()
        .await?;
    if !resp.status().is_success() {
        return Err(format!(
            "pair request failed: HTTP {} {}",
            resp.status(),
            resp.text().await.unwrap_or_default()
        )
        .into());
    }
    println!(
        "pair request sent for {:?} — waiting for approval in the Hub's Devices page...",
        name
    );

    let deadline = Instant::now() + Duration::from_secs(timeout_secs);
    loop {
        if Instant::now() > deadline {
            return Err("timed out waiting for Hub approval".into());
        }
        let status_resp = client
            .get(format!(
                "{hub_url}/api/v1/pair/status/{}",
                parsed.invite.nonce
            ))
            .send()
            .await?;
        if !status_resp.status().is_success() {
            return Err(format!("pair status failed: HTTP {}", status_resp.status()).into());
        }
        let value: serde_json::Value = status_resp.json().await?;
        match value.get("status").and_then(|s| s.as_str()) {
            Some("pending") => tokio::time::sleep(Duration::from_millis(250)).await,
            Some("approved") => {
                let bundle_value = value
                    .get("trust_bundle")
                    .cloned()
                    .ok_or("approved response is missing trust_bundle")?;
                let bundle: TrustBundle = serde_json::from_value(bundle_value)?;
                let mut vault = Vault::open(dir)?;
                vault.apply_trust_bundle(&bundle)?;
                println!(
                    "PAIRED vault_id={} device_id={} hub={}",
                    vault.vault_id(),
                    vault.self_device_id(),
                    hub_url
                );
                return Ok(());
            }
            Some("denied") => return Err("the Hub denied this pairing request".into()),
            other => return Err(format!("unexpected pair status: {other:?}").into()),
        }
    }
}

// ───────────────────────────── Hub sync (encrypted WebSocket) ─────────────────────────────

async fn recv_binary(socket: &mut Ws) -> Result<Option<Vec<u8>>, Box<dyn Error>> {
    loop {
        match socket.next().await {
            Some(Ok(Message::Binary(bytes))) => return Ok(Some(bytes.to_vec())),
            Some(Ok(Message::Ping(_)))
            | Some(Ok(Message::Pong(_)))
            | Some(Ok(Message::Frame(_))) => continue,
            Some(Ok(Message::Close(_))) | None => return Ok(None),
            Some(Ok(Message::Text(_))) => return Err("unexpected text frame from Hub".into()),
            Some(Err(e)) => return Err(format!("websocket receive failed: {e}").into()),
        }
    }
}

async fn send_sync(
    socket: &mut Ws,
    channel: &mut SecureChannel,
    message: &SyncMessage,
) -> Result<(), Box<dyn Error>> {
    let encoded = message.encode()?;
    for frame in sync_message_frames(&encoded) {
        let sealed = channel.seal(&frame)?;
        socket.send(Message::Binary(sealed.into())).await?;
    }
    Ok(())
}

async fn recv_sync(
    socket: &mut Ws,
    channel: &mut SecureChannel,
) -> Result<Option<SyncMessage>, Box<dyn Error>> {
    let mut assembler = SyncMessageAssembler::new();
    loop {
        let Some(frame) = recv_binary(socket).await? else {
            return Ok(None);
        };
        let plain = channel.open(&frame)?;
        let Some(plain) = assembler.feed(plain)? else {
            continue;
        };
        let message = SyncMessage::decode(&plain)?;
        if let SyncMessage::Error { code, message } = &message {
            return Err(format!("Hub error {code}: {message}").into());
        }
        return Ok(Some(message));
    }
}

async fn run_sync(dir: &Path, hub_override: Option<String>) -> Result<(), Box<dyn Error>> {
    let hub_url = match hub_override {
        Some(url) => hub_url_from_arg(&url),
        None => hub_url_from_arg(&std::fs::read_to_string(dir.join("hub_url.txt"))?),
    };
    let ws_url = if let Some(rest) = hub_url.strip_prefix("https://") {
        format!("wss://{rest}/ws/sync")
    } else if let Some(rest) = hub_url.strip_prefix("http://") {
        format!("ws://{rest}/ws/sync")
    } else {
        return Err("Hub URL must start with http:// or https://".into());
    };

    let vault = Vault::open(dir)?;
    let hub_public: DevicePublic = vault
        .inviter()
        .cloned()
        .ok_or("this vault was not paired through a Hub")?;

    let (mut socket, _response) = connect_async(&ws_url).await?;
    let mut handshake = NoiseHandshake::initiator(vault.identity())?;
    socket
        .send(Message::Binary(handshake.write(&[])?.into()))
        .await?;
    let m2 = recv_binary(&mut socket)
        .await?
        .ok_or("Hub closed during Noise handshake")?;
    handshake.read(&m2)?;
    socket
        .send(Message::Binary(handshake.write(&[])?.into()))
        .await?;
    let (mut channel, remote_static) = handshake.finish()?;
    if hex::encode(&remote_static) != hub_public.noise_public {
        return Err("Hub Noise identity does not match the pairing invite".into());
    }
    println!("noise handshake complete with Hub {}", hub_public.device_id);

    let mut vault = vault;
    send_sync(&mut socket, &mut channel, &SyncMessage::hello(&vault)).await?;
    let hub_hello = recv_sync(&mut socket, &mut channel)
        .await?
        .ok_or("Hub closed before hello")?;
    let (_hub_device, hub_initial_clock) =
        check_hello(&hub_hello, vault.vault_id(), Some(&hub_public.device_id))?;

    // Send the ops the Hub is missing, then wait for the Hub's ops.
    let ops = vault.ops_missing(&hub_initial_clock);
    let ops_out = ops.len();
    if !ops.is_empty() {
        send_sync(&mut socket, &mut channel, &SyncMessage::Ops { ops }).await?;
    }
    send_sync(
        &mut socket,
        &mut channel,
        &SyncMessage::OpsDone {
            clock: vault.vector_clock(),
        },
    )
    .await?;

    let hub_clock_after = loop {
        let message = recv_sync(&mut socket, &mut channel)
            .await?
            .ok_or("Hub closed during ledger sync")?;
        match message {
            SyncMessage::Ops { ops } => {
                for op in ops {
                    vault.apply_remote(op)?;
                }
            }
            SyncMessage::OpsDone { clock } => break clock,
            other => {
                return Err(
                    format!("expected Hub ops/ops_done, got {}", message_name(&other)).into(),
                )
            }
        }
    };
    if vault.vector_clock() != hub_clock_after {
        return Err("ledger did not converge with the Hub".into());
    }

    // Phase 3: serve blobs the Hub wants from us.
    let hub_wants = match recv_sync(&mut socket, &mut channel)
        .await?
        .ok_or("Hub closed before wanted_blobs")?
    {
        SyncMessage::WantedBlobs { files } => files,
        other => {
            return Err(format!("expected Hub wanted_blobs, got {}", message_name(&other)).into())
        }
    };
    let mut blobs_to_hub = 0usize;
    for wanted in hub_wants {
        let manifest = match vault.manifest_for(&wanted.content_hash) {
            Ok(m) if m.hash()? == wanted.manifest_hash && vault.has_blob(&wanted.content_hash) => {
                Some(m)
            }
            _ => None,
        };
        let Some(manifest) = manifest else {
            send_sync(
                &mut socket,
                &mut channel,
                &SyncMessage::BlobUnavailable {
                    content_hash: wanted.content_hash,
                },
            )
            .await?;
            continue;
        };
        send_sync(
            &mut socket,
            &mut channel,
            &SyncMessage::Manifest {
                manifest: manifest.clone(),
            },
        )
        .await?;
        for index in 0..manifest.chunks.len() as u32 {
            let data = vault.read_blob_chunk(&manifest, index)?;
            send_sync(
                &mut socket,
                &mut channel,
                &SyncMessage::Chunk {
                    content_hash: manifest.content_hash.clone(),
                    index,
                    data,
                },
            )
            .await?;
        }
        send_sync(
            &mut socket,
            &mut channel,
            &SyncMessage::BlobDone {
                content_hash: manifest.content_hash.clone(),
            },
        )
        .await?;
        blobs_to_hub += 1;
    }
    send_sync(&mut socket, &mut channel, &SyncMessage::PullDone).await?;

    // Phase 4: pull blobs this device wants from the Hub.
    let device_wants = vault.wanted_blobs();
    let wanted_count = device_wants.len();
    send_sync(
        &mut socket,
        &mut channel,
        &SyncMessage::WantedBlobs {
            files: device_wants,
        },
    )
    .await?;
    let mut receiver = BlobReceiver::new();
    let mut blobs_from_hub = 0usize;
    let mut unavailable = 0usize;
    loop {
        let message = recv_sync(&mut socket, &mut channel)
            .await?
            .ok_or("Hub closed while sending blobs")?;
        match message {
            SyncMessage::Manifest { manifest } => {
                receiver.on_manifest(&mut vault, manifest)?;
            }
            SyncMessage::Chunk {
                content_hash,
                index,
                data,
            } => {
                receiver.on_chunk(&mut vault, &content_hash, index, &data)?;
            }
            SyncMessage::BlobDone { content_hash } => {
                receiver.on_done(&mut vault, &content_hash)?;
                blobs_from_hub += 1;
            }
            SyncMessage::BlobUnavailable { content_hash } => {
                receiver.on_unavailable(&content_hash);
                unavailable += 1;
            }
            SyncMessage::PullDone => break,
            other => {
                return Err(format!(
                    "expected blob frames or pull_done, got {}",
                    message_name(&other)
                )
                .into())
            }
        }
    }
    let complete = recv_sync(&mut socket, &mut channel)
        .await?
        .ok_or("Hub closed before sync_complete")?;
    if !matches!(complete, SyncMessage::SyncComplete) {
        return Err(format!("expected sync_complete, got {}", message_name(&complete)).into());
    }
    let _ = socket.close(None).await;

    let files = vault.list_files(false);
    let local_files = files.iter().filter(|f| f.local_available).count();
    let remote_files = files.iter().filter(|f| !f.local_available).count();
    println!(
        "SYNC_OK ops_out={} ops={} files={} local={} remote_only={} blobs_to_hub={} blobs_from_hub={} unavailable={} wanted={}",
        ops_out,
        vault.op_count(),
        files.len(),
        local_files,
        remote_files,
        blobs_to_hub,
        blobs_from_hub,
        unavailable,
        wanted_count
    );
    Ok(())
}
