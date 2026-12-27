use serde::Serialize;

/// Recommended host RAM allocation bounds returned to the Server Creation Wizard and Config UI.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RamRecommendationDto {
    pub recommended_mb: u32,
    pub safe_max_mb: u32,
}

/// Outcome of an addon mutation indicating whether it took effect immediately or was staged for Safe Restart.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AddonMutationResultDto {
    pub staged: bool,
    pub message: String,
}
