use serde::Deserialize;

use crate::domain::error::{DomainError, DomainResult};
use crate::domain::mods::{AddonSource, RemoteAddon};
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
    downloads: std::collections::HashMap<String, HangarPlatformDownload>,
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

/// Searches PaperMC Hangar API for Paper/Purpur/Folia plugins.
pub async fn search_hangar(
    http: &HttpClient,
    query: &str,
    mc_version: &str,
    limit: u32,
) -> DomainResult<Vec<RemoteAddon>> {
    let mut url = url::Url::parse("https://hangar.papermc.io/api/v1/projects")
        .map_err(|e| DomainError::Network(format!("Invalid Hangar URL: {e}")))?;
    url.query_pairs_mut()
        .append_pair("q", query)
        .append_pair("platform", "PAPER")
        .append_pair("platformVersion", mc_version)
        .append_pair("limit", &limit.clamp(1, 25).to_string());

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

/// Resolves latest PAPER download artifact from PaperMC Hangar (`project_id` format: `owner/slug` or `slug`).
pub async fn resolve_hangar_latest(
    http: &HttpClient,
    project_id: &str,
) -> DomainResult<HangarDownloadArtifact> {
    let slug = project_id
        .split('/')
        .next_back()
        .unwrap_or(project_id);
    let url = format!(
        "https://hangar.papermc.io/api/v1/projects/{slug}/versions?platform=PAPER&limit=5"
    );
    let resp: HangarVersionsResp = http.get_json(&url).await?;

    for version in resp.result {
        if let Some(dl) = version.downloads.get("PAPER") {
            let download_url = dl
                .download_url
                .clone()
                .or_else(|| dl.external_url.clone());
            if let Some(u) = download_url {
                let filename = dl
                    .file_info
                    .as_ref()
                    .map(|f| f.name.clone())
                    .unwrap_or_else(|| format!("{slug}-{}.jar", version.name));
                let sha256 = dl.file_info.as_ref().and_then(|f| f.sha256_hash.clone());
                return Ok(HangarDownloadArtifact {
                    version_name: version.name,
                    download_url: u,
                    filename,
                    sha256,
                });
            }
        }
    }

    Err(DomainError::NotFound(format!(
        "No downloadable Paper artifact found on Hangar for {project_id}"
    )))
}
