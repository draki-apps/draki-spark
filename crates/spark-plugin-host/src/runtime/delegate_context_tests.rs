use std::fs;
use std::time::Duration;

use spark_core::FrontmostAppRef;
use tokio_util::sync::CancellationToken;

use super::super::WasmPluginHost;
use super::super::draki::spark_plugin::types::ProvidedContext;
use super::{first_valid_context, normalize_absolute, validate_provided};

fn provider(id: &str, priority: i32, extra: &str) -> String {
    format!(
        r##"
id = "{id}"
name = "{id}"
version = "0.2.0"
description = "context provider"
entry = "{id}.wasm"
trigger = "{id}"
icon_key = "terminal"
accent_hex = "#111111"
placeholder = "{id}"
{extra}

[provides.context_provider]
bundles = ["com.mitchellh.ghostty"]
app_names = ["Ghostty"]
priority = {priority}
"##
    )
}

fn host_with(plugins: &[(&str, String)]) -> (tempfile::TempDir, WasmPluginHost) {
    let root = tempfile::tempdir().unwrap();
    let mut dirs = Vec::new();
    for (name, manifest) in plugins {
        let dir = root.path().join(name);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("spark-plugin.toml"), manifest).unwrap();
        dirs.push(dir);
    }
    let host =
        WasmPluginHost::new(dirs, root.path().join("cache"), root.path().join("data")).unwrap();
    (root, host)
}

fn ghostty() -> FrontmostAppRef {
    FrontmostAppRef {
        pid: Some(4242),
        bundle_id: Some("com.mitchellh.ghostty".to_string()),
        name: Some("Ghostty".to_string()),
    }
}

fn safari() -> FrontmostAppRef {
    FrontmostAppRef {
        pid: Some(77),
        bundle_id: Some("com.apple.Safari".to_string()),
        name: Some("Safari".to_string()),
    }
}

fn provided(dir: Option<&str>, files: &[&str]) -> ProvidedContext {
    ProvidedContext {
        active_dir: dir.map(str::to_string),
        selected_files: files.iter().map(|item| item.to_string()).collect(),
    }
}

#[test]
fn candidates_follow_priority_enablement_and_static_match() {
    let (_root, host) = host_with(&[
        ("low", provider("low", 10, "")),
        ("high", provider("high", 90, "")),
        ("mid", provider("mid", 50, "")),
        (
            "linux-only",
            provider("linux-only", 99, "enabled_on = [\"linux\"]"),
        ),
    ]);
    let linux = cfg!(target_os = "linux");
    let expected: Vec<&str> = if linux {
        vec!["linux-only", "high", "mid", "low"]
    } else {
        vec!["high", "mid", "low"]
    };
    assert_eq!(host.context_provider_ids(&ghostty()), expected);
    assert!(host.claims_context(&ghostty()));
    assert!(!host.claims_context(&safari()));
    assert!(host.context_provider_ids(&safari()).is_empty());

    host.set_enabled("high", false);
    host.set_enabled("linux-only", true);
    assert_eq!(
        host.context_provider_ids(&ghostty()),
        vec!["linux-only", "mid", "low"],
        "user overrides win over enabled_on"
    );
    host.set_enabled("mid", false);
    host.set_enabled("low", false);
    host.set_enabled("linux-only", false);
    assert!(!host.claims_context(&ghostty()));
}

#[test]
fn normalize_rejects_relative_parent_and_nul_paths() {
    assert_eq!(normalize_absolute("/tmp/a/"), Some("/tmp/a".into()));
    assert_eq!(normalize_absolute("/tmp//a/./b\n"), Some("/tmp/a/b".into()));
    assert_eq!(normalize_absolute("/"), Some("/".into()));
    assert!(normalize_absolute("tmp/a").is_none());
    assert!(normalize_absolute("").is_none());
    assert!(normalize_absolute("/tmp/../etc").is_none());
    assert!(normalize_absolute("/tmp/a\0b").is_none());
}

#[test]
fn validation_keeps_existing_paths_and_stamps_source_app() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("project");
    fs::create_dir_all(&dir).unwrap();
    let file = dir.join("notes.md");
    fs::write(&file, "hi").unwrap();
    let dir_text = format!("{}/", dir.display());
    let file_text = file.display().to_string();
    let missing = root.path().join("missing.md").display().to_string();

    let ctx = validate_provided(
        "tmux",
        &ghostty(),
        provided(
            Some(&dir_text),
            &[&file_text, &file_text, &missing, "relative.md"],
        ),
    )
    .expect("valid context");
    assert_eq!(ctx.provider_id, "tmux");
    assert_eq!(ctx.source_app, "Ghostty");
    assert_eq!(ctx.source_bundle_id, "com.mitchellh.ghostty");
    assert_eq!(ctx.source_pid, Some(4242));
    assert_eq!(ctx.active_dir.as_deref(), Some(dir.as_path()));
    assert_eq!(ctx.selected_files, vec![file.clone()]);

    let file_as_dir = validate_provided("tmux", &ghostty(), provided(Some(&file_text), &[]));
    assert!(file_as_dir.is_none(), "a file is not an active directory");
    let only_files = validate_provided("tmux", &ghostty(), provided(Some("nope"), &[&file_text]))
        .expect("selection survives a bad directory");
    assert!(only_files.active_dir.is_none());
    assert_eq!(only_files.effective_dir().as_deref(), Some(dir.as_path()));
    assert!(validate_provided("tmux", &ghostty(), provided(None, &[])).is_none());
    assert!(validate_provided("tmux", &ghostty(), provided(Some(&missing), &[])).is_none());
}

#[tokio::test]
async fn first_valid_context_falls_through_none_errors_and_invalid_paths() {
    let root = tempfile::tempdir().unwrap();
    let winner = root.path().display().to_string();
    let (_plugins, host) = host_with(&[
        ("a", provider("a", 90, "")),
        ("b", provider("b", 80, "")),
        ("c", provider("c", 70, "")),
        ("d", provider("d", 60, "")),
        ("e", provider("e", 50, "")),
    ]);
    let candidates = host.inner.context_candidates(&ghostty());
    let mut called = Vec::new();
    let ctx = first_valid_context(candidates, &ghostty(), |entry| {
        let id = entry.record.manifest.id.clone();
        called.push(id.clone());
        let winner = winner.clone();
        async move {
            match id.as_str() {
                "a" => Ok(None),
                "b" => Err(anyhow::anyhow!("boom")),
                "c" => Ok(Some(provided(Some("/definitely/not/here"), &[]))),
                "d" => Ok(Some(provided(Some(&winner), &[]))),
                _ => panic!("providers after the winner must not run"),
            }
        }
    })
    .await
    .expect("d wins");
    assert_eq!(called, vec!["a", "b", "c", "d"]);
    assert_eq!(ctx.provider_id, "d");
    assert_eq!(ctx.active_dir.as_deref(), Some(root.path()));

    let candidates = host.inner.context_candidates(&ghostty());
    let none = first_valid_context(candidates, &ghostty(), |_| async { Ok(None) }).await;
    assert!(
        none.is_none(),
        "all abstaining plugins leave room for built-ins"
    );
}

#[tokio::test]
async fn resolve_context_skips_unclaimed_apps_and_survives_missing_wasm() {
    let (_root, host) = host_with(&[("a", provider("a", 90, ""))]);
    let unclaimed = host
        .resolve_context(
            &safari(),
            Duration::from_millis(200),
            CancellationToken::new(),
        )
        .await;
    assert!(unclaimed.is_none());
    assert_eq!(
        host.inner.compile_count(),
        0,
        "unclaimed apps never wake Wasm"
    );

    let missing = host
        .resolve_context(
            &ghostty(),
            Duration::from_millis(200),
            CancellationToken::new(),
        )
        .await;
    assert!(missing.is_none(), "a broken provider falls through");

    let canceled = CancellationToken::new();
    canceled.cancel();
    assert!(
        host.resolve_context(&ghostty(), Duration::from_millis(200), canceled)
            .await
            .is_none()
    );
}
