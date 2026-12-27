use serde::Deserialize;

use crate::domain::error::{DomainError, DomainResult};
use crate::domain::mods::{AddonSource, RemoteAddon, RemoteAddonVersion};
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
    #[serde(default)]
    latest_version: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ModrinthVersion {
    pub id: String,
    #[serde(default)]
    pub name: Option<String>,
    pub version_number: String,
    #[serde(default)]
    pub version_type: Option<String>,
    #[serde(default)]
    pub game_versions: Vec<String>,
    #[serde(default)]
    pub loaders: Vec<String>,
    #[serde(default)]
    pub date_published: Option<String>,
    pub files: Vec<ModrinthFile>,
    #[serde(default)]
    pub dependencies: Vec<ModrinthDependency>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ModrinthFile {
    pub url: String,
    pub filename: String,
    pub primary: bool,
    #[serde(default)]
    pub size: u64,
    pub hashes: ModrinthHashes,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ModrinthHashes {
    pub sha512: Option<String>,
    pub sha1: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ModrinthDependency {
    pub project_id: Option<String>,
    pub dependency_type: String,
}

fn loaders_json_for(engine: ServerEngine) -> String {
    if engine.supports_plugins() {
        match engine {
            ServerEngine::Folia => "[\"folia\",\"paper\",\"purpur\",\"spigot\",\"bukkit\"]".into(),
            ServerEngine::Purpur => "[\"purpur\",\"paper\",\"spigot\",\"bukkit\"]".into(),
            ServerEngine::Paper => "[\"paper\",\"purpur\",\"spigot\",\"bukkit\"]".into(),
            _ => "[\"spigot\",\"bukkit\",\"paper\"]".into(),
        }
    } else {
        format!("[\"{}\"]", engine.modrinth_loader())
    }
}

fn loader_facet_for(engine: ServerEngine) -> Vec<String> {
    if engine.supports_plugins() {
        match engine {
            ServerEngine::Folia => vec![
                "categories:folia".into(),
                "categories:paper".into(),
                "categories:purpur".into(),
                "categories:spigot".into(),
                "categories:bukkit".into(),
            ],
            ServerEngine::Purpur => vec![
                "categories:purpur".into(),
                "categories:paper".into(),
                "categories:spigot".into(),
                "categories:bukkit".into(),
            ],
            ServerEngine::Paper => vec![
                "categories:paper".into(),
                "categories:purpur".into(),
                "categories:spigot".into(),
                "categories:bukkit".into(),
            ],
            _ => vec![
                "categories:spigot".into(),
                "categories:bukkit".into(),
                "categories:paper".into(),
            ],
        }
    } else {
        vec![format!("categories:{}", engine.modrinth_loader())]
    }
}

/// Builds Modrinth search facets array cleanly (supports exact server version vs all versions + optional category).
pub fn build_modrinth_facets(
    engine: ServerEngine,
    mc_version: &str,
    exact_version_only: bool,
    category: Option<&str>,
) -> String {
    let project_type = if engine.supports_mods() {
        "mod"
    } else {
        "plugin"
    };

    let mut groups: Vec<Vec<String>> = vec![
        loader_facet_for(engine),
        vec![format!("project_type:{project_type}")],
    ];

    if exact_version_only && !mc_version.trim().is_empty() {
        groups.push(vec![format!("versions:{}", mc_version.trim())]);
    }

    if let Some(cat) = category.map(str::trim).filter(|c| !c.is_empty() && *c != "all") {
        groups.push(vec![format!("categories:{cat}")]);
    }

    serde_json::to_string(&groups).unwrap_or_else(|_| {
        format!(
            "[[\"categories:{}\"],[\"project_type:{project_type}\"]]",
            engine.modrinth_loader()
        )
    })
}

/// Searches Modrinth v2 API with optional empty query (trending/popular sorted by downloads),
/// exact-version toggle, category filter, and pagination offset.
#[allow(clippy::too_many_arguments)]
pub async fn search_modrinth(
    http: &HttpClient,
    query: &str,
    engine: ServerEngine,
    mc_version: &str,
    exact_version_only: bool,
    category: Option<&str>,
    offset: u32,
    limit: u32,
) -> DomainResult<Vec<RemoteAddon>> {
    let facets = build_modrinth_facets(engine, mc_version, exact_version_only, category);
    let trimmed = query.trim();

    let mut url = url::Url::parse("https://api.modrinth.com/v2/search")
        .map_err(|e| DomainError::Network(format!("URL build error: {e}")))?;
    {
        let mut qp = url.query_pairs_mut();
        if !trimmed.is_empty() {
            qp.append_pair("query", trimmed);
            qp.append_pair("index", "relevance");
        } else {
            qp.append_pair("index", "downloads");
        }
        qp.append_pair("facets", &facets)
            .append_pair("offset", &offset.to_string())
            .append_pair("limit", &limit.clamp(1, 50).to_string());
    }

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
            latest_version: h.latest_version,
            download_url: None,
            filename: None,
            dependencies: Vec::new(),
        })
        .collect())
}

/// Lists downloadable file versions for a Modrinth project, filtered by engine loader
/// and optionally restricted to the exact server Minecraft version.
pub async fn list_modrinth_versions(
    http: &HttpClient,
    project_id_or_slug: &str,
    engine: ServerEngine,
    mc_version: &str,
    exact_version_only: bool,
) -> DomainResult<Vec<RemoteAddonVersion>> {
    let loaders_json = loaders_json_for(engine);
    let mut url = url::Url::parse(&format!(
        "https://api.modrinth.com/v2/project/{project_id_or_slug}/version"
    ))
    .map_err(|e| DomainError::Network(format!("Invalid Modrinth URL: {e}")))?;

    {
        let mut qp = url.query_pairs_mut();
        qp.append_pair("loaders", &loaders_json);
        if exact_version_only && !mc_version.trim().is_empty() {
            qp.append_pair("game_versions", &format!("[\"{}\"]", mc_version.trim()));
        }
    }

    let versions: Vec<ModrinthVersion> = http.get_json(url.as_str()).await?;
    let mut out = Vec::new();
    for v in versions.into_iter().take(30) {
        if let Some(f) = v.files.iter().find(|f| f.primary).or_else(|| v.files.first()) {
            out.push(RemoteAddonVersion {
                version_id: v.id,
                version_number: v.version_number.clone(),
                name: v.name.unwrap_or_else(|| v.version_number.clone()),
                release_type: v.version_type.unwrap_or_else(|| "release".into()),
                game_versions: v.game_versions,
                loaders: v.loaders,
                filename: f.filename.clone(),
                download_url: f.url.clone(),
                size_bytes: f.size,
                date_published: v.date_published.unwrap_or_default(),
                sha256: None,
            });
        }
    }
    Ok(out)
}

/// Resolves a specific Modrinth version by its unique `version_id`.
pub async fn resolve_modrinth_version_by_id(
    http: &HttpClient,
    version_id: &str,
) -> DomainResult<(ModrinthVersion, ModrinthFile)> {
    let url = format!("https://api.modrinth.com/v2/version/{version_id}");
    let version: ModrinthVersion = http.get_json(&url).await?;
    let primary_file = version
        .files
        .iter()
        .find(|f| f.primary)
        .or_else(|| version.files.first())
        .cloned()
        .ok_or_else(|| {
            DomainError::NotFound(format!(
                "No downloadable file for Modrinth version {version_id}"
            ))
        })?;
    Ok((version, primary_file))
}

/// Picks the best Modrinth version from a candidate slice: ALWAYS prefers stable `release` builds
/// over bleeding-edge `beta`/`alpha` snapshots (prevents unstable SNAPSHOT protocol bugs like
/// ViaVersion 5.13.3-SNAPSHOT buffer issues on Paper 26.3).
pub fn pick_preferred_modrinth_version(versions: &[ModrinthVersion]) -> Option<ModrinthVersion> {
    versions
        .iter()
        .find(|v| v.version_type.as_deref() == Some("release"))
        .or_else(|| versions.first())
        .cloned()
}

/// Resolves the newest compatible STABLE Modrinth file and required dependency project IDs for an engine + MC version.
pub async fn resolve_modrinth_latest_version(
    http: &HttpClient,
    project_id_or_slug: &str,
    engine: ServerEngine,
    mc_version: &str,
) -> DomainResult<(ModrinthVersion, ModrinthFile)> {
    let loaders_json = loaders_json_for(engine);
    let versions_json = format!("[\"{mc_version}\"]");

    let mut url = url::Url::parse(&format!(
        "https://api.modrinth.com/v2/project/{project_id_or_slug}/version"
    ))
    .map_err(|e| DomainError::Network(format!("Invalid Modrinth URL: {e}")))?;
    url.query_pairs_mut()
        .append_pair("loaders", &loaders_json)
        .append_pair("game_versions", &versions_json);

    let versions: Vec<ModrinthVersion> = http.get_json(url.as_str()).await?;
    let mut chosen = versions
        .iter()
        .find(|v| v.version_type.as_deref() == Some("release"))
        .cloned();

    // If no STABLE release matched exact game_version (e.g. cross-version ViaVersion/ViaBackwards/ViaRewind
    // where newest builds on exact MC tag are beta SNAPSHOTs, or plugin doesn't tag the newest MC yet),
    // check loader-compatible STABLE releases first before falling back to beta snapshots!
    if chosen.is_none() && engine.supports_plugins() {
        let mut fallback_url = url::Url::parse(&format!(
            "https://api.modrinth.com/v2/project/{project_id_or_slug}/version"
        ))
        .map_err(|e| DomainError::Network(format!("Invalid Modrinth URL: {e}")))?;
        fallback_url
            .query_pairs_mut()
            .append_pair("loaders", &loaders_json);
        if let Ok(all_loader_versions) = http.get_json::<Vec<ModrinthVersion>>(fallback_url.as_str()).await {
            chosen = pick_preferred_modrinth_version(&all_loader_versions);
        }
    }

    let version = chosen
        .or_else(|| pick_preferred_modrinth_version(&versions))
        .ok_or_else(|| {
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
        .cloned()
        .ok_or_else(|| {
            DomainError::NotFound(format!(
                "No downloadable file for Modrinth project {project_id_or_slug}"
            ))
        })?;

    Ok((version, primary_file))
}
