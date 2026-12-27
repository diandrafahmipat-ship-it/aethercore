use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Static descriptor for an intuitive permission bundle exposed in the AetherCore UI
/// and mapped to real Minecraft / Paper / LuckPerms permission nodes.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PermissionDescriptor {
    pub key: String,
    pub label: String,
    pub description: String,
    pub category: String,
    pub nodes: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerRole {
    pub id: String,
    pub server_id: String,
    pub name: String,
    pub slug: String,
    pub color: String,
    pub prefix: String,
    pub is_owner: bool,
    pub is_default: bool,
    pub permissions: Vec<String>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpsertRoleRequest {
    pub id: Option<String>,
    pub name: String,
    pub color: String,
    pub prefix: String,
    pub permissions: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerRoleAssignment {
    pub server_id: String,
    pub username: String,
    pub role_id: String,
    pub role_name: String,
    pub role_slug: String,
    pub role_color: String,
    pub is_owner: bool,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoleSyncReport {
    pub applied_live: bool,
    pub luckperms_installed: bool,
    pub commands_dispatched: usize,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerRolesState {
    pub luckperms_installed: bool,
    pub catalog: Vec<PermissionDescriptor>,
    pub roles: Vec<ServerRole>,
    pub assignments: Vec<PlayerRoleAssignment>,
}

/// Complete catalog of configurable role permissions mapped to real Minecraft/Paper/Bukkit nodes.
pub fn permission_catalog() -> Vec<PermissionDescriptor> {
    vec![
        PermissionDescriptor {
            key: "cheats_gamemode".into(),
            label: "Ganti Gamemode (/gamemode)".into(),
            description: "Izinkan beralih antara Creative, Survival, Adventure, dan Spectator."
                .into(),
            category: "Cheat & Gameplay".into(),
            nodes: vec![
                "minecraft.command.gamemode".into(),
                "bukkit.command.gamemode".into(),
            ],
        },
        PermissionDescriptor {
            key: "cheats_give_items".into(),
            label: "Give Item, Enchant, XP & Effect".into(),
            description: "Izinkan /give, /clear, /enchant, /xp, dan /effect untuk item/buff.".into(),
            category: "Cheat & Gameplay".into(),
            nodes: vec![
                "minecraft.command.give".into(),
                "minecraft.command.clear".into(),
                "minecraft.command.enchant".into(),
                "minecraft.command.xp".into(),
                "minecraft.command.experience".into(),
                "minecraft.command.effect".into(),
            ],
        },
        PermissionDescriptor {
            key: "cheats_teleport".into(),
            label: "Teleport & Summon (/tp, /summon)".into(),
            description: "Izinkan teleport antar pemain/koordinat, /summon mob, dan /kill.".into(),
            category: "Cheat & Gameplay".into(),
            nodes: vec![
                "minecraft.command.teleport".into(),
                "minecraft.command.tp".into(),
                "minecraft.command.summon".into(),
                "minecraft.command.kill".into(),
                "minecraft.command.spreadplayers".into(),
            ],
        },
        PermissionDescriptor {
            key: "world_time_weather".into(),
            label: "Atur Waktu & Cuaca (/time, /weather)".into(),
            description: "Izinkan mengganti siang/malam dan hujan/cerah.".into(),
            category: "Dunia & Lingkungan".into(),
            nodes: vec![
                "minecraft.command.time".into(),
                "minecraft.command.weather".into(),
            ],
        },
        PermissionDescriptor {
            key: "world_admin".into(),
            label: "Pengaturan Dunia (/gamerule, /difficulty, Chunky)".into(),
            description: "Izinkan ubah gamerule (keepInventory dll), difficulty, spawn, dan Chunky."
                .into(),
            category: "Dunia & Lingkungan".into(),
            nodes: vec![
                "minecraft.command.gamerule".into(),
                "minecraft.command.difficulty".into(),
                "minecraft.command.setworldspawn".into(),
                "minecraft.command.spawnpoint".into(),
                "minecraft.command.worldborder".into(),
                "chunky.*".into(),
            ],
        },
        PermissionDescriptor {
            key: "moderation".into(),
            label: "Moderasi Pemain (Kick, Ban, Whitelist)".into(),
            description: "Izinkan /kick, /ban, /pardon, /whitelist, dan /list pemain.".into(),
            category: "Moderasi".into(),
            nodes: vec![
                "minecraft.command.kick".into(),
                "minecraft.command.ban".into(),
                "minecraft.command.ban-ip".into(),
                "minecraft.command.pardon".into(),
                "minecraft.command.whitelist".into(),
                "minecraft.command.list".into(),
            ],
        },
        PermissionDescriptor {
            key: "broadcast_chat".into(),
            label: "Pengumuman & Title (/say, /title)".into(),
            description: "Izinkan mengirim broadcast server, title layar, dan pesan sistem.".into(),
            category: "Moderasi".into(),
            nodes: vec![
                "minecraft.command.say".into(),
                "minecraft.command.title".into(),
                "minecraft.command.tellraw".into(),
            ],
        },
        PermissionDescriptor {
            key: "server_admin".into(),
            label: "Diagnostik & Admin Server (/tps, /seed, /save-all)".into(),
            description: "Izinkan cek TPS, profiler Spark, seed dunia, dan paksa simpan world."
                .into(),
            category: "Server".into(),
            nodes: vec![
                "paper.command.tps".into(),
                "bukkit.command.tps".into(),
                "minecraft.command.seed".into(),
                "minecraft.command.save-all".into(),
                "spark.*".into(),
            ],
        },
    ]
}

/// Default 4-tier role preset created automatically for every server:
/// - `Owner`: full unrestricted access (`*` + OP)
/// - `Admin`: customizable permissions (defaults to teleport, time/weather, moderation, broadcast)
/// - `Moderator`: moderation & chat announcements only
/// - `Survival`: default regular survival player (zero cheats/OP)
pub fn default_roles_for_server(server_id: &str) -> Vec<ServerRole> {
    let now = Utc::now();
    let all_keys: Vec<String> = permission_catalog().into_iter().map(|p| p.key).collect();

    vec![
        ServerRole {
            id: Uuid::new_v4().to_string(),
            server_id: server_id.to_string(),
            name: "Owner".into(),
            slug: "owner".into(),
            color: "#F59E0B".into(),
            prefix: "[Owner] ".into(),
            is_owner: true,
            is_default: false,
            permissions: all_keys,
            updated_at: now,
        },
        ServerRole {
            id: Uuid::new_v4().to_string(),
            server_id: server_id.to_string(),
            name: "Admin".into(),
            slug: "admin".into(),
            color: "#38BDF8".into(),
            prefix: "[Admin] ".into(),
            is_owner: false,
            is_default: false,
            permissions: vec![
                "cheats_teleport".into(),
                "world_time_weather".into(),
                "moderation".into(),
                "broadcast_chat".into(),
            ],
            updated_at: now,
        },
        ServerRole {
            id: Uuid::new_v4().to_string(),
            server_id: server_id.to_string(),
            name: "Moderator".into(),
            slug: "moderator".into(),
            color: "#A855F7".into(),
            prefix: "[Mod] ".into(),
            is_owner: false,
            is_default: false,
            permissions: vec!["moderation".into(), "broadcast_chat".into()],
            updated_at: now,
        },
        ServerRole {
            id: Uuid::new_v4().to_string(),
            server_id: server_id.to_string(),
            name: "Survival".into(),
            slug: "default".into(),
            color: "#22C55E".into(),
            prefix: "".into(),
            is_owner: false,
            is_default: true,
            permissions: Vec::new(),
            updated_at: now,
        },
    ]
}

/// Sanitizes a Minecraft username (Java, TLauncher, or Bedrock with Floodgate prefix like `.Steve`).
pub fn sanitize_mc_username(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 32 {
        return None;
    }
    let valid = trimmed.chars().all(|c| {
        c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-')
    });
    if !valid {
        return None;
    }
    Some(trimmed.to_string())
}

/// Generates the ordered Minecraft console commands required to synchronize all roles and player assignments
/// into a live server (combining LuckPerms granular nodes + native `op`/`deop` enforcement).
pub fn build_role_sync_commands(
    roles: &[ServerRole],
    assignments: &[PlayerRoleAssignment],
    luckperms_installed: bool,
) -> Vec<String> {
    let catalog = permission_catalog();
    let mut cmds: Vec<String> = Vec::new();

    if luckperms_installed {
        for role in roles {
            let group = role.slug.trim();
            if group.is_empty() {
                continue;
            }
            if group != "default" {
                cmds.push(format!("lp creategroup {group}"));
            }

            if role.is_owner {
                cmds.push(format!("lp group {group} permission set * true"));
                cmds.push(format!("lp group {group} setweight 100"));
            } else {
                cmds.push(format!("lp group {group} permission unset *"));
                let weight = if role.is_default {
                    10
                } else if group == "admin" {
                    80
                } else if group == "moderator" {
                    50
                } else {
                    40
                };
                cmds.push(format!("lp group {group} setweight {weight}"));

                for perm in &catalog {
                    let granted = role.permissions.iter().any(|k| k == &perm.key);
                    let flag = if granted { "true" } else { "false" };
                    for node in &perm.nodes {
                        cmds.push(format!("lp group {group} permission set {node} {flag}"));
                    }
                }
            }

            let safe_prefix = role.prefix.replace('"', "");
            if safe_prefix.trim().is_empty() {
                cmds.push(format!("lp group {group} meta clear prefixes"));
            } else {
                cmds.push(format!(
                    "lp group {group} meta setprefix 100 \"{safe_prefix}\""
                ));
            }
        }
    }

    for assign in assignments {
        let Some(player) = sanitize_mc_username(&assign.username) else {
            continue;
        };
        if assign.is_owner {
            cmds.push(format!("op {player}"));
        } else {
            // Ensure non-owner roles never retain accidental full OP bypass
            cmds.push(format!("deop {player}"));
        }
        if luckperms_installed && !assign.role_slug.trim().is_empty() {
            cmds.push(format!(
                "lp user {player} parent set {}",
                assign.role_slug.trim()
            ));
        }
    }

    cmds
}
