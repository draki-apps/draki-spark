//! Registry search and in-place manifest updates.

use serde::Deserialize;
use spark_plugin_guest::{ActionOutcome, HostApi, QueryInput, ResultItem, action_copy};

use super::manifest::{
    RegistryKind, parse_manifest, update_cargo_toml_versions, update_package_json_versions,
};

#[derive(Debug, Deserialize)]
struct UpdateRequest {
    manifest: String,
    updates: Vec<UpdatePair>,
}

#[derive(Debug, Deserialize)]
struct UpdatePair {
    name: String,
    version: String,
}

pub fn query_with(host: &impl HostApi, input: &QueryInput) -> Result<Vec<ResultItem>, String> {
    if host.is_canceled() {
        return Ok(Vec::new());
    }
    let trigger = input.trigger.as_deref().unwrap_or("");
    let kind = match trigger.to_ascii_lowercase().as_str() {
        "crate" => RegistryKind::Crates,
        "npm" => RegistryKind::Npm,
        "" => return Ok(Vec::new()),
        _ => return Ok(Vec::new()),
    };
    let text = input.terms.trim();
    let items = if text.is_empty() {
        super::http_api::audit_manifest(host, kind)?
    } else {
        super::http_api::search(host, kind, text)?
    };
    Ok(limit(items, input.limit))
}

pub fn execute_with(
    host: &impl HostApi,
    action_id: &str,
    payload: &str,
) -> Result<ActionOutcome, String> {
    if host.is_canceled() {
        return Err("cancelled".into());
    }
    if action_id == "audit-more" {
        return Ok(ActionOutcome {
            close_launcher: false,
            toast: Some("Auditing next dependency batch…".into()),
            copy_text: None,
            open_url: None,
            replace_query: None,
            refresh_results: true,
        });
    }
    if action_id != "update-dep" && action_id != "update-all" {
        return Err(format!("unsupported registry action `{action_id}`"));
    }
    let request: UpdateRequest = serde_json::from_str(payload)
        .map_err(|_| "invalid dependency update payload".to_owned())?;
    let name = request.manifest.rsplit(['/', '\\']).next().unwrap_or("");
    let kind = match name {
        "Cargo.toml" => RegistryKind::Crates,
        "package.json" => RegistryKind::Npm,
        _ => return Err(format!("refusing to update {}", request.manifest)),
    };
    let bytes = host.fs_read_bytes(&request.manifest)?;
    let original = String::from_utf8_lossy(&bytes).into_owned();
    let pairs: Vec<(String, String)> = request
        .updates
        .into_iter()
        .filter(|pair| !pair.name.trim().is_empty() && !pair.version.trim().is_empty())
        .map(|pair| (pair.name, pair.version))
        .collect();
    let (updated, count) = match kind {
        RegistryKind::Crates => update_cargo_toml_versions(&original, &pairs),
        RegistryKind::Npm => update_package_json_versions(&original, &pairs),
    };
    if updated != original {
        host.fs_write_bytes(&request.manifest, updated.as_bytes(), false)?;
    }
    let toast = if count == 0 {
        format!("No dependency versions changed in {name}")
    } else if pairs.len() == 1 {
        format!("Updated {} → {} in {name}", pairs[0].0, pairs[0].1)
    } else {
        format!("Updated {count} dependencies in {name}")
    };
    Ok(ActionOutcome {
        close_launcher: false,
        toast: Some(toast),
        copy_text: None,
        open_url: None,
        replace_query: None,
        refresh_results: true,
    })
}

pub fn preview_manifest(
    host: &impl HostApi,
    path: &str,
) -> Result<Option<spark_plugin_guest::PreviewDocument>, String> {
    let name = path.rsplit(['/', '\\']).next().unwrap_or("");
    let kind = match name {
        "Cargo.toml" => RegistryKind::Crates,
        "package.json" => RegistryKind::Npm,
        _ => return Ok(None),
    };
    let bytes = host.fs_read_bytes(path)?;
    let content = String::from_utf8_lossy(&bytes);
    let deps = parse_manifest(kind, &content);
    let mut lines = vec![
        format!("## {name}"),
        String::new(),
        "### Dependencies".into(),
        String::new(),
    ];
    let mut dev = Vec::new();
    if deps.is_empty() {
        lines.push("(none)".into());
    }
    for dep in &deps {
        let row = format!("- `{}` {} ({})", dep.name, dep.version_req, dep.section);
        if dep.section.contains("dev") {
            dev.push(row);
        } else {
            lines.push(row);
        }
    }
    if !dev.is_empty() {
        lines.push(String::new());
        lines.push("### Dev dependencies".into());
        lines.push(String::new());
        lines.extend(dev);
    }
    lines.push(String::new());
    lines.push("Open `crate` or `npm` with an empty query to audit updates.".into());
    Ok(Some(spark_plugin_guest::PreviewDocument {
        path: path.into(),
        name: name.into(),
        kind: "manifest".into(),
        language: if kind == RegistryKind::Crates {
            "toml"
        } else {
            "json"
        }
        .into(),
        summary: format!("{} dependencies", deps.len()),
        markdown: lines.join("\n"),
        entries: Vec::new(),
        truncated: false,
        image_path: String::new(),
        width: 0,
        height: 0,
        page: 0,
        page_count: 1,
        duration_ms: 0,
    }))
}

pub(super) fn hint(title: &str, subtitle: &str) -> ResultItem {
    row(
        "pkg:hint",
        title.into(),
        subtitle,
        None,
        1,
        action_copy("copy", title),
    )
}

pub(super) fn row(
    id: &str,
    title: String,
    subtitle: &str,
    badge: Option<String>,
    score: i64,
    primary: spark_plugin_guest::ItemAction,
) -> ResultItem {
    ResultItem {
        id: id.into(),
        title,
        subtitle: subtitle.into(),
        icon_key: "package".into(),
        badge,
        path: None,
        preview_text: None,
        autocomplete: None,
        score,
        primary_action: primary,
        secondary_actions: Vec::new(),
        control: None,
    }
}

pub(super) fn limit(mut items: Vec<ResultItem>, limit: u32) -> Vec<ResultItem> {
    let limit = usize::try_from(limit).unwrap_or(usize::MAX);
    if limit > 0 && items.len() > limit {
        items.truncate(limit);
    }
    items
}
