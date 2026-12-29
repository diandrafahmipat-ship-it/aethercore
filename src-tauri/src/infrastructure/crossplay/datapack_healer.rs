use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use chrono::Utc;
use serde_json::{json, Map, Value};
use uuid::Uuid;
use walkdir::WalkDir;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::domain::error::{DomainError, DomainResult};
use crate::domain::security::sanitize_relative_path;

const MAX_DIMENSION_JSON_BYTES: usize = 4 * 1024 * 1024;
const BACKUP_DIR_NAME: &str = ".aethercore-datapack-backups";

const LEGACY_ROOT_KEYS: &[&str] = &[
    "effects",
    "bed_works",
    "respawn_anchor_works",
    "ultrawarm",
    "piglin_safe",
    "has_raids",
    "natural",
    "fixed_time",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HealedDatapackEntry {
    pub pack_name: String,
    pub dimension_file: String,
    pub min_y: i64,
    pub height: i64,
    pub logical_height: i64,
    pub backup_path: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DimensionTemplate {
    Overworld,
    OverworldCaves,
    TheNether,
    TheEnd,
}

/// Parses `(major, minor)` from a Minecraft version string (e.g. `"26.3"` -> `(26, 3)`, `"1.21.4"` -> `(1, 21)`).
fn parse_mc_major_minor(minecraft_version: &str) -> (u32, u32) {
    let mut nums = minecraft_version
        .split(|c: char| !c.is_ascii_digit())
        .filter(|s| !s.is_empty())
        .filter_map(|s| s.parse::<u32>().ok());
    let major = nums.next().unwrap_or(1);
    let minor = nums.next().unwrap_or(0);
    (major, minor)
}

/// Returns `true` for Minecraft `26.1+` (year-based versioning), where `DimensionType.DIRECT_CODEC`
/// requires `has_ender_dragon_fight`, `attributes`, `timelines`, and `default_clock` instead of
/// pre-26.1 fields (`effects`, `bed_works`, `ultrawarm`, etc.).
pub fn requires_mc26_dimension_type_schema(minecraft_version: &str) -> bool {
    let (major, _) = parse_mc_major_minor(minecraft_version);
    major >= 26
}

/// Returns `true` for Minecraft `26.3+`, where `minecraft:gameplay/bed_rule` renamed
/// `explodes` -> `destroy_on_use` and added `minecraft:gameplay/straw_bed_rule`.
pub fn is_mc26_3_or_newer(minecraft_version: &str) -> bool {
    let (major, minor) = parse_mc_major_minor(minecraft_version);
    major > 26 || (major == 26 && minor >= 3)
}

/// Checks whether a normalized relative datapack path targets `data/<namespace>/dimension_type/.../*.json`.
fn is_dimension_type_json_path(rel_path: &Path) -> bool {
    let parts: Vec<String> = rel_path
        .components()
        .filter_map(|c| c.as_os_str().to_str().map(|s| s.to_ascii_lowercase()))
        .collect();
    if parts.len() < 4 {
        return false;
    }
    if parts[0] != "data" || parts[2] != "dimension_type" {
        return false;
    }
    parts
        .last()
        .is_some_and(|name| name.ends_with(".json") && name.len() > 5)
}

fn infer_dimension_template(rel_entry_path: &str, src: &Map<String, Value>) -> DimensionTemplate {
    let file_stem = Path::new(rel_entry_path)
        .file_stem()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();

    match file_stem.as_str() {
        "the_nether" => return DimensionTemplate::TheNether,
        "the_end" => return DimensionTemplate::TheEnd,
        "overworld_caves" => return DimensionTemplate::OverworldCaves,
        "overworld" => return DimensionTemplate::Overworld,
        _ => {}
    }

    if let Some(effects) = src.get("effects").and_then(Value::as_str) {
        let low = effects.to_ascii_lowercase();
        if low.contains("the_nether") {
            return DimensionTemplate::TheNether;
        }
        if low.contains("the_end") {
            return DimensionTemplate::TheEnd;
        }
        if low.contains("overworld") {
            return DimensionTemplate::Overworld;
        }
    }

    if let Some(infiniburn) = src.get("infiniburn").and_then(Value::as_str) {
        let low = infiniburn.to_ascii_lowercase();
        if low.contains("nether") {
            return DimensionTemplate::TheNether;
        }
        if low.contains("end") {
            return DimensionTemplate::TheEnd;
        }
    }

    let ultrawarm = src.get("ultrawarm").and_then(Value::as_bool).unwrap_or(false);
    let ceiling = src.get("has_ceiling").and_then(Value::as_bool).unwrap_or(false);
    let skylight = src.get("has_skylight").and_then(Value::as_bool).unwrap_or(true);
    if ultrawarm && ceiling && !skylight {
        return DimensionTemplate::TheNether;
    }

    DimensionTemplate::Overworld
}

fn build_never_sleep_bed_rule(use_26_3_schema: bool) -> Value {
    if use_26_3_schema {
        json!({
            "can_set_spawn": "never",
            "can_sleep": "never",
            "destroy_on_use": true
        })
    } else {
        json!({
            "can_set_spawn": "never",
            "can_sleep": "never",
            "explodes": true
        })
    }
}

fn build_overworld_bed_rule() -> Value {
    json!({
        "can_set_spawn": "always",
        "can_sleep": "when_dark",
        "error_message": {
            "translate": "block.minecraft.bed.no_sleep"
        }
    })
}

fn build_overworld_straw_bed_rule() -> Value {
    json!({
        "can_set_spawn": "never",
        "can_sleep": "when_dark",
        "destroy_on_leave": true,
        "error_message": {
            "translate": "block.minecraft.bed.no_sleep"
        }
    })
}

/// Builds the exact vanilla Minecraft `26.1–26.4+` `dimension_type` JSON base template
/// (verified directly against official Mojang `26.1`, `26.2`, `26.3`, and `26.4` data packs).
fn build_vanilla_mc26_template(
    template: DimensionTemplate,
    use_26_3_schema: bool,
) -> Map<String, Value> {
    let base = match template {
        DimensionTemplate::Overworld | DimensionTemplate::OverworldCaves => {
            let mut attrs = Map::new();
            attrs.insert(
                "minecraft:audio/ambient_sounds".into(),
                json!({
                    "mood": {
                        "block_search_extent": 8,
                        "offset": 2.0,
                        "sound": "minecraft:ambient.cave",
                        "tick_delay": 6000
                    }
                }),
            );
            attrs.insert(
                "minecraft:audio/background_music".into(),
                json!({
                    "creative": {
                        "max_delay": 24000,
                        "min_delay": 12000,
                        "sound": "minecraft:music.creative"
                    },
                    "default": {
                        "max_delay": 24000,
                        "min_delay": 12000,
                        "sound": "minecraft:music.game"
                    }
                }),
            );
            attrs.insert("minecraft:gameplay/bed_rule".into(), build_overworld_bed_rule());
            attrs.insert("minecraft:gameplay/nether_portal_spawns_piglin".into(), json!(true));
            attrs.insert("minecraft:gameplay/respawn_anchor_works".into(), json!(false));
            if use_26_3_schema {
                attrs.insert(
                    "minecraft:gameplay/straw_bed_rule".into(),
                    build_overworld_straw_bed_rule(),
                );
            }
            attrs.insert("minecraft:visual/ambient_light_color".into(), json!("#0a0a0a"));
            attrs.insert("minecraft:visual/cloud_color".into(), json!("#ccffffff"));
            attrs.insert("minecraft:visual/cloud_height".into(), json!(192.33));
            attrs.insert("minecraft:visual/fog_color".into(), json!("#c0d8ff"));
            attrs.insert("minecraft:visual/sky_color".into(), json!("#78a7ff"));

            json!({
                "ambient_light": 0.0,
                "attributes": Value::Object(attrs),
                "coordinate_scale": 1.0,
                "default_clock": "minecraft:overworld",
                "has_ceiling": template == DimensionTemplate::OverworldCaves,
                "has_ender_dragon_fight": false,
                "has_skylight": true,
                "height": 384,
                "infiniburn": "#minecraft:infiniburn_overworld",
                "logical_height": 384,
                "min_y": -64,
                "monster_spawn_block_light_limit": 0,
                "monster_spawn_light_level": {
                    "type": "minecraft:uniform",
                    "max_inclusive": 7,
                    "min_inclusive": 0
                },
                "timelines": "#minecraft:in_overworld"
            })
        }
        DimensionTemplate::TheNether => {
            let mut attrs = Map::new();
            attrs.insert(
                "minecraft:gameplay/bed_rule".into(),
                build_never_sleep_bed_rule(use_26_3_schema),
            );
            attrs.insert("minecraft:gameplay/can_start_raid".into(), json!(false));
            attrs.insert("minecraft:gameplay/fast_lava".into(), json!(true));
            attrs.insert("minecraft:gameplay/piglins_zombify".into(), json!(false));
            attrs.insert("minecraft:gameplay/respawn_anchor_works".into(), json!(true));
            attrs.insert("minecraft:gameplay/sky_light_level".into(), json!(4.0));
            attrs.insert("minecraft:gameplay/snow_golem_melts".into(), json!(true));
            if use_26_3_schema {
                attrs.insert(
                    "minecraft:gameplay/straw_bed_rule".into(),
                    build_never_sleep_bed_rule(true),
                );
            }
            attrs.insert("minecraft:gameplay/water_evaporates".into(), json!(true));
            attrs.insert("minecraft:visual/ambient_light_color".into(), json!("#302821"));
            attrs.insert(
                "minecraft:visual/default_dripstone_particle".into(),
                json!({ "type": "minecraft:dripping_dripstone_lava" }),
            );
            attrs.insert("minecraft:visual/fog_end_distance".into(), json!(96.0));
            attrs.insert("minecraft:visual/fog_start_distance".into(), json!(10.0));
            attrs.insert("minecraft:visual/sky_light_color".into(), json!("#7a7aff"));
            attrs.insert("minecraft:visual/sky_light_factor".into(), json!(0.0));

            json!({
                "ambient_light": 0.1,
                "attributes": Value::Object(attrs),
                "cardinal_light": "nether",
                "coordinate_scale": 8.0,
                "has_ceiling": true,
                "has_ender_dragon_fight": false,
                "has_fixed_time": true,
                "has_skylight": false,
                "height": 256,
                "infiniburn": "#minecraft:infiniburn_nether",
                "logical_height": 128,
                "min_y": 0,
                "monster_spawn_block_light_limit": 15,
                "monster_spawn_light_level": 7,
                "skybox": "none",
                "timelines": "#minecraft:in_nether"
            })
        }
        DimensionTemplate::TheEnd => {
            let mut attrs = Map::new();
            attrs.insert(
                "minecraft:audio/ambient_sounds".into(),
                json!({
                    "mood": {
                        "block_search_extent": 8,
                        "offset": 2.0,
                        "sound": "minecraft:ambient.cave",
                        "tick_delay": 6000
                    }
                }),
            );
            attrs.insert(
                "minecraft:audio/background_music".into(),
                json!({
                    "default": {
                        "max_delay": 24000,
                        "min_delay": 6000,
                        "replace_current_music": true,
                        "sound": "minecraft:music.end"
                    }
                }),
            );
            attrs.insert(
                "minecraft:gameplay/bed_rule".into(),
                build_never_sleep_bed_rule(use_26_3_schema),
            );
            attrs.insert("minecraft:gameplay/respawn_anchor_works".into(), json!(false));
            if use_26_3_schema {
                attrs.insert(
                    "minecraft:gameplay/straw_bed_rule".into(),
                    build_never_sleep_bed_rule(true),
                );
            }
            attrs.insert("minecraft:visual/ambient_light_color".into(), json!("#3f473f"));
            attrs.insert("minecraft:visual/fog_color".into(), json!("#181318"));
            attrs.insert("minecraft:visual/sky_color".into(), json!("#000000"));
            attrs.insert("minecraft:visual/sky_light_color".into(), json!("#ac60cd"));
            attrs.insert("minecraft:visual/sky_light_factor".into(), json!(0.0));

            json!({
                "ambient_light": 0.25,
                "attributes": Value::Object(attrs),
                "coordinate_scale": 1.0,
                "default_clock": "minecraft:the_end",
                "has_ceiling": false,
                "has_ender_dragon_fight": true,
                "has_fixed_time": true,
                "has_skylight": true,
                "height": 256,
                "infiniburn": "#minecraft:infiniburn_end",
                "logical_height": 256,
                "min_y": 0,
                "monster_spawn_block_light_limit": 0,
                "monster_spawn_light_level": 15,
                "skybox": "end",
                "timelines": "#minecraft:in_end"
            })
        }
    };

    match base {
        Value::Object(map) => map,
        _ => Map::new(),
    }
}

fn align_down_16(val: i64) -> i64 {
    val.div_euclid(16) * 16
}

fn sanitize_dimension_geometry(
    raw_min_y: i64,
    raw_height: i64,
    raw_logical_height: i64,
) -> (i64, i64, i64) {
    // Minecraft DimensionType bounds: min_y in [-2032, 2016] (multiple of 16),
    // height in [16, 4064] (multiple of 16) with min_y + height <= 2032,
    // logical_height in [0, height].
    let min_y = align_down_16(raw_min_y.clamp(-2032, 2016)).clamp(-2032, 2016);
    let max_allowed_height = align_down_16((2032 - min_y).min(4064)).max(16);
    let height = align_down_16(raw_height.clamp(16, max_allowed_height)).max(16);
    let logical_height = raw_logical_height.clamp(0, height);
    (min_y, height, logical_height)
}

fn normalize_monster_spawn_light_level(val: &Value) -> Option<Value> {
    if let Some(n) = val.as_i64() {
        return Some(json!(n.clamp(0, 15)));
    }
    let obj = val.as_object()?;
    let provider_type = obj.get("type").and_then(Value::as_str)?;
    if provider_type == "minecraft:uniform" || provider_type == "uniform" {
        // Supports both modern flat `{"type":"minecraft:uniform","min_inclusive":0,"max_inclusive":7}`
        // and legacy 1.19–1.20.4 nested `{"type":"minecraft:uniform","value":{"min_inclusive":0,"max_inclusive":7}}`.
        let inner = obj
            .get("value")
            .and_then(Value::as_object)
            .unwrap_or(obj);
        let min_inc = inner
            .get("min_inclusive")
            .and_then(Value::as_i64)
            .unwrap_or(0)
            .clamp(0, 15);
        let max_inc = inner
            .get("max_inclusive")
            .and_then(Value::as_i64)
            .unwrap_or(7)
            .clamp(min_inc, 15);
        return Some(json!({
            "type": "minecraft:uniform",
            "min_inclusive": min_inc,
            "max_inclusive": max_inc
        }));
    }
    Some(val.clone())
}

fn is_already_valid_mc26_schema(src: &Map<String, Value>, use_26_3_schema: bool) -> bool {
    let has_required = src.get("has_skylight").and_then(Value::as_bool).is_some()
        && src.get("has_ceiling").and_then(Value::as_bool).is_some()
        && src
            .get("has_ender_dragon_fight")
            .and_then(Value::as_bool)
            .is_some()
        && src
            .get("coordinate_scale")
            .and_then(Value::as_f64)
            .is_some()
        && src.get("min_y").and_then(Value::as_i64).is_some()
        && src.get("height").and_then(Value::as_i64).is_some()
        && src.get("logical_height").and_then(Value::as_i64).is_some()
        && src
            .get("infiniburn")
            .and_then(Value::as_str)
            .is_some_and(|s| s.starts_with('#'))
        && src.get("ambient_light").and_then(Value::as_f64).is_some()
        && src.contains_key("monster_spawn_light_level")
        && src
            .get("monster_spawn_block_light_limit")
            .and_then(Value::as_i64)
            .is_some();

    if !has_required {
        return false;
    }

    if LEGACY_ROOT_KEYS.iter().any(|k| src.contains_key(*k)) {
        return false;
    }

    // Legacy 1.19–1.20.4 nested uniform int provider inside `value`
    if let Some(msll) = src.get("monster_spawn_light_level").and_then(Value::as_object) {
        if msll.contains_key("value") {
            return false;
        }
    }

    // Check 26.1/26.2 vs 26.3+ `bed_rule` compatibility (`explodes` renamed to `destroy_on_use` in 26.3)
    if let Some(bed_rule) = src
        .get("attributes")
        .and_then(Value::as_object)
        .and_then(|a| a.get("minecraft:gameplay/bed_rule"))
        .and_then(Value::as_object)
    {
        if use_26_3_schema && bed_rule.contains_key("explodes") && !bed_rule.contains_key("destroy_on_use") {
            return false;
        }
        if !use_26_3_schema && bed_rule.contains_key("destroy_on_use") && !bed_rule.contains_key("explodes") {
            return false;
        }
    }

    true
}

/// Upgrades a single `dimension_type/*.json` payload to valid Minecraft `26.1–26.4+` JSON
/// while preserving all custom world geometry (`min_y`, `height`, `logical_height`,
/// `coordinate_scale`, lighting, monster spawn limits, and gameplay overrides).
///
/// Returns `Ok(None)` when the JSON is already valid for the target Minecraft version (idempotent).
pub fn upgrade_dimension_type_json_for_mc26(
    rel_entry_path: &str,
    raw_json: &str,
    minecraft_version: &str,
) -> DomainResult<Option<String>> {
    let Ok(parsed) = serde_json::from_str::<Value>(raw_json) else {
        return Ok(None);
    };
    let Some(src) = parsed.as_object() else {
        return Ok(None);
    };

    let use_26_3 = is_mc26_3_or_newer(minecraft_version);
    if is_already_valid_mc26_schema(src, use_26_3) {
        return Ok(None);
    }

    let template = infer_dimension_template(rel_entry_path, src);
    let mut out = build_vanilla_mc26_template(template, use_26_3);

    // 1. Preserve custom world height & build limits (crucial for WorldPainter 512/1024+ height maps!)
    let default_min_y = out.get("min_y").and_then(Value::as_i64).unwrap_or(-64);
    let default_height = out.get("height").and_then(Value::as_i64).unwrap_or(384);
    let raw_min_y = src.get("min_y").and_then(Value::as_i64).unwrap_or(default_min_y);
    let raw_height = src.get("height").and_then(Value::as_i64).unwrap_or(default_height);
    let raw_logical = src
        .get("logical_height")
        .and_then(Value::as_i64)
        .unwrap_or(raw_height);
    let (min_y, height, logical_height) =
        sanitize_dimension_geometry(raw_min_y, raw_height, raw_logical);
    out.insert("min_y".into(), json!(min_y));
    out.insert("height".into(), json!(height));
    out.insert("logical_height".into(), json!(logical_height));

    // 2. Preserve scalar dimension settings
    if let Some(v) = src.get("has_skylight").and_then(Value::as_bool) {
        out.insert("has_skylight".into(), json!(v));
    }
    if let Some(v) = src.get("has_ceiling").and_then(Value::as_bool) {
        out.insert("has_ceiling".into(), json!(v));
    }
    if let Some(v) = src.get("has_ender_dragon_fight").and_then(Value::as_bool) {
        out.insert("has_ender_dragon_fight".into(), json!(v));
    }
    if let Some(v) = src.get("coordinate_scale").and_then(Value::as_f64) {
        if v.is_finite() {
            out.insert("coordinate_scale".into(), json!(v.clamp(1e-5, 30_000_000.0)));
        }
    }
    if let Some(v) = src.get("ambient_light").and_then(Value::as_f64) {
        if v.is_finite() {
            out.insert("ambient_light".into(), json!(v.clamp(0.0, 1.0)));
        }
    }
    if let Some(raw_inf) = src.get("infiniburn").and_then(Value::as_str) {
        let trimmed = raw_inf.trim();
        if !trimmed.is_empty() {
            let normalized = if trimmed.starts_with('#') {
                trimmed.to_string()
            } else {
                format!("#{trimmed}")
            };
            out.insert("infiniburn".into(), json!(normalized));
        }
    }
    if let Some(v) = src
        .get("monster_spawn_block_light_limit")
        .and_then(Value::as_i64)
    {
        out.insert("monster_spawn_block_light_limit".into(), json!(v.clamp(0, 15)));
    }
    if let Some(msll) = src
        .get("monster_spawn_light_level")
        .and_then(normalize_monster_spawn_light_level)
    {
        out.insert("monster_spawn_light_level".into(), msll);
    }

    // 3. Migrate `fixed_time` (numeric) -> `has_fixed_time` (bool)
    if let Some(v) = src.get("has_fixed_time").and_then(Value::as_bool) {
        out.insert("has_fixed_time".into(), json!(v));
    } else if src.get("fixed_time").is_some_and(Value::is_number) {
        out.insert("has_fixed_time".into(), json!(true));
    }

    // 4. Preserve explicit modern `skybox`, `cardinal_light`, `default_clock`, `timelines` if present
    if let Some(skybox) = src.get("skybox").and_then(Value::as_str) {
        if matches!(skybox, "overworld" | "none" | "end") {
            out.insert("skybox".into(), json!(skybox));
        }
    } else if let Some(effects) = src.get("effects").and_then(Value::as_str) {
        let low = effects.to_ascii_lowercase();
        if low.contains("the_nether") {
            out.insert("skybox".into(), json!("none"));
            out.insert("cardinal_light".into(), json!("nether"));
        } else if low.contains("the_end") {
            out.insert("skybox".into(), json!("end"));
        }
    }
    if let Some(cl) = src.get("cardinal_light").and_then(Value::as_str) {
        if matches!(cl, "default" | "nether") {
            out.insert("cardinal_light".into(), json!(cl));
        }
    }
    if let Some(dc) = src.get("default_clock").and_then(Value::as_str) {
        if !dc.trim().is_empty() {
            out.insert("default_clock".into(), json!(dc));
        }
    }
    if let Some(tl) = src.get("timelines") {
        out.insert("timelines".into(), tl.clone());
    }

    // 5. Merge any existing `attributes` + map legacy gameplay toggles cleanly into MC 26.x `attributes`
    let mut attrs = match out.remove("attributes") {
        Some(Value::Object(m)) => m,
        _ => Map::new(),
    };
    if let Some(src_attrs) = src.get("attributes").and_then(Value::as_object) {
        for (k, v) in src_attrs {
            if !use_26_3 && k == "minecraft:gameplay/straw_bed_rule" {
                continue;
            }
            if k == "minecraft:gameplay/bed_rule" {
                if let Some(bed_obj) = v.as_object() {
                    let mut migrated_bed = bed_obj.clone();
                    if use_26_3 {
                        if let Some(exp) = migrated_bed.remove("explodes") {
                            migrated_bed.entry("destroy_on_use".to_string()).or_insert(exp);
                        }
                    } else if let Some(du) = migrated_bed.remove("destroy_on_use") {
                        migrated_bed.entry("explodes".to_string()).or_insert(du);
                    }
                    attrs.insert(k.clone(), Value::Object(migrated_bed));
                    continue;
                }
            }
            attrs.insert(k.clone(), v.clone());
        }
    }

    if let Some(bed_works) = src.get("bed_works").and_then(Value::as_bool) {
        if !bed_works {
            attrs.insert(
                "minecraft:gameplay/bed_rule".into(),
                build_never_sleep_bed_rule(use_26_3),
            );
            if use_26_3 {
                attrs.insert(
                    "minecraft:gameplay/straw_bed_rule".into(),
                    build_never_sleep_bed_rule(true),
                );
            }
        } else if matches!(template, DimensionTemplate::TheNether | DimensionTemplate::TheEnd) {
            attrs.insert("minecraft:gameplay/bed_rule".into(), build_overworld_bed_rule());
            if use_26_3 {
                attrs.insert(
                    "minecraft:gameplay/straw_bed_rule".into(),
                    build_overworld_straw_bed_rule(),
                );
            }
        }
    }
    if let Some(anchor) = src.get("respawn_anchor_works").and_then(Value::as_bool) {
        attrs.insert("minecraft:gameplay/respawn_anchor_works".into(), json!(anchor));
    }
    if let Some(ultrawarm) = src.get("ultrawarm").and_then(Value::as_bool) {
        if ultrawarm {
            attrs.insert("minecraft:gameplay/water_evaporates".into(), json!(true));
            attrs.insert("minecraft:gameplay/fast_lava".into(), json!(true));
            attrs.insert("minecraft:gameplay/snow_golem_melts".into(), json!(true));
        } else if template == DimensionTemplate::TheNether {
            attrs.insert("minecraft:gameplay/water_evaporates".into(), json!(false));
            attrs.insert("minecraft:gameplay/fast_lava".into(), json!(false));
            attrs.insert("minecraft:gameplay/snow_golem_melts".into(), json!(false));
        }
    }
    if let Some(piglin_safe) = src.get("piglin_safe").and_then(Value::as_bool) {
        if piglin_safe {
            attrs.insert("minecraft:gameplay/piglins_zombify".into(), json!(false));
        } else if template == DimensionTemplate::TheNether {
            attrs.insert("minecraft:gameplay/piglins_zombify".into(), json!(true));
        }
    }
    if let Some(has_raids) = src.get("has_raids").and_then(Value::as_bool) {
        if !has_raids {
            attrs.insert("minecraft:gameplay/can_start_raid".into(), json!(false));
        } else if template == DimensionTemplate::TheNether {
            attrs.insert("minecraft:gameplay/can_start_raid".into(), json!(true));
        }
    }

    if !attrs.is_empty() {
        out.insert("attributes".into(), Value::Object(attrs));
    }

    // 6. Explicitly guarantee no legacy root keys remain
    for legacy in LEGACY_ROOT_KEYS {
        out.remove(*legacy);
    }

    let formatted = serde_json::to_string_pretty(&Value::Object(out))
        .map_err(|e| DomainError::Internal(format!("Failed to serialize upgraded dimension_type JSON: {e}")))?;
    Ok(Some(format!("{formatted}\n")))
}

fn replace_file_atomically(tmp_path: &Path, target_path: &Path) -> DomainResult<()> {
    match std::fs::rename(tmp_path, target_path) {
        Ok(()) => Ok(()),
        Err(rename_err) => {
            // On Windows, `rename` fails if the destination already exists.
            if target_path.exists() {
                std::fs::remove_file(target_path)?;
                std::fs::rename(tmp_path, target_path).map_err(DomainError::Io)
            } else {
                Err(DomainError::Io(rename_err))
            }
        }
    }
}

fn extract_geometry_from_json(json_str: &str) -> (i64, i64, i64) {
    serde_json::from_str::<Value>(json_str)
        .ok()
        .and_then(|v| {
            let obj = v.as_object()?;
            Some((
                obj.get("min_y").and_then(Value::as_i64).unwrap_or(-64),
                obj.get("height").and_then(Value::as_i64).unwrap_or(384),
                obj.get("logical_height").and_then(Value::as_i64).unwrap_or(384),
            ))
        })
        .unwrap_or((-64, 384, 384))
}

fn heal_zip_datapack(
    zip_path: &Path,
    backup_root: &Path,
    minecraft_version: &str,
) -> DomainResult<Vec<HealedDatapackEntry>> {
    let pack_name = zip_path
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "datapack.zip".to_string());

    let mut upgrades: HashMap<String, (String, (i64, i64, i64))> = HashMap::new();
    {
        let file = File::open(zip_path)?;
        let Ok(mut archive) = ZipArchive::new(file) else {
            return Ok(Vec::new());
        };
        for i in 0..archive.len() {
            let Ok(mut entry) = archive.by_index(i) else {
                continue;
            };
            if entry.is_dir() || entry.size() > MAX_DIMENSION_JSON_BYTES as u64 {
                continue;
            }
            let raw_name = entry.name().to_string();
            let Ok(safe_rel) = sanitize_relative_path(&raw_name) else {
                continue;
            };
            if !is_dimension_type_json_path(&safe_rel) {
                continue;
            }
            let mut raw_text = String::new();
            if entry.read_to_string(&mut raw_text).is_err() {
                continue;
            }
            if let Some(upgraded) =
                upgrade_dimension_type_json_for_mc26(&raw_name, &raw_text, minecraft_version)?
            {
                let geom = extract_geometry_from_json(&upgraded);
                upgrades.insert(raw_name, (upgraded, geom));
            }
        }
    }

    if upgrades.is_empty() {
        return Ok(Vec::new());
    }

    // Always store backups OUTSIDE `<world>/datapacks/` so Minecraft never attempts to load them!
    std::fs::create_dir_all(backup_root)?;
    let ts = Utc::now().format("%Y%m%d-%H%M%S");
    let backup_path = backup_root.join(format!("{pack_name}.{ts}.bak"));
    std::fs::copy(zip_path, &backup_path)?;

    let tmp_path = backup_root.join(format!(".rewrite-{}.zip.tmp", Uuid::new_v4()));
    let rewrite_result = (|| -> DomainResult<()> {
        let src_file = File::open(zip_path)?;
        let mut src_archive = ZipArchive::new(src_file)
            .map_err(|e| DomainError::Internal(format!("Invalid ZIP datapack {pack_name}: {e}")))?;

        let dst_file = File::create(&tmp_path)?;
        let mut writer = ZipWriter::new(dst_file);

        for i in 0..src_archive.len() {
            let mut entry = src_archive
                .by_index(i)
                .map_err(|e| DomainError::Internal(format!("ZIP read error in {pack_name}: {e}")))?;
            let raw_name = entry.name().to_string();
            // Zip Slip defense: skip any entry with traversal/root components
            if sanitize_relative_path(&raw_name).is_err() {
                continue;
            }
            let method = match entry.compression() {
                CompressionMethod::Stored => CompressionMethod::Stored,
                _ => CompressionMethod::Deflated,
            };
            let opts = SimpleFileOptions::default().compression_method(method);

            if entry.is_dir() {
                writer
                    .add_directory(&raw_name, opts)
                    .map_err(|e| DomainError::Internal(format!("ZIP dir write error: {e}")))?;
            } else if let Some((upgraded, _)) = upgrades.get(&raw_name) {
                writer
                    .start_file(&raw_name, SimpleFileOptions::default().compression_method(CompressionMethod::Deflated))
                    .map_err(|e| DomainError::Internal(format!("ZIP start_file error: {e}")))?;
                writer.write_all(upgraded.as_bytes())?;
            } else {
                writer
                    .start_file(&raw_name, opts)
                    .map_err(|e| DomainError::Internal(format!("ZIP start_file error: {e}")))?;
                std::io::copy(&mut entry, &mut writer)?;
            }
        }

        writer
            .finish()
            .map_err(|e| DomainError::Internal(format!("ZIP finalize error for {pack_name}: {e}")))?;
        Ok(())
    })();

    if let Err(err) = rewrite_result {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(err);
    }

    replace_file_atomically(&tmp_path, zip_path)?;

    let backup_str = Some(backup_path.to_string_lossy().into_owned());
    let mut entries: Vec<HealedDatapackEntry> = upgrades
        .into_iter()
        .map(|(dim_file, (_, (min_y, height, logical_height)))| HealedDatapackEntry {
            pack_name: pack_name.clone(),
            dimension_file: dim_file,
            min_y,
            height,
            logical_height,
            backup_path: backup_str.clone(),
        })
        .collect();
    entries.sort_by(|a, b| a.dimension_file.cmp(&b.dimension_file));
    Ok(entries)
}

fn heal_folder_datapack(
    pack_dir: &Path,
    backup_root: &Path,
    minecraft_version: &str,
) -> DomainResult<Vec<HealedDatapackEntry>> {
    let data_dir = pack_dir.join("data");
    if !data_dir.is_dir() {
        return Ok(Vec::new());
    }
    let pack_name = pack_dir
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "datapack".to_string());

    let mut healed = Vec::new();
    let ts = Utc::now().format("%Y%m%d-%H%M%S").to_string();

    for entry in WalkDir::new(&data_dir).max_depth(8).into_iter().filter_map(Result::ok) {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Ok(rel) = path.strip_prefix(pack_dir) else {
            continue;
        };
        if !is_dimension_type_json_path(rel) {
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if meta.len() > MAX_DIMENSION_JSON_BYTES as u64 {
            continue;
        }
        let Ok(raw_text) = std::fs::read_to_string(path) else {
            continue;
        };
        let rel_str = rel.to_string_lossy().replace('\\', "/");
        if let Some(upgraded) =
            upgrade_dimension_type_json_for_mc26(&rel_str, &raw_text, minecraft_version)?
        {
            let backup_file = backup_root
                .join(format!("{pack_name}-{ts}"))
                .join(rel);
            if let Some(parent) = backup_file.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::copy(path, &backup_file)?;

            let tmp_path = backup_root.join(format!(".rewrite-{}.json.tmp", Uuid::new_v4()));
            std::fs::write(&tmp_path, upgraded.as_bytes())?;
            replace_file_atomically(&tmp_path, path)?;

            let (min_y, height, logical_height) = extract_geometry_from_json(&upgraded);
            healed.push(HealedDatapackEntry {
                pack_name: pack_name.clone(),
                dimension_file: rel_str,
                min_y,
                height,
                logical_height,
                backup_path: Some(backup_file.to_string_lossy().into_owned()),
            });
        }
    }

    healed.sort_by(|a, b| a.dimension_file.cmp(&b.dimension_file));
    Ok(healed)
}

/// Scans `<world_dir>/datapacks/` (both `.zip` archives such as WorldPainter's `worldpainter.zip`
/// and unzipped folder datapacks) and automatically upgrades legacy pre-26.1 `dimension_type` JSONs
/// to Minecraft `26.1–26.4+` format while preserving custom `min_y`, `height`, and `logical_height`.
///
/// Pre-upgrade backups are saved safely in `<world_dir>/.aethercore-datapack-backups/` (never inside
/// `datapacks/`). No-op for Minecraft versions below `26.1` or already-compatible datapacks.
pub fn heal_world_datapacks_for_mc26(
    world_dir: &Path,
    minecraft_version: &str,
) -> DomainResult<Vec<HealedDatapackEntry>> {
    if !requires_mc26_dimension_type_schema(minecraft_version) {
        return Ok(Vec::new());
    }
    let datapacks_dir = world_dir.join("datapacks");
    if !datapacks_dir.is_dir() {
        return Ok(Vec::new());
    }

    let backup_root = world_dir.join(BACKUP_DIR_NAME);
    let mut results = Vec::new();
    let mut paths: Vec<PathBuf> = std::fs::read_dir(&datapacks_dir)?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .collect();
    paths.sort();

    for path in paths {
        if path.is_file() {
            let is_zip = path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("zip"));
            if is_zip {
                results.extend(heal_zip_datapack(&path, &backup_root, minecraft_version)?);
            }
        } else if path.is_dir() {
            results.extend(heal_folder_datapack(&path, &backup_root, minecraft_version)?);
        }
    }

    Ok(results)
}

/// Scans `<world_dir>/datapacks/` for custom `dimension_type` JSONs and returns the maximum
/// configured vertical world `height` (defaults to standard Overworld `384`).
/// Used to adapt chunk streaming rate for tall custom worlds (e.g. WorldPainter `height: 1024`,
/// which produces ~2.7x–4x larger chunk packets per chunk).
pub fn detect_world_max_height(world_dir: &Path) -> i64 {
    let mut max_height = 384i64;
    let datapacks_dir = world_dir.join("datapacks");
    let Ok(entries) = std::fs::read_dir(&datapacks_dir) else {
        return max_height;
    };

    for path in entries.filter_map(Result::ok).map(|e| e.path()) {
        if path.is_file()
            && path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("zip"))
        {
            if let Ok(file) = File::open(&path) {
                if let Ok(mut archive) = ZipArchive::new(file) {
                    for i in 0..archive.len() {
                        let Ok(mut entry) = archive.by_index(i) else {
                            continue;
                        };
                        if entry.is_dir() || entry.size() > MAX_DIMENSION_JSON_BYTES as u64 {
                            continue;
                        }
                        let Ok(safe_rel) = sanitize_relative_path(entry.name()) else {
                            continue;
                        };
                        if !is_dimension_type_json_path(&safe_rel) {
                            continue;
                        }
                        let mut raw_text = String::new();
                        if entry.read_to_string(&mut raw_text).is_ok() {
                            let (_, h, _) = extract_geometry_from_json(&raw_text);
                            if h > max_height {
                                max_height = h;
                            }
                        }
                    }
                }
            }
        } else if path.is_dir() {
            let data_dir = path.join("data");
            if !data_dir.is_dir() {
                continue;
            }
            for entry in WalkDir::new(&data_dir).into_iter().filter_map(Result::ok) {
                if !entry.file_type().is_file() {
                    continue;
                }
                let Ok(rel) = entry.path().strip_prefix(&path) else {
                    continue;
                };
                if !is_dimension_type_json_path(rel) {
                    continue;
                }
                if let Ok(raw_text) = std::fs::read_to_string(entry.path()) {
                    let (_, h, _) = extract_geometry_from_json(&raw_text);
                    if h > max_height {
                        max_height = h;
                    }
                }
            }
        }
    }

    max_height
}
