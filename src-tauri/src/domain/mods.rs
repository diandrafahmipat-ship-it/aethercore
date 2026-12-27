use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AddonSource {
    Modrinth,
    Hangar,
    Spiget,
    GeyserApi,
    LocalUpload,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstalledAddon {
    pub filename: String,
    pub display_name: String,
    pub enabled: bool,
    pub size_bytes: u64,
    pub source: Option<AddonSource>,
    pub project_id: Option<String>,
    pub version_id: Option<String>,
    pub version_number: Option<String>,
    pub is_core_crossplay: bool,
    pub pending_action: Option<StagedAction>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteAddon {
    pub source: AddonSource,
    pub project_id: String,
    pub slug: String,
    pub title: String,
    pub description: String,
    pub author: String,
    pub downloads: u64,
    pub icon_url: Option<String>,
    pub categories: Vec<String>,
    pub latest_version: Option<String>,
    pub download_url: Option<String>,
    pub filename: Option<String>,
    pub dependencies: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteAddonVersion {
    pub version_id: String,
    pub version_number: String,
    pub name: String,
    pub release_type: String,
    pub game_versions: Vec<String>,
    pub loaders: Vec<String>,
    pub filename: String,
    pub download_url: String,
    pub size_bytes: u64,
    pub date_published: String,
    pub sha256: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum StagedAction {
    Install,
    Remove,
    Enable,
    Disable,
    Update,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StagedOperation {
    pub id: String,
    pub server_id: String,
    pub action: StagedAction,
    pub target_filename: String,
    pub staged_file_path: Option<String>,
    pub summary: String,
    pub created_at: DateTime<Utc>,
}
