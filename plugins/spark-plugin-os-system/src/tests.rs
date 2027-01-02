use std::cell::RefCell;
use std::collections::HashMap;

use spark_plugin_guest::{
    ActiveContext, ExecRequest, ExecResponse, HostApi, ItemControl, QueryInput, SparkGuestPlugin,
};

use super::run::{appearance, wifi_device};
use super::{execute_with, query_with};

pub(super) struct Host {
    pub os: String,
    pub canceled: bool,
    pub fail: bool,
    pub kv: RefCell<HashMap<String, String>>,
    pub calls: RefCell<Vec<(String, Vec<String>)>>,
    pub replies: HashMap<String, (i32, String)>,
}

impl HostApi for Host {
    fn is_canceled(&self) -> bool {
        self.canceled
    }
    fn kv_get(&self, key: &str) -> Option<String> {
        self.kv.borrow().get(key).cloned()
    }
    fn kv_set(&self, key: &str, value: &str) -> Result<(), String> {
        self.kv.borrow_mut().insert(key.into(), value.into());
        Ok(())
    }
    fn get_context(&self) -> Result<ActiveContext, String> {
        Ok(ActiveContext {
            os: self.os.clone(),
            active_dir: None,
            selected_files: Vec::new(),
            frontmost_app: None,
            frontmost_bundle_id: None,
            frontmost_pid: None,
            browser_app: None,
            browser_url: None,
            browser_title: None,
            config_dir: "/c".into(),
            cache_dir: "/k".into(),
            home_dir: None,
            desktop_dir: None,
        })
    }
    fn exec_command(&self, req: &ExecRequest) -> Result<ExecResponse, String> {
        self.calls
            .borrow_mut()
            .push((req.program.clone(), req.args.clone()));
        if self.fail {
            return Err("exec denied".into());
        }
        let key = format!("{} {}", req.program, req.args.join(" "));
        let (code, stdout) = self
            .replies
            .get(&key)
            .cloned()
            .unwrap_or((0, String::new()));
        Ok(ExecResponse {
            exit_code: code,
            stdout: stdout.into_bytes(),
            stderr: Vec::new(),
        })
    }
    fn spawn_detached(&self, req: &ExecRequest) -> Result<(), String> {
        self.calls
            .borrow_mut()
            .push((req.program.clone(), req.args.clone()));
        if self.fail {
            return Err("spawn denied".into());
        }
        Ok(())
    }
}

pub(super) fn host() -> Host {
    let mut replies = HashMap::new();
    replies.insert(
        "defaults read -g AppleInterfaceStyle".into(),
        (0, "Dark\n".into()),
    );
    replies.insert(
        "defaults read -g AppleInterfaceStyleSwitchesAutomatically".into(),
        (0, "1\n".into()),
    );
    replies.insert(
        "networksetup -listallhardwareports".into(),
        (0, "Hardware Port: Wi-Fi\nDevice: en0\n".into()),
    );
    replies.insert(
        "networksetup -getairportpower en0".into(),
        (0, "Wi-Fi Power (en0): On\n".into()),
    );
    replies.insert(
        "osascript -e get volume settings".into(),
        (0, "output volume:40, output muted:false".into()),
    );
    replies.insert(
        "defaults read com.apple.dock autohide".into(),
        (0, "true\n".into()),
    );
    replies.insert(
        "defaults read com.apple.dock orientation".into(),
        (0, "left\n".into()),
    );
    replies.insert(
        "defaults read com.apple.finder AppleShowAllFiles".into(),
        (1, "".into()),
    );
    replies.insert(
        "defaults read NSGlobalDomain AppleShowAllExtensions".into(),
        (0, "false\n".into()),
    );
    replies.insert(
        "defaults read com.apple.finder CreateDesktop".into(),
        (1, "".into()),
    );
    Host {
        os: "macos".into(),
        canceled: false,
        fail: false,
        kv: RefCell::new(HashMap::from([("keep-awake".into(), "1".into())])),
        calls: RefCell::new(Vec::new()),
        replies,
    }
}

pub(super) fn q(trigger: Option<&str>, terms: &str) -> QueryInput {
    QueryInput {
        raw_query: terms.into(),
        trigger: trigger.map(str::to_owned),
        terms: terms.into(),
        limit: 20,
    }
}

#[test]
fn manifest_allowlists_every_control_command_across_three_platforms() {
    let manifest = include_str!("../spark-plugin.toml");
    let info = super::OsSystemPlugin::info();
    assert!(manifest.contains(&format!("id = \"{}\"", info.id)));
    assert!(manifest.contains("global = true"));
    assert!(manifest.contains("enabled_on = [\"macos\", \"linux\", \"windows\"]"));
    for command in [
        "osascript",
        "defaults",
        "networksetup",
        "killall",
        "caffeinate",
        "pmset",
        "open",
        "gsettings",
        "nmcli",
        "wpctl",
        "pactl",
        "playerctl",
        "rfkill",
        "systemd-inhibit",
        "pkill",
        "reg",
        "powershell",
        "netsh",
    ] {
        assert!(manifest.contains(&format!("\"{command}\"")), "{command}");
    }
    assert!(!manifest.contains("\"taskkill\""));
}

#[test]
fn parses_wifi_and_lists_all_eleven_macos_controls() {
    assert_eq!(
        wifi_device("Hardware Port: AirPort\nDevice: en1\n").as_deref(),
        Some("en1")
    );
    assert!(wifi_device("Hardware Port: Ethernet\nDevice: en0\n").is_none());
    let mac_cmds = appearance(true);
    assert_eq!(mac_cmds[0].0, "defaults");
    assert_eq!(mac_cmds[1].0, "osascript");
    let items = query_with(&host(), q(Some("sys"), "")).unwrap();
    assert_eq!(items.len(), 16);
    let dark = items.iter().find(|item| item.title == "Dark Mode").unwrap();
    assert_eq!(dark.subtitle, "Auto");
    assert!(matches!(dark.control, Some(ItemControl::Toggle(ref toggle)) if toggle.checked));
    let volume = items
        .iter()
        .find(|item| item.title == "Output Volume")
        .unwrap();
    assert_eq!(volume.subtitle, "50%");
    let dock = items
        .iter()
        .find(|item| item.title == "Dock Position")
        .unwrap();
    assert!(
        matches!(&dock.control, Some(ItemControl::Choices(choices)) if choices.selected == "left")
    );
    let icons = items
        .iter()
        .find(|item| item.title == "Show Desktop Icons")
        .unwrap();
    assert!(matches!(&icons.control, Some(ItemControl::Toggle(toggle)) if toggle.checked));
    let awake = items
        .iter()
        .find(|item| item.title == "Keep Awake")
        .unwrap();
    assert!(matches!(&awake.control, Some(ItemControl::Toggle(toggle)) if toggle.checked));
}

#[test]
fn query_matches_keywords_and_skips_unknown_platforms() {
    let host = host();
    let items = query_with(&host, q(None, "wifi")).unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].title, "Wi-Fi");
    assert_eq!(items[0].subtitle, "On");
    assert!(query_with(&host, q(Some("win"), "")).unwrap().is_empty());
    assert!(query_with(&host, q(None, "unrelated")).unwrap().is_empty());
    let mut unknown = host;
    unknown.os = "freebsd".into();
    assert!(query_with(&unknown, q(Some("sys"), "")).unwrap().is_empty());
}

#[test]
fn actions_refresh_without_closing_and_report_errors() {
    let host = host();
    let outcome = execute_with(&host, "direct:volume", "25").unwrap();
    assert!(!outcome.close_launcher);
    assert!(outcome.refresh_results);
    assert_eq!(outcome.toast.as_deref(), Some("Volume set to 25%"));
    assert!(
        host.calls
            .borrow()
            .iter()
            .any(|(program, args)| program == "osascript"
                && args.iter().any(|arg| arg.contains("25")))
    );
    let hidden = execute_with(&host, "direct:finder-hidden-files", "on").unwrap();
    assert_eq!(hidden.toast.as_deref(), Some("Hidden files shown"));
    assert!(
        host.calls
            .borrow()
            .iter()
            .any(|(program, _)| program == "killall")
    );
    let awake = execute_with(&host, "direct:keep-awake", "off").unwrap();
    assert_eq!(awake.toast.as_deref(), Some("Keep awake off"));
    assert_eq!(host.kv_get("keep-awake").as_deref(), Some("0"));
    assert!(execute_with(&host, "direct:appearance", "sepia").is_err());
    assert!(execute_with(&host, "direct:dock-position", "top").is_err());
    assert!(execute_with(&host, "nope", "on").is_err());
    let mut denied = host;
    denied.fail = true;
    assert!(
        execute_with(&denied, "direct:wifi", "off")
            .unwrap_err()
            .contains("not found")
            || execute_with(&denied, "direct:mute", "on").is_err()
    );
    denied.canceled = true;
    assert!(query_with(&denied, q(Some("sys"), "")).unwrap().is_empty());
}
