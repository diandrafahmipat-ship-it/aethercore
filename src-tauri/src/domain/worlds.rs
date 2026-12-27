use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorldInfo {
    pub name: String,
    pub is_active: bool,
    pub overworld_bytes: u64,
    pub nether_bytes: u64,
    pub end_bytes: u64,
    pub total_bytes: u64,
    pub has_nether: bool,
    pub has_end: bool,
    pub seed: Option<String>,
    pub last_modified: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateWorldRequest {
    pub name: String,
    pub seed: Option<String>,
    pub level_type: String, // "minecraft:normal" | "minecraft:flat" | "minecraft:large_biomes" | "minecraft:amplified"
    pub difficulty: String,
    pub hardcore: bool,
    pub activate_immediately: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DimensionKind {
    Nether,
    End,
}
