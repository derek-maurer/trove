//! Direct peer-to-peer sync over plain TCP on a local network.
//!
//! Transport: 4-byte big-endian length-prefixed frames on TCP. Handshake frames
//! carry Noise XX messages (m1=32, m2=96, m3=64 for empty payloads); after the
//! handshake every frame is a Noise-sealed transport message carrying
//! (possibly fragmented) `SyncMessage` CBOR. The initiator pins the expected
//! peer's Noise static key from the vault's trusted-device roster; the
//! responder resolves the authenticated static key to a trusted, non-revoked
//! device id. Both then run the same ledger + selective-blob exchange as the
//! Hub session, with the responder in the Hub's role.

use crate::{ffi_err, FfiError, LanAnnouncement, PeerSyncSummary};
use std::net::{Ipv4Addr, SocketAddr};
use std::path::Path;
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use trove_core::hlc::now_millis;
use trove_core::sync::{check_hello, message_name, sync_message_frames, SyncMessageAssembler};
use trove_core::{BlobReceiver, NoiseHandshake, SecureChannel, SyncMessage, Vault, WantedBlob};

const MAX_FRAME_BYTES: usize = 1024 * 1024;
/// UDP multicast group and default port for LAN new-file announcements.
pub const LAN_ANNOUNCE_GROUP: Ipv4Addr = Ipv4Addr::new(239, 255, 77, 77);
pub const LAN_ANNOUNCE_PORT: u16 = 47821;

fn announce_signing_bytes(vault: &str, device: &str, at: u64, files: &[String]) -> Vec<u8> {
    format!(
        "trove-lan-announce-v1\n{vault}\n{device}\n{at}\n{}",
        files.join(",")
    )
    .into_bytes()
}

#[derive(Default)]
struct Stats {
    ops_out: u32,
    ops_in: u32,
    blobs_sent: u32,
    blobs_received: u32,
    unavailable: u32,
}

struct PeerConn {
    stream: TcpStream,
    channel: SecureChannel,
    assembler: SyncMessageAssembler,
}

impl PeerConn {
    fn new(stream: TcpStream, channel: SecureChannel) -> Self {
        Self {
            stream,
            channel,
            assembler: SyncMessageAssembler::new(),
        }
    }

    async fn send(&mut self, message: &SyncMessage) -> Result<(), FfiError> {
        let encoded = message.encode().map_err(ffi_err)?;
        for frame in sync_message_frames(&encoded) {
            let sealed = self.channel.seal(&frame).map_err(ffi_err)?;
            write_frame(&mut self.stream, &sealed).await?;
        }
        Ok(())
    }

    async fn recv(&mut self) -> Result<Option<SyncMessage>, FfiError> {
        loop {
            let Some(frame) = read_frame(&mut self.stream).await? else {
                return Ok(None);
            };
            let plain = self.channel.open(&frame).map_err(ffi_err)?;
            let Some(full) = self.assembler.feed(plain).map_err(ffi_err)? else {
                continue;
            };
            let message = SyncMessage::decode(&full).map_err(ffi_err)?;
            if let SyncMessage::Error { code, message } = &message {
                return Err(ffi_err(format!("peer error {code}: {message}")));
            }
            return Ok(Some(message));
        }
    }

    async fn recv_required(&mut self, context: &str) -> Result<SyncMessage, FfiError> {
        self.recv()
            .await?
            .ok_or_else(|| ffi_err(format!("LAN peer closed {context}")))
    }
}

async fn write_frame(stream: &mut TcpStream, payload: &[u8]) -> Result<(), FfiError> {
    let len = u32::try_from(payload.len()).map_err(|_| ffi_err("LAN frame too large"))?;
    stream
        .write_all(&len.to_be_bytes())
        .await
        .map_err(|e| ffi_err(format!("LAN write failed: {e}")))?;
    stream
        .write_all(payload)
        .await
        .map_err(|e| ffi_err(format!("LAN write failed: {e}")))?;
    stream
        .flush()
        .await
        .map_err(|e| ffi_err(format!("LAN flush failed: {e}")))?;
    Ok(())
}

async fn read_frame(stream: &mut TcpStream) -> Result<Option<Vec<u8>>, FfiError> {
    let mut len_buf = [0u8; 4];
    match stream.read_exact(&mut len_buf).await {
        Ok(_) => {}
        Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(e) => return Err(ffi_err(format!("LAN read failed: {e}"))),
    }
    let len = u32::from_be_bytes(len_buf) as usize;
    if len == 0 || len > MAX_FRAME_BYTES {
        return Err(ffi_err(format!("invalid LAN frame length {len}")));
    }
    let mut payload = vec![0u8; len];
    stream
        .read_exact(&mut payload)
        .await
        .map_err(|e| ffi_err(format!("LAN read failed: {e}")))?;
    Ok(Some(payload))
}

async fn handshake_initiator(
    stream: &mut TcpStream,
    vault: &Vault,
    expected_noise_hex: &str,
) -> Result<SecureChannel, FfiError> {
    let mut handshake = NoiseHandshake::initiator(vault.identity()).map_err(ffi_err)?;
    let m1 = handshake.write(&[]).map_err(ffi_err)?;
    if m1.len() != 32 {
        return Err(ffi_err(format!("unexpected Noise m1 size {}", m1.len())));
    }
    write_frame(stream, &m1).await?;
    let m2 = read_frame(stream)
        .await?
        .ok_or_else(|| ffi_err("LAN peer closed during Noise handshake (m2)"))?;
    if m2.len() != 96 {
        return Err(ffi_err(format!(
            "noise m2 rejected ({} bytes, expected 96)",
            m2.len()
        )));
    }
    handshake
        .read(&m2)
        .map_err(|e| ffi_err(format!("noise m2 rejected: {e}")))?;
    let m3 = handshake.write(&[]).map_err(ffi_err)?;
    if m3.len() != 64 {
        return Err(ffi_err(format!("unexpected Noise m3 size {}", m3.len())));
    }
    write_frame(stream, &m3).await?;
    let (channel, remote_static) = handshake.finish().map_err(ffi_err)?;
    if !hex::encode(&remote_static).eq_ignore_ascii_case(expected_noise_hex) {
        return Err(ffi_err(
            "LAN peer Noise identity does not match the paired device",
        ));
    }
    Ok(channel)
}

async fn handshake_responder(
    stream: &mut TcpStream,
    vault: &Vault,
) -> Result<(SecureChannel, String), FfiError> {
    let mut handshake = NoiseHandshake::responder(vault.identity()).map_err(ffi_err)?;
    let m1 = read_frame(stream)
        .await?
        .ok_or_else(|| ffi_err("LAN peer closed during Noise handshake (m1)"))?;
    if m1.len() != 32 {
        return Err(ffi_err(format!(
            "noise m1 rejected ({} bytes, expected 32)",
            m1.len()
        )));
    }
    handshake.read(&m1).map_err(ffi_err)?;
    let m2 = handshake.write(&[]).map_err(ffi_err)?;
    write_frame(stream, &m2).await?;
    let m3 = read_frame(stream)
        .await?
        .ok_or_else(|| ffi_err("LAN peer closed during Noise handshake (m3)"))?;
    if m3.len() != 64 {
        return Err(ffi_err(format!(
            "noise m3 rejected ({} bytes, expected 64)",
            m3.len()
        )));
    }
    handshake.read(&m3).map_err(ffi_err)?;
    if !handshake.is_finished() {
        return Err(ffi_err("noise handshake did not finish"));
    }
    let (channel, remote_static) = handshake.finish().map_err(ffi_err)?;
    let remote_hex = hex::encode(&remote_static);
    let peer_device_id = vault
        .device_id_for_noise_key(&remote_hex)
        .ok_or_else(|| ffi_err("LAN peer is not a trusted device in this vault"))?;
    Ok((channel, peer_device_id))
}

async fn serve_wanted(
    conn: &mut PeerConn,
    vault: &Vault,
    wanted: WantedBlob,
) -> Result<bool, FfiError> {
    let manifest = match vault.manifest_for(&wanted.content_hash) {
        Ok(manifest)
            if manifest.hash().map_err(ffi_err)? == wanted.manifest_hash
                && vault.has_blob(&wanted.content_hash) =>
        {
            Some(manifest)
        }
        _ => None,
    };
    let Some(manifest) = manifest else {
        conn.send(&SyncMessage::BlobUnavailable {
            content_hash: wanted.content_hash,
        })
        .await?;
        return Ok(false);
    };
    conn.send(&SyncMessage::Manifest {
        manifest: manifest.clone(),
    })
    .await?;
    for index in 0..manifest.chunks.len() as u32 {
        let data = vault.read_blob_chunk(&manifest, index).map_err(ffi_err)?;
        conn.send(&SyncMessage::Chunk {
            content_hash: manifest.content_hash.clone(),
            index,
            data,
        })
        .await?;
    }
    conn.send(&SyncMessage::BlobDone {
        content_hash: manifest.content_hash.clone(),
    })
    .await?;
    Ok(true)
}

/// Serve one incoming LAN peer connection: Noise XX handshake, pin the peer's
/// Noise key against the vault's trusted roster, then run the peer sync session
/// (responder plays the Hub-side role).
async fn accept_and_serve(
    listener: TcpListener,
    data_dir: &str,
) -> Result<PeerSyncSummary, FfiError> {
    let (mut stream, _addr) = listener
        .accept()
        .await
        .map_err(|e| ffi_err(format!("LAN accept failed: {e}")))?;
    let _ = stream.set_nodelay(true);
    let _lock = crate::lock::VaultSyncLock::acquire(data_dir).await?;
    let mut vault = Vault::open(Path::new(data_dir)).map_err(ffi_err)?;
    let (channel, peer_device_id) = handshake_responder(&mut stream, &vault).await?;
    let mut conn = PeerConn::new(stream, channel);
    let mut stats = Stats::default();

    // 1) Hello exchange.
    let hello = conn.recv_required("before hello").await?;
    let (_peer, peer_clock) =
        check_hello(&hello, vault.vault_id(), Some(&peer_device_id)).map_err(ffi_err)?;
    conn.send(&SyncMessage::hello(&vault)).await?;

    // 2) Initiator -> responder ledger, then responder -> initiator ledger.
    loop {
        let message = conn.recv_required("during ledger sync").await?;
        match message {
            SyncMessage::Ops { ops } => {
                stats.ops_in += ops.len() as u32;
                for op in ops {
                    vault.apply_remote(op).map_err(ffi_err)?;
                }
            }
            SyncMessage::OpsDone { .. } => break,
            other => {
                return Err(ffi_err(format!(
                    "expected ops/ops_done, got {}",
                    message_name(&other)
                )))
            }
        }
    }
    let ops = vault.ops_missing(&peer_clock);
    stats.ops_out += ops.len() as u32;
    if !ops.is_empty() {
        conn.send(&SyncMessage::Ops { ops }).await?;
    }
    conn.send(&SyncMessage::OpsDone {
        clock: vault.vector_clock(),
    })
    .await?;

    // 3) Responder pulls wanted blobs from the initiator.
    conn.send(&SyncMessage::WantedBlobs {
        files: vault.wanted_blobs(),
    })
    .await?;
    let mut receiver = BlobReceiver::new();
    loop {
        let message = conn.recv_required("while sending blobs").await?;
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
                receiver
                    .on_done(&mut vault, &content_hash)
                    .map_err(ffi_err)?;
                stats.blobs_received += 1;
            }
            SyncMessage::BlobUnavailable { content_hash } => {
                receiver.on_unavailable(&content_hash);
                stats.unavailable += 1;
            }
            SyncMessage::PullDone => break,
            other => {
                return Err(ffi_err(format!(
                    "expected blob frames or pull_done, got {}",
                    message_name(&other)
                )))
            }
        }
    }

    // 4) Initiator pulls wanted blobs from the responder.
    let wanted = conn.recv_required("before wanted_blobs").await?;
    let device_wants = match wanted {
        SyncMessage::WantedBlobs { files } => files,
        other => {
            return Err(ffi_err(format!(
                "expected wanted_blobs, got {}",
                message_name(&other)
            )))
        }
    };
    for wanted in device_wants {
        if serve_wanted(&mut conn, &vault, wanted).await? {
            stats.blobs_sent += 1;
        } else {
            stats.unavailable += 1;
        }
    }
    conn.send(&SyncMessage::PullDone).await?;
    conn.send(&SyncMessage::SyncComplete).await?;
    Ok(make_summary(&vault, &peer_device_id, stats))
}

async fn run_initiator(
    conn: &mut PeerConn,
    vault: &mut Vault,
    expected_peer_id: &str,
    stats: &mut Stats,
) -> Result<(), FfiError> {
    // 1) Hello exchange.
    conn.send(&SyncMessage::hello(vault)).await?;
    let hello = conn.recv_required("before hello").await?;
    let (_peer, peer_clock) =
        check_hello(&hello, vault.vault_id(), Some(expected_peer_id)).map_err(ffi_err)?;

    // 2) Ledger both ways.
    let ops = vault.ops_missing(&peer_clock);
    stats.ops_out += ops.len() as u32;
    if !ops.is_empty() {
        conn.send(&SyncMessage::Ops { ops }).await?;
    }
    conn.send(&SyncMessage::OpsDone {
        clock: vault.vector_clock(),
    })
    .await?;
    let peer_clock_after = loop {
        let message = conn.recv_required("during ledger sync").await?;
        match message {
            SyncMessage::Ops { ops } => {
                stats.ops_in += ops.len() as u32;
                for op in ops {
                    vault.apply_remote(op).map_err(ffi_err)?;
                }
            }
            SyncMessage::OpsDone { clock } => break clock,
            other => {
                return Err(ffi_err(format!(
                    "expected ops/ops_done, got {}",
                    message_name(&other)
                )))
            }
        }
    };
    if vault.vector_clock() != peer_clock_after {
        return Err(ffi_err("ledger did not converge with LAN peer"));
    }

    // 3) Responder pulls wanted blobs from us.
    let wanted = conn.recv_required("before wanted_blobs").await?;
    let peer_wants = match wanted {
        SyncMessage::WantedBlobs { files } => files,
        other => {
            return Err(ffi_err(format!(
                "expected wanted_blobs, got {}",
                message_name(&other)
            )))
        }
    };
    for wanted in peer_wants {
        if serve_wanted(conn, vault, wanted).await? {
            stats.blobs_sent += 1;
        } else {
            stats.unavailable += 1;
        }
    }
    conn.send(&SyncMessage::PullDone).await?;

    // 4) We pull wanted blobs from the responder.
    conn.send(&SyncMessage::WantedBlobs {
        files: vault.wanted_blobs(),
    })
    .await?;
    let mut receiver = BlobReceiver::new();
    loop {
        let message = conn.recv_required("while sending blobs").await?;
        match message {
            SyncMessage::Manifest { manifest } => {
                receiver.on_manifest(vault, manifest).map_err(ffi_err)?;
            }
            SyncMessage::Chunk {
                content_hash,
                index,
                data,
            } => {
                receiver
                    .on_chunk(vault, &content_hash, index, &data)
                    .map_err(ffi_err)?;
            }
            SyncMessage::BlobDone { content_hash } => {
                receiver.on_done(vault, &content_hash).map_err(ffi_err)?;
                stats.blobs_received += 1;
            }
            SyncMessage::BlobUnavailable { content_hash } => {
                receiver.on_unavailable(&content_hash);
                stats.unavailable += 1;
            }
            SyncMessage::PullDone => break,
            other => {
                return Err(ffi_err(format!(
                    "expected blob frames or pull_done, got {}",
                    message_name(&other)
                )))
            }
        }
    }
    let complete = conn.recv_required("before sync_complete").await?;
    if !matches!(complete, SyncMessage::SyncComplete) {
        return Err(ffi_err(format!(
            "expected sync_complete, got {}",
            message_name(&complete)
        )));
    }
    Ok(())
}

fn make_summary(vault: &Vault, peer_device_id: &str, stats: Stats) -> PeerSyncSummary {
    let files = vault.list_files(false);
    let files_total = files.len() as u32;
    let files_local = files.iter().filter(|f| f.local_available).count() as u32;
    let peer_name = vault
        .devices()
        .into_iter()
        .find(|d| d.device_id == peer_device_id)
        .map(|d| d.name)
        .unwrap_or_default();
    PeerSyncSummary {
        peer_device_id: peer_device_id.to_string(),
        peer_name,
        ops_out: stats.ops_out,
        ops_in: stats.ops_in,
        op_count: vault.op_count() as u32,
        files_total,
        files_local,
        files_remote_only: files_total.saturating_sub(files_local),
        blobs_sent: stats.blobs_sent,
        blobs_received: stats.blobs_received,
        unavailable: stats.unavailable,
    }
}

/// Connect to a paired device's LAN listener (`ip:port`) and sync both ways
/// over Noise-sealed TCP. `expected_device_id` pins the peer's Noise key from
/// this vault's trusted-device roster.
pub async fn sync_with_peer(
    data_dir: &str,
    address: &str,
    expected_device_id: &str,
    timeout_secs: u64,
) -> Result<PeerSyncSummary, FfiError> {
    let timeout = Duration::from_secs(timeout_secs.max(5));
    tokio::time::timeout(timeout, async move {
        let _lock = crate::lock::VaultSyncLock::acquire(data_dir).await?;
        let mut vault = Vault::open(Path::new(data_dir)).map_err(ffi_err)?;
        let noise_public = vault
            .device_noise_public(expected_device_id)
            .ok_or_else(|| ffi_err("peer device is not trusted in this vault"))?;
        let mut stream = TcpStream::connect(address)
            .await
            .map_err(|e| ffi_err(format!("connect to LAN peer {address} failed: {e}")))?;
        let _ = stream.set_nodelay(true);
        let channel = handshake_initiator(&mut stream, &vault, &noise_public).await?;
        let mut conn = PeerConn::new(stream, channel);
        let mut stats = Stats::default();
        run_initiator(&mut conn, &mut vault, expected_device_id, &mut stats).await?;
        Ok(make_summary(&vault, expected_device_id, stats))
    })
    .await
    .map_err(|_| ffi_err("LAN sync timed out"))?
}

/// Bind a TCP listener on `bind_address` (e.g. `0.0.0.0:47820`) and serve one
/// paired LAN peer connection, then return.
pub async fn serve_peer(
    data_dir: &str,
    bind_address: &str,
    timeout_secs: u64,
) -> Result<PeerSyncSummary, FfiError> {
    let timeout = Duration::from_secs(timeout_secs.max(5));
    tokio::time::timeout(timeout, async move {
        let listener = TcpListener::bind(bind_address)
            .await
            .map_err(|e| ffi_err(format!("bind {bind_address} failed: {e}")))?;
        accept_and_serve(listener, data_dir).await
    })
    .await
    .map_err(|_| ffi_err("LAN sync timed out"))?
}

/// Parse a `host:port` peer address (used by tests / callers that want early
/// validation).
pub fn validate_peer_address(address: &str) -> Result<SocketAddr, FfiError> {
    address
        .parse::<SocketAddr>()
        .map_err(|e| ffi_err(format!("invalid peer address {address}: {e}")))
}

/// Broadcast a signed `files.added` announcement to paired devices listening on
/// the local network. The datagram carries only ids, timestamp, content hashes
/// and an Ed25519 signature — receivers verify the sender against their trusted
/// device roster, then sync through Noise (Hub or LAN) to fetch the real file.
pub async fn announce_files(data_dir: &str, files: &[String], port: u16) -> Result<(), FfiError> {
    if files.is_empty() {
        return Ok(());
    }
    let vault = Vault::open(Path::new(data_dir)).map_err(ffi_err)?;
    let vault_id = vault.vault_id().to_string();
    let device_id = vault.self_device_id().to_string();
    let device_name = vault.self_device_name().to_string();
    let at = now_millis();
    let signature = vault
        .identity()
        .sign(&announce_signing_bytes(&vault_id, &device_id, at, files))
        .map_err(ffi_err)?;
    let payload = serde_json::json!({
        "trove": 1,
        "event": "files.added",
        "vault": vault_id,
        "device": device_id,
        "device_name": device_name,
        "files": files,
        "at": at,
        "sig": signature,
    })
    .to_string();
    let socket = tokio::net::UdpSocket::bind("0.0.0.0:0")
        .await
        .map_err(|e| ffi_err(format!("LAN announce socket failed: {e}")))?;
    let _ = socket.set_broadcast(true);
    let _ = socket.set_multicast_loop_v4(true);
    let port = if port == 0 { LAN_ANNOUNCE_PORT } else { port };
    let bytes = payload.as_bytes();
    // Broadcast + multicast for other hosts, unicast loopback for same-host apps.
    let targets = [
        SocketAddr::from((Ipv4Addr::new(255, 255, 255, 255), port)),
        SocketAddr::from((LAN_ANNOUNCE_GROUP, port)),
        SocketAddr::from((Ipv4Addr::new(127, 0, 0, 1), port)),
    ];
    let mut sent = false;
    let mut last_error = None;
    for target in targets {
        match socket.send_to(bytes, target).await {
            Ok(_) => sent = true,
            Err(error) => last_error = Some(error),
        }
    }
    if !sent {
        return Err(ffi_err(format!(
            "LAN announce failed: {}",
            last_error
                .map(|e| e.to_string())
                .unwrap_or_else(|| "no target reachable".into())
        )));
    }
    Ok(())
}

/// Listen for signed LAN announcements for up to `timeout_secs`. Invalid,
/// foreign-vault, self or untrusted announcements are ignored; returns `None`
/// if the timeout elapses first.
pub async fn watch_announcements(
    data_dir: &str,
    port: u16,
    timeout_secs: u64,
) -> Result<Option<LanAnnouncement>, FfiError> {
    let port = if port == 0 { LAN_ANNOUNCE_PORT } else { port };
    let socket = tokio::net::UdpSocket::bind(("0.0.0.0", port))
        .await
        .map_err(|e| ffi_err(format!("LAN watch bind 0.0.0.0:{port} failed: {e}")))?;
    let _ = socket.join_multicast_v4(LAN_ANNOUNCE_GROUP, Ipv4Addr::UNSPECIFIED);
    let deadline = Instant::now() + Duration::from_secs(timeout_secs.max(1));
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let now = Instant::now();
        if now >= deadline {
            return Ok(None);
        }
        let remaining = deadline - now;
        let (len, _source) = match tokio::time::timeout(remaining, socket.recv_from(&mut buf)).await
        {
            Ok(Ok(value)) => value,
            Ok(Err(_)) => continue,
            Err(_) => return Ok(None),
        };
        let Ok(value) = serde_json::from_slice::<serde_json::Value>(&buf[..len]) else {
            continue;
        };
        if value.get("trove").and_then(|v| v.as_u64()) != Some(1)
            || value.get("event").and_then(|v| v.as_str()) != Some("files.added")
        {
            continue;
        }
        let Some(vault_id) = value.get("vault").and_then(|v| v.as_str()) else {
            continue;
        };
        let Some(device_id) = value.get("device").and_then(|v| v.as_str()) else {
            continue;
        };
        let Some(at) = value.get("at").and_then(|v| v.as_u64()) else {
            continue;
        };
        let Some(signature) = value.get("sig").and_then(|v| v.as_str()) else {
            continue;
        };
        let files: Vec<String> = value
            .get("files")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|v| v.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        if files.is_empty() {
            continue;
        }
        let vault = Vault::open(Path::new(data_dir)).map_err(ffi_err)?;
        if vault.vault_id() != vault_id || vault.self_device_id() == device_id {
            continue;
        }
        let Some(signing_public) = vault.device_signing_public(device_id) else {
            continue;
        };
        if trove_core::identity::verify_signature(
            &signing_public,
            &announce_signing_bytes(vault_id, device_id, at, &files),
            signature,
        )
        .is_err()
        {
            continue;
        }
        let device_name = value
            .get("device_name")
            .and_then(|v| v.as_str())
            .unwrap_or("Paired device")
            .to_string();
        return Ok(Some(LanAnnouncement {
            vault_id: vault_id.to_string(),
            device_id: device_id.to_string(),
            device_name,
            files,
            at,
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use trove_core::hlc::now_millis;
    use trove_core::IngestSignals;

    fn screenshot_signals() -> Option<IngestSignals> {
        Some(IngestSignals {
            mime: Some("image/png".into()),
            width: Some(1179),
            height: Some(2556),
            has_camera_exif: Some(false),
            duration_ms: None,
            captured_at: None,
        })
    }

    #[tokio::test]
    async fn paired_peers_sync_ledgers_and_blobs_over_lan_tcp() {
        let dir = tempfile::tempdir().unwrap();
        let now = now_millis();
        let a_dir = dir.path().join("a");
        let b_dir = dir.path().join("b");

        let mut a = Vault::create(&a_dir, "LAN Test", "LAN Mac", "macos").unwrap();
        let invite = a.create_invite(now, 120_000).unwrap();
        let mut b = Vault::join(&b_dir, &invite, "LAN Phone", "ios", now).unwrap();
        a.pair_device(
            &invite.nonce,
            b.identity().public(),
            "LAN Phone",
            "ios",
            now,
        )
        .unwrap();
        let bundle = a.trust_bundle(now + 1).unwrap();
        b.apply_trust_bundle(&bundle).unwrap();

        a.import_bytes(
            "Screenshot 2026-12-31 at 10.00.00.png",
            b"lan-from-a",
            "macos",
            screenshot_signals(),
        )
        .unwrap();
        b.import_bytes(
            "Screenshot 2026-12-31 at 10.00.01.png",
            b"lan-from-b",
            "ios",
            screenshot_signals(),
        )
        .unwrap();

        let a_id = a.self_device_id().to_string();
        let b_id = b.self_device_id().to_string();
        let b_noise_public = b.identity().public().noise_public;
        assert_eq!(
            a.device_noise_public(&b_id).as_deref(),
            Some(b_noise_public.as_str())
        );
        drop(a);
        drop(b);

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap().to_string();
        let a_dir_s = a_dir.to_string_lossy().to_string();
        let server = tokio::spawn(async move { accept_and_serve(listener, &a_dir_s).await });

        let b_dir_s = b_dir.to_string_lossy().to_string();
        let client_summary = sync_with_peer(&b_dir_s, &addr, &a_id, 20)
            .await
            .expect("LAN client sync should succeed");
        let server_summary = server
            .await
            .unwrap()
            .expect("LAN server sync should succeed");

        assert_eq!(client_summary.peer_device_id, a_id);
        assert_eq!(server_summary.peer_device_id, b_id);
        assert_eq!(client_summary.blobs_received, 1);
        assert_eq!(client_summary.blobs_sent, 1);
        assert_eq!(server_summary.blobs_received, 1);
        assert_eq!(server_summary.blobs_sent, 1);

        let a = Vault::open(&a_dir).unwrap();
        let b = Vault::open(&b_dir).unwrap();
        assert_eq!(a.vector_clock(), b.vector_clock());
        assert_eq!(a.op_count(), b.op_count());
        let names_a: Vec<String> = a.list_files(false).into_iter().map(|f| f.name).collect();
        let names_b: Vec<String> = b.list_files(false).into_iter().map(|f| f.name).collect();
        assert_eq!(names_a.len(), 2);
        assert_eq!(names_a, names_b);
        for file in a.list_files(false) {
            assert!(file.local_available);
        }
        for file in b.list_files(false) {
            assert!(file.local_available);
        }
    }

    #[tokio::test]
    async fn unknown_peer_is_rejected_by_responder() {
        let dir = tempfile::tempdir().unwrap();
        let now = now_millis();
        let a_dir = dir.path().join("a");
        let c_dir = dir.path().join("c");

        let mut a = Vault::create(&a_dir, "LAN Test", "LAN Mac", "macos").unwrap();
        let inv_b = a.create_invite(now, 120_000).unwrap();
        let mut b = Vault::join(&dir.path().join("b"), &inv_b, "LAN Phone", "ios", now).unwrap();
        a.pair_device(&inv_b.nonce, b.identity().public(), "LAN Phone", "ios", now)
            .unwrap();
        let bundle = a.trust_bundle(now + 1).unwrap();
        b.apply_trust_bundle(&bundle).unwrap();

        // C joins via A's invite and applies A's trust bundle, so C trusts A,
        // but A never paired C (C is not in A's trusted-device roster).
        let inv_c = a.create_invite(now + 2, 120_000).unwrap();
        let mut c = Vault::join(&c_dir, &inv_c, "LAN Rogue", "android", now + 2).unwrap();
        let bundle2 = a.trust_bundle(now + 3).unwrap();
        c.apply_trust_bundle(&bundle2).unwrap();
        let a_id = a.self_device_id().to_string();
        drop(a);
        drop(b);
        drop(c);

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap().to_string();
        let a_dir_s = a_dir.to_string_lossy().to_string();
        let server = tokio::spawn(async move { accept_and_serve(listener, &a_dir_s).await });

        let c_dir_s = c_dir.to_string_lossy().to_string();
        let result = sync_with_peer(&c_dir_s, &addr, &a_id, 20).await;
        assert!(result.is_err(), "rogue peer should not sync with A");
        let server_result = server.await.unwrap();
        assert!(server_result.is_err(), "A should reject the rogue peer");
    }

    #[tokio::test]
    async fn signed_lan_announcements_are_delivered_and_validated() {
        use std::net::UdpSocket as StdUdpSocket;
        let dir = tempfile::tempdir().unwrap();
        let now = now_millis();
        let a_dir = dir.path().join("a");
        let b_dir = dir.path().join("b");
        let rogue_dir = dir.path().join("rogue");
        let mut a = Vault::create(&a_dir, "LAN Test", "LAN Mac", "macos").unwrap();
        let invite = a.create_invite(now, 120_000).unwrap();
        let mut b = Vault::join(&b_dir, &invite, "LAN Phone", "ios", now).unwrap();
        a.pair_device(
            &invite.nonce,
            b.identity().public(),
            "LAN Phone",
            "ios",
            now,
        )
        .unwrap();
        let bundle = a.trust_bundle(now + 1).unwrap();
        b.apply_trust_bundle(&bundle).unwrap();
        // Rogue vault with the same vault id is not trusted by A.
        let _rogue = Vault::create(&rogue_dir, "Rogue", "Rogue", "cli").unwrap();
        let a_id = a.self_device_id().to_string();
        drop(a);
        drop(b);

        let probe = StdUdpSocket::bind("127.0.0.1:0").unwrap();
        let port = probe.local_addr().unwrap().port();
        drop(probe);
        let a_dir_s = a_dir.to_string_lossy().to_string();
        let b_dir_s = b_dir.to_string_lossy().to_string();
        let files = vec!["abc123".to_string()];
        let watcher = {
            let dir = a_dir_s.clone();
            tokio::spawn(async move { watch_announcements(&dir, port, 5).await })
        };
        tokio::time::sleep(Duration::from_millis(150)).await;
        announce_files(&b_dir_s, &files, port).await.unwrap();
        let received = watcher.await.unwrap().unwrap().expect("announcement");
        let a_reopened = Vault::open(&a_dir).unwrap();
        assert_eq!(received.vault_id, a_reopened.vault_id());
        assert_eq!(received.files, files);
        assert_eq!(received.device_name, "LAN Phone");

        // Announcement from an unrelated vault is ignored until timeout.
        let _ = a_id;
        let watcher = {
            let dir = a_dir_s.clone();
            tokio::spawn(async move { watch_announcements(&dir, port, 1).await })
        };
        tokio::time::sleep(Duration::from_millis(150)).await;
        announce_files(&rogue_dir.to_string_lossy(), &files, port)
            .await
            .unwrap();
        let timed_out = watcher.await.unwrap().unwrap();
        assert!(
            timed_out.is_none(),
            "foreign vault announcement must be ignored"
        );
    }
}
