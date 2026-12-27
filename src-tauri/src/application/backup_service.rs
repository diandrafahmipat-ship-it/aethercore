use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use chrono::Utc;
use uuid::Uuid;

use crate::application::events::EventSink;
use crate::domain::backup::{
    BackupProgressEvent, BackupRecord, BackupStage, BackupTrigger,
};
use crate::domain::error::{DomainError, DomainResult};
use crate::domain::ports::{BackupRepository, SecretStore};
use crate::domain::server::ServerInstance;
use crate::infrastructure::backup::archiver::{create_backup_archive, extract_archive_safely};
use crate::infrastructure::backup::gdrive::{
    delete_remote_file, ensure_drive_folder, get_valid_access_token, list_remote_backups,
    resumable_upload_file,
};
use crate::infrastructure::backup::retention::select_backups_to_prune;
use crate::infrastructure::process::runner::{wait_for_save_flush, RunningServerHandle};
use crate::infrastructure::providers::http::HttpClient;

/// Abstraction over a running server's console channel for the atomic hot-backup protocol.
/// Allows deterministic unit testing of the `save-off` -> `save-all flush` -> `save-on` Drop invariant.
pub trait HotBackupConsole: Send + Sync {
    fn send_blocking_command(&self, cmd: &str) -> DomainResult<()>;
    fn wait_save_flush_blocking(&self, timeout: Duration) -> bool;
}

/// RAII Drop guard guaranteeing `save-on` is ALWAYS re-enabled on a live server
/// regardless of whether the backup succeeds, fails, or is cancelled.
pub struct SaveOnGuard<'a> {
    console: &'a dyn HotBackupConsole,
    armed: bool,
}

impl<'a> SaveOnGuard<'a> {
    pub fn engage(console: &'a dyn HotBackupConsole) -> DomainResult<Self> {
        console.send_blocking_command("save-off")?;
        Ok(Self {
            console,
            armed: true,
        })
    }

    pub fn disarm_and_reenable(mut self) -> DomainResult<()> {
        self.armed = false;
        self.console.send_blocking_command("save-on")
    }
}

impl Drop for SaveOnGuard<'_> {
    fn drop(&mut self) {
        if self.armed {
            let _ = self.console.send_blocking_command("save-on");
            self.armed = false;
        }
    }
}

/// Executes the strict atomic hot-backup state machine:
/// 1. `save-off` (protected by `SaveOnGuard`)
/// 2. `save-all flush` + wait for save acknowledgement (bounded timeout)
/// 3. Run archive closure (`work`)
/// 4. Guaranteed `save-on` (via guard even if `work` returns `Err`)
pub fn run_hot_backup_protocol<T, F>(
    console: &dyn HotBackupConsole,
    flush_timeout: Duration,
    work: F,
) -> DomainResult<T>
where
    F: FnOnce() -> DomainResult<T>,
{
    let guard = SaveOnGuard::engage(console)?;
    console.send_blocking_command("save-all flush")?;
    let _flushed = console.wait_save_flush_blocking(flush_timeout);
    let result = work();
    // Explicitly send save-on (if this fails, Drop will not double-send; preserve primary work error if any)
    let reenable_res = guard.disarm_and_reenable();
    match result {
        Ok(val) => {
            reenable_res?;
            Ok(val)
        }
        Err(err) => Err(err),
    }
}

/// Live adapter bridging `RunningServerHandle` to `HotBackupConsole`.
struct LiveRunnerHotConsole {
    handle: Arc<RunningServerHandle>,
    rt: tokio::runtime::Handle,
}

impl HotBackupConsole for LiveRunnerHotConsole {
    fn send_blocking_command(&self, cmd: &str) -> DomainResult<()> {
        self.handle
            .stdin_tx
            .try_send(cmd.to_string())
            .map_err(|e| DomainError::Backup(format!("Failed sending `{cmd}` to server: {e}")))
    }

    fn wait_save_flush_blocking(&self, timeout: Duration) -> bool {
        let notify = Arc::clone(&self.handle.save_notify);
        self.rt.block_on(wait_for_save_flush(&notify, timeout))
    }
}

pub fn backups_dir_for(app_data_dir: &Path, server_slug: &str) -> PathBuf {
    app_data_dir.join("backups").join(server_slug)
}

/// Executes a full local (and optionally Google Drive synced) backup for a server.
#[allow(clippy::too_many_arguments)]
pub async fn perform_backup(
    app_data_dir: &Path,
    backup_repo: Arc<dyn BackupRepository>,
    secret_store: Arc<dyn SecretStore>,
    http: HttpClient,
    events: Arc<dyn EventSink>,
    server: &ServerInstance,
    running_handle: Option<Arc<RunningServerHandle>>,
    trigger: BackupTrigger,
    notes: Option<String>,
) -> DomainResult<BackupRecord> {
    let format = server.reliability.backup_format;
    let ts = Utc::now().format("%Y%m%d-%H%M%S");
    let filename = format!("{}-{}-{}.{}", server.slug, server.active_world, ts, format.extension());
    let output_path = backups_dir_for(app_data_dir, &server.slug).join(&filename);

    emit_progress(
        &events,
        &server.id,
        BackupStage::Preparing,
        5.0,
        "Preparing backup snapshot...",
    );

    let server_dir = PathBuf::from(&server.server_dir);
    let world_name = server.active_world.clone();
    let out_clone = output_path.clone();
    let events_c = Arc::clone(&events);
    let server_id = server.id.clone();
    let rt_handle = tokio::runtime::Handle::current();

    let artifact = tokio::task::spawn_blocking(move || {
        if let Some(handle) = running_handle {
            emit_progress(
                &events_c,
                &server_id,
                BackupStage::FlushingWorld,
                15.0,
                "Running save-off & save-all flush for chunk consistency...",
            );
            let console = LiveRunnerHotConsole {
                handle,
                rt: rt_handle,
            };
            run_hot_backup_protocol(&console, Duration::from_secs(20), || {
                emit_progress(
                    &events_c,
                    &server_id,
                    BackupStage::Archiving,
                    35.0,
                    "Compressing world & configuration archive...",
                );
                create_backup_archive(&server_dir, &world_name, &out_clone, format)
            })
        } else {
            emit_progress(
                &events_c,
                &server_id,
                BackupStage::Archiving,
                30.0,
                "Compressing offline world archive...",
            );
            create_backup_archive(&server_dir, &world_name, &out_clone, format)
        }
    })
    .await
    .map_err(|e| DomainError::Backup(format!("Backup worker join error: {e}")))??;

    let mut record = BackupRecord {
        id: Uuid::new_v4().to_string(),
        server_id: server.id.clone(),
        filename: filename.clone(),
        file_path: output_path.to_string_lossy().into_owned(),
        format,
        trigger,
        size_bytes: artifact.size_bytes,
        sha256: artifact.sha256,
        world_name: server.active_world.clone(),
        created_at: Utc::now(),
        gdrive_file_id: None,
        gdrive_synced_at: None,
        notes,
    };
    backup_repo.insert_backup(&record)?;

    // Enforce local retention policy
    emit_progress(
        &events,
        &server.id,
        BackupStage::Pruning,
        75.0,
        "Applying retention policy...",
    );
    prune_local_backups(
        backup_repo.as_ref(),
        &server.id,
        server.reliability.backup_retention_count,
        (server.reliability.backup_retention_max_gb * 1_073_741_824.0) as u64,
    )?;

    // Optional Google Drive Cloud Sync
    if server.reliability.backup_cloud_sync {
        if let Ok(gdrive_cfg) = backup_repo.get_gdrive_config() {
            if gdrive_cfg.connected {
                emit_progress(
                    &events,
                    &server.id,
                    BackupStage::UploadingCloud,
                    80.0,
                    "Uploading backup to Google Drive (resumable chunks)...",
                );
                if let Ok(file_id) = upload_backup_record_to_gdrive(
                    &http,
                    backup_repo.as_ref(),
                    secret_store.as_ref(),
                    &events,
                    server,
                    &record,
                )
                .await
                {
                    record.gdrive_file_id = Some(file_id);
                    record.gdrive_synced_at = Some(Utc::now());
                }
            }
        }
    }

    emit_progress(
        &events,
        &server.id,
        BackupStage::Completed,
        100.0,
        "Backup completed cleanly.",
    );

    Ok(record)
}

pub fn prune_local_backups(
    backup_repo: &dyn BackupRepository,
    server_id: &str,
    max_count: u32,
    max_total_bytes: u64,
) -> DomainResult<usize> {
    let existing = backup_repo.list_backups(server_id)?;
    let to_prune = select_backups_to_prune(&existing, max_count, max_total_bytes);
    let mut removed = 0usize;
    for old in to_prune {
        let p = Path::new(&old.file_path);
        if p.exists() {
            let _ = std::fs::remove_file(p);
        }
        backup_repo.delete_backup(&old.id)?;
        removed += 1;
    }
    Ok(removed)
}

/// Uploads a local `BackupRecord` to `AetherCore Backups/<ServerName>` on Google Drive and prunes old remote files.
pub async fn upload_backup_record_to_gdrive(
    http: &HttpClient,
    backup_repo: &dyn BackupRepository,
    secret_store: &dyn SecretStore,
    events: &Arc<dyn EventSink>,
    server: &ServerInstance,
    record: &BackupRecord,
) -> DomainResult<String> {
    let mut gdrive_cfg = backup_repo.get_gdrive_config()?;
    if !gdrive_cfg.connected {
        return Err(DomainError::Cloud("Google Drive is not connected".into()));
    }
    let token = get_valid_access_token(http, secret_store).await?;

    let root_id = match gdrive_cfg.root_folder_id.clone() {
        Some(id) if !id.is_empty() => id,
        _ => {
            let id = ensure_drive_folder(http, &token, &gdrive_cfg.root_folder_name, None).await?;
            gdrive_cfg.root_folder_id = Some(id.clone());
            backup_repo.save_gdrive_config(&gdrive_cfg)?;
            id
        }
    };

    let server_folder_id =
        ensure_drive_folder(http, &token, &server.name, Some(&root_id)).await?;

    let events_c = Arc::clone(events);
    let sid = server.id.clone();
    let file_id = resumable_upload_file(
        http,
        &token,
        &server_folder_id,
        Path::new(&record.file_path),
        &record.filename,
        move |uploaded, total| {
            let pct = if total > 0 {
                80.0 + (uploaded as f32 / total as f32) * 18.0
            } else {
                90.0
            };
            emit_progress(
                &events_c,
                &sid,
                BackupStage::UploadingCloud,
                pct,
                &format!(
                    "Uploading to Google Drive ({:.1} / {:.1} MB)...",
                    uploaded as f64 / 1_048_576.0,
                    total as f64 / 1_048_576.0
                ),
            );
        },
    )
    .await?;

    backup_repo.update_backup_cloud_sync(&record.id, &file_id, Utc::now())?;

    // Auto-prune excess remote Drive backups if enabled
    if gdrive_cfg.auto_prune_remote {
        if let Ok(remote_list) =
            list_remote_backups(http, &token, &server_folder_id, &server.name).await
        {
            let keep = gdrive_cfg.max_remote_backups.max(1) as usize;
            for excess in remote_list.into_iter().skip(keep) {
                let _ = delete_remote_file(http, &token, &excess.file_id).await;
            }
        }
    }

    Ok(file_id)
}

/// Restores an archive safely into `server_dir` (caller MUST stop server & create PreRestoreSafety snapshot first).
pub async fn restore_archive_into_server(
    archive_path: PathBuf,
    server_dir: PathBuf,
    world_name: String,
) -> DomainResult<()> {
    tokio::task::spawn_blocking(move || {
        // Clear current active world folders before clean restore to avoid stale region files
        for suffix in ["", "_nether", "_the_end"] {
            let wdir = server_dir.join(format!("{world_name}{suffix}"));
            if wdir.exists() {
                std::fs::remove_dir_all(&wdir)?;
            }
        }
        extract_archive_safely(&archive_path, &server_dir)
    })
    .await
    .map_err(|e| DomainError::Backup(format!("Restore worker join error: {e}")))?
}

fn emit_progress(
    events: &Arc<dyn EventSink>,
    server_id: &str,
    stage: BackupStage,
    progress_pct: f32,
    message: &str,
) {
    events.emit_backup_progress(BackupProgressEvent {
        server_id: server_id.to_string(),
        stage,
        progress_pct,
        message: message.to_string(),
    });
}
