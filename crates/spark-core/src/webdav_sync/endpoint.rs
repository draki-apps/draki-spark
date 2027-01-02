use anyhow::{Context, anyhow, bail};
use url::Url;

use super::config::DEFAULT_REMOTE_PATH;
use super::http::{check_http_scheme_policy, url_has_dot_segment};

#[derive(Clone, Debug)]
pub(super) struct Endpoint {
    pub(super) server_url: String,
    pub(super) remote_path: String,
    pub(super) username: String,
    pub(super) password: String,
    pub(super) allow_insecure_http: bool,
}

pub fn normalize_server_url(server_url: &str) -> anyhow::Result<String> {
    normalize_server_url_with_policy(server_url, false)
}

pub fn normalize_server_url_with_policy(
    server_url: &str,
    allow_insecure_http: bool,
) -> anyhow::Result<String> {
    let trimmed = server_url.trim();
    if trimmed.is_empty() {
        bail!("WebDAV server URL is empty");
    }
    if trimmed.len() > 2048 {
        bail!("WebDAV server URL is too long");
    }
    if trimmed.chars().any(|ch| ch.is_control() || ch == '\\') {
        bail!("WebDAV server URL contains an illegal character");
    }
    let scheme = trimmed.split_once("://").map(|(s, _)| s).unwrap_or("");
    if !scheme.eq_ignore_ascii_case("http") && !scheme.eq_ignore_ascii_case("https") {
        bail!("WebDAV server URL must start with https:// (or http:// on private LAN)");
    }
    if url_has_dot_segment(trimmed) {
        bail!("WebDAV server URL must not contain '.' or '..' path segments");
    }
    let mut url = Url::parse(trimmed).context("WebDAV server URL is invalid")?;
    if url.scheme() != "http" && url.scheme() != "https" {
        bail!("WebDAV server URL must start with https:// (or http:// on private LAN)");
    }
    if url.host_str().is_none() {
        bail!("WebDAV server URL is missing a host");
    }
    if !url.username().is_empty() || url.password().is_some() {
        bail!("WebDAV credentials must be stored in username and password, not in the server URL");
    }
    if url.query().is_some() || url.fragment().is_some() {
        bail!("WebDAV server URL must not include a query string or fragment");
    }
    check_http_scheme_policy(&url, allow_insecure_http)?;
    if !url.path().ends_with('/') {
        let mut path = url.path().to_string();
        path.push('/');
        url.set_path(&path);
    }
    Ok(url.to_string())
}

pub fn remote_file_url(server_url: &str, remote_path: &str) -> anyhow::Result<Url> {
    remote_file_url_with_policy(server_url, remote_path, false)
}

pub fn remote_file_url_with_policy(
    server_url: &str,
    remote_path: &str,
    allow_insecure_http: bool,
) -> anyhow::Result<Url> {
    let mut url = normalized_base(server_url, allow_insecure_http)?;
    for segment in remote_segments(remote_path)? {
        append_segment(&mut url, &segment)?;
    }
    Ok(url)
}

pub(super) fn remote_directory_urls(
    server_url: &str,
    remote_path: &str,
    allow_insecure_http: bool,
) -> anyhow::Result<Vec<Url>> {
    let segments = remote_segments(remote_path)?;
    if segments.len() <= 1 {
        return Ok(Vec::new());
    }
    let mut url = normalized_base(server_url, allow_insecure_http)?;
    let mut directories = Vec::with_capacity(segments.len() - 1);
    for segment in &segments[..segments.len() - 1] {
        append_segment(&mut url, segment)?;
        directories.push(url.clone());
    }
    Ok(directories)
}

fn normalized_base(server_url: &str, allow_insecure_http: bool) -> anyhow::Result<Url> {
    let text = normalize_server_url_with_policy(server_url, allow_insecure_http)?;
    Url::parse(&text).context("normalized WebDAV server URL is invalid")
}

pub(super) fn remote_segments(remote_path: &str) -> anyhow::Result<Vec<String>> {
    let trimmed = remote_path.trim();
    if trimmed.is_empty() {
        bail!("WebDAV remote path is empty; expected a path like {DEFAULT_REMOTE_PATH}");
    }
    if trimmed.len() > 1024 {
        bail!("WebDAV remote path is too long");
    }
    if trimmed.chars().any(|ch| ch.is_control() || ch == '\\') {
        bail!("WebDAV remote path `{trimmed}` contains an illegal character");
    }
    let trimmed = trimmed.trim_matches('/');
    if trimmed.is_empty() {
        bail!("WebDAV remote path is empty; expected a path like {DEFAULT_REMOTE_PATH}");
    }
    let mut segments = Vec::new();
    for segment in trimmed.split('/') {
        if segment.is_empty() || segment == "." || segment == ".." {
            bail!("WebDAV remote path `{remote_path}` contains an unsafe segment");
        }
        segments.push(segment.to_string());
    }
    Ok(segments)
}

fn append_segment(url: &mut Url, segment: &str) -> anyhow::Result<()> {
    if segment.is_empty() || segment == "." || segment == ".." || segment.contains('/') {
        bail!("WebDAV remote path contains an unsafe segment");
    }
    let mut segments = url
        .path_segments_mut()
        .map_err(|_| anyhow!("WebDAV server URL cannot be used as a base"))?;
    segments.pop_if_empty();
    segments.push(segment);
    Ok(())
}
