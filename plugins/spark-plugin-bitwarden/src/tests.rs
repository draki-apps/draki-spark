use spark_plugin_guest::{
    ActionKind, ActiveContext, ExecRequest, ExecResponse, HostApi, QueryInput,
};

use super::guest::{execute_with, query_with};
use super::r#match::{
    DOMAIN_BOOST, EXACT_HOST_BOOST, HostMatch, best_uri_match, boosted_score, parse_active_http_url,
};

struct BwHost {
    os: String,
    status: Result<(i32, String, String), String>,
    items: Result<(i32, String, String), String>,
    totp_code: String,
}

impl Default for BwHost {
    fn default() -> Self {
        Self {
            os: "macos".into(),
            status: Ok((0, r#"{"status":"unlocked"}"#.into(), String::new())),
            items: Ok((0, "[]".into(), String::new())),
            totp_code: "654321".into(),
        }
    }
}

impl HostApi for BwHost {
    fn get_context(&self) -> Result<ActiveContext, String> {
        Ok(ActiveContext {
            os: self.os.clone(),
            active_dir: None,
            selected_files: Vec::new(),
            frontmost_app: None,
            frontmost_bundle_id: None,
            frontmost_pid: None,
            browser_app: Some("Safari".into()),
            browser_url: Some("https://login.github.com/session".into()),
            browser_title: None,
            config_dir: "/cfg".into(),
            cache_dir: "/cache".into(),
            home_dir: None,
            desktop_dir: None,
        })
    }
    fn exec_command(&self, req: &ExecRequest) -> Result<ExecResponse, String> {
        let first = req.args.first().map(String::as_str);
        if first == Some("status") {
            let (exit_code, out, err) = self.status.clone()?;
            return Ok(ExecResponse {
                exit_code,
                stdout: out.into_bytes(),
                stderr: err.into_bytes(),
            });
        }
        if first == Some("get") && req.args.get(1).map(String::as_str) == Some("totp") {
            return Ok(ExecResponse {
                exit_code: 0,
                stdout: format!("{}\n", self.totp_code).into_bytes(),
                stderr: Vec::new(),
            });
        }
        let (exit_code, out, err) = self.items.clone()?;
        Ok(ExecResponse {
            exit_code,
            stdout: out.into_bytes(),
            stderr: err.into_bytes(),
        })
    }
}

fn bw_query(terms: &str) -> QueryInput {
    QueryInput {
        raw_query: if terms.is_empty() {
            "bw".into()
        } else {
            format!("bw {terms}")
        },
        trigger: Some("bw".into()),
        terms: terms.into(),
        limit: 8,
    }
}

#[test]
fn domain_match_adds_three_thousand_and_exact_adds_thirty_five_hundred() {
    let active = parse_active_http_url("https://login.github.com/session").unwrap();
    let exact = best_uri_match(&["https://login.github.com".into()], &active);
    assert_eq!(exact, Some(HostMatch::Exact));
    assert_eq!(
        boosted_score(Some(10), exact, false),
        Some(10 + EXACT_HOST_BOOST)
    );
    let domain = best_uri_match(&["github.com".into()], &active);
    assert_eq!(domain, Some(HostMatch::Domain));
    assert_eq!(boosted_score(None, domain, true), Some(DOMAIN_BOOST));
}

#[test]
fn rows_badge_the_current_site_without_a_password() {
    let host = BwHost {
        items: Ok((
            0,
            r#"[{"id":"abc","type":1,"name":"GitHub","login":{"username":"ada","password":"s3cret","uris":[{"uri":"https://github.com"}]}}]"#.into(),
            String::new(),
        )),
        ..BwHost::default()
    };
    let items = query_with(&host, &bw_query("")).unwrap();
    assert_eq!(items[0].badge.as_deref(), Some("Current Site"));
    assert!(items[0].score >= DOMAIN_BOOST);
    let blob = format!(
        "{} {} {:?}",
        items[0].title, items[0].subtitle, items[0].preview_text
    );
    assert!(!blob.contains("s3cret"));
    assert!(
        !items[0]
            .secondary_actions
            .iter()
            .any(|action| action.id == "copy_totp")
    );
}

#[test]
fn exposes_copy_totp_only_when_totp_is_configured_and_never_leaks_totp_seed() {
    let host = BwHost {
        items: Ok((
            0,
            r#"[
                {"id":"with-2fa","type":1,"name":"GitHub Prod","login":{"username":"ops","password":"pw1","totp":"JBSWY3DPEHPK3PXP","uris":[{"uri":"https://github.com"}]}},
                {"id":"no-2fa","type":1,"name":"GitHub Sandbox","login":{"username":"dev","password":"pw2","totp":null,"uris":[{"uri":"https://example.com"}]}}
            ]"#
            .into(),
            String::new(),
        )),
        totp_code: "482910".into(),
        ..BwHost::default()
    };
    let items = query_with(&host, &bw_query("github")).unwrap();
    assert_eq!(items.len(), 2);
    let prod = items.iter().find(|i| i.title == "GitHub Prod").unwrap();
    let sandbox = items.iter().find(|i| i.title == "GitHub Sandbox").unwrap();

    let totp_action = prod
        .secondary_actions
        .iter()
        .find(|a| a.id == "copy_totp")
        .expect("expected copy_totp secondary action");
    assert_eq!(totp_action.label, "Copy TOTP");
    assert_eq!(totp_action.kind, ActionKind::PluginExecute);
    assert_eq!(totp_action.target, "with-2fa");
    assert!(prod.subtitle.contains("TOTP"));
    assert!(!prod.subtitle.contains("JBSWY3DPEHPK3PXP"));
    assert!(
        !sandbox
            .secondary_actions
            .iter()
            .any(|a| a.id == "copy_totp")
    );

    let outcome = execute_with(&host, "copy_totp", "with-2fa").unwrap();
    assert_eq!(outcome.copy_text.as_deref(), Some("482910"));
    assert!(outcome.close_launcher);
    assert!(!outcome.toast.as_deref().unwrap_or("").contains("482910"));
}

#[test]
fn missing_bw_session_and_cli_errors_display_actionable_setup_hints() {
    let mac_locked = BwHost {
        os: "macos".into(),
        status: Ok((0, r#"{"status":"locked"}"#.into(), String::new())),
        ..BwHost::default()
    };
    let hint = &query_with(&mac_locked, &bw_query("")).unwrap()[0];
    assert_eq!(hint.id, "bitwarden:guide:missing-session");
    assert!(hint.title.contains("BW_SESSION"));
    assert_eq!(hint.primary_action.kind, ActionKind::CopyText);
    assert!(
        hint.primary_action
            .target
            .contains("launchctl setenv BW_SESSION")
    );
    assert!(hint.primary_action.target.contains("bw unlock --raw"));

    let list_locked = BwHost {
        os: "linux".into(),
        status: Ok((0, r#"{"status":"unlocked"}"#.into(), String::new())),
        items: Ok((1, String::new(), "Vault is locked.".into())),
        ..BwHost::default()
    };
    let linux_hint = &query_with(&list_locked, &bw_query("github")).unwrap()[0];
    assert_eq!(linux_hint.id, "bitwarden:guide:missing-session");
    assert!(
        linux_hint
            .primary_action
            .target
            .contains("systemctl --user set-environment BW_SESSION")
    );

    let missing_cli = BwHost {
        os: "macos".into(),
        status: Err("command not found: bw".into()),
        ..BwHost::default()
    };
    let install = &query_with(&missing_cli, &bw_query("")).unwrap()[0];
    assert_eq!(install.id, "bitwarden:guide:install");
    assert_eq!(install.primary_action.target, "brew install bitwarden-cli");
}
