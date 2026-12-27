use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum BackupFormat {
    TarZst,
    Zip,
}

impl BackupFormat {
    pub fn extension(&self) -> &'static str {
        match self {
            Self::TarZst => "tar.zst",
            Self::Zip => "zip",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum BackupTrigger {
    Manual,
    Scheduled,
    PreWorldSwitch,
    PreRestoreSafety,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupRecord {
    pub id: String,
    pub server_id: String,
    pub filename: String,
    pub file_path: String,
    pub format: BackupFormat,
    pub trigger: BackupTrigger,
    pub size_bytes: u64,
    pub sha256: String,
    pub world_name: String,
    pub created_at: DateTime<Utc>,
    pub gdrive_file_id: Option<String>,
    pub gdrive_synced_at: Option<DateTime<Utc>>,
    pub notes: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GoogleDriveConfig {
    pub connected: bool,
    pub client_id: String,
    pub account_email: Option<String>,
    pub root_folder_id: Option<String>,
    pub root_folder_name: String,
    pub auto_prune_remote: bool,
    pub max_remote_backups: u32,
}

impl Default for GoogleDriveConfig {
    fn default() -> Self {
        Self {
            connected: false,
            client_id: String::new(),
            account_email: None,
            root_folder_id: None,
            root_folder_name: "AetherCore Backups".to_string(),
            auto_prune_remote: true,
            max_remote_backups: 10,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudBackupItem {
    pub file_id: String,
    pub name: String,
    pub size_bytes: u64,
    pub created_time: String,
    pub server_name: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum BackupStage {
    Preparing,
    FlushingWorld,
    Archiving,
    UploadingCloud,
    Pruning,
    Completed,
    Failed,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupProgressEvent {
    pub server_id: String,
    pub stage: BackupStage,
    pub progress_pct: f32,
    pub message: String,
}
