use crate::blob::{ensure_hash, BlobStore, Manifest, CHUNK_SIZE};
use crate::classify::{classify, normalize_tag, IngestSignals, RULESET_VERSION};
use crate::error::{Result, TroveError};
use crate::hlc::{now_millis, Hlc};
use crate::identity::{random_hex, read_identity, write_identity, DevicePublic, Identity};
use crate::op::{device_public_from_paired, Category, DevicePaired, FileAdded, LedgerOp, OpKind};
use crate::pairing::{PairingInvite, TrustBundle, INVITE_DEFAULT_TTL_MS, PROTOCOL_VERSION};
use crate::policy::{should_auto_fetch, FilePreference, SyncPolicy};
use crate::share::shared_text_file;
use crate::sync::WantedBlob;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File, OpenOptions};
use std::io::{Cursor, Read, Write};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct FileView {
    pub content_hash: String,
    pub manifest_hash: String,
    pub size: u64,
    pub chunk_size: u32,
    pub name: String,
    pub mime: String,
    pub category: Category,
    pub auto_category: Category,
    pub manual_category: Option<Category>,
    pub auto_tags: Vec<String>,
    pub tags: Vec<String>,
    pub starred: bool,
    pub trashed: bool,
    pub trashed_at: Option<u64>,
    pub origin_device: String,
    pub origin_platform: String,
    pub added_at: u64,
    pub captured_at: Option<u64>,
    pub local_available: bool,
    pub preference: FilePreference,
    pub auto_fetch: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct DeviceView {
    pub device_id: String,
    pub name: String,
    pub platform: String,
    pub paired_at: u64,
    pub revoked: bool,
    pub revoked_at: Option<u64>,
    pub is_self: bool,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ApplyOutcome {
    Applied,
    Duplicate,
    Buffered,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct SyncReport {
    pub ops_self_to_other: usize,
    pub ops_other_to_self: usize,
    pub blobs_self_to_other: usize,
    pub blobs_other_to_self: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct VaultMeta {
    v: u32,
    vault_id: String,
    name: String,
    created_at: u64,
    device_name: String,
    platform: String,
    inviter: Option<DevicePublic>,
    inviter_name: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct TrustedDevice {
    device_id: String,
    signing_public: String,
    noise_public: String,
    name: String,
    platform: String,
    paired_at: u64,
    revoked_at: Option<u64>,
}

#[derive(Clone, Debug)]
struct Lww<T> {
    at: Hlc,
    value: T,
}

impl<T> Lww<T> {
    fn new(at: Hlc, value: T) -> Self {
        Self { at, value }
    }

    fn set(&mut self, at: &Hlc, value: T) {
        if at > &self.at {
            self.at = at.clone();
            self.value = value;
        }
    }
}

#[derive(Clone, Debug)]
struct FileState {
    content_hash: String,
    manifest_hash: String,
    size: u64,
    chunk_size: u32,
    name: Lww<String>,
    mime: Lww<String>,
    auto_category: Lww<Category>,
    auto_tags: Lww<BTreeSet<String>>,
    manual_category: Option<Lww<Option<Category>>>,
    manual_tags: BTreeMap<String, Lww<bool>>,
    starred: Lww<bool>,
    trashed: Lww<(bool, u64)>,
    added_at: Lww<u64>,
    origin_device: Lww<String>,
    origin_platform: Lww<String>,
    captured_at: Lww<Option<u64>>,
    auto_ruleset: Lww<u32>,
    origins: BTreeSet<String>,
}

impl FileState {
    fn new(added: &FileAdded, hlc: &Hlc, origin_device: &str) -> Result<Self> {
        ensure_hash(&added.content_hash, "content hash")?;
        ensure_hash(&added.manifest_hash, "manifest hash")?;
        if added.chunk_size == 0 {
            return Err(TroveError::InvalidData("chunk size must be > 0".into()));
        }
        let auto_tags = normalized_set(&added.auto_tags);
        Ok(Self {
            content_hash: added.content_hash.clone(),
            manifest_hash: added.manifest_hash.clone(),
            size: added.size,
            chunk_size: added.chunk_size,
            name: Lww::new(hlc.clone(), added.display_name.clone()),
            mime: Lww::new(hlc.clone(), added.mime.clone()),
            auto_category: Lww::new(hlc.clone(), added.auto_category),
            auto_tags: Lww::new(hlc.clone(), auto_tags),
            manual_category: None,
            manual_tags: BTreeMap::new(),
            starred: Lww::new(hlc.clone(), false),
            trashed: Lww::new(hlc.clone(), (false, 0)),
            added_at: Lww::new(hlc.clone(), hlc.millis),
            origin_device: Lww::new(hlc.clone(), origin_device.to_string()),
            origin_platform: Lww::new(hlc.clone(), added.origin_platform.clone()),
            captured_at: Lww::new(hlc.clone(), added.captured_at),
            auto_ruleset: Lww::new(hlc.clone(), added.ruleset_version),
            origins: BTreeSet::from([origin_device.to_string()]),
        })
    }

    fn apply_added(&mut self, added: &FileAdded, hlc: &Hlc, origin_device: &str) -> Result<()> {
        if self.size != added.size
            || self.manifest_hash != added.manifest_hash
            || self.chunk_size != added.chunk_size
        {
            return Err(TroveError::Conflict(
                "file.added conflicts with immutable content metadata".into(),
            ));
        }
        self.name.set(hlc, added.display_name.clone());
        self.mime.set(hlc, added.mime.clone());
        self.auto_category.set(hlc, added.auto_category);
        self.auto_tags.set(hlc, normalized_set(&added.auto_tags));
        self.added_at.set(hlc, hlc.millis);
        self.origin_device.set(hlc, origin_device.to_string());
        self.origin_platform.set(hlc, added.origin_platform.clone());
        self.captured_at.set(hlc, added.captured_at);
        self.auto_ruleset.set(hlc, added.ruleset_version);
        self.origins.insert(origin_device.to_string());
        Ok(())
    }

    fn set_manual_category(&mut self, at: Hlc, value: Option<Category>) {
        match &mut self.manual_category {
            Some(reg) => reg.set(&at, value),
            None => self.manual_category = Some(Lww::new(at, value)),
        }
    }

    fn set_manual_tag(&mut self, at: Hlc, tag: String, present: bool) {
        match self.manual_tags.get_mut(&tag) {
            Some(reg) => reg.set(&at, present),
            None => {
                self.manual_tags.insert(tag, Lww::new(at, present));
            }
        }
    }
}

fn normalized_set(tags: &[String]) -> BTreeSet<String> {
    tags.iter()
        .filter_map(|t| normalize_tag(t))
        .collect::<BTreeSet<_>>()
}

#[derive(Debug)]
pub struct Vault {
    dir: PathBuf,
    meta: VaultMeta,
    identity: Identity,
    clock: Hlc,
    store: BlobStore,
    ops_file: File,
    ops: Vec<LedgerOp>,
    heads: BTreeMap<String, u64>,
    hashes: BTreeMap<String, Vec<String>>,
    pending: BTreeMap<(String, u64), LedgerOp>,
    devices: BTreeMap<String, TrustedDevice>,
    revoked: BTreeSet<String>,
    files: BTreeMap<String, FileState>,
    policy: SyncPolicy,
    prefs: BTreeMap<String, FilePreference>,
    pending_invites: BTreeMap<String, u64>,
}

impl Vault {
    // ───────────────────────────── lifecycle ─────────────────────────────

    pub fn create(
        data_dir: impl AsRef<Path>,
        vault_name: &str,
        device_name: &str,
        platform: &str,
    ) -> Result<Self> {
        let dir = data_dir.as_ref().to_path_buf();
        fs::create_dir_all(&dir)?;
        let vault_json = dir.join("vault.json");
        if vault_json.exists() {
            return Err(TroveError::Conflict(
                "vault already exists in this directory".into(),
            ));
        }
        let now = now_millis();
        let identity = Identity::generate();
        write_identity(&dir.join("identity.json"), &identity)?;
        let meta = VaultMeta {
            v: PROTOCOL_VERSION,
            vault_id: random_hex(16),
            name: vault_name.to_string(),
            created_at: now,
            device_name: device_name.to_string(),
            platform: platform.to_string(),
            inviter: None,
            inviter_name: None,
        };
        write_json(&vault_json, &meta)?;
        let store = BlobStore::open(dir.join("blobs"))?;
        let ops_file = OpenOptions::new()
            .create(true)
            .append(true)
            .read(true)
            .open(dir.join("ops.bin"))?;

        let mut vault = Self {
            dir: dir.clone(),
            meta: meta.clone(),
            identity,
            clock: Hlc::zero(""),
            store,
            ops_file,
            ops: Vec::new(),
            heads: BTreeMap::new(),
            hashes: BTreeMap::new(),
            pending: BTreeMap::new(),
            devices: BTreeMap::new(),
            revoked: BTreeSet::new(),
            files: BTreeMap::new(),
            policy: SyncPolicy::default(),
            prefs: BTreeMap::new(),
            pending_invites: BTreeMap::new(),
        };
        vault.clock = Hlc::zero(&vault.identity.device_id);
        vault.add_self_device();
        vault.save_policy()?;
        vault.save_prefs()?;

        let paired = DevicePaired {
            device_id: vault.identity.device_id.clone(),
            signing_public: vault.identity.signing_public.clone(),
            noise_public: vault.identity.noise_public.clone(),
            name: device_name.to_string(),
            platform: platform.to_string(),
            paired_at: now,
        };
        vault.append_local(now, OpKind::DevicePaired(paired))?;
        Ok(vault)
    }

    /// Join an existing vault as a new device. The caller still needs the
    /// inviter (or another trusted device) to confirm this device's public keys
    /// with `pair_device`; sync will fail until that `device.paired` op exists.
    pub fn join(
        data_dir: impl AsRef<Path>,
        invite: &PairingInvite,
        device_name: &str,
        platform: &str,
        now_ms: u64,
    ) -> Result<Self> {
        invite.verify(now_ms)?;
        let dir = data_dir.as_ref().to_path_buf();
        fs::create_dir_all(&dir)?;
        let vault_json = dir.join("vault.json");
        if vault_json.exists() {
            return Err(TroveError::Conflict(
                "vault already exists in this directory".into(),
            ));
        }
        let identity = Identity::generate();
        write_identity(&dir.join("identity.json"), &identity)?;
        let inviter = invite.inviter_public();
        inviter.validate()?;
        let meta = VaultMeta {
            v: PROTOCOL_VERSION,
            vault_id: invite.vault.clone(),
            name: invite.vault_name.clone(),
            created_at: now_ms,
            device_name: device_name.to_string(),
            platform: platform.to_string(),
            inviter: Some(inviter.clone()),
            inviter_name: Some(invite.inviter_name.clone()),
        };
        write_json(&vault_json, &meta)?;
        let store = BlobStore::open(dir.join("blobs"))?;
        let ops_file = OpenOptions::new()
            .create(true)
            .append(true)
            .read(true)
            .open(dir.join("ops.bin"))?;
        let mut vault = Self {
            dir,
            meta,
            identity,
            clock: Hlc::zero(""),
            store,
            ops_file,
            ops: Vec::new(),
            heads: BTreeMap::new(),
            hashes: BTreeMap::new(),
            pending: BTreeMap::new(),
            devices: BTreeMap::new(),
            revoked: BTreeSet::new(),
            files: BTreeMap::new(),
            policy: SyncPolicy::default(),
            prefs: BTreeMap::new(),
            pending_invites: BTreeMap::new(),
        };
        vault.clock = Hlc::zero(&vault.identity.device_id);
        vault.add_self_device();
        vault.devices.insert(
            inviter.device_id.clone(),
            TrustedDevice {
                device_id: inviter.device_id,
                signing_public: inviter.signing_public,
                noise_public: inviter.noise_public,
                name: invite.inviter_name.clone(),
                platform: "unknown".into(),
                paired_at: now_ms,
                revoked_at: None,
            },
        );
        vault.save_policy()?;
        vault.save_prefs()?;
        Ok(vault)
    }

    pub fn open(data_dir: impl AsRef<Path>) -> Result<Self> {
        let dir = data_dir.as_ref().to_path_buf();
        let meta: VaultMeta = read_json(&dir.join("vault.json"))?;
        let identity = read_identity(&dir.join("identity.json"))?;
        let store = BlobStore::open(dir.join("blobs"))?;
        let ops_file = OpenOptions::new()
            .create(true)
            .append(true)
            .read(true)
            .open(dir.join("ops.bin"))?;
        let policy: SyncPolicy = read_json_optional(&dir.join("policy.json"))?.unwrap_or_default();
        let prefs: BTreeMap<String, FilePreference> =
            read_json_optional(&dir.join("prefs.json"))?.unwrap_or_default();
        let pending_invites: BTreeMap<String, u64> =
            read_json_optional(&dir.join("pending_invites.json"))?.unwrap_or_default();
        let mut vault = Self {
            dir: dir.clone(),
            meta: meta.clone(),
            identity: identity.clone(),
            clock: Hlc::zero(&identity.device_id),
            store,
            ops_file,
            ops: Vec::new(),
            heads: BTreeMap::new(),
            hashes: BTreeMap::new(),
            pending: BTreeMap::new(),
            devices: BTreeMap::new(),
            revoked: BTreeSet::new(),
            files: BTreeMap::new(),
            policy,
            prefs,
            pending_invites,
        };
        vault.add_self_device();
        if let Some(inviter) = &meta.inviter {
            vault
                .devices
                .entry(inviter.device_id.clone())
                .or_insert(TrustedDevice {
                    device_id: inviter.device_id.clone(),
                    signing_public: inviter.signing_public.clone(),
                    noise_public: inviter.noise_public.clone(),
                    name: meta
                        .inviter_name
                        .clone()
                        .unwrap_or_else(|| "Inviter".into()),
                    platform: "unknown".into(),
                    paired_at: meta.created_at,
                    revoked_at: None,
                });
        }
        let loaded = read_ops_file(&dir.join("ops.bin"))?;
        for op in loaded {
            let head = vault.heads.get(&op.device).copied().unwrap_or(0);
            if op.seq > 0 && op.seq <= head {
                // Duplicate frame (e.g. two overlapping sync sessions appended the
                // same remote op). Idempotent only if it hashes to the stored op;
                // skip before envelope verification so duplicates of a later-revoked
                // device do not fail the replay.
                let existing = vault
                    .hashes
                    .get(&op.device)
                    .and_then(|v| v.get((op.seq - 1) as usize));
                if existing == Some(&op.op_hash()?) {
                    continue;
                }
            }
            vault.verify_envelope(&op)?;
            let head = vault.heads.get(&op.device).copied().unwrap_or(0);
            if op.seq <= head {
                return Err(TroveError::Auth(format!(
                    "equivocating op from {} at seq {}",
                    op.device, op.seq
                )));
            }
            vault.apply_chain_op(&op, false)?;
        }
        Ok(vault)
    }

    fn add_self_device(&mut self) {
        self.devices.insert(
            self.identity.device_id.clone(),
            TrustedDevice {
                device_id: self.identity.device_id.clone(),
                signing_public: self.identity.signing_public.clone(),
                noise_public: self.identity.noise_public.clone(),
                name: self.meta.device_name.clone(),
                platform: self.meta.platform.clone(),
                paired_at: self.meta.created_at,
                revoked_at: None,
            },
        );
    }

    // ───────────────────────────── accessors ─────────────────────────────

    pub fn vault_id(&self) -> &str {
        &self.meta.vault_id
    }

    pub fn vault_name(&self) -> &str {
        &self.meta.name
    }

    pub fn data_dir(&self) -> &Path {
        &self.dir
    }

    pub fn self_device_id(&self) -> &str {
        &self.identity.device_id
    }

    pub fn self_device_name(&self) -> &str {
        &self.meta.device_name
    }

    pub fn self_platform(&self) -> &str {
        &self.meta.platform
    }

    pub fn identity(&self) -> &Identity {
        &self.identity
    }

    /// Public identity of the device that invited this device (the Hub for a
    /// Hub-paired vault), used to pin the Noise peer during sync.
    pub fn inviter(&self) -> Option<&DevicePublic> {
        self.meta.inviter.as_ref()
    }

    /// Noise static public key for a trusted, non-revoked device id, used to
    /// pin a direct LAN peer before the handshake completes.
    pub fn device_noise_public(&self, device_id: &str) -> Option<String> {
        self.devices
            .get(device_id)
            .filter(|d| d.revoked_at.is_none() && !self.revoked.contains(&d.device_id))
            .map(|d| d.noise_public.clone())
    }

    /// Signing public key for a trusted, non-revoked device id, used to verify
    /// signed LAN announcements (new-file notifications).
    pub fn device_signing_public(&self, device_id: &str) -> Option<String> {
        self.devices
            .get(device_id)
            .filter(|d| d.revoked_at.is_none() && !self.revoked.contains(&d.device_id))
            .map(|d| d.signing_public.clone())
    }

    /// Resolve an authenticated Noise static key to a trusted, non-revoked
    /// device id. Returns None for unknown or revoked devices.
    pub fn device_id_for_noise_key(&self, noise_public_hex: &str) -> Option<String> {
        self.devices
            .values()
            .find(|d| {
                d.noise_public.eq_ignore_ascii_case(noise_public_hex)
                    && d.revoked_at.is_none()
                    && !self.revoked.contains(&d.device_id)
            })
            .map(|d| d.device_id.clone())
    }

    pub fn policy(&self) -> &SyncPolicy {
        &self.policy
    }

    pub fn set_policy(&mut self, policy: SyncPolicy) -> Result<()> {
        self.policy = policy;
        self.save_policy()
    }

    pub fn file_preference(&self, hash: &str) -> FilePreference {
        self.prefs
            .get(hash)
            .copied()
            .unwrap_or(FilePreference::Default)
    }

    pub fn devices(&self) -> Vec<DeviceView> {
        self.devices
            .values()
            .map(|d| DeviceView {
                device_id: d.device_id.clone(),
                name: d.name.clone(),
                platform: d.platform.clone(),
                paired_at: d.paired_at,
                revoked: d.revoked_at.is_some() || self.revoked.contains(&d.device_id),
                revoked_at: d.revoked_at,
                is_self: d.device_id == self.identity.device_id,
            })
            .collect()
    }

    pub fn list_files(&self, include_trashed: bool) -> Vec<FileView> {
        self.files
            .values()
            .filter(|state| include_trashed || !state.trashed.value.0)
            .map(|state| self.view_of(state))
            .collect()
    }

    pub fn get_file(&self, content_hash: &str) -> Option<FileView> {
        self.files
            .get(content_hash)
            .map(|state| self.view_of(state))
    }

    pub fn has_blob(&self, content_hash: &str) -> bool {
        self.store.has_blob(content_hash)
    }

    fn view_of(&self, state: &FileState) -> FileView {
        let auto_tags: Vec<String> = state.auto_tags.value.iter().cloned().collect();
        let mut effective: BTreeSet<String> = BTreeSet::new();
        for tag in &state.auto_tags.value {
            let hidden = state
                .manual_tags
                .get(tag)
                .map(|reg| !reg.value)
                .unwrap_or(false);
            if !hidden {
                effective.insert(tag.clone());
            }
        }
        for (tag, reg) in &state.manual_tags {
            if reg.value {
                effective.insert(tag.clone());
            }
        }
        let manual_category = state.manual_category.as_ref().and_then(|reg| reg.value);
        let category = manual_category.unwrap_or(state.auto_category.value);
        let preference = self.file_preference(&state.content_hash);
        let trashed = state.trashed.value.0;
        let auto_fetch = should_auto_fetch(&self.policy, preference, state.size, category, trashed);
        FileView {
            content_hash: state.content_hash.clone(),
            manifest_hash: state.manifest_hash.clone(),
            size: state.size,
            chunk_size: state.chunk_size,
            name: state.name.value.clone(),
            mime: state.mime.value.clone(),
            category,
            auto_category: state.auto_category.value,
            manual_category,
            auto_tags,
            tags: effective.into_iter().collect(),
            starred: state.starred.value,
            trashed,
            trashed_at: if trashed {
                Some(state.trashed.value.1)
            } else {
                None
            },
            origin_device: state.origin_device.value.clone(),
            origin_platform: state.origin_platform.value.clone(),
            added_at: state.added_at.value,
            captured_at: state.captured_at.value,
            local_available: self.store.has_blob(&state.content_hash),
            preference,
            auto_fetch,
        }
    }

    // ───────────────────────────── pairing / trust ─────────────────────────────

    pub fn create_invite(&mut self, now_ms: u64, ttl_ms: u64) -> Result<PairingInvite> {
        let ttl = if ttl_ms == 0 {
            INVITE_DEFAULT_TTL_MS
        } else {
            ttl_ms
        };
        self.pending_invites.retain(|_, exp| *exp > now_ms);
        let invite = PairingInvite::create(
            &self.identity,
            &self.meta.device_name,
            &self.meta.vault_id,
            &self.meta.name,
            now_ms,
            ttl,
        )?;
        self.pending_invites
            .insert(invite.nonce.clone(), invite.expires_at);
        self.save_pending_invites()?;
        Ok(invite)
    }

    pub fn pending_invite_valid(&mut self, invite_nonce: &str, now_ms: u64) -> bool {
        self.pending_invites.retain(|_, exp| *exp > now_ms);
        self.pending_invites.contains_key(invite_nonce)
    }

    pub fn pair_device(
        &mut self,
        invite_nonce: &str,
        device: DevicePublic,
        name: &str,
        platform: &str,
        now_ms: u64,
    ) -> Result<DeviceView> {
        let expires = self
            .pending_invites
            .get(invite_nonce)
            .copied()
            .ok_or_else(|| TroveError::Auth("unknown or already-used pairing invite".into()))?;
        if expires <= now_ms {
            self.pending_invites.remove(invite_nonce);
            return Err(TroveError::Auth("pairing invite has expired".into()));
        }
        device.validate()?;
        if device.device_id == self.identity.device_id {
            return Err(TroveError::InvalidData(
                "cannot pair this device with itself".into(),
            ));
        }
        if self.revoked.contains(&device.device_id) {
            return Err(TroveError::Revoked(device.device_id));
        }
        let paired_at = now_ms;
        let op = self.append_local(
            now_ms,
            OpKind::DevicePaired(DevicePaired {
                device_id: device.device_id.clone(),
                signing_public: device.signing_public,
                noise_public: device.noise_public,
                name: name.to_string(),
                platform: platform.to_string(),
                paired_at,
            }),
        )?;
        let _ = op;
        self.pending_invites.remove(invite_nonce);
        self.save_pending_invites()?;
        Ok(self
            .devices
            .get(&device.device_id)
            .map(|d| DeviceView {
                device_id: d.device_id.clone(),
                name: d.name.clone(),
                platform: d.platform.clone(),
                paired_at: d.paired_at,
                revoked: d.revoked_at.is_some(),
                revoked_at: d.revoked_at,
                is_self: false,
            })
            .expect("paired device recorded"))
    }

    pub fn revoke_device(&mut self, device_id: &str, reason: &str, now_ms: u64) -> Result<()> {
        if device_id == self.identity.device_id {
            return Err(TroveError::Conflict(
                "refusing to revoke this device locally".into(),
            ));
        }
        if !self.devices.contains_key(device_id) {
            return Err(TroveError::NotFound(format!("device {device_id}")));
        }
        self.append_local(
            now_ms,
            OpKind::DeviceRevoked {
                device_id: device_id.to_string(),
                reason: reason.to_string(),
                at: now_ms,
            },
        )?;
        Ok(())
    }

    pub fn is_trusted(&self, device_id: &str) -> bool {
        self.devices.contains_key(device_id) && !self.revoked.contains(device_id)
    }

    /// Build a signed roster of currently trusted devices to hand to a newly
    /// paired device over the authenticated pairing channel.
    pub fn trust_bundle(&self, now_ms: u64) -> Result<TrustBundle> {
        let devices = self
            .devices
            .values()
            .filter(|d| d.revoked_at.is_none() && !self.revoked.contains(&d.device_id))
            .map(|d| DevicePaired {
                device_id: d.device_id.clone(),
                signing_public: d.signing_public.clone(),
                noise_public: d.noise_public.clone(),
                name: d.name.clone(),
                platform: d.platform.clone(),
                paired_at: d.paired_at,
            })
            .collect();
        TrustBundle::create(&self.identity, &self.meta.vault_id, devices, now_ms)
    }

    /// Accept a trust roster from an already-trusted device (or the inviter
    /// recorded at join time). This lets a new device verify ops from devices
    /// it has never directly met.
    pub fn apply_trust_bundle(&mut self, bundle: &TrustBundle) -> Result<()> {
        let issuer = self
            .devices
            .get(&bundle.issued_by)
            .filter(|d| d.revoked_at.is_none() && !self.revoked.contains(&d.device_id))
            .ok_or_else(|| TroveError::NotTrusted(bundle.issued_by.clone()))?;
        bundle.verify(&self.meta.vault_id, &issuer.signing_public)?;
        for paired in &bundle.devices {
            let public = device_public_from_paired(paired)?;
            if self.revoked.contains(&public.device_id) {
                continue;
            }
            if let Some(existing) = self.devices.get(&public.device_id) {
                if existing.signing_public != public.signing_public
                    || existing.noise_public != public.noise_public
                {
                    return Err(TroveError::Auth(format!(
                        "trust bundle tried to change keys for {}",
                        public.device_id
                    )));
                }
                if let Some(existing) = self.devices.get_mut(&public.device_id) {
                    existing.name = paired.name.clone();
                    existing.platform = paired.platform.clone();
                }
            } else {
                self.devices.insert(
                    public.device_id.clone(),
                    TrustedDevice {
                        device_id: public.device_id,
                        signing_public: public.signing_public,
                        noise_public: public.noise_public,
                        name: paired.name.clone(),
                        platform: paired.platform.clone(),
                        paired_at: paired.paired_at,
                        revoked_at: None,
                    },
                );
            }
        }
        Ok(())
    }

    // ───────────────────────────── ingest and edits ─────────────────────────────

    pub fn import_file(
        &mut self,
        path: impl AsRef<Path>,
        platform: &str,
        signals: Option<IngestSignals>,
    ) -> Result<FileView> {
        let path = path.as_ref();
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| TroveError::InvalidData("file has no displayable name".into()))?
            .to_string();
        self.import_file_as(path, &name, platform, signals)
    }

    /// Import a file from disk while keeping a caller-supplied display name
    /// (used by web uploads that stream into a random temp file and native
    /// share extensions staging into an inbox).
    pub fn import_file_as(
        &mut self,
        path: impl AsRef<Path>,
        display_name: &str,
        platform: &str,
        signals: Option<IngestSignals>,
    ) -> Result<FileView> {
        let file = File::open(path.as_ref())?;
        self.import_reader_named(
            file,
            display_name,
            platform,
            signals.unwrap_or_default(),
            &[],
        )
    }

    pub fn import_bytes(
        &mut self,
        display_name: &str,
        bytes: &[u8],
        platform: &str,
        signals: Option<IngestSignals>,
    ) -> Result<FileView> {
        self.import_reader_named(
            Cursor::new(bytes),
            display_name,
            platform,
            signals.unwrap_or_default(),
            &[],
        )
    }

    /// Import shared text or a shared link as a small note file: a single
    /// http(s) URL becomes a Markdown link note (auto-tag `link`), everything
    /// else a plain-text note. `subject` is the share title when the platform
    /// supplies one (page title, note title).
    pub fn import_shared_text(
        &mut self,
        text: &str,
        subject: Option<&str>,
        platform: &str,
    ) -> Result<FileView> {
        let note = shared_text_file(text, subject)
            .ok_or_else(|| TroveError::InvalidData("shared text is empty".into()))?;
        let extra_tags: &[&str] = if note.is_link { &["link"] } else { &[] };
        self.import_reader_named(
            Cursor::new(note.content),
            &note.display_name,
            platform,
            IngestSignals::default(),
            extra_tags,
        )
    }

    fn import_reader_named<R: Read>(
        &mut self,
        reader: R,
        display_name: &str,
        platform: &str,
        signals: IngestSignals,
        extra_auto_tags: &[&str],
    ) -> Result<FileView> {
        let mut classification = classify(display_name, None, &signals);
        for raw in extra_auto_tags {
            if let Some(tag) = normalize_tag(raw) {
                if !classification.auto_tags.contains(&tag) {
                    classification.auto_tags.push(tag);
                }
            }
        }
        classification.auto_tags.sort();
        classification.auto_tags.dedup();
        let imported = self.store.import_reader(reader)?;
        if imported.manifest.chunk_size != CHUNK_SIZE {
            return Err(TroveError::InvalidData("unexpected chunk size".into()));
        }
        let added = FileAdded {
            content_hash: imported.content_hash.clone(),
            manifest_hash: imported.manifest_hash.clone(),
            chunk_size: imported.manifest.chunk_size,
            size: imported.manifest.size,
            mime: classification.mime,
            display_name: display_name.to_string(),
            captured_at: signals.captured_at,
            origin_platform: platform.to_string(),
            width: signals.width,
            height: signals.height,
            has_camera_exif: signals.has_camera_exif,
            duration_ms: signals.duration_ms,
            auto_category: classification.category,
            auto_tags: classification.auto_tags,
            ruleset_version: RULESET_VERSION,
        };
        let _ = self.append_local(now_millis(), OpKind::FileAdded(added))?;
        self.get_file(&imported.content_hash)
            .ok_or_else(|| TroveError::NotFound("imported file".into()))
    }

    pub fn rename_file(&mut self, content_hash: &str, name: &str) -> Result<()> {
        if name.trim().is_empty() {
            return Err(TroveError::InvalidData("name cannot be empty".into()));
        }
        self.require_file(content_hash)?;
        self.append_local(
            now_millis(),
            OpKind::FileRenamed {
                content_hash: content_hash.to_string(),
                name: name.trim().to_string(),
            },
        )?;
        Ok(())
    }

    pub fn set_tag(&mut self, content_hash: &str, raw_tag: &str, present: bool) -> Result<()> {
        let tag = normalize_tag(raw_tag)
            .ok_or_else(|| TroveError::InvalidData("tag is empty or too long".into()))?;
        self.require_file(content_hash)?;
        self.append_local(
            now_millis(),
            OpKind::FileTagSet {
                content_hash: content_hash.to_string(),
                tag,
                present,
            },
        )?;
        Ok(())
    }

    pub fn set_manual_category(&mut self, content_hash: &str, category: Category) -> Result<()> {
        self.require_file(content_hash)?;
        self.append_local(
            now_millis(),
            OpKind::FileCategorySet {
                content_hash: content_hash.to_string(),
                category: Some(category),
            },
        )?;
        Ok(())
    }

    pub fn clear_manual_category(&mut self, content_hash: &str) -> Result<()> {
        self.require_file(content_hash)?;
        self.append_local(
            now_millis(),
            OpKind::FileCategorySet {
                content_hash: content_hash.to_string(),
                category: None,
            },
        )?;
        Ok(())
    }

    pub fn reclassify_file(
        &mut self,
        content_hash: &str,
        auto_category: Category,
        auto_tags: &[String],
    ) -> Result<()> {
        self.require_file(content_hash)?;
        let tags: Vec<String> = normalized_set(auto_tags).into_iter().collect();
        self.append_local(
            now_millis(),
            OpKind::FileReclassified {
                content_hash: content_hash.to_string(),
                auto_category,
                auto_tags: tags,
                ruleset_version: RULESET_VERSION,
            },
        )?;
        Ok(())
    }

    pub fn set_starred(&mut self, content_hash: &str, starred: bool) -> Result<()> {
        self.require_file(content_hash)?;
        self.append_local(
            now_millis(),
            OpKind::FileStarSet {
                content_hash: content_hash.to_string(),
                starred,
            },
        )?;
        Ok(())
    }

    pub fn set_trashed(&mut self, content_hash: &str, trashed: bool) -> Result<()> {
        self.require_file(content_hash)?;
        self.append_local(
            now_millis(),
            OpKind::FileTrashed {
                content_hash: content_hash.to_string(),
                trashed,
                at: now_millis(),
            },
        )?;
        Ok(())
    }

    fn require_file(&self, content_hash: &str) -> Result<()> {
        if self.files.contains_key(content_hash) {
            Ok(())
        } else {
            Err(TroveError::NotFound(format!("file {content_hash}")))
        }
    }

    // ───────────────────────────── selective sync / blobs ─────────────────────────────

    pub fn should_auto_fetch(&self, content_hash: &str) -> bool {
        self.files
            .get(content_hash)
            .map(|s| {
                let view = self.view_of(s);
                view.auto_fetch
            })
            .unwrap_or(false)
    }

    pub fn set_file_preference(&mut self, content_hash: &str, pref: FilePreference) -> Result<()> {
        self.require_file(content_hash)?;
        if pref == FilePreference::Default {
            self.prefs.remove(content_hash);
        } else {
            self.prefs.insert(content_hash.to_string(), pref);
        }
        self.save_prefs()
    }

    pub fn pin_file(&mut self, content_hash: &str) -> Result<()> {
        self.set_file_preference(content_hash, FilePreference::Pin)
    }

    pub fn unpin_file(&mut self, content_hash: &str) -> Result<()> {
        self.set_file_preference(content_hash, FilePreference::Default)
    }

    pub fn set_never_auto(&mut self, content_hash: &str) -> Result<()> {
        self.set_file_preference(content_hash, FilePreference::NeverAuto)
    }

    pub fn clear_file_preference(&mut self, content_hash: &str) -> Result<()> {
        self.set_file_preference(content_hash, FilePreference::Default)
    }

    /// Remove local bytes only. The ledger entry and manifests remain, so the
    /// file is shown as available elsewhere and can be fetched again later.
    pub fn remove_local_copy(&mut self, content_hash: &str) -> Result<bool> {
        self.require_file(content_hash)?;
        if self.file_preference(content_hash) == FilePreference::Pin {
            return Err(TroveError::Pinned(content_hash.to_string()));
        }
        self.store.remove_blob(content_hash)
    }

    pub fn export_file(&self, content_hash: &str, destination: impl AsRef<Path>) -> Result<()> {
        self.require_file(content_hash)?;
        self.store.export_blob(content_hash, destination.as_ref())
    }

    pub fn read_blob(&self, content_hash: &str) -> Result<Vec<u8>> {
        self.store.read_blob(content_hash)
    }

    /// Path of a complete local blob, for callers that stream it (Hub downloads,
    /// native share/export) without loading it into memory.
    pub fn local_blob_path(&self, content_hash: &str) -> Result<PathBuf> {
        self.store.blob_path(content_hash)
    }

    /// Files whose bytes this device wants from a peer: policy/pin says fetch,
    /// and the local blob is not present. Trashed files are always excluded.
    pub fn wanted_blobs(&self) -> Vec<WantedBlob> {
        self.files
            .values()
            .filter_map(|state| {
                let view = self.view_of(state);
                if view.auto_fetch && !view.local_available {
                    Some(WantedBlob {
                        content_hash: state.content_hash.clone(),
                        manifest_hash: state.manifest_hash.clone(),
                    })
                } else {
                    None
                }
            })
            .collect()
    }

    pub fn manifest_for(&self, content_hash: &str) -> Result<Manifest> {
        let state = self
            .files
            .get(content_hash)
            .ok_or_else(|| TroveError::NotFound(format!("file {content_hash}")))?;
        let manifest = self.store.get_manifest(&state.manifest_hash)?;
        if manifest.content_hash != content_hash || manifest.chunk_size != state.chunk_size {
            return Err(TroveError::Auth(
                "manifest does not match file metadata".into(),
            ));
        }
        Ok(manifest)
    }

    pub fn read_blob_chunk(&self, manifest: &Manifest, index: u32) -> Result<Vec<u8>> {
        self.store.read_chunk(manifest, index)
    }

    /// Validate an incoming manifest against ledger metadata, then persist it.
    pub fn accept_incoming_manifest(&mut self, manifest: &Manifest) -> Result<()> {
        manifest.verify_structure()?;
        let state = self.files.get(&manifest.content_hash).ok_or_else(|| {
            TroveError::NotFound(format!("file metadata {}", manifest.content_hash))
        })?;
        if manifest.content_hash != state.content_hash
            || manifest.chunk_size != state.chunk_size
            || manifest.hash()? != state.manifest_hash
        {
            return Err(TroveError::Auth(
                "incoming manifest does not match the ledger".into(),
            ));
        }
        self.store.put_manifest(manifest)?;
        Ok(())
    }

    pub fn accept_incoming_chunk(
        &mut self,
        manifest: &Manifest,
        index: u32,
        data: &[u8],
    ) -> Result<()> {
        let state = self.files.get(&manifest.content_hash).ok_or_else(|| {
            TroveError::NotFound(format!("file metadata {}", manifest.content_hash))
        })?;
        if manifest.hash()? != state.manifest_hash {
            return Err(TroveError::Auth(
                "chunk manifest does not match the ledger".into(),
            ));
        }
        self.store.store_partial_chunk(manifest, index, data)
    }

    pub fn finish_incoming_blob(&mut self, manifest: &Manifest) -> Result<()> {
        let state = self.files.get(&manifest.content_hash).ok_or_else(|| {
            TroveError::NotFound(format!("file metadata {}", manifest.content_hash))
        })?;
        if manifest.hash()? != state.manifest_hash {
            return Err(TroveError::Auth(
                "manifest does not match the ledger".into(),
            ));
        }
        self.store.finalize_partial(manifest)?;
        Ok(())
    }

    /// Manually pull a file from another vault regardless of policy/preferences.
    pub fn fetch_file(&mut self, source: &Vault, content_hash: &str) -> Result<()> {
        if !self.files.contains_key(content_hash) {
            return Err(TroveError::NotFound(format!(
                "file metadata {content_hash}"
            )));
        }
        self.install_blob_from(source, content_hash)
    }

    fn install_blob_from(&mut self, source: &Vault, content_hash: &str) -> Result<()> {
        let source_state = source
            .files
            .get(content_hash)
            .ok_or_else(|| TroveError::NotFound(format!("file {content_hash}")))?;
        if !source.store.has_blob(content_hash) {
            return Err(TroveError::NotFound(format!(
                "blob {content_hash} on source"
            )));
        }
        let manifest = source.store.get_manifest(&source_state.manifest_hash)?;
        if manifest.content_hash != content_hash || manifest.chunk_size != CHUNK_SIZE {
            return Err(TroveError::Auth(
                "source manifest does not match file".into(),
            ));
        }
        let src_path = source.store.blob_path(content_hash)?;
        let reader = File::open(src_path)?;
        let imported = self.store.import_reader(reader)?;
        if imported.content_hash != content_hash
            || imported.manifest_hash != source_state.manifest_hash
        {
            return Err(TroveError::Auth(
                "transferred blob failed hash/manifest verification".into(),
            ));
        }
        Ok(())
    }

    // ───────────────────────────── ledger / sync ─────────────────────────────

    pub fn vector_clock(&self) -> BTreeMap<String, u64> {
        self.heads.clone()
    }

    pub fn op_count(&self) -> usize {
        self.ops.len()
    }

    /// Ops the peer is missing, ordered by HLC. Per-device sequences stay in
    /// order because each device's HLCs are monotonic.
    pub fn ops_missing(&self, peer_clock: &BTreeMap<String, u64>) -> Vec<LedgerOp> {
        let mut missing: Vec<LedgerOp> = self
            .ops
            .iter()
            .filter(|op| op.seq > peer_clock.get(&op.device).copied().unwrap_or(0))
            .cloned()
            .collect();
        missing.sort_by(|a, b| {
            a.hlc
                .cmp(&b.hlc)
                .then(a.device.cmp(&b.device))
                .then(a.seq.cmp(&b.seq))
        });
        missing
    }

    /// Apply an op received from a peer, buffering gaps until predecessors
    /// arrive. Duplicate ops are idempotent; equivocation at the same sequence
    /// number is rejected.
    pub fn apply_remote(&mut self, op: LedgerOp) -> Result<ApplyOutcome> {
        self.verify_envelope(&op)?;
        let head = self.heads.get(&op.device).copied().unwrap_or(0);
        if op.seq <= head {
            let existing = self
                .hashes
                .get(&op.device)
                .and_then(|v| v.get((op.seq - 1) as usize));
            let hash = op.op_hash()?;
            if existing == Some(&hash) {
                return Ok(ApplyOutcome::Duplicate);
            }
            return Err(TroveError::Auth(format!(
                "equivocating op from {} at seq {}",
                op.device, op.seq
            )));
        }
        if op.seq > head + 1 {
            self.pending
                .entry((op.device.clone(), op.seq))
                .or_insert(op);
            return Ok(ApplyOutcome::Buffered);
        }
        self.apply_chain_op(&op, true)?;
        self.drain_pending(&op.device)?;
        Ok(ApplyOutcome::Applied)
    }

    /// In-process sync used by tests, the CLI demo, and later the transport
    /// shells: exchange missing ledger ops until both vector clocks match, then
    /// copy blobs each side is willing to fetch automatically.
    pub fn sync_with(&mut self, other: &mut Vault) -> Result<SyncReport> {
        if self.revoked.contains(other.self_device_id())
            || other.revoked.contains(self.self_device_id())
        {
            return Err(TroveError::Revoked(
                "one of the peers has revoked the other".into(),
            ));
        }
        let mut report = SyncReport::default();
        for _ in 0..64 {
            let a_missing = self.ops_missing(&other.vector_clock());
            let b_missing = other.ops_missing(&self.vector_clock());
            if a_missing.is_empty() && b_missing.is_empty() {
                break;
            }
            for op in a_missing {
                other.apply_remote(op)?;
                report.ops_self_to_other += 1;
            }
            for op in b_missing {
                self.apply_remote(op)?;
                report.ops_other_to_self += 1;
            }
        }
        if self.vector_clock() != other.vector_clock() {
            return Err(TroveError::Conflict("ledger did not converge".into()));
        }

        let hashes: BTreeSet<String> = self
            .files
            .keys()
            .chain(other.files.keys())
            .cloned()
            .collect();
        for hash in hashes {
            if self.files.contains_key(&hash)
                && other.files.contains_key(&hash)
                && self.store.has_blob(&hash)
                && !other.store.has_blob(&hash)
                && other.should_auto_fetch(&hash)
            {
                other.install_blob_from(self, &hash)?;
                report.blobs_self_to_other += 1;
            }
            if self.files.contains_key(&hash)
                && other.files.contains_key(&hash)
                && other.store.has_blob(&hash)
                && !self.store.has_blob(&hash)
                && self.should_auto_fetch(&hash)
            {
                self.install_blob_from(other, &hash)?;
                report.blobs_other_to_self += 1;
            }
        }
        Ok(report)
    }

    fn require_not_revoked_self(&self) -> Result<()> {
        if self.revoked.contains(&self.identity.device_id) {
            return Err(TroveError::Revoked(self.identity.device_id.clone()));
        }
        Ok(())
    }

    fn append_local(&mut self, now_ms: u64, kind: OpKind) -> Result<LedgerOp> {
        self.require_not_revoked_self()?;
        let device = self.identity.device_id.clone();
        let seq = self.heads.get(&device).copied().unwrap_or(0) + 1;
        let prev = self.hashes.get(&device).and_then(|v| v.last().cloned());
        let hlc = self.clock.next(now_ms);
        let op = LedgerOp::new_signed(&self.identity, &self.meta.vault_id, seq, prev, hlc, kind)?;
        self.apply_kind(&op)?;
        self.record_op(&op, true)?;
        Ok(op)
    }

    fn record_op(&mut self, op: &LedgerOp, persist: bool) -> Result<()> {
        let hash = op.op_hash()?;
        self.heads.insert(op.device.clone(), op.seq);
        self.hashes.entry(op.device.clone()).or_default().push(hash);
        self.ops.push(op.clone());
        self.clock.observe(&op.hlc);
        if persist {
            write_op_frame(&mut self.ops_file, op)?;
        }
        Ok(())
    }

    fn apply_chain_op(&mut self, op: &LedgerOp, persist: bool) -> Result<()> {
        let expected_prev = self.hashes.get(&op.device).and_then(|v| v.last().cloned());
        if op.prev != expected_prev {
            return Err(TroveError::Auth(format!(
                "op chain discontinuity from {} at seq {}",
                op.device, op.seq
            )));
        }
        self.apply_kind(op)?;
        self.record_op(op, persist)?;
        Ok(())
    }

    fn drain_pending(&mut self, device: &str) -> Result<()> {
        loop {
            let next = self.heads.get(device).copied().unwrap_or(0) + 1;
            let Some(op) = self.pending.remove(&(device.to_string(), next)) else {
                break;
            };
            self.apply_chain_op(&op, true)?;
        }
        Ok(())
    }

    fn verify_envelope(&self, op: &LedgerOp) -> Result<()> {
        if op.v != PROTOCOL_VERSION {
            return Err(TroveError::Unsupported(format!(
                "op protocol version {}",
                op.v
            )));
        }
        if op.vault != self.meta.vault_id {
            return Err(TroveError::Auth("op belongs to a different vault".into()));
        }
        if op.seq == 0 {
            return Err(TroveError::InvalidData("op seq must start at 1".into()));
        }
        if self.revoked.contains(&op.device) {
            return Err(TroveError::Revoked(op.device.clone()));
        }
        let device = self
            .devices
            .get(&op.device)
            .ok_or_else(|| TroveError::NotTrusted(op.device.clone()))?;
        if device.revoked_at.is_some() {
            return Err(TroveError::Revoked(op.device.clone()));
        }
        op.verify_signature(&device.signing_public)
    }

    fn apply_kind(&mut self, op: &LedgerOp) -> Result<()> {
        match &op.kind {
            OpKind::DevicePaired(paired) => {
                let public = device_public_from_paired(paired)?;
                if self.revoked.contains(&public.device_id) {
                    return Err(TroveError::Revoked(public.device_id));
                }
                if let Some(existing) = self.devices.get(&public.device_id) {
                    if existing.signing_public != public.signing_public
                        || existing.noise_public != public.noise_public
                    {
                        return Err(TroveError::Auth(format!(
                            "device {} tried to change its public keys",
                            public.device_id
                        )));
                    }
                    let existing = self.devices.get_mut(&public.device_id).unwrap();
                    existing.name = paired.name.clone();
                    existing.platform = paired.platform.clone();
                } else {
                    self.devices.insert(
                        public.device_id.clone(),
                        TrustedDevice {
                            device_id: public.device_id,
                            signing_public: public.signing_public,
                            noise_public: public.noise_public,
                            name: paired.name.clone(),
                            platform: paired.platform.clone(),
                            paired_at: paired.paired_at,
                            revoked_at: None,
                        },
                    );
                }
            }
            OpKind::DeviceRevoked {
                device_id,
                reason: _,
                at,
            } => {
                if device_id == &op.device {
                    return Err(TroveError::Conflict(
                        "a device cannot revoke itself in the same op".into(),
                    ));
                }
                let device = self
                    .devices
                    .get_mut(device_id)
                    .ok_or_else(|| TroveError::NotFound(format!("device {device_id}")))?;
                if device.revoked_at.is_none() {
                    device.revoked_at = Some(*at);
                }
                self.revoked.insert(device_id.clone());
            }
            OpKind::FileAdded(added) => {
                ensure_hash(&added.content_hash, "content hash")?;
                ensure_hash(&added.manifest_hash, "manifest hash")?;
                if added.chunk_size != CHUNK_SIZE {
                    return Err(TroveError::InvalidData(format!(
                        "unsupported chunk size {}",
                        added.chunk_size
                    )));
                }
                if let Some(state) = self.files.get_mut(&added.content_hash) {
                    state.apply_added(added, &op.hlc, &op.device)?;
                } else {
                    let state = FileState::new(added, &op.hlc, &op.device)?;
                    self.files.insert(added.content_hash.clone(), state);
                }
            }
            OpKind::FileRenamed { content_hash, name } => {
                if name.trim().is_empty() {
                    return Err(TroveError::InvalidData("empty file name".into()));
                }
                self.file_mut(content_hash)?.name.set(&op.hlc, name.clone());
            }
            OpKind::FileTagSet {
                content_hash,
                tag,
                present,
            } => {
                let tag = normalize_tag(tag)
                    .ok_or_else(|| TroveError::InvalidData("invalid tag in op".into()))?;
                self.file_mut(content_hash)?
                    .set_manual_tag(op.hlc.clone(), tag, *present);
            }
            OpKind::FileCategorySet {
                content_hash,
                category,
            } => {
                self.file_mut(content_hash)?
                    .set_manual_category(op.hlc.clone(), *category);
            }
            OpKind::FileReclassified {
                content_hash,
                auto_category,
                auto_tags,
                ruleset_version,
            } => {
                let state = self.file_mut(content_hash)?;
                state.auto_category.set(&op.hlc, *auto_category);
                state.auto_tags.set(&op.hlc, normalized_set(auto_tags));
                state.auto_ruleset.set(&op.hlc, *ruleset_version);
            }
            OpKind::FileStarSet {
                content_hash,
                starred,
            } => {
                self.file_mut(content_hash)?.starred.set(&op.hlc, *starred);
            }
            OpKind::FileTrashed {
                content_hash,
                trashed,
                at,
            } => {
                self.file_mut(content_hash)?
                    .trashed
                    .set(&op.hlc, (*trashed, *at));
            }
        }
        Ok(())
    }

    fn file_mut(&mut self, content_hash: &str) -> Result<&mut FileState> {
        self.files.get_mut(content_hash).ok_or_else(|| {
            TroveError::Conflict(format!(
                "metadata op references unknown file {content_hash}"
            ))
        })
    }

    // ───────────────────────────── persistence helpers ─────────────────────────────

    fn save_policy(&self) -> Result<()> {
        write_json(&self.dir.join("policy.json"), &self.policy)
    }

    fn save_prefs(&self) -> Result<()> {
        write_json(&self.dir.join("prefs.json"), &self.prefs)
    }

    fn save_pending_invites(&self) -> Result<()> {
        write_json(&self.dir.join("pending_invites.json"), &self.pending_invites)
    }
}

fn read_json<T: DeserializeOwned>(path: &Path) -> Result<T> {
    let data = fs::read(path).map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => TroveError::NotFound(path.display().to_string()),
        _ => TroveError::Io(e),
    })?;
    serde_json::from_slice(&data)
        .map_err(|e| TroveError::Serialization(format!("{}: {e}", path.display())))
}

fn read_json_optional<T: DeserializeOwned>(path: &Path) -> Result<Option<T>> {
    if !path.exists() {
        return Ok(None);
    }
    read_json(path).map(Some)
}

fn write_json<T: Serialize>(path: &Path, value: &T) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let bytes = serde_json::to_vec_pretty(value)
        .map_err(|e| TroveError::Serialization(format!("json: {e}")))?;
    let tmp = path.with_extension(format!("{}.tmp", random_hex(6)));
    fs::write(&tmp, bytes)?;
    fs::rename(&tmp, path)?;
    Ok(())
}

fn write_op_frame(file: &mut File, op: &LedgerOp) -> Result<()> {
    let bytes = op.to_bytes()?;
    let len = u32::try_from(bytes.len())
        .map_err(|_| TroveError::InvalidData("op is too large".into()))?;
    file.write_all(&len.to_le_bytes())?;
    file.write_all(&bytes)?;
    file.flush()?;
    file.sync_data()?;
    Ok(())
}

fn read_ops_file(path: &Path) -> Result<Vec<LedgerOp>> {
    if !path.exists() {
        return Ok(Vec::new());
    }
    let data = fs::read(path)?;
    let mut pos = 0usize;
    let mut ops = Vec::new();
    while pos < data.len() {
        if pos + 4 > data.len() {
            return Err(TroveError::Serialization("truncated op length".into()));
        }
        let len = u32::from_le_bytes(data[pos..pos + 4].try_into().unwrap()) as usize;
        pos += 4;
        if pos + len > data.len() {
            return Err(TroveError::Serialization("truncated op payload".into()));
        }
        ops.push(LedgerOp::from_bytes(&data[pos..pos + len])?);
        pos += len;
    }
    Ok(ops)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::identity::sha256_hex;

    #[test]
    fn create_import_rename_tag_and_reopen() {
        let dir = tempfile::tempdir().unwrap();
        let mut vault = Vault::create(dir.path(), "My Trove", "MacBook", "macos").unwrap();
        let bytes = b"fake png bytes";
        let file = vault
            .import_bytes(
                "Screenshot 2026-12-30 at 10.42.18.png",
                bytes,
                "macos",
                None,
            )
            .unwrap();
        assert_eq!(file.category, Category::Screenshots);
        assert_eq!(file.tags, vec!["screenshot"]);
        assert!(file.local_available);
        assert_eq!(file.content_hash, sha256_hex(bytes));

        vault
            .rename_file(&file.content_hash, "Renamed.png")
            .unwrap();
        vault.set_tag(&file.content_hash, "Design", true).unwrap();
        vault
            .set_tag(&file.content_hash, "screenshot", false)
            .unwrap();
        vault
            .set_manual_category(&file.content_hash, Category::Photos)
            .unwrap();
        vault.set_starred(&file.content_hash, true).unwrap();
        let v = vault.get_file(&file.content_hash).unwrap();
        assert_eq!(v.name, "Renamed.png");
        assert_eq!(v.category, Category::Photos);
        assert_eq!(v.manual_category, Some(Category::Photos));
        assert_eq!(v.auto_category, Category::Screenshots);
        assert_eq!(v.auto_tags, vec!["screenshot"]);
        assert_eq!(v.tags, vec!["design"]);
        assert!(v.starred);

        // reopen from disk and confirm the materialized state is identical.
        let view_before = vault.get_file(&file.content_hash).unwrap();
        let reopened = Vault::open(dir.path()).unwrap();
        assert_eq!(reopened.get_file(&file.content_hash), Some(view_before));
        assert_eq!(reopened.op_count(), vault.op_count());
    }

    #[test]
    fn pin_prevents_removal_until_unpinned() {
        let dir = tempfile::tempdir().unwrap();
        let mut vault = Vault::create(dir.path(), "V", "Mac", "macos").unwrap();
        let f = vault
            .import_bytes("notes.txt", b"notes", "macos", None)
            .unwrap();
        vault.pin_file(&f.content_hash).unwrap();
        assert!(matches!(
            vault.remove_local_copy(&f.content_hash),
            Err(TroveError::Pinned(_))
        ));
        vault.unpin_file(&f.content_hash).unwrap();
        assert!(vault.remove_local_copy(&f.content_hash).unwrap());
        let view = vault.get_file(&f.content_hash).unwrap();
        assert!(!view.local_available);
        assert_eq!(view.tags, vec!["document"]);
    }

    #[test]
    fn reopen_skips_duplicate_frames_in_ops_log() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("vault");
        let mut vault = Vault::create(&data, "Dup Log", "Mac", "macos").unwrap();
        vault
            .import_bytes(
                "notes.txt",
                b"duplicate frames",
                "macos",
                Some(IngestSignals {
                    mime: Some("text/plain".into()),
                    ..Default::default()
                }),
            )
            .unwrap();
        let ops = vault.ops.clone();
        let count = ops.len();
        drop(vault);
        let mut file = OpenOptions::new()
            .append(true)
            .open(data.join("ops.bin"))
            .unwrap();
        for op in ops.iter().rev().take(2) {
            write_op_frame(&mut file, op).unwrap();
        }
        let reopened = Vault::open(&data).unwrap();
        assert_eq!(reopened.op_count(), count);
        assert_eq!(reopened.list_files(false).len(), 1);
        assert_eq!(reopened.vault_name(), "Dup Log");
    }

    #[test]
    fn shared_link_and_text_import_as_notes() {
        let dir = tempfile::tempdir().unwrap();
        let mut vault = Vault::create(dir.path(), "Share", "Phone", "ios").unwrap();

        let link = vault
            .import_shared_text("https://example.com/article", Some("Example Article"), "ios")
            .unwrap();
        assert_eq!(link.name, "Example Article.md");
        assert_eq!(link.category, Category::Documents);
        assert_eq!(link.mime, "text/markdown");
        assert!(link.auto_tags.contains(&"link".to_string()));
        assert_eq!(
            String::from_utf8(vault.read_blob(&link.content_hash).unwrap()).unwrap(),
            "# Example Article\n\nhttps://example.com/article\n"
        );

        let note = vault
            .import_shared_text("Bring the umbrella\nIt might rain", None, "android")
            .unwrap();
        assert_eq!(note.name, "Bring the umbrella.txt");
        assert_eq!(note.category, Category::Documents);
        assert_eq!(note.mime, "text/plain");
        assert!(note.auto_tags.contains(&"document".to_string()));
        assert!(!note.auto_tags.contains(&"link".to_string()));
        assert_eq!(note.origin_platform, "android");
        assert_eq!(
            String::from_utf8(vault.read_blob(&note.content_hash).unwrap()).unwrap(),
            "Bring the umbrella\nIt might rain\n"
        );

        assert!(matches!(
            vault.import_shared_text("   ", None, "ios"),
            Err(TroveError::InvalidData(_))
        ));
    }
}
