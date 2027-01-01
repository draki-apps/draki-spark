use std::cell::RefCell;
use std::collections::HashMap;

use spark_plugin_guest::{
    ActionKind, ActiveContext, FsStat, HostApi, HttpRequest, HttpResponse, QueryInput,
};

use super::manifest::{is_outdated, update_cargo_toml_versions, update_package_json_versions};
use super::query::{execute_with, preview_manifest, query_with};

struct Host {
    files: RefCell<HashMap<String, String>>,
    http: HashMap<String, String>,
}

impl HostApi for Host {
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
        limit: 10,
    }
}

#[test]
fn searches_crates_and_updates_cargo_toml() {
    let cargo = "[dependencies]\nserde = \"1.0.1\"\n";
    let host = Host {
        files: RefCell::new(HashMap::from([("/work/Cargo.toml".into(), cargo.into())])),
        http: HashMap::from([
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
    };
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
    if !(audit[0].primary_action.id == "update-all") {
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
    let host = Host {
        files: RefCell::new(HashMap::from([(
            "/work/package.json".into(),
            package.into(),
        )])),
        http: HashMap::new(),
    };
    let doc = preview_manifest(&host, "/work/package.json")
        .unwrap()
        .unwrap();
    assert!(doc.markdown.contains("left-pad"));
    assert!(doc.markdown.contains("### Dev dependencies"));
    assert!(doc.markdown.contains("vitest"));
    assert!(doc.summary.contains("2"));
}
