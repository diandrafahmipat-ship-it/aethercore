use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;

use tokio::sync::Semaphore;
use tokio::task::JoinSet;

use crate::domain::error::DomainResult;
use crate::domain::server::{CrossPlayConfig, ServerEngine};
use crate::infrastructure::providers::http::HttpClient;
use crate::infrastructure::providers::modrinth::resolve_modrinth_latest_version;

/// Filename of the bundled AetherCore ClickGuard compatibility plugin.
pub const CLICK_GUARD_JAR_NAME: &str = "AetherCoreClickGuard.jar";

/// Embedded pure-Java-17 Paper/Purpur/Folia/Spigot plugin that rescues malformed
/// `serverbound/minecraft:container_click` packets before `PacketDecoder` can kick players
/// with `DecoderException`, while preserving authoritative server-side crafting & inventory clicks.
const CLICK_GUARD_JAR_BYTES: &[u8] =
    include_bytes!("../../../resources/AetherCoreClickGuard.jar");

/// Ensures `AetherCoreClickGuard.jar` is installed and up-to-date in `plugins/` for all
/// plugin-capable engines (Paper, Purpur, Folia, Spigot, CraftBukkit).
///
/// Respects explicit user disable (`AetherCoreClickGuard.jar.disabled`) and skips writes when the
/// on-disk JAR already matches the embedded version byte-for-byte.
/// Returns `Ok(true)` if the JAR was freshly installed or updated, `Ok(false)` otherwise.
pub fn ensure_click_guard_plugin(
    server_dir: &Path,
    engine: ServerEngine,
) -> DomainResult<bool> {
    if !engine.supports_plugins() {
        return Ok(false);
    }

    let plugins_dir = server_dir.join(engine.addon_folder());
    std::fs::create_dir_all(&plugins_dir)?;

    let disabled_path = plugins_dir.join(format!("{CLICK_GUARD_JAR_NAME}.disabled"));
    if disabled_path.exists() {
        return Ok(false);
    }

    let dest = plugins_dir.join(CLICK_GUARD_JAR_NAME);
    if dest.exists() {
        if let Ok(existing) = std::fs::read(&dest) {
            if existing == CLICK_GUARD_JAR_BYTES {
                return Ok(false);
            }
        }
    }

    let tmp = plugins_dir.join(format!(".{CLICK_GUARD_JAR_NAME}.tmp"));
    std::fs::write(&tmp, CLICK_GUARD_JAR_BYTES)?;
    std::fs::rename(&tmp, &dest)?;
    Ok(true)
}

#[derive(Debug, Clone)]
pub struct CrossPlayInstallOutcome {
    pub installed: Vec<String>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct CrossPlayProgressUpdate {
    pub completed: usize,
    pub total: usize,
    pub current_item: String,
    pub speed_bps: u64,
}

enum SuiteDownloadSpec {
    DirectUrl {
        label: String,
        url: String,
        filename: String,
    },
    ModrinthSlug {
        label: String,
        slug: String,
    },
}

/// Concurrently downloads and installs the Universal Cross-Play suite matching `engine` and `mc_version`:
/// GeyserMC, Floodgate, ViaVersion, ViaBackwards, ViaRewind, SkinsRestorer, Chunky,
/// optional Distant Horizons, and optional AuthMeReloaded.
/// Reuses local cache files when present to dramatically accelerate repeated server creation.
#[allow(clippy::too_many_arguments)]
pub async fn install_crossplay_suite<F>(
    http: &HttpClient,
    server_dir: &Path,
    cache_dir: &Path,
    engine: ServerEngine,
    mc_version: &str,
    config: &CrossPlayConfig,
    on_progress: F,
) -> DomainResult<CrossPlayInstallOutcome>
where
    F: Fn(CrossPlayProgressUpdate) + Send + Sync + 'static,
{
    let addon_dir = server_dir.join(engine.addon_folder());
    tokio::fs::create_dir_all(&addon_dir).await?;
    tokio::fs::create_dir_all(cache_dir).await?;

    if !config.enabled {
        return Ok(CrossPlayInstallOutcome {
            installed: Vec::new(),
            warnings: Vec::new(),
        });
    }

    let mut specs: Vec<SuiteDownloadSpec> = Vec::new();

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
            specs.push(SuiteDownloadSpec::DirectUrl {
                label: format!("GeyserMC ({plat})"),
                url: format!(
                    "https://download.geysermc.org/v2/projects/geyser/versions/latest/builds/latest/downloads/{plat}"
                ),
                filename: filename.to_string(),
            });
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
            specs.push(SuiteDownloadSpec::DirectUrl {
                label: format!("Floodgate ({plat})"),
                url: format!(
                    "https://download.geysermc.org/v2/projects/floodgate/versions/latest/builds/latest/downloads/{plat}"
                ),
                filename: filename.to_string(),
            });
        }
    }

    // 3. Modrinth-hosted universal multi-version & compatibility suite
    if config.install_viaversion {
        if engine.supports_plugins() {
            specs.push(SuiteDownloadSpec::ModrinthSlug {
                label: "ViaVersion (Semua Versi Baru)".into(),
                slug: "viaversion".into(),
            });
            specs.push(SuiteDownloadSpec::ModrinthSlug {
                label: "ViaBackwards (Versi Lama)".into(),
                slug: "viabackwards".into(),
            });
            specs.push(SuiteDownloadSpec::ModrinthSlug {
                label: "ViaRewind (Versi Klasik 1.8+)".into(),
                slug: "viarewind".into(),
            });
        } else if engine == ServerEngine::Fabric {
            specs.push(SuiteDownloadSpec::ModrinthSlug {
                label: "ViaVersion (Fabric)".into(),
                slug: "viaversion".into(),
            });
            specs.push(SuiteDownloadSpec::ModrinthSlug {
                label: "ViaBackwards (Fabric)".into(),
                slug: "viabackwards".into(),
            });
        }
    }

    if config.install_skins_restorer && engine.supports_plugins() {
        specs.push(SuiteDownloadSpec::ModrinthSlug {
            label: "SkinsRestorer (Skin Non-Premium/Bedrock)".into(),
            slug: "skinsrestorer".into(),
        });
    }

    if config.install_chunky {
        specs.push(SuiteDownloadSpec::ModrinthSlug {
            label: "Chunky (Pre-Gen Map Jarak Jauh)".into(),
            slug: "chunky".into(),
        });
    }

    if config.install_distant_horizons {
        let (label, slug) = if engine.supports_plugins() {
            ("Distant Horizons Support", "distant-horizons-support")
        } else {
            ("Distant Horizons", "distanthorizons")
        };
        specs.push(SuiteDownloadSpec::ModrinthSlug {
            label: label.into(),
            slug: slug.into(),
        });
    }

    if config.install_authme && engine.supports_plugins() {
        specs.push(SuiteDownloadSpec::ModrinthSlug {
            label: "AuthMeReloaded (Login Akun Offline)".into(),
            slug: "authmereloaded".into(),
        });
    }

    // Role & Permission Engine (LuckPerms) for Owner / Admin / Custom Roles
    if engine.supports_plugins() {
        specs.push(SuiteDownloadSpec::ModrinthSlug {
            label: "LuckPerms (Sistem Role Owner & Admin)".into(),
            slug: "luckperms".into(),
        });
    }

    let total = specs.len();
    if total == 0 {
        return Ok(CrossPlayInstallOutcome {
            installed: Vec::new(),
            warnings: Vec::new(),
        });
    }

    let cb = Arc::new(on_progress);
    let completed = Arc::new(AtomicUsize::new(0));
    let last_speed = Arc::new(AtomicU64::new(0));
    let sem = Arc::new(Semaphore::new(4));
    let mut join_set: JoinSet<Result<String, String>> = JoinSet::new();

    cb(CrossPlayProgressUpdate {
        completed: 0,
        total,
        current_item: format!("Menyiapkan {total} plugin Cross-Play secara paralel..."),
        speed_bps: 0,
    });

    for spec in specs {
        let http_c = http.clone();
        let addon_dir_c = addon_dir.clone();
        let cache_dir_c = cache_dir.to_path_buf();
        let mc_ver_c = mc_version.to_string();
        let sem_c = Arc::clone(&sem);
        let cb_c = Arc::clone(&cb);
        let completed_c = Arc::clone(&completed);
        let speed_c = Arc::clone(&last_speed);

        join_set.spawn(async move {
            let Ok(_permit) = sem_c.acquire().await else {
                return Err("Semaphore closed".to_string());
            };

            let result = match spec {
                SuiteDownloadSpec::DirectUrl {
                    label,
                    url,
                    filename,
                } => {
                    let cached = cache_dir_c.join(&filename);
                    let dest = addon_dir_c.join(&filename);
                    cb_c(CrossPlayProgressUpdate {
                        completed: completed_c.load(Ordering::Relaxed),
                        total,
                        current_item: format!("Mengunduh {label}..."),
                        speed_bps: speed_c.load(Ordering::Relaxed),
                    });

                    // Reuse recently cached direct build (< 24h old) for instant provisioning
                    if is_fresh_cache(&cached, 24 * 3600)
                        && tokio::fs::copy(&cached, &dest).await.is_ok()
                    {
                        Ok((label, filename))
                    } else {
                        let speed_inner = Arc::clone(&speed_c);
                        let cb_inner = Arc::clone(&cb_c);
                        let comp_inner = Arc::clone(&completed_c);
                        let label_inner = label.clone();
                        match http_c
                            .download_file_with_speed(&url, &cached, None, move |dl, tot, bps| {
                                speed_inner.store(bps, Ordering::Relaxed);
                                let size_info = match tot {
                                    Some(t) if t > 0 => format!(
                                        " ({:.1}/{:.1} MB)",
                                        dl as f64 / 1_048_576.0,
                                        t as f64 / 1_048_576.0
                                    ),
                                    _ => format!(" ({:.1} MB)", dl as f64 / 1_048_576.0),
                                };
                                cb_inner(CrossPlayProgressUpdate {
                                    completed: comp_inner.load(Ordering::Relaxed),
                                    total,
                                    current_item: format!("Mengunduh {label_inner}{size_info}..."),
                                    speed_bps: bps,
                                });
                            })
                            .await
                        {
                            Ok(_) => {
                                let _ = tokio::fs::copy(&cached, &dest).await;
                                Ok((label, filename))
                            }
                            Err(e) => Err(format!("{label}: {e}")),
                        }
                    }
                }
                SuiteDownloadSpec::ModrinthSlug { label, slug } => {
                    cb_c(CrossPlayProgressUpdate {
                        completed: completed_c.load(Ordering::Relaxed),
                        total,
                        current_item: format!("Mencari rilis stabil terbaru {label}..."),
                        speed_bps: speed_c.load(Ordering::Relaxed),
                    });
                    match resolve_modrinth_latest_version(&http_c, &slug, engine, &mc_ver_c).await {
                        Ok((_ver, file)) => {
                            let cached = cache_dir_c.join(&file.filename);
                            let dest = addon_dir_c.join(&file.filename);
                            if cached.exists() && tokio::fs::copy(&cached, &dest).await.is_ok() {
                                Ok((label, file.filename))
                            } else {
                                let speed_inner = Arc::clone(&speed_c);
                                let cb_inner = Arc::clone(&cb_c);
                                let comp_inner = Arc::clone(&completed_c);
                                let label_inner = label.clone();
                                match http_c
                                    .download_file_with_speed(
                                        &file.url,
                                        &cached,
                                        None,
                                        move |dl, tot, bps| {
                                            speed_inner.store(bps, Ordering::Relaxed);
                                            let size_info = match tot {
                                                Some(t) if t > 0 => format!(
                                                    " ({:.1}/{:.1} MB)",
                                                    dl as f64 / 1_048_576.0,
                                                    t as f64 / 1_048_576.0
                                                ),
                                                _ => format!(" ({:.1} MB)", dl as f64 / 1_048_576.0),
                                            };
                                            cb_inner(CrossPlayProgressUpdate {
                                                completed: comp_inner.load(Ordering::Relaxed),
                                                total,
                                                current_item: format!(
                                                    "Mengunduh {label_inner}{size_info}..."
                                                ),
                                                speed_bps: bps,
                                            });
                                        },
                                    )
                                    .await
                                {
                                    Ok(_) => {
                                        let _ = tokio::fs::copy(&cached, &dest).await;
                                        Ok((label, file.filename))
                                    }
                                    Err(e) => Err(format!("{label}: {e}")),
                                }
                            }
                        }
                        Err(e) => Err(format!("{label} dilewati ({e})")),
                    }
                }
            };

            let done_now = completed_c.fetch_add(1, Ordering::SeqCst) + 1;
            match result {
                Ok((label, filename)) => {
                    cb_c(CrossPlayProgressUpdate {
                        completed: done_now,
                        total,
                        current_item: format!("Selesai memasang {label} ({done_now}/{total})"),
                        speed_bps: speed_c.load(Ordering::Relaxed),
                    });
                    Ok(filename)
                }
                Err(warn) => {
                    cb_c(CrossPlayProgressUpdate {
                        completed: done_now,
                        total,
                        current_item: format!("Selesai ({done_now}/{total})"),
                        speed_bps: speed_c.load(Ordering::Relaxed),
                    });
                    Err(warn)
                }
            }
        });
    }

    let mut installed = Vec::new();
    let mut warnings = Vec::new();
    while let Some(joined) = join_set.join_next().await {
        match joined {
            Ok(Ok(fname)) => installed.push(fname),
            Ok(Err(w)) => warnings.push(w),
            Err(e) => warnings.push(format!("Worker join error: {e}")),
        }
    }

    if engine.supports_plugins() {
        match ensure_click_guard_plugin(server_dir, engine) {
            Ok(true) => installed.push(CLICK_GUARD_JAR_NAME.to_string()),
            Ok(false) => {}
            Err(e) => warnings.push(format!("AetherCoreClickGuard install warning: {e}")),
        }
    }

    Ok(CrossPlayInstallOutcome {
        installed,
        warnings,
    })
}

fn is_fresh_cache(path: &PathBuf, max_age_secs: u64) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    if meta.len() == 0 {
        return false;
    }
    meta.modified()
        .ok()
        .and_then(|m| m.elapsed().ok())
        .is_some_and(|age| age.as_secs() < max_age_secs)
}

/// Detects unstable `-SNAPSHOT.jar` ViaVersion/ViaBackwards/ViaRewind builds on existing servers
/// and replaces them with verified STABLE releases to prevent crafting (`container_click`) crashes.
pub async fn heal_unstable_via_snapshots(
    http: &HttpClient,
    server_dir: &Path,
    cache_dir: &Path,
    engine: ServerEngine,
    mc_version: &str,
) -> DomainResult<Vec<String>> {
    let addon_dir = server_dir.join(engine.addon_folder());
    if !addon_dir.exists() {
        return Ok(Vec::new());
    }
    tokio::fs::create_dir_all(cache_dir).await?;

    let via_targets = [
        ("viaversion", "viaversion"),
        ("viabackwards", "viabackwards"),
        ("viarewind", "viarewind"),
    ];
    let mut healed = Vec::new();

    for (prefix, slug) in via_targets {
        let mut snapshot_files = Vec::new();
        if let Ok(entries) = std::fs::read_dir(&addon_dir) {
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                let lower = name.to_ascii_lowercase();
                if lower.starts_with(prefix)
                    && lower.contains("snapshot")
                    && lower.ends_with(".jar")
                {
                    snapshot_files.push((entry.path(), name));
                }
            }
        }

        if snapshot_files.is_empty() {
            continue;
        }

        if let Ok((ver, file)) =
            resolve_modrinth_latest_version(http, slug, engine, mc_version).await
        {
            // Only replace when we actually resolved a non-snapshot stable release
            if !file.filename.to_ascii_lowercase().contains("snapshot")
                && ver.version_type.as_deref() == Some("release")
            {
                let cached = cache_dir.join(&file.filename);
                let dest = addon_dir.join(&file.filename);
                let download_ok = if cached.exists()
                    && std::fs::metadata(&cached).is_ok_and(|m| m.len() > 0)
                {
                    true
                } else {
                    http.download_file(&file.url, &cached, None, |_, _| {})
                        .await
                        .is_ok()
                };
                if download_ok && tokio::fs::copy(&cached, &dest).await.is_ok() {
                    for (old_path, old_name) in snapshot_files {
                        if old_name != file.filename {
                            let _ = tokio::fs::remove_file(&old_path).await;
                        }
                    }
                    healed.push(file.filename);
                }
            }
        }
    }

    Ok(healed)
}

/// Checks if LuckPerms is already present in the server's plugin/mod directory.
pub fn has_luckperms_installed(server_dir: &Path, engine: ServerEngine) -> bool {
    let addon_dir = server_dir.join(engine.addon_folder());
    std::fs::read_dir(addon_dir)
        .ok()
        .map(|entries| {
            entries.flatten().any(|e| {
                let lower = e.file_name().to_string_lossy().to_ascii_lowercase();
                lower.starts_with("luckperms") && lower.ends_with(".jar")
            })
        })
        .unwrap_or(false)
}

/// One-click curated performance/map/role plugin installer (Chunky, Distant Horizons, BlueMap, Squaremap, LuckPerms).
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
