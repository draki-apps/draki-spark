use anyhow::{Context, anyhow, bail};

use super::endpoint::{Endpoint, remote_directory_urls, remote_file_url_with_policy};
use super::fsutil::encode_pretty;
use super::http::{DavCall, dav_method, send_dav};
use super::snapshot::ConfigSnapshot;

const PROPFIND_BODY: &[u8] = br#"<?xml version="1.0" encoding="utf-8"?>
<d:propfind xmlns:d="DAV:"><d:prop><d:displayname/></d:prop></d:propfind>"#;

/// Result of a successful connectivity probe.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConnectionReport {
    pub status: u16,
    /// `PROPFIND`, `OPTIONS`, or `HEAD`.
    pub method: String,
    pub message: String,
}

/// Result of a push or pull that changed or confirmed the remote bundle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncOutcome {
    pub file_count: usize,
    pub files: Vec<String>,
    pub note_count: usize,
    pub conflict_count: usize,
    pub conflict_files: Vec<String>,
    pub updated_at_ms: i64,
    pub etag: Option<String>,
    pub message: String,
}

pub(super) enum PutOutcome {
    Saved(SyncOutcome),
    PreconditionFailed,
}

pub(super) async fn probe_connection(
    http: reqwest::Client,
    endpoint: Endpoint,
) -> anyhow::Result<ConnectionReport> {
    let action = "testing the WebDAV connection";
    let response = send_dav(
        &http,
        &endpoint,
        DavCall {
            method: dav_method(b"PROPFIND")?,
            url: &endpoint.server_url,
            body: Some(PROPFIND_BODY.to_vec()),
            content_type: Some("application/xml; charset=utf-8"),
            extra_headers: &[("Depth", "0")],
            action,
        },
    )
    .await?;
    if is_probe_success(response.status) {
        return Ok(ConnectionReport {
            status: response.status,
            method: "PROPFIND".to_string(),
            message: "WebDAV connection succeeded".to_string(),
        });
    }
    if matches!(response.status, 405 | 501) {
        return probe_fallback(&http, &endpoint).await;
    }
    Err(http_status_error(response.status, action))
}

async fn probe_fallback(
    http: &reqwest::Client,
    endpoint: &Endpoint,
) -> anyhow::Result<ConnectionReport> {
    let action = "testing the WebDAV connection";
    let options = send_dav(
        http,
        endpoint,
        DavCall {
            method: dav_method(b"OPTIONS")?,
            url: &endpoint.server_url,
            body: None,
            content_type: None,
            extra_headers: &[],
            action,
        },
    )
    .await?;
    if is_probe_success(options.status) {
        return Ok(ConnectionReport {
            status: options.status,
            method: "OPTIONS".to_string(),
            message: "WebDAV connection succeeded (OPTIONS fallback)".to_string(),
        });
    }
    if matches!(options.status, 405 | 501) {
        let head = send_dav(
            http,
            endpoint,
            DavCall {
                method: dav_method(b"HEAD")?,
                url: &endpoint.server_url,
                body: None,
                content_type: None,
                extra_headers: &[],
                action,
            },
        )
        .await?;
        if is_probe_success(head.status) {
            return Ok(ConnectionReport {
                status: head.status,
                method: "HEAD".to_string(),
                message: "WebDAV connection succeeded (HEAD fallback)".to_string(),
            });
        }
        return Err(http_status_error(head.status, action));
    }
    Err(http_status_error(options.status, action))
}

pub(super) async fn ensure_remote_dirs_async(
    http: &reqwest::Client,
    endpoint: &Endpoint,
) -> anyhow::Result<()> {
    for url in remote_directory_urls(
        &endpoint.server_url,
        &endpoint.remote_path,
        endpoint.allow_insecure_http,
    )? {
        let action = format!("creating remote directory {}", url.path());
        let response = send_dav(
            http,
            endpoint,
            DavCall {
                method: dav_method(b"MKCOL")?,
                url: url.as_str(),
                body: None,
                content_type: None,
                extra_headers: &[],
                action: &action,
            },
        )
        .await?;
        if !is_mkcol_success(response.status) {
            return Err(http_status_error(response.status, &action));
        }
    }
    Ok(())
}

pub(super) async fn push_snapshot(
    http: reqwest::Client,
    endpoint: Endpoint,
    snapshot: ConfigSnapshot,
    if_match: Option<String>,
) -> anyhow::Result<PutOutcome> {
    ensure_remote_dirs_async(&http, &endpoint).await?;
    let file_url = remote_file_url_with_policy(
        &endpoint.server_url,
        &endpoint.remote_path,
        endpoint.allow_insecure_http,
    )?;
    let body = encode_pretty(&snapshot).context("encode config snapshot")?;
    let if_match_header = if_match
        .as_deref()
        .map(str::trim)
        .filter(|tag| !tag.is_empty());
    let mut headers = Vec::new();
    if let Some(tag) = if_match_header {
        headers.push(("If-Match", tag));
    }
    let response = send_dav(
        &http,
        &endpoint,
        DavCall {
            method: dav_method(b"PUT")?,
            url: file_url.as_str(),
            body: Some(body),
            content_type: Some("application/json; charset=utf-8"),
            extra_headers: &headers,
            action: "uploading the config snapshot",
        },
    )
    .await?;
    if response.status == 412 {
        return Ok(PutOutcome::PreconditionFailed);
    }
    if !is_write_success(response.status) {
        return Err(http_status_error(
            response.status,
            "uploading the config snapshot",
        ));
    }
    let files: Vec<String> = snapshot.files.keys().cloned().collect();
    let file_count = files.len();
    let note_count = snapshot.notes.as_ref().map_or(0, |b| b.files.len());
    Ok(PutOutcome::Saved(SyncOutcome {
        file_count,
        files,
        note_count,
        conflict_count: 0,
        conflict_files: Vec::new(),
        updated_at_ms: snapshot.updated_at_ms,
        etag: response.etag,
        message: format_sync_message("Pushed", "to WebDAV", file_count, note_count, 0),
    }))
}

pub(super) async fn download_snapshot(
    http: &reqwest::Client,
    endpoint: &Endpoint,
) -> anyhow::Result<(ConfigSnapshot, Option<String>)> {
    let file_url = remote_file_url_with_policy(
        &endpoint.server_url,
        &endpoint.remote_path,
        endpoint.allow_insecure_http,
    )?;
    let response = send_dav(
        http,
        endpoint,
        DavCall {
            method: dav_method(b"GET")?,
            url: file_url.as_str(),
            body: None,
            content_type: None,
            extra_headers: &[],
            action: "downloading the config snapshot",
        },
    )
    .await?;
    if response.status == 404 {
        bail!("No remote config found yet; push first");
    }
    if !matches!(response.status, 200 | 204) {
        return Err(http_status_error(
            response.status,
            "downloading the config snapshot",
        ));
    }
    let snapshot = serde_json::from_slice::<ConfigSnapshot>(&response.body)
        .context("remote WebDAV config is not a valid Spark config snapshot")?;
    Ok((snapshot, response.etag))
}

fn is_probe_success(status: u16) -> bool {
    matches!(status, 200 | 204 | 207)
}

fn is_mkcol_success(status: u16) -> bool {
    matches!(status, 200 | 201 | 204 | 301 | 302 | 405)
}

fn is_write_success(status: u16) -> bool {
    matches!(status, 200 | 201 | 204)
}

fn http_status_error(status: u16, action: &str) -> anyhow::Error {
    match status {
        401 => {
            anyhow!("Authentication failed while {action}. Check the WebDAV username and password.")
        }
        403 => anyhow!("Forbidden while {action}. This account cannot access the WebDAV resource."),
        404 => {
            anyhow!("Remote URL not found while {action}. Check the server URL and remote path.")
        }
        412 => anyhow!("Remote WebDAV bundle changed concurrently (HTTP 412) while {action}."),
        _ => anyhow!("WebDAV request failed with HTTP {status} while {action}."),
    }
}

pub(super) fn format_sync_message(
    verb: &str,
    direction: &str,
    file_count: usize,
    note_count: usize,
    conflict_count: usize,
) -> String {
    let files = match file_count {
        1 => "1 config file".to_string(),
        n => format!("{n} config files"),
    };
    let notes_clause = match note_count {
        0 => String::new(),
        1 => " and 1 note".to_string(),
        n => format!(" and {n} notes"),
    };
    let conflicts_clause = match conflict_count {
        0 => String::new(),
        1 => " (1 conflict saved)".to_string(),
        n => format!(" ({n} conflicts saved)"),
    };
    format!("{verb} {files}{notes_clause} {direction}{conflicts_clause}")
}
