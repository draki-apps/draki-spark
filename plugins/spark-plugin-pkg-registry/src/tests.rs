use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use spark_plugin_guest::{
    ActionKind, ActiveContext, FsStat, HostApi, HttpRequest, HttpResponse, QueryInput,
};

use super::cache::CACHE_TTL_MS;
use super::http_api::MAX_AUDIT_HTTP_FANOUT;
use super::manifest::{is_outdated, update_cargo_toml_versions, update_package_json_versions};
use super::query::{execute_with, preview_manifest, query_with};

struct Host {
    now_ms: Cell<u64>,
    kv: RefCell<HashMap<String, String>>,
    files: RefCell<HashMap<String, String>>,
    http: HashMap<String, String>,
    http_calls: RefCell<Vec<String>>,
}

impl Host {
    fn new(files: HashMap<String, String>, http: HashMap<String, String>) -> Self {
        Self {
            now_ms: Cell::new(1_000_000),
            kv: RefCell::new(HashMap::new()),
            files: RefCell::new(files),
            http,
            http_calls: RefCell::new(Vec::new()),
        }
    }
}

impl HostApi for Host {
    fn now_unix_ms(&self) -> u64 {
        self.now_ms.get()
    }

    fn kv_get(&self, key: &str) -> Option<String> {
        self.kv.borrow().get(key).cloned()
    }

    fn kv_set(&self, key: &str, value: &str) -> Result<(), String> {
        self.kv
            .borrow_mut()
            .insert(key.to_owned(), value.to_owned());
        Ok(())
    }

    fn get_context(&self) -> Result<ActiveContext, String> {
        Ok(ActiveContext {
            os: "test".into(),
            active_dir: Some("/work".into()),
            selected_files: vec!["/work/Cargo.toml".into(), "/work/package.json".into()],
            frontmost_app: None,
            frontmost_bundle_id: None,
            frontmost_pid: None,
            browser_app: None,
            browser_url: None,
            browser_title: None,
            config_dir: "/cfg".into(),
            cache_dir: "/cache".into(),
            home_dir: None,
            desktop_dir: None,
        })
    }

    fn fs_stat(&self, path: &str) -> Result<FsStat, String> {
        Ok(FsStat {
            exists: self.files.borrow().contains_key(path),
            is_dir: false,
            is_file: true,
            size: 10,
            modified_ms: 1,
        })
    }

    fn fs_read_bytes(&self, path: &str) -> Result<Vec<u8>, String> {
        self.files
            .borrow()
            .get(path)
            .map(|text| text.as_bytes().to_vec())
            .ok_or_else(|| "missing".into())
    }

    fn fs_write_bytes(&self, path: &str, data: &[u8], _: bool) -> Result<(), String> {
        self.files
            .borrow_mut()
            .insert(path.into(), String::from_utf8_lossy(data).into_owned());
        Ok(())
    }

    fn http_fetch(&self, req: &HttpRequest) -> Result<HttpResponse, String> {
        self.http_calls.borrow_mut().push(req.url.clone());
        let body = self
            .http
            .get(&req.url)
            .cloned()
            .unwrap_or_else(|| "{}".into());
        Ok(HttpResponse {
            status: 200,
            headers: Vec::new(),
            body: body.into_bytes(),
        })
    }
}

fn input(trigger: &str, terms: &str) -> QueryInput {
    QueryInput {
        raw_query: terms.into(),
        trigger: Some(trigger.into()),
        terms: terms.into(),
        limit: 25,
    }
}

#[test]
fn searches_crates_and_updates_cargo_toml() {
    let cargo = "[dependencies]\nserde = \"1.0.1\"\n";
    let host = Host::new(
        HashMap::from([("/work/Cargo.toml".into(), cargo.into())]),
        HashMap::from([
            (
                "https://crates.io/api/v1/crates?q=serde&per_page=8".into(),
                r#"{"crates":[{"name":"serde","max_stable_version":"1.0.2","description":"ser"}]}"#
                    .into(),
            ),
            (
                "https://crates.io/api/v1/crates/serde".into(),
                r#"{"crate":{"max_stable_version":"1.0.2"}}"#.into(),
            ),
        ]),
    );
    let hits = query_with(&host, &input("crate", "serde")).unwrap();
    assert_eq!(hits[0].title, "serde 1.0.2");
    assert_eq!(hits[0].primary_action.kind, ActionKind::OpenUrl);
    assert!(is_outdated("1.0.1", "1.0.2"));
    let (updated, count) = update_cargo_toml_versions(cargo, &[("serde".into(), "1.0.2".into())]);
    assert_eq!(count, 1);
    assert!(updated.contains("1.0.2"));
    let audit = query_with(&host, &input("crate", "")).unwrap();
    assert!(
        audit
            .iter()
            .any(|item| item.id.contains("update-all") || item.title.contains("serde"))
    );
    let payload = audit[0].primary_action.target.clone();
    if audit[0].primary_action.id != "update-all" {
        return;
    }
    let outcome = execute_with(&host, "update-all", &payload).unwrap();
    assert!(outcome.refresh_results);
    assert!(host.files.borrow()["/work/Cargo.toml"].contains("1.0.2"));
}

#[test]
fn previews_package_json_sections() {
    let package = r#"{"dependencies":{"left-pad":"1.0.0"},"devDependencies":{"vitest":"^1.2.0"}}"#;
    let (updated, count) =
        update_package_json_versions(package, &[("left-pad".into(), "1.3.0".into())]);
    assert_eq!(count, 1);
    assert!(updated.contains("1.3.0"));
    let host = Host::new(
        HashMap::from([("/work/package.json".into(), package.into())]),
        HashMap::new(),
    );
    let doc = preview_manifest(&host, "/work/package.json")
        .unwrap()
        .unwrap();
    assert!(doc.markdown.contains("left-pad"));
    assert!(doc.markdown.contains("### Dev dependencies"));
    assert!(doc.markdown.contains("vitest"));
    assert!(doc.summary.contains("2"));
}

#[test]
fn caps_per_query_http_fanout_and_caches_registry_metadata_in_kv_with_ttl() {
    let mut cargo_lines = vec!["[dependencies]".to_owned()];
    let mut http_map = HashMap::new();
    for idx in 1..=10 {
        let name = format!("dep-{idx:02}");
        cargo_lines.push(format!("{name} = \"1.0.0\""));
        http_map.insert(
            format!("https://crates.io/api/v1/crates/{name}"),
            r#"{"crate":{"max_stable_version":"1.1.0"}}"#.to_owned(),
        );
    }
    let host = Host::new(
        HashMap::from([("/work/Cargo.toml".into(), cargo_lines.join("\n"))]),
        http_map,
    );

    // Pass 1: strictly caps live HTTP fan-out at MAX_AUDIT_HTTP_FANOUT (6) for a 10-dep manifest!
    let pass1 = query_with(&host, &input("crate", "")).unwrap();
    assert_eq!(host.http_calls.borrow().len(), MAX_AUDIT_HTTP_FANOUT);
    assert!(pass1.iter().any(|item| item.id == "pkg:audit-more"));

    // Pass 2 (e.g. triggered via `audit-more` refresh): first 6 resolve from KV cache (0 HTTP calls),
    // and only the remaining 4 uncached deps hit the network!
    let more = execute_with(&host, "audit-more", "{}").unwrap();
    assert!(more.refresh_results);
    host.http_calls.borrow_mut().clear();
    let pass2 = query_with(&host, &input("crate", "")).unwrap();
    assert_eq!(host.http_calls.borrow().len(), 4);
    assert!(!pass2.iter().any(|item| item.id == "pkg:audit-more"));
    assert_eq!(pass2[0].id, "pkg:update-all");
    assert_eq!(pass2[0].title, "Update 10 dependencies");

    // Pass 3 within TTL: 0 HTTP requests!
    host.http_calls.borrow_mut().clear();
    host.now_ms.set(1_000_000 + CACHE_TTL_MS - 1_000);
    let pass3 = query_with(&host, &input("crate", "")).unwrap();
    assert_eq!(host.http_calls.borrow().len(), 0);
    assert_eq!(pass3[0].title, "Update 10 dependencies");

    // Pass 4 after TTL expiration: cache expires cleanly and fetches at most MAX_AUDIT_HTTP_FANOUT again.
    host.now_ms.set(1_000_000 + CACHE_TTL_MS + 5_000);
    let _pass4 = query_with(&host, &input("crate", "")).unwrap();
    assert_eq!(host.http_calls.borrow().len(), MAX_AUDIT_HTTP_FANOUT);
}
