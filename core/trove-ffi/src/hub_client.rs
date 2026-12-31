//! Rust-owned Hub client used by the native apps through UniFFI. The CLI has a
//! parallel reference implementation; both speak the same sequential Noise/WSS
//! protocol defined in `trove_core::sync`.

use crate::{ffi_err, FfiError, HubPairingResult, HubSyncSummary};
use futures_util::{SinkExt, StreamExt};
use serde_json::json;
use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{connect_async, MaybeTlsStream, WebSocketStream};
use trove_core::hlc::now_millis;
use trove_core::sync::{check_hello, message_name, sync_message_frames, SyncMessageAssembler};
use trove_core::{
    BlobReceiver, DevicePublic, FilePreference, FileView, HubPairingCode, IngestSignals,
    NoiseHandshake, SecureChannel, SyncMessage, TrustBundle, Vault,
};

type Ws = WebSocketStream<MaybeTlsStream<TcpStream>>;

fn hub_url_from(raw: &str) -> String {
    raw.trim().trim_end_matches('/').to_string()
}

pub async fn pair(
    data_dir: &str,
    code: &str,
    name: &str,
    platform: &str,
    timeout_secs: u64,
) -> Result<HubPairingResult, FfiError> {
    let code = code.trim().to_string();
    let parsed = HubPairingCode::from_code(&code).map_err(ffi_err)?;
    let hub_url = hub_url_from(&parsed.hub_url);
    let dir = Path::new(data_dir);
    let now = now_millis();
    let vault = Vault::join(dir, &parsed.invite, name, platform, now).map_err(ffi_err)?;
    let device = vault.identity().public();
    drop(vault);
    std::fs::write(dir.join("hub_url.txt"), &hub_url).map_err(|e| ffi_err(e.to_string()))?;

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(30))
        .build()
        .map_err(|e| ffi_err(e.to_string()))?;
    let resp = client
        .post(format!("{hub_url}/api/v1/pair/request"))
        .json(&json!({
            "code": code,
            "device": device,
            "name": name,
            "platform": platform,
        }))
        .send()
        .await
        .map_err(|e| ffi_err(format!("pair request failed: {e}")))?;
    if !resp.status().is_success() {
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        return Err(ffi_err(format!(
            "pair request failed: HTTP {status} {text}"
        )));
    }

    let deadline = Instant::now() + Duration::from_secs(timeout_secs.max(5));
    loop {
        if Instant::now() > deadline {
            return Err(ffi_err("timed out waiting for Hub approval"));
        }
        let status_resp = client
            .get(format!(
                "{hub_url}/api/v1/pair/status/{}",
                parsed.invite.nonce
            ))
            .send()
            .await
            .map_err(|e| ffi_err(format!("pair status failed: {e}")))?;
        if !status_resp.status().is_success() {
            return Err(ffi_err(format!(
                "pair status failed: HTTP {}",
                status_resp.status()
            )));
        }
        let value: serde_json::Value = status_resp
            .json()
            .await
            .map_err(|e| ffi_err(format!("pair status decode: {e}")))?;
        match value.get("status").and_then(|s| s.as_str()) {
            Some("pending") => tokio::time::sleep(Duration::from_millis(300)).await,
            Some("approved") => {
                let bundle_value = value
                    .get("trust_bundle")
                    .cloned()
                    .ok_or_else(|| ffi_err("approved response is missing trust_bundle"))?;
                let bundle: TrustBundle = serde_json::from_value(bundle_value)
                    .map_err(|e| ffi_err(format!("trust bundle decode: {e}")))?;
                let mut vault = Vault::open(dir).map_err(ffi_err)?;
                vault.apply_trust_bundle(&bundle).map_err(ffi_err)?;
                let hub_device = vault
                    .inviter()
                    .map(|d| d.device_id.clone())
                    .unwrap_or_default();
                return Ok(HubPairingResult {
                    hub_url,
                    vault_id: vault.vault_id().to_string(),
                    device_id: vault.self_device_id().to_string(),
                    hub_device_id: hub_device,
                });
            }
            Some("denied") => return Err(ffi_err("the Hub denied this pairing request")),
            other => return Err(ffi_err(format!("unexpected pair status: {other:?}"))),
        }
    }
}

async fn recv_binary(socket: &mut Ws) -> Result<Option<Vec<u8>>, FfiError> {
    loop {
        match socket.next().await {
            // Empty binary frames can be injected as keepalives by proxies/edges;
            // they are never valid Noise or sync frames, so ignore them.
            Some(Ok(Message::Binary(bytes))) => {
                if bytes.is_empty() {
                    continue;
                }
                return Ok(Some(bytes.to_vec()));
            }
            Some(Ok(Message::Ping(_)))
            | Some(Ok(Message::Pong(_)))
            | Some(Ok(Message::Frame(_))) => continue,
            Some(Ok(Message::Close(_))) | None => return Ok(None),
            Some(Ok(Message::Text(_))) => return Err(ffi_err("unexpected text frame from Hub")),
            Some(Err(e)) => return Err(ffi_err(format!("websocket receive failed: {e}"))),
        }
    }
}

/// Read one Noise XX handshake message. X25519 XX with empty payloads has fixed
/// sizes (m1=32, m2=96, m3=64); some mobile network paths/proxies split a
/// WebSocket message, so accumulate binary frames until the expected size.
async fn recv_handshake_message(socket: &mut Ws, expected_len: usize) -> Result<Vec<u8>, FfiError> {
    let mut buffer = Vec::with_capacity(expected_len);
    while buffer.len() < expected_len {
        let Some(part) = recv_binary(socket).await? else {
            return Err(ffi_err(format!(
                "Hub closed during Noise handshake (received {} of {} bytes)",
                buffer.len(),
                expected_len
            )));
        };
        buffer.extend_from_slice(&part);
        if buffer.len() > expected_len {
            return Err(ffi_err(format!(
                "noise handshake frame too large ({} bytes, expected {})",
                buffer.len(),
                expected_len
            )));
        }
    }
    Ok(buffer)
}

async fn send_sync(
    socket: &mut Ws,
    channel: &mut SecureChannel,
    message: &SyncMessage,
) -> Result<(), FfiError> {
    let encoded = message.encode().map_err(ffi_err)?;
    for frame in sync_message_frames(&encoded) {
        let sealed = channel.seal(&frame).map_err(ffi_err)?;
        socket
            .send(Message::Binary(sealed.into()))
            .await
            .map_err(|e| ffi_err(format!("websocket send failed: {e}")))?;
    }
    Ok(())
}

async fn recv_sync(
    socket: &mut Ws,
    channel: &mut SecureChannel,
) -> Result<Option<SyncMessage>, FfiError> {
    let mut assembler = SyncMessageAssembler::new();
    loop {
        let Some(frame) = recv_binary(socket).await? else {
            return Ok(None);
        };
        let plain = channel.open(&frame).map_err(ffi_err)?;
        let Some(plain) = assembler.feed(plain).map_err(ffi_err)? else {
            continue;
        };
        let message = SyncMessage::decode(&plain).map_err(ffi_err)?;
        if let SyncMessage::Error { code, message } = &message {
            return Err(ffi_err(format!("Hub error {code}: {message}")));
        }
        return Ok(Some(message));
    }
}

fn debug_log(log_path: &Path, line: &str) {
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(log_path)
    {
        let _ = writeln!(file, "{line}");
    }
}

/// Open the Noise-sealed WebSocket channel: connect, XX handshake, pin the Hub
/// identity. Each failure is labelled with its stage so mobile logs are useful.
/// A compact stage log is appended to `<vault>/sync_debug.log` for device debugging.
async fn open_secure_channel(
    ws_url: &str,
    vault: &Vault,
    hub_public: &DevicePublic,
    log_path: &Path,
) -> Result<(Ws, SecureChannel), FfiError> {
    debug_log(log_path, &format!("--- attempt {ws_url}"));
    let (mut socket, _response) = match connect_async(ws_url).await {
        Ok(pair) => {
            debug_log(log_path, "ws connected");
            pair
        }
        Err(e) => {
            debug_log(log_path, &format!("ws connect failed: {e}"));
            return Err(ffi_err(format!("connect to Hub failed: {e}")));
        }
    };
    let mut handshake = match NoiseHandshake::initiator(vault.identity()) {
        Ok(h) => h,
        Err(e) => {
            debug_log(log_path, &format!("noise init failed: {e}"));
            return Err(ffi_err(format!("noise init failed: {e}")));
        }
    };
    let m1 = match handshake.write(&[]) {
        Ok(m) => m,
        Err(e) => {
            debug_log(log_path, &format!("noise m1 write failed: {e}"));
            return Err(ffi_err(format!("noise m1 write failed: {e}")));
        }
    };
    if m1.len() != 32 {
        return Err(ffi_err(format!("unexpected Noise m1 size {}", m1.len())));
    }
    debug_log(log_path, &format!("m1 -> {}", hex::encode(&m1)));
    socket
        .send(Message::Binary(m1.into()))
        .await
        .map_err(|e| ffi_err(format!("handshake m1 send failed: {e}")))?;
    let m2 = match recv_handshake_message(&mut socket, 96).await {
        Ok(m) => m,
        Err(e) => {
            debug_log(log_path, &format!("m2 receive failed: {e}"));
            return Err(e);
        }
    };
    debug_log(
        log_path,
        &format!("m2 <- {} {}", m2.len(), hex::encode(&m2)),
    );
    if let Err(e) = handshake.read(&m2) {
        debug_log(log_path, &format!("m2 rejected: {e}"));
        return Err(ffi_err(format!(
            "noise m2 rejected ({} bytes, prefix {}): {e}",
            m2.len(),
            hex::encode(&m2[..m2.len().min(12)])
        )));
    }
    debug_log(log_path, "m2 accepted");
    let m3 = match handshake.write(&[]) {
        Ok(m) => m,
        Err(e) => {
            debug_log(log_path, &format!("noise m3 write failed: {e}"));
            return Err(ffi_err(format!(
                "noise m3 write failed after m2 ({} bytes, prefix {}): {e}",
                m2.len(),
                hex::encode(&m2[..m2.len().min(12)])
            )));
        }
    };
    if m3.len() != 64 {
        return Err(ffi_err(format!("unexpected Noise m3 size {}", m3.len())));
    }
    debug_log(log_path, "m3 written");
    socket
        .send(Message::Binary(m3.into()))
        .await
        .map_err(|e| ffi_err(format!("handshake m3 send failed: {e}")))?;
    let (mut channel, remote_static) = match handshake.finish() {
        Ok(pair) => pair,
        Err(e) => {
            debug_log(log_path, &format!("noise finish failed: {e}"));
            return Err(ffi_err(format!("noise finish failed: {e}")));
        }
    };
    if hex::encode(&remote_static) != hub_public.noise_public {
        debug_log(log_path, "remote static key mismatch");
        return Err(ffi_err(
            "Hub Noise identity does not match the pairing invite",
        ));
    }
    debug_log(log_path, "handshake complete");
    Ok((socket, channel))
}

pub async fn sync(data_dir: &str) -> Result<HubSyncSummary, FfiError> {
    let _lock = crate::lock::VaultSyncLock::acquire(data_dir).await?;
    let dir = Path::new(data_dir);
    let hub_url = hub_url_from(
        &std::fs::read_to_string(dir.join("hub_url.txt"))
            .map_err(|e| ffi_err(format!("this vault is not paired with a Hub: {e}")))?,
    );
    let ws_url = if let Some(rest) = hub_url.strip_prefix("https://") {
        format!("wss://{rest}/ws/sync")
    } else if let Some(rest) = hub_url.strip_prefix("http://") {
        format!("ws://{rest}/ws/sync")
    } else {
        return Err(ffi_err("Hub URL must start with http:// or https://"));
    };

    let mut vault = Vault::open(dir).map_err(ffi_err)?;
    let hub_public: DevicePublic = vault
        .inviter()
        .cloned()
        .ok_or_else(|| ffi_err("this vault was not paired through a Hub"))?;

    let log_path = dir.join("sync_debug.log");
    // Retry once: a mobile edge/proxy can reset the first WebSocket during the
    // handshake. If both attempts fail, report the first error (most useful).
    let (mut socket, mut channel) =
        match open_secure_channel(&ws_url, &vault, &hub_public, &log_path).await {
            Ok(pair) => pair,
            Err(first) => {
                debug_log(
                    &log_path,
                    &format!("first attempt failed: {first:?}; retrying"),
                );
                match open_secure_channel(&ws_url, &vault, &hub_public, &log_path).await {
                    Ok(pair) => pair,
                    Err(second) => {
                        debug_log(&log_path, &format!("second attempt failed: {second:?}"));
                        return Err(first);
                    }
                }
            }
        };

    debug_log(
        &log_path,
        &format!(
            "hello start: local_vault={} expected_hub_device={} clock={:?}",
            vault.vault_id(),
            hub_public.device_id,
            vault.vector_clock()
        ),
    );
    if let Err(e) = send_sync(&mut socket, &mut channel, &SyncMessage::hello(&vault)).await {
        debug_log(&log_path, &format!("hello send failed: {e:?}"));
        return Err(e);
    }
    debug_log(&log_path, "hello sent; waiting for hub hello");
    let hub_hello = match recv_sync(&mut socket, &mut channel).await {
        Ok(Some(message)) => message,
        Ok(None) => {
            debug_log(&log_path, "hub closed before hello");
            return Err(ffi_err("Hub closed before hello"));
        }
        Err(e) => {
            debug_log(&log_path, &format!("hub hello receive failed: {e:?}"));
            return Err(e);
        }
    };
    debug_log(
        &log_path,
        &format!("hub hello received: {}", message_name(&hub_hello)),
    );
    let (_hub_device, hub_initial_clock) =
        match check_hello(&hub_hello, vault.vault_id(), Some(&hub_public.device_id)) {
            Ok(value) => {
                debug_log(&log_path, "hub hello validated");
                value
            }
            Err(e) => {
                debug_log(
                    &log_path,
                    &format!("hub hello rejected: {e:?}; debug={:?}", hub_hello),
                );
                return Err(ffi_err(e));
            }
        };

    let ops = vault.ops_missing(&hub_initial_clock);
    let ops_out = ops.len() as u32;
    debug_log(&log_path, &format!("ops missing from hub clock: {ops_out}"));
    if !ops.is_empty() {
        if let Err(e) = send_sync(&mut socket, &mut channel, &SyncMessage::Ops { ops }).await {
            debug_log(&log_path, &format!("ops send failed: {e:?}"));
            return Err(e);
        }
    }
    if let Err(e) = send_sync(
        &mut socket,
        &mut channel,
        &SyncMessage::OpsDone {
            clock: vault.vector_clock(),
        },
    )
    .await
    {
        debug_log(&log_path, &format!("ops_done send failed: {e:?}"));
        return Err(e);
    }
    debug_log(&log_path, "ops sent; waiting for hub ops");

    let hub_clock_after = loop {
        let message = match recv_sync(&mut socket, &mut channel).await {
            Ok(Some(message)) => message,
            Ok(None) => {
                debug_log(&log_path, "hub closed during ledger sync");
                return Err(ffi_err("Hub closed during ledger sync"));
            }
            Err(e) => {
                debug_log(&log_path, &format!("hub ops receive failed: {e:?}"));
                return Err(e);
            }
        };
        match message {
            SyncMessage::Ops { ops } => {
                debug_log(&log_path, &format!("hub ops received: {}", ops.len()));
                for op in ops {
                    if let Err(e) = vault.apply_remote(op) {
                        debug_log(&log_path, &format!("apply_remote failed: {e:?}"));
                        return Err(ffi_err(e));
                    }
                }
            }
            SyncMessage::OpsDone { clock } => {
                debug_log(&log_path, "hub ops_done received");
                break clock;
            }
            other => {
                return Err(ffi_err(format!(
                    "expected Hub ops/ops_done, got {}",
                    message_name(&other)
                )))
            }
        }
    };
    debug_log(&log_path, "ledger loop done");
    if vault.vector_clock() != hub_clock_after {
        debug_log(
            &log_path,
            &format!(
                "ledger did not converge: local={:?} hub={:?}",
                vault.vector_clock(),
                hub_clock_after
            ),
        );
        return Err(ffi_err("ledger did not converge with the Hub"));
    }
    debug_log(&log_path, "ledger converged; waiting hub wanted_blobs");

    let hub_wants = match recv_sync(&mut socket, &mut channel).await {
        Ok(Some(SyncMessage::WantedBlobs { files })) => {
            debug_log(&log_path, &format!("hub wanted_blobs: {}", files.len()));
            files
        }
        Ok(Some(other)) => {
            debug_log(
                &log_path,
                &format!(
                    "unexpected message waiting for wanted_blobs: {}",
                    message_name(&other)
                ),
            );
            return Err(ffi_err(format!(
                "expected Hub wanted_blobs, got {}",
                message_name(&other)
            )));
        }
        Ok(None) => {
            debug_log(&log_path, "hub closed before wanted_blobs");
            return Err(ffi_err("Hub closed before wanted_blobs"));
        }
        Err(e) => {
            debug_log(&log_path, &format!("wanted_blobs receive failed: {e:?}"));
            return Err(e);
        }
    };
    let mut blobs_to_hub = 0u32;
    for wanted in hub_wants {
        let manifest = match vault.manifest_for(&wanted.content_hash) {
            Ok(m)
                if m.hash().map_err(ffi_err)? == wanted.manifest_hash
                    && vault.has_blob(&wanted.content_hash) =>
            {
                Some(m)
            }
            _ => None,
        };
        let Some(manifest) = manifest else {
            debug_log(
                &log_path,
                &format!("blob unavailable for hub: {}", wanted.content_hash),
            );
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
            let data = vault.read_blob_chunk(&manifest, index).map_err(ffi_err)?;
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
        debug_log(
            &log_path,
            &format!("blob sent to hub: {}", manifest.content_hash),
        );
        blobs_to_hub += 1;
    }
    send_sync(&mut socket, &mut channel, &SyncMessage::PullDone).await?;
    debug_log(
        &log_path,
        &format!("hub pullDone sent; blobs_to_hub={blobs_to_hub}"),
    );

    let device_wants = vault.wanted_blobs();
    debug_log(
        &log_path,
        &format!("device wants {} blobs from hub", device_wants.len()),
    );
    send_sync(
        &mut socket,
        &mut channel,
        &SyncMessage::WantedBlobs {
            files: device_wants,
        },
    )
    .await?;
    let mut receiver = BlobReceiver::new();
    let mut blobs_from_hub = 0u32;
    let mut unavailable = 0u32;
    loop {
        let message = match recv_sync(&mut socket, &mut channel).await {
            Ok(Some(message)) => message,
            Ok(None) => {
                debug_log(&log_path, "hub closed while sending blobs");
                return Err(ffi_err("Hub closed while sending blobs"));
            }
            Err(e) => {
                debug_log(&log_path, &format!("hub blob receive failed: {e:?}"));
                return Err(e);
            }
        };
        match message {
            SyncMessage::Manifest { manifest } => {
                receiver
                    .on_manifest(&mut vault, manifest)
                    .map_err(ffi_err)?;
            }
            SyncMessage::Chunk {
                content_hash,
                index,
                data,
            } => {
                receiver
                    .on_chunk(&mut vault, &content_hash, index, &data)
                    .map_err(ffi_err)?;
            }
            SyncMessage::BlobDone { content_hash } => {
                debug_log(
                    &log_path,
                    &format!("blob received from hub: {content_hash}"),
                );
                receiver
                    .on_done(&mut vault, &content_hash)
                    .map_err(ffi_err)?;
                blobs_from_hub += 1;
            }
            SyncMessage::BlobUnavailable { content_hash } => {
                debug_log(&log_path, &format!("hub unavailable blob: {content_hash}"));
                receiver.on_unavailable(&content_hash);
                unavailable += 1;
            }
            SyncMessage::PullDone => {
                debug_log(&log_path, "hub pullDone received");
                break;
            }
            other => {
                debug_log(
                    &log_path,
                    &format!("unexpected hub blob message: {}", message_name(&other)),
                );
                return Err(ffi_err(format!(
                    "expected blob frames or pull_done, got {}",
                    message_name(&other)
                )));
            }
        }
    }
    let complete = match recv_sync(&mut socket, &mut channel).await {
        Ok(Some(message)) => message,
        Ok(None) => {
            debug_log(&log_path, "hub closed before sync_complete");
            return Err(ffi_err("Hub closed before sync_complete"));
        }
        Err(e) => {
            debug_log(&log_path, &format!("sync_complete receive failed: {e:?}"));
            return Err(e);
        }
    };
    if !matches!(complete, SyncMessage::SyncComplete) {
        debug_log(
            &log_path,
            &format!("expected sync_complete, got {}", message_name(&complete)),
        );
        return Err(ffi_err(format!(
            "expected sync_complete, got {}",
            message_name(&complete)
        )));
    }
    let _ = socket.close(None).await;
    debug_log(&log_path, "sync complete");

    let files = vault.list_files(false);
    let total = files.len() as u32;
    let local = files.iter().filter(|f| f.local_available).count() as u32;
    Ok(HubSyncSummary {
        ops_out,
        op_count: vault.op_count() as u32,
        files_total: total,
        files_local: local,
        files_remote_only: total - local,
        blobs_to_hub,
        blobs_from_hub,
        unavailable,
    })
}

struct StagedFile {
    path: PathBuf,
    file: FileView,
}

/// Adopt an existing standalone (local-only) vault into a Hub vault.
///
/// The Hub pairing code belongs to the Hub's vault, so a standalone vault has a
/// different vault id and cannot join in place. This safely migrates it:
/// 1. export every local file + metadata to a sibling snapshot directory;
/// 2. pair into a fresh staging directory (the original vault is untouched if
///    pairing fails, is denied, or times out);
/// 3. import the staged files into the new Hub vault, preserving display name,
///    manual category, tags, star, trash and per-file sync preference;
/// 4. swap the staged vault into place and remove the old standalone vault.
pub async fn adopt(
    data_dir: &str,
    code: &str,
    name: &str,
    platform: &str,
    timeout_secs: u64,
) -> Result<HubPairingResult, FfiError> {
    let dir = PathBuf::from(data_dir);
    if !dir.join("vault.json").is_file() {
        return Err(ffi_err(
            "no local vault to adopt; pair a fresh device instead",
        ));
    }
    if dir.join("hub_url.txt").is_file() {
        return Err(ffi_err("this vault is already paired with a Hub"));
    }

    let suffix = format!("{}-{}", now_millis(), std::process::id());
    let snapshot = PathBuf::from(format!("{}-adopt-snapshot-{suffix}", dir.display()));
    let staging = PathBuf::from(format!("{}-adopt-new-{suffix}", dir.display()));
    let backup = PathBuf::from(format!("{}-adopt-old-{suffix}", dir.display()));
    let _ = fs::remove_dir_all(&snapshot);
    let _ = fs::remove_dir_all(&staging);

    let staged = match stage_local_files(&dir, &snapshot) {
        Ok(list) => list,
        Err(error) => {
            let _ = fs::remove_dir_all(&snapshot);
            return Err(error);
        }
    };

    let pair_result = pair(
        staging.to_string_lossy().as_ref(),
        code,
        name,
        platform,
        timeout_secs,
    )
    .await;
    let result = match pair_result {
        Ok(result) => result,
        Err(error) => {
            let _ = fs::remove_dir_all(&staging);
            let _ = fs::remove_dir_all(&snapshot);
            return Err(error);
        }
    };

    if let Err(error) = restore_staged_files(&staging, &staged) {
        let _ = fs::remove_dir_all(&staging);
        let _ = fs::remove_dir_all(&snapshot);
        return Err(error);
    }

    if let Err(error) = fs::rename(&dir, &backup) {
        let _ = fs::remove_dir_all(&staging);
        let _ = fs::remove_dir_all(&snapshot);
        return Err(ffi_err(format!("could not move old vault aside: {error}")));
    }
    if let Err(error) = fs::rename(&staging, &dir) {
        let _ = fs::rename(&backup, &dir);
        let _ = fs::remove_dir_all(&staging);
        let _ = fs::remove_dir_all(&snapshot);
        return Err(ffi_err(format!("could not install adopted vault: {error}")));
    }
    let _ = fs::remove_dir_all(&backup);
    let _ = fs::remove_dir_all(&snapshot);
    Ok(result)
}

fn stage_local_files(dir: &Path, snapshot: &Path) -> Result<Vec<StagedFile>, FfiError> {
    fs::create_dir_all(snapshot).map_err(|e| ffi_err(e.to_string()))?;
    let vault = Vault::open(dir).map_err(ffi_err)?;
    let mut staged = Vec::new();
    for (index, file) in vault.list_files(true).into_iter().enumerate() {
        if !file.local_available {
            continue;
        }
        let path = snapshot.join(format!("{index}.bin"));
        vault
            .export_file(&file.content_hash, &path)
            .map_err(|e| ffi_err(format!("exporting {} for adoption: {e}", file.name)))?;
        staged.push(StagedFile { path, file });
    }
    Ok(staged)
}

fn restore_staged_files(staging: &Path, staged: &[StagedFile]) -> Result<(), FfiError> {
    let mut vault = Vault::open(staging).map_err(ffi_err)?;
    for item in staged {
        let old = &item.file;
        let platform = if old.origin_platform.is_empty() {
            "unknown"
        } else {
            old.origin_platform.as_str()
        };
        let signals = IngestSignals {
            mime: Some(old.mime.clone()),
            width: None,
            height: None,
            has_camera_exif: None,
            duration_ms: None,
            captured_at: old.captured_at,
        };
        let imported = vault
            .import_file_as(&item.path, &old.name, platform, Some(signals))
            .map_err(|e| ffi_err(format!("re-importing {}: {e}", old.name)))?;
        let hash = imported.content_hash.clone();
        if let Some(category) = old.manual_category {
            vault
                .set_manual_category(&hash, category)
                .map_err(ffi_err)?;
        }
        for tag in &old.tags {
            if let Err(error) = vault.set_tag(&hash, tag, true) {
                // Tags created by an older classification ruleset may no longer
                // validate; skip them rather than blocking the whole migration.
                let _ = error;
            }
        }
        if old.starred {
            vault.set_starred(&hash, true).map_err(ffi_err)?;
        }
        if old.trashed {
            vault.set_trashed(&hash, true).map_err(ffi_err)?;
        }
        match old.preference {
            FilePreference::Pin => {
                vault.pin_file(&hash).map_err(ffi_err)?;
            }
            FilePreference::NeverAuto => {
                vault.set_never_auto(&hash).map_err(ffi_err)?;
            }
            FilePreference::Default => {}
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use trove_core::hlc::now_millis;

    #[test]
    fn restore_staged_files_preserves_metadata() {
        let dir = tempfile::tempdir().unwrap();
        let old_dir = dir.path().join("old");
        let new_dir = dir.path().join("new");
        let snapshot = dir.path().join("snapshot");
        {
            let mut old = Vault::create(&old_dir, "Local", "My Mac", "macos").unwrap();
            let file = old
                .import_bytes(
                    "photo.png",
                    b"fake-png",
                    "macos",
                    Some(IngestSignals {
                        mime: Some("image/png".into()),
                        width: Some(100),
                        height: Some(80),
                        has_camera_exif: None,
                        duration_ms: None,
                        captured_at: None,
                    }),
                )
                .unwrap();
            old.set_manual_category(&file.content_hash, trove_core::Category::Documents)
                .unwrap();
            old.set_tag(&file.content_hash, "keep", true).unwrap();
            old.set_starred(&file.content_hash, true).unwrap();
            old.pin_file(&file.content_hash).unwrap();
        }
        let staged = stage_local_files(&old_dir, &snapshot).unwrap();
        let _new = Vault::create(&new_dir, "Hub", "My Mac", "macos").unwrap();
        restore_staged_files(&new_dir, &staged).unwrap();
        let new = Vault::open(&new_dir).unwrap();
        let files = new.list_files(false);
        assert_eq!(files.len(), 1);
        let f = &files[0];
        assert_eq!(f.name, "photo.png");
        assert_eq!(f.manual_category, Some(trove_core::Category::Documents));
        assert!(f.tags.contains(&"keep".to_string()));
        assert!(f.starred);
        assert_eq!(f.preference, FilePreference::Pin);
        assert!(f.local_available);
    }

    #[tokio::test]
    async fn adoption_failure_keeps_standalone_vault_intact() {
        let dir = tempfile::tempdir().unwrap();
        let vault_dir = dir.path().join("local");
        let vault_dir_s = vault_dir.to_string_lossy().to_string();
        {
            let mut vault = Vault::create(&vault_dir, "Local", "My Mac", "macos").unwrap();
            let file = vault
                .import_bytes(
                    "notes.txt",
                    b"keep me safe",
                    "macos",
                    Some(IngestSignals {
                        mime: Some("text/plain".into()),
                        width: None,
                        height: None,
                        has_camera_exif: None,
                        duration_ms: None,
                        captured_at: None,
                    }),
                )
                .unwrap();
            vault.set_tag(&file.content_hash, "keep", true).unwrap();
        }
        let result = adopt(
            &vault_dir_s,
            "not-a-valid-pairing-code",
            "My Mac",
            "macos",
            5,
        )
        .await;
        assert!(result.is_err(), "invalid code must fail");
        let vault = Vault::open(&vault_dir).unwrap();
        let files = vault.list_files(false);
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].name, "notes.txt");
        assert!(files[0].local_available);
        assert!(files[0].tags.contains(&"keep".to_string()));
        assert_eq!(vault.vault_name(), "Local");
        // No sibling snapshot/staging directories should be left behind.
        let entries: Vec<String> = fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
            .collect();
        assert_eq!(entries, vec!["local".to_string()]);
    }
}
