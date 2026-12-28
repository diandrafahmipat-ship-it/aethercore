use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_yaml::{Mapping, Value};

use crate::domain::error::{DomainError, DomainResult};
use crate::domain::server::{CrossPlayConfig, PerformanceConfig, ServerEngine, ServerInstance};

/// Writes `eula.txt` into the server directory.
pub fn write_eula(server_dir: &Path, accepted: bool) -> DomainResult<()> {
    let content = format!(
        "# Managed by AetherCore\n# By changing the setting below to TRUE you are indicating your agreement to Mojang's EULA.\neula={}\n",
        if accepted { "true" } else { "false" }
    );
    std::fs::write(server_dir.join("eula.txt"), content)?;
    Ok(())
}

/// Parses a Java `.properties` file into an ordered map, preserving key/value pairs cleanly.
pub fn parse_properties(content: &str) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with('!') {
            continue;
        }
        if let Some((k, v)) = trimmed.split_once('=') {
            map.insert(k.trim().to_string(), v.trim().to_string());
        }
    }
    map
}

/// Updates `server.properties` in place while preserving existing comments and unknown keys.
pub fn patch_properties_content(existing: &str, updates: &BTreeMap<String, String>) -> String {
    let mut seen = std::collections::HashSet::new();
    let mut out_lines = Vec::new();

    for line in existing.lines() {
        let trimmed = line.trim();
        if !trimmed.is_empty() && !trimmed.starts_with('#') && !trimmed.starts_with('!') {
            if let Some((k, _)) = trimmed.split_once('=') {
                let key = k.trim();
                if let Some(new_val) = updates.get(key) {
                    out_lines.push(format!("{key}={new_val}"));
                    seen.insert(key.to_string());
                    continue;
                }
            }
        }
        out_lines.push(line.to_string());
    }

    for (k, v) in updates {
        if !seen.contains(k) {
            out_lines.push(format!("{k}={v}"));
        }
    }

    let mut result = out_lines.join("\n");
    if !result.ends_with('\n') {
        result.push('\n');
    }
    result
}

/// Synchronizes `server.properties` from a `ServerInstance` configuration.
pub fn sync_server_properties(server: &ServerInstance) -> DomainResult<()> {
    let props_path = Path::new(&server.server_dir).join("server.properties");
    let existing = if props_path.exists() {
        std::fs::read_to_string(&props_path)?
    } else {
        "# Minecraft server properties — Managed by AetherCore\n".to_string()
    };

    let mut updates = BTreeMap::new();
    updates.insert("server-port".into(), server.network.java_port.to_string());
    updates.insert("query.port".into(), server.network.java_port.to_string());
    updates.insert("level-name".into(), server.active_world.clone());
    updates.insert("motd".into(), server.motd.clone());
    updates.insert("max-players".into(), server.max_players.to_string());
    updates.insert("difficulty".into(), server.difficulty.clone());
    updates.insert("gamemode".into(), server.gamemode.clone());
    updates.insert(
        "white-list".into(),
        server.whitelist_enabled.to_string(),
    );
    updates.insert(
        "view-distance".into(),
        server.performance.view_distance.clamp(4, 32).to_string(),
    );
    updates.insert(
        "simulation-distance".into(),
        server
            .performance
            .simulation_distance
            .clamp(3, 32)
            .min(server.performance.view_distance.clamp(4, 32))
            .to_string(),
    );
    updates.insert(
        "online-mode".into(),
        server.crossplay.online_mode.to_string(),
    );
    updates.insert(
        "enforce-secure-profile".into(),
        server.crossplay.enforce_secure_profile.to_string(),
    );
    updates.insert(
        "network-compression-threshold".into(),
        server.crossplay.network_compression_threshold.to_string(),
    );
    updates.insert("prevent-proxy-connections".into(), "false".into());
    updates.insert("enable-status".into(), "true".into());
    updates.insert("sync-chunk-writes".into(), "false".into());
    updates.insert("use-native-transport".into(), "true".into());
    updates.insert("entity-broadcast-range-percentage".into(), "75".into());

    let patched = patch_properties_content(&existing, &updates);
    std::fs::write(&props_path, patched)?;
    Ok(())
}

/// Returns the platform-appropriate Geyser config.yml path inside `server_dir`.
pub fn geyser_config_path(server_dir: &Path, engine: ServerEngine) -> PathBuf {
    if engine.supports_mods() {
        server_dir
            .join("config")
            .join("Geyser-Fabric")
            .join("config.yml")
    } else {
        server_dir
            .join("plugins")
            .join("Geyser-Spigot")
            .join("config.yml")
    }
}

/// Returns the platform-appropriate Floodgate config.yml path inside `server_dir`.
pub fn floodgate_config_path(server_dir: &Path, engine: ServerEngine) -> PathBuf {
    if engine.supports_mods() {
        server_dir
            .join("config")
            .join("floodgate")
            .join("config.yml")
    } else {
        server_dir
            .join("plugins")
            .join("floodgate")
            .join("config.yml")
    }
}

fn ensure_yaml_mapping(val: &mut Value) -> &mut Mapping {
    if !val.is_mapping() {
        *val = Value::Mapping(Mapping::new());
    }
    match val {
        Value::Mapping(m) => m,
        _ => unreachable!(),
    }
}

fn get_or_insert_mapping<'a>(map: &'a mut Mapping, key: &str) -> &'a mut Mapping {
    let k = Value::String(key.to_string());
    if !map.contains_key(&k) || !map.get(&k).is_some_and(Value::is_mapping) {
        map.insert(k.clone(), Value::Mapping(Mapping::new()));
    }
    match map.get_mut(&k) {
        Some(Value::Mapping(m)) => m,
        _ => unreachable!(),
    }
}

/// Patches GeyserMC YAML content using Geyser v2.13 (`config-version: 12`) native schema:
/// - `bedrock.transport: both` so BOTH classic RakNet UDP and NetherNet WebRTC work on non-colliding ports.
/// - `java.auth-type`: `offline` for non-Xbox/cracked Bedrock + Xbox Bedrock, or `floodgate` for Xbox-only.
pub fn patch_geyser_yaml(
    existing_yaml: &str,
    crossplay: &CrossPlayConfig,
    java_port: u16,
    is_plugin_platform: bool,
) -> DomainResult<String> {
    patch_geyser_yaml_with_advertise(existing_yaml, crossplay, java_port, is_plugin_platform, &[])
}

/// Patches GeyserMC YAML content with explicit `bedrock.signaling.advertise-addresses` support:
/// - When `advertise_addresses` is non-empty (e.g. non-CGNAT UPnP Public IPv4, Playit Free UDP Booster,
///   or Custom UDP Relay), writes `bedrock.signaling.advertise-addresses` and sets `stun-discovery: false`
///   per Geyser/Warden official spec so Bedrock Cellular 4G/5G Symmetric NAT clients connect directly
///   to the reachable UDP endpoint without `Door (InitialConnection-83)` failures.
/// - When `advertise_addresses` is empty, removes any stale `advertise-addresses` key and enables
///   `stun-discovery: true` + `advanced.nxs.assisted-joins: true` for automatic STUN P2P discovery.
pub fn patch_geyser_yaml_with_advertise(
    existing_yaml: &str,
    crossplay: &CrossPlayConfig,
    java_port: u16,
    is_plugin_platform: bool,
    advertise_addresses: &[String],
) -> DomainResult<String> {
    let mut root: Value = if existing_yaml.trim().is_empty() {
        Value::Mapping(Mapping::new())
    } else {
        serde_yaml::from_str(existing_yaml)
            .map_err(|e| DomainError::Config(format!("Invalid Geyser config.yml: {e}")))?
    };

    let root_map = ensure_yaml_mapping(&mut root);

    // Clean obsolete Geyser v4 root keys to avoid migration warnings or duplicate sections
    for legacy_key in [
        "remote",
        "allow-third-party-capes",
        "passthrough-motd",
        "passthrough-player-counts",
        "forward-player-ping",
        "above-bedrock-nether-building",
    ] {
        root_map.remove(Value::String(legacy_key.into()));
    }

    // Dedicated UDP port for NetherNet WebRTC so classic RakNet owns `bedrock.port` cleanly
    let webrtc_port = if crossplay.bedrock_port <= 65435 {
        crossplay.bedrock_port + 100
    } else {
        crossplay.bedrock_port.saturating_sub(100)
    };

    let clean_advertise: Vec<String> = advertise_addresses
        .iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();

    // bedrock section
    {
        let bedrock = get_or_insert_mapping(root_map, "bedrock");
        bedrock.remove(Value::String("motd1".into()));
        bedrock.remove(Value::String("motd2".into()));
        bedrock.insert(Value::String("address".into()), Value::String("0.0.0.0".into()));
        bedrock.insert(
            Value::String("port".into()),
            Value::Number(serde_yaml::Number::from(crossplay.bedrock_port)),
        );
        bedrock.insert(
            Value::String("webrtc-port".into()),
            Value::Number(serde_yaml::Number::from(webrtc_port)),
        );
        bedrock.insert(
            Value::String("transport".into()),
            Value::String("both".into()),
        );
        bedrock.insert(Value::String("clone-remote-port".into()), Value::Bool(false));

        // Hybrid signaling runs BOTH built-in LAN/Direct signaling (:19132) AND anonymous
        // Warden NXS external HTTPS signaling (*.wdn.gg:443).
        let signaling = get_or_insert_mapping(bedrock, "signaling");
        signaling.insert(Value::String("mode".into()), Value::String("hybrid".into()));
        if clean_advertise.is_empty() {
            signaling.remove(Value::String("advertise-addresses".into()));
            signaling.insert(Value::String("stun-discovery".into()), Value::Bool(true));
        } else {
            signaling.insert(
                Value::String("advertise-addresses".into()),
                Value::Sequence(clean_advertise.into_iter().map(Value::String).collect()),
            );
            signaling.insert(Value::String("stun-discovery".into()), Value::Bool(false));
        }

        let nxs = get_or_insert_mapping(signaling, "nxs");
        if !nxs.contains_key(Value::String("token".into())) {
            nxs.insert(Value::String("token".into()), Value::String(String::new()));
        }
        if !nxs.contains_key(Value::String("endpoint".into())) {
            nxs.insert(
                Value::String("endpoint".into()),
                Value::String("https://agent.warden.cloud".into()),
            );
        }
    }

    // java section (renamed from `remote` in Geyser config-version 5+)
    {
        let java = get_or_insert_mapping(root_map, "java");
        let _use_auto = is_plugin_platform && crossplay.geyser_remote_mode == "auto";
        java.insert(
            Value::String("address".into()),
            Value::String("127.0.0.1".into()),
        );
        java.insert(
            Value::String("port".into()),
            Value::Number(serde_yaml::Number::from(java_port)),
        );

        // Critical: when `allow_cracked_bedrock` is enabled (default), use `offline` auth-type
        // so Mobile/PC Bedrock players WITHOUT an Xbox/Microsoft account (and Xbox players too)
        // can join seamlessly alongside TLauncher/cracked Java & Rust clients.
        let auth_type = if crossplay.allow_cracked_bedrock && !crossplay.online_mode {
            "offline"
        } else if crossplay.install_floodgate {
            "floodgate"
        } else if crossplay.online_mode {
            "online"
        } else {
            "offline"
        };
        java.insert(
            Value::String("auth-type".into()),
            Value::String(auth_type.into()),
        );
    }

    // motd section
    {
        let motd = get_or_insert_mapping(root_map, "motd");
        motd.insert(
            Value::String("primary-motd".into()),
            Value::String("AetherCore Universal Server".into()),
        );
        motd.insert(
            Value::String("secondary-motd".into()),
            Value::String("Cross-Play Java + Bedrock + Custom Clients".into()),
        );
        motd.insert(Value::String("passthrough-motd".into()), Value::Bool(true));
        motd.insert(
            Value::String("passthrough-player-counts".into()),
            Value::Bool(true),
        );
        motd.insert(
            Value::String("integrated-ping-passthrough".into()),
            Value::Bool(true),
        );
    }

    // gameplay section
    {
        let gameplay = get_or_insert_mapping(root_map, "gameplay");
        // Official Geyser docs explicitly warn `forward-player-ping: true` causes Bedrock players
        // to time out more easily over WAN/mobile links — keep `false` for rock-solid sessions!
        gameplay.insert(
            Value::String("forward-player-ping".into()),
            Value::Bool(false),
        );
        gameplay.insert(
            Value::String("above-bedrock-nether-building".into()),
            Value::Bool(true),
        );
        gameplay.insert(
            Value::String("max-visible-custom-skulls".into()),
            Value::Number(serde_yaml::Number::from(32)),
        );
    }

    // advanced low-latency & bandwidth-efficient tuning for Bedrock WAN / PPPoE / WebRTC
    {
        let advanced = get_or_insert_mapping(root_map, "advanced");
        // Cache player skins to disk for 7 days so Geyser doesn't hammer home uplink downloading skins
        advanced.insert(
            Value::String("cache-images".into()),
            Value::Number(serde_yaml::Number::from(7)),
        );

        // Zero-copy in-memory LocalChannel between Geyser & Paper (eliminates loopback TCP overhead
        // and redundant internal compression when running as a Spigot/Paper plugin)
        if is_plugin_platform {
            let adv_java = get_or_insert_mapping(advanced, "java");
            adv_java.insert(
                Value::String("use-direct-connection".into()),
                Value::Bool(true),
            );
            adv_java.insert(
                Value::String("disable-compression".into()),
                Value::Bool(true),
            );
        }

        let adv_bedrock = get_or_insert_mapping(advanced, "bedrock");
        // Compression level 6 (Geyser official default) slashes Bedrock chunk UDP bandwidth by ~40%
        // compared to level 2, preventing home Wi-Fi/4G upload saturation and WebRTC retransmits.
        adv_bedrock.insert(
            Value::String("compression-level".into()),
            Value::Number(serde_yaml::Number::from(6)),
        );
        // 1350-byte MTU avoids UDP packet fragmentation drops over PPPoE (1492) & CGNAT links
        adv_bedrock.insert(
            Value::String("mtu".into()),
            Value::Number(serde_yaml::Number::from(1350)),
        );
        // Allow non-Xbox / cracked Bedrock clients over NetherNet when cracked Bedrock is enabled
        let validate_login = !(crossplay.allow_cracked_bedrock && !crossplay.online_mode);
        adv_bedrock.insert(
            Value::String("validate-bedrock-login".into()),
            Value::Bool(validate_login),
        );

        let adv_nxs = get_or_insert_mapping(advanced, "nxs");
        adv_nxs.insert(Value::String("assisted-joins".into()), Value::Bool(true));
        adv_nxs.insert(Value::String("connection-checks".into()), Value::Bool(true));
        // Keep `deregister-on-shutdown: false` so the server's `*.wdn.gg` Bedrock hostname stays
        // persistent across restarts (per GeyserConfig.java official recommendation).
        adv_nxs.insert(
            Value::String("deregister-on-shutdown".into()),
            Value::Bool(false),
        );
    }

    root_map.insert(
        Value::String("floodgate-key-file".into()),
        Value::String("key.pem".into()),
    );
    root_map.insert(
        Value::String("config-version".into()),
        Value::Number(serde_yaml::Number::from(12)),
    );

    serde_yaml::to_string(&root)
        .map_err(|e| DomainError::Config(format!("Serialize Geyser config.yml failed: {e}")))
}

/// Patches Floodgate `config.yml` with the user-configured Bedrock username prefix.
pub fn patch_floodgate_yaml(
    existing_yaml: &str,
    crossplay: &CrossPlayConfig,
) -> DomainResult<String> {
    let mut root: Value = if existing_yaml.trim().is_empty() {
        Value::Mapping(Mapping::new())
    } else {
        serde_yaml::from_str(existing_yaml)
            .map_err(|e| DomainError::Config(format!("Invalid Floodgate config.yml: {e}")))?
    };

    let root_map = ensure_yaml_mapping(&mut root);
    root_map.insert(
        Value::String("key-file-name".into()),
        Value::String("key.pem".into()),
    );
    root_map.insert(
        Value::String("username-prefix".into()),
        Value::String(crossplay.floodgate_prefix.clone()),
    );
    root_map.insert(
        Value::String("replace-spaces".into()),
        Value::Bool(true),
    );
    root_map.insert(
        Value::String("default-locale".into()),
        Value::String("en_US".into()),
    );
    root_map.insert(
        Value::String("config-version".into()),
        Value::Number(serde_yaml::Number::from(2)),
    );

    serde_yaml::to_string(&root)
        .map_err(|e| DomainError::Config(format!("Serialize Floodgate config.yml failed: {e}")))
}

/// Returns the platform-appropriate ViaVersion config.yml path inside `server_dir`.
pub fn viaversion_config_path(server_dir: &Path, engine: ServerEngine) -> PathBuf {
    if engine.supports_mods() {
        server_dir.join("config").join("viaversion").join("config.yml")
    } else {
        server_dir.join("plugins").join("ViaVersion").join("config.yml")
    }
}

/// Returns the platform-appropriate ViaBackwards config.yml path inside `server_dir`.
pub fn viabackwards_config_path(server_dir: &Path, engine: ServerEngine) -> PathBuf {
    if engine.supports_mods() {
        server_dir
            .join("config")
            .join("viabackwards")
            .join("config.yml")
    } else {
        server_dir
            .join("plugins")
            .join("ViaBackwards")
            .join("config.yml")
    }
}

/// Patches `ViaVersion/config.yml` for rock-solid crafting (`container_click`) stability
/// across Java 1.8–26.4+, Bedrock (Geyser), TLauncher, and third-party Rust clients:
/// - `handle-invalid-item-count: true` prevents decode/validation kicks on non-standard item counts.
/// - `ignore-1_20_5-1_21_4-click-items: true` prevents 1.20.5–1.21.4 item component mismatches on 1.21.5+/26.x servers by forcing clean server inventory resyncs.
/// - Disables ViaVersion packet-limiter so fast drag-crafting / shift-click / recipe book fills never disconnect players.
pub fn patch_viaversion_yaml(existing_yaml: &str) -> DomainResult<String> {
    let mut root: Value = if existing_yaml.trim().is_empty() {
        Value::Mapping(Mapping::new())
    } else {
        serde_yaml::from_str(existing_yaml)
            .map_err(|e| DomainError::Config(format!("Invalid ViaVersion config.yml: {e}")))?
    };

    let root_map = ensure_yaml_mapping(&mut root);
    root_map.insert(
        Value::String("handle-invalid-item-count".into()),
        Value::Bool(true),
    );
    root_map.insert(
        Value::String("ignore-1_20_5-1_21_4-click-items".into()),
        Value::Bool(true),
    );
    root_map.insert(
        Value::String("block-versions".into()),
        Value::Sequence(Vec::new()),
    );
    {
        let limiter = get_or_insert_mapping(root_map, "packet-limiter");
        limiter.insert(
            Value::String("max-per-second".into()),
            Value::Number(serde_yaml::Number::from(-1)),
        );
        limiter.insert(
            Value::String("sustained-max-per-second".into()),
            Value::Number(serde_yaml::Number::from(-1)),
        );
    }

    serde_yaml::to_string(&root)
        .map_err(|e| DomainError::Config(format!("Serialize ViaVersion config.yml failed: {e}")))
}

/// Patches `ViaBackwards/config.yml` so older clients synchronize inventory/crafting clicks cleanly.
pub fn patch_viabackwards_yaml(existing_yaml: &str) -> DomainResult<String> {
    let mut root: Value = if existing_yaml.trim().is_empty() {
        Value::Mapping(Mapping::new())
    } else {
        serde_yaml::from_str(existing_yaml)
            .map_err(|e| DomainError::Config(format!("Invalid ViaBackwards config.yml: {e}")))?
    };

    let root_map = ensure_yaml_mapping(&mut root);
    root_map.insert(
        Value::String("handle-pings-as-inv-acknowledgements".into()),
        Value::Bool(true),
    );
    root_map.insert(
        Value::String("fix-formatted-text-display-limit".into()),
        Value::Bool(true),
    );

    serde_yaml::to_string(&root)
        .map_err(|e| DomainError::Config(format!("Serialize ViaBackwards config.yml failed: {e}")))
}

/// Tunes `config/paper-global.yml` chunk-system thread counts and residential-bandwidth
/// chunk streaming (`player-max-chunk-send-rate: 25.0`, `compression-level: 6`, bounded
/// chunk generation) so home Wi-Fi/ISP upload links never hit bufferbloat spikes while
/// keeping distant-coordinate rendering smooth for both Java and Bedrock players.
pub fn patch_paper_global_yaml(
    existing_yaml: &str,
    perf: &PerformanceConfig,
    cpu_cores: usize,
) -> DomainResult<String> {
    let mut root: Value = if existing_yaml.trim().is_empty() {
        Value::Mapping(Mapping::new())
    } else {
        serde_yaml::from_str(existing_yaml)
            .map_err(|e| DomainError::Config(format!("Invalid paper-global.yml: {e}")))?
    };

    let root_map = ensure_yaml_mapping(&mut root);
    {
        // Leave headroom for Netty I/O threads, main tick thread, and host Minecraft client
        // on laptops (avoid saturating every logical core with chunk workers).
        let chunk_sys = get_or_insert_mapping(root_map, "chunk-system");
        let worker_threads = perf
            .async_chunk_threads
            .map(usize::from)
            .unwrap_or_else(|| (cpu_cores / 3).clamp(2, 4));
        let io_threads = (worker_threads / 2).clamp(1, 2);

        chunk_sys.insert(
            Value::String("io-threads".into()),
            Value::Number(serde_yaml::Number::from(io_threads)),
        );
        chunk_sys.insert(
            Value::String("worker-threads".into()),
            Value::Number(serde_yaml::Number::from(worker_threads)),
        );
    }

    {
        // Paced chunk streaming prevents login/teleport upload bursts from saturating home
        // Wi-Fi / residential ISP uplinks (25 chunks/sec ~= 6-8 Mbps max burst vs 25+ Mbps at 60).
        let chunk_load = get_or_insert_mapping(root_map, "chunk-loading-basic");
        chunk_load.remove(Value::String("player-max-concurrent-chunk-generates".into()));
        chunk_load.insert(
            Value::String("player-max-chunk-send-rate".into()),
            Value::Number(serde_yaml::Number::from(25.0)),
        );
        chunk_load.insert(
            Value::String("player-max-chunk-load-rate".into()),
            Value::Number(serde_yaml::Number::from(60.0)),
        );
        chunk_load.insert(
            Value::String("player-max-chunk-generate-rate".into()),
            Value::Number(serde_yaml::Number::from(12.0)),
        );
    }

    {
        // Official Paper `chunk-loading-advanced` keys prevent concurrent chunk generation from
        // starving Netty packet I/O on laptops.
        let chunk_adv = get_or_insert_mapping(root_map, "chunk-loading-advanced");
        chunk_adv.insert(
            Value::String("auto-config-send-distance".into()),
            Value::Bool(true),
        );
        chunk_adv.insert(
            Value::String("player-max-concurrent-chunk-loads".into()),
            Value::Number(serde_yaml::Number::from(2)),
        );
        chunk_adv.insert(
            Value::String("player-max-concurrent-chunk-generates".into()),
            Value::Number(serde_yaml::Number::from(1)),
        );
    }

    {
        // Paper native `libdeflate` level 6 shrinks WAN/Bedrock chunk packets dramatically at minimal CPU.
        let misc = get_or_insert_mapping(root_map, "misc");
        misc.insert(
            Value::String("compression-level".into()),
            Value::Number(serde_yaml::Number::from(6)),
        );
    }

    {
        let pkt_lim = get_or_insert_mapping(root_map, "packet-limiter");
        let all_pkts = get_or_insert_mapping(pkt_lim, "all-packets");
        all_pkts.insert(Value::String("action".into()), Value::String("KICK".into()));
        all_pkts.insert(
            Value::String("interval".into()),
            Value::Number(serde_yaml::Number::from(7.0)),
        );
        all_pkts.insert(
            Value::String("max-packet-rate".into()),
            Value::Number(serde_yaml::Number::from(1500.0)),
        );
    }

    serde_yaml::to_string(&root)
        .map_err(|e| DomainError::Config(format!("Serialize paper-global.yml failed: {e}")))
}

/// Tunes `config/paper-world-defaults.yml` chunk loading & anti-lag defaults.
pub fn patch_paper_world_defaults_yaml(existing_yaml: &str) -> DomainResult<String> {
    let mut root: Value = if existing_yaml.trim().is_empty() {
        Value::Mapping(Mapping::new())
    } else {
        serde_yaml::from_str(existing_yaml)
            .map_err(|e| DomainError::Config(format!("Invalid paper-world-defaults.yml: {e}")))?
    };

    let root_map = ensure_yaml_mapping(&mut root);
    {
        let chunks = get_or_insert_mapping(root_map, "chunks");
        chunks.insert(
            Value::String("prevent-moving-into-unloaded-chunks".into()),
            Value::Bool(true),
        );
        chunks.insert(
            Value::String("delay-chunk-unloads-by".into()),
            Value::String("10s".into()),
        );
        chunks.insert(
            Value::String("max-auto-save-chunks-per-tick".into()),
            Value::Number(serde_yaml::Number::from(6)),
        );
    }
    {
        let entities = get_or_insert_mapping(root_map, "entities");
        let spawning = get_or_insert_mapping(entities, "spawning");
        let alt_item = get_or_insert_mapping(spawning, "alt-item-despawn-rate");
        alt_item.insert(Value::String("enabled".into()), Value::Bool(true));
    }

    serde_yaml::to_string(&root).map_err(|e| {
        DomainError::Config(format!("Serialize paper-world-defaults.yml failed: {e}"))
    })
}

/// Patches and writes only Geyser's `config.yml` with the provided `advertise-addresses` list.
/// Useful for hot-reloading Geyser (`geyser reload`) once a Bedrock UDP relay endpoint becomes active.
pub fn sync_geyser_config_with_advertise(
    server: &ServerInstance,
    advertise_addresses: &[String],
) -> DomainResult<()> {
    if !(server.crossplay.enabled && server.crossplay.install_geyser) {
        return Ok(());
    }
    let dir = Path::new(&server.server_dir);
    let geyser_path = geyser_config_path(dir, server.engine);
    if let Some(p) = geyser_path.parent() {
        std::fs::create_dir_all(p)?;
    }
    let existing = if geyser_path.exists() {
        std::fs::read_to_string(&geyser_path)?
    } else {
        String::new()
    };
    let patched = patch_geyser_yaml_with_advertise(
        &existing,
        &server.crossplay,
        server.network.java_port,
        server.engine.supports_plugins(),
        advertise_addresses,
    )?;
    std::fs::write(&geyser_path, patched)?;
    Ok(())
}

/// Writes/synchronizes all managed config files (`server.properties`, Geyser, Floodgate, ViaVersion, ViaBackwards, Paper).
pub fn sync_all_server_configs(server: &ServerInstance, cpu_cores: usize) -> DomainResult<()> {
    let explicit_advertise = server
        .network
        .bedrock_relay_endpoint
        .as_deref()
        .map(str::trim)
        .filter(|s| {
            !s.is_empty()
                && server.network.bedrock_relay_mode
                    != crate::domain::server::BedrockRelayMode::AutoP2p
        })
        .map(|s| vec![s.to_string()])
        .unwrap_or_default();
    sync_all_server_configs_with_advertise(server, cpu_cores, &explicit_advertise)
}

/// Writes/synchronizes all managed config files while injecting the given Geyser `advertise-addresses`.
pub fn sync_all_server_configs_with_advertise(
    server: &ServerInstance,
    cpu_cores: usize,
    advertise_addresses: &[String],
) -> DomainResult<()> {
    let dir = Path::new(&server.server_dir);
    sync_server_properties(server)?;

    sync_geyser_config_with_advertise(server, advertise_addresses)?;

    if server.crossplay.enabled && server.crossplay.install_floodgate {
        let fg_path = floodgate_config_path(dir, server.engine);
        if let Some(p) = fg_path.parent() {
            std::fs::create_dir_all(p)?;
        }
        let existing = if fg_path.exists() {
            std::fs::read_to_string(&fg_path)?
        } else {
            String::new()
        };
        let patched = patch_floodgate_yaml(&existing, &server.crossplay)?;
        std::fs::write(&fg_path, patched)?;
    }

    if server.crossplay.enabled && server.crossplay.install_viaversion {
        let vv_path = viaversion_config_path(dir, server.engine);
        if let Some(p) = vv_path.parent() {
            std::fs::create_dir_all(p)?;
        }
        let existing_vv = if vv_path.exists() {
            std::fs::read_to_string(&vv_path).unwrap_or_default()
        } else {
            String::new()
        };
        let patched_vv = patch_viaversion_yaml(&existing_vv)?;
        std::fs::write(&vv_path, patched_vv)?;

        let vb_path = viabackwards_config_path(dir, server.engine);
        if let Some(p) = vb_path.parent() {
            std::fs::create_dir_all(p)?;
        }
        let existing_vb = if vb_path.exists() {
            std::fs::read_to_string(&vb_path).unwrap_or_default()
        } else {
            String::new()
        };
        let patched_vb = patch_viabackwards_yaml(&existing_vb)?;
        std::fs::write(&vb_path, patched_vb)?;
    }

    if matches!(
        server.engine,
        ServerEngine::Paper | ServerEngine::Purpur | ServerEngine::Folia
    ) {
        let cfg_dir = dir.join("config");
        std::fs::create_dir_all(&cfg_dir)?;

        let global_path = cfg_dir.join("paper-global.yml");
        let existing_global = if global_path.exists() {
            std::fs::read_to_string(&global_path)?
        } else {
            String::new()
        };
        let patched_global =
            patch_paper_global_yaml(&existing_global, &server.performance, cpu_cores)?;
        std::fs::write(&global_path, patched_global)?;

        let world_path = cfg_dir.join("paper-world-defaults.yml");
        let existing_world = if world_path.exists() {
            std::fs::read_to_string(&world_path)?
        } else {
            String::new()
        };
        let patched_world = patch_paper_world_defaults_yaml(&existing_world)?;
        std::fs::write(&world_path, patched_world)?;
    }

    Ok(())
}
