//! Stateful in-memory runtime for an active [`BddFixture`].

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use anyhow::Context;

use crate::apps::AppEntry;
use crate::clipboard::ClipboardStore;
use crate::context_provider::{ActiveContext, FrontmostAppRef};
use crate::context_rank::SummonContext;
use crate::permissions::{OsPermissionStatus, PermissionState};
use crate::stores::MarkEntry;

use super::permissions::{
    build_permission_cards, lookup_permission_state, permission_request_label,
};
use super::runtime_state::RuntimeState;
use super::schema::{BddFixture, ExecStubMatch, FixtureExecStub, RecordedAction};

/// Thread-safe, mutable in-memory fixture runtime.
pub struct BddFixtureRuntime {
    fixture: BddFixture,
    state: Mutex<RuntimeState>,
}

impl From<BddFixture> for Arc<BddFixtureRuntime> {
    fn from(fixture: BddFixture) -> Self {
        Arc::new(BddFixtureRuntime::new(fixture))
    }
}

impl BddFixtureRuntime {
    /// Builds a runtime from a parsed [`BddFixture`].
    pub fn new(fixture: BddFixture) -> Self {
        let secrets = fixture.secrets.as_ref().map(|map| {
            map.iter()
                .map(|(key, value)| (key.clone(), value.as_bytes().to_vec()))
                .collect()
        });
        let state = RuntimeState {
            browser_tabs: fixture.browser_tabs.clone(),
            active_browser_tab_override: None,
            ax_windows: fixture.ax_windows.clone(),
            window_frames: HashMap::new(),
            saved_frames: HashMap::new(),
            secrets,
            stateful_exec_counts: HashMap::new(),
            recorded_actions: fixture.recorded_actions.clone(),
        };
        Self {
            fixture,
            state: Mutex::new(state),
        }
    }

    /// Reads and parses a fixture JSON file from disk.
    pub fn from_file(path: &Path) -> anyhow::Result<Self> {
        let text = std::fs::read_to_string(path)
            .with_context(|| format!("read BDD fixture {}", path.display()))?;
        Self::from_json(&text)
    }

    /// Parses a fixture JSON string.
    pub fn from_json(json: &str) -> anyhow::Result<Self> {
        let fixture: BddFixture = serde_json::from_str(json).context("parse BDD fixture JSON")?;
        Ok(Self::new(fixture))
    }

    /// Immutable source fixture definition.
    pub fn fixture(&self) -> &BddFixture {
        &self.fixture
    }

    /// Normalized fixture host OS (`"macos"`, `"linux"`, or `"windows"`), or `None`.
    pub fn host_os(&self) -> Option<&'static str> {
        let raw = self.fixture.host_os.as_deref()?.trim().to_ascii_lowercase();
        match raw.as_str() {
            "macos" | "darwin" | "mac" => Some("macos"),
            "linux" => Some("linux"),
            "windows" | "win32" => Some("windows"),
            _ => None,
        }
    }

    /// Deterministic fixture home directory for plugins reading `~/...`, or `None`.
    pub fn home_dir(&self) -> Option<PathBuf> {
        self.fixture
            .home_dir
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
    }

    /// Fixture application entries, or `None` to fall through to OS scanning.
    pub fn apps(&self) -> Option<Vec<AppEntry>> {
        self.fixture.apps.as_ref().map(|apps| {
            apps.iter()
                .map(|app| AppEntry {
                    name: app.name.clone(),
                    path: app.path.clone(),
                    bundle_id: app.bundle_id.clone(),
                    is_setting: app.is_setting,
                    keywords: app.keywords.clone(),
                })
                .collect()
        })
    }

    /// Deterministic [`ActiveContext`], or `None` to fall through to live probes.
    pub fn active_context(&self) -> Option<ActiveContext> {
        let ctx = self.fixture.active_context.as_ref()?;
        Some(ActiveContext {
            provider_id: "bdd-fixture".to_owned(),
            source_app: ctx.frontmost_app.clone().unwrap_or_default(),
            source_bundle_id: ctx.frontmost_bundle_id.clone().unwrap_or_default(),
            source_pid: ctx.frontmost_pid,
            active_dir: ctx
                .active_dir
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(PathBuf::from),
            selected_files: ctx
                .selected_files
                .iter()
                .map(|value| value.trim())
                .filter(|value| !value.is_empty())
                .map(PathBuf::from)
                .collect(),
        })
    }

    /// Deterministic [`FrontmostAppRef`] derived from `active_context`.
    pub fn frontmost_app_ref(&self) -> Option<FrontmostAppRef> {
        let ctx = self.fixture.active_context.as_ref()?;
        Some(FrontmostAppRef {
            pid: ctx.frontmost_pid,
            bundle_id: ctx.frontmost_bundle_id.clone(),
            name: ctx.frontmost_app.clone(),
        })
    }

    /// Deterministic [`SummonContext`] derived from `active_context`.
    pub fn summon_context(&self) -> Option<SummonContext> {
        let ctx = self.fixture.active_context.as_ref()?;
        Some(SummonContext {
            focused_in_text_input: ctx.text_field_focused,
            frontmost_app: ctx.frontmost_app.clone(),
            pin_path: None,
        })
    }

    /// Matches a CLI invocation against `exec_stubs`.
    ///
    /// Returns `None` when no stub matches so unstubbed tools (such as `rg`) execute normally.
    pub fn match_exec(&self, program: &str, args: &[String]) -> Option<ExecStubMatch> {
        let matching: Vec<&FixtureExecStub> = self
            .fixture
            .exec_stubs
            .iter()
            .filter(|stub| stub_matches(stub, program, args))
            .collect();
        let first = *matching.first()?;
        let mut state = self.lock_state();
        let chosen = if let Some(key) = &first.stateful_key {
            let group: Vec<&FixtureExecStub> = matching
                .into_iter()
                .filter(|stub| stub.stateful_key.as_deref() == Some(key.as_str()))
                .collect();
            let counter = state.stateful_exec_counts.entry(key.clone()).or_insert(0);
            let idx = (*counter).min(group.len().saturating_sub(1));
            *counter = counter.saturating_add(1);
            group[idx]
        } else {
            first
        };
        state.recorded_actions.push(RecordedAction::Exec {
            program: program.to_owned(),
            args: args.to_vec(),
            exit_code: chosen.exit_code,
        });
        Some(ExecStubMatch {
            exit_code: chosen.exit_code,
            stdout: chosen.stdout.clone(),
            stderr: chosen.stderr.clone(),
        })
    }

    /// True when `os_permissions` was configured in the fixture.
    pub fn has_os_permissions(&self) -> bool {
        self.fixture.os_permissions.is_some()
    }

    /// Deterministic permission state for `kind`, or `None` when `os_permissions` is absent.
    pub fn permission_state(&self, kind: &str) -> Option<PermissionState> {
        let map = self.fixture.os_permissions.as_ref()?;
        Some(lookup_permission_state(map, kind))
    }

    /// True when the fixture explicitly marks Accessibility as missing/denied.
    pub fn is_accessibility_denied(&self) -> bool {
        self.permission_state("accessibility") == Some(PermissionState::Missing)
    }

    /// Builds deterministic OS permission status cards from `os_permissions`.
    pub fn permission_cards(&self) -> Option<Vec<OsPermissionStatus>> {
        let map = self.fixture.os_permissions.as_ref()?;
        Some(build_permission_cards(map))
    }

    /// Handles `request_os_permission` deterministically without invoking OS Settings.
    pub fn request_permission(&self, permission_id: &str) -> Option<anyhow::Result<String>> {
        let map = self.fixture.os_permissions.as_ref()?;
        let id = permission_id.trim().to_ascii_lowercase();
        let Some(label) = permission_request_label(map, &id) else {
            return Some(Err(anyhow::anyhow!("unknown permission `{id}`")));
        };
        self.lock_state()
            .recorded_actions
            .push(RecordedAction::RequestPermission { permission_id: id });
        Some(Ok(label))
    }

    /// True when in-memory fixture secrets are enabled.
    pub fn has_secrets(&self) -> bool {
        self.fixture.secrets.is_some()
    }

    /// Reads an in-memory secret keyed by `service/account`.
    ///
    /// Returns `None` when `secrets` is unconfigured (caller should fall through).
    pub fn get_secret(&self, service: &str, account: &str) -> Option<Option<Vec<u8>>> {
        let state = self.lock_state();
        let map = state.secrets.as_ref()?;
        Some(map.get(&secret_key(service, account)).cloned())
    }

    /// Writes an in-memory secret keyed by `service/account`. Returns `false` if unconfigured.
    pub fn set_secret(&self, service: &str, account: &str, secret: &[u8]) -> bool {
        let mut state = self.lock_state();
        let Some(map) = state.secrets.as_mut() else {
            return false;
        };
        map.insert(secret_key(service, account), secret.to_vec());
        true
    }

    /// Deletes an in-memory secret keyed by `service/account`. Returns `false` if unconfigured.
    pub fn delete_secret(&self, service: &str, account: &str) -> bool {
        let mut state = self.lock_state();
        let Some(map) = state.secrets.as_mut() else {
            return false;
        };
        map.remove(&secret_key(service, account));
        true
    }

    /// Deterministic OCR result, when configured.
    pub fn ocr_text(&self) -> Option<String> {
        self.fixture.ocr_text.clone()
    }

    /// Deterministic eyedropper color string, when configured.
    pub fn picked_color(&self) -> Option<String> {
        self.fixture
            .picked_color
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(ToOwned::to_owned)
    }

    /// Initial clipboard entries to seed into fresh clipboard stores.
    pub fn clipboard_seed(&self) -> &[String] {
        &self.fixture.clipboard_seed
    }

    /// Seeds `clipboard_seed` entries into `store` and returns the number recorded.
    pub fn seed_clipboard(&self, store: &ClipboardStore) -> anyhow::Result<usize> {
        let mut inserted = 0;
        for entry in &self.fixture.clipboard_seed {
            if store.record(entry, Some("BDD Fixture"))? {
                inserted += 1;
            }
        }
        Ok(inserted)
    }

    /// Initial marks to seed when `marks.json` does not exist yet.
    pub fn marks_seed(&self) -> &[MarkEntry] {
        &self.fixture.marks_seed
    }

    /// Appends a custom recorded side effect (such as `RecordedAction::OpenUrl`).
    pub fn record_action(&self, action: RecordedAction) {
        self.lock_state().recorded_actions.push(action);
    }

    /// Snapshot of all recorded side-effect actions.
    pub fn recorded_actions(&self) -> Vec<RecordedAction> {
        self.lock_state().recorded_actions.clone()
    }

    /// Clears recorded side-effect actions.
    pub fn clear_recorded_actions(&self) {
        self.lock_state().recorded_actions.clear();
    }

    pub(super) fn lock_state(&self) -> MutexGuard<'_, RuntimeState> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

fn secret_key(service: &str, account: &str) -> String {
    format!("{service}/{account}")
}

fn stub_matches(stub: &FixtureExecStub, program: &str, args: &[String]) -> bool {
    if stub.program != program {
        return false;
    }
    if let Some(exact) = &stub.args_exact
        && exact.as_slice() != args
    {
        return false;
    }
    stub.args_contains
        .iter()
        .all(|needle| args.iter().any(|arg| arg == needle))
}
