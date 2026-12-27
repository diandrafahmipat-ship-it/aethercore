use serde::Deserialize;

use crate::domain::error::{DomainError, DomainResult};
use crate::domain::mods::{AddonSource, RemoteAddon, RemoteAddonVersion};
use crate::infrastructure::providers::http::HttpClient;

#[derive(Deserialize)]
struct HangarSearchResp {
    result: Vec<HangarProject>,
}

#[derive(Deserialize)]
struct HangarProject {
    name: String,
    namespace: HangarNamespace,
    description: Option<String>,
    stats: HangarStats,
    #[serde(rename = "avatarUrl")]
    avatar_url: Option<String>,
    category: Option<String>,
}

#[derive(Deserialize)]
struct HangarNamespace {
    owner: String,
    slug: String,
}

#[derive(Deserialize)]
struct HangarStats {
    downloads: u64,
}

#[derive(Deserialize)]
struct HangarVersionsResp {
    result: Vec<HangarVersion>,
}

#[derive(Deserialize)]
struct HangarVersion {
    name: String,
    #[serde(rename = "createdAt", default)]
    created_at: String,
    #[serde(default)]
    channel: Option<HangarChannel>,
    #[serde(rename = "platformDependencies", default)]
    platform_dependencies: std::collections::HashMap<String, Vec<String>>,
    downloads: std::collections::HashMap<String, HangarPlatformDownload>,
}

#[derive(Deserialize)]
struct HangarChannel {
    name: String,
}

#[derive(Deserialize)]
struct HangarPlatformDownload {
    #[serde(rename = "downloadUrl")]
    download_url: Option<String>,
    #[serde(rename = "externalUrl")]
    external_url: Option<String>,
    #[serde(rename = "fileInfo")]
    file_info: Option<HangarFileInfo>,
}

#[derive(Deserialize)]
struct HangarFileInfo {
    name: String,
    #[serde(rename = "sizeBytes", default)]
    size_bytes: u64,
    #[serde(rename = "sha256Hash")]
    sha256_hash: Option<String>,
}

#[derive(Debug, Clone)]
pub struct HangarDownloadArtifact {
    pub version_name: String,
    pub download_url: String,
    pub filename: String,
    pub sha256: Option<String>,
}

/// Searches or browses popular PaperMC Hangar plugins (supports empty query = top downloads,
/// exact server version toggle, category filter, and pagination offset).
pub async fn search_hangar(
    http: &HttpClient,
    query: &str,
    mc_version: &str,
    exact_version_only: bool,
    category: Option<&str>,
    offset: u32,
    limit: u32,
) -> DomainResult<Vec<RemoteAddon>> {
    let mut url = url::Url::parse("https://hangar.papermc.io/api/v1/projects")
        .map_err(|e| DomainError::Network(format!("Invalid Hangar URL: {e}")))?;

    let trimmed = query.trim();
    {
        let mut qp = url.query_pairs_mut();
        if !trimmed.is_empty() {
            qp.append_pair("q", trimmed);
        } else {
            qp.append_pair("sort", "-downloads");
        }
        qp.append_pair("platform", "PAPER");
        if exact_version_only && !mc_version.trim().is_empty() {
            qp.append_pair("platformVersion", mc_version.trim());
        }
        if let Some(cat) = category.map(str::trim).filter(|c| !c.is_empty() && *c != "all") {
            qp.append_pair("category", cat);
        }
        qp.append_pair("offset", &offset.to_string());
        qp.append_pair("limit", &limit.clamp(1, 25).to_string());
    }

    let resp: HangarSearchResp = http.get_json(url.as_str()).await?;
    Ok(resp
        .result
        .into_iter()
        .map(|p| RemoteAddon {
            source: AddonSource::Hangar,
            project_id: format!("{}/{}", p.namespace.owner, p.namespace.slug),
            slug: p.namespace.slug,
            title: p.name,
            description: p.description.unwrap_or_default(),
            author: p.namespace.owner,
            downloads: p.stats.downloads,
            icon_url: p.avatar_url,
            categories: p.category.into_iter().collect(),
            latest_version: None,
            download_url: None,
            filename: None,
            dependencies: Vec::new(),
        })
        .collect())
}

/// Lists downloadable Paper versions for a Hangar project.
pub async fn list_hangar_versions(
    http: &HttpClient,
    project_id: &str,
    mc_version: &str,
    exact_version_only: bool,
) -> DomainResult<Vec<RemoteAddonVersion>> {
    let slug = project_id.split('/').next_back().unwrap_or(project_id);
    let mut url = url::Url::parse(&format!(
        "https://hangar.papermc.io/api/v1/projects/{slug}/versions"
    ))
    .map_err(|e| DomainError::Network(format!("Invalid Hangar versions URL: {e}")))?;
    {
        let mut qp = url.query_pairs_mut();
        qp.append_pair("platform", "PAPER");
        if exact_version_only && !mc_version.trim().is_empty() {
            qp.append_pair("platformVersion", mc_version.trim());
        }
        qp.append_pair("limit", "25");
    }

    let resp: HangarVersionsResp = http.get_json(url.as_str()).await?;
    let mut out = Vec::new();
    for version in resp.result {
        if let Some(dl) = version.downloads.get("PAPER") {
            let Some(download_url) = dl
                .download_url
                .clone()
                .or_else(|| dl.external_url.clone())
            else {
                continue;
            };
            let filename = dl
                .file_info
                .as_ref()
                .map(|f| f.name.clone())
                .unwrap_or_else(|| format!("{slug}-{}.jar", version.name));
            let size_bytes = dl.file_info.as_ref().map(|f| f.size_bytes).unwrap_or(0);
            let sha256 = dl.file_info.as_ref().and_then(|f| f.sha256_hash.clone());
            let release_type = version
                .channel
                .map(|c| c.name.to_ascii_lowercase())
                .unwrap_or_else(|| "release".into());
            let game_versions = version
                .platform_dependencies
                .get("PAPER")
                .cloned()
                .unwrap_or_default();
            out.push(RemoteAddonVersion {
                version_id: version.name.clone(),
                version_number: version.name.clone(),
                name: format!("{slug} {}", version.name),
                release_type,
                game_versions,
                loaders: vec!["paper".into()],
                filename,
                download_url,
                size_bytes,
                date_published: version.created_at,
                sha256,
            });
        }
    }
    Ok(out)
}

/// Resolves latest PAPER download artifact from PaperMC Hangar (`project_id` format: `owner/slug` or `slug`).
pub async fn resolve_hangar_latest(
    http: &HttpClient,
    project_id: &str,
) -> DomainResult<HangarDownloadArtifact> {
    let versions = list_hangar_versions(http, project_id, "", false).await?;
    let chosen = versions
        .iter()
        .find(|v| v.release_type == "release")
        .or_else(|| versions.first())
        .cloned()
        .ok_or_else(|| {
            DomainError::NotFound(format!(
                "No downloadable Paper artifact found on Hangar for {project_id}"
            ))
        })?;

    Ok(HangarDownloadArtifact {
        version_name: chosen.version_number,
        download_url: chosen.download_url,
        filename: chosen.filename,
        sha256: chosen.sha256,
    })
}
