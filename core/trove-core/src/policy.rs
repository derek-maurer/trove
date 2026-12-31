use crate::op::Category;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SyncMode {
    /// Fetch every non-trashed file the device does not have.
    All,
    /// Fetch files matching the automatic rules below.
    Auto,
    /// Fetch nothing until the user asks for a specific file.
    OnDemand,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct SyncPolicy {
    pub mode: SyncMode,
    pub max_auto_bytes: u64,
    pub skip_categories: Vec<Category>,
}

impl Default for SyncPolicy {
    fn default() -> Self {
        Self {
            mode: SyncMode::All,
            max_auto_bytes: 100 * 1024 * 1024,
            skip_categories: Vec::new(),
        }
    }
}

impl SyncPolicy {
    /// Recommended default for phones: auto-fetch small non-media files; large
    /// videos and archives stay cloud-only until explicitly requested.
    pub fn mobile_auto() -> Self {
        Self {
            mode: SyncMode::Auto,
            max_auto_bytes: 100 * 1024 * 1024,
            skip_categories: vec![Category::Media],
        }
    }

    pub fn on_demand() -> Self {
        Self {
            mode: SyncMode::OnDemand,
            max_auto_bytes: 0,
            skip_categories: Vec::new(),
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum FilePreference {
    /// Follow the device policy.
    Default,
    /// Keep on this device; fetch it and do not auto-evict it.
    Pin,
    /// Never fetch automatically; the user can still fetch it manually.
    NeverAuto,
}

/// Decide whether a file should be fetched automatically by a device with the
/// given policy and per-file preference. Manual fetch bypasses this.
pub fn should_auto_fetch(
    policy: &SyncPolicy,
    preference: FilePreference,
    size: u64,
    category: Category,
    trashed: bool,
) -> bool {
    if trashed {
        return false;
    }
    match preference {
        FilePreference::Pin => true,
        FilePreference::NeverAuto => false,
        FilePreference::Default => match policy.mode {
            SyncMode::All => true,
            SyncMode::OnDemand => false,
            SyncMode::Auto => {
                size <= policy.max_auto_bytes && !policy.skip_categories.contains(&category)
            }
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mobile_auto_skips_large_and_media_but_honours_pins() {
        let policy = SyncPolicy::mobile_auto();
        assert!(should_auto_fetch(
            &policy,
            FilePreference::Default,
            2_400_000,
            Category::Screenshots,
            false
        ));
        assert!(!should_auto_fetch(
            &policy,
            FilePreference::Default,
            2_400_000,
            Category::Media,
            false
        ));
        assert!(!should_auto_fetch(
            &policy,
            FilePreference::Default,
            4_000_000_000,
            Category::Documents,
            false
        ));
        assert!(should_auto_fetch(
            &policy,
            FilePreference::Pin,
            4_000_000_000,
            Category::Media,
            false
        ));
        assert!(!should_auto_fetch(
            &policy,
            FilePreference::NeverAuto,
            1,
            Category::Screenshots,
            false
        ));
        assert!(!should_auto_fetch(
            &policy,
            FilePreference::Pin,
            1,
            Category::Screenshots,
            true
        ));
    }
}
