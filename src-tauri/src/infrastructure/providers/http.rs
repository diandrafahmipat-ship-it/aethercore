use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use futures_util::StreamExt;
use reqwest::header::{ACCEPT_RANGES, CONTENT_LENGTH, RANGE};
use reqwest::{Client, StatusCode};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::task::JoinSet;

use crate::domain::error::{DomainError, DomainResult};

const USER_AGENT: &str = "AetherCore/1.0.5 (https://github.com/diandrafahmipat-ship-it/aethercore)";
const PROGRESS_THROTTLE: Duration = Duration::from_millis(120);
const PARALLEL_THRESHOLD_BYTES: u64 = 4 * 1024 * 1024; // 4 MiB
const PARALLEL_STREAMS: usize = 6;
const MAX_CHUNK_RETRIES: usize = 4;

/// Shared async HTTP client with multi-connection HTTP Range acceleration (6 parallel TCP streams),
/// automatic chunk resume, sliding-window speed calculation, and streaming SHA256 verification.
#[derive(Clone)]
pub struct HttpClient {
    client: Client,
    /// Dedicated HTTP/1.1 client so parallel range workers open genuinely separate TCP sockets,
    /// bypassing ISP per-TCP-flow bandwidth caps that otherwise bottleneck HTTP/2 multiplexing.
    range_client: Client,
}

impl HttpClient {
    pub fn new() -> DomainResult<Self> {
        let client = Client::builder()
            .user_agent(USER_AGENT)
            .connect_timeout(Duration::from_secs(20))
            .read_timeout(Duration::from_secs(35))
            .pool_max_idle_per_host(8)
            .build()
            .map_err(|e| DomainError::Network(format!("Failed building HTTP client: {e}")))?;

        let range_client = Client::builder()
            .user_agent(USER_AGENT)
            .http1_only()
            .connect_timeout(Duration::from_secs(20))
            .read_timeout(Duration::from_secs(30))
            .pool_max_idle_per_host(PARALLEL_STREAMS + 2)
            .build()
            .map_err(|e| DomainError::Network(format!("Failed building Range HTTP client: {e}")))?;

        Ok(Self {
            client,
            range_client,
        })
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
    /// Automatically engages 6-stream parallel HTTP Range acceleration for files >= 4 MiB when
    /// supported by the origin/CDN, with per-chunk auto-resume and SHA256 integrity verification.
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

        // Probe origin/CDN via HEAD to resolve final redirected URL, size, and byte-range support
        if let Some((final_url, total_size)) = self.probe_range_capability(url).await {
            if total_size >= PARALLEL_THRESHOLD_BYTES {
                match self
                    .download_parallel_ranges(
                        &final_url,
                        total_size,
                        dest_path,
                        expected_sha256,
                        &mut on_progress,
                    )
                    .await
                {
                    Ok(sha) => return Ok(sha),
                    Err(DomainError::Security(msg)) => return Err(DomainError::Security(msg)),
                    Err(err) => {
                        tracing::warn!(
                            "Parallel range download fell back to single-stream for {url}: {err}"
                        );
                    }
                }
            }
        }

        self.download_single_stream(url, dest_path, expected_sha256, &mut on_progress)
            .await
    }

    async fn probe_range_capability(&self, url: &str) -> Option<(String, u64)> {
        let resp = self.client.head(url).send().await.ok()?;
        if !resp.status().is_success() {
            return None;
        }
        let accepts_bytes = resp
            .headers()
            .get(ACCEPT_RANGES)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.eq_ignore_ascii_case("bytes"));
        if !accepts_bytes {
            return None;
        }
        let total_size = resp
            .headers()
            .get(CONTENT_LENGTH)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.parse::<u64>().ok())?;
        let final_url = resp.url().to_string();
        Some((final_url, total_size))
    }

    async fn download_parallel_ranges<F>(
        &self,
        final_url: &str,
        total_size: u64,
        dest_path: &Path,
        expected_sha256: Option<&str>,
        on_progress: &mut F,
    ) -> DomainResult<String>
    where
        F: FnMut(u64, Option<u64>, u64),
    {
        let ranges = split_byte_ranges(total_size, PARALLEL_STREAMS);
        let chunk_paths: Vec<PathBuf> = (0..ranges.len())
            .map(|idx| chunk_part_path(dest_path, idx))
            .collect();

        let shared_downloaded = Arc::new(AtomicU64::new(0));
        let mut join_set: JoinSet<DomainResult<()>> = JoinSet::new();

        for (idx, (start, end)) in ranges.into_iter().enumerate() {
            let client = self.range_client.clone();
            let url = final_url.to_string();
            let path = chunk_paths[idx].clone();
            let counter = Arc::clone(&shared_downloaded);
            join_set.spawn(async move {
                download_chunk_with_resume(&client, &url, &path, start, end, counter).await
            });
        }

        let mut speed_meter = SlidingSpeedMeter::new();
        let mut ticker = tokio::time::interval(PROGRESS_THROTTLE);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

        let mut first_err: Option<DomainError> = None;
        while !join_set.is_empty() {
            tokio::select! {
                _ = ticker.tick() => {
                    let dl = shared_downloaded.load(Ordering::Relaxed).min(total_size);
                    let bps = speed_meter.sample(dl);
                    on_progress(dl, Some(total_size), bps);
                }
                joined = join_set.join_next() => {
                    match joined {
                        Some(Ok(Ok(()))) => {}
                        Some(Ok(Err(e))) => {
                            if first_err.is_none() {
                                first_err = Some(e);
                            }
                            join_set.abort_all();
                            break;
                        }
                        Some(Err(e)) => {
                            if first_err.is_none() {
                                first_err = Some(DomainError::Network(format!("Chunk worker failed: {e}")));
                            }
                            join_set.abort_all();
                            break;
                        }
                        None => break,
                    }
                }
            }
        }

        if let Some(err) = first_err {
            // Preserve valid partial chunk files on network failure so the next retry resumes!
            return Err(err);
        }

        let final_dl = shared_downloaded.load(Ordering::Relaxed).min(total_size);
        let final_bps = speed_meter.sample(final_dl);
        on_progress(total_size, Some(total_size), final_bps);

        // Merge chunks sequentially into `.part` while streaming SHA256 verification
        let part_path = single_part_path(dest_path);
        let mut out_file = tokio::fs::File::create(&part_path).await?;
        let mut hasher = Sha256::new();
        let mut buf = vec![0u8; 256 * 1024];
        let mut merged_bytes: u64 = 0;

        for path in &chunk_paths {
            let mut chunk_file = tokio::fs::File::open(path).await?;
            loop {
                let n = chunk_file.read(&mut buf).await?;
                if n == 0 {
                    break;
                }
                hasher.update(&buf[..n]);
                out_file.write_all(&buf[..n]).await?;
                merged_bytes = merged_bytes.saturating_add(n as u64);
            }
        }

        out_file.flush().await?;
        drop(out_file);

        if merged_bytes != total_size {
            cleanup_paths(&chunk_paths).await;
            let _ = tokio::fs::remove_file(&part_path).await;
            return Err(DomainError::Network(format!(
                "Merged download size mismatch: expected {total_size} bytes, got {merged_bytes}"
            )));
        }

        let actual_sha256 = hex::encode(hasher.finalize());
        if let Some(expected) = expected_sha256 {
            if !expected.eq_ignore_ascii_case(&actual_sha256) {
                cleanup_paths(&chunk_paths).await;
                let _ = tokio::fs::remove_file(&part_path).await;
                return Err(DomainError::Security(format!(
                    "SHA256 mismatch for {final_url}: expected {expected}, got {actual_sha256}"
                )));
            }
        }

        cleanup_paths(&chunk_paths).await;
        tokio::fs::rename(&part_path, dest_path).await?;
        Ok(actual_sha256)
    }

    async fn download_single_stream<F>(
        &self,
        url: &str,
        dest_path: &Path,
        expected_sha256: Option<&str>,
        on_progress: &mut F,
    ) -> DomainResult<String>
    where
        F: FnMut(u64, Option<u64>, u64),
    {
        let part_path = single_part_path(dest_path);
        let mut last_err: Option<DomainError> = None;

        for attempt in 0..3 {
            let resp = match self.client.get(url).send().await {
                Ok(r) => r,
                Err(e) => {
                    last_err = Some(DomainError::Network(format!(
                        "Download request {url} failed: {e}"
                    )));
                    tokio::time::sleep(Duration::from_millis(600 * (attempt as u64 + 1))).await;
                    continue;
                }
            };

            if !resp.status().is_success() {
                return Err(DomainError::Network(format!(
                    "Download {url} returned HTTP {}",
                    resp.status()
                )));
            }

            let total_size = resp.content_length();
            let mut file = tokio::fs::File::create(&part_path).await?;
            let mut hasher = Sha256::new();
            let mut downloaded: u64 = 0;
            let mut speed_meter = SlidingSpeedMeter::new();
            let mut last_emit = Instant::now() - PROGRESS_THROTTLE;
            let mut stream = resp.bytes_stream();
            let mut stream_failed = false;

            while let Some(chunk_res) = stream.next().await {
                match chunk_res {
                    Ok(chunk) => {
                        hasher.update(&chunk);
                        file.write_all(&chunk).await?;
                        downloaded = downloaded.saturating_add(chunk.len() as u64);

                        if last_emit.elapsed() >= PROGRESS_THROTTLE {
                            let speed_bps = speed_meter.sample(downloaded);
                            on_progress(downloaded, total_size, speed_bps);
                            last_emit = Instant::now();
                        }
                    }
                    Err(e) => {
                        last_err = Some(DomainError::Network(format!(
                            "Stream read error on {url}: {e}"
                        )));
                        stream_failed = true;
                        break;
                    }
                }
            }

            if stream_failed {
                drop(file);
                tokio::time::sleep(Duration::from_millis(800 * (attempt as u64 + 1))).await;
                continue;
            }

            file.flush().await?;
            drop(file);

            let final_speed = speed_meter.sample(downloaded);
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
            return Ok(actual_sha256);
        }

        let _ = tokio::fs::remove_file(&part_path).await;
        Err(last_err.unwrap_or_else(|| DomainError::Network(format!("Download failed for {url}"))))
    }
}

/// Splits `total_size` bytes into `parts` contiguous inclusive `(start, end)` byte ranges.
pub fn split_byte_ranges(total_size: u64, parts: usize) -> Vec<(u64, u64)> {
    if total_size == 0 {
        return Vec::new();
    }
    let count = parts.max(1).min(total_size as usize) as u64;
    let base = total_size / count;
    let rem = total_size % count;
    let mut ranges = Vec::with_capacity(count as usize);
    let mut offset = 0u64;
    for i in 0..count {
        let len = base + u64::from(i < rem);
        let end = offset + len - 1;
        ranges.push((offset, end));
        offset = end + 1;
    }
    ranges
}

async fn download_chunk_with_resume(
    client: &Client,
    url: &str,
    chunk_path: &Path,
    start: u64,
    end: u64,
    counter: Arc<AtomicU64>,
) -> DomainResult<()> {
    let expected_len = end - start + 1;

    // Check if an earlier interrupted attempt already saved part (or all) of this chunk
    let mut existing_len = tokio::fs::metadata(chunk_path)
        .await
        .map(|m| m.len())
        .unwrap_or(0);
    if existing_len > expected_len {
        let _ = tokio::fs::remove_file(chunk_path).await;
        existing_len = 0;
    }
    if existing_len > 0 {
        counter.fetch_add(existing_len, Ordering::Relaxed);
    }
    if existing_len == expected_len {
        return Ok(());
    }

    let mut current_offset = start + existing_len;
    let mut last_err: Option<DomainError> = None;

    for attempt in 0..MAX_CHUNK_RETRIES {
        let range_header = format!("bytes={current_offset}-{end}");
        let resp = match client.get(url).header(RANGE, &range_header).send().await {
            Ok(r) => r,
            Err(e) => {
                last_err = Some(DomainError::Network(format!(
                    "Range request ({range_header}) failed: {e}"
                )));
                tokio::time::sleep(Duration::from_millis(500 * (attempt as u64 + 1))).await;
                continue;
            }
        };

        if resp.status() != StatusCode::PARTIAL_CONTENT {
            return Err(DomainError::Network(format!(
                "Origin ignored Range header ({range_header}): HTTP {}",
                resp.status()
            )));
        }

        let mut file = tokio::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(chunk_path)
            .await?;

        let mut stream = resp.bytes_stream();
        let mut chunk_failed = false;

        while let Some(item) = stream.next().await {
            match item {
                Ok(bytes) => {
                    let remaining = (end + 1).saturating_sub(current_offset) as usize;
                    let take = bytes.len().min(remaining);
                    if take > 0 {
                        file.write_all(&bytes[..take]).await?;
                        current_offset = current_offset.saturating_add(take as u64);
                        counter.fetch_add(take as u64, Ordering::Relaxed);
                    }
                    if current_offset > end {
                        break;
                    }
                }
                Err(e) => {
                    last_err = Some(DomainError::Network(format!(
                        "Chunk stream interrupted at {current_offset}: {e}"
                    )));
                    chunk_failed = true;
                    break;
                }
            }
        }

        file.flush().await?;
        drop(file);

        if !chunk_failed && current_offset > end {
            return Ok(());
        }

        tokio::time::sleep(Duration::from_millis(600 * (attempt as u64 + 1))).await;
    }

    Err(last_err.unwrap_or_else(|| {
        DomainError::Network(format!("Chunk {start}-{end} incomplete after retries"))
    }))
}

/// Computes responsive sliding-window throughput (last ~2.5s) instead of lagging lifetime average.
struct SlidingSpeedMeter {
    samples: VecDeque<(Instant, u64)>,
}

impl SlidingSpeedMeter {
    fn new() -> Self {
        let mut samples = VecDeque::with_capacity(32);
        samples.push_back((Instant::now(), 0));
        Self { samples }
    }

    fn sample(&mut self, bytes: u64) -> u64 {
        let now = Instant::now();
        self.samples.push_back((now, bytes));
        while self.samples.len() > 2 {
            if let Some((ts, _)) = self.samples.front() {
                if now.duration_since(*ts) > Duration::from_millis(2500) {
                    self.samples.pop_front();
                    continue;
                }
            }
            break;
        }
        if let Some((oldest_ts, oldest_bytes)) = self.samples.front() {
            let dt = now.duration_since(*oldest_ts).as_secs_f64();
            if dt >= 0.08 {
                let delta = bytes.saturating_sub(*oldest_bytes);
                return (delta as f64 / dt) as u64;
            }
        }
        0
    }
}

fn single_part_path(dest_path: &Path) -> PathBuf {
    dest_path.with_extension(format!(
        "{}.part",
        dest_path
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("tmp")
    ))
}

fn chunk_part_path(dest_path: &Path, idx: usize) -> PathBuf {
    let fname = dest_path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("download");
    dest_path.with_file_name(format!("{fname}.chunk.{idx}"))
}

async fn cleanup_paths(paths: &[PathBuf]) {
    for p in paths {
        let _ = tokio::fs::remove_file(p).await;
    }
}
