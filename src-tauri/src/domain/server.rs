use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ServerEngine {
    Paper,
    Purpur,
    Folia,
    Spigot,
    Craftbukkit,
    Fabric,
    Forge,
    Neoforge,
    Vanilla,
}

impl ServerEngine {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Paper => "paper",
            Self::Purpur => "purpur",
            Self::Folia => "folia",
            Self::Spigot => "spigot",
            Self::Craftbukkit => "craftbukkit",
            Self::Fabric => "fabric",
            Self::Forge => "forge",
            Self::Neoforge => "neoforge",
            Self::Vanilla => "vanilla",
        }
    }

    pub fn supports_plugins(&self) -> bool {
        matches!(
            self,
            Self::Paper | Self::Purpur | Self::Folia | Self::Spigot | Self::Craftbukkit
        )
    }

    pub fn supports_mods(&self) -> bool {
        matches!(self, Self::Fabric | Self::Forge | Self::Neoforge)
    }

    pub fn addon_folder(&self) -> &'static str {
        if self.supports_mods() {
            "mods"
        } else {
            "plugins"
        }
    }

    pub fn modrinth_loader(&self) -> &'static str {
        match self {
            Self::Paper => "paper",
            Self::Purpur => "purpur",
            Self::Folia => "folia",
            Self::Spigot | Self::Craftbukkit => "spigot",
            Self::Fabric => "fabric",
            Self::Forge => "forge",
            Self::Neoforge => "neoforge",
            Self::Vanilla => "datapack",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ServerStatus {
    Offline,
    Starting,
    Online,
    Stopping,
    Restarting,
    Crashed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum JvmPreset {
    LowLatencyZgc,
    BalancedAikars,
    LowRamLaptop,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum NetworkMode {
    AetherDirect,
    DirectUpnp,
    CustomRelay,
    PlayitTunnel,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CrossPlayConfig {
    pub enabled: bool,
    pub install_geyser: bool,
    pub install_floodgate: bool,
    pub install_viaversion: bool,
    pub install_skins_restorer: bool,
    pub install_chunky: bool,
    pub install_distant_horizons: bool,
    #[serde(default)]
    pub install_authme: bool,
    pub bedrock_port: u16,
    pub floodgate_prefix: String,
    pub geyser_remote_mode: String, // "auto" | "local-port"
    pub rust_client_compat: bool,
    pub online_mode: bool,
    #[serde(default = "default_true")]
    pub allow_cracked_bedrock: bool,
    pub enforce_secure_profile: bool,
    pub network_compression_threshold: i32,
}

impl Default for CrossPlayConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            install_geyser: true,
            install_floodgate: true,
            install_viaversion: true,
            install_skins_restorer: true,
            install_chunky: true,
            install_distant_horizons: false,
            install_authme: false,
            bedrock_port: 19132,
            floodgate_prefix: ".".to_string(),
            geyser_remote_mode: "auto".to_string(),
            rust_client_compat: true,
            online_mode: false,
            allow_cracked_bedrock: true,
            enforce_secure_profile: false,
            network_compression_threshold: 128,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PerformanceConfig {
    pub min_ram_mb: u32,
    pub max_ram_mb: u32,
    pub jvm_preset: JvmPreset,
    pub view_distance: u8,
    pub simulation_distance: u8,
    pub async_chunk_threads: Option<u8>,
    pub custom_jvm_args: Vec<String>,
}

impl Default for PerformanceConfig {
    fn default() -> Self {
        Self {
            min_ram_mb: 2048,
            max_ram_mb: 4096,
            jvm_preset: JvmPreset::LowLatencyZgc,
            view_distance: 10,
            simulation_distance: 6,
            async_chunk_threads: None,
            custom_jvm_args: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum BedrockRelayMode {
    /// 100% zero-website: Pre-flight UPnP/NAT-PMP + auto advertise-addresses (non-CGNAT)
    /// + Global IPv6 + Warden NXS STUN assisted-joins.
    #[default]
    AutoP2p,
    /// Hybrid CGNAT Booster: Java stays on 58ms zero-website AetherNet QUIC, while Bedrock
    /// WebRTC UDP (`webrtc-port`) routes through a free Playit UDP tunnel advertised to Warden NXS.
    PlayitUdpHybrid,
    /// Custom UDP forwarder / VPS / manual port-forward (`ip:port`) advertised to Warden NXS.
    CustomUdp,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NetworkConfig {
    pub mode: NetworkMode,
    pub java_port: u16,
    pub bedrock_port: u16,
    pub playit_java_address: Option<String>,
    pub playit_bedrock_address: Option<String>,
    pub playit_bedrock_port: Option<u16>,
    pub custom_relay_host: Option<String>,
    pub custom_relay_java_port: Option<u16>,
    pub custom_relay_bedrock_port: Option<u16>,
    pub upnp_enabled: bool,
    #[serde(default)]
    pub bedrock_relay_mode: BedrockRelayMode,
    #[serde(default)]
    pub bedrock_relay_endpoint: Option<String>,
}

impl Default for NetworkConfig {
    fn default() -> Self {
        Self {
            mode: NetworkMode::AetherDirect,
            java_port: 25565,
            bedrock_port: 19132,
            playit_java_address: None,
            playit_bedrock_address: None,
            playit_bedrock_port: None,
            custom_relay_host: None,
            custom_relay_java_port: None,
            custom_relay_bedrock_port: None,
            upnp_enabled: true,
            bedrock_relay_mode: BedrockRelayMode::AutoP2p,
            bedrock_relay_endpoint: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeReliabilityConfig {
    pub watchdog_enabled: bool,
    pub watchdog_max_restarts: u32,
    pub scheduled_restart_enabled: bool,
    pub scheduled_restart_time: String, // HH:MM in 24h local time, e.g., "04:00"
    pub anti_sleep_enabled: bool,
    pub thermal_warn_celsius: f32,
    pub auto_backup_enabled: bool,
    pub auto_backup_interval_mins: u32,
    pub backup_retention_count: u32,
    pub backup_retention_max_gb: f64,
    pub backup_format: crate::domain::backup::BackupFormat,
    pub backup_cloud_sync: bool,
}

impl Default for RuntimeReliabilityConfig {
    fn default() -> Self {
        Self {
            watchdog_enabled: true,
            watchdog_max_restarts: 5,
            scheduled_restart_enabled: false,
            scheduled_restart_time: "04:00".to_string(),
            anti_sleep_enabled: true,
            thermal_warn_celsius: 85.0,
            auto_backup_enabled: true,
            auto_backup_interval_mins: 60,
            backup_retention_count: 10,
            backup_retention_max_gb: 20.0,
            backup_format: crate::domain::backup::BackupFormat::TarZst,
            backup_cloud_sync: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerInstance {
    pub id: String,
    pub name: String,
    pub slug: String,
    pub engine: ServerEngine,
    pub minecraft_version: String,
    pub engine_build: Option<String>,
    pub server_dir: String,
    pub jar_filename: String,
    pub active_world: String,
    pub java_path: Option<String>,
    pub motd: String,
    pub max_players: u32,
    pub difficulty: String,
    pub gamemode: String,
    pub whitelist_enabled: bool,
    pub crossplay: CrossPlayConfig,
    pub performance: PerformanceConfig,
    pub network: NetworkConfig,
    pub reliability: RuntimeReliabilityConfig,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerSummary {
    pub instance: ServerInstance,
    pub status: ServerStatus,
    pub online_players: u32,
    pub tps: Option<f64>,
    pub mspt: Option<f64>,
    pub pending_changes_count: usize,
    pub tunnel_connected: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateServerRequest {
    pub name: String,
    pub engine: ServerEngine,
    pub minecraft_version: String,
    pub motd: Option<String>,
    pub max_players: Option<u32>,
    pub java_port: u16,
    pub crossplay: CrossPlayConfig,
    pub performance: PerformanceConfig,
    pub network_mode: NetworkMode,
    pub accept_eula: bool,
}
