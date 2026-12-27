use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::application::staging_service::queue_or_apply_file_install;
use crate::domain::error::{DomainError, DomainResult};
use crate::domain::ports::StagingRepository;
use crate::domain::security::{ensure_contained_path, sanitize_filename};
use crate::domain::server::ServerInstance;

const MAX_EDITABLE_FILE_BYTES: u64 = 2 * 1024 * 1024; // 2 MiB safe inline text editor cap

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerFileEntry {
    pub name: String,
    pub rel_path: String,
    pub is_dir: bool,
    pub size_bytes: u64,
    pub modified_at: Option<DateTime<Utc>>,
    pub editable: bool,
    pub extension: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileUploadResult {
    pub uploaded_count: usize,
    pub staged_count: usize,
    pub filenames: Vec<String>,
    pub message: String,
}

fn is_editable_extension(ext: &str, name: &str) -> bool {
    let lower_ext = ext.to_ascii_lowercase();
    let lower_name = name.to_ascii_lowercase();
    matches!(
        lower_ext.as_str(),
        "yml"
            | "yaml"
            | "properties"
            | "json"
            | "toml"
            | "txt"
            | "log"
            | "cfg"
            | "conf"
            | "ini"
            | "mcmeta"
            | "md"
            | "sh"
            | "bat"
            | "csv"
            | "xml"
            | "sk"
            | "lang"
    ) || lower_name == "eula.txt"
        || lower_name == "ops.json"
        || lower_name == "whitelist.json"
}

fn normalize_rel_dir(raw: &str) -> String {
    raw.trim()
        .replace('\\', "/")
        .trim_start_matches('/')
        .trim_end_matches('/')
        .to_string()
}

fn resolve_server_target(server: &ServerInstance, rel_path: &str) -> DomainResult<PathBuf> {
    let root = Path::new(&server.server_dir);
    let cleaned = normalize_rel_dir(rel_path);
    if cleaned.is_empty() {
        return Ok(root.to_path_buf());
    }
    ensure_contained_path(root, Path::new(&cleaned))
}

/// Lists all entries inside `<server_dir>/<rel_dir>`, sorted directories-first alphabetically.
/// Strictly confined inside `<server_dir>` via `ensure_contained_path`.
pub fn list_server_files(
    server: &ServerInstance,
    rel_dir: &str,
) -> DomainResult<Vec<ServerFileEntry>> {
    let target_dir = resolve_server_target(server, rel_dir)?;
    if !target_dir.exists() {
        return Err(DomainError::NotFound(format!(
            "Folder `{}` tidak ditemukan",
            if rel_dir.trim().is_empty() {
                "/"
            } else {
                rel_dir
            }
        )));
    }
    if !target_dir.is_dir() {
        return Err(DomainError::Validation(format!(
            "`{rel_dir}` bukan sebuah direktori"
        )));
    }

    let clean_prefix = normalize_rel_dir(rel_dir);
    let mut entries = Vec::new();
    for item in std::fs::read_dir(&target_dir)?.flatten() {
        let name = item.file_name().to_string_lossy().into_owned();
        if name == ".aethercore" {
            continue; // Hide internal AetherCore metadata folder from casual deletion
        }
        let Ok(meta) = item.metadata() else {
            continue;
        };
        let is_dir = meta.is_dir();
        let size_bytes = if is_dir { 0 } else { meta.len() };
        let modified_at = meta.modified().ok().map(DateTime::<Utc>::from);
        let extension = if is_dir {
            String::new()
        } else {
            Path::new(&name)
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or_default()
                .to_ascii_lowercase()
        };
        let editable =
            !is_dir && size_bytes <= MAX_EDITABLE_FILE_BYTES && is_editable_extension(&extension, &name);
        let rel_path = if clean_prefix.is_empty() {
            name.clone()
        } else {
            format!("{clean_prefix}/{name}")
        };

        entries.push(ServerFileEntry {
            name,
            rel_path,
            is_dir,
            size_bytes,
            modified_at,
            editable,
            extension,
        });
    }

    entries.sort_by(|a, b| {
        b.is_dir
            .cmp(&a.is_dir)
            .then_with(|| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()))
    });

    Ok(entries)
}

/// Creates a new directory inside `<server_dir>`.
pub fn create_server_directory(server: &ServerInstance, rel_path: &str) -> DomainResult<()> {
    let clean = normalize_rel_dir(rel_path);
    if clean.is_empty() {
        return Err(DomainError::Validation(
            "Nama folder tidak boleh kosong".into(),
        ));
    }
    let full = resolve_server_target(server, &clean)?;
    std::fs::create_dir_all(&full)?;
    Ok(())
}

/// Reads a UTF-8 text file safely inside `<server_dir>` (capped at 2 MiB to keep UI snappy).
pub fn read_server_text_file(server: &ServerInstance, rel_path: &str) -> DomainResult<String> {
    let full = resolve_server_target(server, rel_path)?;
    if !full.exists() || !full.is_file() {
        return Err(DomainError::NotFound(format!(
            "File `{rel_path}` tidak ditemukan"
        )));
    }
    let meta = std::fs::metadata(&full)?;
    if meta.len() > MAX_EDITABLE_FILE_BYTES {
        return Err(DomainError::Validation(
            "File terlalu besar (> 2 MB) untuk dibuka di editor teks langsung".into(),
        ));
    }
    let bytes = std::fs::read(&full)?;
    String::from_utf8(bytes).map_err(|_| {
        DomainError::Validation("File ini adalah berkas biner dan tidak dapat diedit sebagai teks".into())
    })
}

/// Creates or overwrites a text file safely inside `<server_dir>`.
pub fn write_server_text_file(
    server: &ServerInstance,
    rel_path: &str,
    content: &str,
) -> DomainResult<()> {
    let clean = normalize_rel_dir(rel_path);
    if clean.is_empty() {
        return Err(DomainError::Validation("Path file tidak boleh kosong".into()));
    }
    let full = resolve_server_target(server, &clean)?;
    if let Some(parent) = full.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(&full, content)?;
    Ok(())
}

/// Renames a file or folder within the same parent directory inside `<server_dir>`.
pub fn rename_server_entry(
    server: &ServerInstance,
    old_rel_path: &str,
    new_name: &str,
) -> DomainResult<String> {
    let clean_old = normalize_rel_dir(old_rel_path);
    if clean_old.is_empty() {
        return Err(DomainError::Validation(
            "Folder utama server tidak dapat diubah namanya".into(),
        ));
    }
    let safe_new_name = sanitize_filename(new_name)?;
    let old_full = resolve_server_target(server, &clean_old)?;
    if !old_full.exists() {
        return Err(DomainError::NotFound(format!(
            "Path `{clean_old}` tidak ditemukan"
        )));
    }

    let new_rel = match clean_old.rsplit_once('/') {
        Some((parent, _)) => format!("{parent}/{safe_new_name}"),
        None => safe_new_name,
    };
    let new_full = resolve_server_target(server, &new_rel)?;
    if new_full.exists() {
        return Err(DomainError::Conflict(format!(
            "`{new_rel}` sudah ada di folder ini"
        )));
    }
    std::fs::rename(&old_full, &new_full)?;
    Ok(new_rel)
}

/// Deletes a file or folder inside `<server_dir>` (guards against deleting server root or active running core jar).
pub fn delete_server_entry(
    server: &ServerInstance,
    rel_path: &str,
    server_running: bool,
) -> DomainResult<()> {
    let clean = normalize_rel_dir(rel_path);
    if clean.is_empty() || clean == "." {
        return Err(DomainError::Validation(
            "Tidak dapat menghapus folder root server".into(),
        ));
    }
    if clean == server.jar_filename && server_running {
        return Err(DomainError::Conflict(
            "Hentikan server terlebih dahulu sebelum menghapus file core server.jar".into(),
        ));
    }
    let full = resolve_server_target(server, &clean)?;
    if !full.exists() {
        return Err(DomainError::NotFound(format!(
            "Path `{clean}` tidak ditemukan"
        )));
    }
    if full.is_dir() {
        std::fs::remove_dir_all(&full)?;
    } else {
        std::fs::remove_file(&full)?;
    }
    Ok(())
}

/// Copies one or more external files into `<server_dir>/<rel_dir>`.
/// Automatically routes `.jar` files uploaded to `plugins` or `mods` through Smart Hot-Staging
/// when the server is currently running so files are never locked or corrupted!
pub fn upload_files_to_server_dir(
    staging_repo: &dyn StagingRepository,
    server: &ServerInstance,
    server_running: bool,
    rel_dir: &str,
    source_paths: &[PathBuf],
) -> DomainResult<FileUploadResult> {
    if source_paths.is_empty() {
        return Ok(FileUploadResult {
            uploaded_count: 0,
            staged_count: 0,
            filenames: Vec::new(),
            message: "Tidak ada file yang dipilih.".into(),
        });
    }

    let clean_dir = normalize_rel_dir(rel_dir);
    let target_dir = resolve_server_target(server, &clean_dir)?;
    std::fs::create_dir_all(&target_dir)?;

    let addon_folder = server.engine.addon_folder();
    let is_addon_folder = clean_dir.eq_ignore_ascii_case(addon_folder);

    let mut uploaded_count = 0usize;
    let mut staged_count = 0usize;
    let mut filenames = Vec::new();

    for src in source_paths {
        if !src.exists() || !src.is_file() {
            continue;
        }
        let raw_name = src
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| DomainError::Validation("Nama file sumber tidak valid".into()))?;
        let safe_name = sanitize_filename(raw_name)?;

        if is_addon_folder
            && server_running
            && safe_name.to_ascii_lowercase().ends_with(".jar")
        {
            let staged = queue_or_apply_file_install(
                staging_repo,
                server,
                true,
                src,
                &safe_name,
                format!("Upload file `{safe_name}` ke {addon_folder}/"),
            )?;
            if staged {
                staged_count += 1;
            } else {
                uploaded_count += 1;
            }
            filenames.push(safe_name);
        } else {
            let dest_rel = if clean_dir.is_empty() {
                safe_name.clone()
            } else {
                format!("{clean_dir}/{safe_name}")
            };
            let dest = resolve_server_target(server, &dest_rel)?;
            std::fs::copy(src, &dest)?;
            uploaded_count += 1;
            filenames.push(safe_name);
        }
    }

    let message = if staged_count > 0 && uploaded_count == 0 {
        format!(
            "{staged_count} file .jar dimasukkan ke Staging Queue aman — klik Apply on Safe Restart untuk mengaktifkan."
        )
    } else if staged_count > 0 {
        format!(
            "{uploaded_count} file berhasil diunggah dan {staged_count} file .jar diantrekan ke Safe Restart."
        )
    } else {
        format!("{uploaded_count} file berhasil diunggah ke /{clean_dir}.")
    };

    Ok(FileUploadResult {
        uploaded_count,
        staged_count,
        filenames,
        message,
    })
}

/// Opens a server folder inside the host OS native file manager (Linux `xdg-open`, Windows `explorer`, macOS `open`).
pub fn open_server_folder_in_os(server: &ServerInstance, rel_dir: &str) -> DomainResult<()> {
    let target = resolve_server_target(server, rel_dir)?;
    let folder = if target.is_dir() {
        target
    } else {
        target
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from(&server.server_dir))
    };

    #[cfg(target_os = "linux")]
    let status = std::process::Command::new("xdg-open").arg(&folder).spawn();
    #[cfg(target_os = "windows")]
    let status = std::process::Command::new("explorer").arg(&folder).spawn();
    #[cfg(target_os = "macos")]
    let status = std::process::Command::new("open").arg(&folder).spawn();

    status.map_err(|e| {
        DomainError::Process(format!(
            "Gagal membuka folder {} di file manager OS: {e}",
            folder.display()
        ))
    })?;
    Ok(())
}
