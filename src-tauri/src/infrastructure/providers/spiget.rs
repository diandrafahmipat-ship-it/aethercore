use serde::Deserialize;

use crate::domain::error::{DomainError, DomainResult};
use crate::domain::mods::{AddonSource, RemoteAddon, RemoteAddonVersion};
use crate::infrastructure::providers::http::HttpClient;

#[derive(Deserialize)]
struct SpigetResource {
    id: u64,
    name: String,
    #[serde(default)]
    tag: String,
    #[serde(default)]
    downloads: u64,
    #[serde(default)]
    icon: Option<SpigetIcon>,
    #[serde(default)]
    author: Option<SpigetAuthor>,
    #[serde(default, rename = "testedVersions")]
    tested_versions: Vec<String>,
    #[serde(default)]
    file: Option<SpigetFileInfo>,
    #[serde(default)]
    external: bool,
}

#[derive(Deserialize)]
struct SpigetIcon {
    #[serde(default)]
    url: String,
}

#[derive(Deserialize)]
struct SpigetAuthor {
    id: u64,
}

#[derive(Deserialize)]
struct SpigetFileInfo {
    #[serde(rename = "type", default)]
    file_type: String,
    #[serde(default)]
    size: f64,
    #[serde(rename = "sizeUnit", default)]
    size_unit: String,
}

#[derive(Deserialize)]
struct SpigetVersion {
    id: u64,
    name: String,
    #[serde(default, rename = "releaseDate")]
    release_date: i64,
}

fn resolve_spiget_icon(icon: Option<SpigetIcon>) -> Option<String> {
    let raw = icon?.url;
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        Some(trimmed.to_string())
    } else {
        Some(format!("https://www.spigotmc.org/{}", trimmed.trim_start_matches('/')))
    }
}

fn estimate_size_bytes(file: Option<&SpigetFileInfo>) -> u64 {
    let Some(f) = file else {
        return 0;
    };
    let mult = match f.size_unit.trim().to_ascii_uppercase().as_str() {
        "GB" => 1024.0 * 1024.0 * 1024.0,
        "MB" => 1024.0 * 1024.0,
        "KB" => 1024.0,
        _ => 1.0,
    };
    (f.size.max(0.0) * mult) as u64
}

fn matches_mc_version_prefix(tested: &[String], mc_version: &str) -> bool {
    if tested.is_empty() {
        return false;
    }
    let target = mc_version.trim();
    let major_minor = target
        .split('.')
        .take(2)
        .collect::<Vec<_>>()
        .join(".");
    tested.iter().any(|v| v == target || v == &major_minor)
}

/// Searches or browses popular free SpigotMC / Paper plugins via the Spiget v2 API.
pub async fn search_spiget(
    http: &HttpClient,
    query: &str,
    mc_version: &str,
    exact_version_only: bool,
    offset: u32,
    limit: u32,
) -> DomainResult<Vec<RemoteAddon>> {
    let page_size = limit.clamp(1, 30);
    let page = (offset / page_size) + 1;
    let trimmed = query.trim();

    let url = if trimmed.is_empty() {
        format!(
            "https://api.spiget.org/v2/resources/free?size={page_size}&page={page}&sort=-downloads&fields=id,name,tag,downloads,icon,author,testedVersions,file,external"
        )
    } else {
        let encoded = url::form_urlencoded::byte_serialize(trimmed.as_bytes()).collect::<String>();
        format!(
            "https://api.spiget.org/v2/search/resources/{encoded}?field=name&size={page_size}&page={page}&sort=-downloads&fields=id,name,tag,downloads,icon,author,testedVersions,file,external"
        )
    };

    let resources: Vec<SpigetResource> = match http.get_json(&url).await {
        Ok(list) => list,
        Err(_) if !trimmed.is_empty() => Vec::new(),
        Err(e) => return Err(e),
    };

    Ok(resources
        .into_iter()
        .filter(|r| !r.external)
        .filter(|r| {
            r.file
                .as_ref()
                .map(|f| f.file_type.eq_ignore_ascii_case(".jar") || f.file_type.is_empty())
                .unwrap_or(true)
        })
        .filter(|r| !exact_version_only || matches_mc_version_prefix(&r.tested_versions, mc_version))
        .map(|r| {
            let pid = r.id.to_string();
            let slug = r
                .name
                .chars()
                .map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' })
                .collect::<String>();
            let author = r
                .author
                .map(|a| format!("Spigot #{}", a.id))
                .unwrap_or_else(|| "SpigotMC".into());
            RemoteAddon {
                source: AddonSource::Spiget,
                project_id: pid.clone(),
                slug,
                title: r.name,
                description: r.tag,
                author,
                downloads: r.downloads,
                icon_url: resolve_spiget_icon(r.icon),
                categories: r.tested_versions,
                latest_version: None,
                download_url: Some(format!(
                    "https://api.spiget.org/v2/resources/{pid}/download"
                )),
                filename: Some(format!("spiget-{pid}.jar")),
                dependencies: Vec::new(),
            }
        })
        .collect())
}

/// Lists versions for a SpigotMC resource via Spiget v2 API.
pub async fn list_spiget_versions(
    http: &HttpClient,
    resource_id: &str,
    title: &str,
) -> DomainResult<Vec<RemoteAddonVersion>> {
    let id_clean = resource_id.trim();
    let meta_url = format!(
        "https://api.spiget.org/v2/resources/{id_clean}?fields=id,name,testedVersions,file"
    );
    let meta: SpigetResource = http.get_json(&meta_url).await?;
    let size_bytes = estimate_size_bytes(meta.file.as_ref());

    let ver_url = format!(
        "https://api.spiget.org/v2/resources/{id_clean}/versions?size=20&sort=-releaseDate"
    );
    let versions: Vec<SpigetVersion> = http.get_json(&ver_url).await.unwrap_or_default();

    let safe_base: String = title
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .take(36)
        .collect();
    let base_name = if safe_base.is_empty() {
        format!("spigot-{id_clean}")
    } else {
        safe_base
    };

    if versions.is_empty() {
        return Ok(vec![RemoteAddonVersion {
            version_id: "latest".into(),
            version_number: "latest".into(),
            name: format!("{title} (Latest)"),
            release_type: "release".into(),
            game_versions: meta.tested_versions,
            loaders: vec!["paper".into(), "spigot".into()],
            filename: format!("{base_name}.jar"),
            download_url: format!("https://api.spiget.org/v2/resources/{id_clean}/download"),
            size_bytes,
            date_published: String::new(),
            sha256: None,
        }]);
    }

    Ok(versions
        .into_iter()
        .map(|v| {
            let safe_ver: String = v
                .name
                .chars()
                .filter(|c| c.is_ascii_alphanumeric() || matches!(*c, '.' | '-' | '_'))
                .take(24)
                .collect();
            let date_published = chrono::DateTime::from_timestamp(v.release_date, 0)
                .map(|dt| dt.to_rfc3339())
                .unwrap_or_default();
            RemoteAddonVersion {
                version_id: v.id.to_string(),
                version_number: v.name.clone(),
                name: format!("{} {}", title, v.name),
                release_type: "release".into(),
                game_versions: meta.tested_versions.clone(),
                loaders: vec!["paper".into(), "spigot".into()],
                filename: format!("{base_name}-{safe_ver}.jar"),
                download_url: format!(
                    "https://api.spiget.org/v2/resources/{id_clean}/versions/{}/download",
                    v.id
                ),
                size_bytes,
                date_published,
                sha256: None,
            }
        })
        .collect())
}

/// Resolves direct `.jar` download metadata for a Spiget resource.
pub async fn resolve_spiget_latest(
    http: &HttpClient,
    resource_id: &str,
    title: &str,
) -> DomainResult<(String, String, String)> {
    let versions = list_spiget_versions(http, resource_id, title).await?;
    let first = versions.into_iter().next().ok_or_else(|| {
        DomainError::NotFound(format!("No downloadable Spiget artifact for {resource_id}"))
    })?;
    // Use the latest canonical resource download endpoint for reliability across Spiget mirrors
    let url = format!(
        "https://api.spiget.org/v2/resources/{}/download",
        resource_id.trim()
    );
    Ok((first.version_number, first.filename, url))
}
