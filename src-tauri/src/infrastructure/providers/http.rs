use std::path::Path;
use std::time::Duration;

use futures_util::StreamExt;
use reqwest::Client;
use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;

use crate::domain::error::{DomainError, DomainResult};

const USER_AGENT: &str = "AetherCore/1.0.0 (https://github.com/aethercore-studio/aethercore)";

/// Shared async HTTP client with streaming download and SHA256 verification.
#[derive(Clone)]
pub struct HttpClient {
    client: Client,
}

impl HttpClient {
    pub fn new() -> DomainResult<Self> {
        let client = Client::builder()
            .user_agent(USER_AGENT)
            .connect_timeout(Duration::from_secs(20))
            .timeout(Duration::from_secs(600))
            .build()
            .map_err(|e| DomainError::Network(format!("Failed building HTTP client: {e}")))?;
        Ok(Self { client })
    }

    pub fn inner(&self) -> &Client {
        &self.client
    }

    pub async fn get_json<T: serde::de::DeserializeOwned>(&self, url: &str) -> DomainResult<T> {
        let resp = self
            .client
            .get(url)
            .send()
            .await
            .map_err(|e| DomainError::Network(format!("GET {url} failed: {e}")))?;

        if !resp.status().is_success() {
            return Err(DomainError::Network(format!(
                "GET {url} returned HTTP {}",
                resp.status()
            )));
        }

        resp.json::<T>()
            .await
            .map_err(|e| DomainError::Network(format!("Invalid JSON from {url}: {e}")))
    }

    /// Downloads a remote file atomically (via `.part` temp file), computing SHA256 on the fly
    /// and verifying it when `expected_sha256` is provided.
    pub async fn download_file<F>(
        &self,
        url: &str,
        dest_path: &Path,
        expected_sha256: Option<&str>,
        mut on_progress: F,
    ) -> DomainResult<String>
    where
        F: FnMut(u64, Option<u64>),
    {
        if let Some(parent) = dest_path.parent() {
            tokio::fs::create_dir_all(parent).await?;
        }

        let resp = self
            .client
            .get(url)
            .send()
            .await
            .map_err(|e| DomainError::Network(format!("Download request {url} failed: {e}")))?;

        if !resp.status().is_success() {
            return Err(DomainError::Network(format!(
                "Download {url} returned HTTP {}",
                resp.status()
            )));
        }

        let total_size = resp.content_length();
        let part_path = dest_path.with_extension(format!(
            "{}.part",
            dest_path
                .extension()
                .and_then(|s| s.to_str())
                .unwrap_or("tmp")
        ));

        let mut file = tokio::fs::File::create(&part_path).await?;
        let mut hasher = Sha256::new();
        let mut downloaded: u64 = 0;
        let mut stream = resp.bytes_stream();

        while let Some(chunk_res) = stream.next().await {
            let chunk = chunk_res
                .map_err(|e| DomainError::Network(format!("Stream read error on {url}: {e}")))?;
            hasher.update(&chunk);
            file.write_all(&chunk).await?;
            downloaded = downloaded.saturating_add(chunk.len() as u64);
            on_progress(downloaded, total_size);
        }

        file.flush().await?;
        drop(file);

        let actual_sha256 = hex::encode(hasher.finalize());
        if let Some(expected) = expected_sha256 {
            if !expected.eq_ignore_ascii_case(&actual_sha256) {
                let _ = tokio::fs::remove_file(&part_path).await;
                return Err(DomainError::Security(format!(
                    "SHA256 mismatch for {url}: expected {expected}, got {actual_sha256}"
                )));
            }
        }

        tokio::fs::rename(&part_path, dest_path).await?;
        Ok(actual_sha256)
    }
}
