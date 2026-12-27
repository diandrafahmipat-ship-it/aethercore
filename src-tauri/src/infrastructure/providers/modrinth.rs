use serde::Deserialize;

use crate::domain::error::{DomainError, DomainResult};
use crate::domain::mods::{AddonSource, RemoteAddon};
use crate::domain::server::ServerEngine;
use crate::infrastructure::providers::http::HttpClient;

#[derive(Deserialize)]
struct ModrinthSearchResp {
    hits: Vec<ModrinthHit>,
}

#[derive(Deserialize)]
struct ModrinthHit {
    project_id: String,
    slug: String,
    title: String,
    description: String,
    author: String,
    downloads: u64,
    icon_url: Option<String>,
    categories: Vec<String>,
}

#[derive(Deserialize)]
pub struct ModrinthVersion {
    pub id: String,
    pub version_number: String,
    pub files: Vec<ModrinthFile>,
    pub dependencies: Vec<ModrinthDependency>,
}

#[derive(Deserialize)]
pub struct ModrinthFile {
    pub url: String,
    pub filename: String,
    pub primary: bool,
    pub hashes: ModrinthHashes,
}

#[derive(Deserialize)]
pub struct ModrinthHashes {
    pub sha512: Option<String>,
    pub sha1: Option<String>,
}

#[derive(Deserialize)]
pub struct ModrinthDependency {
    pub project_id: Option<String>,
    pub dependency_type: String,
}

/// Searches Modrinth v2 API filtered automatically by server engine loader and Minecraft version.
pub async fn search_modrinth(
    http: &HttpClient,
    query: &str,
    engine: ServerEngine,
    mc_version: &str,
    limit: u32,
) -> DomainResult<Vec<RemoteAddon>> {
    let loader = engine.modrinth_loader();
    let project_type = if engine.supports_mods() {
        "mod"
    } else {
        "plugin"
    };

    let facets = format!(
        "[[\"categories:{loader}\"],[\"versions:{mc_version}\"],[\"project_type:{project_type}\"]]"
    );

    let mut url = url::Url::parse("https://api.modrinth.com/v2/search")
        .map_err(|e| DomainError::Network(format!("URL build error: {e}")))?;
    url.query_pairs_mut()
        .append_pair("query", query)
        .append_pair("facets", &facets)
        .append_pair("limit", &limit.clamp(1, 30).to_string());

    let resp: ModrinthSearchResp = http.get_json(url.as_str()).await?;

    Ok(resp
        .hits
        .into_iter()
        .map(|h| RemoteAddon {
            source: AddonSource::Modrinth,
            project_id: h.project_id,
            slug: h.slug,
            title: h.title,
            description: h.description,
            author: h.author,
            downloads: h.downloads,
            icon_url: h.icon_url,
            categories: h.categories,
            latest_version: None,
            download_url: None,
            filename: None,
            dependencies: Vec::new(),
        })
        .collect())
}

/// Resolves the newest compatible Modrinth file and required dependency project IDs for an engine + MC version.
pub async fn resolve_modrinth_latest_version(
    http: &HttpClient,
    project_id_or_slug: &str,
    engine: ServerEngine,
    mc_version: &str,
) -> DomainResult<(ModrinthVersion, ModrinthFile)> {
    let loaders_json = if engine.supports_plugins() {
        match engine {
            ServerEngine::Folia => "[\"folia\",\"paper\",\"purpur\",\"spigot\",\"bukkit\"]".to_string(),
            ServerEngine::Purpur => "[\"purpur\",\"paper\",\"spigot\",\"bukkit\"]".to_string(),
            ServerEngine::Paper => "[\"paper\",\"purpur\",\"spigot\",\"bukkit\"]".to_string(),
            _ => "[\"spigot\",\"bukkit\",\"paper\"]".to_string(),
        }
    } else {
        format!("[\"{}\"]", engine.modrinth_loader())
    };
    let versions_json = format!("[\"{mc_version}\"]");

    let mut url = url::Url::parse(&format!(
        "https://api.modrinth.com/v2/project/{project_id_or_slug}/version"
    ))
    .map_err(|e| DomainError::Network(format!("Invalid Modrinth URL: {e}")))?;
    url.query_pairs_mut()
        .append_pair("loaders", &loaders_json)
        .append_pair("game_versions", &versions_json);

    let mut versions: Vec<ModrinthVersion> = http.get_json(url.as_str()).await?;

    // Fallback: relax exact MC version filter if plugin is cross-version (e.g., ViaVersion / ViaBackwards / SkinsRestorer)
    if versions.is_empty() && engine.supports_plugins() {
        let mut fallback_url = url::Url::parse(&format!(
            "https://api.modrinth.com/v2/project/{project_id_or_slug}/version"
        ))
        .map_err(|e| DomainError::Network(format!("Invalid Modrinth URL: {e}")))?;
        fallback_url
            .query_pairs_mut()
            .append_pair("loaders", &loaders_json);
        versions = http.get_json(fallback_url.as_str()).await?;
    }

    let version = versions.into_iter().next().ok_or_else(|| {
        DomainError::NotFound(format!(
            "No Modrinth version found for {project_id_or_slug} ({}, {mc_version})",
            engine.modrinth_loader()
        ))
    })?;

    let primary_file = version
        .files
        .iter()
        .find(|f| f.primary)
        .or_else(|| version.files.first())
        .ok_or_else(|| {
            DomainError::NotFound(format!(
                "No downloadable file for Modrinth project {project_id_or_slug}"
            ))
        })?;

    let cloned_file = ModrinthFile {
        url: primary_file.url.clone(),
        filename: primary_file.filename.clone(),
        primary: primary_file.primary,
        hashes: ModrinthHashes {
            sha512: primary_file.hashes.sha512.clone(),
            sha1: primary_file.hashes.sha1.clone(),
        },
    };

    Ok((version, cloned_file))
}
