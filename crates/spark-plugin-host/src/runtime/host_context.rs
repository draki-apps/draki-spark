use super::StoreState;
use super::draki::spark_plugin::types::ActiveContext as WitContext;
use super::setup::{current_os, effective_home_dir, lock};

impl StoreState {
    pub(super) fn read_context(&self) -> Result<WitContext, String> {
        self.require_cap("context:read")?;
        let context = lock(&self.host.active_context).clone();
        let tab = lock(&self.host.active_browser_tab).clone();
        let config = lock(&self.host.config_dir).clone();
        Ok(WitContext {
            os: current_os().to_string(),
            active_dir: context.active_dir.map(|path| path.display().to_string()),
            selected_files: context
                .selected_files
                .iter()
                .map(|path| path.display().to_string())
                .collect(),
            frontmost_app: nonempty(context.source_app),
            frontmost_bundle_id: nonempty(context.source_bundle_id),
            frontmost_pid: context.source_pid.and_then(|pid| u32::try_from(pid).ok()),
            browser_app: tab
                .as_ref()
                .and_then(|tab| nonempty(tab.browser_name.clone())),
            browser_url: tab.as_ref().and_then(|tab| nonempty(tab.url.clone())),
            browser_title: tab.as_ref().and_then(|tab| nonempty(tab.title.clone())),
            config_dir: config.display().to_string(),
            cache_dir: self.host.cache_dir.display().to_string(),
            home_dir: effective_home_dir().map(|path| path.display().to_string()),
            desktop_dir: dirs::desktop_dir().map(|path| path.display().to_string()),
        })
    }
}

fn nonempty(value: String) -> Option<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}
