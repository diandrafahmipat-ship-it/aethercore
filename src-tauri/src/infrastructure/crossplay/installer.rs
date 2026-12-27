use std::path::Path;

use crate::domain::error::DomainResult;
use crate::domain::server::{CrossPlayConfig, ServerEngine};
use crate::infrastructure::providers::http::HttpClient;
use crate::infrastructure::providers::modrinth::resolve_modrinth_latest_version;

#[derive(Debug, Clone)]
pub struct CrossPlayInstallOutcome {
    pub installed: Vec<String>,
    pub warnings: Vec<String>,
}

/// Automatically downloads and installs the Universal Cross-Play suite matching `engine` and `mc_version`:
/// GeyserMC, Floodgate, ViaVersion, ViaBackwards, ViaRewind, SkinsRestorer, Chunky, and optional Distant Horizons.
pub async fn install_crossplay_suite<F>(
    http: &HttpClient,
    server_dir: &Path,
    engine: ServerEngine,
    mc_version: &str,
    config: &CrossPlayConfig,
    mut on_status: F,
) -> DomainResult<CrossPlayInstallOutcome>
where
    F: FnMut(String),
{
    let addon_dir = server_dir.join(engine.addon_folder());
    tokio::fs::create_dir_all(&addon_dir).await?;

    let mut installed = Vec::new();
    let mut warnings = Vec::new();

    if !config.enabled {
        return Ok(CrossPlayInstallOutcome {
            installed,
            warnings,
        });
    }

    // 1. GeyserMC via official GeyserMC download API
    if config.install_geyser {
        let geyser_platform = match engine {
            ServerEngine::Paper
            | ServerEngine::Purpur
            | ServerEngine::Folia
            | ServerEngine::Spigot
            | ServerEngine::Craftbukkit => Some(("spigot", "Geyser-Spigot.jar")),
            ServerEngine::Fabric => Some(("fabric", "Geyser-Fabric.jar")),
            ServerEngine::Neoforge => Some(("neoforge", "Geyser-NeoForge.jar")),
            _ => None,
        };
        if let Some((plat, filename)) = geyser_platform {
            on_status(format!("Downloading GeyserMC ({plat})..."));
            let url = format!(
                "https://download.geysermc.org/v2/projects/geyser/versions/latest/builds/latest/downloads/{plat}"
            );
            match http
                .download_file(&url, &addon_dir.join(filename), None, |_, _| {})
                .await
            {
                Ok(_) => installed.push(filename.to_string()),
                Err(e) => warnings.push(format!("GeyserMC download failed: {e}")),
            }
        }
    }

    // 2. Floodgate via official GeyserMC download API
    if config.install_floodgate {
        let fg_platform = match engine {
            ServerEngine::Paper
            | ServerEngine::Purpur
            | ServerEngine::Folia
            | ServerEngine::Spigot
            | ServerEngine::Craftbukkit => Some(("spigot", "floodgate-spigot.jar")),
            ServerEngine::Fabric => Some(("fabric", "floodgate-fabric.jar")),
            _ => None,
        };
        if let Some((plat, filename)) = fg_platform {
            on_status(format!("Downloading Floodgate ({plat})..."));
            let url = format!(
                "https://download.geysermc.org/v2/projects/floodgate/versions/latest/builds/latest/downloads/{plat}"
            );
            match http
                .download_file(&url, &addon_dir.join(filename), None, |_, _| {})
                .await
            {
                Ok(_) => installed.push(filename.to_string()),
                Err(e) => warnings.push(format!("Floodgate download failed: {e}")),
            }
        }
    }

    // 3. Modrinth-hosted universal plugins/mods
    let mut modrinth_targets: Vec<(&str, &str)> = Vec::new();
    if config.install_viaversion {
        modrinth_targets.push(("ViaVersion", "viaversion"));
        modrinth_targets.push(("ViaBackwards", "viabackwards"));
        if engine.supports_plugins() {
            modrinth_targets.push(("ViaRewind", "viarewind"));
        }
    }
    if config.install_skins_restorer && engine.supports_plugins() {
        modrinth_targets.push(("SkinsRestorer", "skinsrestorer"));
    }
    if config.install_chunky {
        modrinth_targets.push(("Chunky", "chunky"));
    }
    if config.install_distant_horizons {
        if engine.supports_plugins() {
            modrinth_targets.push(("Distant Horizons Support", "distant-horizons-support"));
        } else {
            modrinth_targets.push(("Distant Horizons", "distanthorizons"));
        }
    }

    for (label, slug) in modrinth_targets {
        on_status(format!("Installing {label}..."));
        match resolve_modrinth_latest_version(http, slug, engine, mc_version).await {
            Ok((_ver, file)) => {
                let dest = addon_dir.join(&file.filename);
                match http.download_file(&file.url, &dest, None, |_, _| {}).await {
                    Ok(_) => installed.push(file.filename),
                    Err(e) => warnings.push(format!("{label} download failed: {e}")),
                }
            }
            Err(e) => warnings.push(format!("{label} skipped ({e})")),
        }
    }

    Ok(CrossPlayInstallOutcome {
        installed,
        warnings,
    })
}

/// One-click curated performance/map plugin installer (Chunky, Distant Horizons, BlueMap, Squaremap).
pub async fn install_curated_addon(
    http: &HttpClient,
    target_dir: &Path,
    engine: ServerEngine,
    mc_version: &str,
    slug: &str,
) -> DomainResult<String> {
    tokio::fs::create_dir_all(target_dir).await?;
    let (_ver, file) = resolve_modrinth_latest_version(http, slug, engine, mc_version).await?;
    let dest = target_dir.join(&file.filename);
    http.download_file(&file.url, &dest, None, |_, _| {}).await?;
    Ok(file.filename)
}
