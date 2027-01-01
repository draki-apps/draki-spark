use std::sync::{Arc, RwLock};

use tokio_util::sync::CancellationToken;

use crate::apps::AppIndex;
use crate::clipboard::ClipboardStore;
use crate::files::search_files;
use crate::model::{AsyncPluginProvider, QueryContext, SearchItem};
use crate::system::search_system_commands;

pub(super) fn write_apps(
    apps: &Arc<RwLock<AppIndex>>,
) -> std::sync::RwLockWriteGuard<'_, AppIndex> {
    apps.write().expect("spark-engine apps rwlock poisoned")
}

pub(super) async fn clipboard_query(
    clipboard: Arc<ClipboardStore>,
    terms: String,
    limit: usize,
) -> Vec<SearchItem> {
    clipboard.search(&terms, limit).unwrap_or_default()
}

pub(super) async fn file_query(
    terms: String,
    limit: usize,
    cancel: CancellationToken,
) -> Vec<SearchItem> {
    search_files(&terms, limit, cancel).await
}

pub(super) async fn plugin_query(
    plugins: Arc<dyn AsyncPluginProvider>,
    context: QueryContext,
    cancel: CancellationToken,
) -> Vec<SearchItem> {
    plugins.query(context, cancel).await
}

pub(super) async fn app_query(
    apps: Arc<RwLock<AppIndex>>,
    terms: String,
    limit: usize,
) -> Vec<SearchItem> {
    let index = apps.read().expect("spark-engine apps rwlock poisoned");
    index.search(&terms, limit)
}

pub(super) async fn system_query(terms: String, limit: usize) -> Vec<SearchItem> {
    search_system_commands(&terms, limit)
}
