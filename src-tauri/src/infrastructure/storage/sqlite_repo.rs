use std::path::Path;
use std::sync::Mutex;

use chrono::{DateTime, Utc};
use rusqlite::{params, Connection, OptionalExtension};

use crate::domain::backup::{BackupFormat, BackupRecord, BackupTrigger, GoogleDriveConfig};
use crate::domain::error::{DomainError, DomainResult};
use crate::domain::mods::{StagedAction, StagedOperation};
use crate::domain::ports::{
    BackupRepository, RoleRepository, ServerRepository, StagingRepository,
};
use crate::domain::roles::{default_roles_for_server, PlayerRoleAssignment, ServerRole};
use crate::domain::server::ServerInstance;

/// SQLite-backed persistence repository for servers, backups, staged ops, roles, and app settings.
pub struct SqliteRepository {
    conn: Mutex<Connection>,
}

impl SqliteRepository {
    pub fn open(db_path: &Path) -> DomainResult<Self> {
        if let Some(parent) = db_path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(db_path)
            .map_err(|e| DomainError::Storage(format!("Failed to open SQLite database: {e}")))?;

        conn.execute_batch(
            "
            PRAGMA journal_mode = WAL;
            PRAGMA foreign_keys = ON;
            PRAGMA busy_timeout = 5000;

            CREATE TABLE IF NOT EXISTS servers (
                id TEXT PRIMARY KEY,
                slug TEXT NOT NULL UNIQUE,
                payload_json TEXT NOT NULL,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS backups (
                id TEXT PRIMARY KEY,
                server_id TEXT NOT NULL,
                filename TEXT NOT NULL,
                file_path TEXT NOT NULL,
                format TEXT NOT NULL,
                trigger_kind TEXT NOT NULL,
                size_bytes INTEGER NOT NULL,
                sha256 TEXT NOT NULL,
                world_name TEXT NOT NULL,
                created_at TEXT NOT NULL,
                gdrive_file_id TEXT,
                gdrive_synced_at TEXT,
                notes TEXT,
                FOREIGN KEY(server_id) REFERENCES servers(id) ON DELETE CASCADE
            );

            CREATE INDEX IF NOT EXISTS idx_backups_server_created
                ON backups(server_id, created_at DESC);

            CREATE TABLE IF NOT EXISTS staged_operations (
                id TEXT PRIMARY KEY,
                server_id TEXT NOT NULL,
                action TEXT NOT NULL,
                target_filename TEXT NOT NULL,
                staged_file_path TEXT,
                summary TEXT NOT NULL,
                created_at TEXT NOT NULL,
                FOREIGN KEY(server_id) REFERENCES servers(id) ON DELETE CASCADE
            );

            CREATE INDEX IF NOT EXISTS idx_staged_server
                ON staged_operations(server_id, created_at ASC);

            CREATE TABLE IF NOT EXISTS server_roles (
                id TEXT PRIMARY KEY,
                server_id TEXT NOT NULL,
                name TEXT NOT NULL,
                slug TEXT NOT NULL,
                color TEXT NOT NULL,
                prefix TEXT NOT NULL,
                is_owner INTEGER NOT NULL DEFAULT 0,
                is_default INTEGER NOT NULL DEFAULT 0,
                permissions_json TEXT NOT NULL,
                updated_at TEXT NOT NULL,
                UNIQUE(server_id, slug),
                FOREIGN KEY(server_id) REFERENCES servers(id) ON DELETE CASCADE
            );

            CREATE INDEX IF NOT EXISTS idx_roles_server
                ON server_roles(server_id);

            CREATE TABLE IF NOT EXISTS player_role_assignments (
                server_id TEXT NOT NULL,
                username TEXT NOT NULL,
                role_id TEXT NOT NULL,
                updated_at TEXT NOT NULL,
                PRIMARY KEY(server_id, username),
                FOREIGN KEY(server_id) REFERENCES servers(id) ON DELETE CASCADE,
                FOREIGN KEY(role_id) REFERENCES server_roles(id) ON DELETE CASCADE
            );

            CREATE TABLE IF NOT EXISTS app_settings (
                key TEXT PRIMARY KEY,
                value_json TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );
            ",
        )
        .map_err(|e| DomainError::Storage(format!("Schema migration failed: {e}")))?;

        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    fn lock_conn(&self) -> DomainResult<std::sync::MutexGuard<'_, Connection>> {
        self.conn
            .lock()
            .map_err(|e| DomainError::Storage(format!("SQLite mutex poisoned: {e}")))
    }

    pub fn get_setting_json(&self, key: &str) -> DomainResult<Option<String>> {
        let conn = self.lock_conn()?;
        conn.query_row(
            "SELECT value_json FROM app_settings WHERE key = ?1",
            params![key],
            |row| row.get::<_, String>(0),
        )
        .optional()
        .map_err(|e| DomainError::Storage(format!("Failed reading setting {key}: {e}")))
    }

    pub fn set_setting_json(&self, key: &str, value_json: &str) -> DomainResult<()> {
        let conn = self.lock_conn()?;
        let now = Utc::now().to_rfc3339();
        conn.execute(
            "INSERT INTO app_settings (key, value_json, updated_at)
             VALUES (?1, ?2, ?3)
             ON CONFLICT(key) DO UPDATE SET value_json = excluded.value_json, updated_at = excluded.updated_at",
            params![key, value_json, now],
        )
        .map_err(|e| DomainError::Storage(format!("Failed writing setting {key}: {e}")))?;
        Ok(())
    }
}

impl ServerRepository for SqliteRepository {
    fn list_servers(&self) -> DomainResult<Vec<ServerInstance>> {
        let conn = self.lock_conn()?;
        let mut stmt = conn
            .prepare("SELECT payload_json FROM servers ORDER BY created_at ASC")
            .map_err(|e| DomainError::Storage(format!("Prepare list_servers failed: {e}")))?;

        let rows = stmt
            .query_map([], |row| row.get::<_, String>(0))
            .map_err(|e| DomainError::Storage(format!("Query list_servers failed: {e}")))?;

        let mut servers = Vec::new();
        for row in rows {
            let json =
                row.map_err(|e| DomainError::Storage(format!("Row read error: {e}")))?;
            let inst: ServerInstance = serde_json::from_str(&json)
                .map_err(|e| DomainError::Storage(format!("Deserialize server failed: {e}")))?;
            servers.push(inst);
        }
        Ok(servers)
    }

    fn get_server(&self, id: &str) -> DomainResult<Option<ServerInstance>> {
        let conn = self.lock_conn()?;
        let json = conn
            .query_row(
                "SELECT payload_json FROM servers WHERE id = ?1",
                params![id],
                |row| row.get::<_, String>(0),
            )
            .optional()
            .map_err(|e| DomainError::Storage(format!("Query get_server failed: {e}")))?;

        match json {
            Some(raw) => {
                let inst = serde_json::from_str(&raw).map_err(|e| {
                    DomainError::Storage(format!("Deserialize server {id} failed: {e}"))
                })?;
                Ok(Some(inst))
            }
            None => Ok(None),
        }
    }

    fn upsert_server(&self, server: &ServerInstance) -> DomainResult<()> {
        let conn = self.lock_conn()?;
        let json = serde_json::to_string(server)
            .map_err(|e| DomainError::Storage(format!("Serialize server failed: {e}")))?;
        conn.execute(
            "INSERT INTO servers (id, slug, payload_json, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(id) DO UPDATE SET
                slug = excluded.slug,
                payload_json = excluded.payload_json,
                updated_at = excluded.updated_at",
            params![
                server.id,
                server.slug,
                json,
                server.created_at.to_rfc3339(),
                server.updated_at.to_rfc3339()
            ],
        )
        .map_err(|e| DomainError::Storage(format!("Upsert server failed: {e}")))?;
        Ok(())
    }

    fn delete_server(&self, id: &str) -> DomainResult<()> {
        let conn = self.lock_conn()?;
        conn.execute("DELETE FROM servers WHERE id = ?1", params![id])
            .map_err(|e| DomainError::Storage(format!("Delete server failed: {e}")))?;
        Ok(())
    }
}

fn parse_format(raw: &str) -> BackupFormat {
    match raw {
        "zip" => BackupFormat::Zip,
        _ => BackupFormat::TarZst,
    }
}

fn format_to_str(fmt: BackupFormat) -> &'static str {
    match fmt {
        BackupFormat::TarZst => "tar-zst",
        BackupFormat::Zip => "zip",
    }
}

fn parse_trigger(raw: &str) -> BackupTrigger {
    match raw {
        "scheduled" => BackupTrigger::Scheduled,
        "pre-world-switch" => BackupTrigger::PreWorldSwitch,
        "pre-restore-safety" => BackupTrigger::PreRestoreSafety,
        _ => BackupTrigger::Manual,
    }
}

fn trigger_to_str(t: BackupTrigger) -> &'static str {
    match t {
        BackupTrigger::Manual => "manual",
        BackupTrigger::Scheduled => "scheduled",
        BackupTrigger::PreWorldSwitch => "pre-world-switch",
        BackupTrigger::PreRestoreSafety => "pre-restore-safety",
    }
}

fn parse_dt(raw: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(raw)
        .map(|dt| dt.with_timezone(&Utc))
        .unwrap_or_else(|_| Utc::now())
}

impl BackupRepository for SqliteRepository {
    fn list_backups(&self, server_id: &str) -> DomainResult<Vec<BackupRecord>> {
        let conn = self.lock_conn()?;
        let mut stmt = conn
            .prepare(
                "SELECT id, server_id, filename, file_path, format, trigger_kind,
                        size_bytes, sha256, world_name, created_at, gdrive_file_id,
                        gdrive_synced_at, notes
                 FROM backups
                 WHERE server_id = ?1
                 ORDER BY created_at DESC",
            )
            .map_err(|e| DomainError::Storage(format!("Prepare list_backups failed: {e}")))?;

        let rows = stmt
            .query_map(params![server_id], |row| {
                let fmt: String = row.get(4)?;
                let trig: String = row.get(5)?;
                let created: String = row.get(9)?;
                let synced: Option<String> = row.get(11)?;
                let size: i64 = row.get(6)?;
                Ok(BackupRecord {
                    id: row.get(0)?,
                    server_id: row.get(1)?,
                    filename: row.get(2)?,
                    file_path: row.get(3)?,
                    format: parse_format(&fmt),
                    trigger: parse_trigger(&trig),
                    size_bytes: size.max(0) as u64,
                    sha256: row.get(7)?,
                    world_name: row.get(8)?,
                    created_at: parse_dt(&created),
                    gdrive_file_id: row.get(10)?,
                    gdrive_synced_at: synced.as_deref().map(parse_dt),
                    notes: row.get(12)?,
                })
            })
            .map_err(|e| DomainError::Storage(format!("Query list_backups failed: {e}")))?;

        let mut list = Vec::new();
        for r in rows {
            list.push(r.map_err(|e| DomainError::Storage(format!("Row error: {e}")))?);
        }
        Ok(list)
    }

    fn get_backup(&self, backup_id: &str) -> DomainResult<Option<BackupRecord>> {
        let conn = self.lock_conn()?;
        conn.query_row(
            "SELECT id, server_id, filename, file_path, format, trigger_kind,
                    size_bytes, sha256, world_name, created_at, gdrive_file_id,
                    gdrive_synced_at, notes
             FROM backups
             WHERE id = ?1",
            params![backup_id],
            |row| {
                let fmt: String = row.get(4)?;
                let trig: String = row.get(5)?;
                let created: String = row.get(9)?;
                let synced: Option<String> = row.get(11)?;
                let size: i64 = row.get(6)?;
                Ok(BackupRecord {
                    id: row.get(0)?,
                    server_id: row.get(1)?,
                    filename: row.get(2)?,
                    file_path: row.get(3)?,
                    format: parse_format(&fmt),
                    trigger: parse_trigger(&trig),
                    size_bytes: size.max(0) as u64,
                    sha256: row.get(7)?,
                    world_name: row.get(8)?,
                    created_at: parse_dt(&created),
                    gdrive_file_id: row.get(10)?,
                    gdrive_synced_at: synced.as_deref().map(parse_dt),
                    notes: row.get(12)?,
                })
            },
        )
        .optional()
        .map_err(|e| DomainError::Storage(format!("Query get_backup failed: {e}")))
    }

    fn insert_backup(&self, record: &BackupRecord) -> DomainResult<()> {
        let conn = self.lock_conn()?;
        conn.execute(
            "INSERT INTO backups (
                id, server_id, filename, file_path, format, trigger_kind,
                size_bytes, sha256, world_name, created_at, gdrive_file_id,
                gdrive_synced_at, notes
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
            params![
                record.id,
                record.server_id,
                record.filename,
                record.file_path,
                format_to_str(record.format),
                trigger_to_str(record.trigger),
                record.size_bytes as i64,
                record.sha256,
                record.world_name,
                record.created_at.to_rfc3339(),
                record.gdrive_file_id,
                record.gdrive_synced_at.map(|dt| dt.to_rfc3339()),
                record.notes
            ],
        )
        .map_err(|e| DomainError::Storage(format!("Insert backup failed: {e}")))?;
        Ok(())
    }

    fn update_backup_cloud_sync(
        &self,
        backup_id: &str,
        gdrive_file_id: &str,
        synced_at: DateTime<Utc>,
    ) -> DomainResult<()> {
        let conn = self.lock_conn()?;
        conn.execute(
            "UPDATE backups SET gdrive_file_id = ?1, gdrive_synced_at = ?2 WHERE id = ?3",
            params![gdrive_file_id, synced_at.to_rfc3339(), backup_id],
        )
        .map_err(|e| DomainError::Storage(format!("Update backup cloud sync failed: {e}")))?;
        Ok(())
    }

    fn delete_backup(&self, backup_id: &str) -> DomainResult<()> {
        let conn = self.lock_conn()?;
        conn.execute("DELETE FROM backups WHERE id = ?1", params![backup_id])
            .map_err(|e| DomainError::Storage(format!("Delete backup failed: {e}")))?;
        Ok(())
    }

    fn get_gdrive_config(&self) -> DomainResult<GoogleDriveConfig> {
        match self.get_setting_json("gdrive_config")? {
            Some(raw) => serde_json::from_str(&raw)
                .map_err(|e| DomainError::Storage(format!("Parse gdrive config failed: {e}"))),
            None => Ok(GoogleDriveConfig::default()),
        }
    }

    fn save_gdrive_config(&self, config: &GoogleDriveConfig) -> DomainResult<()> {
        let raw = serde_json::to_string(config)
            .map_err(|e| DomainError::Storage(format!("Serialize gdrive config failed: {e}")))?;
        self.set_setting_json("gdrive_config", &raw)
    }
}

fn action_to_str(action: StagedAction) -> &'static str {
    match action {
        StagedAction::Install => "install",
        StagedAction::Remove => "remove",
        StagedAction::Enable => "enable",
        StagedAction::Disable => "disable",
        StagedAction::Update => "update",
    }
}

fn parse_action(raw: &str) -> StagedAction {
    match raw {
        "remove" => StagedAction::Remove,
        "enable" => StagedAction::Enable,
        "disable" => StagedAction::Disable,
        "update" => StagedAction::Update,
        _ => StagedAction::Install,
    }
}

impl StagingRepository for SqliteRepository {
    fn list_staged(&self, server_id: &str) -> DomainResult<Vec<StagedOperation>> {
        let conn = self.lock_conn()?;
        let mut stmt = conn
            .prepare(
                "SELECT id, server_id, action, target_filename, staged_file_path, summary, created_at
                 FROM staged_operations
                 WHERE server_id = ?1
                 ORDER BY created_at ASC",
            )
            .map_err(|e| DomainError::Storage(format!("Prepare list_staged failed: {e}")))?;

        let rows = stmt
            .query_map(params![server_id], |row| {
                let action_str: String = row.get(2)?;
                let created: String = row.get(6)?;
                Ok(StagedOperation {
                    id: row.get(0)?,
                    server_id: row.get(1)?,
                    action: parse_action(&action_str),
                    target_filename: row.get(3)?,
                    staged_file_path: row.get(4)?,
                    summary: row.get(5)?,
                    created_at: parse_dt(&created),
                })
            })
            .map_err(|e| DomainError::Storage(format!("Query list_staged failed: {e}")))?;

        let mut list = Vec::new();
        for r in rows {
            list.push(r.map_err(|e| DomainError::Storage(format!("Row error: {e}")))?);
        }
        Ok(list)
    }

    fn insert_staged(&self, op: &StagedOperation) -> DomainResult<()> {
        let conn = self.lock_conn()?;
        conn.execute(
            "INSERT INTO staged_operations (id, server_id, action, target_filename, staged_file_path, summary, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                op.id,
                op.server_id,
                action_to_str(op.action),
                op.target_filename,
                op.staged_file_path,
                op.summary,
                op.created_at.to_rfc3339()
            ],
        )
        .map_err(|e| DomainError::Storage(format!("Insert staged op failed: {e}")))?;
        Ok(())
    }

    fn remove_staged(&self, op_id: &str) -> DomainResult<()> {
        let conn = self.lock_conn()?;
        conn.execute("DELETE FROM staged_operations WHERE id = ?1", params![op_id])
            .map_err(|e| DomainError::Storage(format!("Remove staged op failed: {e}")))?;
        Ok(())
    }

    fn clear_staged(&self, server_id: &str) -> DomainResult<()> {
        let conn = self.lock_conn()?;
        conn.execute(
            "DELETE FROM staged_operations WHERE server_id = ?1",
            params![server_id],
        )
        .map_err(|e| DomainError::Storage(format!("Clear staged ops failed: {e}")))?;
        Ok(())
    }
}

impl RoleRepository for SqliteRepository {
    fn list_roles(&self, server_id: &str) -> DomainResult<Vec<ServerRole>> {
        let conn = self.lock_conn()?;

        let query_roles = |c: &Connection| -> DomainResult<Vec<ServerRole>> {
            let mut stmt = c
                .prepare(
                    "SELECT id, server_id, name, slug, color, prefix, is_owner, is_default, permissions_json, updated_at
                     FROM server_roles
                     WHERE server_id = ?1
                     ORDER BY is_owner DESC, is_default ASC, name ASC",
                )
                .map_err(|e| DomainError::Storage(format!("Prepare list_roles failed: {e}")))?;

            let rows = stmt
                .query_map(params![server_id], |row| {
                    let is_owner_i: i64 = row.get(6)?;
                    let is_default_i: i64 = row.get(7)?;
                    let perms_raw: String = row.get(8)?;
                    let updated_raw: String = row.get(9)?;
                    let permissions: Vec<String> =
                        serde_json::from_str(&perms_raw).unwrap_or_default();
                    Ok(ServerRole {
                        id: row.get(0)?,
                        server_id: row.get(1)?,
                        name: row.get(2)?,
                        slug: row.get(3)?,
                        color: row.get(4)?,
                        prefix: row.get(5)?,
                        is_owner: is_owner_i != 0,
                        is_default: is_default_i != 0,
                        permissions,
                        updated_at: parse_dt(&updated_raw),
                    })
                })
                .map_err(|e| DomainError::Storage(format!("Query list_roles failed: {e}")))?;

            let mut list = Vec::new();
            for r in rows {
                list.push(r.map_err(|e| DomainError::Storage(format!("Role row error: {e}")))?);
            }
            Ok(list)
        };

        let existing = query_roles(&conn)?;
        if !existing.is_empty() {
            return Ok(existing);
        }

        // Auto-seed the default 4-tier roles (Owner, Admin, Moderator, Survival) on first access
        let defaults = default_roles_for_server(server_id);
        for role in &defaults {
            let perms_json = serde_json::to_string(&role.permissions)
                .map_err(|e| DomainError::Storage(format!("Serialize role perms failed: {e}")))?;
            conn.execute(
                "INSERT OR IGNORE INTO server_roles (
                    id, server_id, name, slug, color, prefix, is_owner, is_default, permissions_json, updated_at
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                params![
                    role.id,
                    role.server_id,
                    role.name,
                    role.slug,
                    role.color,
                    role.prefix,
                    i64::from(role.is_owner),
                    i64::from(role.is_default),
                    perms_json,
                    role.updated_at.to_rfc3339(),
                ],
            )
            .map_err(|e| DomainError::Storage(format!("Seed default roles failed: {e}")))?;
        }

        query_roles(&conn)
    }

    fn upsert_role(&self, role: &ServerRole) -> DomainResult<()> {
        let conn = self.lock_conn()?;
        let perms_json = serde_json::to_string(&role.permissions)
            .map_err(|e| DomainError::Storage(format!("Serialize role perms failed: {e}")))?;
        conn.execute(
            "INSERT INTO server_roles (
                id, server_id, name, slug, color, prefix, is_owner, is_default, permissions_json, updated_at
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
            ON CONFLICT(id) DO UPDATE SET
                name = excluded.name,
                slug = excluded.slug,
                color = excluded.color,
                prefix = excluded.prefix,
                permissions_json = excluded.permissions_json,
                updated_at = excluded.updated_at",
            params![
                role.id,
                role.server_id,
                role.name,
                role.slug,
                role.color,
                role.prefix,
                i64::from(role.is_owner),
                i64::from(role.is_default),
                perms_json,
                role.updated_at.to_rfc3339(),
            ],
        )
        .map_err(|e| DomainError::Storage(format!("Upsert role failed: {e}")))?;
        Ok(())
    }

    fn delete_role(&self, server_id: &str, role_id: &str) -> DomainResult<()> {
        let conn = self.lock_conn()?;
        let flags: Option<(i64, i64)> = conn
            .query_row(
                "SELECT is_owner, is_default FROM server_roles WHERE id = ?1 AND server_id = ?2",
                params![role_id, server_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()
            .map_err(|e| DomainError::Storage(format!("Check role flags failed: {e}")))?;

        let Some((is_owner, is_default)) = flags else {
            return Err(DomainError::NotFound("Role tidak ditemukan".into()));
        };

        if is_owner != 0 || is_default != 0 {
            return Err(DomainError::Validation(
                "Role bawaan Owner dan Survival tidak dapat dihapus".into(),
            ));
        }

        // Reassign any players holding this role back to the server's default Survival role
        let default_role_id: Option<String> = conn
            .query_row(
                "SELECT id FROM server_roles WHERE server_id = ?1 AND is_default = 1 LIMIT 1",
                params![server_id],
                |row| row.get(0),
            )
            .optional()
            .map_err(|e| DomainError::Storage(format!("Lookup default role failed: {e}")))?;

        if let Some(def_id) = default_role_id {
            let now = Utc::now().to_rfc3339();
            conn.execute(
                "UPDATE player_role_assignments SET role_id = ?1, updated_at = ?2 WHERE server_id = ?3 AND role_id = ?4",
                params![def_id, now, server_id, role_id],
            )
            .map_err(|e| DomainError::Storage(format!("Reassign players on role delete failed: {e}")))?;
        }

        conn.execute(
            "DELETE FROM server_roles WHERE id = ?1 AND server_id = ?2",
            params![role_id, server_id],
        )
        .map_err(|e| DomainError::Storage(format!("Delete role failed: {e}")))?;
        Ok(())
    }

    fn list_player_roles(&self, server_id: &str) -> DomainResult<Vec<PlayerRoleAssignment>> {
        let conn = self.lock_conn()?;
        let mut stmt = conn
            .prepare(
                "SELECT a.server_id, a.username, a.role_id, r.name, r.slug, r.color, r.is_owner, a.updated_at
                 FROM player_role_assignments a
                 INNER JOIN server_roles r ON r.id = a.role_id
                 WHERE a.server_id = ?1
                 ORDER BY r.is_owner DESC, a.username COLLATE NOCASE ASC",
            )
            .map_err(|e| DomainError::Storage(format!("Prepare list_player_roles failed: {e}")))?;

        let rows = stmt
            .query_map(params![server_id], |row| {
                let is_owner_i: i64 = row.get(6)?;
                let updated_raw: String = row.get(7)?;
                Ok(PlayerRoleAssignment {
                    server_id: row.get(0)?,
                    username: row.get(1)?,
                    role_id: row.get(2)?,
                    role_name: row.get(3)?,
                    role_slug: row.get(4)?,
                    role_color: row.get(5)?,
                    is_owner: is_owner_i != 0,
                    updated_at: parse_dt(&updated_raw),
                })
            })
            .map_err(|e| DomainError::Storage(format!("Query list_player_roles failed: {e}")))?;

        let mut list = Vec::new();
        for r in rows {
            list.push(
                r.map_err(|e| DomainError::Storage(format!("Player role row error: {e}")))?,
            );
        }
        Ok(list)
    }

    fn assign_player_role(&self, server_id: &str, username: &str, role_id: &str) -> DomainResult<()> {
        let conn = self.lock_conn()?;
        let exists: Option<String> = conn
            .query_row(
                "SELECT id FROM server_roles WHERE id = ?1 AND server_id = ?2",
                params![role_id, server_id],
                |row| row.get(0),
            )
            .optional()
            .map_err(|e| DomainError::Storage(format!("Verify target role failed: {e}")))?;
        if exists.is_none() {
            return Err(DomainError::NotFound(
                "Role target tidak ditemukan pada server ini".into(),
            ));
        }

        let now = Utc::now().to_rfc3339();
        conn.execute(
            "INSERT INTO player_role_assignments (server_id, username, role_id, updated_at)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(server_id, username) DO UPDATE SET
                role_id = excluded.role_id,
                updated_at = excluded.updated_at",
            params![server_id, username, role_id, now],
        )
        .map_err(|e| DomainError::Storage(format!("Assign player role failed: {e}")))?;
        Ok(())
    }

    fn remove_player_role(&self, server_id: &str, username: &str) -> DomainResult<()> {
        let conn = self.lock_conn()?;
        conn.execute(
            "DELETE FROM player_role_assignments WHERE server_id = ?1 AND username = ?2",
            params![server_id, username],
        )
        .map_err(|e| DomainError::Storage(format!("Remove player role failed: {e}")))?;
        Ok(())
    }
}

