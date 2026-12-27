use std::path::{Path, PathBuf};

use chrono::Utc;
use uuid::Uuid;

use crate::domain::error::{DomainError, DomainResult};
use crate::domain::mods::{StagedAction, StagedOperation};
use crate::domain::ports::StagingRepository;
use crate::domain::security::sanitize_filename;
use crate::domain::server::ServerInstance;

pub fn staging_dir_for(server_dir: &Path) -> PathBuf {
    server_dir.join(".aethercore").join("staging")
}

pub fn addon_dir_for(server: &ServerInstance) -> PathBuf {
    Path::new(&server.server_dir).join(server.engine.addon_folder())
}

/// Queues a staged addon operation when the server is currently running,
/// or executes it immediately when the server is offline.
pub fn queue_or_apply_file_install(
    repo: &dyn StagingRepository,
    server: &ServerInstance,
    server_running: bool,
    source_file: &Path,
    target_filename: &str,
    summary: String,
) -> DomainResult<bool> {
    let safe_name = sanitize_filename(target_filename)?;
    let addon_dir = addon_dir_for(server);
    std::fs::create_dir_all(&addon_dir)?;

    if !server_running {
        let dest = addon_dir.join(&safe_name);
        std::fs::copy(source_file, &dest)?;
        return Ok(false); // Applied immediately, not staged
    }

    let stage_dir = staging_dir_for(Path::new(&server.server_dir));
    std::fs::create_dir_all(&stage_dir)?;
    let op_id = Uuid::new_v4().to_string();
    let staged_path = stage_dir.join(format!("{op_id}-{safe_name}"));
    std::fs::copy(source_file, &staged_path)?;

    let op = StagedOperation {
        id: op_id,
        server_id: server.id.clone(),
        action: StagedAction::Install,
        target_filename: safe_name,
        staged_file_path: Some(staged_path.to_string_lossy().into_owned()),
        summary,
        created_at: Utc::now(),
    };
    repo.insert_staged(&op)?;
    Ok(true) // Staged for Safe Restart
}

/// Queues or immediately toggles an addon between `.jar` and `.jar.disabled`.
pub fn queue_or_apply_toggle(
    repo: &dyn StagingRepository,
    server: &ServerInstance,
    server_running: bool,
    filename: &str,
) -> DomainResult<bool> {
    let safe_name = sanitize_filename(filename)?;
    let is_disabled = safe_name.ends_with(".disabled");
    let action = if is_disabled {
        StagedAction::Enable
    } else {
        StagedAction::Disable
    };

    if !server_running {
        apply_toggle_now(&addon_dir_for(server), &safe_name, action)?;
        return Ok(false);
    }

    let op = StagedOperation {
        id: Uuid::new_v4().to_string(),
        server_id: server.id.clone(),
        action,
        target_filename: safe_name.clone(),
        staged_file_path: None,
        summary: format!(
            "{} `{}` on Safe Restart",
            if action == StagedAction::Enable {
                "Enable"
            } else {
                "Disable"
            },
            safe_name
        ),
        created_at: Utc::now(),
    };
    repo.insert_staged(&op)?;
    Ok(true)
}

/// Queues or immediately removes an addon `.jar` file.
pub fn queue_or_apply_remove(
    repo: &dyn StagingRepository,
    server: &ServerInstance,
    server_running: bool,
    filename: &str,
) -> DomainResult<bool> {
    let safe_name = sanitize_filename(filename)?;

    if !server_running {
        let target = addon_dir_for(server).join(&safe_name);
        if target.exists() {
            std::fs::remove_file(target)?;
        }
        return Ok(false);
    }

    let op = StagedOperation {
        id: Uuid::new_v4().to_string(),
        server_id: server.id.clone(),
        action: StagedAction::Remove,
        target_filename: safe_name.clone(),
        staged_file_path: None,
        summary: format!("Remove `{safe_name}` on Safe Restart"),
        created_at: Utc::now(),
    };
    repo.insert_staged(&op)?;
    Ok(true)
}

/// Atomically applies all queued staging operations for an offline server, then cleans up staging files.
pub fn apply_all_staged_operations(
    repo: &dyn StagingRepository,
    server: &ServerInstance,
) -> DomainResult<usize> {
    let ops = repo.list_staged(&server.id)?;
    if ops.is_empty() {
        return Ok(0);
    }

    let addon_dir = addon_dir_for(server);
    std::fs::create_dir_all(&addon_dir)?;

    let mut applied = 0usize;
    for op in &ops {
        let safe_name = sanitize_filename(&op.target_filename)?;
        match op.action {
            StagedAction::Install | StagedAction::Update => {
                if let Some(staged_str) = &op.staged_file_path {
                    let staged = Path::new(staged_str);
                    if staged.exists() {
                        let dest = addon_dir.join(&safe_name);
                        // Atomic rename when same filesystem, copy+remove fallback across mounts
                        if std::fs::rename(staged, &dest).is_err() {
                            std::fs::copy(staged, &dest)?;
                            let _ = std::fs::remove_file(staged);
                        }
                        applied += 1;
                    }
                }
            }
            StagedAction::Remove => {
                let target = addon_dir.join(&safe_name);
                if target.exists() {
                    std::fs::remove_file(&target)?;
                }
                applied += 1;
            }
            StagedAction::Enable | StagedAction::Disable => {
                let _ = apply_toggle_now(&addon_dir, &safe_name, op.action);
                applied += 1;
            }
        }
    }

    repo.clear_staged(&server.id)?;
    Ok(applied)
}

fn apply_toggle_now(addon_dir: &Path, safe_name: &str, action: StagedAction) -> DomainResult<()> {
    let current = addon_dir.join(safe_name);
    if !current.exists() {
        return Err(DomainError::NotFound(format!(
            "Addon file `{safe_name}` not found"
        )));
    }
    let next_name = match action {
        StagedAction::Enable => safe_name
            .strip_suffix(".disabled")
            .unwrap_or(safe_name)
            .to_string(),
        StagedAction::Disable => {
            if safe_name.ends_with(".disabled") {
                safe_name.to_string()
            } else {
                format!("{safe_name}.disabled")
            }
        }
        _ => safe_name.to_string(),
    };
    let next_path = addon_dir.join(next_name);
    std::fs::rename(current, next_path)?;
    Ok(())
}
