//! Stateful browser-tab and Accessibility window/menu helpers on [`BddFixtureRuntime`].

use std::collections::{BTreeMap, HashMap};

use super::runtime::BddFixtureRuntime;
use super::schema::{FixtureBrowserTab, FixtureMenuItem, FixtureWindow, RecordedAction};

const DEFAULT_WINDOW_FRAME: [f64; 4] = [100.0, 100.0, 960.0, 640.0];

pub(super) struct RuntimeState {
    pub(super) browser_tabs: Option<Vec<FixtureBrowserTab>>,
    pub(super) active_browser_tab_override: Option<FixtureBrowserTab>,
    pub(super) ax_windows: Option<Vec<FixtureWindow>>,
    pub(super) window_frames: HashMap<i32, [f64; 4]>,
    pub(super) saved_frames: HashMap<i32, [f64; 4]>,
    pub(super) secrets: Option<BTreeMap<String, Vec<u8>>>,
    pub(super) stateful_exec_counts: HashMap<String, usize>,
    pub(super) recorded_actions: Vec<RecordedAction>,
}

impl BddFixtureRuntime {
    /// True when `browser_tabs` was provided in the fixture.
    pub fn has_browser_tabs(&self) -> bool {
        self.fixture().browser_tabs.is_some()
    }

    /// True when either `browser_tabs` or `active_context.active_browser_tab` is configured.
    pub fn has_browser_data(&self) -> bool {
        self.fixture().browser_tabs.is_some()
            || self
                .fixture()
                .active_context
                .as_ref()
                .and_then(|ctx| ctx.active_browser_tab.as_ref())
                .is_some()
    }

    /// Current snapshot of fixture browser tabs, or `None` to fall through.
    pub fn browser_tabs(&self) -> Option<Vec<FixtureBrowserTab>> {
        self.lock_state().browser_tabs.clone()
    }

    /// Active browser tab from focus mutation, `active_context`, or active row in `browser_tabs`.
    pub fn active_browser_tab(&self) -> Option<FixtureBrowserTab> {
        let state = self.lock_state();
        if let Some(tab) = &state.active_browser_tab_override {
            return Some(tab.clone());
        }
        if let Some(tab) = self
            .fixture()
            .active_context
            .as_ref()
            .and_then(|ctx| ctx.active_browser_tab.as_ref())
        {
            return Some(tab.clone());
        }
        state.browser_tabs.as_ref().and_then(|tabs| {
            tabs.iter()
                .find(|tab| tab.active)
                .or_else(|| tabs.first())
                .cloned()
        })
    }

    /// Updates in-memory active tab state and logs [`RecordedAction::FocusBrowserTab`].
    pub fn focus_browser_tab(
        &self,
        window_id: u32,
        tab_index: u32,
        matches_browser: impl Fn(&str) -> bool,
    ) -> anyhow::Result<()> {
        let mut state = self.lock_state();
        let Some(tabs) = state.browser_tabs.as_mut() else {
            anyhow::bail!("no fixture browser tabs configured");
        };
        let target_pos = tabs.iter().position(|tab| {
            matches_browser(&tab.browser)
                && tab.window_id.max(1) == window_id
                && tab.tab_index.max(1) == tab_index
        });
        let Some(target_pos) = target_pos else {
            anyhow::bail!("browser tab ({window_id}, {tab_index}) not found in fixture");
        };
        for tab in tabs.iter_mut() {
            if matches_browser(&tab.browser) {
                tab.active = false;
            }
        }
        tabs[target_pos].active = true;
        let focused = tabs[target_pos].clone();
        state.active_browser_tab_override = Some(focused.clone());
        state
            .recorded_actions
            .push(RecordedAction::FocusBrowserTab {
                browser: focused.browser,
                window_id,
                tab_index,
                url: focused.url,
            });
        Ok(())
    }

    /// True when `ax_windows` was configured in the fixture.
    pub fn has_ax_windows(&self) -> bool {
        self.fixture().ax_windows.is_some()
    }

    /// Current snapshot of fixture windows, or `None` to fall through.
    pub fn ax_windows(&self) -> Option<Vec<FixtureWindow>> {
        self.lock_state().ax_windows.clone()
    }

    /// Focuses a fixture window in memory and logs [`RecordedAction::FocusWindow`].
    pub fn focus_ax_window(
        &self,
        pid: i32,
        title_hint: &str,
        window_id: u32,
    ) -> Result<String, String> {
        let mut state = self.lock_state();
        let Some(windows) = state.ax_windows.as_mut() else {
            return Err("no fixture windows configured".to_owned());
        };
        let target_idx = find_window_index(windows, pid, title_hint, window_id)
            .ok_or_else(|| format!("window not found for pid {pid}"))?;
        for window in windows.iter_mut() {
            window.focused = false;
        }
        let target = &mut windows[target_idx];
        target.focused = true;
        target.minimized = false;
        let title = if title_hint.trim().is_empty() {
            target.title.clone()
        } else {
            title_hint.trim().to_owned()
        };
        let resolved_id = target.window_id;
        state.recorded_actions.push(RecordedAction::FocusWindow {
            pid,
            window_id: resolved_id,
            title: title.clone(),
        });
        Ok(title)
    }

    /// Returns the current `[x, y, w, h]` frame for a known fixture window `pid`.
    pub fn ax_window_frame(&self, pid: i32) -> Option<[f64; 4]> {
        let state = self.lock_state();
        let windows = state.ax_windows.as_ref()?;
        if !windows.iter().any(|window| window.pid == pid) {
            return None;
        }
        Some(
            state
                .window_frames
                .get(&pid)
                .copied()
                .unwrap_or(DEFAULT_WINDOW_FRAME),
        )
    }

    /// Saved pre-preset frame for `WindowPreset::Restore`.
    pub fn saved_window_frame(&self, pid: i32) -> Option<[f64; 4]> {
        self.lock_state().saved_frames.get(&pid).copied()
    }

    /// Commits a preset window frame in memory and records [`RecordedAction::ApplyWindowPreset`].
    pub fn commit_window_preset(
        &self,
        pid: i32,
        preset_id: &str,
        is_restore: bool,
        before: [f64; 4],
        applied: [f64; 4],
    ) {
        let mut state = self.lock_state();
        state.window_frames.insert(pid, applied);
        if is_restore {
            state.saved_frames.remove(&pid);
        } else {
            state.saved_frames.entry(pid).or_insert(before);
        }
        state
            .recorded_actions
            .push(RecordedAction::ApplyWindowPreset {
                pid,
                preset: preset_id.to_owned(),
                x: applied[0].round() as i32,
                y: applied[1].round() as i32,
                width: applied[2].round() as i32,
                height: applied[3].round() as i32,
            });
    }

    /// Updates a window frame in memory and records [`RecordedAction::SetWindowFrame`].
    pub fn commit_window_frame(&self, pid: i32, frame: [f64; 4]) -> Result<(), String> {
        let mut state = self.lock_state();
        let Some(windows) = state.ax_windows.as_ref() else {
            return Err("no fixture windows configured".to_owned());
        };
        if !windows.iter().any(|window| window.pid == pid) {
            return Err(format!("couldn't reach application pid {pid}"));
        }
        state.window_frames.insert(pid, frame);
        state.recorded_actions.push(RecordedAction::SetWindowFrame {
            pid,
            x: frame[0].round() as i32,
            y: frame[1].round() as i32,
            width: frame[2].round() as i32,
            height: frame[3].round() as i32,
        });
        Ok(())
    }

    /// Fixture menu items, or `None` to fall through.
    pub fn ax_menus(&self) -> Option<Vec<FixtureMenuItem>> {
        self.fixture().ax_menus.clone()
    }

    /// Records a menu invocation side effect.
    pub fn record_menu_invocation(
        &self,
        pid: i32,
        index_path: Vec<usize>,
        title_path: Vec<String>,
    ) {
        self.lock_state()
            .recorded_actions
            .push(RecordedAction::InvokeMenu {
                pid,
                index_path,
                title_path,
            });
    }
}

fn find_window_index(
    windows: &[FixtureWindow],
    pid: i32,
    title_hint: &str,
    window_id: u32,
) -> Option<usize> {
    if window_id != 0
        && let Some(idx) = windows
            .iter()
            .position(|win| win.pid == pid && win.window_id == window_id)
    {
        return Some(idx);
    }
    let wanted = title_hint.trim();
    if !wanted.is_empty()
        && let Some(idx) = windows
            .iter()
            .position(|win| win.pid == pid && win.title.trim() == wanted)
    {
        return Some(idx);
    }
    let mut per_pid = 0usize;
    let target_slot = usize::try_from(window_id).unwrap_or(usize::MAX);
    for (idx, win) in windows.iter().enumerate() {
        if win.pid != pid {
            continue;
        }
        if per_pid == target_slot {
            return Some(idx);
        }
        per_pid += 1;
    }
    windows.iter().position(|win| win.pid == pid)
}
