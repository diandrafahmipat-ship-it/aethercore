use std::path::{Path, PathBuf};
use std::process::Command;

use serde::Deserialize;

use crate::domain::error::{DomainError, DomainResult};
use crate::domain::security::sanitize_relative_path;
use crate::domain::telemetry::JavaRuntimeInfo;
use crate::infrastructure::providers::http::HttpClient;

#[derive(Deserialize)]
struct AdoptiumAsset {
    binary: AdoptiumBinary,
    release_name: String,
}

#[derive(Deserialize)]
struct AdoptiumBinary {
    package: AdoptiumPackage,
}

#[derive(Deserialize)]
struct AdoptiumPackage {
    link: String,
    name: String,
    checksum: String,
}

fn java_executable_name() -> &'static str {
    if cfg!(target_os = "windows") {
        "java.exe"
    } else {
        "java"
    }
}

/// Detects both AetherCore-managed Temurin JDKs and host-installed Java runtimes.
pub fn detect_java_runtimes(runtimes_dir: &Path) -> Vec<JavaRuntimeInfo> {
    let mut found = Vec::new();
    let mut seen_paths = std::collections::HashSet::new();

    // 1. Scan AetherCore managed JDKs first
    if runtimes_dir.exists() {
        if let Ok(entries) = std::fs::read_dir(runtimes_dir) {
            for entry in entries.flatten() {
                if let Some(java_bin) = find_java_bin_under(&entry.path()) {
                    if let Some(info) = probe_java_binary(&java_bin, true) {
                        if seen_paths.insert(info.path.clone()) {
                            found.push(info);
                        }
                    }
                }
            }
        }
    }

    // 2. Probe JAVA_HOME and PATH `java`
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Ok(java_home) = std::env::var("JAVA_HOME") {
        candidates.push(
            PathBuf::from(java_home)
                .join("bin")
                .join(java_executable_name()),
        );
    }
    candidates.push(PathBuf::from(java_executable_name()));

    #[cfg(target_os = "linux")]
    {
        if let Ok(entries) = std::fs::read_dir("/usr/lib/jvm") {
            for entry in entries.flatten() {
                candidates.push(entry.path().join("bin").join("java"));
            }
        }
    }

    #[cfg(target_os = "macos")]
    {
        if let Ok(entries) = std::fs::read_dir("/Library/Java/JavaVirtualMachines") {
            for entry in entries.flatten() {
                candidates.push(entry.path().join("Contents/Home/bin/java"));
            }
        }
    }

    #[cfg(target_os = "windows")]
    {
        for base in [
            r"C:\Program Files\Eclipse Adoptium",
            r"C:\Program Files\Java",
            r"C:\Program Files\Microsoft",
        ] {
            if let Ok(entries) = std::fs::read_dir(base) {
                for entry in entries.flatten() {
                    candidates.push(entry.path().join("bin").join("java.exe"));
                }
            }
        }
    }

    for candidate in candidates {
        if let Some(info) = probe_java_binary(&candidate, false) {
            if seen_paths.insert(info.path.clone()) {
                found.push(info);
            }
        }
    }

    found.sort_by(|a, b| {
        b.managed_by_aethercore
            .cmp(&a.managed_by_aethercore)
            .then_with(|| b.major_version.cmp(&a.major_version))
    });
    found
}

fn find_java_bin_under(dir: &Path) -> Option<PathBuf> {
    let direct = dir.join("bin").join(java_executable_name());
    if direct.exists() {
        return Some(direct);
    }
    let mac_home = dir
        .join("Contents")
        .join("Home")
        .join("bin")
        .join(java_executable_name());
    if mac_home.exists() {
        return Some(mac_home);
    }
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() {
                let b = p.join("bin").join(java_executable_name());
                if b.exists() {
                    return Some(b);
                }
                let mb = p
                    .join("Contents")
                    .join("Home")
                    .join("bin")
                    .join(java_executable_name());
                if mb.exists() {
                    return Some(mb);
                }
            }
        }
    }
    None
}

pub fn probe_java_binary(bin: &Path, managed: bool) -> Option<JavaRuntimeInfo> {
    let output = Command::new(bin).arg("-version").output().ok()?;
    let combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let version_raw = combined
        .lines()
        .find(|l| l.contains("version"))
        .unwrap_or_else(|| combined.lines().next().unwrap_or("unknown"))
        .trim()
        .to_string();

    let major = parse_java_major(&combined)?;
    let resolved_path = if bin.exists() {
        std::fs::canonicalize(bin)
            .unwrap_or_else(|_| bin.to_path_buf())
            .to_string_lossy()
            .into_owned()
    } else {
        bin.to_string_lossy().into_owned()
    };

    Some(JavaRuntimeInfo {
        path: resolved_path,
        version_raw,
        major_version: major,
        managed_by_aethercore: managed,
    })
}

pub fn parse_java_major(output: &str) -> Option<u32> {
    let quote_start = output.find('"')?;
    let rest = &output[quote_start + 1..];
    let quote_end = rest.find('"')?;
    let ver = &rest[..quote_end];
    let mut parts = ver.split('.');
    let first = parts.next()?.parse::<u32>().ok()?;
    if first == 1 {
        parts.next()?.parse::<u32>().ok()
    } else {
        Some(first)
    }
}

fn adoptium_os() -> DomainResult<&'static str> {
    if cfg!(target_os = "linux") {
        Ok("linux")
    } else if cfg!(target_os = "windows") {
        Ok("windows")
    } else if cfg!(target_os = "macos") {
        Ok("mac")
    } else {
        Err(DomainError::Process("Unsupported operating system for Adoptium JDK".into()))
    }
}

fn adoptium_arch() -> DomainResult<&'static str> {
    if cfg!(target_arch = "x86_64") {
        Ok("x64")
    } else if cfg!(target_arch = "aarch64") {
        Ok("aarch64")
    } else {
        Err(DomainError::Process("Unsupported CPU architecture for Adoptium JDK".into()))
    }
}

/// Determines the minimum required Java major version for a given Minecraft server version.
/// - Minecraft 26.1+ (year-based versioning, e.g. 26.1, 26.3) requires Java 25+.
/// - Minecraft 1.20.5 – 1.21.x requires Java 21+.
/// - Minecraft 1.17 – 1.20.4 (and legacy Paper/Spigot) works on Java 17+.
pub fn required_java_major(minecraft_version: &str) -> u32 {
    let nums: Vec<u32> = minecraft_version
        .split(|c: char| !c.is_ascii_digit())
        .filter(|s| !s.is_empty())
        .filter_map(|s| s.parse::<u32>().ok())
        .collect();

    let major = nums.first().copied().unwrap_or(1);
    let minor = nums.get(1).copied().unwrap_or(21);
    let patch = nums.get(2).copied().unwrap_or(0);

    if major >= 26 {
        25
    } else if major == 1 && (minor >= 21 || (minor == 20 && patch >= 5)) {
        21
    } else {
        17
    }
}

/// Selects the best available Java runtime satisfying `major_version >= required_major`.
/// Prefers an exact major-version match (managed before host), otherwise falls back to the
/// lowest compatible newer major version (managed before host) for maximum plugin/mod stability.
pub fn select_best_java(
    runtimes: &[JavaRuntimeInfo],
    required_major: u32,
) -> Option<JavaRuntimeInfo> {
    let mut compatible: Vec<&JavaRuntimeInfo> = runtimes
        .iter()
        .filter(|j| j.major_version >= required_major)
        .collect();

    compatible.sort_by(|a, b| {
        let a_exact = a.major_version == required_major;
        let b_exact = b.major_version == required_major;
        b_exact
            .cmp(&a_exact)
            .then_with(|| b.managed_by_aethercore.cmp(&a.managed_by_aethercore))
            .then_with(|| a.major_version.cmp(&b.major_version))
    });

    compatible.first().cloned().cloned()
}

#[derive(Deserialize)]
struct AzulPackageSummary {
    package_uuid: String,
    name: String,
}

#[derive(Deserialize)]
struct AzulPackageDetail {
    name: String,
    download_url: String,
    sha256_hash: Option<String>,
}

struct ResolvedJavaPackage {
    provider_label: String,
    filename: String,
    download_url: String,
    sha256: Option<String>,
    dir_tag: String,
}

fn azul_os() -> DomainResult<(&'static str, &'static str)> {
    if cfg!(target_os = "linux") {
        Ok(("linux", "tar.gz"))
    } else if cfg!(target_os = "windows") {
        Ok(("windows", "zip"))
    } else if cfg!(target_os = "macos") {
        Ok(("macos", "tar.gz"))
    } else {
        Err(DomainError::Process(
            "Unsupported operating system for Java JRE provisioning".into(),
        ))
    }
}

async fn resolve_azul_zulu_jre(
    http: &HttpClient,
    major_version: u32,
) -> Option<ResolvedJavaPackage> {
    let (os, archive_type) = azul_os().ok()?;
    let arch = adoptium_arch().ok()?;
    let list_url = format!(
        "https://api.azul.com/metadata/v1/zulu/packages/?java_version={major_version}&os={os}&arch={arch}&archive_type={archive_type}&java_package_type=jre&javafx_bundled=false&crac_supported=false&hw_bitness=64&latest=true&release_status=ga&availability_types=CA"
    );

    let list: Vec<AzulPackageSummary> = http.get_json(&list_url).await.ok()?;
    let candidate = list
        .into_iter()
        .find(|p| !p.name.to_ascii_lowercase().contains("musl"))?;

    let detail_url = format!(
        "https://api.azul.com/metadata/v1/zulu/packages/{}",
        candidate.package_uuid
    );
    let detail: AzulPackageDetail = http.get_json(&detail_url).await.ok()?;
    let sha = detail.sha256_hash.filter(|s| s.len() == 64)?;

    Some(ResolvedJavaPackage {
        provider_label: format!("Azul Zulu JRE {major_version} (Cloudflare CDN)"),
        filename: detail.name,
        download_url: detail.download_url,
        sha256: Some(sha),
        dir_tag: format!("zulu-jre-{major_version}"),
    })
}

async fn resolve_adoptium_package(
    http: &HttpClient,
    major_version: u32,
    image_type: &str,
) -> DomainResult<ResolvedJavaPackage> {
    let os = adoptium_os()?;
    let arch = adoptium_arch()?;
    let api_url = format!(
        "https://api.adoptium.net/v3/assets/latest/{major_version}/hotspot?architecture={arch}&image_type={image_type}&os={os}&vendor=eclipse"
    );

    let assets: Vec<AdoptiumAsset> = http.get_json(&api_url).await?;
    let asset = assets.into_iter().next().ok_or_else(|| {
        DomainError::NotFound(format!(
            "No Eclipse Temurin {image_type} {major_version} binary found for {os}/{arch}"
        ))
    })?;

    Ok(ResolvedJavaPackage {
        provider_label: format!(
            "Eclipse Temurin {} {major_version}",
            image_type.to_ascii_uppercase()
        ),
        filename: asset.binary.package.name,
        download_url: asset.binary.package.link,
        sha256: Some(asset.binary.package.checksum),
        dir_tag: format!("temurin-{image_type}-{major_version}-{}", asset.release_name),
    })
}

/// Downloads and unpacks a compact (~55 MB) SHA256-verified Java JRE (17, 21, 22, or 25 LTS) into `runtimes_dir`.
/// Prefers Azul Zulu JRE on Cloudflare Global CDN (2.4x smaller than JDK + regional edge speed)
/// and falls back seamlessly to Adoptium Eclipse Temurin JRE -> JDK if needed.
pub async fn provision_temurin_jdk<F>(
    http: &HttpClient,
    runtimes_dir: &Path,
    major_version: u32,
    mut on_progress: F,
) -> DomainResult<JavaRuntimeInfo>
where
    F: FnMut(u64, Option<u64>, u64),
{
    if !matches!(major_version, 17 | 21 | 22 | 25) {
        return Err(DomainError::Validation(format!(
            "Supported managed Java versions are 17, 21, 22, and 25 (got {major_version})"
        )));
    }

    tokio::fs::create_dir_all(runtimes_dir).await?;

    // Build ordered SHA256-verified JRE candidate list (Cloudflare CDN first, Adoptium JRE second, JDK fallback)
    let mut candidates: Vec<ResolvedJavaPackage> = Vec::new();
    if let Some(zulu) = resolve_azul_zulu_jre(http, major_version).await {
        candidates.push(zulu);
    }
    if let Ok(temurin_jre) = resolve_adoptium_package(http, major_version, "jre").await {
        candidates.push(temurin_jre);
    }
    if candidates.is_empty() {
        candidates.push(resolve_adoptium_package(http, major_version, "jdk").await?);
    }

    let mut chosen: Option<(ResolvedJavaPackage, PathBuf)> = None;
    let mut last_err: Option<DomainError> = None;

    for pkg in candidates {
        let archive_path = runtimes_dir.join(&pkg.filename);
        tracing::info!(
            "Provisioning {} from {}",
            pkg.provider_label,
            pkg.download_url
        );
        match http
            .download_file_with_speed(
                &pkg.download_url,
                &archive_path,
                pkg.sha256.as_deref(),
                &mut on_progress,
            )
            .await
        {
            Ok(_) => {
                chosen = Some((pkg, archive_path));
                break;
            }
            Err(e) => {
                tracing::warn!("Mirror {} failed: {e}", pkg.provider_label);
                last_err = Some(e);
            }
        }
    }

    let (pkg, archive_path) = chosen.ok_or_else(|| {
        last_err.unwrap_or_else(|| {
            DomainError::Network(format!("Failed downloading Java {major_version} runtime"))
        })
    })?;

    let target_dir = runtimes_dir.join(&pkg.dir_tag);
    let archive_clone = archive_path.clone();
    let target_clone = target_dir.clone();

    tokio::task::spawn_blocking(move || extract_jdk_archive(&archive_clone, &target_clone))
        .await
        .map_err(|e| DomainError::Internal(format!("Java runtime extraction join error: {e}")))??;

    let _ = tokio::fs::remove_file(&archive_path).await;

    let java_bin = find_java_bin_under(&target_dir).ok_or_else(|| {
        DomainError::Process(format!(
            "Extracted Java {major_version} missing java binary under {}",
            target_dir.display()
        ))
    })?;

    probe_java_binary(&java_bin, true).ok_or_else(|| {
        DomainError::Process(format!(
            "Provisioned Java binary failed version probe: {}",
            java_bin.display()
        ))
    })
}

fn extract_jdk_archive(archive_path: &Path, dest_dir: &Path) -> DomainResult<()> {
    if dest_dir.exists() {
        std::fs::remove_dir_all(dest_dir)?;
    }
    std::fs::create_dir_all(dest_dir)?;

    let name_lower = archive_path
        .file_name()
        .map(|s| s.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();

    if name_lower.ends_with(".zip") {
        let file = std::fs::File::open(archive_path)?;
        let mut zip = zip::ZipArchive::new(file)
            .map_err(|e| DomainError::Archive(format!("Invalid JDK zip archive: {e}")))?;
        for i in 0..zip.len() {
            let mut entry = zip
                .by_index(i)
                .map_err(|e| DomainError::Archive(format!("Zip entry read failed: {e}")))?;
            let safe_rel = sanitize_relative_path(entry.name())?;
            let out_path = dest_dir.join(safe_rel);
            if entry.is_dir() {
                std::fs::create_dir_all(&out_path)?;
            } else {
                if let Some(parent) = out_path.parent() {
                    std::fs::create_dir_all(parent)?;
                }
                let mut out_file = std::fs::File::create(&out_path)?;
                std::io::copy(&mut entry, &mut out_file)?;
            }
        }
    } else if name_lower.ends_with(".tar.gz") || name_lower.ends_with(".tgz") {
        let file = std::fs::File::open(archive_path)?;
        let dec = flate2::read::GzDecoder::new(file);
        let mut archive = tar::Archive::new(dec);
        let entries = archive
            .entries()
            .map_err(|e| DomainError::Archive(format!("Invalid JDK tar.gz: {e}")))?;
        for entry_res in entries {
            let mut entry =
                entry_res.map_err(|e| DomainError::Archive(format!("Tar entry error: {e}")))?;
            let raw_path = entry
                .path()
                .map_err(|e| DomainError::Archive(format!("Tar path error: {e}")))?;
            let safe_rel = sanitize_relative_path(&raw_path.to_string_lossy())?;
            let out_path = dest_dir.join(safe_rel);
            if let Some(parent) = out_path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            entry
                .unpack(&out_path)
                .map_err(|e| DomainError::Archive(format!("Failed unpacking JDK entry: {e}")))?;
        }
    } else {
        return Err(DomainError::Archive(format!(
            "Unsupported JDK archive format: {name_lower}"
        )));
    }
    Ok(())
}
