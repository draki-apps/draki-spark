//! Async launcher engine: trigger routing, cancellation, and provider fan-out.

use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};

use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;

use crate::apps::AppIndex;
use crate::calculator::CalculatorEngine;
use crate::clipboard::ClipboardStore;
use crate::context_rank::{SummonContext, build_lazy_empty_state_items, rank_items_smart};
use crate::files::{browse_path_with_pin, equivalent_paths, is_path_browse_query, search_files};
use crate::model::{
    AsyncClose, AsyncPluginProvider, ItemAction, ItemKind, PluginActionOutcome, PluginTriggerMeta,
    QueryContext, QueryResponse, SearchItem, TaskScope, TriggerBadge, TriggerKind,
};
use crate::system::search_system_commands;
use crate::web_search::WebSearchRegistry;

/// Coordinates built-in providers and async plugins for one launcher process.
pub struct SparkEngine {
    scope: TaskScope,
    web_search: WebSearchRegistry,
    calculator: CalculatorEngine,
    apps: Arc<RwLock<AppIndex>>,
    clipboard: Arc<ClipboardStore>,
    plugins: Arc<dyn AsyncPluginProvider>,
    web_search_enabled: AtomicBool,
    calculator_enabled: AtomicBool,
    clipboard_enabled: AtomicBool,
    files_enabled: AtomicBool,
    #[cfg(test)]
    file_search_fanouts: AtomicU64,
    usage_counts: Mutex<HashMap<String, u32>>,
    latches: Mutex<HashMap<String, String>>,
    generation: AtomicU64,
    active_cancel: Mutex<Option<CancellationToken>>,
}

impl SparkEngine {
    /// Builds an engine that scans the local application index.
    pub fn new(clipboard: Arc<ClipboardStore>, plugins: Arc<dyn AsyncPluginProvider>) -> Self {
        Self::with_apps(AppIndex::scan_system(), clipboard, plugins)
    }

    /// Builds an engine around a prepared application index.
    pub fn with_apps(
        apps: AppIndex,
        clipboard: Arc<ClipboardStore>,
        plugins: Arc<dyn AsyncPluginProvider>,
    ) -> Self {
        Self {
            scope: TaskScope::new(),
            web_search: WebSearchRegistry::with_defaults(),
            calculator: CalculatorEngine::new(),
            apps: Arc::new(RwLock::new(apps)),
            clipboard,
            plugins,
            web_search_enabled: AtomicBool::new(true),
            calculator_enabled: AtomicBool::new(true),
            clipboard_enabled: AtomicBool::new(true),
            files_enabled: AtomicBool::new(true),
            #[cfg(test)]
            file_search_fanouts: AtomicU64::new(0),
            usage_counts: Mutex::new(HashMap::new()),
            latches: Mutex::new(HashMap::new()),
            generation: AtomicU64::new(0),
            active_cancel: Mutex::new(None),
        }
    }

    /// Enables or disables a core toggleable capability (`web-search`, `calculator`, `clipboard`, `files`).
    pub fn set_core_plugin_enabled(&self, id: &str, enabled: bool) -> bool {
        match id {
            "web-search" => {
                self.web_search_enabled.store(enabled, Ordering::Release);
                true
            }
            "calculator" => {
                self.calculator_enabled.store(enabled, Ordering::Release);
                true
            }
            "clipboard" => {
                self.clipboard_enabled.store(enabled, Ordering::Release);
                true
            }
            "files" => {
                self.files_enabled.store(enabled, Ordering::Release);
                true
            }
            _ => false,
        }
    }

    /// Reports whether a core toggleable capability is currently enabled.
    pub fn is_core_plugin_enabled(&self, id: &str) -> bool {
        match id {
            "web-search" => self.web_search_enabled.load(Ordering::Acquire),
            "calculator" => self.calculator_enabled.load(Ordering::Acquire),
            "clipboard" => self.clipboard_enabled.load(Ordering::Acquire),
            "files" => self.files_enabled.load(Ordering::Acquire),
            _ => false,
        }
    }

    /// Classifies `raw` into a trigger badge and the provider query context.
    pub fn parse_query(
        &self,
        raw: &str,
        generation: u64,
        limit: usize,
    ) -> (QueryContext, Option<TriggerBadge>) {
        let (trigger, terms, badge) = self.classify(raw.trim());
        let context = QueryContext {
            generation,
            raw_query: raw.to_string(),
            trigger,
            terms,
            limit,
        };
        (context, badge)
    }

    /// Runs one search generation with a default summon context.
    pub async fn search(&self, raw_query: &str, limit: usize) -> QueryResponse {
        self.search_with_context(raw_query, limit, &SummonContext::default())
            .await
    }

    /// Runs one search generation, cancelling the previous generation immediately.
    ///
    /// Empty queries never wake SQLite, WASM plugins, or filesystem providers: they return
    /// zero-I/O lazy drill-down rows ranked using `summon_ctx` (promoting Clipboard History
    /// and Snippets when summoned inside a text input).
    pub async fn search_with_context(
        &self,
        raw_query: &str,
        limit: usize,
        summon_ctx: &SummonContext,
    ) -> QueryResponse {
        let generation = self.generation.fetch_add(1, Ordering::AcqRel) + 1;
        let cancel = self.scope.token().child_token();
        self.supersede(cancel.clone());
        let trimmed = raw_query.trim();
        if trimmed.is_empty() {
            if limit == 0 || cancel.is_cancelled() {
                return QueryResponse {
                    generation,
                    trigger_badge: None,
                    items: Vec::new(),
                    status_hint: if cancel.is_cancelled() {
                        "Cancelled".to_string()
                    } else {
                        String::new()
                    },
                };
            }
            let triggers = self.plugins.static_triggers();
            let snippets_enabled = triggers.iter().any(|meta| {
                meta.plugin_id == "snippets" || meta.trigger.eq_ignore_ascii_case("snip")
            });
            let mut items = build_lazy_empty_state_items(
                summon_ctx,
                &triggers,
                self.is_core_plugin_enabled("clipboard"),
                snippets_enabled,
                self.is_core_plugin_enabled("files"),
            );
            if !self.is_core_plugin_enabled("web-search") {
                items.retain(|item| item.id != "empty:gg");
            }
            let ai_enabled = triggers
                .iter()
                .any(|meta| meta.plugin_id == "ai" || meta.trigger.eq_ignore_ascii_case("gpt"));
            if !ai_enabled {
                items.retain(|item| item.id != "empty:gpt");
            }
            items.truncate(limit);
            let status_hint =
                if summon_ctx.focused_in_text_input && self.is_core_plugin_enabled("clipboard") {
                    "Text input focused · Press → or ↵ for Clipboard History".to_string()
                } else {
                    format!("{} quick actions", items.len())
                };
            return QueryResponse {
                generation,
                trigger_badge: None,
                items,
                status_hint,
            };
        }

        let (context, mut badge) = self.parse_query(raw_query, generation, limit);
        let route = route_for(context.trigger.as_deref(), badge.as_ref());
        if limit == 0 || cancel.is_cancelled() {
            return finish(FinishSearch {
                generation,
                trigger_badge: badge,
                items: Vec::new(),
                limit,
                cancelled: cancel.is_cancelled(),
                route,
                query_terms: &context.terms,
                latched_id: None,
                usage_counts: &HashMap::new(),
            });
        }

        let mut items = Vec::new();
        let mut tasks = JoinSet::new();
        match route {
            QueryRoute::Clipboard => {
                if self.is_core_plugin_enabled("clipboard") {
                    self.fanout(
                        &mut tasks,
                        cancel.clone(),
                        clipboard_query(Arc::clone(&self.clipboard), context.terms.clone(), limit),
                    );
                }
            }
            QueryRoute::Browse => {
                if self.is_core_plugin_enabled("files") {
                    let pin = summon_ctx.pin_path.as_deref().map(std::path::Path::new);
                    let (browse_badge, browsed) = browse_path_with_pin(&context.terms, limit, pin);
                    badge = Some(browse_badge);
                    items.extend(browsed);
                }
            }
            QueryRoute::FileSearch => {
                if self.is_core_plugin_enabled("files") {
                    self.record_file_search();
                    self.fanout(
                        &mut tasks,
                        cancel.clone(),
                        file_query(context.terms.clone(), limit, cancel.clone()),
                    );
                }
            }
            QueryRoute::Plugin => {
                if self.is_core_plugin_enabled("web-search")
                    && let Some((_, item)) = self.web_search.match_trigger(trimmed)
                {
                    items.push(item);
                }
                self.fanout(
                    &mut tasks,
                    cancel.clone(),
                    plugin_query(Arc::clone(&self.plugins), context.clone(), cancel.clone()),
                );
            }
            QueryRoute::Web => {
                if self.is_core_plugin_enabled("web-search")
                    && let Some((_, item)) = self.web_search.match_trigger(trimmed)
                {
                    items.push(item);
                }
            }
            QueryRoute::Global => {
                let terms = context.terms.clone();
                self.fanout(
                    &mut tasks,
                    cancel.clone(),
                    app_query(Arc::clone(&self.apps), terms.clone(), limit),
                );
                self.fanout(
                    &mut tasks,
                    cancel.clone(),
                    system_query(terms.clone(), limit),
                );
                if self.is_core_plugin_enabled("files") && terms.chars().count() >= 2 {
                    self.record_file_search();
                    self.fanout(
                        &mut tasks,
                        cancel.clone(),
                        file_query(terms.clone(), limit, cancel.clone()),
                    );
                }
                self.fanout(
                    &mut tasks,
                    cancel.clone(),
                    plugin_query(Arc::clone(&self.plugins), context.clone(), cancel.clone()),
                );
                if self.is_core_plugin_enabled("calculator")
                    && let Some(item) = self.calculator.evaluate(&terms)
                {
                    items.push(item);
                }
            }
        }

        while let Some(joined) = tasks.join_next().await {
            if let Ok(batch) = joined {
                items.extend(batch);
            }
        }

        let cancelled = cancel.is_cancelled();
        if !cancelled {
            match route {
                QueryRoute::Global => {
                    let query = context.terms.trim();
                    if query.chars().count() >= 2 {
                        items.extend(plugin_discovery_items(
                            &self.plugins.static_triggers(),
                            query,
                        ));
                    }
                }
                QueryRoute::Plugin
                    if context.terms.is_empty() && !context.raw_query.ends_with(' ') =>
                {
                    if let Some(trigger) = context.trigger.as_deref() {
                        ensure_bare_trigger_completes(&mut items, trigger);
                    }
                }
                _ => {}
            }
        }
        if items.is_empty()
            && !cancelled
            && self.is_core_plugin_enabled("web-search")
            && matches!(route, QueryRoute::Global | QueryRoute::Plugin)
        {
            items.extend(self.web_search.fallback_items(trimmed));
        }
        let query_key = context.terms.trim().to_ascii_lowercase();
        let latched_id = if query_key.is_empty() {
            None
        } else {
            self.latches
                .lock()
                .expect("spark-engine latches mutex poisoned")
                .get(&query_key)
                .cloned()
        };
        let usage = self
            .usage_counts
            .lock()
            .expect("spark-engine usage_counts mutex poisoned")
            .clone();
        let pinned_item = summon_ctx.pin_path.as_deref().and_then(|pin| {
            items
                .iter()
                .find(|item| {
                    item.path
                        .as_deref()
                        .is_some_and(|path| equivalent_paths(path, pin))
                })
                .cloned()
        });
        let mut response = finish(FinishSearch {
            generation,
            trigger_badge: badge,
            items,
            limit,
            cancelled,
            route,
            query_terms: &context.terms,
            latched_id: latched_id.as_deref(),
            usage_counts: &usage,
        });
        if let Some(pinned_item) = pinned_item {
            let kept = response.items.iter().any(|item| {
                item.path.as_deref().is_some_and(|path| {
                    pinned_item
                        .path
                        .as_deref()
                        .is_some_and(|pin| equivalent_paths(path, pin))
                })
            });
            if !kept {
                response.items.push(pinned_item);
            }
        }
        response
    }

    /// Records that `item_id` was activated for `raw_query`.
    pub fn record_activation(&self, raw_query: &str, item_id: &str) {
        {
            let mut apps = write_apps(&self.apps);
            apps.record_launch(item_id, raw_query);
        }
        {
            let mut usage = self
                .usage_counts
                .lock()
                .expect("spark-engine usage_counts mutex poisoned");
            let entry = usage.entry(item_id.to_string()).or_insert(0);
            *entry = entry.saturating_add(1);
        }
        let (parsed, _) = self.parse_query(raw_query, 0, 1);
        let normalized = parsed.terms.trim().to_ascii_lowercase();
        if !normalized.is_empty() {
            let mut latches = self
                .latches
                .lock()
                .expect("spark-engine latches mutex poisoned");
            latches.insert(normalized, item_id.to_string());
        }
    }

    /// Runs a plugin-owned action with a cancellation token tied to this engine.
    pub async fn execute_plugin_action(
        &self,
        plugin_id: &str,
        action_id: &str,
        payload: &str,
    ) -> anyhow::Result<PluginActionOutcome> {
        let cancel = self.scope.token().child_token();
        let execute = self
            .plugins
            .execute(plugin_id, action_id, payload, cancel.clone());
        tokio::select! {
            biased;
            _ = cancel.cancelled() => Err(anyhow::anyhow!("plugin action cancelled")),
            result = execute => result,
        }
    }

    /// Replaces the application index with a fresh system scan.
    pub fn reload_apps(&self) {
        let mut apps = write_apps(&self.apps);
        *apps = AppIndex::scan_system();
    }

    /// Cancels the in-flight [`Self::search`] or [`Self::search_with_context`], if any.
    ///
    /// The host calls this as soon as a newer keystroke enters its debounce window, so a slow
    /// `mdfind` or plugin query stops before that window elapses. This does not start a new
    /// engine generation; the cancelled call returns with its existing generation.
    pub fn cancel_active_search(&self) {
        let mut active = self
            .active_cancel
            .lock()
            .expect("spark-engine active_cancel mutex poisoned");
        if let Some(previous) = active.take() {
            previous.cancel();
        }
    }

    /// Static plugin triggers, without waking plugin instances.
    pub fn plugin_triggers(&self) -> Vec<PluginTriggerMeta> {
        self.plugins.static_triggers()
    }

    /// Shared clipboard history owned by the engine.
    pub fn clipboard(&self) -> &Arc<ClipboardStore> {
        &self.clipboard
    }

    fn classify(&self, trimmed: &str) -> (Option<String>, String, Option<TriggerBadge>) {
        if trimmed.is_empty() {
            return (None, String::new(), None);
        }
        if trimmed.starts_with('/') || trimmed.starts_with('~') {
            if !self.is_core_plugin_enabled("files") {
                return (None, trimmed.to_string(), None);
            }
            let keyword = browse_keyword(trimmed);
            return (
                Some(keyword.to_string()),
                trimmed.to_string(),
                Some(files_badge(keyword)),
            );
        }
        let (keyword, rest) = split_first_token(trimmed);
        if self.is_core_plugin_enabled("clipboard") && keyword.eq_ignore_ascii_case("cb") {
            return (
                Some("cb".to_string()),
                rest.to_string(),
                Some(clipboard_badge()),
            );
        }
        if self.is_core_plugin_enabled("files")
            && keyword.eq_ignore_ascii_case("f")
            && !rest.is_empty()
        {
            return (
                Some("f".to_string()),
                rest.to_string(),
                Some(files_badge("f")),
            );
        }
        if let Some(meta) = self.plugin_for(keyword) {
            return (
                Some(meta.trigger.clone()),
                rest.to_string(),
                Some(plugin_badge(&meta)),
            );
        }
        if self.is_core_plugin_enabled("web-search")
            && let Some((badge, _)) = self.web_search.match_trigger(trimmed)
        {
            let terms = terms_after_keyword(trimmed, &badge.keyword);
            let trigger = Some(badge.keyword.clone());
            return (trigger, terms, Some(badge));
        }
        if self.is_core_plugin_enabled("files") && is_path_browse_query(trimmed) {
            let keyword = browse_keyword(trimmed);
            return (
                Some(keyword.to_string()),
                trimmed.to_string(),
                Some(files_badge(keyword)),
            );
        }
        (None, trimmed.to_string(), None)
    }

    fn plugin_for(&self, keyword: &str) -> Option<PluginTriggerMeta> {
        self.plugins
            .static_triggers()
            .into_iter()
            .find(|meta| meta.trigger.eq_ignore_ascii_case(keyword))
    }

    fn supersede(&self, cancel: CancellationToken) {
        let mut active = self
            .active_cancel
            .lock()
            .expect("spark-engine active_cancel mutex poisoned");
        if let Some(previous) = active.replace(cancel) {
            previous.cancel();
        }
    }

    fn fanout<F>(&self, tasks: &mut JoinSet<Vec<SearchItem>>, cancel: CancellationToken, work: F)
    where
        F: Future<Output = Vec<SearchItem>> + Send + 'static,
    {
        let (sender, receiver) = tokio::sync::oneshot::channel();
        drop(self.scope.spawn(async move {
            tokio::select! {
                biased;
                _ = cancel.cancelled() => {}
                items = work => {
                    let _ = sender.send(items);
                }
            }
        }));
        tasks.spawn(async move { receiver.await.unwrap_or_default() });
    }

    fn record_file_search(&self) {
        #[cfg(test)]
        {
            self.file_search_fanouts.fetch_add(1, Ordering::Relaxed);
        }
    }
}

impl Drop for SparkEngine {
    fn drop(&mut self) {
        self.scope.cancel();
    }
}

impl AsyncClose for SparkEngine {
    fn close(&self) -> impl Future<Output = ()> + Send {
        self.scope.close()
    }
}

#[derive(Clone, Copy)]
enum QueryRoute {
    Clipboard,
    Browse,
    FileSearch,
    Plugin,
    Web,
    Global,
}

fn route_for(trigger: Option<&str>, badge: Option<&TriggerBadge>) -> QueryRoute {
    match badge.map(|badge| badge.kind) {
        Some(TriggerKind::Clipboard) => QueryRoute::Clipboard,
        Some(TriggerKind::Files) if trigger == Some("f") => QueryRoute::FileSearch,
        Some(TriggerKind::Files) => QueryRoute::Browse,
        Some(TriggerKind::Plugin) => QueryRoute::Plugin,
        Some(kind) if is_web_kind(kind) => QueryRoute::Web,
        _ => QueryRoute::Global,
    }
}

fn is_web_kind(kind: TriggerKind) -> bool {
    matches!(
        kind,
        TriggerKind::WebGoogle
            | TriggerKind::WebDuckDuckGo
            | TriggerKind::WebGitHub
            | TriggerKind::WebWiki
            | TriggerKind::WebYoutube
            | TriggerKind::WebCustom
    )
}

struct FinishSearch<'a> {
    generation: u64,
    trigger_badge: Option<TriggerBadge>,
    items: Vec<SearchItem>,
    limit: usize,
    cancelled: bool,
    route: QueryRoute,
    query_terms: &'a str,
    latched_id: Option<&'a str>,
    usage_counts: &'a HashMap<String, u32>,
}

fn finish(params: FinishSearch<'_>) -> QueryResponse {
    let items = rank_and_dedupe(
        params.items,
        params.limit,
        params.query_terms,
        params.latched_id,
        params.usage_counts,
    );
    let count = items.len();
    QueryResponse {
        generation: params.generation,
        trigger_badge: params.trigger_badge,
        items,
        status_hint: status_hint(params.route, count, params.cancelled),
    }
}

fn status_hint(route: QueryRoute, count: usize, cancelled: bool) -> String {
    if cancelled {
        return "Cancelled".to_string();
    }
    match route {
        QueryRoute::Clipboard => format!("{count} clipboard items"),
        QueryRoute::Browse => format!("{count} items"),
        QueryRoute::FileSearch => format!("{count} files"),
        QueryRoute::Plugin | QueryRoute::Global => format!("{count} results"),
        QueryRoute::Web => "Web search".to_string(),
    }
}

fn rank_and_dedupe(
    mut items: Vec<SearchItem>,
    limit: usize,
    query_terms: &str,
    latched_id: Option<&str>,
    usage_counts: &HashMap<String, u32>,
) -> Vec<SearchItem> {
    items.sort_by(|left, right| {
        right
            .score
            .cmp(&left.score)
            .then_with(|| left.id.cmp(&right.id))
    });
    let mut seen = HashSet::new();
    items.retain(|item| seen.insert(item.id.clone()));
    rank_items_smart(&mut items, query_terms, latched_id, usage_counts);
    if limit == 0 {
        items.clear();
    } else {
        items.truncate(limit);
    }
    items
}

fn write_apps(apps: &Arc<RwLock<AppIndex>>) -> std::sync::RwLockWriteGuard<'_, AppIndex> {
    apps.write().expect("spark-engine apps rwlock poisoned")
}

async fn clipboard_query(
    clipboard: Arc<ClipboardStore>,
    terms: String,
    limit: usize,
) -> Vec<SearchItem> {
    clipboard.search(&terms, limit).unwrap_or_default()
}

async fn file_query(terms: String, limit: usize, cancel: CancellationToken) -> Vec<SearchItem> {
    search_files(&terms, limit, cancel).await
}

async fn plugin_query(
    plugins: Arc<dyn AsyncPluginProvider>,
    context: QueryContext,
    cancel: CancellationToken,
) -> Vec<SearchItem> {
    plugins.query(context, cancel).await
}

async fn app_query(apps: Arc<RwLock<AppIndex>>, terms: String, limit: usize) -> Vec<SearchItem> {
    let index = apps.read().expect("spark-engine apps rwlock poisoned");
    index.search(&terms, limit)
}

async fn system_query(terms: String, limit: usize) -> Vec<SearchItem> {
    search_system_commands(&terms, limit)
}

fn split_first_token(input: &str) -> (&str, &str) {
    match input.split_once(char::is_whitespace) {
        Some((keyword, rest)) => (keyword, rest.trim()),
        None => (input, ""),
    }
}

fn terms_after_keyword(input: &str, keyword: &str) -> String {
    let (first, rest) = split_first_token(input);
    if first.eq_ignore_ascii_case(keyword) {
        rest.to_string()
    } else {
        input.to_string()
    }
}

fn browse_keyword(query: &str) -> &'static str {
    if query.starts_with('~') { "~" } else { "/" }
}

fn files_badge(keyword: &str) -> TriggerBadge {
    TriggerBadge {
        kind: TriggerKind::Files,
        keyword: keyword.to_string(),
        label: "Files".to_string(),
        icon_key: "folder".to_string(),
        accent_hex: "#0A84FF".to_string(),
        placeholder: "Search files".to_string(),
    }
}

fn clipboard_badge() -> TriggerBadge {
    TriggerBadge {
        kind: TriggerKind::Clipboard,
        keyword: "cb".to_string(),
        label: "Clipboard".to_string(),
        icon_key: "clipboard".to_string(),
        accent_hex: "#FF9F0A".to_string(),
        placeholder: "Search clipboard history".to_string(),
    }
}

const PLUGIN_TRIGGER_EXACT_SCORE: i64 = 15_000;
const PLUGIN_TRIGGER_PREFIX_SCORE: i64 = 11_000;
const PLUGIN_NAME_SCORE: i64 = 2_400;

fn plugin_discovery_items(triggers: &[PluginTriggerMeta], query: &str) -> Vec<SearchItem> {
    let needle = query.trim();
    if needle.chars().count() < 2 {
        return Vec::new();
    }
    let needle = needle.to_ascii_lowercase();
    let mut items = Vec::new();
    for meta in triggers {
        let trigger = meta.trigger.trim();
        if trigger.is_empty() {
            continue;
        }
        let trigger_key = trigger.to_ascii_lowercase();
        let name_key = meta.name.to_ascii_lowercase();
        let trigger_exact = trigger_key == needle;
        let trigger_prefix = trigger_key.starts_with(&needle);
        let name_hit = name_key.contains(&needle);
        if !trigger_prefix && !name_hit {
            continue;
        }
        let score = if trigger_exact {
            PLUGIN_TRIGGER_EXACT_SCORE
        } else if trigger_prefix {
            PLUGIN_TRIGGER_PREFIX_SCORE
        } else {
            PLUGIN_NAME_SCORE
        };
        let completed = format!("{trigger} ");
        items.push(SearchItem {
            id: format!("plugin-entry:{}", meta.plugin_id),
            title: meta.name.clone(),
            subtitle: format!("Type `{trigger} ` · {}", meta.placeholder),
            kind: ItemKind::Plugin,
            icon_key: meta.icon_key.clone(),
            path: None,
            preview_text: None,
            badge: Some(trigger.to_string()),
            autocomplete: Some(completed.clone()),
            score,
            primary_action: ItemAction::CompleteQuery { query: completed },
            secondary_actions: Vec::new(),

            control: None,
        });
    }
    items
}

fn ensure_bare_trigger_completes(items: &mut Vec<SearchItem>, trigger: &str) {
    let trigger = trigger.trim();
    if trigger.is_empty() {
        return;
    }
    let query = format!("{trigger} ");
    if items.is_empty() {
        items.push(SearchItem {
            id: format!("plugin-entry:{trigger}"),
            title: trigger.to_string(),
            subtitle: format!("Type `{query}`"),
            kind: ItemKind::Plugin,
            icon_key: "plugin".to_string(),
            path: None,
            preview_text: None,
            badge: Some(trigger.to_string()),
            autocomplete: Some(query.clone()),
            score: 1,
            primary_action: ItemAction::CompleteQuery { query },
            secondary_actions: Vec::new(),

            control: None,
        });
        return;
    }
    if !items.iter().all(is_usage_hint) {
        return;
    }
    for item in items {
        item.primary_action = ItemAction::CompleteQuery {
            query: query.clone(),
        };
        item.autocomplete = Some(query.clone());
        if item.badge.is_none() {
            item.badge = Some(trigger.to_string());
        }
    }
}

fn is_usage_hint(item: &SearchItem) -> bool {
    item.id.to_ascii_lowercase().contains("hint")
        && matches!(
            item.primary_action,
            ItemAction::CopyText { .. } | ItemAction::CompleteQuery { .. }
        )
}

fn plugin_badge(meta: &PluginTriggerMeta) -> TriggerBadge {
    TriggerBadge {
        kind: TriggerKind::Plugin,
        keyword: meta.trigger.clone(),
        label: meta.name.clone(),
        icon_key: meta.icon_key.clone(),
        accent_hex: meta.accent_hex.clone(),
        placeholder: meta.placeholder.clone(),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicUsize;
    use std::time::Duration;

    use super::*;
    use crate::apps::AppEntry;
    use crate::model::{DummyPluginProvider, ItemAction, ItemKind};

    fn empty_engine(plugins: Arc<dyn AsyncPluginProvider>) -> SparkEngine {
        let clipboard = Arc::new(ClipboardStore::open_in_memory().expect("memory clipboard"));
        SparkEngine::with_apps(
            AppIndex::from_entries(Vec::<AppEntry>::new()),
            clipboard,
            plugins,
        )
    }

    fn sample_item(id: &str, score: i64) -> SearchItem {
        SearchItem {
            id: id.to_string(),
            title: id.to_string(),
            subtitle: String::new(),
            kind: ItemKind::Plugin,
            icon_key: "plugin".to_string(),
            path: None,
            preview_text: None,
            badge: None,
            autocomplete: None,
            score,
            primary_action: ItemAction::CopyText {
                text: id.to_string(),
            },
            secondary_actions: Vec::new(),

            control: None,
        }
    }

    fn trigger(plugin_id: &str, keyword: &str) -> PluginTriggerMeta {
        PluginTriggerMeta {
            plugin_id: plugin_id.to_string(),
            name: plugin_id.to_string(),
            trigger: keyword.to_string(),
            icon_key: "plugin".to_string(),
            accent_hex: "#111111".to_string(),
            placeholder: "Search".to_string(),
            debounce_ms: 40,
        }
    }

    struct StaticPlugin {
        triggers: Vec<PluginTriggerMeta>,
        items: Vec<SearchItem>,
    }

    impl AsyncPluginProvider for StaticPlugin {
        fn static_triggers(&self) -> Vec<PluginTriggerMeta> {
            self.triggers.clone()
        }

        fn query<'a>(
            &'a self,
            _context: QueryContext,
            _cancel: CancellationToken,
        ) -> std::pin::Pin<Box<dyn Future<Output = Vec<SearchItem>> + Send + 'a>> {
            let items = self.items.clone();
            Box::pin(async move { items })
        }

        fn execute<'a>(
            &'a self,
            _plugin_id: &'a str,
            _action_id: &'a str,
            payload: &'a str,
            _cancel: CancellationToken,
        ) -> std::pin::Pin<Box<dyn Future<Output = anyhow::Result<PluginActionOutcome>> + Send + 'a>>
        {
            let payload = payload.to_string();
            Box::pin(async move {
                Ok(PluginActionOutcome {
                    toast: Some(payload),
                    ..PluginActionOutcome::default()
                })
            })
        }
    }

    struct SlowPlugin {
        started: Arc<AtomicUsize>,
        delay: Duration,
    }

    impl AsyncPluginProvider for SlowPlugin {
        fn static_triggers(&self) -> Vec<PluginTriggerMeta> {
            vec![trigger("slow", "slow")]
        }

        fn query<'a>(
            &'a self,
            context: QueryContext,
            cancel: CancellationToken,
        ) -> std::pin::Pin<Box<dyn Future<Output = Vec<SearchItem>> + Send + 'a>> {
            let started = Arc::clone(&self.started);
            let delay = self.delay;
            let item = sample_item(&format!("slow:{}", context.terms), 10);
            Box::pin(async move {
                started.fetch_add(1, Ordering::SeqCst);
                tokio::select! {
                    _ = cancel.cancelled() => Vec::new(),
                    _ = tokio::time::sleep(delay) => vec![item],
                }
            })
        }

        fn execute<'a>(
            &'a self,
            _plugin_id: &'a str,
            _action_id: &'a str,
            _payload: &'a str,
            _cancel: CancellationToken,
        ) -> std::pin::Pin<Box<dyn Future<Output = anyhow::Result<PluginActionOutcome>> + Send + 'a>>
        {
            Box::pin(async { Ok(PluginActionOutcome::default()) })
        }
    }

    #[test]
    fn parse_query_prefers_builtin_and_plugin_triggers() {
        let engine = empty_engine(Arc::new(StaticPlugin {
            triggers: vec![trigger("github", "gh")],
            items: Vec::new(),
        }));
        let (context, badge) = engine.parse_query("  ~/Documents  ", 4, 6);
        assert_eq!(context.generation, 4);
        assert_eq!(context.limit, 6);
        assert_eq!(context.trigger.as_deref(), Some("~"));
        assert_eq!(context.terms, "~/Documents");
        assert_eq!(context.raw_query, "  ~/Documents  ");
        assert_eq!(badge.unwrap().kind, TriggerKind::Files);

        let (context, badge) = engine.parse_query("cb Hello", 1, 5);
        assert_eq!(context.trigger.as_deref(), Some("cb"));
        assert_eq!(context.terms, "Hello");
        assert_eq!(badge.unwrap().kind, TriggerKind::Clipboard);

        let (context, badge) = engine.parse_query("f report.pdf", 1, 5);
        assert_eq!(context.trigger.as_deref(), Some("f"));
        assert_eq!(context.terms, "report.pdf");
        assert_eq!(badge.unwrap().kind, TriggerKind::Files);

        let (context, badge) = engine.parse_query("gh tokio", 1, 5);
        assert_eq!(context.trigger.as_deref(), Some("gh"));
        assert_eq!(context.terms, "tokio");
        assert_eq!(badge.unwrap().kind, TriggerKind::Plugin);

        let (_, badge) = engine.parse_query("gg rust", 1, 5);
        let badge = badge.expect("google trigger");
        assert!(is_web_kind(badge.kind));
        assert_ne!(badge.kind, TriggerKind::Plugin);

        let (context, badge) = engine.parse_query("firefox", 1, 5);
        assert!(context.trigger.is_none());
        assert!(badge.is_none());
        assert_eq!(context.terms, "firefox");

        let (context, badge) = engine.parse_query("f", 1, 5);
        assert!(context.trigger.is_none());
        assert!(badge.is_none());
    }

    #[tokio::test]
    async fn clipboard_trigger_returns_only_clipboard_items() -> anyhow::Result<()> {
        let clipboard = Arc::new(ClipboardStore::open_in_memory()?);
        assert!(clipboard.record("1 + 1", Some("Notes"))?);
        let engine = SparkEngine::with_apps(
            AppIndex::from_entries(Vec::<AppEntry>::new()),
            Arc::clone(&clipboard),
            Arc::new(DummyPluginProvider),
        );
        let response = engine.search("cb 1 + 1", 10).await;
        assert_eq!(response.trigger_badge.unwrap().kind, TriggerKind::Clipboard);
        assert!(!response.items.is_empty());
        assert!(
            response
                .items
                .iter()
                .all(|item| item.kind == ItemKind::Clipboard)
        );
        assert_eq!(response.items[0].preview_text.as_deref(), Some("1 + 1"));
        assert!(std::ptr::eq(
            engine.clipboard().as_ref(),
            clipboard.as_ref()
        ));
        Ok(())
    }

    #[tokio::test]
    async fn plugin_trigger_keeps_web_instant_result_and_live_items() {
        let engine = empty_engine(Arc::new(StaticPlugin {
            triggers: vec![trigger("github", "gh")],
            items: vec![sample_item("plugin:gh:tokio", 80)],
        }));
        let registry = WebSearchRegistry::with_defaults();
        let response = engine.search("gh tokio", 10).await;
        assert_eq!(response.trigger_badge.unwrap().kind, TriggerKind::Plugin);
        assert!(
            response
                .items
                .iter()
                .any(|item| item.id == "plugin:gh:tokio")
        );
        let (_, instant) = registry
            .match_trigger("gh tokio")
            .expect("default registry must match gh trigger");
        assert!(response.items.iter().any(|item| item.id == instant.id));
        assert_eq!(engine.plugin_triggers()[0].trigger, "gh");
    }

    #[tokio::test]
    async fn ranks_dedupes_and_truncates_provider_items() {
        let engine = empty_engine(Arc::new(StaticPlugin {
            triggers: vec![trigger("plug", "plug")],
            items: vec![
                sample_item("dup", 1),
                sample_item("dup", 9),
                sample_item("other", 4),
            ],
        }));
        let response = engine.search("plug values", 2).await;
        assert_eq!(response.items.len(), 2);
        assert_eq!(response.items[0].id, "dup");
        assert_eq!(response.items[0].score, 9);
        assert_eq!(response.items[1].id, "other");
    }

    #[tokio::test]
    async fn global_query_keeps_calculator_and_web_fallback() {
        let engine = empty_engine(Arc::new(DummyPluginProvider));
        let response = engine.search("1 + 1", 100).await;
        assert!(response.trigger_badge.is_none());
        let expected = engine
            .calculator
            .evaluate("1 + 1")
            .expect("calculator must evaluate 1 + 1");
        assert!(
            response
                .items
                .iter()
                .any(|item| item.id == expected.id && item.title == "2"),
            "calculator result missing"
        );

        let fallback_ids: Vec<String> = engine
            .web_search
            .fallback_items("§")
            .into_iter()
            .map(|item| item.id)
            .collect();
        assert!(!fallback_ids.is_empty());
        let response = engine.search("§", 20).await;
        let actual_ids: Vec<String> = response.items.iter().map(|item| item.id.clone()).collect();
        assert_eq!(actual_ids, fallback_ids);
    }

    #[tokio::test]
    async fn record_activation_latches_triggered_and_global_queries() {
        let engine = empty_engine(Arc::new(StaticPlugin {
            triggers: vec![trigger("emoji", "em")],
            items: vec![sample_item("emoji:a", 500), sample_item("emoji:b", 100)],
        }));
        let before = engine.search("em smile", 10).await;
        assert_eq!(before.items[0].id, "emoji:a");

        engine.record_activation("em smile", "emoji:b");

        let after = engine.search("em smile", 10).await;
        assert_eq!(after.items[0].id, "emoji:b");
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn superseded_search_cancels_the_previous_generation() {
        let started = Arc::new(AtomicUsize::new(0));
        let engine = Arc::new(empty_engine(Arc::new(SlowPlugin {
            started: Arc::clone(&started),
            delay: Duration::from_secs(30),
        })));
        let first_engine = Arc::clone(&engine);
        let first = tokio::spawn(async move { first_engine.search("slow z", 5).await });
        let deadline = tokio::time::Instant::now() + Duration::from_secs(2);
        while started.load(Ordering::SeqCst) == 0 {
            if tokio::time::Instant::now() > deadline {
                panic!("slow plugin did not start");
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        let began = tokio::time::Instant::now();
        let second = engine.search("cb", 5).await;
        assert!(began.elapsed() < Duration::from_secs(2));
        assert_eq!(second.generation, 2);
        assert_eq!(second.trigger_badge.unwrap().kind, TriggerKind::Clipboard);
        let first = tokio::time::timeout(Duration::from_secs(2), first)
            .await
            .expect("cancelled search hung")
            .expect("search task");
        assert_eq!(first.generation, 1);
        assert_eq!(first.status_hint, "Cancelled");
        assert!(first.items.iter().all(|item| !item.id.starts_with("slow:")));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn cancel_active_search_aborts_without_starting_another_generation() {
        let started = Arc::new(AtomicUsize::new(0));
        let engine = Arc::new(empty_engine(Arc::new(SlowPlugin {
            started: Arc::clone(&started),
            delay: Duration::from_secs(30),
        })));
        let first_engine = Arc::clone(&engine);
        let first = tokio::spawn(async move { first_engine.search("slow z", 5).await });
        let deadline = tokio::time::Instant::now() + Duration::from_secs(2);
        while started.load(Ordering::SeqCst) == 0 {
            if tokio::time::Instant::now() > deadline {
                panic!("slow plugin did not start");
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        let began = tokio::time::Instant::now();
        engine.cancel_active_search();
        let first = tokio::time::timeout(Duration::from_secs(2), first)
            .await
            .expect("cancelled search hung")
            .expect("search task");
        assert!(began.elapsed() < Duration::from_secs(2));
        assert_eq!(first.generation, 1);
        assert_eq!(first.status_hint, "Cancelled");
        assert!(first.items.iter().all(|item| !item.id.starts_with("slow:")));
    }

    #[tokio::test]
    async fn execute_close_and_activation_are_safe() -> anyhow::Result<()> {
        let engine = empty_engine(Arc::new(StaticPlugin {
            triggers: Vec::new(),
            items: Vec::new(),
        }));
        engine.record_activation("notes", "app:notes");
        engine.reload_apps();
        let outcome = engine
            .execute_plugin_action("plug", "copy", "hello")
            .await?;
        assert_eq!(outcome.toast.as_deref(), Some("hello"));
        let missing = SparkEngine::with_apps(
            AppIndex::from_entries(Vec::<AppEntry>::new()),
            Arc::clone(engine.clipboard()),
            Arc::new(DummyPluginProvider),
        );
        assert!(
            missing
                .execute_plugin_action("missing", "run", "")
                .await
                .is_err()
        );
        missing.close().await;
        assert!(missing.scope.is_cancelled());
        Ok(())
    }

    #[tokio::test]
    async fn browse_with_pin_keeps_a_hidden_file_past_the_limit() {
        let root = tempfile::tempdir().expect("tempdir");
        std::fs::create_dir(root.path().join("zeta")).unwrap();
        let env = root.path().join(".env");
        std::fs::write(&env, b"secret").unwrap();
        std::fs::write(root.path().join(".other"), b"no").unwrap();
        for index in 0..8 {
            std::fs::write(root.path().join(format!("file-{index:02}.txt")), b"x").unwrap();
        }
        let engine = empty_engine(Arc::new(DummyPluginProvider));
        let ctx = SummonContext {
            pin_path: Some(env.to_string_lossy().into_owned()),
            ..SummonContext::default()
        };
        let query = format!("{}/", root.path().display());
        let response = engine.search_with_context(&query, 1, &ctx).await;
        assert_eq!(response.trigger_badge.unwrap().kind, TriggerKind::Files);
        assert!(response.items.iter().any(|item| item.title == ".env"));
        assert!(response.items.iter().all(|item| item.title != ".other"));
        assert!(response.items.len() > 1);
    }

    #[tokio::test]
    async fn browse_root_uses_the_files_trigger() {
        let engine = empty_engine(Arc::new(DummyPluginProvider));
        let response = engine.search("/", 5).await;
        assert_eq!(response.trigger_badge.unwrap().kind, TriggerKind::Files);
        assert_eq!(response.generation, 1);
        let again = engine.search("ddg rust", 5).await;
        assert_eq!(again.generation, 2);
        assert!(
            again
                .trigger_badge
                .as_ref()
                .is_some_and(|badge| is_web_kind(badge.kind))
        );
    }

    #[tokio::test]
    async fn empty_query_is_lazy_and_promotes_clipboard_in_text_input() {
        let started = Arc::new(AtomicUsize::new(0));
        let engine = empty_engine(Arc::new(SlowPlugin {
            started: Arc::clone(&started),
            delay: Duration::from_secs(30),
        }));
        let focused = SummonContext {
            focused_in_text_input: true,
            frontmost_app: Some("Notes".to_string()),
            ..SummonContext::default()
        };
        let response = engine.search_with_context("", 10, &focused).await;
        assert_eq!(
            started.load(Ordering::SeqCst),
            0,
            "empty query must never wake slow plugins"
        );
        assert!(!response.items.is_empty());
        assert_eq!(response.items[0].title, "Clipboard History");
        assert_eq!(response.items[0].badge.as_deref(), Some("→ Paste"));
    }

    #[tokio::test]
    async fn disabling_core_plugins_suppresses_their_triggers_and_results() {
        let engine = empty_engine(Arc::new(DummyPluginProvider));
        assert!(engine.set_core_plugin_enabled("web-search", false));
        assert!(engine.set_core_plugin_enabled("calculator", false));
        assert!(engine.set_core_plugin_enabled("clipboard", false));

        let web = engine.search("gg rust", 5).await;
        assert!(web.trigger_badge.is_none());

        let calc = engine.search("2 + 2", 5).await;
        assert!(
            calc.items
                .iter()
                .all(|item| item.kind != ItemKind::Calculator)
        );

        let clip = engine.search("cb hello", 5).await;
        assert!(clip.trigger_badge.is_none());
    }

    #[tokio::test]
    async fn disabling_files_skips_search_browse_and_empty_state() {
        let engine = empty_engine(Arc::new(DummyPluginProvider));
        assert!(engine.is_core_plugin_enabled("files"));
        assert!(!engine.set_core_plugin_enabled("not-a-core-plugin", false));

        let empty = engine.search("", 20).await;
        assert!(empty.items.iter().any(|item| item.id == "empty:files"));

        let rooted = engine.search("/", 5).await;
        assert_eq!(rooted.trigger_badge.unwrap().kind, TriggerKind::Files);
        let home = engine.search("~", 5).await;
        assert_eq!(home.trigger_badge.unwrap().keyword, "~");
        engine.file_search_fanouts.store(0, Ordering::Relaxed);
        let named = engine.search("f notes", 5).await;
        assert_eq!(named.trigger_badge.unwrap().kind, TriggerKind::Files);
        assert!(named.status_hint.ends_with("files"));
        assert_eq!(engine.file_search_fanouts.load(Ordering::Relaxed), 1);

        assert!(engine.set_core_plugin_enabled("files", false));
        assert!(!engine.is_core_plugin_enabled("files"));
        engine.file_search_fanouts.store(0, Ordering::Relaxed);

        let empty = engine.search("", 20).await;
        assert!(empty.items.iter().all(|item| item.id != "empty:files"));
        assert!(empty.items.iter().all(|item| item.title != "Browse Files"));

        for query in ["/", "~", "f notes", "~/Desktop", "/tmp"] {
            let response = engine.search(query, 8).await;
            let routed_to_files = response
                .trigger_badge
                .as_ref()
                .is_some_and(|badge| badge.kind == TriggerKind::Files);
            assert!(!routed_to_files, "{query} still routed to files");
            assert!(
                response
                    .items
                    .iter()
                    .all(|item| { !matches!(item.kind, ItemKind::File | ItemKind::Directory) }),
                "{query} returned filesystem rows while files were disabled"
            );
        }
        let global = engine.search("notes", 8).await;
        assert!(global.trigger_badge.is_none());
        assert!(
            global
                .items
                .iter()
                .all(|item| !matches!(item.kind, ItemKind::File | ItemKind::Directory))
        );
        assert_eq!(engine.file_search_fanouts.load(Ordering::Relaxed), 0);

        assert!(engine.set_core_plugin_enabled("files", true));
        let empty = engine.search("", 20).await;
        assert!(empty.items.iter().any(|item| item.id == "empty:files"));
        let rooted = engine.search("/", 4).await;
        assert_eq!(rooted.trigger_badge.unwrap().kind, TriggerKind::Files);
        let home = engine.search("~", 4).await;
        assert_eq!(home.trigger_badge.unwrap().kind, TriggerKind::Files);
        engine.file_search_fanouts.store(0, Ordering::Relaxed);
        let named = engine.search("f notes", 5).await;
        assert_eq!(named.trigger_badge.unwrap().kind, TriggerKind::Files);
        let _global = engine.search("notes", 8).await;
        assert_eq!(engine.file_search_fanouts.load(Ordering::Relaxed), 2);
    }

    #[tokio::test]
    async fn partial_plugin_names_complete_into_the_trigger() {
        let engine = empty_engine(Arc::new(StaticPlugin {
            triggers: vec![PluginTriggerMeta {
                plugin_id: "color-converter".to_string(),
                name: "Color Converter".to_string(),
                trigger: "color".to_string(),
                icon_key: "palette".to_string(),
                accent_hex: "#EC4899".to_string(),
                placeholder: "Enter a color".to_string(),
                debounce_ms: 0,
            }],
            items: vec![SearchItem {
                id: "color-converter:hint:usage".to_string(),
                title: "Enter a color".to_string(),
                subtitle: "Use #hex".to_string(),
                kind: ItemKind::Plugin,
                icon_key: "palette".to_string(),
                path: None,
                preview_text: None,
                badge: None,
                autocomplete: None,
                score: 1,
                primary_action: ItemAction::CopyText {
                    text: "Enter a color".to_string(),
                },
                secondary_actions: Vec::new(),

                control: None,
            }],
        }));

        let partial = engine.search("col", 30).await;
        assert!(partial.trigger_badge.is_none());
        let entry = partial
            .items
            .iter()
            .find(|item| item.id == "plugin-entry:color-converter")
            .expect("Color Converter discovery row");
        assert_eq!(entry.title, "Color Converter");
        assert_eq!(entry.badge.as_deref(), Some("color"));
        assert_eq!(entry.autocomplete.as_deref(), Some("color "));
        assert!(matches!(
            &entry.primary_action,
            ItemAction::CompleteQuery { query } if query == "color "
        ));
        let index = partial
            .items
            .iter()
            .position(|item| item.id == "plugin-entry:color-converter")
            .unwrap();
        assert!(
            index < 3,
            "Color Converter should sit near the top, at {index}"
        );

        let typed = engine.search("color", 20).await;
        assert_eq!(typed.trigger_badge.unwrap().kind, TriggerKind::Plugin);
        assert!(typed.items.iter().any(|item| matches!(
            &item.primary_action,
            ItemAction::CompleteQuery { query } if query == "color "
        )));

        let short = engine.search("c", 20).await;
        assert!(
            short
                .items
                .iter()
                .all(|item| !item.id.starts_with("plugin-entry:"))
        );
    }
}
