pub mod blob;
pub mod classify;
pub mod codec;
pub mod error;
pub mod hlc;
pub mod identity;
pub mod noise;
pub mod op;
pub mod pairing;
pub mod policy;
pub mod share;
pub mod sync;
pub mod vault;

pub const CORE_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const RULESET_VERSION: u32 = classify::RULESET_VERSION;

pub use blob::{BlobStore, Manifest, CHUNK_SIZE};
pub use classify::{classify, guess_mime, normalize_tag, Classification, IngestSignals};
pub use error::{Result, TroveError};
pub use hlc::Hlc;
pub use identity::{DevicePublic, Identity};
pub use noise::{handshake_in_memory, NoiseHandshake, SecureChannel};
pub use op::{Category, FileAdded, LedgerOp, OpKind};
pub use pairing::{safety_code, HubPairingCode, LanPairingCode, PairingInvite, TrustBundle};
pub use policy::{FilePreference, SyncMode, SyncPolicy};
pub use share::{shared_text_file, SharedTextFile};
pub use sync::{BlobReceiver, SyncMessage, WantedBlob};
pub use vault::{ApplyOutcome, DeviceView, FileView, SyncReport, Vault};
