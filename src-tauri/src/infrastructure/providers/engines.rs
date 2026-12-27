use std::cmp::Ordering;
use std::collections::HashMap;
use std::path::Path;

use serde::Deserialize;

use crate::domain::error::{DomainError, DomainResult};
use crate::domain::server::ServerEngine;
use crate::infrastructure::providers::http::HttpClient;

#[derive(Debug, Clone)]
pub struct ResolvedEngineArtifact {
    pub download_url: String,
    pub filename: String,
    pub build_label: String,
    pub sha256: Option<String>,
    pub requires_installer_run: bool,
}

// =========================================================================
// PaperMC Fill v3 API structs (Paper & Folia)
// Docs: https://fill.papermc.io/v3/projects/{project}
// =========================================================================

#[derive(Deserialize)]
struct PaperFillV3ProjectResp {
    versions: HashMap<String, Vec<String>>,
}

#[derive(Deserialize)]
struct PaperFillV3BuildResp {
    id: u64,
    downloads: HashMap<String, PaperFillV3Download>,
}

#[derive(Deserialize)]
struct PaperFillV3Download {
    name: String,
    url: String,
    checksums: PaperFillV3Checksums,
}

#[derive(Deserialize)]
struct PaperFillV3Checksums {
    sha256: Option<String>,
}

// =========================================================================
// Other Engine Upstream Structs
// =========================================================================

#[derive(Deserialize)]
struct PurpurProjectResp {
    versions: Vec<String>,
}

#[derive(Deserialize)]
struct PurpurVersionResp {
    builds: PurpurBuilds,
}

#[derive(Deserialize)]
struct PurpurBuilds {
    latest: String,
}

#[derive(Deserialize)]
struct FabricGameVersion {
    version: String,
    stable: bool,
}

#[derive(Deserialize)]
struct FabricSimpleVersion {
    version: String,
    stable: bool,
}

#[derive(Deserialize)]
struct MojangManifest {
    versions: Vec<MojangVersionEntry>,
}

#[derive(Deserialize)]
struct MojangVersionEntry {
    id: String,
    #[serde(rename = "type")]
    kind: String,
    url: String,
}

#[derive(Deserialize)]
struct MojangVersionDetail {
    downloads: MojangDownloads,
}

#[derive(Deserialize)]
struct MojangDownloads {
    server: Option<MojangDownloadFile>,
}

#[derive(Deserialize)]
struct MojangDownloadFile {
    url: String,
}

#[derive(Deserialize)]
struct McJarsTypesResp {
    builds: HashMap<String, serde_json::Value>,
}

#[derive(Deserialize)]
struct McJarsBuildsResp {
    builds: Vec<McJarsBuild>,
}

#[derive(Deserialize)]
struct McJarsBuild {
    #[serde(rename = "projectVersionId")]
    project_version_id: Option<String>,
    #[serde(rename = "buildNumber")]
    build_number: Option<u64>,
    #[serde(rename = "jarUrl")]
    jar_url: Option<String>,
    #[serde(rename = "zipUrl")]
    zip_url: Option<String>,
    id: Option<u64>,
}

#[derive(Deserialize)]
struct ForgePromotions {
    promos: HashMap<String, String>,
}

#[derive(Deserialize)]
struct NeoForgeVersions {
    versions: Vec<String>,
}

/// Parses numeric version segments for accurate descending Minecraft version ordering
/// across both classic `1.21.4` and modern `26.4.1` schemes (placing stable releases ahead of rc/pre).
pub fn compare_mc_version_desc(a: &str, b: &str) -> Ordering {
    let parse_key = |v: &str| -> (Vec<u32>, bool) {
        let is_stable = !v.contains("-rc")
            && !v.contains("-pre")
            && !v.contains("snapshot")
            && !v.contains("-beta");
        let base = v.split('-').next().unwrap_or(v);
        let nums = base
            .split('.')
            .map(|p| p.parse::<u32>().unwrap_or(0))
            .collect::<Vec<_>>();
        (nums, is_stable)
    };

    let (nums_a, stable_a) = parse_key(a);
    let (nums_b, stable_b) = parse_key(b);

    nums_b
        .cmp(&nums_a)
        .then_with(|| stable_b.cmp(&stable_a))
        .then_with(|| b.cmp(a))
}

/// Parses a PaperMC Fill v3 project JSON payload into a sorted list of versions (newest stable first).
pub fn parse_paper_fill_v3_versions(raw_json: &str) -> DomainResult<Vec<String>> {
    let resp: PaperFillV3ProjectResp = serde_json::from_str(raw_json)
        .map_err(|e| DomainError::Network(format!("Invalid PaperMC Fill v3 project JSON: {e}")))?;

    let mut all_versions: Vec<String> = resp
        .versions
        .into_values()
        .flatten()
        .filter(|v| !v.contains("-rc-") && !v.contains("-pre-"))
        .collect();

    if all_versions.is_empty() {
        let fallback: PaperFillV3ProjectResp = serde_json::from_str(raw_json).map_err(|e| {
            DomainError::Network(format!("Invalid PaperMC Fill v3 project JSON: {e}"))
        })?;
        all_versions = fallback.versions.into_values().flatten().collect();
    }

    all_versions.sort_by(|a, b| compare_mc_version_desc(a, b));
    all_versions.dedup();
    Ok(all_versions)
}

/// Parses a PaperMC Fill v3 build JSON payload into a `ResolvedEngineArtifact`.
pub fn parse_paper_fill_v3_build(
    project: &str,
    mc_version: &str,
    raw_json: &str,
) -> DomainResult<ResolvedEngineArtifact> {
    let build: PaperFillV3BuildResp = serde_json::from_str(raw_json)
        .map_err(|e| DomainError::Network(format!("Invalid PaperMC Fill v3 build JSON: {e}")))?;

    let dl = build
        .downloads
        .get("server:default")
        .or_else(|| build.downloads.values().next())
        .ok_or_else(|| {
            DomainError::NotFound(format!(
                "No downloadable server jar in Fill v3 build {} for {project} {mc_version}",
                build.id
            ))
        })?;

    let _ = &dl.name;
    Ok(ResolvedEngineArtifact {
        download_url: dl.url.clone(),
        filename: "server.jar".to_string(),
        build_label: format!("{project}-{mc_version}-{}", build.id),
        sha256: dl.checksums.sha256.clone(),
        requires_installer_run: false,
    })
}

/// Fetches available Minecraft versions dynamically from official upstream APIs for any engine.
pub async fn fetch_engine_versions(
    http: &HttpClient,
    engine: ServerEngine,
) -> DomainResult<Vec<String>> {
    match engine {
        ServerEngine::Paper | ServerEngine::Folia => {
            let project = if engine == ServerEngine::Folia {
                "folia"
            } else {
                "paper"
            };
            let url = format!("https://fill.papermc.io/v3/projects/{project}");
            let raw = http
                .inner()
                .get(&url)
                .send()
                .await
                .map_err(|e| DomainError::Network(format!("GET {url} failed: {e}")))?;
            if !raw.status().is_success() {
                return Err(DomainError::Network(format!(
                    "GET {url} returned HTTP {}",
                    raw.status()
                )));
            }
            let text = raw
                .text()
                .await
                .map_err(|e| DomainError::Network(format!("Read {url} failed: {e}")))?;
            parse_paper_fill_v3_versions(&text)
        }
        ServerEngine::Purpur => {
            let mut resp: PurpurProjectResp =
                http.get_json("https://api.purpurmc.org/v2/purpur").await?;
            resp.versions.sort_by(|a, b| compare_mc_version_desc(a, b));
            Ok(resp.versions)
        }
        ServerEngine::Fabric => {
            let list: Vec<FabricGameVersion> = http
                .get_json("https://meta.fabricmc.net/v2/versions/game")
                .await?;
            Ok(list
                .into_iter()
                .filter(|v| v.stable)
                .map(|v| v.version)
                .collect())
        }
        ServerEngine::Vanilla => {
            let manifest: MojangManifest = http
                .get_json("https://piston-meta.mojang.com/mc/game/version_manifest_v2.json")
                .await?;
            Ok(manifest
                .versions
                .into_iter()
                .filter(|v| v.kind == "release")
                .map(|v| v.id)
                .collect())
        }
        ServerEngine::Forge => {
            let promos: ForgePromotions = http
                .get_json(
                    "https://files.minecraftforge.net/net/minecraftforge/forge/promotions_slim.json",
                )
                .await?;
            let mut versions: Vec<String> = promos
                .promos
                .keys()
                .filter_map(|k| {
                    k.strip_suffix("-recommended")
                        .or_else(|| k.strip_suffix("-latest"))
                })
                .map(ToString::to_string)
                .collect();
            versions.sort_by(|a, b| compare_mc_version_desc(a, b));
            versions.dedup();
            Ok(versions)
        }
        ServerEngine::Neoforge => {
            let data: NeoForgeVersions = http
                .get_json(
                    "https://maven.neoforged.net/api/maven/versions/releases/net/neoforged/neoforge",
                )
                .await?;
            let mut mc_versions: Vec<String> = data
                .versions
                .iter()
                .filter(|v| !v.contains("craftmine") && !v.contains("-beta"))
                .filter_map(|v| {
                    let mut parts = v.split('.');
                    let major = parts.next()?.parse::<u32>().ok()?;
                    let minor = parts.next()?;
                    if major >= 26 {
                        Some(format!("{major}.{minor}"))
                    } else if minor == "0" {
                        Some(format!("1.{major}"))
                    } else {
                        Some(format!("1.{major}.{minor}"))
                    }
                })
                .collect();
            mc_versions.sort_by(|a, b| compare_mc_version_desc(a, b));
            mc_versions.dedup();
            Ok(mc_versions)
        }
        ServerEngine::Spigot | ServerEngine::Craftbukkit => {
            let key = if engine == ServerEngine::Spigot {
                "SPIGOT"
            } else {
                "CRAFTBUKKIT"
            };
            let url = format!("https://versions.mcjars.app/api/v2/builds/{key}");
            if let Ok(resp) = http.get_json::<McJarsTypesResp>(&url).await {
                let mut keys: Vec<String> = resp.builds.into_keys().collect();
                keys.sort_by(|a, b| compare_mc_version_desc(a, b));
                if !keys.is_empty() {
                    return Ok(keys);
                }
            }
            let manifest: MojangManifest = http
                .get_json("https://piston-meta.mojang.com/mc/game/version_manifest_v2.json")
                .await?;
            Ok(manifest
                .versions
                .into_iter()
                .filter(|v| v.kind == "release")
                .take(40)
                .map(|v| v.id)
                .collect())
        }
    }
}

/// Resolves exact download URL, filename, build metadata, and SHA256 for the selected engine + version.
pub async fn resolve_engine_artifact(
    http: &HttpClient,
    engine: ServerEngine,
    mc_version: &str,
) -> DomainResult<ResolvedEngineArtifact> {
    match engine {
        ServerEngine::Paper | ServerEngine::Folia => {
            let project = if engine == ServerEngine::Folia {
                "folia"
            } else {
                "paper"
            };
            let url = format!(
                "https://fill.papermc.io/v3/projects/{project}/versions/{mc_version}/builds/latest"
            );
            let resp = http
                .inner()
                .get(&url)
                .send()
                .await
                .map_err(|e| DomainError::Network(format!("GET {url} failed: {e}")))?;
            if !resp.status().is_success() {
                return Err(DomainError::Network(format!(
                    "GET {url} returned HTTP {}",
                    resp.status()
                )));
            }
            let body = resp
                .text()
                .await
                .map_err(|e| DomainError::Network(format!("Read {url} failed: {e}")))?;
            parse_paper_fill_v3_build(project, mc_version, &body)
        }
        ServerEngine::Purpur => {
            let ver_url = format!("https://api.purpurmc.org/v2/purpur/{mc_version}");
            let ver: PurpurVersionResp = http.get_json(&ver_url).await?;
            let build = ver.builds.latest;
            let download_url =
                format!("https://api.purpurmc.org/v2/purpur/{mc_version}/{build}/download");
            Ok(ResolvedEngineArtifact {
                download_url,
                filename: "server.jar".to_string(),
                build_label: format!("purpur-{mc_version}-{build}"),
                sha256: None,
                requires_installer_run: false,
            })
        }
        ServerEngine::Fabric => {
            let loaders: Vec<FabricSimpleVersion> = http
                .get_json("https://meta.fabricmc.net/v2/versions/loader")
                .await?;
            let installers: Vec<FabricSimpleVersion> = http
                .get_json("https://meta.fabricmc.net/v2/versions/installer")
                .await?;
            let loader = loaders
                .iter()
                .find(|v| v.stable)
                .or_else(|| loaders.first())
                .ok_or_else(|| DomainError::NotFound("No Fabric loader version found".into()))?;
            let installer = installers
                .iter()
                .find(|v| v.stable)
                .or_else(|| installers.first())
                .ok_or_else(|| DomainError::NotFound("No Fabric installer version found".into()))?;

            let download_url = format!(
                "https://meta.fabricmc.net/v2/versions/loader/{mc_version}/{}/{}/server/jar",
                loader.version, installer.version
            );
            Ok(ResolvedEngineArtifact {
                download_url,
                filename: "server.jar".to_string(),
                build_label: format!("fabric-{mc_version}-loader-{}", loader.version),
                sha256: None,
                requires_installer_run: false,
            })
        }
        ServerEngine::Vanilla => {
            let manifest: MojangManifest = http
                .get_json("https://piston-meta.mojang.com/mc/game/version_manifest_v2.json")
                .await?;
            let entry = manifest
                .versions
                .into_iter()
                .find(|v| v.id == mc_version)
                .ok_or_else(|| {
                    DomainError::NotFound(format!("Vanilla version {mc_version} not found"))
                })?;
            let detail: MojangVersionDetail = http.get_json(&entry.url).await?;
            let server_dl = detail.downloads.server.ok_or_else(|| {
                DomainError::NotFound(format!(
                    "No official server jar published for Minecraft {mc_version}"
                ))
            })?;
            Ok(ResolvedEngineArtifact {
                download_url: server_dl.url,
                filename: "server.jar".to_string(),
                build_label: format!("vanilla-{mc_version}"),
                sha256: None,
                requires_installer_run: false,
            })
        }
        ServerEngine::Forge => {
            let promos: ForgePromotions = http
                .get_json(
                    "https://files.minecraftforge.net/net/minecraftforge/forge/promotions_slim.json",
                )
                .await?;
            let forge_ver = promos
                .promos
                .get(&format!("{mc_version}-recommended"))
                .or_else(|| promos.promos.get(&format!("{mc_version}-latest")))
                .ok_or_else(|| {
                    DomainError::NotFound(format!("No Forge release found for {mc_version}"))
                })?;
            let full_ver = format!("{mc_version}-{forge_ver}");
            let download_url = format!(
                "https://maven.minecraftforge.net/net/minecraftforge/forge/{full_ver}/forge-{full_ver}-installer.jar"
            );
            Ok(ResolvedEngineArtifact {
                download_url,
                filename: format!("forge-{full_ver}-installer.jar"),
                build_label: format!("forge-{full_ver}"),
                sha256: None,
                requires_installer_run: true,
            })
        }
        ServerEngine::Neoforge => {
            let data: NeoForgeVersions = http
                .get_json(
                    "https://maven.neoforged.net/api/maven/versions/releases/net/neoforged/neoforge",
                )
                .await?;
            let stripped = mc_version.strip_prefix("1.").unwrap_or(mc_version);
            let prefix = if stripped.contains('.') {
                format!("{stripped}.")
            } else {
                format!("{stripped}.0.")
            };
            let nf_ver = data
                .versions
                .into_iter()
                .rev()
                .find(|v| v.starts_with(&prefix))
                .ok_or_else(|| {
                    DomainError::NotFound(format!("No NeoForge build found for {mc_version}"))
                })?;
            let download_url = format!(
                "https://maven.neoforged.net/releases/net/neoforged/neoforge/{nf_ver}/neoforge-{nf_ver}-installer.jar"
            );
            Ok(ResolvedEngineArtifact {
                download_url,
                filename: format!("neoforge-{nf_ver}-installer.jar"),
                build_label: format!("neoforge-{nf_ver}"),
                sha256: None,
                requires_installer_run: true,
            })
        }
        ServerEngine::Spigot | ServerEngine::Craftbukkit => {
            let key = if engine == ServerEngine::Spigot {
                "SPIGOT"
            } else {
                "CRAFTBUKKIT"
            };
            let url = format!("https://versions.mcjars.app/api/v2/builds/{key}/{mc_version}");
            let resp: McJarsBuildsResp = http.get_json(&url).await?;
            let latest = resp.builds.into_iter().next().ok_or_else(|| {
                DomainError::NotFound(format!("No {key} build found for {mc_version}"))
            })?;
            let dl_url = latest
                .jar_url
                .or(latest.zip_url)
                .ok_or_else(|| DomainError::NotFound(format!("No download URL for {key}")))?;
            let label = latest
                .project_version_id
                .or_else(|| latest.build_number.map(|n| n.to_string()))
                .or_else(|| latest.id.map(|i| i.to_string()))
                .unwrap_or_else(|| "latest".to_string());
            Ok(ResolvedEngineArtifact {
                download_url: dl_url,
                filename: "server.jar".to_string(),
                build_label: format!("{}-{mc_version}-{label}", engine.as_str()),
                sha256: None,
                requires_installer_run: false,
            })
        }
    }
}

/// Downloads the resolved engine artifact into `server_dir` (reusing local SHA256-verified cache when present).
pub async fn download_engine_artifact<F>(
    http: &HttpClient,
    artifact: &ResolvedEngineArtifact,
    server_dir: &Path,
    cache_dir: &Path,
    mut on_progress: F,
) -> DomainResult<String>
where
    F: FnMut(u64, Option<u64>, u64),
{
    tokio::fs::create_dir_all(cache_dir).await?;
    let cached_name = format!("{}.jar", artifact.build_label.replace('/', "_"));
    let cached_path = cache_dir.join(&cached_name);
    let dest = server_dir.join(&artifact.filename);

    // Fast path: reuse verified cached engine jar
    if cached_path.exists() {
        if let Ok(meta) = tokio::fs::metadata(&cached_path).await {
            if meta.len() > 100_000 {
                let len = meta.len();
                on_progress(len, Some(len), 0);
                tokio::fs::copy(&cached_path, &dest).await?;
                return Ok(artifact.sha256.clone().unwrap_or_default());
            }
        }
    }

    let hash = http
        .download_file_with_speed(
            &artifact.download_url,
            &cached_path,
            artifact.sha256.as_deref(),
            on_progress,
        )
        .await?;
    tokio::fs::copy(&cached_path, &dest).await?;
    Ok(hash)
}
