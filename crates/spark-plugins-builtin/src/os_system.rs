//! Appearance, wallpaper, and operating-system settings.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use spark_core::{ItemAction, ItemKind, QueryContext, SearchItem};
use tokio_util::sync::CancellationToken;

use crate::util::{self, BuiltinPlugin, CommandOutput, HostOs, ItemDraft, ShellCommand};

pub(crate) const META: util::PluginMeta = util::PluginMeta {
    id: "os-system",
    name: "System",
    description: "Appearance, wallpapers, and system settings",
    trigger: "sys",
    icon_key: "settings",
    accent_hex: "#0A84FF",
    category: "System",
    placeholder: "Search system settings",
    debounce_ms: 20,
};

const APPLE_PREFIX: &str = "x-apple.systempreferences:";
const MAX_WALLPAPERS: usize = 200;
const MAX_WALK_DEPTH: usize = 5;

#[derive(Clone)]
pub(crate) struct OsSystemPlugin {
    config_dir: PathBuf,
    wallpaper_lock: Arc<Mutex<()>>,
}

impl OsSystemPlugin {
    pub(crate) fn new(config_dir: PathBuf) -> Self {
        Self {
            config_dir,
            wallpaper_lock: Arc::new(Mutex::new(())),
        }
    }

    pub(crate) async fn run_query(
        &self,
        ctx: &QueryContext,
        cancel: &CancellationToken,
    ) -> Vec<SearchItem> {
        if cancel.is_cancelled() {
            return Vec::new();
        }
        let text = util::search_text(ctx);
        let triggered = util::normalized_trigger(ctx).is_some();
        let wallpapers = if should_scan_wallpapers(text, triggered) {
            util::blocking(cancel, || {
                discover_wallpapers(&default_wallpaper_roots(), MAX_WALLPAPERS)
            })
            .await
            .unwrap_or_default()
        } else {
            Vec::new()
        };
        if cancel.is_cancelled() {
            return Vec::new();
        }
        build_os_items(util::host_os(), text, triggered, &wallpapers)
    }

    pub(crate) async fn run_execute(
        &self,
        action_id: &str,
        payload: &str,
        cancel: &CancellationToken,
    ) -> anyhow::Result<spark_core::PluginActionOutcome> {
        if cancel.is_cancelled() {
            anyhow::bail!("cancelled");
        }
        match action_id {
            "appearance" => self.apply_appearance(payload, cancel).await,
            "wallpaper" => self.apply_wallpaper(payload, cancel).await,
            "open-setting" => open_linux_setting(payload, cancel).await,
            other => anyhow::bail!("unsupported system action `{other}`"),
        }
    }

    async fn apply_appearance(
        &self,
        payload: &str,
        cancel: &CancellationToken,
    ) -> anyhow::Result<spark_core::PluginActionOutcome> {
        let os = util::host_os();
        let commands = match (os, payload) {
            (HostOs::Macos, "toggle") => vec![macos_toggle_command()],
            (_, "toggle") => {
                let dark = desired_dark_after_toggle(os, cancel).await?;
                set_appearance_commands(os, dark)
            }
            (_, "dark") => set_appearance_commands(os, true),
            (_, "light") => set_appearance_commands(os, false),
            (_, other) => anyhow::bail!("unsupported appearance mode `{other}`"),
        };
        for command in &commands {
            let output = util::run_command(command, cancel).await?;
            if !output.ok {
                return Err(util::command_error(&command.program, &output));
            }
        }
        let toast = match payload {
            "dark" => "Switched to Dark Mode",
            "light" => "Switched to Light Mode",
            _ => "Toggled appearance",
        };
        Ok(util::outcome(toast, true))
    }

    async fn apply_wallpaper(
        &self,
        payload: &str,
        cancel: &CancellationToken,
    ) -> anyhow::Result<spark_core::PluginActionOutcome> {
        if util::host_os() == HostOs::Windows {
            anyhow::bail!("wallpaper switching is not supported on Windows");
        }
        let chosen = {
            let _guard = util::lock(&self.wallpaper_lock);
            let wallpapers = discover_wallpapers(&default_wallpaper_roots(), MAX_WALLPAPERS);
            match payload {
                "next" => next_wallpaper(&wallpapers, &self.config_dir),
                "random" => random_wallpaper(&wallpapers),
                other => {
                    let path = PathBuf::from(other);
                    validate_image_path(&path)?;
                    Some(path)
                }
            }
        };
        let Some(path) = chosen else {
            return Ok(util::outcome("No wallpapers found", false));
        };
        for command in wallpaper_commands(util::host_os(), &path) {
            let output = util::run_command(&command, cancel).await?;
            if !output.ok {
                return Err(util::command_error(&command.program, &output));
            }
        }
        Ok(util::outcome("Wallpaper updated", true))
    }
}

impl BuiltinPlugin for OsSystemPlugin {
    fn meta(&self) -> &'static util::PluginMeta {
        &META
    }

    fn query<'a>(
        &'a self,
        ctx: &'a QueryContext,
        cancel: &'a CancellationToken,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Vec<SearchItem>> + Send + 'a>> {
        util::box_future(self.run_query(ctx, cancel))
    }

    fn execute<'a>(
        &'a self,
        action_id: &'a str,
        payload: &'a str,
        cancel: &'a CancellationToken,
    ) -> std::pin::Pin<
        Box<
            dyn std::future::Future<Output = anyhow::Result<spark_core::PluginActionOutcome>>
                + Send
                + 'a,
        >,
    > {
        util::box_future(self.run_execute(action_id, payload, cancel))
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Facet {
    Appearance,
    Wallpaper,
    Setting(&'static str),
}

struct SettingSpec {
    id: &'static str,
    title: &'static str,
    keywords: &'static [&'static str],
    macos: &'static str,
    windows: &'static str,
    gnome: &'static str,
    kde: &'static str,
}

const SETTINGS: &[SettingSpec] = &[
    SettingSpec {
        id: "wifi",
        title: "Wi-Fi",
        keywords: &[
            "wifi",
            "wi-fi",
            "wlan",
            "无线局域网",
            "无线网络",
            "无线",
            "wuxian",
            "wuxianwangluo",
        ],
        macos: "com.apple.Wi-Fi-Settings.extension",
        windows: "ms-settings:network-wifi",
        gnome: "wifi",
        kde: "kcm_networkmanagement",
    },
    SettingSpec {
        id: "bluetooth",
        title: "Bluetooth",
        keywords: &["bluetooth", "蓝牙", "lanya"],
        macos: "com.apple.BluetoothSettings",
        windows: "ms-settings:bluetooth",
        gnome: "bluetooth",
        kde: "kcm_bluetooth",
    },
    SettingSpec {
        id: "network",
        title: "Network",
        keywords: &["network", "网络", "wangluo", "代理", "网络代理", "proxy"],
        macos: "com.apple.Network-Settings.extension",
        windows: "ms-settings:network-status",
        gnome: "network",
        kde: "kcm_networkmanagement",
    },
    SettingSpec {
        id: "appearance",
        title: "Appearance",
        keywords: &[
            "appearance",
            "dark",
            "light",
            "theme",
            "外观",
            "深色",
            "深色模式",
            "暗黑模式",
            "夜间模式",
            "黑夜模式",
            "浅色",
            "浅色模式",
            "明亮模式",
            "主题",
            "自动外观",
            "waiguan",
            "shense",
            "shensemoshi",
            "anheimoshi",
            "qianse",
            "qiansemoshi",
        ],
        macos: "com.apple.Appearance-Settings.extension",
        windows: "ms-settings:personalization-colors",
        gnome: "appearance",
        kde: "kcm_colors",
    },
    SettingSpec {
        id: "wallpaper",
        title: "Wallpaper",
        keywords: &[
            "wallpaper",
            "background",
            "壁纸",
            "墙纸",
            "屏保",
            "屏幕保护",
            "屏幕保护程序",
            "bizhi",
            "qiangzhi",
        ],
        macos: "com.apple.Wallpaper-Settings.extension",
        windows: "ms-settings:personalization-background",
        gnome: "background",
        kde: "kcm_wallpaper",
    },
    SettingSpec {
        id: "displays",
        title: "Displays",
        keywords: &[
            "display",
            "displays",
            "monitor",
            "显示器",
            "屏幕",
            "分辨率",
            "亮度",
            "xianshiqi",
            "pingmu",
        ],
        macos: "com.apple.Displays-Settings.extension",
        windows: "ms-settings:display",
        gnome: "display",
        kde: "kcm_kscreen",
    },
    SettingSpec {
        id: "sound",
        title: "Sound",
        keywords: &[
            "sound", "audio", "volume", "声音", "音量", "音频", "输出", "输入", "shengyin",
            "yinliang",
        ],
        macos: "com.apple.Sound-Settings.extension",
        windows: "ms-settings:sound",
        gnome: "sound",
        kde: "kcm_pulseaudio",
    },
    SettingSpec {
        id: "notifications",
        title: "Notifications",
        keywords: &["notifications", "notification", "通知", "tongzhi"],
        macos: "com.apple.Notifications-Settings.extension",
        windows: "ms-settings:notifications",
        gnome: "notifications",
        kde: "kcm_notifications",
    },
    SettingSpec {
        id: "focus",
        title: "Focus",
        keywords: &[
            "focus",
            "do not disturb",
            "dnd",
            "专注模式",
            "专注",
            "勿扰模式",
            "勿扰",
            "wurao",
            "zhuanzhu",
        ],
        macos: "com.apple.Focus-Settings.extension",
        windows: "ms-settings:quiethours",
        gnome: "notifications",
        kde: "kcm_notifications",
    },
    SettingSpec {
        id: "keyboard",
        title: "Keyboard",
        keywords: &["keyboard", "键盘", "快捷键", "输入法", "jianpan"],
        macos: "com.apple.Keyboard-Settings.extension",
        windows: "ms-settings:devices-typing",
        gnome: "keyboard",
        kde: "kcm_keyboard",
    },
    SettingSpec {
        id: "trackpad",
        title: "Trackpad",
        keywords: &["trackpad", "触控板", "触摸板", "触控", "chukongban"],
        macos: "com.apple.Trackpad-Settings.extension",
        windows: "ms-settings:devices-touchpad",
        gnome: "mouse",
        kde: "kcm_touchpad",
    },
    SettingSpec {
        id: "mouse",
        title: "Mouse",
        keywords: &["mouse", "鼠标", "shubiao"],
        macos: "com.apple.Mouse-Settings.extension",
        windows: "ms-settings:mousetouchpad",
        gnome: "mouse",
        kde: "kcm_mouse",
    },
    SettingSpec {
        id: "privacy",
        title: "Privacy & Security",
        keywords: &[
            "privacy",
            "security",
            "隐私与安全性",
            "隐私",
            "安全性",
            "安全",
            "权限",
            "辅助功能",
            "yinsi",
            "anquan",
        ],
        macos: "com.apple.settings.PrivacySecurity.extension",
        windows: "ms-settings:privacy",
        gnome: "privacy",
        kde: "kcm_security",
    },
    SettingSpec {
        id: "battery",
        title: "Battery",
        keywords: &[
            "battery", "power", "电池", "电量", "省电", "电源", "dianchi",
        ],
        macos: "com.apple.Battery-Settings.extension",
        windows: "ms-settings:powersleep",
        gnome: "power",
        kde: "kcm_powerdevilprofilesconfig",
    },
    SettingSpec {
        id: "general",
        title: "General",
        keywords: &[
            "general",
            "about",
            "通用",
            "关于本机",
            "关于",
            "软件更新",
            "隔空投送",
            "存储空间",
            "登录项",
            "tongyong",
        ],
        macos: "com.apple.systempreferences.GeneralSettings",
        windows: "ms-settings:about",
        gnome: "system",
        kde: "kcm_about-distro",
    },
    SettingSpec {
        id: "software-update",
        title: "Software Update",
        keywords: &[
            "update",
            "software",
            "软件更新",
            "系统更新",
            "更新",
            "gengxin",
        ],
        macos: "com.apple.Software-Update-Settings.extension",
        windows: "ms-settings:windowsupdate",
        gnome: "info-overview",
        kde: "kcm_updates",
    },
    SettingSpec {
        id: "users",
        title: "Users & Groups",
        keywords: &[
            "users",
            "accounts",
            "用户与群组",
            "用户和群组",
            "用户",
            "账户",
            "帐户",
            "yonghu",
        ],
        macos: "com.apple.Users-Groups-Settings.extension",
        windows: "ms-settings:accounts",
        gnome: "user-accounts",
        kde: "kcm_users",
    },
    SettingSpec {
        id: "login-items",
        title: "Login Items",
        keywords: &[
            "login",
            "startup",
            "登录项",
            "开机启动",
            "启动项",
            "dengluxiang",
        ],
        macos: "com.apple.LoginItems-Settings.extension",
        windows: "ms-settings:startupapps",
        gnome: "applications",
        kde: "kcm_autostart",
    },
    SettingSpec {
        id: "accessibility",
        title: "Accessibility",
        keywords: &[
            "accessibility",
            "辅助功能",
            "辅助使用",
            "无障碍",
            "fuzhugongneng",
        ],
        macos: "com.apple.Accessibility-Settings.extension",
        windows: "ms-settings:easeofaccess",
        gnome: "universal-access",
        kde: "kcm_access",
    },
    SettingSpec {
        id: "control-center",
        title: "Control Center",
        keywords: &["control center", "控制中心", "kongzhizhongxin"],
        macos: "com.apple.ControlCenter-Settings.extension",
        windows: "ms-settings:taskbar",
        gnome: "multitasking",
        kde: "kcm_lookandfeel",
    },
    SettingSpec {
        id: "desktop",
        title: "Desktop & Dock",
        keywords: &[
            "desktop",
            "dock",
            "桌面与程序坞",
            "桌面和程序坞",
            "程序坞",
            "桌面",
            "chengxuwu",
        ],
        macos: "com.apple.Desktop-Settings.extension",
        windows: "ms-settings:taskbar",
        gnome: "multitasking",
        kde: "kcm_virtualdesktops",
    },
    SettingSpec {
        id: "lock-screen",
        title: "Lock Screen",
        keywords: &["lock screen", "锁定屏幕", "锁屏", "密码锁", "suoping"],
        macos: "com.apple.Lock-Screen-Settings.extension",
        windows: "ms-settings:lockscreen",
        gnome: "lock",
        kde: "kcm_screenlocker",
    },
    SettingSpec {
        id: "storage",
        title: "Storage",
        keywords: &["storage", "存储空间", "储存空间", "存储", "储存", "cunchu"],
        macos: "com.apple.settings.Storage",
        windows: "ms-settings:storagesense",
        gnome: "info-overview",
        kde: "kcm_about-distro",
    },
    SettingSpec {
        id: "date-time",
        title: "Date & Time",
        keywords: &[
            "date",
            "time",
            "日期与时间",
            "日期和时间",
            "日期",
            "时间",
            "riqi",
        ],
        macos: "com.apple.Date-Time-Settings.extension",
        windows: "ms-settings:dateandtime",
        gnome: "datetime",
        kde: "kcm_clock",
    },
    SettingSpec {
        id: "language",
        title: "Language & Region",
        keywords: &[
            "language",
            "region",
            "语言与地区",
            "语言和地区",
            "语言",
            "地区",
            "yuyan",
        ],
        macos: "com.apple.Localization-Settings.extension",
        windows: "ms-settings:regionlanguage",
        gnome: "region",
        kde: "kcm_regionandlang",
    },
    SettingSpec {
        id: "sharing",
        title: "Sharing",
        keywords: &["sharing", "共享", "gongxiang"],
        macos: "com.apple.Sharing-Settings.extension",
        windows: "ms-settings:crossdevice",
        gnome: "sharing",
        kde: "kcm_kaccounts",
    },
    SettingSpec {
        id: "vpn",
        title: "VPN",
        keywords: &["vpn", "代理", "网络代理", "proxy"],
        macos: "com.apple.NetworkExtensionSettingsUI.NESettingsUIExtension",
        windows: "ms-settings:network-vpn",
        gnome: "network",
        kde: "kcm_networkmanagement",
    },
    SettingSpec {
        id: "printers",
        title: "Printers & Scanners",
        keywords: &[
            "printers",
            "printer",
            "scanner",
            "打印机与扫描仪",
            "打印机和扫描仪",
            "打印机",
            "扫描仪",
            "打印",
            "dayinji",
        ],
        macos: "com.apple.Print-Scan-Settings.extension",
        windows: "ms-settings:printers",
        gnome: "printers",
        kde: "kcm_printer_manager",
    },
    SettingSpec {
        id: "siri",
        title: "Siri",
        keywords: &["siri", "嘿siri", "语音助手"],
        macos: "com.apple.Siri-Settings.extension",
        windows: "ms-settings:privacy-speech",
        gnome: "search",
        kde: "kcm_plasmasearch",
    },
    SettingSpec {
        id: "touch-id",
        title: "Touch ID & Password",
        keywords: &[
            "touch id", "touchid", "password", "触控id", "指纹", "密码", "zhiwen",
        ],
        macos: "com.apple.Touch-ID-Settings.extension",
        windows: "ms-settings:signinoptions",
        gnome: "user-accounts",
        kde: "kcm_users",
    },
    SettingSpec {
        id: "airdrop",
        title: "AirDrop & Handoff",
        keywords: &[
            "airdrop",
            "handoff",
            "隔空投送",
            "隔空传送",
            "接力",
            "gekongtousong",
        ],
        macos: "com.apple.AirDrop-Handoff-Settings.extension",
        windows: "ms-settings:crossdevice",
        gnome: "sharing",
        kde: "kcm_bluetooth",
    },
];

fn apple(id: &str) -> String {
    format!("{APPLE_PREFIX}{id}")
}

fn settings_catalog() -> &'static [SettingSpec] {
    SETTINGS
}

pub(crate) fn set_appearance_commands(os: HostOs, dark: bool) -> Vec<ShellCommand> {
    match os {
        HostOs::Macos => {
            let script = macos_dark_mode_script(dark);
            vec![ShellCommand::new("osascript", ["-e", script.as_str()])]
        }
        HostOs::Linux => vec![ShellCommand::new(
            "gsettings",
            [
                "set",
                "org.gnome.desktop.interface",
                "color-scheme",
                if dark { "prefer-dark" } else { "default" },
            ],
        )],
        HostOs::Windows => {
            let value = if dark { "0" } else { "1" };
            ["AppsUseLightTheme", "SystemUsesLightTheme"]
                .into_iter()
                .map(|name| windows_theme_command(name, value))
                .collect()
        }
    }
}

pub(crate) fn macos_toggle_command() -> ShellCommand {
    ShellCommand::new(
        "osascript",
        [
            "-e",
            "tell application \"System Events\" to tell appearance preferences to set dark mode to not dark mode",
        ],
    )
}

fn macos_dark_mode_script(dark: bool) -> String {
    let value = if dark { "true" } else { "false" };
    format!(
        "tell application \"System Events\" to tell appearance preferences to set dark mode to {value}"
    )
}

fn windows_theme_command(name: &str, value: &str) -> ShellCommand {
    ShellCommand::new(
        "reg",
        [
            "add",
            r"HKCU\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize",
            "/v",
            name,
            "/t",
            "REG_DWORD",
            "/d",
            value,
            "/f",
        ],
    )
}

pub(crate) fn linux_scheme_after_toggle(current: &str) -> &'static str {
    if current.contains("prefer-dark") {
        "default"
    } else {
        "prefer-dark"
    }
}

pub(crate) fn windows_should_enable_dark(reg_output: &str) -> bool {
    reg_output.contains("0x1")
}

async fn desired_dark_after_toggle(os: HostOs, cancel: &CancellationToken) -> anyhow::Result<bool> {
    match os {
        HostOs::Macos => Ok(true),
        HostOs::Linux => {
            let output = util::run_command(
                &ShellCommand::new(
                    "gsettings",
                    ["get", "org.gnome.desktop.interface", "color-scheme"],
                ),
                cancel,
            )
            .await?;
            Ok(linux_scheme_after_toggle(&output.stdout) == "prefer-dark")
        }
        HostOs::Windows => {
            let output = util::run_command(
                &ShellCommand::new(
                    "reg",
                    [
                        "query",
                        r"HKCU\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize",
                        "/v",
                        "AppsUseLightTheme",
                    ],
                ),
                cancel,
            )
            .await
            .unwrap_or(CommandOutput {
                ok: false,
                stdout: String::new(),
                stderr: String::new(),
            });
            Ok(windows_should_enable_dark(&output.stdout))
        }
    }
}

pub(crate) fn wallpaper_commands(os: HostOs, path: &Path) -> Vec<ShellCommand> {
    match os {
        HostOs::Macos => {
            let script = macos_wallpaper_script(path);
            vec![ShellCommand::new("osascript", ["-e", script.as_str()])]
        }
        HostOs::Linux => {
            let uri = file_uri(path);
            ["picture-uri", "picture-uri-dark"]
                .into_iter()
                .map(|key| {
                    ShellCommand::new(
                        "gsettings",
                        ["set", "org.gnome.desktop.background", key, &uri],
                    )
                })
                .collect()
        }
        HostOs::Windows => Vec::new(),
    }
}

fn macos_wallpaper_script(path: &Path) -> String {
    format!(
        "tell application \"System Events\" to tell every desktop to set picture to POSIX file \"{}\"",
        escape_applescript(&path.display().to_string())
    )
}

fn escape_applescript(value: &str) -> String {
    value.replace('\\', "\\\\").replace('"', "\\\"")
}

fn file_uri(path: &Path) -> String {
    url::Url::from_file_path(path)
        .map(|url| url.to_string())
        .unwrap_or_else(|_| path.display().to_string())
}

pub(crate) fn discover_wallpapers(roots: &[PathBuf], limit: usize) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for root in roots {
        if found.len() >= limit {
            break;
        }
        walk_images(root, 0, limit, &mut found);
    }
    found.sort();
    found.truncate(limit);
    found
}

fn walk_images(dir: &Path, depth: usize, limit: usize, found: &mut Vec<PathBuf>) {
    if depth > MAX_WALK_DEPTH || found.len() >= limit {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut children = Vec::new();
    for entry in entries.flatten() {
        if found.len() >= limit {
            break;
        }
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with('.') || name.ends_with(".photoslibrary") {
            continue;
        }
        let path = entry.path();
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_dir() {
            children.push(path);
        } else if file_type.is_file() && is_image(&path) {
            found.push(path);
        }
    }
    children.sort();
    for child in children {
        walk_images(&child, depth + 1, limit, found);
    }
}

fn is_image(path: &Path) -> bool {
    matches!(
        path.extension()
            .and_then(|ext| ext.to_str())
            .map(str::to_ascii_lowercase)
            .as_deref(),
        Some("jpg" | "jpeg" | "png" | "heic" | "tif" | "tiff" | "gif" | "webp" | "bmp")
    )
}

fn validate_image_path(path: &Path) -> anyhow::Result<()> {
    let rendered = path.display().to_string();
    if !path.is_absolute()
        || rendered.chars().any(|ch| matches!(ch, '\n' | '\r' | '\0'))
        || !path.is_file()
        || !is_image(path)
    {
        anyhow::bail!("wallpaper path is not an image file");
    }
    Ok(())
}

fn default_wallpaper_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    match util::host_os() {
        HostOs::Macos => {
            roots.push(PathBuf::from("/System/Library/Desktop Pictures"));
            if let Some(home) = dirs::home_dir() {
                roots.push(home.join("Pictures"));
            }
        }
        HostOs::Linux => {
            if let Some(home) = dirs::home_dir() {
                roots.push(home.join("Pictures/Wallpapers"));
            }
        }
        HostOs::Windows => {
            if let Some(home) = dirs::home_dir() {
                roots.push(home.join("Pictures"));
            }
        }
    }
    roots
}

fn next_wallpaper(wallpapers: &[PathBuf], config_dir: &Path) -> Option<PathBuf> {
    if wallpapers.is_empty() {
        return None;
    }
    let index_path = config_dir.join("wallpaper_index.txt");
    let current = std::fs::read_to_string(&index_path)
        .ok()
        .and_then(|text| text.trim().parse::<usize>().ok())
        .unwrap_or(0);
    let index = current % wallpapers.len();
    let next = (index + 1) % wallpapers.len();
    let _ = util::write_atomic(&index_path, next.to_string().as_bytes());
    wallpapers.get(index).cloned()
}

fn random_wallpaper(wallpapers: &[PathBuf]) -> Option<PathBuf> {
    if wallpapers.is_empty() {
        return None;
    }
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let len = u128::try_from(wallpapers.len()).unwrap_or(1);
    let index = usize::try_from(nanos % len).unwrap_or(0);
    wallpapers.get(index).cloned()
}

fn should_scan_wallpapers(query: &str, triggered: bool) -> bool {
    if triggered {
        return true;
    }
    matched_keywords(query).contains(&"wallpaper")
}

const GLOBAL_ALIASES: &[(&str, &str)] = &[
    ("settings", "settings"),
    ("preferences", "settings"),
    ("prefs", "settings"),
    ("设置", "settings"),
    ("系统设置", "settings"),
    ("偏好设置", "settings"),
    ("系统偏好设置", "settings"),
    ("shezhi", "settings"),
    ("xitongshezhi", "settings"),
    ("pianhaoshezhi", "settings"),
];

struct AliasHit {
    surface: &'static str,
    token: &'static str,
}

pub(crate) fn matched_keywords(query: &str) -> Vec<&'static str> {
    let folded = query.trim().to_ascii_lowercase();
    let mut hits = Vec::new();
    for spec in settings_catalog() {
        for keyword in spec.keywords {
            if alias_hits(&folded, keyword) {
                hits.push(AliasHit {
                    surface: keyword,
                    token: emitted_token(spec.id, keyword),
                });
            }
        }
    }
    for &(surface, token) in GLOBAL_ALIASES {
        if alias_hits(&folded, surface) {
            hits.push(AliasHit { surface, token });
        }
    }
    retain_longest_aliases(&mut hits);
    let specific = hits.iter().any(|hit| hit.token != "settings");
    if specific {
        hits.retain(|hit| hit.surface != "设置");
    }
    let mut tokens = Vec::new();
    for hit in hits {
        if !tokens.contains(&hit.token) {
            tokens.push(hit.token);
        }
    }
    tokens
}

fn retain_longest_aliases(hits: &mut Vec<AliasHit>) {
    let surfaces: Vec<&str> = hits.iter().map(|hit| hit.surface).collect();
    hits.retain(|hit| {
        !surfaces.iter().any(|other| {
            *other != hit.surface
                && other.chars().count() > hit.surface.chars().count()
                && other.contains(hit.surface)
        })
    });
}

fn emitted_token<'a>(setting_id: &'a str, keyword: &'a str) -> &'a str {
    if setting_id == "appearance" && is_dark_word(keyword) {
        return "dark";
    }
    if setting_id == "appearance" && is_light_word(keyword) {
        return "light";
    }
    if setting_id == "wifi" && matches!(keyword, "wi-fi" | "wifi") {
        return keyword;
    }
    setting_id
}

fn is_dark_word(keyword: &str) -> bool {
    matches!(
        keyword,
        "dark"
            | "深色"
            | "深色模式"
            | "暗黑模式"
            | "夜间模式"
            | "黑夜模式"
            | "shense"
            | "shensemoshi"
            | "anheimoshi"
            | "yejianmoshi"
    )
}

fn is_light_word(keyword: &str) -> bool {
    matches!(
        keyword,
        "light" | "浅色" | "浅色模式" | "明亮模式" | "白天模式" | "qianse" | "qiansemoshi"
    )
}

/// ASCII aliases keep word boundaries so `darkroom` does not match `dark`.
/// CJK has no spaces, so those aliases match as substrings (`隐私设置` contains `隐私`).
fn alias_hits(query: &str, surface: &str) -> bool {
    let surface = surface.trim();
    if surface.is_empty() {
        return false;
    }
    if surface.chars().any(|ch| !ch.is_ascii()) {
        return query.contains(&surface.to_ascii_lowercase());
    }
    ascii_phrase_hits(query, &surface.to_ascii_lowercase())
}

fn ascii_phrase_hits(query: &str, phrase: &str) -> bool {
    if phrase.is_empty() {
        return false;
    }
    let mut offset = 0;
    while let Some(found) = query[offset..].find(phrase) {
        let start = offset + found;
        let end = start + phrase.len();
        if ascii_boundary(query, start, end) {
            return true;
        }
        offset = start + 1;
    }
    false
}

fn ascii_boundary(query: &str, start: usize, end: usize) -> bool {
    let before = if start == 0 {
        None
    } else {
        query[..start].chars().next_back()
    };
    let after = query[end..].chars().next();
    !is_ascii_word_char(before) && !is_ascii_word_char(after)
}

fn is_ascii_word_char(ch: Option<char>) -> bool {
    ch.is_some_and(|ch| ch.is_ascii_alphanumeric() || ch == '-')
}

fn keywords_for(id: &str) -> String {
    settings_catalog()
        .iter()
        .find(|spec| spec.id == id)
        .map(|spec| spec.keywords.join(" "))
        .unwrap_or_default()
}

pub(crate) fn build_os_items(
    os: HostOs,
    query: &str,
    triggered: bool,
    wallpapers: &[PathBuf],
) -> Vec<SearchItem> {
    let mut candidates = appearance_items();
    candidates.extend(wallpaper_items(os, wallpapers));
    candidates.extend(setting_items(os));
    let keywords = matched_keywords(query);
    let selected: Vec<Candidate> = if !triggered {
        if keywords.is_empty() {
            return Vec::new();
        }
        candidates
            .into_iter()
            .filter(|candidate| facet_matches(&candidate.facet, &keywords))
            .collect()
    } else if query.trim().is_empty() {
        candidates
    } else {
        let mut scorer = util::Scorer::new(query);
        candidates
            .into_iter()
            .filter_map(|mut candidate| {
                let fields = [
                    candidate.item.title.as_str(),
                    candidate.item.subtitle.as_str(),
                    candidate.keywords.as_str(),
                ];
                if let Some(score) = scorer.score(&fields) {
                    candidate.item.score = score;
                    return Some(candidate);
                }
                if facet_matches(&candidate.facet, &keywords) {
                    candidate.item.score = 50;
                    return Some(candidate);
                }
                None
            })
            .collect()
    };
    let mut items: Vec<SearchItem> = selected
        .into_iter()
        .map(|candidate| candidate.item)
        .collect();
    util::sort_items(&mut items);
    items
}

fn facet_matches(facet: &Facet, keywords: &[&str]) -> bool {
    keywords.iter().any(|keyword| match facet {
        Facet::Appearance => matches!(*keyword, "dark" | "light" | "appearance"),
        Facet::Wallpaper => *keyword == "wallpaper",
        Facet::Setting(id) => {
            *keyword == "settings"
                || *keyword == *id
                || (*id == "wifi" && matches!(*keyword, "wifi" | "wi-fi"))
                || (*id == "displays" && *keyword == "display")
                || (*id == "appearance" && matches!(*keyword, "dark" | "light" | "appearance"))
                || (*id == "wallpaper" && *keyword == "wallpaper")
        }
    })
}

struct Candidate {
    facet: Facet,
    keywords: String,
    item: SearchItem,
}

fn appearance_items() -> Vec<Candidate> {
    [
        (
            "toggle",
            "Toggle Dark / Light Mode",
            "Switch the system appearance",
            1_000,
        ),
        (
            "dark",
            "Switch to Dark Mode",
            "Use a dark color scheme",
            990,
        ),
        (
            "light",
            "Switch to Light Mode",
            "Use a light color scheme",
            980,
        ),
    ]
    .into_iter()
    .map(|(mode, title, subtitle, score)| Candidate {
        facet: Facet::Appearance,
        keywords: keywords_for("appearance"),
        item: system_item(ItemDraft {
            id: format!("os-system:appearance:{mode}"),
            title: title.to_owned(),
            subtitle: subtitle.to_owned(),
            kind: ItemKind::SystemCommand,
            icon_key: String::new(),
            path: None,
            preview_text: None,
            badge: None,
            score,
            primary: ItemAction::ExecutePlugin {
                plugin_id: "os-system".to_owned(),
                action_id: "appearance".to_owned(),
                payload: mode.to_owned(),
            },
            secondary: Vec::new(),
        }),
    })
    .collect()
}

fn wallpaper_items(os: HostOs, wallpapers: &[PathBuf]) -> Vec<Candidate> {
    if os == HostOs::Windows {
        return Vec::new();
    }
    let mut items = vec![
        wallpaper_action(
            "next",
            "Next Wallpaper",
            "Cycle to the next discovered wallpaper",
            900,
        ),
        wallpaper_action(
            "random",
            "Random Wallpaper",
            "Pick a random discovered wallpaper",
            890,
        ),
    ];
    for path in wallpapers {
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.display().to_string());
        items.push(Candidate {
            facet: Facet::Wallpaper,
            keywords: keywords_for("wallpaper"),
            item: system_item(ItemDraft {
                id: format!("os-system:wallpaper:{}", path.display()),
                title: name,
                subtitle: util::shorten_path(path),
                kind: ItemKind::File,
                icon_key: String::new(),
                path: None,
                preview_text: None,
                badge: Some("Wallpaper".to_owned()),
                score: 700,
                primary: ItemAction::ExecutePlugin {
                    plugin_id: "os-system".to_owned(),
                    action_id: "wallpaper".to_owned(),
                    payload: path.display().to_string(),
                },
                secondary: Vec::new(),
            }),
        });
    }
    items
}

fn wallpaper_action(payload: &str, title: &str, subtitle: &str, score: i64) -> Candidate {
    Candidate {
        facet: Facet::Wallpaper,
        keywords: keywords_for("wallpaper"),
        item: system_item(ItemDraft {
            id: format!("os-system:wallpaper:{payload}"),
            title: title.to_owned(),
            subtitle: subtitle.to_owned(),
            kind: ItemKind::SystemCommand,
            icon_key: String::new(),
            path: None,
            preview_text: None,
            badge: None,
            score,
            primary: ItemAction::ExecutePlugin {
                plugin_id: "os-system".to_owned(),
                action_id: "wallpaper".to_owned(),
                payload: payload.to_owned(),
            },
            secondary: Vec::new(),
        }),
    }
}

fn setting_items(os: HostOs) -> Vec<Candidate> {
    settings_catalog()
        .into_iter()
        .map(|spec| {
            let (action, subtitle) = setting_action(os, &spec);
            Candidate {
                facet: Facet::Setting(spec.id),
                keywords: spec.keywords.join(" "),
                item: system_item(ItemDraft {
                    id: format!("os-system:setting:{}", spec.id),
                    title: spec.title.to_owned(),
                    subtitle,
                    kind: ItemKind::SystemSetting,
                    icon_key: String::new(),
                    path: None,
                    preview_text: None,
                    badge: None,
                    score: 800,
                    primary: action,
                    secondary: Vec::new(),
                }),
            }
        })
        .collect()
}

fn setting_action(os: HostOs, spec: &SettingSpec) -> (ItemAction, String) {
    match os {
        HostOs::Macos => (
            ItemAction::OpenUrl {
                url: apple(spec.macos),
            },
            format!("Open {} settings", spec.title),
        ),
        HostOs::Windows => (
            ItemAction::OpenUrl {
                url: spec.windows.to_owned(),
            },
            format!("Open {} settings", spec.title),
        ),
        HostOs::Linux => {
            let payload = serde_json::json!({
                "gnome": spec.gnome,
                "kde": spec.kde,
            })
            .to_string();
            (
                ItemAction::ExecutePlugin {
                    plugin_id: "os-system".to_owned(),
                    action_id: "open-setting".to_owned(),
                    payload,
                },
                format!("Open {} settings", spec.title),
            )
        }
    }
}

fn system_item(draft: ItemDraft) -> SearchItem {
    util::draft_item(ItemDraft {
        icon_key: "settings".to_owned(),
        path: None,
        preview_text: None,
        ..draft
    })
}

async fn open_linux_setting(
    payload: &str,
    cancel: &CancellationToken,
) -> anyhow::Result<spark_core::PluginActionOutcome> {
    if util::host_os() != HostOs::Linux {
        anyhow::bail!("opening a settings panel by command is only used on Linux");
    }
    let value: serde_json::Value = serde_json::from_str(payload)?;
    let gnome = value
        .get("gnome")
        .and_then(|entry| entry.as_str())
        .unwrap_or("");
    let kde = value
        .get("kde")
        .and_then(|entry| entry.as_str())
        .unwrap_or("");
    if !is_panel_slug(gnome) || !is_panel_slug(kde) {
        anyhow::bail!("invalid settings panel");
    }
    let command = if util::find_executable(&["gnome-control-center"], &[], &[]).is_some() {
        ShellCommand::new("gnome-control-center", [gnome])
    } else if util::find_executable(&["systemsettings"], &[], &[]).is_some() {
        ShellCommand::new("systemsettings", [kde])
    } else if util::find_executable(&["systemsettings5"], &[], &[]).is_some() {
        ShellCommand::new("systemsettings5", [kde])
    } else {
        anyhow::bail!("system settings app not found");
    };
    util::spawn_detached(&command, cancel).await?;
    Ok(util::outcome("Opened settings", true))
}

fn is_panel_slug(value: &str) -> bool {
    !value.is_empty()
        && value
            .chars()
            .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '_' || ch == '-')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn action_url(item: &SearchItem) -> String {
        match &item.primary_action {
            ItemAction::OpenUrl { url } => url.clone(),
            ItemAction::ExecutePlugin { payload, .. } => payload.clone(),
            other => format!("{other:?}"),
        }
    }

    #[test]
    fn keyword_boundaries_ignore_darkroom() {
        assert!(matched_keywords("please dark mode").contains(&"dark"));
        assert!(matched_keywords("darkroom photography").is_empty());
        assert!(matched_keywords("Wi-Fi Settings").contains(&"wi-fi"));
        assert!(matched_keywords("wallpaper").contains(&"wallpaper"));
        let dark = build_os_items(HostOs::Macos, "dark", false, &[]);
        assert!(dark.iter().any(|item| item.title == "Switch to Dark Mode"));
        assert!(build_os_items(HostOs::Macos, "darkroom", false, &[]).is_empty());
    }

    #[test]
    fn catalogs_use_platform_urls() {
        let macos = build_os_items(HostOs::Macos, "settings", false, &[]);
        assert!(macos.iter().any(|item| {
            item.title == "Wi-Fi"
                && action_url(item)
                    == "x-apple.systempreferences:com.apple.Wi-Fi-Settings.extension"
        }));
        assert!(macos.iter().any(|item| {
            item.title == "Privacy & Security"
                && action_url(item)
                    == "x-apple.systempreferences:com.apple.settings.PrivacySecurity.extension"
        }));
        assert!(macos.iter().any(|item| {
            item.title == "Login Items"
                && action_url(item)
                    == "x-apple.systempreferences:com.apple.LoginItems-Settings.extension"
        }));

        let windows = build_os_items(HostOs::Windows, "settings", false, &[]);
        for (title, url) in [
            ("Wi-Fi", "ms-settings:network-wifi"),
            ("Bluetooth", "ms-settings:bluetooth"),
            ("Appearance", "ms-settings:personalization-colors"),
            ("Wallpaper", "ms-settings:personalization-background"),
            ("Displays", "ms-settings:display"),
            ("Sound", "ms-settings:sound"),
            ("Privacy & Security", "ms-settings:privacy"),
            ("Software Update", "ms-settings:windowsupdate"),
        ] {
            assert!(
                windows
                    .iter()
                    .any(|item| item.title == title && action_url(item) == url),
                "missing {title}"
            );
        }

        let linux = build_os_items(HostOs::Linux, "wifi", false, &[]);
        assert!(linux.iter().any(|item| {
            item.title == "Wi-Fi" && action_url(item).contains("\"gnome\":\"wifi\"")
        }));
    }

    #[test]
    fn appearance_and_wallpaper_commands() {
        let dark = set_appearance_commands(HostOs::Macos, true);
        assert_eq!(dark[0].program, "osascript");
        assert!(dark[0].args[1].contains("dark mode to true"));
        let light = set_appearance_commands(HostOs::Linux, false);
        assert_eq!(
            light[0].args,
            [
                "set",
                "org.gnome.desktop.interface",
                "color-scheme",
                "default"
            ]
        );
        assert_eq!(linux_scheme_after_toggle("'prefer-dark'"), "default");
        assert_eq!(linux_scheme_after_toggle("'default'"), "prefer-dark");
        let win = set_appearance_commands(HostOs::Windows, true);
        assert_eq!(win.len(), 2);
        assert!(
            win.iter()
                .any(|command| command.args.contains(&"AppsUseLightTheme".to_owned()))
        );
        assert!(
            win.iter()
                .any(|command| command.args.iter().any(|arg| arg == "0"))
        );
        assert!(windows_should_enable_dark(
            "    AppsUseLightTheme    REG_DWORD    0x1"
        ));
        assert!(!windows_should_enable_dark(
            "    AppsUseLightTheme    REG_DWORD    0x0"
        ));
        let toggle = macos_toggle_command();
        assert!(toggle.args[1].contains("not dark mode"));

        let path = Path::new("/tmp/a\"b.png");
        let wallpaper = wallpaper_commands(HostOs::Macos, path);
        assert!(wallpaper[0].args[1].contains("every desktop"));
        assert!(wallpaper[0].args[1].contains("a\\\"b.png"));
        let linux = wallpaper_commands(HostOs::Linux, Path::new("/usr/share/backgrounds/day.png"));
        assert!(
            linux
                .iter()
                .any(|command| command.args.iter().any(|arg| arg == "picture-uri"))
        );
        assert!(
            linux
                .iter()
                .any(|command| command.args.iter().any(|arg| arg == "picture-uri-dark"))
        );
        assert!(
            linux
                .iter()
                .any(|command| { command.args.iter().any(|arg| arg.starts_with("file://")) })
        );
    }

    #[test]
    fn wallpaper_discovery_skips_non_images_and_hidden_libraries() {
        let root = std::env::temp_dir().join(format!(
            "spark-walls-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        std::fs::create_dir_all(root.join("nested")).unwrap();
        std::fs::create_dir_all(root.join(".hidden")).unwrap();
        std::fs::create_dir_all(root.join("Trip.photoslibrary")).unwrap();
        std::fs::write(root.join("keep.png"), b"png").unwrap();
        std::fs::write(root.join("nested").join("also.jpg"), b"jpg").unwrap();
        std::fs::write(root.join("notes.txt"), b"nope").unwrap();
        std::fs::write(root.join(".hidden").join("secret.png"), b"nope").unwrap();
        std::fs::write(root.join("Trip.photoslibrary").join("lib.heic"), b"nope").unwrap();
        let found = discover_wallpapers(std::slice::from_ref(&root), 20);
        let names: Vec<_> = found
            .iter()
            .filter_map(|path| {
                path.file_name()
                    .map(|name| name.to_string_lossy().into_owned())
            })
            .collect();
        assert!(names.contains(&"keep.png".to_owned()));
        assert!(names.contains(&"also.jpg".to_owned()));
        assert!(
            !names
                .iter()
                .any(|name| name == "notes.txt" || name == "secret.png" || name == "lib.heic")
        );
        let _ = std::fs::remove_dir_all(root);
    }

    fn titles(query: &str, triggered: bool) -> Vec<String> {
        build_os_items(HostOs::Macos, query, triggered, &[])
            .into_iter()
            .map(|item| item.title)
            .collect()
    }

    #[test]
    fn chinese_queries_match_globally_and_with_sys_trigger() {
        for triggered in [false, true] {
            assert!(
                titles("蓝牙", triggered)
                    .iter()
                    .any(|title| title == "Bluetooth"),
                "bluetooth triggered={triggered}"
            );
            assert!(
                titles("隐私", triggered)
                    .iter()
                    .any(|title| title == "Privacy & Security")
            );
            assert!(
                titles("显示器", triggered)
                    .iter()
                    .any(|title| title == "Displays")
            );
            assert!(
                titles("声音", triggered)
                    .iter()
                    .any(|title| title == "Sound")
            );
            assert!(
                titles("键盘", triggered)
                    .iter()
                    .any(|title| title == "Keyboard")
            );
            assert!(
                titles("深色模式", triggered)
                    .iter()
                    .any(|title| title == "Switch to Dark Mode")
            );
            assert!(
                titles("系统设置", triggered)
                    .iter()
                    .any(|title| title == "Wi-Fi")
            );
        }

        let privacy_settings = titles("隐私设置", false);
        assert!(
            privacy_settings
                .iter()
                .any(|title| title == "Privacy & Security")
        );
        assert!(!privacy_settings.iter().any(|title| title == "Wi-Fi"));

        assert!(
            titles("屏幕", false)
                .iter()
                .any(|title| title == "Displays")
        );
        assert!(
            titles("设置", false)
                .iter()
                .any(|title| title == "Bluetooth")
        );
        assert!(
            titles("外观", false)
                .iter()
                .any(|title| title == "Appearance")
        );
        assert!(
            titles("浅色模式", false)
                .iter()
                .any(|title| title == "Switch to Light Mode")
        );
        assert!(
            titles("壁纸", false)
                .iter()
                .any(|title| title == "Wallpaper")
        );
        assert!(
            titles("墙纸", false)
                .iter()
                .any(|title| title == "Next Wallpaper")
        );
        assert!(
            titles("锁屏", false)
                .iter()
                .any(|title| title == "Lock Screen")
        );
        assert!(
            titles("触控ID", false)
                .iter()
                .any(|title| title == "Touch ID & Password")
        );
        assert!(
            titles("程序坞", false)
                .iter()
                .any(|title| title == "Desktop & Dock")
        );
        assert!(
            titles("无线网络", false)
                .iter()
                .any(|title| title == "Wi-Fi")
        );
        assert!(
            !titles("无线网络", false)
                .iter()
                .any(|title| title == "Network")
        );
        assert!(titles("网络", false).iter().any(|title| title == "Network"));
        assert!(matched_keywords("请打开蓝牙").contains(&"bluetooth"));
        assert!(
            matched_keywords("wifi设置")
                .iter()
                .any(|token| { matches!(*token, "wifi" | "wi-fi") })
        );
        assert!(matched_keywords("darkroom photography").is_empty());

        let bluetooth = build_os_items(HostOs::Macos, "蓝牙", false, &[]);
        assert!(bluetooth.iter().any(|item| {
            item.title == "Bluetooth"
                && action_url(item) == "x-apple.systempreferences:com.apple.BluetoothSettings"
        }));
    }
}
