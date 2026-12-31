uniffi::setup_scaffolding!();

mod hub_client;
mod lan;
mod lock;

pub use lan::LanPairingSession;

use std::path::Path;
use std::sync::Mutex;
use trove_core::policy::{FilePreference as CorePreference, SyncMode as CoreMode, SyncPolicy};
use trove_core::{Category as CoreCategory, IngestSignals, TroveError, Vault};

pub(crate) fn ffi_err(error: impl ToString) -> FfiError {
    FfiError::Core(error.to_string())
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct HubPairingResult {
    pub hub_url: String,
    pub vault_id: String,
    pub device_id: String,
    pub hub_device_id: String,
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct HubSyncSummary {
    pub ops_out: u32,
    pub op_count: u32,
    pub files_total: u32,
    pub files_local: u32,
    pub files_remote_only: u32,
    pub blobs_to_hub: u32,
    pub blobs_from_hub: u32,
    pub unavailable: u32,
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct LanAnnouncement {
    pub vault_id: String,
    pub device_id: String,
    pub device_name: String,
    pub files: Vec<String>,
    pub at: u64,
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct LanPairingRequest {
    pub device_id: String,
    pub name: String,
    pub platform: String,
    pub safety_code: String,
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct LanPairingResult {
    pub vault_id: String,
    pub vault_name: String,
    pub peer_device_id: String,
    pub peer_name: String,
    pub peer_platform: String,
    pub files_total: u32,
    pub files_local: u32,
    pub ops_out: u32,
    pub ops_in: u32,
    pub blobs_received: u32,
    pub blobs_sent: u32,
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct PeerSyncSummary {
    pub peer_device_id: String,
    pub peer_name: String,
    pub ops_out: u32,
    pub ops_in: u32,
    pub op_count: u32,
    pub files_total: u32,
    pub files_local: u32,
    pub files_remote_only: u32,
    pub blobs_sent: u32,
    pub blobs_received: u32,
    pub unavailable: u32,
}

#[derive(Debug, thiserror::Error, uniffi::Error)]
#[uniffi(flat_error)]
pub enum FfiError {
    #[error("{0}")]
    Core(String),
}

impl From<TroveError> for FfiError {
    fn from(value: TroveError) -> Self {
        FfiError::Core(value.to_string())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum Category {
    Screenshots,
    Photos,
    Documents,
    Media,
    Archives,
    Other,
}

impl From<CoreCategory> for Category {
    fn from(value: CoreCategory) -> Self {
        match value {
            CoreCategory::Screenshots => Category::Screenshots,
            CoreCategory::Photos => Category::Photos,
            CoreCategory::Documents => Category::Documents,
            CoreCategory::Media => Category::Media,
            CoreCategory::Archives => Category::Archives,
            CoreCategory::Other => Category::Other,
        }
    }
}

impl From<Category> for CoreCategory {
    fn from(value: Category) -> Self {
        match value {
            Category::Screenshots => CoreCategory::Screenshots,
            Category::Photos => CoreCategory::Photos,
            Category::Documents => CoreCategory::Documents,
            Category::Media => CoreCategory::Media,
            Category::Archives => CoreCategory::Archives,
            Category::Other => CoreCategory::Other,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum FilePreference {
    Default,
    Pin,
    NeverAuto,
}

impl From<CorePreference> for FilePreference {
    fn from(value: CorePreference) -> Self {
        match value {
            CorePreference::Default => FilePreference::Default,
            CorePreference::Pin => FilePreference::Pin,
            CorePreference::NeverAuto => FilePreference::NeverAuto,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum SyncMode {
    All,
    Auto,
    OnDemand,
}

impl From<CoreMode> for SyncMode {
    fn from(value: CoreMode) -> Self {
        match value {
            CoreMode::All => SyncMode::All,
            CoreMode::Auto => SyncMode::Auto,
            CoreMode::OnDemand => SyncMode::OnDemand,
        }
    }
}

impl From<SyncMode> for CoreMode {
    fn from(value: SyncMode) -> Self {
        match value {
            SyncMode::All => CoreMode::All,
            SyncMode::Auto => CoreMode::Auto,
            SyncMode::OnDemand => CoreMode::OnDemand,
        }
    }
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct IngestOptions {
    pub mime: Option<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub has_camera_exif: Option<bool>,
    pub duration_ms: Option<u64>,
    pub captured_at: Option<u64>,
}

fn ingest_signals(value: Option<IngestOptions>) -> IngestSignals {
    match value {
        Some(o) => IngestSignals {
            mime: o.mime,
            width: o.width,
            height: o.height,
            has_camera_exif: o.has_camera_exif,
            duration_ms: o.duration_ms,
            captured_at: o.captured_at,
        },
        None => IngestSignals::default(),
    }
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct FileSummary {
    pub content_hash: String,
    pub manifest_hash: String,
    pub size: u64,
    pub name: String,
    pub mime: String,
    pub category: Category,
    pub auto_category: Category,
    pub manual_category: Option<Category>,
    pub auto_tags: Vec<String>,
    pub tags: Vec<String>,
    pub starred: bool,
    pub trashed: bool,
    pub origin_device: String,
    pub origin_platform: String,
    pub added_at: u64,
    pub captured_at: Option<u64>,
    pub local_available: bool,
    pub preference: FilePreference,
    pub auto_fetch: bool,
}

impl From<trove_core::FileView> for FileSummary {
    fn from(value: trove_core::FileView) -> Self {
        Self {
            content_hash: value.content_hash,
            manifest_hash: value.manifest_hash,
            size: value.size,
            name: value.name,
            mime: value.mime,
            category: value.category.into(),
            auto_category: value.auto_category.into(),
            manual_category: value.manual_category.map(Into::into),
            auto_tags: value.auto_tags,
            tags: value.tags,
            starred: value.starred,
            trashed: value.trashed,
            origin_device: value.origin_device,
            origin_platform: value.origin_platform,
            added_at: value.added_at,
            captured_at: value.captured_at,
            local_available: value.local_available,
            preference: value.preference.into(),
            auto_fetch: value.auto_fetch,
        }
    }
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct DeviceSummary {
    pub device_id: String,
    pub name: String,
    pub platform: String,
    pub paired_at: u64,
    pub revoked: bool,
    pub is_self: bool,
}

impl From<trove_core::DeviceView> for DeviceSummary {
    fn from(value: trove_core::DeviceView) -> Self {
        Self {
            device_id: value.device_id,
            name: value.name,
            platform: value.platform,
            paired_at: value.paired_at,
            revoked: value.revoked,
            is_self: value.is_self,
        }
    }
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct SyncPolicyConfig {
    pub mode: SyncMode,
    pub max_auto_bytes: u64,
    pub skip_categories: Vec<Category>,
}

impl From<&SyncPolicy> for SyncPolicyConfig {
    fn from(value: &SyncPolicy) -> Self {
        Self {
            mode: value.mode.into(),
            max_auto_bytes: value.max_auto_bytes,
            skip_categories: value
                .skip_categories
                .iter()
                .copied()
                .map(Into::into)
                .collect(),
        }
    }
}

impl From<SyncPolicyConfig> for SyncPolicy {
    fn from(value: SyncPolicyConfig) -> Self {
        Self {
            mode: value.mode.into(),
            max_auto_bytes: value.max_auto_bytes,
            skip_categories: value.skip_categories.into_iter().map(Into::into).collect(),
        }
    }
}

/// Mobile/native handle over a Trove vault. All calls lock the vault for the
/// duration of the operation; shells should call import/export off the main
/// thread. Future iterations will add async sync + change subscriptions.
#[derive(uniffi::Object)]
pub struct TroveVault {
    inner: Mutex<Vault>,
}

#[uniffi::export]
impl TroveVault {
    #[uniffi::constructor]
    pub fn create(
        data_dir: String,
        vault_name: String,
        device_name: String,
        platform: String,
    ) -> Result<std::sync::Arc<Self>, FfiError> {
        let vault = Vault::create(data_dir, &vault_name, &device_name, &platform)?;
        Ok(std::sync::Arc::new(Self {
            inner: Mutex::new(vault),
        }))
    }

    #[uniffi::constructor]
    pub fn open(data_dir: String) -> Result<std::sync::Arc<Self>, FfiError> {
        let vault = Vault::open(data_dir)?;
        Ok(std::sync::Arc::new(Self {
            inner: Mutex::new(vault),
        }))
    }

    pub fn core_version(&self) -> String {
        trove_core::CORE_VERSION.to_string()
    }

    pub fn vault_id(&self) -> String {
        self.with(|v| v.vault_id().to_string())
    }

    pub fn vault_name(&self) -> String {
        self.with(|v| v.vault_name().to_string())
    }

    pub fn device_id(&self) -> String {
        self.with(|v| v.self_device_id().to_string())
    }

    pub fn device_name(&self) -> String {
        self.with(|v| v.self_device_name().to_string())
    }

    pub fn op_count(&self) -> u64 {
        self.with(|v| v.op_count() as u64)
    }

    pub fn list_files(&self, include_trashed: bool) -> Vec<FileSummary> {
        self.with(|v| {
            let mut files: Vec<FileSummary> = v
                .list_files(include_trashed)
                .into_iter()
                .map(Into::into)
                .collect();
            files.sort_by(|a, b| b.added_at.cmp(&a.added_at).then(a.name.cmp(&b.name)));
            files
        })
    }

    pub fn get_file(&self, content_hash: String) -> Result<Option<FileSummary>, FfiError> {
        self.with_result(|v| Ok(v.get_file(&content_hash).map(Into::into)))
    }

    pub fn devices(&self) -> Vec<DeviceSummary> {
        self.with(|v| v.devices().into_iter().map(Into::into).collect())
    }

    pub fn import_file(
        &self,
        path: String,
        platform: String,
        options: Option<IngestOptions>,
    ) -> Result<FileSummary, FfiError> {
        self.with_result(|v| {
            Ok(
                v.import_file(&path, &platform, Some(ingest_signals(options)))?
                    .into(),
            )
        })
    }

    pub fn import_bytes(
        &self,
        display_name: String,
        data: Vec<u8>,
        platform: String,
        options: Option<IngestOptions>,
    ) -> Result<FileSummary, FfiError> {
        self.with_result(|v| {
            Ok(v.import_bytes(
                &display_name,
                &data,
                &platform,
                Some(ingest_signals(options)),
            )?
            .into())
        })
    }

    pub fn import_text(
        &self,
        text: String,
        subject: Option<String>,
        platform: String,
    ) -> Result<FileSummary, FfiError> {
        self.with_result(|v| {
            Ok(v.import_shared_text(&text, subject.as_deref(), &platform)?
                .into())
        })
    }

    pub fn rename_file(&self, content_hash: String, name: String) -> Result<(), FfiError> {
        self.with_result(|v| Ok(v.rename_file(&content_hash, &name)?))
    }

    pub fn set_tag(
        &self,
        content_hash: String,
        tag: String,
        present: bool,
    ) -> Result<(), FfiError> {
        self.with_result(|v| Ok(v.set_tag(&content_hash, &tag, present)?))
    }

    pub fn set_manual_category(
        &self,
        content_hash: String,
        category: Category,
    ) -> Result<(), FfiError> {
        self.with_result(|v| Ok(v.set_manual_category(&content_hash, category.into())?))
    }

    pub fn clear_manual_category(&self, content_hash: String) -> Result<(), FfiError> {
        self.with_result(|v| Ok(v.clear_manual_category(&content_hash)?))
    }

    pub fn set_starred(&self, content_hash: String, starred: bool) -> Result<(), FfiError> {
        self.with_result(|v| Ok(v.set_starred(&content_hash, starred)?))
    }

    pub fn set_trashed(&self, content_hash: String, trashed: bool) -> Result<(), FfiError> {
        self.with_result(|v| Ok(v.set_trashed(&content_hash, trashed)?))
    }

    pub fn pin_file(&self, content_hash: String) -> Result<(), FfiError> {
        self.with_result(|v| Ok(v.pin_file(&content_hash)?))
    }

    pub fn unpin_file(&self, content_hash: String) -> Result<(), FfiError> {
        self.with_result(|v| Ok(v.unpin_file(&content_hash)?))
    }

    pub fn set_never_auto(&self, content_hash: String) -> Result<(), FfiError> {
        self.with_result(|v| Ok(v.set_never_auto(&content_hash)?))
    }

    pub fn clear_file_preference(&self, content_hash: String) -> Result<(), FfiError> {
        self.with_result(|v| Ok(v.clear_file_preference(&content_hash)?))
    }

    pub fn remove_local_copy(&self, content_hash: String) -> Result<bool, FfiError> {
        self.with_result(|v| Ok(v.remove_local_copy(&content_hash)?))
    }

    pub fn export_file(&self, content_hash: String, destination: String) -> Result<(), FfiError> {
        self.with_result(|v| Ok(v.export_file(&content_hash, &destination)?))
    }

    pub fn policy(&self) -> SyncPolicyConfig {
        self.with(|v| v.policy().into())
    }

    pub fn set_policy(&self, policy: SyncPolicyConfig) -> Result<(), FfiError> {
        self.with_result(|v| Ok(v.set_policy(policy.into())?))
    }
}

impl TroveVault {
    fn with<T>(&self, f: impl FnOnce(&Vault) -> T) -> T {
        let guard = self
            .inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        f(&guard)
    }

    fn with_result<T>(
        &self,
        f: impl FnOnce(&mut Vault) -> Result<T, FfiError>,
    ) -> Result<T, FfiError> {
        let mut guard = self
            .inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        f(&mut guard)
    }
}

#[uniffi::export]
pub fn core_version() -> String {
    trove_core::CORE_VERSION.to_string()
}

#[uniffi::export]
pub fn ruleset_version() -> u32 {
    trove_core::RULESET_VERSION
}

/// True when a local Trove vault already exists in `data_dir`.
#[uniffi::export]
pub fn vault_exists(data_dir: String) -> bool {
    Path::new(&data_dir).join("vault.json").is_file()
}

/// Hub URL saved when this vault was paired, if any. Sync is available only
/// when this returns a value.
#[uniffi::export]
pub fn hub_url_for_vault(data_dir: String) -> Option<String> {
    std::fs::read_to_string(Path::new(&data_dir).join("hub_url.txt"))
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

/// Join a new vault to a Hub with a one-time pairing code. Creates the vault
/// directory, requests approval, polls until the admin approves/denies, and
/// applies the signed trust bundle. Run off the UI thread (async).
#[uniffi::export(async_runtime = "tokio")]
pub async fn pair_with_hub(
    data_dir: String,
    code: String,
    name: String,
    platform: String,
    timeout_secs: u64,
) -> Result<HubPairingResult, FfiError> {
    hub_client::pair(&data_dir, &code, &name, &platform, timeout_secs).await
}

/// Adopt an existing standalone vault into a Hub vault: pair into a staging
/// vault, re-import local files + metadata, then swap it into place. The
/// original standalone vault is left untouched if pairing fails.
#[uniffi::export(async_runtime = "tokio")]
pub async fn adopt_vault_into_hub(
    data_dir: String,
    code: String,
    name: String,
    platform: String,
    timeout_secs: u64,
) -> Result<HubPairingResult, FfiError> {
    hub_client::adopt(&data_dir, &code, &name, &platform, timeout_secs).await
}

/// Sync a Hub-paired vault over the Noise-sealed WebSocket protocol: ledger
/// ops, blobs the Hub wants, then blobs this device's policy wants.
#[uniffi::export(async_runtime = "tokio")]
pub async fn sync_vault_with_hub(data_dir: String) -> Result<HubSyncSummary, FfiError> {
    hub_client::sync(&data_dir).await
}

/// Connect to a paired device's LAN listener (`ip:port`) and sync both ways
/// over Noise-sealed TCP. Pins the peer's Noise key from this vault's trusted
/// device roster.
#[uniffi::export(async_runtime = "tokio")]
pub async fn lan_sync_with_peer(
    data_dir: String,
    address: String,
    expected_device_id: String,
    timeout_secs: u64,
) -> Result<PeerSyncSummary, FfiError> {
    lan::sync_with_peer(&data_dir, &address, &expected_device_id, timeout_secs).await
}

/// Listen on a LAN TCP address (`ip:port`) and serve one paired device sync,
/// then return.
#[uniffi::export(async_runtime = "tokio")]
pub async fn lan_serve_peer(
    data_dir: String,
    bind_address: String,
    timeout_secs: u64,
) -> Result<PeerSyncSummary, FfiError> {
    lan::serve_peer(&data_dir, &bind_address, timeout_secs).await
}

/// Start an interactive Hub-less LAN pairing session: binds an ephemeral LAN
/// port, creates the `trove-pair:v4:…` code, and returns a session whose
/// `wait_for_request` / `approve` / `deny` / `cancel` methods drive pairing.
#[uniffi::export]
pub fn lan_pairing_start(
    data_dir: String,
    ttl_secs: u64,
) -> Result<std::sync::Arc<LanPairingSession>, FfiError> {
    lan::start_pairing(&data_dir, ttl_secs)
}

/// Safety code shown on the joining device for a `trove-pair:v4:…` code.
#[uniffi::export]
pub fn lan_pairing_code_safety(code: String) -> Result<String, FfiError> {
    lan::pairing_code_safety(&code)
}

/// Join a nearby device's vault using its `trove-pair:v4:…` LAN pairing code.
#[uniffi::export(async_runtime = "tokio")]
pub async fn lan_pairing_join(
    data_dir: String,
    code: String,
    name: String,
    platform: String,
    timeout_secs: u64,
) -> Result<LanPairingResult, FfiError> {
    lan::join_pairing(&data_dir, &code, &name, &platform, timeout_secs).await
}

/// Broadcast a signed `files.added` LAN announcement (hash-only; receivers
/// verify the sender against their trusted roster and sync over Noise).
#[uniffi::export(async_runtime = "tokio")]
pub async fn lan_announce_files(
    data_dir: String,
    files: Vec<String>,
    port: u16,
) -> Result<(), FfiError> {
    lan::announce_files(&data_dir, &files, port).await
}

/// Wait up to `timeout_secs` for one signed LAN announcement for this vault.
/// Returns None on timeout; invalid/foreign/untrusted announcements are skipped.
#[uniffi::export(async_runtime = "tokio")]
pub async fn lan_watch_announcements(
    data_dir: String,
    port: u16,
    timeout_secs: u64,
) -> Result<Option<LanAnnouncement>, FfiError> {
    lan::watch_announcements(&data_dir, port, timeout_secs).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ffi_object_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let data_dir = dir.path().join("vault").to_string_lossy().to_string();
        let vault = TroveVault::create(
            data_dir.clone(),
            "Probe".into(),
            "Mac".into(),
            "macos".into(),
        )
        .unwrap();
        let file = vault
            .import_bytes(
                "Screenshot 2026-12-30 at 10.42.18.png".into(),
                b"hello from ffi".to_vec(),
                "macos".into(),
                Some(IngestOptions {
                    mime: Some("image/png".into()),
                    width: Some(1179),
                    height: Some(2556),
                    has_camera_exif: Some(false),
                    duration_ms: None,
                    captured_at: None,
                }),
            )
            .unwrap();
        assert_eq!(file.category, Category::Screenshots);
        assert_eq!(vault.list_files(false).len(), 1);
        vault
            .set_tag(file.content_hash.clone(), "design".into(), true)
            .unwrap();
        let reopened = TroveVault::open(data_dir).unwrap();
        let f = reopened.get_file(file.content_hash).unwrap().unwrap();
        assert!(f.tags.contains(&"design".to_string()));
    }
}
