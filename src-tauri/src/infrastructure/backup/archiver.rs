use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};
use walkdir::WalkDir;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::domain::backup::BackupFormat;
use crate::domain::error::{DomainError, DomainResult};
use crate::domain::security::{ensure_contained_path, sanitize_relative_path};

#[derive(Debug, Clone)]
pub struct ArchiveArtifact {
    pub size_bytes: u64,
    pub sha256: String,
}

/// Collects relative paths to include in a server world + essential configuration backup.
pub fn collect_backup_targets(server_dir: &Path, world_name: &str) -> Vec<PathBuf> {
    let mut targets = Vec::new();
    let candidates = [
        world_name.to_string(),
        format!("{world_name}_nether"),
        format!("{world_name}_the_end"),
        "server.properties".to_string(),
        "ops.json".to_string(),
        "whitelist.json".to_string(),
        "banned-players.json".to_string(),
        "banned-ips.json".to_string(),
        "config".to_string(),
        "plugins/Geyser-Spigot/config.yml".to_string(),
        "plugins/floodgate/config.yml".to_string(),
    ];

    for rel in candidates {
        let full = server_dir.join(&rel);
        if full.exists() {
            targets.push(PathBuf::from(rel));
        }
    }
    targets
}

/// Creates a compressed backup archive (`.tar.zst` or `.zip`) skipping volatile `session.lock` files.
pub fn create_backup_archive(
    server_dir: &Path,
    world_name: &str,
    output_path: &Path,
    format: BackupFormat,
) -> DomainResult<ArchiveArtifact> {
    if let Some(parent) = output_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let targets = collect_backup_targets(server_dir, world_name);
    if targets.is_empty() {
        return Err(DomainError::Backup(format!(
            "No world or config files found in {}",
            server_dir.display()
        )));
    }

    let part_path = output_path.with_extension("part");
    match format {
        BackupFormat::TarZst => write_tar_zst(server_dir, &targets, &part_path)?,
        BackupFormat::Zip => write_zip(server_dir, &targets, &part_path)?,
    }

    std::fs::rename(&part_path, output_path)?;
    compute_file_artifact(output_path)
}

fn should_skip_entry(path: &Path) -> bool {
    path.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|name| name == "session.lock" || name.ends_with(".tmp"))
}

fn write_tar_zst(server_dir: &Path, targets: &[PathBuf], out_path: &Path) -> DomainResult<()> {
    let out_file = File::create(out_path)?;
    // Level 3 Zstd provides excellent compression ratio with minimal CPU impact on laptops
    let encoder = zstd::stream::write::Encoder::new(out_file, 3)
        .map_err(|e| DomainError::Archive(format!("Failed initializing Zstd encoder: {e}")))?;
    let mut tar_builder = tar::Builder::new(encoder);

    for rel_target in targets {
        let full_target = server_dir.join(rel_target);
        if full_target.is_file() {
            if !should_skip_entry(&full_target) {
                tar_builder
                    .append_path_with_name(&full_target, rel_target)
                    .map_err(|e| DomainError::Archive(format!("Tar append file error: {e}")))?;
            }
        } else if full_target.is_dir() {
            for entry in WalkDir::new(&full_target).into_iter().filter_map(Result::ok) {
                let p = entry.path();
                if should_skip_entry(p) {
                    continue;
                }
                let Ok(rel) = p.strip_prefix(server_dir) else {
                    continue;
                };
                if rel.as_os_str().is_empty() {
                    continue;
                }
                if p.is_file() {
                    tar_builder
                        .append_path_with_name(p, rel)
                        .map_err(|e| DomainError::Archive(format!("Tar append error: {e}")))?;
                } else if p.is_dir() {
                    let _ = tar_builder.append_dir(rel, p);
                }
            }
        }
    }

    let encoder = tar_builder
        .into_inner()
        .map_err(|e| DomainError::Archive(format!("Tar finalize failed: {e}")))?;
    encoder
        .finish()
        .map_err(|e| DomainError::Archive(format!("Zstd finish failed: {e}")))?;
    Ok(())
}

fn write_zip(server_dir: &Path, targets: &[PathBuf], out_path: &Path) -> DomainResult<()> {
    let out_file = File::create(out_path)?;
    let mut zip = ZipWriter::new(out_file);
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

    for rel_target in targets {
        let full_target = server_dir.join(rel_target);
        if full_target.is_file() {
            if !should_skip_entry(&full_target) {
                let name = rel_target.to_string_lossy().replace('\\', "/");
                zip.start_file(name, options)
                    .map_err(|e| DomainError::Archive(format!("Zip start_file failed: {e}")))?;
                let mut f = File::open(&full_target)?;
                std::io::copy(&mut f, &mut zip)?;
            }
        } else if full_target.is_dir() {
            for entry in WalkDir::new(&full_target).into_iter().filter_map(Result::ok) {
                let p = entry.path();
                if should_skip_entry(p) {
                    continue;
                }
                let Ok(rel) = p.strip_prefix(server_dir) else {
                    continue;
                };
                if rel.as_os_str().is_empty() {
                    continue;
                }
                let name = rel.to_string_lossy().replace('\\', "/");
                if p.is_dir() {
                    let _ = zip.add_directory(format!("{name}/"), options);
                } else if p.is_file() {
                    zip.start_file(name, options)
                        .map_err(|e| DomainError::Archive(format!("Zip start_file failed: {e}")))?;
                    let mut f = File::open(p)?;
                    std::io::copy(&mut f, &mut zip)?;
                }
            }
        }
    }

    zip.finish()
        .map_err(|e| DomainError::Archive(format!("Zip finish failed: {e}")))?;
    Ok(())
}

/// Safely extracts a `.tar.zst` or `.zip` archive into `dest_dir`, blocking any path traversal or symlink escapes.
pub fn extract_archive_safely(archive_path: &Path, dest_dir: &Path) -> DomainResult<()> {
    std::fs::create_dir_all(dest_dir)?;
    let name_lower = archive_path
        .file_name()
        .map(|s| s.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();

    if name_lower.ends_with(".tar.zst") || name_lower.ends_with(".tzst") {
        let file = File::open(archive_path)?;
        let decoder = zstd::stream::read::Decoder::new(file)
            .map_err(|e| DomainError::Archive(format!("Invalid zstd stream: {e}")))?;
        let mut archive = tar::Archive::new(decoder);
        let entries = archive
            .entries()
            .map_err(|e| DomainError::Archive(format!("Invalid tar entries: {e}")))?;

        for entry_res in entries {
            let mut entry =
                entry_res.map_err(|e| DomainError::Archive(format!("Tar entry error: {e}")))?;
            if entry.header().entry_type().is_symlink()
                || entry.header().entry_type().is_hard_link()
            {
                return Err(DomainError::Security(
                    "Archive containing symlinks or hard links rejected".into(),
                ));
            }
            let raw_path = entry
                .path()
                .map_err(|e| DomainError::Archive(format!("Invalid tar path: {e}")))?
                .to_string_lossy()
                .into_owned();
            let safe_rel = sanitize_relative_path(&raw_path)?;
            let out_path = ensure_contained_path(dest_dir, &safe_rel)?;

            if entry.header().entry_type().is_dir() {
                std::fs::create_dir_all(&out_path)?;
            } else {
                if let Some(parent) = out_path.parent() {
                    std::fs::create_dir_all(parent)?;
                }
                let mut out_file = File::create(&out_path)?;
                std::io::copy(&mut entry, &mut out_file)?;
                out_file.flush()?;
            }
        }
    } else if name_lower.ends_with(".zip") {
        let file = File::open(archive_path)?;
        let mut zip = ZipArchive::new(file)
            .map_err(|e| DomainError::Archive(format!("Invalid zip archive: {e}")))?;

        for i in 0..zip.len() {
            let mut entry = zip
                .by_index(i)
                .map_err(|e| DomainError::Archive(format!("Zip entry read failed: {e}")))?;
            if entry.is_symlink() {
                return Err(DomainError::Security(
                    "Zip archive containing symlinks rejected".into(),
                ));
            }
            let safe_rel = sanitize_relative_path(entry.name())?;
            let out_path = ensure_contained_path(dest_dir, &safe_rel)?;

            if entry.is_dir() {
                std::fs::create_dir_all(&out_path)?;
            } else {
                if let Some(parent) = out_path.parent() {
                    std::fs::create_dir_all(parent)?;
                }
                let mut out_file = File::create(&out_path)?;
                std::io::copy(&mut entry, &mut out_file)?;
                out_file.flush()?;
            }
        }
    } else {
        return Err(DomainError::Archive(format!(
            "Unsupported archive format: {name_lower}"
        )));
    }

    Ok(())
}

/// Exports a single world (including `_nether` and `_the_end` if present) into a portable `.zip`.
pub fn export_world_zip(server_dir: &Path, world_name: &str, dest_zip: &Path) -> DomainResult<u64> {
    let mut targets = Vec::new();
    for suffix in ["", "_nether", "_the_end"] {
        let rel = PathBuf::from(format!("{world_name}{suffix}"));
        if server_dir.join(&rel).exists() {
            targets.push(rel);
        }
    }
    if targets.is_empty() {
        return Err(DomainError::NotFound(format!(
            "World `{world_name}` does not exist"
        )));
    }
    if let Some(parent) = dest_zip.parent() {
        std::fs::create_dir_all(parent)?;
    }
    write_zip(server_dir, &targets, dest_zip)?;
    Ok(std::fs::metadata(dest_zip)?.len())
}

pub fn compute_file_artifact(path: &Path) -> DomainResult<ArchiveArtifact> {
    let mut file = File::open(path)?;
    let size_bytes = file.metadata()?.len();
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(ArchiveArtifact {
        size_bytes,
        sha256: hex::encode(hasher.finalize()),
    })
}
