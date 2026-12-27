use std::path::Path;
use std::time::Duration;

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use chrono::{DateTime, Utc};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use crate::domain::backup::CloudBackupItem;
use crate::domain::error::{DomainError, DomainResult};
use crate::domain::ports::SecretStore;
use crate::infrastructure::providers::http::HttpClient;

const GDRIVE_TOKEN_KEY: &str = "gdrive_oauth_tokens";
const CHUNK_SIZE_BYTES: usize = 8 * 1024 * 1024; // 8 MiB (multiple of 256 KiB required by Google Drive)

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OAuthTokenBundle {
    pub access_token: String,
    pub refresh_token: Option<String>,
    pub expires_at: DateTime<Utc>,
    pub client_id: String,
}

#[derive(Debug, Clone)]
pub struct PkceAuthSession {
    pub auth_url: String,
    pub redirect_uri: String,
    pub code_verifier: String,
    pub state: String,
}

#[derive(Deserialize)]
struct TokenExchangeResponse {
    access_token: String,
    refresh_token: Option<String>,
    expires_in: Option<i64>,
}

#[derive(Deserialize)]
struct DriveAboutResponse {
    user: Option<DriveUser>,
}

#[derive(Deserialize)]
struct DriveUser {
    #[serde(rename = "emailAddress")]
    email_address: Option<String>,
}

#[derive(Deserialize)]
struct DriveFileList {
    files: Vec<DriveFileEntry>,
}

#[derive(Deserialize)]
struct DriveFileEntry {
    id: String,
    name: String,
    size: Option<String>,
    #[serde(rename = "createdTime")]
    created_time: Option<String>,
}

/// Generates PKCE verifier/challenge and starts a localhost loopback listener for Google OAuth 2.0.
pub async fn begin_pkce_oauth_flow(
    client_id: &str,
) -> DomainResult<(PkceAuthSession, TcpListener)> {
    let trimmed_id = client_id.trim();
    if trimmed_id.is_empty() {
        return Err(DomainError::Validation(
            "Google OAuth Client ID is required before connecting Google Drive".into(),
        ));
    }

    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(|e| DomainError::Cloud(format!("Failed binding OAuth loopback port: {e}")))?;
    let port = listener
        .local_addr()
        .map_err(|e| DomainError::Cloud(format!("Failed reading loopback port: {e}")))?
        .port();
    let redirect_uri = format!("http://127.0.0.1:{port}/oauth2/callback");

    let mut verifier_bytes = [0u8; 48];
    rand::thread_rng().fill_bytes(&mut verifier_bytes);
    let code_verifier = URL_SAFE_NO_PAD.encode(verifier_bytes);

    let challenge_digest = Sha256::digest(code_verifier.as_bytes());
    let code_challenge = URL_SAFE_NO_PAD.encode(challenge_digest);

    let mut state_bytes = [0u8; 16];
    rand::thread_rng().fill_bytes(&mut state_bytes);
    let state = URL_SAFE_NO_PAD.encode(state_bytes);

    let mut auth_url = url::Url::parse("https://accounts.google.com/o/oauth2/v2/auth")
        .map_err(|e| DomainError::Cloud(format!("Failed building OAuth URL: {e}")))?;
    auth_url
        .query_pairs_mut()
        .append_pair("client_id", trimmed_id)
        .append_pair("redirect_uri", &redirect_uri)
        .append_pair("response_type", "code")
        .append_pair("scope", "https://www.googleapis.com/auth/drive.file")
        .append_pair("code_challenge", &code_challenge)
        .append_pair("code_challenge_method", "S256")
        .append_pair("state", &state)
        .append_pair("access_type", "offline")
        .append_pair("prompt", "consent");

    Ok((
        PkceAuthSession {
            auth_url: auth_url.to_string(),
            redirect_uri,
            code_verifier,
            state,
        },
        listener,
    ))
}

/// Awaits Google's localhost loopback redirect, exchanges the auth code using PKCE, and stores tokens securely.
pub async fn complete_pkce_oauth_flow(
    http: &HttpClient,
    secrets: &dyn SecretStore,
    client_id: &str,
    session: &PkceAuthSession,
    listener: TcpListener,
) -> DomainResult<Option<String>> {
    let (mut socket, _) = tokio::time::timeout(Duration::from_secs(180), listener.accept())
        .await
        .map_err(|_| {
            DomainError::Cloud("Google sign-in timed out after 3 minutes".to_string())
        })?
        .map_err(|e| DomainError::Cloud(format!("OAuth callback accept failed: {e}")))?;

    let mut buf = [0u8; 4096];
    let n = socket
        .read(&mut buf)
        .await
        .map_err(|e| DomainError::Cloud(format!("OAuth callback read failed: {e}")))?;
    let req_text = String::from_utf8_lossy(&buf[..n]);
    let request_line = req_text.lines().next().unwrap_or("");
    let path_and_query = request_line.split_whitespace().nth(1).unwrap_or("/");

    let parsed = url::Url::parse(&format!("http://127.0.0.1{path_and_query}"))
        .map_err(|e| DomainError::Cloud(format!("Invalid callback request URL: {e}")))?;

    let mut code = None;
    let mut returned_state = None;
    let mut oauth_error = None;
    for (k, v) in parsed.query_pairs() {
        match k.as_ref() {
            "code" => code = Some(v.into_owned()),
            "state" => returned_state = Some(v.into_owned()),
            "error" => oauth_error = Some(v.into_owned()),
            _ => {}
        }
    }

    let html_body = if oauth_error.is_some() || code.is_none() {
        "<html><body style='background:#0C0D10;color:#F3F4F6;font-family:sans-serif;padding:40px'><h2>AetherCore Authorization Cancelled</h2><p>You can close this tab and return to AetherCore.</p></body></html>"
    } else {
        "<html><body style='background:#0C0D10;color:#F3F4F6;font-family:sans-serif;padding:40px'><h2 style='color:#22C55E'>Google Drive Connected</h2><p>Authorization complete. You may close this browser tab and return to AetherCore.</p></body></html>"
    };
    let response = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        html_body.len(),
        html_body
    );
    let _ = socket.write_all(response.as_bytes()).await;

    if let Some(err) = oauth_error {
        return Err(DomainError::Cloud(format!("Google OAuth denied: {err}")));
    }
    if returned_state.as_deref() != Some(session.state.as_str()) {
        return Err(DomainError::Security(
            "OAuth state mismatch — possible CSRF attempt blocked".into(),
        ));
    }
    let auth_code =
        code.ok_or_else(|| DomainError::Cloud("Missing authorization code in callback".into()))?;

    let resp = http
        .inner()
        .post("https://oauth2.googleapis.com/token")
        .form(&[
            ("client_id", client_id),
            ("code", auth_code.as_str()),
            ("code_verifier", session.code_verifier.as_str()),
            ("grant_type", "authorization_code"),
            ("redirect_uri", session.redirect_uri.as_str()),
        ])
        .send()
        .await
        .map_err(|e| DomainError::Cloud(format!("Token exchange request failed: {e}")))?;

    if !resp.status().is_success() {
        let body = resp.text().await.unwrap_or_default();
        return Err(DomainError::Cloud(format!(
            "Google token exchange rejected: {body}"
        )));
    }

    let token_resp: TokenExchangeResponse = resp
        .json()
        .await
        .map_err(|e| DomainError::Cloud(format!("Invalid token JSON: {e}")))?;

    let expires_in = token_resp.expires_in.unwrap_or(3600).max(60);
    let bundle = OAuthTokenBundle {
        access_token: token_resp.access_token.clone(),
        refresh_token: token_resp.refresh_token,
        expires_at: Utc::now() + chrono::Duration::seconds(expires_in - 30),
        client_id: client_id.to_string(),
    };

    save_token_bundle(secrets, &bundle)?;

    // Fetch authenticated account email for clean UI feedback
    let email = fetch_account_email(http, &bundle.access_token).await.ok().flatten();
    Ok(email)
}

fn save_token_bundle(secrets: &dyn SecretStore, bundle: &OAuthTokenBundle) -> DomainResult<()> {
    let raw = serde_json::to_string(bundle)
        .map_err(|e| DomainError::Cloud(format!("Serialize OAuth tokens failed: {e}")))?;
    secrets.set_secret(GDRIVE_TOKEN_KEY, &raw)
}

pub fn clear_gdrive_tokens(secrets: &dyn SecretStore) -> DomainResult<()> {
    secrets.delete_secret(GDRIVE_TOKEN_KEY)
}

/// Returns a valid Google Drive Bearer access token, transparently refreshing via `refresh_token` if expired.
pub async fn get_valid_access_token(
    http: &HttpClient,
    secrets: &dyn SecretStore,
) -> DomainResult<String> {
    let raw = secrets
        .get_secret(GDRIVE_TOKEN_KEY)?
        .ok_or_else(|| DomainError::Cloud("Google Drive is not connected".into()))?;
    let mut bundle: OAuthTokenBundle = serde_json::from_str(&raw)
        .map_err(|e| DomainError::Cloud(format!("Corrupt stored Google Drive tokens: {e}")))?;

    if Utc::now() < bundle.expires_at {
        return Ok(bundle.access_token);
    }

    let refresh = bundle.refresh_token.clone().ok_or_else(|| {
        DomainError::Cloud("Google Drive session expired — please reconnect".into())
    })?;

    let resp = http
        .inner()
        .post("https://oauth2.googleapis.com/token")
        .form(&[
            ("client_id", bundle.client_id.as_str()),
            ("refresh_token", refresh.as_str()),
            ("grant_type", "refresh_token"),
        ])
        .send()
        .await
        .map_err(|e| DomainError::Cloud(format!("Token refresh failed: {e}")))?;

    if !resp.status().is_success() {
        let txt = resp.text().await.unwrap_or_default();
        return Err(DomainError::Cloud(format!(
            "Google Drive token refresh failed: {txt}"
        )));
    }

    let refreshed: TokenExchangeResponse = resp
        .json()
        .await
        .map_err(|e| DomainError::Cloud(format!("Invalid refresh JSON: {e}")))?;
    let expires_in = refreshed.expires_in.unwrap_or(3600).max(60);
    bundle.access_token = refreshed.access_token;
    bundle.expires_at = Utc::now() + chrono::Duration::seconds(expires_in - 30);
    save_token_bundle(secrets, &bundle)?;

    Ok(bundle.access_token)
}

async fn fetch_account_email(http: &HttpClient, token: &str) -> DomainResult<Option<String>> {
    let resp = http
        .inner()
        .get("https://www.googleapis.com/drive/v3/about?fields=user(emailAddress)")
        .bearer_auth(token)
        .send()
        .await
        .map_err(|e| DomainError::Cloud(format!("Drive about query failed: {e}")))?;
    if !resp.status().is_success() {
        return Ok(None);
    }
    let about: DriveAboutResponse = resp
        .json()
        .await
        .map_err(|e| DomainError::Cloud(format!("Invalid Drive about JSON: {e}")))?;
    Ok(about.user.and_then(|u| u.email_address))
}

/// Finds or creates a folder in Google Drive (`parent_id` optional).
pub async fn ensure_drive_folder(
    http: &HttpClient,
    token: &str,
    folder_name: &str,
    parent_id: Option<&str>,
) -> DomainResult<String> {
    let escaped = folder_name.replace('\'', "\\'");
    let q = match parent_id {
        Some(pid) => format!(
            "mimeType='application/vnd.google-apps.folder' and name='{escaped}' and '{pid}' in parents and trashed=false"
        ),
        None => format!(
            "mimeType='application/vnd.google-apps.folder' and name='{escaped}' and trashed=false"
        ),
    };

    let mut search_url = url::Url::parse("https://www.googleapis.com/drive/v3/files")
        .map_err(|e| DomainError::Cloud(format!("Drive URL error: {e}")))?;
    search_url
        .query_pairs_mut()
        .append_pair("q", &q)
        .append_pair("fields", "files(id,name)");

    let resp = http
        .inner()
        .get(search_url.as_str())
        .bearer_auth(token)
        .send()
        .await
        .map_err(|e| DomainError::Cloud(format!("Drive folder lookup failed: {e}")))?;

    if resp.status().is_success() {
        if let Ok(list) = resp.json::<DriveFileList>().await {
            if let Some(existing) = list.files.into_iter().next() {
                return Ok(existing.id);
            }
        }
    }

    let mut meta = serde_json::json!({
        "name": folder_name,
        "mimeType": "application/vnd.google-apps.folder"
    });
    if let Some(pid) = parent_id {
        meta["parents"] = serde_json::json!([pid]);
    }

    let create_resp = http
        .inner()
        .post("https://www.googleapis.com/drive/v3/files?fields=id")
        .bearer_auth(token)
        .json(&meta)
        .send()
        .await
        .map_err(|e| DomainError::Cloud(format!("Drive folder create failed: {e}")))?;

    if !create_resp.status().is_success() {
        let body = create_resp.text().await.unwrap_or_default();
        return Err(DomainError::Cloud(format!(
            "Drive folder create failed: {body}"
        )));
    }

    let created: serde_json::Value = create_resp
        .json()
        .await
        .map_err(|e| DomainError::Cloud(format!("Invalid create folder JSON: {e}")))?;
    created
        .get("id")
        .and_then(|v| v.as_str())
        .map(ToString::to_string)
        .ok_or_else(|| DomainError::Cloud("Drive did not return created folder ID".into()))
}

/// Uploads a backup archive via Google Drive Resumable Chunked Upload with exponential retry.
pub async fn resumable_upload_file<F>(
    http: &HttpClient,
    token: &str,
    folder_id: &str,
    local_path: &Path,
    remote_filename: &str,
    mut on_progress: F,
) -> DomainResult<String>
where
    F: FnMut(u64, u64),
{
    let total_size = tokio::fs::metadata(local_path).await?.len();
    let mime = if remote_filename.ends_with(".zip") {
        "application/zip"
    } else {
        "application/zstd"
    };

    let init_meta = serde_json::json!({
        "name": remote_filename,
        "parents": [folder_id]
    });

    let init_resp = http
        .inner()
        .post("https://www.googleapis.com/upload/drive/v3/files?uploadType=resumable&fields=id")
        .bearer_auth(token)
        .header("X-Upload-Content-Type", mime)
        .header("X-Upload-Content-Length", total_size.to_string())
        .json(&init_meta)
        .send()
        .await
        .map_err(|e| DomainError::Cloud(format!("Resumable upload init failed: {e}")))?;

    if !init_resp.status().is_success() {
        let txt = init_resp.text().await.unwrap_or_default();
        return Err(DomainError::Cloud(format!(
            "Google Drive rejected resumable upload session: {txt}"
        )));
    }

    let upload_uri = init_resp
        .headers()
        .get("location")
        .and_then(|h| h.to_str().ok())
        .ok_or_else(|| DomainError::Cloud("Missing resumable upload Location header".into()))?
        .to_string();

    let mut file = tokio::fs::File::open(local_path).await?;
    let mut offset: u64 = 0;
    let mut chunk_buf = vec![0u8; CHUNK_SIZE_BYTES];

    loop {
        let mut filled = 0;
        while filled < CHUNK_SIZE_BYTES {
            let n = file.read(&mut chunk_buf[filled..]).await?;
            if n == 0 {
                break;
            }
            filled += n;
        }
        if filled == 0 {
            break;
        }

        let end = offset + (filled as u64) - 1;
        let content_range = format!("bytes {offset}-{end}/{total_size}");
        let chunk_bytes = bytes::Bytes::copy_from_slice(&chunk_buf[..filled]);

        let mut attempt = 0u32;
        loop {
            attempt += 1;
            let res = http
                .inner()
                .put(&upload_uri)
                .header("Content-Type", mime)
                .header("Content-Length", filled.to_string())
                .header("Content-Range", &content_range)
                .body(chunk_bytes.clone())
                .send()
                .await;

            match res {
                Ok(resp) if resp.status().as_u16() == 308 => {
                    // Resume Incomplete — chunk accepted
                    offset = end + 1;
                    on_progress(offset, total_size);
                    break;
                }
                Ok(resp) if resp.status().is_success() => {
                    on_progress(total_size, total_size);
                    let json: serde_json::Value = resp
                        .json()
                        .await
                        .map_err(|e| DomainError::Cloud(format!("Invalid upload JSON: {e}")))?;
                    return json
                        .get("id")
                        .and_then(|v| v.as_str())
                        .map(ToString::to_string)
                        .ok_or_else(|| {
                            DomainError::Cloud("Drive upload succeeded without file ID".into())
                        });
                }
                Ok(resp) if resp.status().is_server_error() && attempt < 4 => {
                    tokio::time::sleep(Duration::from_secs(1u64 << attempt)).await;
                }
                Ok(resp) => {
                    let status = resp.status();
                    let body = resp.text().await.unwrap_or_default();
                    return Err(DomainError::Cloud(format!(
                        "Drive chunk upload failed with HTTP {status}: {body}"
                    )));
                }
                Err(e) if attempt < 4 => {
                    tracing::warn!("Transient Drive chunk upload error (attempt {attempt}): {e}");
                    tokio::time::sleep(Duration::from_secs(1u64 << attempt)).await;
                }
                Err(e) => {
                    return Err(DomainError::Cloud(format!(
                        "Drive chunk upload failed after retries: {e}"
                    )));
                }
            }
        }
    }

    Err(DomainError::Cloud(
        "Resumable upload ended unexpectedly before completion".into(),
    ))
}

/// Lists remote backup archives in a server's Google Drive folder (newest first).
pub async fn list_remote_backups(
    http: &HttpClient,
    token: &str,
    folder_id: &str,
    server_name: &str,
) -> DomainResult<Vec<CloudBackupItem>> {
    let q = format!("'{folder_id}' in parents and trashed=false");
    let mut url = url::Url::parse("https://www.googleapis.com/drive/v3/files")
        .map_err(|e| DomainError::Cloud(format!("Drive URL error: {e}")))?;
    url.query_pairs_mut()
        .append_pair("q", &q)
        .append_pair("orderBy", "createdTime desc")
        .append_pair("fields", "files(id,name,size,createdTime)");

    let resp = http
        .inner()
        .get(url.as_str())
        .bearer_auth(token)
        .send()
        .await
        .map_err(|e| DomainError::Cloud(format!("Drive list failed: {e}")))?;

    if !resp.status().is_success() {
        let body = resp.text().await.unwrap_or_default();
        return Err(DomainError::Cloud(format!("Drive list failed: {body}")));
    }

    let list: DriveFileList = resp
        .json()
        .await
        .map_err(|e| DomainError::Cloud(format!("Invalid Drive list JSON: {e}")))?;

    Ok(list
        .files
        .into_iter()
        .map(|f| CloudBackupItem {
            file_id: f.id,
            name: f.name,
            size_bytes: f
                .size
                .as_deref()
                .and_then(|s| s.parse::<u64>().ok())
                .unwrap_or(0),
            created_time: f.created_time.unwrap_or_default(),
            server_name: server_name.to_string(),
        })
        .collect())
}

/// Downloads a remote Google Drive backup archive to `dest_path`.
pub async fn download_remote_backup<F>(
    http: &HttpClient,
    token: &str,
    file_id: &str,
    dest_path: &Path,
    mut on_progress: F,
) -> DomainResult<()>
where
    F: FnMut(u64, Option<u64>),
{
    use futures_util::StreamExt;
    if let Some(parent) = dest_path.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    let url = format!("https://www.googleapis.com/drive/v3/files/{file_id}?alt=media");
    let resp = http
        .inner()
        .get(&url)
        .bearer_auth(token)
        .send()
        .await
        .map_err(|e| DomainError::Cloud(format!("Drive download failed: {e}")))?;

    if !resp.status().is_success() {
        let txt = resp.text().await.unwrap_or_default();
        return Err(DomainError::Cloud(format!("Drive download rejected: {txt}")));
    }

    let total = resp.content_length();
    let part = dest_path.with_extension("dlpart");
    let mut file = tokio::fs::File::create(&part).await?;
    let mut downloaded = 0u64;
    let mut stream = resp.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let bytes = chunk.map_err(|e| DomainError::Cloud(format!("Drive stream error: {e}")))?;
        file.write_all(&bytes).await?;
        downloaded = downloaded.saturating_add(bytes.len() as u64);
        on_progress(downloaded, total);
    }
    file.flush().await?;
    drop(file);
    tokio::fs::rename(&part, dest_path).await?;
    Ok(())
}

/// Deletes a file from Google Drive (used by remote retention pruning).
pub async fn delete_remote_file(
    http: &HttpClient,
    token: &str,
    file_id: &str,
) -> DomainResult<()> {
    let url = format!("https://www.googleapis.com/drive/v3/files/{file_id}");
    let resp = http
        .inner()
        .delete(&url)
        .bearer_auth(token)
        .send()
        .await
        .map_err(|e| DomainError::Cloud(format!("Drive delete failed: {e}")))?;

    if !resp.status().is_success() && resp.status().as_u16() != 404 {
        let txt = resp.text().await.unwrap_or_default();
        return Err(DomainError::Cloud(format!("Drive delete error: {txt}")));
    }
    Ok(())
}
