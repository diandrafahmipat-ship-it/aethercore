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

#[derive(Deserialize)]
struct PaperProjectResp {
    versions: Vec<String>,
}

#[derive(Deserialize)]
struct PaperVersionResp {
    builds: Vec<u64>,
}

#[derive(Deserialize)]
struct PaperBuildResp {
    downloads: PaperDownloads,
}

#[derive(Deserialize)]
struct PaperDownloads {
    application: PaperApplication,
}

#[derive(Deserialize)]
struct PaperApplication {
    name: String,
    sha256: String,
}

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
    builds: std::collections::HashMap<String, serde_json::Value>,
}

#[derive(Deserialize)]
struct McJarsBuildsResp {
    builds: Vec<McJarsBuild>,
}

#[derive(Deserialize)]
struct McJarsBuild {
    #[serde(rename = "projectVersionId")]
    project_version_id: Option<String>,
    #[serde(rename = "jarUrl")]
    jar_url: Option<String>,
    #[serde(rename = "zipUrl")]
    zip_url: Option<String>,
    changes: Option<Vec<String>>,
    id: Option<u64>,
}

#[derive(Deserialize)]
struct ForgePromotions {
    promos: std::collections::HashMap<String, String>,
}

#[derive(Deserialize)]
struct NeoForgeVersions {
    versions: Vec<String>,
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
            let url = format!("https://api.papermc.io/v2/projects/{project}");
            let mut resp: PaperProjectResp = http.get_json(&url).await?;
            resp.versions.reverse();
            Ok(resp.versions)
        }
        ServerEngine::Purpur => {
            let mut resp: PurpurProjectResp =
                http.get_json("https://api.purpurmc.org/v2/purpur").await?;
            resp.versions.reverse();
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
                .get_json("https://files.minecraftforge.net/net/minecraftforge/promotions_slim.json")
                .await?;
            let mut versions: Vec<String> = promos
                .promos
                .keys()
                .filter_map(|k| k.strip_suffix("-recommended").or_else(|| k.strip_suffix("-latest")))
                .map(ToString::to_string)
                .collect();
            versions.sort();
            versions.dedup();
            versions.reverse();
            Ok(versions)
        }
        ServerEngine::Neoforge => {
            let data: NeoForgeVersions = http
                .get_json(
                    "https://maven.neoforged.net/api/maven/versions/releases/net/neoforged/neoforge",
                )
                .await?;
            // Map NeoForge version (e.g. 21.1.72 -> MC 1.21.1)
            let mut mc_versions: Vec<String> = data
                .versions
                .iter()
                .filter_map(|v| {
                    let mut parts = v.split('.');
                    let major = parts.next()?;
                    let minor = parts.next()?;
                    if minor == "0" {
                        Some(format!("1.{major}"))
                    } else {
                        Some(format!("1.{major}.{minor}"))
                    }
                })
                .collect();
            mc_versions.sort();
            mc_versions.dedup();
            mc_versions.reverse();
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
                keys.sort();
                keys.reverse();
                if !keys.is_empty() {
                    return Ok(keys);
                }
            }
            // Fallback to Mojang release versions list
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
            let ver_url = format!(
                "https://api.papermc.io/v2/projects/{project}/versions/{mc_version}"
            );
            let ver: PaperVersionResp = http.get_json(&ver_url).await?;
            let latest_build = ver.builds.into_iter().last().ok_or_else(|| {
                DomainError::NotFound(format!("No builds found for {project} {mc_version}"))
            })?;
            let build_url = format!(
                "https://api.papermc.io/v2/projects/{project}/versions/{mc_version}/builds/{latest_build}"
            );
            let build: PaperBuildResp = http.get_json(&build_url).await?;
            let app = build.downloads.application;
            let download_url = format!(
                "https://api.papermc.io/v2/projects/{project}/versions/{mc_version}/builds/{latest_build}/downloads/{}",
                app.name
            );
            Ok(ResolvedEngineArtifact {
                download_url,
                filename: "server.jar".to_string(),
                build_label: format!("{project}-{mc_version}-{latest_build}"),
                sha256: Some(app.sha256),
                requires_installer_run: false,
            })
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
                .get_json("https://files.minecraftforge.net/net/minecraftforge/promotions_slim.json")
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
            let _ = &latest.changes;
            let dl_url = latest
                .jar_url
                .or(latest.zip_url)
                .ok_or_else(|| DomainError::NotFound(format!("No download URL for {key}")))?;
            let label = latest
                .project_version_id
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

/// Downloads the resolved engine artifact into `server_dir`.
pub async fn download_engine_artifact<F>(
    http: &HttpClient,
    artifact: &ResolvedEngineArtifact,
    server_dir: &Path,
    on_progress: F,
) -> DomainResult<String>
where
    F: FnMut(u64, Option<u64>),
{
    let dest = server_dir.join(&artifact.filename);
    http.download_file(
        &artifact.download_url,
        &dest,
        artifact.sha256.as_deref(),
        on_progress,
    )
    .await
}
