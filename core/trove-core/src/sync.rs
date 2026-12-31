use crate::blob::Manifest;
use crate::codec::{from_cbor, to_cbor};
use crate::error::{Result, TroveError};
use crate::op::LedgerOp;
use crate::pairing::PROTOCOL_VERSION;
use crate::vault::Vault;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};

/// A file one peer wants to pull from the other: metadata already arrived via
/// the ledger, bytes are still missing and the local policy wants them.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct WantedBlob {
    pub content_hash: String,
    pub manifest_hash: String,
}

/// Wire protocol carried inside Noise-sealed WebSocket binary frames between a
/// native device and the Hub. The session is deliberately sequential and
/// half-duplex per phase so it is easy to port to Swift/Kotlin:
///
/// 1. device Hello, Hub Hello
/// 2. device Ops/OpsDone, Hub Ops/OpsDone
/// 3. Hub WantedBlobs -> device serves blobs -> device PullDone
/// 4. device WantedBlobs -> Hub serves blobs -> Hub PullDone
/// 5. Hub SyncComplete
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
pub enum SyncMessage {
    Hello {
        protocol: u32,
        vault: String,
        device_id: String,
        clock: BTreeMap<String, u64>,
    },
    Ops {
        ops: Vec<LedgerOp>,
    },
    OpsDone {
        clock: BTreeMap<String, u64>,
    },
    WantedBlobs {
        files: Vec<WantedBlob>,
    },
    Manifest {
        manifest: Manifest,
    },
    Chunk {
        content_hash: String,
        index: u32,
        #[serde(with = "serde_bytes")]
        data: Vec<u8>,
    },
    BlobDone {
        content_hash: String,
    },
    BlobUnavailable {
        content_hash: String,
    },
    PullDone,
    SyncComplete,
    Error {
        code: String,
        message: String,
    },
}

impl SyncMessage {
    pub fn hello(vault: &Vault) -> Self {
        SyncMessage::Hello {
            protocol: PROTOCOL_VERSION,
            vault: vault.vault_id().to_string(),
            device_id: vault.self_device_id().to_string(),
            clock: vault.vector_clock(),
        }
    }

    pub fn encode(&self) -> Result<Vec<u8>> {
        to_cbor(self)
    }

    pub fn decode(bytes: &[u8]) -> Result<Self> {
        from_cbor(bytes)
    }
}

/// Noise transport messages are limited to 65535 bytes including the 16-byte
/// AEAD tag, so a whole file chunk (4 MiB) cannot ride in one Noise message.
pub const NOISE_MAX_PLAINTEXT: usize = 65535 - 16;
/// Leading byte of a fragmented sync message. A raw CBOR `SyncMessage` is a
/// map (`0xa?`), so `0x00` is unambiguous and small messages stay wire-compatible.
const SYNC_FRAGMENT_MARKER: u8 = 0x00;
const SYNC_FRAGMENT_HEADER_LEN: usize = 9;
/// Payload bytes per fragment: Noise limit minus the fragment header.
pub const SYNC_FRAGMENT_PAYLOAD: usize = NOISE_MAX_PLAINTEXT - SYNC_FRAGMENT_HEADER_LEN;
/// Upper bound on a reassembled sync message (largest is a 4 MiB chunk + metadata).
const MAX_SYNC_MESSAGE_BYTES: usize = 32 * 1024 * 1024;

/// Split an encoded `SyncMessage` into Noise-safe plaintext frames.
/// Messages that fit in one Noise transport packet are returned raw.
pub fn sync_message_frames(encoded: &[u8]) -> Vec<Vec<u8>> {
    if encoded.len() <= SYNC_FRAGMENT_PAYLOAD {
        return vec![encoded.to_vec()];
    }
    let total = encoded.len() as u32;
    encoded
        .chunks(SYNC_FRAGMENT_PAYLOAD)
        .enumerate()
        .map(|(index, chunk)| {
            let mut frame = Vec::with_capacity(SYNC_FRAGMENT_HEADER_LEN + chunk.len());
            frame.push(SYNC_FRAGMENT_MARKER);
            frame.extend_from_slice(&total.to_be_bytes());
            let offset = (index * SYNC_FRAGMENT_PAYLOAD) as u32;
            frame.extend_from_slice(&offset.to_be_bytes());
            frame.extend_from_slice(chunk);
            frame
        })
        .collect()
}

/// Reassembles fragmented sync messages (or passes through a raw single frame).
#[derive(Default)]
pub struct SyncMessageAssembler {
    total: usize,
    buffer: Vec<u8>,
}

impl SyncMessageAssembler {
    pub fn new() -> Self {
        Self::default()
    }

    /// Feed one decrypted Noise plaintext; returns the complete encoded
    /// `SyncMessage` once all fragments have arrived.
    pub fn feed(&mut self, plain: Vec<u8>) -> Result<Option<Vec<u8>>> {
        if plain.first() != Some(&SYNC_FRAGMENT_MARKER) || plain.len() < SYNC_FRAGMENT_HEADER_LEN {
            if self.total != 0 {
                return Err(TroveError::InvalidData(
                    "incomplete fragmented sync message".into(),
                ));
            }
            return Ok(Some(plain));
        }
        let total = u32::from_be_bytes([plain[1], plain[2], plain[3], plain[4]]) as usize;
        let offset = u32::from_be_bytes([plain[5], plain[6], plain[7], plain[8]]) as usize;
        if total == 0 || total > MAX_SYNC_MESSAGE_BYTES {
            return Err(TroveError::InvalidData(format!(
                "fragmented sync message has invalid size {total}"
            )));
        }
        if self.total == 0 {
            if offset != 0 {
                return Err(TroveError::InvalidData(
                    "fragmented sync message did not start at offset 0".into(),
                ));
            }
            self.total = total;
            self.buffer = Vec::with_capacity(total);
        } else if self.total != total {
            return Err(TroveError::InvalidData(
                "fragmented sync message changed total size".into(),
            ));
        }
        if offset != self.buffer.len() {
            return Err(TroveError::InvalidData(format!(
                "fragmented sync message out of order (offset {offset}, expected {})",
                self.buffer.len()
            )));
        }
        let payload = &plain[SYNC_FRAGMENT_HEADER_LEN..];
        if self.buffer.len() + payload.len() > total {
            return Err(TroveError::InvalidData(
                "fragmented sync message exceeds declared size".into(),
            ));
        }
        self.buffer.extend_from_slice(payload);
        if self.buffer.len() == total {
            let full = std::mem::take(&mut self.buffer);
            self.total = 0;
            return Ok(Some(full));
        }
        Ok(None)
    }
}

/// Accumulates Manifest/Chunk/BlobDone frames for one or more files. Shared by
/// the Hub and the CLI/native client so resume/verify logic lives in one place.
#[derive(Default)]
pub struct BlobReceiver {
    manifests: HashMap<String, Manifest>,
}

impl BlobReceiver {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn on_manifest(&mut self, vault: &mut Vault, manifest: Manifest) -> Result<()> {
        vault.accept_incoming_manifest(&manifest)?;
        self.manifests
            .insert(manifest.content_hash.clone(), manifest);
        Ok(())
    }

    pub fn on_chunk(
        &mut self,
        vault: &mut Vault,
        content_hash: &str,
        index: u32,
        data: &[u8],
    ) -> Result<()> {
        let manifest = self
            .manifests
            .get(content_hash)
            .ok_or_else(|| TroveError::InvalidData("chunk before manifest".into()))?;
        vault.accept_incoming_chunk(manifest, index, data)
    }

    pub fn on_done(&mut self, vault: &mut Vault, content_hash: &str) -> Result<()> {
        let manifest = self
            .manifests
            .remove(content_hash)
            .ok_or_else(|| TroveError::InvalidData("blob_done before manifest".into()))?;
        vault.finish_incoming_blob(&manifest)?;
        Ok(())
    }

    pub fn on_unavailable(&mut self, content_hash: &str) -> Option<Manifest> {
        self.manifests.remove(content_hash)
    }

    /// Clear any in-flight manifests when the peer aborts or sends an error.
    pub fn reset(&mut self) {
        self.manifests.clear();
    }
}

/// Validate a peer's Hello against the locally expected vault and device.
pub fn check_hello(
    hello: &SyncMessage,
    expected_vault: &str,
    expected_device: Option<&str>,
) -> Result<(String, BTreeMap<String, u64>)> {
    match hello {
        SyncMessage::Hello {
            protocol,
            vault,
            device_id,
            clock,
        } => {
            if *protocol != PROTOCOL_VERSION {
                return Err(TroveError::Unsupported(format!(
                    "peer speaks sync protocol {protocol}"
                )));
            }
            if vault != expected_vault {
                return Err(TroveError::Auth("peer is in a different vault".into()));
            }
            if let Some(expected) = expected_device {
                if device_id != expected {
                    return Err(TroveError::Auth(format!(
                        "peer device {device_id} is not the expected device {expected}"
                    )));
                }
            }
            if clock.values().any(|seq| *seq > 1_000_000_000_000) {
                return Err(TroveError::InvalidData("peer clock is implausible".into()));
            }
            Ok((device_id.clone(), clock.clone()))
        }
        other => Err(TroveError::InvalidData(format!(
            "expected hello, got {}",
            message_name(other)
        ))),
    }
}

pub fn message_name(message: &SyncMessage) -> &'static str {
    match message {
        SyncMessage::Hello { .. } => "hello",
        SyncMessage::Ops { .. } => "ops",
        SyncMessage::OpsDone { .. } => "ops_done",
        SyncMessage::WantedBlobs { .. } => "wanted_blobs",
        SyncMessage::Manifest { .. } => "manifest",
        SyncMessage::Chunk { .. } => "chunk",
        SyncMessage::BlobDone { .. } => "blob_done",
        SyncMessage::BlobUnavailable { .. } => "blob_unavailable",
        SyncMessage::PullDone => "pull_done",
        SyncMessage::SyncComplete => "sync_complete",
        SyncMessage::Error { .. } => "error",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chunk_bytes_round_trip_as_cbor_byte_string() {
        let msg = SyncMessage::Chunk {
            content_hash: "a".repeat(64),
            index: 2,
            data: vec![0, 1, 2, 255, 128],
        };
        let bytes = msg.encode().unwrap();
        // A serde_bytes byte string stays compact (hex hash + framing + 5 raw
        // bytes), and the payload appears verbatim rather than as CBOR ints.
        assert!(
            bytes.len() < 160,
            "encoded chunk unexpectedly large: {}",
            bytes.len()
        );
        assert!(bytes.windows(5).any(|w| w == [0, 1, 2, 255, 128]));
        let decoded = SyncMessage::decode(&bytes).unwrap();
        match decoded {
            SyncMessage::Chunk { index, data, .. } => {
                assert_eq!(index, 2);
                assert_eq!(data, vec![0, 1, 2, 255, 128]);
            }
            other => panic!("wrong variant: {}", message_name(&other)),
        }
    }

    #[test]
    fn hello_validation_rejects_wrong_vault_and_version() {
        let mut clock = BTreeMap::new();
        clock.insert("dev".to_string(), 3);
        let hello = SyncMessage::Hello {
            protocol: PROTOCOL_VERSION,
            vault: "vault".into(),
            device_id: "dev".into(),
            clock,
        };
        check_hello(&hello, "vault", Some("dev")).unwrap();
        assert!(check_hello(&hello, "other", None).is_err());
        assert!(check_hello(&hello, "vault", Some("other")).is_err());
        let bad_version = SyncMessage::Hello {
            protocol: 99,
            vault: "vault".into(),
            device_id: "dev".into(),
            clock: BTreeMap::new(),
        };
        assert!(check_hello(&bad_version, "vault", None).is_err());
    }

    fn feed_all(encoded: &[u8]) -> Vec<u8> {
        let frames = sync_message_frames(encoded);
        let mut assembler = SyncMessageAssembler::new();
        let mut out = None;
        for (i, frame) in frames.iter().enumerate() {
            assert!(
                frame.len() <= NOISE_MAX_PLAINTEXT,
                "frame {i} exceeds Noise limit"
            );
            let result = assembler.feed(frame.clone()).unwrap();
            if i + 1 == frames.len() {
                out = result;
            } else {
                assert!(result.is_none(), "message completed early");
            }
        }
        out.expect("reassembled message")
    }

    #[test]
    fn large_chunk_messages_are_fragmented_for_noise() {
        let data = vec![0x5au8; crate::blob::CHUNK_SIZE as usize];
        let message = SyncMessage::Chunk {
            content_hash: "a".repeat(64),
            index: 0,
            data,
        };
        let encoded = message.encode().unwrap();
        assert!(encoded.len() > NOISE_MAX_PLAINTEXT);
        let decoded = SyncMessage::decode(&feed_all(&encoded)).unwrap();
        match decoded {
            SyncMessage::Chunk { data, .. } => {
                assert_eq!(data.len(), crate::blob::CHUNK_SIZE as usize)
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn small_messages_stay_single_raw_frame() {
        let message = SyncMessage::PullDone;
        let encoded = message.encode().unwrap();
        let frames = sync_message_frames(&encoded);
        assert_eq!(frames.len(), 1);
        assert_eq!(frames[0], encoded);
        assert_eq!(feed_all(&encoded), encoded);
    }
}
