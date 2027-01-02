//! Numbat-backed calculator results for the launcher query box.

mod format;
mod sanitize;
mod scalar;
#[cfg(test)]
mod tests;

use std::sync::{Mutex, OnceLock};

use numbat::markup::Markup;
use numbat::resolver::CodeSource;
use numbat::{FormatOptions, InterpreterResult};

use crate::model::{ItemAction, ItemKind, NamedAction, SearchItem};
use scalar::ScalarOutcome;

const LRU_CACHE_CAPACITY: usize = 64;
const MAX_POOL_WORKERS: usize = 4;
const MAX_EVALS_PER_WORKER: usize = 256;

static PRISTINE_PRELUDE: OnceLock<Mutex<numbat::Context>> = OnceLock::new();

fn clone_pristine_context() -> numbat::Context {
    let lock = PRISTINE_PRELUDE.get_or_init(|| {
        let mut context =
            numbat::Context::new(numbat::module_importer::BuiltinModuleImporter::default());
        let _ = context.interpret("use prelude", CodeSource::Internal);
        Mutex::new(context)
    });
    lock.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone()
}

struct ReusableWorker {
    context: numbat::Context,
    eval_count: usize,
}

impl ReusableWorker {
    fn fresh() -> Self {
        Self {
            context: clone_pristine_context(),
            eval_count: 0,
        }
    }
}

struct LruEntry {
    expr: String,
    result: Option<String>,
}

struct CalcLruCache {
    entries: Vec<LruEntry>,
}

impl CalcLruCache {
    fn new() -> Self {
        Self {
            entries: Vec::with_capacity(LRU_CACHE_CAPACITY),
        }
    }

    fn get(&mut self, expr: &str) -> Option<Option<String>> {
        let idx = self.entries.iter().rposition(|entry| entry.expr == expr)?;
        let out = self.entries[idx].result.clone();
        let last = self.entries.len() - 1;
        if idx != last {
            let entry = self.entries.remove(idx);
            self.entries.push(entry);
        }
        Some(out)
    }

    fn insert(&mut self, expr: &str, result: Option<String>) {
        if let Some(idx) = self.entries.iter().rposition(|entry| entry.expr == expr) {
            let mut entry = self.entries.remove(idx);
            entry.result = result;
            self.entries.push(entry);
            return;
        }
        if self.entries.len() >= LRU_CACHE_CAPACITY {
            self.entries.remove(0);
        }
        self.entries.push(LruEntry {
            expr: expr.to_owned(),
            result,
        });
    }
}

struct CalcInner {
    cache: CalcLruCache,
    pool: Vec<ReusableWorker>,
}

/// Thread-safe calculator backed by a zero-alloc lexical fast-reject, a pure scalar
/// arithmetic fast path, a 64-entry LRU result cache, and an isolated pool of warm
/// Numbat contexts so per-keystroke evaluations never clone the prelude environment.
pub struct CalculatorEngine {
    base: Mutex<CalcInner>,
}

impl CalculatorEngine {
    /// Seeds a warm prelude-loaded Numbat worker and an empty 64-entry LRU cache.
    pub fn new() -> Self {
        let mut pool = Vec::with_capacity(MAX_POOL_WORKERS);
        pool.push(ReusableWorker::fresh());
        Self {
            base: Mutex::new(CalcInner {
                cache: CalcLruCache::new(),
                pool,
            }),
        }
    }

    /// Evaluates `expr` (optionally prefixed with a single leading `=` or `＝`)
    /// when it passes lexical/nesting/length guards and is more than a plain word.
    pub fn evaluate(&self, expr: &str) -> Option<SearchItem> {
        let (display_expr, normalized_expr) = sanitize::prepare_expression(expr)?;
        let formatted = self.render(&normalized_expr)?;
        Some(calculator_item(display_expr, &formatted))
    }

    fn render(&self, expr: &str) -> Option<String> {
        match scalar::try_eval_scalar(expr) {
            ScalarOutcome::Value(formatted) => return Some(formatted),
            ScalarOutcome::NonFinite => return None,
            ScalarOutcome::Fallback => {}
        }

        let cacheable = sanitize::is_cacheable_expression(expr);
        if cacheable && let Some(cached) = self.lock_inner().cache.get(expr) {
            return cached;
        }

        let formatted = if sanitize::requires_ephemeral_context(expr) {
            let mut ephemeral = clone_pristine_context();
            interpret_formatted(&mut ephemeral, expr).0
        } else {
            let mut worker = self
                .lock_inner()
                .pool
                .pop()
                .unwrap_or_else(ReusableWorker::fresh);
            let (out, mutated_env) = interpret_formatted(&mut worker.context, expr);
            worker.eval_count += 1;
            if mutated_env || worker.eval_count >= MAX_EVALS_PER_WORKER {
                worker = ReusableWorker::fresh();
            }
            let mut guard = self.lock_inner();
            if cacheable {
                guard.cache.insert(expr, out.clone());
            }
            if guard.pool.len() < MAX_POOL_WORKERS {
                guard.pool.push(worker);
            }
            return out;
        };

        if cacheable {
            self.lock_inner().cache.insert(expr, formatted.clone());
        }
        formatted
    }

    fn lock_inner(&self) -> std::sync::MutexGuard<'_, CalcInner> {
        self.base
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

impl Default for CalculatorEngine {
    fn default() -> Self {
        Self::new()
    }
}

fn interpret_formatted(context: &mut numbat::Context, expr: &str) -> (Option<String>, bool) {
    let Ok((statements, result)) = context.interpret(expr, CodeSource::Text) else {
        return (None, false);
    };
    let mutated_env = statements
        .iter()
        .any(|stmt| !matches!(stmt, numbat::Statement::Expression(_)));
    if !matches!(result, InterpreterResult::Value(_)) {
        return (None, mutated_env);
    }
    let options = FormatOptions {
        digit_separator: String::new(),
        significant_digits: 12,
        ..FormatOptions::default()
    };
    let markup: Markup = result.to_markup(
        statements.last(),
        context.dimension_registry(),
        false,
        false,
        &options,
    );
    (
        format::clean_rendered_output(&markup.to_string()),
        mutated_env,
    )
}

fn calculator_item(expr: &str, formatted: &str) -> SearchItem {
    let copy = ItemAction::CopyText {
        text: formatted.to_string(),
    };
    let paste = ItemAction::PasteText {
        text: formatted.to_string(),
    };
    SearchItem {
        id: format!("calc:{expr}"),
        title: formatted.to_string(),
        subtitle: format!("{expr} = {formatted}"),
        kind: ItemKind::Calculator,
        icon_key: "calc".to_string(),
        path: None,
        preview_text: None,
        badge: None,
        autocomplete: Some(formatted.to_string()),
        score: 10_000,
        primary_action: copy,
        secondary_actions: vec![
            NamedAction {
                id: "copy-result".to_string(),
                label: "Copy Result".to_string(),
                shortcut_hint: String::new(),
                action: ItemAction::CopyText {
                    text: formatted.to_string(),
                },
                icon_key: None,
            },
            NamedAction {
                id: "paste-result".to_string(),
                label: "Paste Result".to_string(),
                shortcut_hint: String::new(),
                action: paste,
                icon_key: None,
            },
        ],
        control: None,
    }
}
