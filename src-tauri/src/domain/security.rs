use std::path::{Component, Path, PathBuf};

use crate::domain::error::{DomainError, DomainResult};

/// Sanitizes a server display name into a safe cross-platform directory slug.
pub fn sanitize_slug(name: &str) -> DomainResult<String> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err(DomainError::Validation(
            "Name cannot be empty".to_string(),
        ));
    }
    let mut slug = String::with_capacity(trimmed.len());
    let mut last_dash = false;
    for ch in trimmed.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
            last_dash = false;
        } else if (ch == '-' || ch == '_' || ch.is_whitespace()) && !last_dash && !slug.is_empty() {
            slug.push('-');
            last_dash = true;
        }
    }
    let slug = slug.trim_matches('-').to_string();
    if slug.is_empty() {
        return Err(DomainError::Validation(
            "Name must contain at least one ASCII letter or digit".to_string(),
        ));
    }
    if slug.len() > 64 {
        return Ok(slug[..64].trim_end_matches('-').to_string());
    }
    Ok(slug)
}

/// Validates a relative path from an archive or user input, rejecting any traversal,
/// root prefixes, drive letters, NUL bytes, or empty segments.
pub fn sanitize_relative_path(raw: &str) -> DomainResult<PathBuf> {
    if raw.is_empty() || raw.contains('\0') {
        return Err(DomainError::Security(
            "Empty or NUL-containing path rejected".to_string(),
        ));
    }
    let normalized = raw.replace('\\', "/");
    let candidate = Path::new(&normalized);
    let mut clean = PathBuf::new();

    for comp in candidate.components() {
        match comp {
            Component::Normal(part) => {
                let s = part.to_string_lossy();
                if s.contains(':') {
                    return Err(DomainError::Security(format!(
                        "Disallowed path component containing colon: {s}"
                    )));
                }
                clean.push(part);
            }
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(DomainError::Security(format!(
                    "Path traversal or absolute path blocked: {raw}"
                )));
            }
        }
    }

    if clean.as_os_str().is_empty() {
        return Err(DomainError::Security(format!(
            "Path resolves to empty relative target: {raw}"
        )));
    }
    Ok(clean)
}

/// Ensures `target` resolves strictly inside `base_dir` (lexical + canonical check when existing).
pub fn ensure_contained_path(base_dir: &Path, relative: &Path) -> DomainResult<PathBuf> {
    let rel_str = relative.to_string_lossy();
    let safe_rel = sanitize_relative_path(&rel_str)?;
    let joined = base_dir.join(safe_rel);

    if base_dir.exists() {
        let canonical_base = std::fs::canonicalize(base_dir)?;
        if joined.exists() {
            let canonical_target = std::fs::canonicalize(&joined)?;
            if !canonical_target.starts_with(&canonical_base) {
                return Err(DomainError::Security(format!(
                    "Symlink or path escape detected outside {}",
                    canonical_base.display()
                )));
            }
        } else if let Some(parent) = joined.parent() {
            if parent.exists() {
                let canonical_parent = std::fs::canonicalize(parent)?;
                if !canonical_parent.starts_with(&canonical_base) {
                    return Err(DomainError::Security(format!(
                        "Target parent escapes base directory {}",
                        canonical_base.display()
                    )));
                }
            }
        }
    }

    Ok(joined)
}

/// Validates a filename has no directory separators or traversal components.
pub fn sanitize_filename(name: &str) -> DomainResult<String> {
    let trimmed = name.trim();
    if trimmed.is_empty()
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.contains('\0')
        || trimmed == "."
        || trimmed == ".."
    {
        return Err(DomainError::Security(format!(
            "Invalid filename rejected: {name}"
        )));
    }
    Ok(trimmed.to_string())
}

/// Validates a network port is in the user-bindable range (1024..=65535).
pub fn validate_port(port: u16, label: &str) -> DomainResult<u16> {
    if port < 1024 {
        return Err(DomainError::Validation(format!(
            "{label} port {port} must be between 1024 and 65535"
        )));
    }
    Ok(port)
}

/// Validates console/player command arguments to prevent newline injection into server stdin.
pub fn sanitize_console_command(cmd: &str) -> DomainResult<String> {
    let cleaned = cmd.trim();
    if cleaned.is_empty() {
        return Err(DomainError::Validation(
            "Command cannot be empty".to_string(),
        ));
    }
    if cleaned.contains('\n') || cleaned.contains('\r') || cleaned.contains('\0') {
        return Err(DomainError::Security(
            "Multiline or control-character console injection blocked".to_string(),
        ));
    }
    Ok(cleaned.to_string())
}

/// Validates a single JVM flag token (no newlines/NUL; must start with `-`).
pub fn validate_jvm_arg(arg: &str) -> DomainResult<String> {
    let trimmed = arg.trim();
    if trimmed.is_empty()
        || !trimmed.starts_with('-')
        || trimmed.contains('\n')
        || trimmed.contains('\r')
        || trimmed.contains('\0')
    {
        return Err(DomainError::Validation(format!(
            "Invalid JVM argument: {arg}"
        )));
    }
    Ok(trimmed.to_string())
}
