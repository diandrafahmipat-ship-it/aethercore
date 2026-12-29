use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum LogLevel {
    Info,
    Warn,
    Error,
    Debug,
    System,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConsoleLogLine {
    pub id: u64,
    pub server_id: String,
    pub timestamp: DateTime<Utc>,
    pub level: LogLevel,
    pub raw: String,
    pub clean: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ClientPlatform {
    Bedrock,
    JavaOrCustom,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerInfo {
    pub username: String,
    pub platform: ClientPlatform,
    pub joined_at: DateTime<Utc>,
    pub is_op: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HostTelemetry {
    pub cpu_usage_pct: f32,
    pub cpu_cores: usize,
    pub ram_used_mb: u64,
    pub ram_total_mb: u64,
    pub disk_free_gb: f64,
    pub disk_total_gb: f64,
    pub cpu_temp_celsius: Option<f32>,
    pub thermal_warning: bool,
    pub anti_sleep_active: bool,
    pub timestamp: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerMetrics {
    pub server_id: String,
    pub tps: Option<f64>,
    pub mspt: Option<f64>,
    pub process_cpu_pct: f32,
    pub process_ram_mb: u64,
    pub online_players: Vec<PlayerInfo>,
    pub chunky: Option<ChunkyProgress>,
    pub uptime_secs: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChunkyProgress {
    pub world: String,
    pub radius: u32,
    pub progress_pct: f32,
    pub chunks_processed: u64,
    pub rate_cps: f32,
    pub eta: String,
    pub running: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TunnelStatus {
    pub server_id: String,
    pub mode: crate::domain::server::NetworkMode,
    pub active: bool,
    pub claim_url: Option<String>,
    pub java_endpoint: Option<String>,
    pub bedrock_host: Option<String>,
    pub bedrock_port: Option<u16>,
    pub latency_ms: Option<u32>,
    pub public_ip: Option<String>,
    pub upnp_mapped: bool,
    pub message: String,
    #[serde(default)]
    pub relay_region: Option<String>,
    #[serde(default)]
    pub nat_type: Option<String>,
    #[serde(default)]
    pub direct_java_endpoint: Option<String>,
    #[serde(default)]
    pub direct_ipv6_endpoint: Option<String>,
    #[serde(default)]
    pub bedrock_transport: Option<String>,
    #[serde(default)]
    pub direct_bedrock_host: Option<String>,
    #[serde(default)]
    pub direct_bedrock_port: Option<u16>,
    #[serde(default)]
    pub bedrock_nat_warning: Option<String>,
    #[serde(default)]
    pub bedrock_advertised_endpoints: Vec<String>,
    #[serde(default)]
    pub bedrock_webrtc_port: Option<u16>,
    #[serde(default)]
    pub firewall_warning: Option<String>,
    #[serde(default)]
    pub lan_ip: Option<String>,
    #[serde(default)]
    pub bedrock_verified: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JavaRuntimeInfo {
    pub path: String,
    pub version_raw: String,
    pub major_version: u32,
    pub managed_by_aethercore: bool,
}
