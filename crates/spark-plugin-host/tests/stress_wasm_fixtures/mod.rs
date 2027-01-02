//! Deterministic bundled WASM plugin workload table and isolated host setup for `stress_wasm_pool`.

use std::path::{Path, PathBuf};
use std::time::Duration;

use spark_core::{ItemAction, QueryContext, QuicklinkStore, SearchItem, SnippetStore};

#[derive(Clone, Copy)]
pub struct WasmStressScale {
    pub label: &'static str,
    pub workers: usize,
    pub iters_per_worker: usize,
    pub max_p95_ms: f64,
    pub max_rss_delta_mib: f64,
}

impl WasmStressScale {
    pub fn from_env() -> Self {
        let raw = std::env::var("SPARK_STRESS_SCALE").unwrap_or_default();
        let full = match raw.trim().to_ascii_lowercase().as_str() {
            "full" | "high" | "1" => true,
            "ci" | "fast" | "0" => false,
            _ => !cfg!(debug_assertions),
        };
        if full {
            Self {
                label: "full",
                workers: 16,
                iters_per_worker: 20,
                max_p95_ms: 350.0,
                max_rss_delta_mib: 384.0,
            }
        } else {
            Self {
                label: "ci",
                workers: 8,
                iters_per_worker: 10,
                max_p95_ms: 1_200.0,
                max_rss_delta_mib: 512.0,
            }
        }
    }
}

#[derive(Clone, Copy)]
pub struct WorkloadSpec {
    pub name: &'static str,
    pub trigger: &'static str,
    pub terms: &'static str,
    pub expected_tokens: &'static [&'static str],
    pub expect_uuid: bool,
}

pub const SPECS: &[WorkloadSpec] = &[
    WorkloadSpec {
        name: "json-format",
        trigger: "dev",
        terms: r#"json {"spark":3,"stress":true}"#,
        expected_tokens: &["\"spark\"", "true"],
        expect_uuid: false,
    },
    WorkloadSpec {
        name: "uuid-gen",
        trigger: "dev",
        terms: "uuid",
        expected_tokens: &[],
        expect_uuid: true,
    },
    WorkloadSpec {
        name: "hash-gen",
        trigger: "hash",
        terms: "spark-stress-suite",
        expected_tokens: &["SHA"],
        expect_uuid: false,
    },
    WorkloadSpec {
        name: "color-picker",
        trigger: "color",
        terms: "#ec4899",
        expected_tokens: &["236", "72", "153"],
        expect_uuid: false,
    },
    WorkloadSpec {
        name: "snippets",
        trigger: "snip",
        terms: "stressdeploy",
        expected_tokens: &["cargo test --release"],
        expect_uuid: false,
    },
    WorkloadSpec {
        name: "quicklinks",
        trigger: "ql",
        terms: "benchql rust",
        expected_tokens: &["https://docs.draki.dev/bench"],
        expect_uuid: false,
    },
    WorkloadSpec {
        name: "case-converter",
        trigger: "case",
        terms: "sparkWasmPoolStress",
        expected_tokens: &["spark_wasm_pool_stress"],
        expect_uuid: false,
    },
    WorkloadSpec {
        name: "emoji",
        trigger: "em",
        terms: "火箭",
        expected_tokens: &["🚀"],
        expect_uuid: false,
    },
    WorkloadSpec {
        name: "jwt-cert",
        trigger: "jwt",
        terms: "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiJzcGFyayIsInJvbGUiOiJzdHJlc3MifQ.c2ln",
        expected_tokens: &["spark", "stress"],
        expect_uuid: false,
    },
    WorkloadSpec {
        name: "ai",
        trigger: "gpt",
        terms: "ownership and lifetimes",
        expected_tokens: &["GPT"],
        expect_uuid: false,
    },
];

impl WorkloadSpec {
    pub fn build_context(self, generation: u64) -> QueryContext {
        QueryContext {
            generation,
            raw_query: format!("{} {}", self.trigger, self.terms),
            trigger: Some(self.trigger.to_owned()),
            terms: self.terms.to_owned(),
            limit: 12,
        }
    }

    pub fn verify_items(self, items: &[SearchItem]) {
        assert!(
            !items.is_empty(),
            "expected non-empty items for {}",
            self.name
        );
        let joined: String = items
            .iter()
            .map(|i| {
                format!(
                    "{} {} {} {}",
                    i.title,
                    i.subtitle,
                    i.preview_text.as_deref().unwrap_or(""),
                    action_text(&i.primary_action)
                )
            })
            .collect::<Vec<_>>()
            .join(" | ");
        if self.expect_uuid {
            assert!(
                items
                    .iter()
                    .any(|i| has_uuid(&i.title) || has_uuid(action_text(&i.primary_action))),
                "{}: missing UUID in {joined}",
                self.name
            );
        }
        let lower = joined.to_lowercase();
        for tok in self.expected_tokens {
            assert!(
                joined.contains(tok) || lower.contains(&tok.to_lowercase()),
                "{}: missing `{tok}` in {joined}",
                self.name
            );
        }
    }
}

fn action_text(action: &ItemAction) -> &str {
    match action {
        ItemAction::CopyText { text } | ItemAction::PasteText { text } => text,
        ItemAction::OpenUrl { url } => url,
        _ => "",
    }
}

fn has_uuid(raw: &str) -> bool {
    raw.split_whitespace().any(|tok| {
        let p: Vec<&str> = tok
            .trim_matches(|c: char| !c.is_ascii_hexdigit() && c != '-')
            .split('-')
            .collect();
        p.len() == 5
            && [8, 4, 4, 4, 12]
                .into_iter()
                .zip(&p)
                .all(|(len, s)| s.len() == len && s.chars().all(|c| c.is_ascii_hexdigit()))
    })
}

pub fn plugins_root() -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    dir.canonicalize().unwrap_or(dir).join("../../plugins")
}

pub fn seed_config(config_dir: &Path) {
    SnippetStore::new(config_dir)
        .upsert(
            Some("stress-deploy".to_owned()),
            "Stress Deploy".to_owned(),
            vec!["stressdeploy".to_owned()],
            "cargo test --release --workspace".to_owned(),
        )
        .expect("seed snippet");
    QuicklinkStore::new(config_dir)
        .upsert(
            Some("bench-ql".to_owned()),
            "Bench Docs".to_owned(),
            "benchql".to_owned(),
            "https://docs.draki.dev/bench?q={query}".to_owned(),
        )
        .expect("seed quicklink");
}

pub fn rss_mib() -> f64 {
    if let Ok(status) = std::fs::read_to_string("/proc/self/status")
        && let Some(kib) = status
            .lines()
            .find_map(|line| line.strip_prefix("VmRSS:"))
            .and_then(|rest| rest.split_whitespace().next())
            .and_then(|num| num.parse::<f64>().ok())
    {
        return kib / 1_024.0;
    }
    std::process::Command::new("ps")
        .args(["-o", "rss=", "-p", &std::process::id().to_string()])
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .and_then(|s| s.trim().parse::<f64>().ok())
        .map(|kib| kib / 1_024.0)
        .unwrap_or(0.0)
}

pub fn pct_ms(sorted: &[Duration], n: usize) -> f64 {
    sorted
        .get(((sorted.len() - 1) * n) / 100)
        .copied()
        .unwrap_or_default()
        .as_secs_f64()
        * 1_000.0
}
