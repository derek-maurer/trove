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

use crate::{
    ffi_err, FfiError, LanAnnouncement, LanPairingRequest, LanPairingResult, PeerSyncSummary,
};
use serde_json::{json, Value};
use std::net::{Ipv4Addr, SocketAddr};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use trove_core::hlc::now_millis;
use trove_core::sync::{check_hello, message_name, sync_message_frames, SyncMessageAssembler};
use trove_core::{
    BlobReceiver, DevicePublic, LanPairingCode, NoiseHandshake, SecureChannel, SyncMessage,
    TrustBundle, Vault, WantedBlob,
};

const MAX_FRAME_BYTES: usize = 1024 * 1024;
/// UDP multicast group and default port for LAN new-file announcements.
pub const LAN_ANNOUNCE_GROUP: Ipv4Addr = Ipv4Addr::new(239, 255, 77, 77);
pub const LAN_ANNOUNCE_PORT: u16 = 47821;
const PAIR_PROTOCOL_VERSION: u32 = 1;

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

async fn handshake_responder_raw(
    stream: &mut TcpStream,
    vault: &Vault,
) -> Result<(SecureChannel, Vec<u8>), FfiError> {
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
    handshake.finish().map_err(ffi_err)
}

async fn handshake_responder(
    stream: &mut TcpStream,
    vault: &Vault,
) -> Result<(SecureChannel, String), FfiError> {
    let (channel, remote_static) = handshake_responder_raw(stream, vault).await?;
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
    run_responder(&mut conn, &mut vault, &peer_device_id, &mut stats).await?;
    Ok(make_summary(&vault, &peer_device_id, stats))
}

async fn run_responder(
    conn: &mut PeerConn,
    vault: &mut Vault,
    peer_device_id: &str,
    stats: &mut Stats,
) -> Result<(), FfiError> {
    // 1) Hello exchange.
    let hello = conn.recv_required("before hello").await?;
    let (_peer, peer_clock) =
        check_hello(&hello, vault.vault_id(), Some(peer_device_id)).map_err(ffi_err)?;
    conn.send(&SyncMessage::hello(vault)).await?;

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
                    .on_manifest(vault, manifest)
                    .map_err(ffi_err)?;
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
        if serve_wanted(conn, vault, wanted).await? {
            stats.blobs_sent += 1;
        } else {
            stats.unavailable += 1;
        }
    }
    conn.send(&SyncMessage::PullDone).await?;
    conn.send(&SyncMessage::SyncComplete).await?;
    Ok(())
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

// ───────────────────────────── Hub-less LAN pairing ─────────────────────────────

async fn send_sealed_json(
    stream: &mut TcpStream,
    channel: &mut SecureChannel,
    value: &Value,
) -> Result<(), FfiError> {
    let bytes = serde_json::to_vec(value).map_err(|e| ffi_err(e.to_string()))?;
    let sealed = channel.seal(&bytes).map_err(ffi_err)?;
    write_frame(stream, &sealed).await
}

async fn recv_sealed_json(
    stream: &mut TcpStream,
    channel: &mut SecureChannel,
    what: &str,
) -> Result<Value, FfiError> {
    let frame = read_frame(stream)
        .await?
        .ok_or_else(|| ffi_err(format!("LAN peer closed during {what}")))?;
    let plain = channel.open(&frame).map_err(ffi_err)?;
    serde_json::from_slice(&plain).map_err(|e| ffi_err(format!("invalid {what}: {e}")))
}

async fn send_pair_reject(
    stream: &mut TcpStream,
    channel: &mut SecureChannel,
    message: String,
) -> Result<(), FfiError> {
    let response = json!({
        "v": PAIR_PROTOCOL_VERSION,
        "ok": false,
        "error": message,
        "trust_bundle": Value::Null,
    });
    send_sealed_json(stream, channel, &response).await
}

/// Stable 6-digit confirmation code derived from the invite nonce so both the
/// inviter and the joining device can display the same code while pairing.
fn invite_safety_code(nonce: &str) -> String {
    let digest = trove_core::identity::sha256_hex(nonce.as_bytes());
    let n = u32::from_str_radix(&digest[..8], 16).unwrap_or(0) % 1_000_000;
    format!("{n:06}")
}

/// Safety code a joining device can show for a `trove-pair:v4:…` code.
pub fn pairing_code_safety(code: &str) -> Result<String, FfiError> {
    let parsed = LanPairingCode::from_code(code).map_err(ffi_err)?;
    Ok(invite_safety_code(&parsed.invite.nonce))
}

/// Best-effort LAN IPv4 address for this machine (default route interface).
fn default_route_ipv4() -> Option<Ipv4Addr> {
    for target in ["192.168.1.1:9", "10.255.255.255:9", "8.8.8.8:9"] {
        let Ok(socket) = std::net::UdpSocket::bind("0.0.0.0:0") else {
            continue;
        };
        if socket.connect(target).is_err() {
            continue;
        }
        if let Ok(SocketAddr::V4(addr)) = socket.local_addr() {
            let ip = *addr.ip();
            if !ip.is_loopback() && !ip.is_unspecified() {
                return Some(ip);
            }
        }
    }
    None
}

/// Candidate LAN IPv4 addresses from active non-loopback, non-tunnel
/// interfaces, preferring physical/Wi-Fi interfaces and private ranges, with
/// the default-route address first so reachable LANs win over VPNs.
fn local_lan_ipv4s() -> Vec<Ipv4Addr> {
    let mut found: Vec<(String, Ipv4Addr)> = Vec::new();
    #[cfg(unix)]
    unsafe {
        let mut ifap: *mut libc::ifaddrs = std::ptr::null_mut();
        if libc::getifaddrs(&mut ifap) == 0 {
            let mut cur = ifap;
            while !cur.is_null() {
                let ifa = &*cur;
                cur = ifa.ifa_next;
                if ifa.ifa_addr.is_null() {
                    continue;
                }
                let family = (*ifa.ifa_addr).sa_family as i32;
                if family != libc::AF_INET {
                    continue;
                }
                let flags = ifa.ifa_flags as u32;
                if flags & (libc::IFF_UP as u32) == 0
                    || flags & (libc::IFF_LOOPBACK as u32) != 0
                    || flags & (libc::IFF_POINTOPOINT as u32) != 0
                {
                    continue;
                }
                let addr = &*(ifa.ifa_addr as *const libc::sockaddr_in);
                let ip = Ipv4Addr::from(u32::from_be(addr.sin_addr.s_addr));
                if ip.is_loopback() || ip.is_link_local() || ip.is_unspecified() {
                    continue;
                }
                let name = if ifa.ifa_name.is_null() {
                    String::new()
                } else {
                    std::ffi::CStr::from_ptr(ifa.ifa_name)
                        .to_string_lossy()
                        .to_string()
                };
                found.push((name, ip));
            }
            libc::freeifaddrs(ifap);
        }
    }
    found.sort_by_key(|(name, ip)| {
        let iface_score = if name.starts_with("en")
            || name.starts_with("wlan")
            || name.starts_with("eth")
        {
            0
        } else {
            2
        };
        let private_score = if ip.is_private() { 0 } else { 1 };
        (private_score, iface_score)
    });
    let mut out: Vec<Ipv4Addr> = Vec::new();
    if let Some(default_ip) = default_route_ipv4() {
        out.push(default_ip);
    }
    for (_, ip) in found {
        if !out.contains(&ip) {
            out.push(ip);
        }
    }
    out
}

fn make_pairing_result(
    vault: &Vault,
    peer_device_id: &str,
    peer_name: &str,
    peer_platform: &str,
    stats: &Stats,
) -> LanPairingResult {
    let files = vault.list_files(false);
    let files_total = files.len() as u32;
    let files_local = files.iter().filter(|f| f.local_available).count() as u32;
    LanPairingResult {
        vault_id: vault.vault_id().to_string(),
        vault_name: vault.vault_name().to_string(),
        peer_device_id: peer_device_id.to_string(),
        peer_name: peer_name.to_string(),
        peer_platform: peer_platform.to_string(),
        files_total,
        files_local,
        ops_out: stats.ops_out,
        ops_in: stats.ops_in,
        blobs_received: stats.blobs_received,
        blobs_sent: stats.blobs_sent,
    }
}

struct PendingPair {
    stream: TcpStream,
    channel: SecureChannel,
    vault: Vault,
    _lock: crate::lock::VaultSyncLock,
    invite_nonce: String,
    device: DevicePublic,
    peer_name: String,
    peer_platform: String,
}

/// Interactive Hub-less LAN pairing session on the inviter side:
/// `lan_pairing_start` creates a signed invite + binds an ephemeral LAN port;
/// the UI shows the code, `wait_for_request` returns the pending device details
/// + safety code, then `approve`, `deny`, or `cancel` completes the session.
#[derive(uniffi::Object)]
pub struct LanPairingSession {
    data_dir: String,
    code: String,
    address: String,
    expires_at: u64,
    invite_nonce: String,
    listener: Mutex<Option<std::net::TcpListener>>,
    pending: tokio::sync::Mutex<Option<PendingPair>>,
    cancel_notify: tokio::sync::Notify,
}

#[uniffi::export(async_runtime = "tokio")]
impl LanPairingSession {
    pub fn code(&self) -> String {
        self.code.clone()
    }

    pub fn address(&self) -> String {
        self.address.clone()
    }

    pub fn expires_at(&self) -> u64 {
        self.expires_at
    }

    /// Wait for a nearby device to connect and redeem the invite. Returns the
    /// device's claimed name/platform and the handshake safety code for the
    /// user to confirm before approving.
    pub async fn wait_for_request(
        &self,
        timeout_secs: u64,
    ) -> Result<LanPairingRequest, FfiError> {
        let timeout = Duration::from_secs(timeout_secs.max(5));
        let wait = tokio::time::timeout(timeout, async {
            let std_listener = self
                .listener
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .take()
                .ok_or_else(|| ffi_err("pairing session is no longer waiting for a device"))?;
            std_listener
                .set_nonblocking(true)
                .map_err(|e| ffi_err(e.to_string()))?;
            let listener =
                TcpListener::from_std(std_listener).map_err(|e| ffi_err(e.to_string()))?;
            let (mut stream, _addr) = listener
                .accept()
                .await
                .map_err(|e| ffi_err(format!("LAN pairing accept failed: {e}")))?;
            let _ = stream.set_nodelay(true);
            let lock = crate::lock::VaultSyncLock::acquire(&self.data_dir).await?;
            let mut vault = Vault::open(Path::new(&self.data_dir)).map_err(ffi_err)?;
            let (mut channel, remote_static) = handshake_responder_raw(&mut stream, &vault).await?;
            let request = recv_sealed_json(&mut stream, &mut channel, "pair request").await?;
            let version = request.get("v").and_then(Value::as_u64).unwrap_or(0) as u32;
            let invite_nonce = request
                .get("invite_nonce")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let request_vault = request.get("vault").and_then(Value::as_str).unwrap_or("");
            let device: DevicePublic = match request
                .get("device")
                .cloned()
                .map(serde_json::from_value)
                .transpose()
            {
                Ok(Some(device)) => device,
                _ => {
                    let message = "pairing request is missing the device keys";
                    let _ = send_pair_reject(&mut stream, &mut channel, message.into()).await;
                    return Err(ffi_err(message));
                }
            };
            let name = request
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("Nearby device")
                .to_string();
            let platform = request
                .get("platform")
                .and_then(Value::as_str)
                .unwrap_or("unknown")
                .to_string();
            if version != PAIR_PROTOCOL_VERSION
                || request_vault != vault.vault_id()
                || invite_nonce != self.invite_nonce
            {
                let message = "pairing request is for another vault, invite, or protocol version";
                let _ = send_pair_reject(&mut stream, &mut channel, message.into()).await;
                return Err(ffi_err(message));
            }
            let remote_noise_hex = hex::encode(&remote_static);
            if !remote_noise_hex.eq_ignore_ascii_case(&device.noise_public) {
                let message = "pairing device key does not match its Noise handshake";
                let _ = send_pair_reject(&mut stream, &mut channel, message.into()).await;
                return Err(ffi_err(message));
            }
            let now = now_millis();
            if !vault.pending_invite_valid(&self.invite_nonce, now) {
                let message = "pairing invite has expired or was already used";
                let _ = send_pair_reject(&mut stream, &mut channel, message.into()).await;
                return Err(ffi_err(message));
            }
            let code = invite_safety_code(&self.invite_nonce);
            let device_id = device.device_id.clone();
            *self.pending.lock().await = Some(PendingPair {
                stream,
                channel,
                vault,
                _lock: lock,
                invite_nonce,
                device,
                peer_name: name.clone(),
                peer_platform: platform.clone(),
            });
            Ok(LanPairingRequest {
                device_id,
                name,
                platform,
                safety_code: code,
            })
        });
        tokio::select! {
            result = wait => result.map_err(|_| ffi_err("LAN pairing timed out waiting for a device"))?,
            _ = self.cancel_notify.notified() => Err(ffi_err("LAN pairing was cancelled")),
        }
    }

    /// Trust the pending device, send the signed trust bundle, and run the
    /// initial peer sync over the same encrypted connection.
    pub async fn approve(&self) -> Result<LanPairingResult, FfiError> {
        let pending = self
            .pending
            .lock()
            .await
            .take()
            .ok_or_else(|| ffi_err("there is no pending pairing request to approve"))?;
        let PendingPair {
            mut stream,
            mut channel,
            mut vault,
            _lock,
            invite_nonce,
            device,
            peer_name,
            peer_platform,
        } = pending;
        let now = now_millis();
        let peer = match vault.pair_device(&invite_nonce, device, &peer_name, &peer_platform, now) {
            Ok(peer) => peer,
            Err(error) => {
                let _ = send_pair_reject(&mut stream, &mut channel, error.to_string()).await;
                return Err(ffi_err(error.to_string()));
            }
        };
        let bundle: TrustBundle = vault.trust_bundle(now).map_err(ffi_err)?;
        let response = json!({
            "v": PAIR_PROTOCOL_VERSION,
            "ok": true,
            "error": Value::Null,
            "trust_bundle": serde_json::to_value(&bundle).map_err(|e| ffi_err(e.to_string()))?,
        });
        send_sealed_json(&mut stream, &mut channel, &response).await?;
        let mut conn = PeerConn::new(stream, channel);
        let mut stats = Stats::default();
        run_responder(&mut conn, &mut vault, &peer.device_id, &mut stats).await?;
        Ok(make_pairing_result(
            &vault,
            &peer.device_id,
            &peer.name,
            &peer.platform,
            &stats,
        ))
    }

    /// Decline the pending pairing request.
    pub async fn deny(&self) -> Result<(), FfiError> {
        let pending = self
            .pending
            .lock()
            .await
            .take()
            .ok_or_else(|| ffi_err("there is no pending pairing request to deny"))?;
        let PendingPair {
            mut stream,
            mut channel,
            ..
        } = pending;
        send_pair_reject(
            &mut stream,
            &mut channel,
            "Pairing was declined on the other device".into(),
        )
        .await
    }

    /// Stop listening / drop any pending connection and invalidate the session.
    pub async fn cancel(&self) -> Result<(), FfiError> {
        self.listener
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .take();
        self.pending.lock().await.take();
        self.cancel_notify.notify_waiters();
        Ok(())
    }
}

/// Create a LAN pairing session: binds an ephemeral LAN port, creates a signed
/// one-time invite, and encodes both in a `trove-pair:v4:…` code.
pub fn start_pairing(data_dir: &str, ttl_secs: u64) -> Result<Arc<LanPairingSession>, FfiError> {
    let ttl = if ttl_secs == 0 { 120 } else { ttl_secs };
    let mut vault = Vault::open(Path::new(data_dir)).map_err(ffi_err)?;
    let invite = vault
        .create_invite(now_millis(), ttl.saturating_mul(1000))
        .map_err(ffi_err)?;
    let listener = std::net::TcpListener::bind(("0.0.0.0", 0))
        .map_err(|e| ffi_err(format!("LAN pairing listener bind failed: {e}")))?;
    let port = listener
        .local_addr()
        .map_err(|e| ffi_err(e.to_string()))?
        .port();
    let mut ips = local_lan_ipv4s();
    if ips.is_empty() {
        ips.push(Ipv4Addr::LOCALHOST);
    }
    let address = format!("{}:{port}", ips[0]);
    let alternates: Vec<String> = ips
        .iter()
        .skip(1)
        .map(|ip| format!("{ip}:{port}"))
        .collect();
    let code = LanPairingCode::with_alternates(address.clone(), alternates, invite.clone())
        .to_code()
        .map_err(ffi_err)?;
    Ok(Arc::new(LanPairingSession {
        data_dir: data_dir.to_string(),
        code,
        address,
        expires_at: invite.expires_at,
        invite_nonce: invite.nonce,
        listener: Mutex::new(Some(listener)),
        pending: tokio::sync::Mutex::new(None),
        cancel_notify: tokio::sync::Notify::new(),
    }))
}

/// Join a vault by redeeming a LAN pairing code from another device: joins the
/// vault, connects to the inviter over Noise-sealed TCP, receives the signed
/// trust bundle, and runs an initial peer sync.
pub async fn join_pairing(
    data_dir: &str,
    code: &str,
    name: &str,
    platform: &str,
    timeout_secs: u64,
) -> Result<LanPairingResult, FfiError> {
    let timeout = Duration::from_secs(timeout_secs.max(5));
    tokio::time::timeout(timeout, async move {
        let parsed = LanPairingCode::from_code(code).map_err(ffi_err)?;
        let invite = parsed.invite.clone();
        let dir = Path::new(data_dir);
        std::fs::create_dir_all(dir).map_err(|e| ffi_err(e.to_string()))?;
        let _lock = crate::lock::VaultSyncLock::acquire(data_dir).await?;
        let now = now_millis();
        let mut vault = Vault::join(dir, &invite, name, platform, now).map_err(ffi_err)?;
        let outcome: Result<LanPairingResult, FfiError> = async {
            let mut last_error = String::new();
            let mut connected: Option<TcpStream> = None;
            for address in parsed.addresses() {
                match tokio::time::timeout(Duration::from_secs(3), TcpStream::connect(&address))
                    .await
                {
                    Ok(Ok(stream)) => {
                        connected = Some(stream);
                        break;
                    }
                    Ok(Err(error)) => {
                        last_error = format!("connect to pairing device {address} failed: {error}");
                    }
                    Err(_) => {
                        last_error = format!("connect to pairing device {address} timed out");
                    }
                }
            }
            let mut stream = connected.ok_or_else(|| {
                ffi_err(if last_error.is_empty() {
                    "connect to pairing device failed".into()
                } else {
                    last_error
                })
            })?;
            let _ = stream.set_nodelay(true);
            let mut channel =
                handshake_initiator(&mut stream, &vault, &invite.inviter_noise_public).await?;
            let request = json!({
                "v": PAIR_PROTOCOL_VERSION,
                "invite_nonce": invite.nonce.clone(),
                "vault": invite.vault.clone(),
                "device": serde_json::to_value(vault.identity().public()).map_err(|e| ffi_err(e.to_string()))?,
                "name": name,
                "platform": platform,
            });
            send_sealed_json(&mut stream, &mut channel, &request).await?;
            let response = recv_sealed_json(&mut stream, &mut channel, "pair response").await?;
            if response.get("ok").and_then(Value::as_bool) != Some(true) {
                let error = response
                    .get("error")
                    .and_then(Value::as_str)
                    .unwrap_or("pairing was rejected")
                    .to_string();
                return Err(ffi_err(error));
            }
            let bundle: TrustBundle = response
                .get("trust_bundle")
                .cloned()
                .map(serde_json::from_value)
                .transpose()
                .map_err(|e| ffi_err(e.to_string()))?
                .ok_or_else(|| ffi_err("pairing response is missing the trust bundle"))?;
            vault.apply_trust_bundle(&bundle).map_err(ffi_err)?;
            let mut conn = PeerConn::new(stream, channel);
            let mut stats = Stats::default();
            run_initiator(&mut conn, &mut vault, &invite.inviter_device, &mut stats).await?;
            Ok(make_pairing_result(
                &vault,
                &invite.inviter_device,
                &invite.inviter_name,
                "unknown",
                &stats,
            ))
        }
        .await;
        match outcome {
            Ok(result) => Ok(result),
            Err(error) => {
                drop(vault);
                drop(_lock);
                let _ = std::fs::remove_dir_all(dir);
                Err(error)
            }
        }
    })
    .await
    .map_err(|_| ffi_err("LAN pairing timed out"))?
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
    async fn lan_pairing_trusts_and_syncs_without_hub() {
        let dir = tempfile::tempdir().unwrap();
        let a_dir = dir.path().join("a");
        let b_dir = dir.path().join("b");

        let mut a = Vault::create(&a_dir, "LAN Pair Vault", "LAN Mac", "macos").unwrap();
        let file = a
            .import_bytes(
                "notes.txt",
                b"paired over lan",
                "macos",
                None,
            )
            .unwrap();
        drop(a);

        let a_dir_s = a_dir.to_string_lossy().to_string();
        let session = start_pairing(&a_dir_s, 60).expect("start pairing session");
        let code = session.code();
        let server_code = code.clone();
        let server = tokio::spawn(async move {
            let request = session.wait_for_request(20).await.expect("pair request");
            assert_eq!(request.name, "LAN Phone");
            assert_eq!(request.platform, "ios");
            assert_eq!(request.safety_code.len(), 6);
            assert_eq!(
                request.safety_code,
                pairing_code_safety(&server_code).unwrap()
            );
            session.approve().await
        });
        tokio::time::sleep(Duration::from_millis(150)).await;

        let b_dir_s = b_dir.to_string_lossy().to_string();
        let joined = join_pairing(&b_dir_s, &code, "LAN Phone", "ios", 20)
            .await
            .expect("LAN join should succeed");
        let served = server
            .await
            .unwrap()
            .expect("LAN pairing approve should succeed");
        assert_eq!(joined.vault_name, "LAN Pair Vault");
        assert_eq!(joined.peer_name, "LAN Mac");
        assert_eq!(served.peer_name, "LAN Phone");
        assert!(joined.files_local >= 1);
        assert!(served.files_total >= 1);

        let a2 = Vault::open(&a_dir).unwrap();
        let b2 = Vault::open(&b_dir).unwrap();
        assert_eq!(a2.vault_id(), b2.vault_id());
        assert!(a2.devices().iter().any(|d| d.name == "LAN Phone" && !d.revoked));
        assert!(b2.devices().iter().any(|d| d.name == "LAN Mac" && !d.revoked));
        assert!(b2.get_file(&file.content_hash).unwrap().local_available);
    }

    #[tokio::test]
    async fn lan_pairing_deny_rejects_and_cleans_up_partial_vault() {
        let dir = tempfile::tempdir().unwrap();
        let a_dir = dir.path().join("a");
        let b_dir = dir.path().join("b");
        let a_dir_s = a_dir.to_string_lossy().to_string();
        let _a = Vault::create(&a_dir, "Deny Vault", "Mac", "macos").unwrap();

        let session = start_pairing(&a_dir_s, 60).expect("start pairing session");
        let code = session.code();
        let server = tokio::spawn(async move {
            let request = session.wait_for_request(20).await.expect("pair request");
            assert_eq!(request.name, "Stranger");
            session.deny().await.expect("deny");
        });
        tokio::time::sleep(Duration::from_millis(150)).await;
        let b_dir_s = b_dir.to_string_lossy().to_string();
        let error = join_pairing(&b_dir_s, &code, "Stranger", "android", 20)
            .await
            .expect_err("denied pairing must fail");
        assert!(error.to_string().contains("declined"), "error: {error}");
        server.await.unwrap();
        assert!(!b_dir.join("vault.json").exists());
        let a2 = Vault::open(&a_dir).unwrap();
        assert_eq!(a2.devices().len(), 1);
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
