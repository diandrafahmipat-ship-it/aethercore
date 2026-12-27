use std::path::Path;
use std::time::{Duration, Instant};

use futures_util::StreamExt;
use reqwest::Client;
use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;

use crate::domain::error::{DomainError, DomainResult};

const USER_AGENT: &str = "AetherCore/1.0.3 (https://github.com/diandrafahmipat-ship-it/aethercore)";
const PROGRESS_THROTTLE: Duration = Duration::from_millis(120);

/// Shared async HTTP client with throttled streaming download, speed reporting, and SHA256 verification.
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
            .pool_max_idle_per_host(8)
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
    /// and emitting throttled `(downloaded, total)` callbacks (~8 Hz) to avoid flooding IPC.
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
        self.download_file_with_speed(url, dest_path, expected_sha256, |dl, total, _bps| {
            on_progress(dl, total);
        })
        .await
    }

    /// Downloads a remote file atomically while reporting `(downloaded_bytes, total_bytes, speed_bps)`.
    pub async fn download_file_with_speed<F>(
        &self,
        url: &str,
        dest_path: &Path,
        expected_sha256: Option<&str>,
        mut on_progress: F,
    ) -> DomainResult<String>
    where
        F: FnMut(u64, Option<u64>, u64),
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
        let started = Instant::now();
        let mut last_emit = Instant::now() - PROGRESS_THROTTLE;
        let mut stream = resp.bytes_stream();

        while let Some(chunk_res) = stream.next().await {
            let chunk = chunk_res
                .map_err(|e| DomainError::Network(format!("Stream read error on {url}: {e}")))?;
            hasher.update(&chunk);
            file.write_all(&chunk).await?;
            downloaded = downloaded.saturating_add(chunk.len() as u64);

            if last_emit.elapsed() >= PROGRESS_THROTTLE {
                let elapsed = started.elapsed().as_secs_f64().max(0.05);
                let speed_bps = (downloaded as f64 / elapsed) as u64;
                on_progress(downloaded, total_size, speed_bps);
                last_emit = Instant::now();
            }
        }

        file.flush().await?;
        drop(file);

        let elapsed = started.elapsed().as_secs_f64().max(0.05);
        let final_speed = (downloaded as f64 / elapsed) as u64;
        on_progress(downloaded, total_size.or(Some(downloaded)), final_speed);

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
