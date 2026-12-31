use crate::codec::to_cbor;
use crate::error::{Result, TroveError};
use crate::hlc::Hlc;
use crate::identity::{
    device_id_from_signing_public, sha256_hex, verify_signature, DevicePublic, Identity,
};
use crate::pairing::PROTOCOL_VERSION;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[serde(rename_all = "snake_case")]
pub enum Category {
    Screenshots,
    Photos,
    Documents,
    Media,
    Archives,
    Other,
}

impl Category {
    pub const ALL: [Category; 6] = [
        Category::Screenshots,
        Category::Photos,
        Category::Documents,
        Category::Media,
        Category::Archives,
        Category::Other,
    ];

    pub fn as_str(&self) -> &'static str {
        match self {
            Category::Screenshots => "screenshots",
            Category::Photos => "photos",
            Category::Documents => "documents",
            Category::Media => "media",
            Category::Archives => "archives",
            Category::Other => "other",
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            Category::Screenshots => "Screenshots",
            Category::Photos => "Photos",
            Category::Documents => "Documents",
            Category::Media => "Media",
            Category::Archives => "Archives",
            Category::Other => "Other",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        Category::ALL.iter().copied().find(|c| {
            c.as_str().eq_ignore_ascii_case(value) || c.label().eq_ignore_ascii_case(value)
        })
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct FileAdded {
    pub content_hash: String,
    pub manifest_hash: String,
    pub chunk_size: u32,
    pub size: u64,
    pub mime: String,
    pub display_name: String,
    pub captured_at: Option<u64>,
    pub origin_platform: String,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub has_camera_exif: Option<bool>,
    pub duration_ms: Option<u64>,
    pub auto_category: Category,
    pub auto_tags: Vec<String>,
    pub ruleset_version: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct DevicePaired {
    pub device_id: String,
    pub signing_public: String,
    pub noise_public: String,
    pub name: String,
    pub platform: String,
    pub paired_at: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", content = "data", rename_all = "snake_case")]
pub enum OpKind {
    FileAdded(FileAdded),
    FileRenamed {
        content_hash: String,
        name: String,
    },
    FileTagSet {
        content_hash: String,
        tag: String,
        present: bool,
    },
    FileCategorySet {
        content_hash: String,
        category: Option<Category>,
    },
    FileReclassified {
        content_hash: String,
        auto_category: Category,
        auto_tags: Vec<String>,
        ruleset_version: u32,
    },
    FileStarSet {
        content_hash: String,
        starred: bool,
    },
    FileTrashed {
        content_hash: String,
        trashed: bool,
        at: u64,
    },
    DevicePaired(DevicePaired),
    DeviceRevoked {
        device_id: String,
        reason: String,
        at: u64,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct LedgerOp {
    pub v: u32,
    pub vault: String,
    pub device: String,
    pub seq: u64,
    pub prev: Option<String>,
    pub hlc: Hlc,
    pub kind: OpKind,
    pub sig: String,
}

#[derive(Serialize)]
struct UnsignedOp<'a> {
    v: u32,
    vault: &'a str,
    device: &'a str,
    seq: u64,
    prev: &'a Option<String>,
    hlc: &'a Hlc,
    kind: &'a OpKind,
}

impl LedgerOp {
    pub fn new_signed(
        identity: &Identity,
        vault: &str,
        seq: u64,
        prev: Option<String>,
        hlc: Hlc,
        kind: OpKind,
    ) -> Result<Self> {
        let mut op = Self {
            v: PROTOCOL_VERSION,
            vault: vault.to_string(),
            device: identity.device_id.clone(),
            seq,
            prev,
            hlc,
            kind,
            sig: String::new(),
        };
        let bytes = op.signing_bytes()?;
        op.sig = identity.sign(&bytes)?;
        Ok(op)
    }

    pub fn signing_bytes(&self) -> Result<Vec<u8>> {
        let unsigned = UnsignedOp {
            v: self.v,
            vault: &self.vault,
            device: &self.device,
            seq: self.seq,
            prev: &self.prev,
            hlc: &self.hlc,
            kind: &self.kind,
        };
        to_cbor(&unsigned)
    }

    pub fn op_hash(&self) -> Result<String> {
        Ok(sha256_hex(&to_cbor(self)?))
    }

    /// Verify the signature against a known signing public key and bind the key
    /// to the device id claimed by the op.
    pub fn verify_signature(&self, signing_public_hex: &str) -> Result<()> {
        let expected = device_id_from_signing_public(signing_public_hex)?;
        if expected != self.device {
            return Err(TroveError::Auth(
                "op device id does not match signing key".into(),
            ));
        }
        verify_signature(signing_public_hex, &self.signing_bytes()?, &self.sig)
    }

    pub fn to_bytes(&self) -> Result<Vec<u8>> {
        to_cbor(self)
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self> {
        crate::codec::from_cbor(bytes)
    }
}

pub fn device_public_from_paired(paired: &DevicePaired) -> Result<DevicePublic> {
    let public = DevicePublic {
        device_id: paired.device_id.clone(),
        signing_public: paired.signing_public.clone(),
        noise_public: paired.noise_public.clone(),
    };
    public.validate()?;
    Ok(public)
}
