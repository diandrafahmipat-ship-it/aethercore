use std::path::{Path, PathBuf};

use walkdir::WalkDir;

use crate::domain::error::{DomainError, DomainResult};
use crate::domain::security::sanitize_slug;
use crate::domain::server::ServerInstance;
use crate::domain::worlds::{CreateWorldRequest, DimensionKind, WorldInfo};
use crate::infrastructure::backup::archiver::{export_world_zip, extract_archive_safely};
use crate::infrastructure::crossplay::config_patcher::{
    patch_properties_content, sync_server_properties,
};

fn dir_size_bytes(path: &Path) -> u64 {
    if !path.exists() {
        return 0;
    }
    WalkDir::new(path)
        .into_iter()
        .filter_map(Result::ok)
        .filter_map(|e| e.metadata().ok())
        .filter(|m| m.is_file())
        .map(|m| m.len())
        .sum()
}

/// Scans `server_dir` for all Minecraft worlds (directories containing `level.dat` or matching `active_world`)
/// and aggregates dimension sizes (Overworld, Nether, End).
pub fn list_worlds(server: &ServerInstance) -> DomainResult<Vec<WorldInfo>> {
    let dir = Path::new(&server.server_dir);
    let mut world_names = std::collections::BTreeSet::new();
    world_names.insert(server.active_world.clone());

    if dir.exists() {
        if let Ok(entries) = std::fs::read_dir(dir) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.is_dir() {
                    let name = entry.file_name().to_string_lossy().into_owned();
                    if name.ends_with("_nether") || name.ends_with("_the_end") {
                        continue;
                    }
                    if p.join("level.dat").exists() || p.join(".aethercore-world").exists() {
                        world_names.insert(name);
                    }
                }
            }
        }
    }

    let mut result = Vec::new();
    for name in world_names {
        let ow = dir.join(&name);
        let nether = dir.join(format!("{name}_nether"));
        let end = dir.join(format!("{name}_the_end"));

        let overworld_bytes = dir_size_bytes(&ow);
        let nether_bytes = dir_size_bytes(&nether);
        let end_bytes = dir_size_bytes(&end);

        let last_modified = ow
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .map(|st| chrono::DateTime::<chrono::Utc>::from(st).to_rfc3339());

        result.push(WorldInfo {
            is_active: name == server.active_world,
            name,
            overworld_bytes,
            nether_bytes,
            end_bytes,
            total_bytes: overworld_bytes + nether_bytes + end_bytes,
            has_nether: nether.exists(),
            has_end: end.exists(),
            seed: None,
            last_modified,
        });
    }

    result.sort_by(|a, b| b.is_active.cmp(&a.is_active).then_with(|| a.name.cmp(&b.name)));
    Ok(result)
}

/// Prepares a new world directory and optionally activates it in `server.properties` with seed/type/difficulty/hardcore.
pub fn create_world(
    server: &mut ServerInstance,
    req: &CreateWorldRequest,
) -> DomainResult<WorldInfo> {
    let safe_name = sanitize_slug(&req.name)?;
    let dir = Path::new(&server.server_dir);
    let world_dir = dir.join(&safe_name);
    if world_dir.exists() {
        return Err(DomainError::Conflict(format!(
            "World `{safe_name}` already exists"
        )));
    }
    std::fs::create_dir_all(&world_dir)?;
    std::fs::write(world_dir.join(".aethercore-world"), "created\n")?;

    if req.activate_immediately {
        server.active_world = safe_name.clone();
        server.difficulty = req.difficulty.clone();
        sync_server_properties(server)?;

        let props_path = dir.join("server.properties");
        let existing = std::fs::read_to_string(&props_path).unwrap_or_default();
        let mut extra = std::collections::BTreeMap::new();
        extra.insert("level-name".into(), safe_name.clone());
        extra.insert("level-type".into(), req.level_type.clone());
        extra.insert("hardcore".into(), req.hardcore.to_string());
        if let Some(seed) = &req.seed {
            extra.insert("level-seed".into(), seed.trim().to_string());
        } else {
            extra.insert("level-seed".into(), String::new());
        }
        std::fs::write(&props_path, patch_properties_content(&existing, &extra))?;
    }

    Ok(WorldInfo {
        name: safe_name,
        is_active: req.activate_immediately,
        overworld_bytes: 0,
        nether_bytes: 0,
        end_bytes: 0,
        total_bytes: 0,
        has_nether: false,
        has_end: false,
        seed: req.seed.clone(),
        last_modified: Some(chrono::Utc::now().to_rfc3339()),
    })
}

/// Resets Nether (`<world>_nether`) or End (`<world>_the_end`) dimension folder cleanly.
pub fn reset_dimension(
    server: &ServerInstance,
    world_name: &str,
    dimension: DimensionKind,
) -> DomainResult<()> {
    let safe_world = sanitize_slug(world_name)?;
    let suffix = match dimension {
        DimensionKind::Nether => "_nether",
        DimensionKind::End => "_the_end",
    };
    let target = Path::new(&server.server_dir).join(format!("{safe_world}{suffix}"));
    if target.exists() {
        std::fs::remove_dir_all(&target)?;
    }
    // Also clean Paper/Vanilla dimension subfolder inside main world dir if present
    let vanilla_sub = match dimension {
        DimensionKind::Nether => "DIM-1",
        DimensionKind::End => "DIM1",
    };
    let sub_target = Path::new(&server.server_dir)
        .join(&safe_world)
        .join(vanilla_sub);
    if sub_target.exists() {
        std::fs::remove_dir_all(&sub_target)?;
    }
    Ok(())
}

/// Imports a world from a `.zip` file or an existing directory with path traversal validation.
pub fn import_world(
    server: &ServerInstance,
    source_path: &Path,
    target_world_name: &str,
) -> DomainResult<String> {
    let safe_name = sanitize_slug(target_world_name)?;
    let dest = Path::new(&server.server_dir).join(&safe_name);
    if dest.exists() {
        return Err(DomainError::Conflict(format!(
            "Target world `{safe_name}` already exists"
        )));
    }

    if source_path.is_file() {
        let lower = source_path
            .file_name()
            .map(|s| s.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        if !lower.ends_with(".zip") && !lower.ends_with(".tar.zst") {
            return Err(DomainError::Validation(
                "World import file must be a .zip or .tar.zst archive".into(),
            ));
        }
        extract_archive_safely(source_path, &dest)?;
        // Unwrap single nested root directory containing level.dat if zip was packed with a wrapper folder
        unwrap_nested_world_dir(&dest)?;
    } else if source_path.is_dir() {
        copy_dir_recursive(source_path, &dest)?;
    } else {
        return Err(DomainError::NotFound(format!(
            "Import source not found: {}",
            source_path.display()
        )));
    }

    Ok(safe_name)
}

fn unwrap_nested_world_dir(dest: &Path) -> DomainResult<()> {
    if dest.join("level.dat").exists() {
        return Ok(());
    }
    let entries: Vec<PathBuf> = std::fs::read_dir(dest)?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .collect();
    if entries.len() == 1 && entries[0].is_dir() && entries[0].join("level.dat").exists() {
        let nested = &entries[0];
        let tmp = dest.with_extension("unwrap_tmp");
        std::fs::rename(nested, &tmp)?;
        std::fs::remove_dir_all(dest)?;
        std::fs::rename(&tmp, dest)?;
    }
    Ok(())
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> DomainResult<()> {
    std::fs::create_dir_all(dst)?;
    for entry in WalkDir::new(src).into_iter().filter_map(Result::ok) {
        let p = entry.path();
        if p.file_name().and_then(|n| n.to_str()) == Some("session.lock") {
            continue;
        }
        let Ok(rel) = p.strip_prefix(src) else {
            continue;
        };
        if rel.as_os_str().is_empty() {
            continue;
        }
        let target = dst.join(rel);
        if p.is_dir() {
            std::fs::create_dir_all(&target)?;
        } else if p.is_file() {
            if let Some(parent) = target.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::copy(p, &target)?;
        }
    }
    Ok(())
}

/// Exports a world (plus `_nether` and `_the_end`) to a `.zip` file.
pub fn export_world(
    server: &ServerInstance,
    world_name: &str,
    dest_zip: &Path,
) -> DomainResult<u64> {
    let safe_world = sanitize_slug(world_name)?;
    export_world_zip(Path::new(&server.server_dir), &safe_world, dest_zip)
}
