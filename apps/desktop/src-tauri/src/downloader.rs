//! Streaming HTTPS downloader for checksum-verified optional sidecars and guest images.
//! Writes strictly into `.part` staging paths and emits progress events over Tauri IPC.

use std::path::Path;

use ai_runtime::{SidecarDownloader, validate_download_url};
use async_trait::async_trait;
use futures::StreamExt;
use serde::Serialize;
use tauri::{AppHandle, Emitter};
use tokio::fs::File;
use tokio::io::AsyncWriteExt;
use vmm_core::{
    AegisError, AegisErrorCode, ChecksumAlgorithm, DownloadPartGuard, Result, VerifiedFileDigest,
};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadProgressPayload {
    pub id: String,
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
    pub stage: String,
}

pub struct ReqwestSidecarDownloader {
    app: AppHandle,
    id: String,
}

impl ReqwestSidecarDownloader {
    pub fn new(app: AppHandle, id: impl Into<String>) -> Self {
        Self {
            app,
            id: id.into(),
        }
    }
}

#[async_trait]
impl SidecarDownloader for ReqwestSidecarDownloader {
    async fn download_to_part(&self, url: &str, part_path: &Path) -> Result<()> {
        validate_download_url(url)?;
        stream_url_to_file(
            url,
            part_path,
            &self.app,
            &self.id,
            "sidecar://progress",
            None,
        )
        .await
    }
}

pub async fn download_and_verify_guest_image(
    app: &AppHandle,
    id: &str,
    url: &str,
    dest: &Path,
    expected_size: u64,
    algorithm: ChecksumAlgorithm,
    expected_hex: &str,
) -> Result<VerifiedFileDigest> {
    if !url.starts_with("https://") {
        return Err(AegisError::invalid_manifest(
            "Guest image URL must use https://.",
        ));
    }
    let part_path = dest.with_extension(format!(
        "{}.part",
        dest.extension().and_then(|e| e.to_str()).unwrap_or("bin")
    ));
    let guard = DownloadPartGuard::new(part_path);
    stream_url_to_file(
        url,
        guard.path(),
        app,
        id,
        "image://download-progress",
        Some(expected_size),
    )
    .await?;

    let _ = app.emit(
        "image://download-progress",
        DownloadProgressPayload {
            id: id.to_string(),
            downloaded_bytes: expected_size,
            total_bytes: Some(expected_size),
            stage: "verifying".to_string(),
        },
    );

    let verified = guard.verify_and_commit(dest, algorithm, expected_hex)?;
    let _ = app.emit(
        "image://download-progress",
        DownloadProgressPayload {
            id: id.to_string(),
            downloaded_bytes: verified.bytes_read,
            total_bytes: Some(verified.bytes_read),
            stage: "completed".to_string(),
        },
    );
    Ok(verified)
}

async fn stream_url_to_file(
    url: &str,
    part_path: &Path,
    app: &AppHandle,
    id: &str,
    event_name: &str,
    hint_total_bytes: Option<u64>,
) -> Result<()> {
    if let Some(parent) = part_path.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    let client = reqwest::Client::builder()
        .user_agent("AegisDroid/0.1.0-alpha.2")
        .build()
        .map_err(|err| AegisError::process_failed(format!("HTTP client init failed: {err}")))?;

    let response = client.get(url).send().await.map_err(|err| {
        AegisError::new(
            AegisErrorCode::PROCESS_FAILED,
            format!("Download request failed for '{id}': {err}"),
            true,
            Some("Check network connectivity and retry.".to_string()),
        )
    })?;

    if !response.status().is_success() {
        return Err(AegisError::new(
            AegisErrorCode::PROCESS_FAILED,
            format!(
                "Download returned HTTP {} for '{id}'.",
                response.status().as_u16()
            ),
            true,
            None,
        ));
    }

    let total_bytes = response.content_length().or(hint_total_bytes);
    let mut file = File::create(part_path).await?;
    let mut stream = response.bytes_stream();
    let mut downloaded: u64 = 0;
    let mut last_emit: u64 = 0;

    while let Some(chunk_res) = stream.next().await {
        let chunk = chunk_res.map_err(|err| {
            AegisError::process_failed(format!("Stream read interrupted for '{id}': {err}"))
        })?;
        file.write_all(&chunk).await?;
        downloaded = downloaded.saturating_add(chunk.len() as u64);
        if downloaded.saturating_sub(last_emit) >= 512 * 1024 {
            last_emit = downloaded;
            let _ = app.emit(
                event_name,
                DownloadProgressPayload {
                    id: id.to_string(),
                    downloaded_bytes: downloaded,
                    total_bytes,
                    stage: "downloading".to_string(),
                },
            );
        }
    }

    file.flush().await?;
    let _ = app.emit(
        event_name,
        DownloadProgressPayload {
            id: id.to_string(),
            downloaded_bytes: downloaded,
            total_bytes,
            stage: "verifying".to_string(),
        },
    );
    Ok(())
}
