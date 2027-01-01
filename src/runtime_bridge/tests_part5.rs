#![allow(unused_imports)]
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use spark_core::{
    ActiveContext, ClipboardStore, ContextProviderRegistry, ControlChoice, FilePreview,
    FrontmostAppRef, ItemAction, ItemControl, ItemKind, NamedAction, PluginActionOutcome,
    SearchItem, SummonContext, TriggerBadge,
};

use super::activate::*;
use super::browse::*;
use super::buffer::*;
use super::catalog::*;
use super::clipboard::*;
use super::launcher::*;
use super::mapping::*;
use super::pasteboard::*;
use super::plugin_actions::*;
use super::preview::*;
use super::runtime::*;
use super::search::*;
use super::summon::*;
use super::tests_support::*;
use super::triggers::*;
use super::types::*;
#[test]
fn activate_control_reads_latest_and_refresh_results_keeps_the_query() {
    let _guard = launcher_test_guard();
    let runtime = install();
    let mut toggle = item(
        ItemKind::SystemSetting,
        ItemAction::CopyText {
            text: "primary".to_string(),
        },
        Vec::new(),
        None,
    );
    toggle.id = "toggle-row".to_string();
    toggle.control = Some(ItemControl::Toggle {
        checked: true,
        action: ItemAction::CompleteQuery {
            query: "spark-control-toggle".to_string(),
        },
    });
    let mut choices = item(
        ItemKind::SystemSetting,
        ItemAction::CopyText {
            text: "primary".to_string(),
        },
        Vec::new(),
        None,
    );
    choices.id = "choice-row".to_string();
    choices.control = Some(ItemControl::Choices {
        selected: "light".to_string(),
        options: vec![
            ControlChoice {
                value: "light".to_string(),
                label: "Light".to_string(),
                action: ItemAction::CompleteQuery {
                    query: "spark-light".to_string(),
                },
            },
            ControlChoice {
                value: "dark".to_string(),
                label: "Dark".to_string(),
                action: ItemAction::CompleteQuery {
                    query: "spark-dark".to_string(),
                },
            },
        ],
    });
    seed_latest(&runtime, "sys", vec![toggle, choices]);
    let missing = runtime.tokio.block_on(activate_control_async(
        "choice-row".to_string(),
        "nope".to_string(),
    ));
    assert!(!missing.refresh);
    assert!(missing.toast.contains("option"), "{}", missing.toast);

    seed_latest(
        &runtime,
        "sys",
        vec![item(
            ItemKind::SystemSetting,
            ItemAction::CopyText {
                text: "primary".to_string(),
            },
            Vec::new(),
            None,
        )],
    );
    // re-seed the real rows after the missing-option lookup consumed nothing
    let mut toggle = item(
        ItemKind::SystemSetting,
        ItemAction::CopyText {
            text: "primary".to_string(),
        },
        Vec::new(),
        None,
    );
    toggle.id = "toggle-row".to_string();
    toggle.control = Some(ItemControl::Toggle {
        checked: false,
        action: ItemAction::CompleteQuery {
            query: "spark-control-toggle".to_string(),
        },
    });
    seed_latest(&runtime, "sys", vec![toggle]);
    let toggled = runtime.tokio.block_on(activate_control_async(
        "toggle-row".to_string(),
        String::new(),
    ));
    assert!(toggled.refresh, "{}", toggled.toast);
    assert_eq!(toggled.search.query, "spark-control-toggle");

    let refreshed = runtime.tokio.block_on(runtime.finish_plugin_outcome(
        "notes",
        "toggle-row",
        PluginActionOutcome {
            refresh_results: true,
            toast: Some("Dock updated".to_string()),
            ..PluginActionOutcome::default()
        },
    ));
    assert!(refreshed.refresh);
    assert_eq!(refreshed.toast, "Dock updated");
    assert_eq!(refreshed.search.query, "notes");
    assert!(!refreshed.search.stale);

    let replaced = runtime.tokio.block_on(runtime.finish_plugin_outcome(
        "notes",
        "toggle-row",
        PluginActionOutcome {
            refresh_results: true,
            replace_query: Some("cb ".to_string()),
            toast: Some("moved".to_string()),
            ..PluginActionOutcome::default()
        },
    ));
    assert_eq!(replaced.toast, "moved");
    assert_eq!(replaced.search.query, "cb ");
    assert!(replaced.refresh);
}
