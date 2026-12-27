use crate::domain::backup::{BackupRecord, GoogleDriveConfig};
use crate::domain::error::DomainResult;
use crate::domain::mods::StagedOperation;
use crate::domain::roles::{PlayerRoleAssignment, ServerRole};
use crate::domain::server::ServerInstance;

/// Persistence port for ServerInstance records.
pub trait ServerRepository: Send + Sync {
    fn list_servers(&self) -> DomainResult<Vec<ServerInstance>>;
    fn get_server(&self, id: &str) -> DomainResult<Option<ServerInstance>>;
    fn upsert_server(&self, server: &ServerInstance) -> DomainResult<()>;
    fn delete_server(&self, id: &str) -> DomainResult<()>;
}

/// Persistence port for BackupRecord and Google Drive settings.
pub trait BackupRepository: Send + Sync {
    fn list_backups(&self, server_id: &str) -> DomainResult<Vec<BackupRecord>>;
    fn get_backup(&self, backup_id: &str) -> DomainResult<Option<BackupRecord>>;
    fn insert_backup(&self, record: &BackupRecord) -> DomainResult<()>;
    fn update_backup_cloud_sync(
        &self,
        backup_id: &str,
        gdrive_file_id: &str,
        synced_at: chrono::DateTime<chrono::Utc>,
    ) -> DomainResult<()>;
    fn delete_backup(&self, backup_id: &str) -> DomainResult<()>;
    fn get_gdrive_config(&self) -> DomainResult<GoogleDriveConfig>;
    fn save_gdrive_config(&self, config: &GoogleDriveConfig) -> DomainResult<()>;
}

/// Persistence port for queued hot-staging operations while a server is online.
pub trait StagingRepository: Send + Sync {
    fn list_staged(&self, server_id: &str) -> DomainResult<Vec<StagedOperation>>;
    fn insert_staged(&self, op: &StagedOperation) -> DomainResult<()>;
    fn remove_staged(&self, op_id: &str) -> DomainResult<()>;
    fn clear_staged(&self, server_id: &str) -> DomainResult<()>;
}

/// Persistence port for server roles (Owner, Admin, Moderator, Survival, custom) and player assignments.
pub trait RoleRepository: Send + Sync {
    fn list_roles(&self, server_id: &str) -> DomainResult<Vec<ServerRole>>;
    fn upsert_role(&self, role: &ServerRole) -> DomainResult<()>;
    fn delete_role(&self, server_id: &str, role_id: &str) -> DomainResult<()>;
    fn list_player_roles(&self, server_id: &str) -> DomainResult<Vec<PlayerRoleAssignment>>;
    fn assign_player_role(&self, server_id: &str, username: &str, role_id: &str) -> DomainResult<()>;
    fn remove_player_role(&self, server_id: &str, username: &str) -> DomainResult<()>;
}

/// Secure secret storage port backed by OS keyring with encrypted vault fallback.
pub trait SecretStore: Send + Sync {
    fn set_secret(&self, key: &str, value: &str) -> DomainResult<()>;
    fn get_secret(&self, key: &str) -> DomainResult<Option<String>>;
    fn delete_secret(&self, key: &str) -> DomainResult<()>;
}
