//! Appearance, wallpaper, and operating-system settings.

use std::path::{Path, PathBuf};
#[cfg(any(target_os = "macos", test))]
use std::sync::MutexGuard;
use std::sync::{Arc, Mutex};
#[cfg(target_os = "macos")]
use std::time::Duration;
use std::time::{SystemTime, UNIX_EPOCH};

#[cfg(target_os = "macos")]
use spark_core::PluginActionOutcome;
#[cfg(any(target_os = "macos", test))]
use spark_core::{ControlChoice, ItemControl};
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
    #[cfg(target_os = "macos")]
    direct: Arc<DirectRuntime>,
}

impl OsSystemPlugin {
    pub(crate) fn new(config_dir: PathBuf) -> Self {
        Self {
            config_dir,
            wallpaper_lock: Arc::new(Mutex::new(())),
            #[cfg(target_os = "macos")]
            direct: Arc::new(DirectRuntime::new()),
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
        #[cfg(target_os = "macos")]
        let items = {
            let items = build_os_items(util::host_os(), text, triggered, &wallpapers);
            self.attach_direct_controls(text, triggered, items, cancel)
                .await
        };
        #[cfg(not(target_os = "macos"))]
        let items = build_os_items(util::host_os(), text, triggered, &wallpapers);
        items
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
            #[cfg(target_os = "macos")]
            action_id if action_id.starts_with("direct:") => {
                self.apply_direct(action_id, payload, cancel).await
            }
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
    if !surface.is_ascii() {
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
        .iter()
        .map(|spec| {
            let (action, subtitle) = setting_action(os, spec);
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

pub fn direct_action_restarts_ui(action_id: &str) -> bool {
    action_id.starts_with("direct:dock-") || action_id.starts_with("direct:finder-")
}

#[cfg(any(target_os = "macos", test))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DirectControl {
    DarkMode,
    Appearance,
    Wifi,
    Mute,
    Volume,
    DockAutoHide,
    DockPosition,
    HiddenFiles,
    FileExtensions,
    DesktopIcons,
    KeepAwake,
}

#[cfg(any(target_os = "macos", test))]
impl DirectControl {
    const ALL: [Self; 11] = [
        Self::DarkMode,
        Self::Appearance,
        Self::Wifi,
        Self::Mute,
        Self::Volume,
        Self::DockAutoHide,
        Self::DockPosition,
        Self::HiddenFiles,
        Self::FileExtensions,
        Self::DesktopIcons,
        Self::KeepAwake,
    ];

    fn item_id(self) -> &'static str {
        match self {
            Self::DarkMode => "os-system:direct:dark-mode",
            Self::Appearance => "os-system:direct:appearance",
            Self::Wifi => "os-system:direct:wifi",
            Self::Mute => "os-system:direct:mute",
            Self::Volume => "os-system:direct:volume",
            Self::DockAutoHide => "os-system:direct:dock-autohide",
            Self::DockPosition => "os-system:direct:dock-position",
            Self::HiddenFiles => "os-system:direct:hidden-files",
            Self::FileExtensions => "os-system:direct:file-extensions",
            Self::DesktopIcons => "os-system:direct:desktop-icons",
            Self::KeepAwake => "os-system:direct:keep-awake",
        }
    }

    fn action_id(self) -> &'static str {
        match self {
            Self::DarkMode => "direct:dark-mode",
            Self::Appearance => "direct:appearance",
            Self::Wifi => "direct:wifi",
            Self::Mute => "direct:mute",
            Self::Volume => "direct:volume",
            Self::DockAutoHide => "direct:dock-autohide",
            Self::DockPosition => "direct:dock-position",
            Self::HiddenFiles => "direct:finder-hidden-files",
            Self::FileExtensions => "direct:finder-file-extensions",
            Self::DesktopIcons => "direct:finder-desktop-icons",
            Self::KeepAwake => "direct:keep-awake",
        }
    }

    fn title(self) -> &'static str {
        match self {
            Self::DarkMode => "Dark Mode",
            Self::Appearance => "Appearance",
            Self::Wifi => "Wi-Fi",
            Self::Mute => "Mute Sound",
            Self::Volume => "Output Volume",
            Self::DockAutoHide => "Dock Auto-Hide",
            Self::DockPosition => "Dock Position",
            Self::HiddenFiles => "Show Hidden Files",
            Self::FileExtensions => "Show File Extensions",
            Self::DesktopIcons => "Show Desktop Icons",
            Self::KeepAwake => "Keep Awake",
        }
    }

    fn icon_key(self) -> &'static str {
        match self {
            Self::DarkMode | Self::Appearance => "theme",
            Self::Wifi => "network",
            Self::Mute | Self::Volume => "sound",
            Self::DockAutoHide | Self::DockPosition => "dock",
            Self::HiddenFiles | Self::FileExtensions | Self::DesktopIcons => "finder",
            Self::KeepAwake => "power",
        }
    }

    fn settings_id(self) -> &'static str {
        match self {
            Self::DarkMode | Self::Appearance => "appearance",
            Self::Wifi => "wifi",
            Self::Mute | Self::Volume => "sound",
            Self::DockAutoHide
            | Self::DockPosition
            | Self::HiddenFiles
            | Self::FileExtensions
            | Self::DesktopIcons => "desktop",
            Self::KeepAwake => "battery",
        }
    }
}

#[cfg(any(target_os = "macos", test))]
const DIRECT_KEYWORDS: &[(DirectControl, &str)] = &[
    (DirectControl::DarkMode, "dark mode"),
    (DirectControl::DarkMode, "dark"),
    (DirectControl::DarkMode, "深色模式"),
    (DirectControl::DarkMode, "深色"),
    (DirectControl::Appearance, "appearance"),
    (DirectControl::Appearance, "theme"),
    (DirectControl::Appearance, "light"),
    (DirectControl::Appearance, "dark"),
    (DirectControl::Appearance, "auto"),
    (DirectControl::Appearance, "外观"),
    (DirectControl::Appearance, "浅色"),
    (DirectControl::Appearance, "深色"),
    (DirectControl::Appearance, "自动"),
    (DirectControl::Wifi, "wi-fi"),
    (DirectControl::Wifi, "wifi"),
    (DirectControl::Wifi, "无线网络"),
    (DirectControl::Mute, "mute"),
    (DirectControl::Mute, "静音"),
    (DirectControl::Volume, "volume"),
    (DirectControl::Volume, "音量"),
    (DirectControl::DockAutoHide, "auto-hide"),
    (DirectControl::DockAutoHide, "autohide"),
    (DirectControl::DockAutoHide, "dock"),
    (DirectControl::DockAutoHide, "程序坞"),
    (DirectControl::DockPosition, "dock position"),
    (DirectControl::DockPosition, "dock"),
    (DirectControl::DockPosition, "程序坞"),
    (DirectControl::HiddenFiles, "hidden files"),
    (DirectControl::HiddenFiles, "show hidden"),
    (DirectControl::HiddenFiles, "隐藏文件"),
    (DirectControl::FileExtensions, "file extensions"),
    (DirectControl::FileExtensions, "extensions"),
    (DirectControl::FileExtensions, "扩展名"),
    (DirectControl::DesktopIcons, "desktop icons"),
    (DirectControl::DesktopIcons, "桌面图标"),
    (DirectControl::KeepAwake, "keep awake"),
    (DirectControl::KeepAwake, "keep-awake"),
    (DirectControl::KeepAwake, "caffeinate"),
    (DirectControl::KeepAwake, "防休眠"),
    (DirectControl::KeepAwake, "保持唤醒"),
];

#[cfg(any(target_os = "macos", test))]
fn matched_direct_controls(query: &str) -> Vec<DirectControl> {
    let folded = query.trim().to_ascii_lowercase();
    DirectControl::ALL
        .into_iter()
        .filter(|control| {
            DIRECT_KEYWORDS
                .iter()
                .any(|(candidate, surface)| candidate == control && alias_hits(&folded, surface))
        })
        .collect()
}

#[cfg(any(target_os = "macos", test))]
fn relevant_direct_controls(query: &str, triggered: bool) -> Vec<DirectControl> {
    let matched = matched_direct_controls(query);
    if !matched.is_empty() {
        return matched;
    }
    if triggered && query.trim().is_empty() {
        return DirectControl::ALL.to_vec();
    }
    Vec::new()
}

#[cfg(target_os = "macos")]
#[derive(Debug, Clone, PartialEq, Eq)]
struct AppearanceReading {
    dark: bool,
    auto: bool,
}

#[cfg(any(target_os = "macos", test))]
#[derive(Debug, Clone, PartialEq, Eq)]
struct VolumeSettings {
    output: u8,
    muted: bool,
}

#[cfg(any(target_os = "macos", test))]
#[derive(Debug, Clone, PartialEq, Eq)]
struct DirectSnapshot {
    dark: bool,
    auto: bool,
    wifi_device: Option<String>,
    wifi_on: bool,
    muted: bool,
    output_volume: u8,
    dock_autohide: bool,
    dock_position: String,
    hidden_files: bool,
    file_extensions: bool,
    desktop_icons: bool,
    keep_awake: bool,
}

#[cfg(any(target_os = "macos", test))]
impl Default for DirectSnapshot {
    fn default() -> Self {
        Self {
            dark: false,
            auto: false,
            wifi_device: None,
            wifi_on: false,
            muted: false,
            output_volume: 50,
            dock_autohide: false,
            dock_position: "bottom".to_owned(),
            hidden_files: false,
            file_extensions: false,
            desktop_icons: true,
            keep_awake: false,
        }
    }
}

#[cfg(any(target_os = "macos", test))]
fn direct_item(control: DirectControl, snap: &DirectSnapshot) -> SearchItem {
    match control {
        DirectControl::DarkMode => {
            let subtitle = if snap.auto {
                "Auto"
            } else if snap.dark {
                "On"
            } else {
                "Off"
            };
            toggle_item(control, snap.dark, subtitle)
        }
        DirectControl::Appearance => {
            let (selected, subtitle) = if snap.auto {
                ("auto", "Auto")
            } else if snap.dark {
                ("dark", "Dark")
            } else {
                ("light", "Light")
            };
            choices_item(
                control,
                selected,
                subtitle,
                &[("light", "Light"), ("dark", "Dark"), ("auto", "Auto")],
            )
        }
        DirectControl::Wifi => {
            let subtitle = if snap.wifi_device.is_none() {
                "No Wi-Fi device"
            } else if snap.wifi_on {
                "On"
            } else {
                "Off"
            };
            toggle_item(
                control,
                snap.wifi_on && snap.wifi_device.is_some(),
                subtitle,
            )
        }
        DirectControl::Mute => toggle_item(
            control,
            snap.muted,
            if snap.muted { "Muted" } else { "Unmuted" },
        ),
        DirectControl::Volume => {
            let selected = selected_volume_choice(snap.output_volume, snap.muted);
            let subtitle = if selected == "mute" {
                "Muted".to_owned()
            } else {
                format!("{selected}%")
            };
            choices_item(
                control,
                selected,
                &subtitle,
                &[
                    ("mute", "Mute"),
                    ("25", "25%"),
                    ("50", "50%"),
                    ("75", "75%"),
                    ("100", "100%"),
                ],
            )
        }
        DirectControl::DockAutoHide => toggle_item(
            control,
            snap.dock_autohide,
            if snap.dock_autohide { "On" } else { "Off" },
        ),
        DirectControl::DockPosition => {
            let selected = parse_dock_orientation(&snap.dock_position, true);
            let subtitle = match selected {
                "left" => "Left",
                "right" => "Right",
                _ => "Bottom",
            };
            choices_item(
                control,
                selected,
                subtitle,
                &[("left", "Left"), ("bottom", "Bottom"), ("right", "Right")],
            )
        }
        DirectControl::HiddenFiles => toggle_item(
            control,
            snap.hidden_files,
            if snap.hidden_files { "Shown" } else { "Hidden" },
        ),
        DirectControl::FileExtensions => toggle_item(
            control,
            snap.file_extensions,
            if snap.file_extensions {
                "Shown"
            } else {
                "Hidden"
            },
        ),
        DirectControl::DesktopIcons => toggle_item(
            control,
            snap.desktop_icons,
            if snap.desktop_icons {
                "Shown"
            } else {
                "Hidden"
            },
        ),
        DirectControl::KeepAwake => toggle_item(
            control,
            snap.keep_awake,
            if snap.keep_awake { "On" } else { "Off" },
        ),
    }
}

#[cfg(any(target_os = "macos", test))]
fn toggle_item(control: DirectControl, checked: bool, subtitle: &str) -> SearchItem {
    let action = plugin_action(control.action_id(), if checked { "off" } else { "on" });
    draft_direct(
        control,
        subtitle,
        action.clone(),
        Some(ItemControl::Toggle { checked, action }),
    )
}

#[cfg(any(target_os = "macos", test))]
fn choices_item(
    control: DirectControl,
    selected: &str,
    subtitle: &str,
    options: &[(&str, &str)],
) -> SearchItem {
    let options: Vec<ControlChoice> = options
        .iter()
        .map(|(value, label)| ControlChoice {
            value: (*value).to_owned(),
            label: (*label).to_owned(),
            action: plugin_action(control.action_id(), value),
        })
        .collect();
    let primary = next_choice(&options, selected).action.clone();
    draft_direct(
        control,
        subtitle,
        primary,
        Some(ItemControl::Choices {
            selected: selected.to_owned(),
            options,
        }),
    )
}

#[cfg(any(target_os = "macos", test))]
fn next_choice<'a>(options: &'a [ControlChoice], selected: &str) -> &'a ControlChoice {
    let index = options.iter().position(|option| option.value == selected);
    match index {
        Some(index) => &options[(index + 1) % options.len()],
        None => &options[0],
    }
}

#[cfg(any(target_os = "macos", test))]
fn draft_direct(
    control: DirectControl,
    subtitle: &str,
    primary: ItemAction,
    control_ui: Option<ItemControl>,
) -> SearchItem {
    util::draft_item_with_control(
        ItemDraft {
            id: control.item_id().to_owned(),
            title: control.title().to_owned(),
            subtitle: subtitle.to_owned(),
            kind: ItemKind::SystemCommand,
            icon_key: control.icon_key().to_owned(),
            path: None,
            preview_text: None,
            badge: None,
            score: 1_200,
            primary,
            secondary: settings_secondary(control.settings_id()),
        },
        control_ui,
    )
}

#[cfg(any(target_os = "macos", test))]
fn settings_secondary(setting_id: &str) -> Vec<spark_core::NamedAction> {
    let Some(spec) = settings_catalog().iter().find(|spec| spec.id == setting_id) else {
        return Vec::new();
    };
    let (action, _) = setting_action(HostOs::Macos, spec);
    vec![util::named_with_icon(
        "open-settings",
        "Open System Settings",
        "",
        "settings",
        action,
    )]
}

#[cfg(any(target_os = "macos", test))]
fn plugin_action(action_id: &str, payload: &str) -> ItemAction {
    ItemAction::ExecutePlugin {
        plugin_id: "os-system".to_owned(),
        action_id: action_id.to_owned(),
        payload: payload.to_owned(),
    }
}

#[cfg(target_os = "macos")]
fn direct_outcome(toast: impl Into<String>) -> PluginActionOutcome {
    PluginActionOutcome {
        close_launcher: false,
        refresh_results: true,
        toast: Some(toast.into()),
        ..PluginActionOutcome::default()
    }
}

#[cfg(any(target_os = "macos", test))]
fn parse_interface_style(stdout: &str, ok: bool) -> bool {
    ok && stdout.trim().eq_ignore_ascii_case("Dark")
}

#[cfg(any(target_os = "macos", test))]
fn defaults_bool(stdout: &str, ok: bool, missing: bool) -> bool {
    if !ok {
        return missing;
    }
    match stdout.trim().to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" => true,
        "0" | "false" | "no" => false,
        _ => missing,
    }
}

#[cfg(any(target_os = "macos", test))]
fn parse_dock_orientation(stdout: &str, ok: bool) -> &'static str {
    if !ok {
        return "bottom";
    }
    match stdout.trim().to_ascii_lowercase().as_str() {
        "left" => "left",
        "right" => "right",
        "bottom" => "bottom",
        _ => "bottom",
    }
}

#[cfg(any(target_os = "macos", test))]
fn parse_wifi_device(output: &str) -> Option<String> {
    let mut wifi_port = false;
    for line in output.lines() {
        let line = line.trim();
        if let Some(port) = line.strip_prefix("Hardware Port:") {
            let port = port.trim();
            wifi_port = port.eq_ignore_ascii_case("Wi-Fi") || port.eq_ignore_ascii_case("AirPort");
        } else if wifi_port && let Some(device) = line.strip_prefix("Device:") {
            let device = device.trim();
            if !device.is_empty() && device.chars().all(|ch| ch.is_ascii_alphanumeric()) {
                return Some(device.to_owned());
            }
            wifi_port = false;
        }
    }
    None
}

#[cfg(any(target_os = "macos", test))]
fn parse_airport_power(output: &str) -> Option<bool> {
    let lower = output.to_ascii_lowercase();
    if lower.contains(": on") {
        Some(true)
    } else if lower.contains(": off") {
        Some(false)
    } else {
        None
    }
}

#[cfg(any(target_os = "macos", test))]
fn parse_volume_settings(output: &str) -> VolumeSettings {
    let mut output_volume = 50_u8;
    let mut muted = false;
    for part in output.split(',') {
        let part = part.trim();
        if let Some(value) = part.strip_prefix("output volume:") {
            if let Ok(parsed) = value.trim().parse::<u8>() {
                output_volume = parsed.min(100);
            }
        } else if let Some(value) = part.strip_prefix("output muted:") {
            muted = value.trim().eq_ignore_ascii_case("true");
        }
    }
    VolumeSettings {
        output: output_volume,
        muted,
    }
}

#[cfg(any(target_os = "macos", test))]
fn selected_volume_choice(volume: u8, muted: bool) -> &'static str {
    if muted || volume == 0 {
        return "mute";
    }
    let nearest = [25_u8, 50, 75, 100]
        .into_iter()
        .min_by_key(|step| (i16::from(volume) - i16::from(*step)).abs())
        .unwrap_or(25);
    match nearest {
        25 => "25",
        50 => "50",
        75 => "75",
        _ => "100",
    }
}

#[cfg(any(target_os = "macos", test))]
fn explicit_appearance_commands(dark: bool) -> Vec<ShellCommand> {
    let mut commands = vec![ShellCommand::new(
        "defaults",
        [
            "write",
            "-g",
            "AppleInterfaceStyleSwitchesAutomatically",
            "-bool",
            "false",
        ],
    )];
    commands.extend(set_appearance_commands(HostOs::Macos, dark));
    commands
}

#[cfg(target_os = "macos")]
fn auto_appearance_commands() -> Vec<ShellCommand> {
    vec![ShellCommand::new(
        "defaults",
        [
            "write",
            "-g",
            "AppleInterfaceStyleSwitchesAutomatically",
            "-bool",
            "true",
        ],
    )]
}

#[cfg(target_os = "macos")]
fn wifi_power_commands(device: &str, on: bool) -> Vec<ShellCommand> {
    vec![ShellCommand::new(
        "networksetup",
        ["-setairportpower", device, if on { "on" } else { "off" }],
    )]
}

#[cfg(target_os = "macos")]
fn mute_commands(muted: bool) -> Vec<ShellCommand> {
    let script = if muted {
        "set volume with output muted"
    } else {
        "set volume without output muted"
    };
    vec![ShellCommand::new("osascript", ["-e", script])]
}

#[cfg(any(target_os = "macos", test))]
fn volume_commands(choice: &str) -> anyhow::Result<Vec<ShellCommand>> {
    let script = match choice {
        "mute" => "set volume with output muted".to_owned(),
        "25" | "50" | "75" | "100" => {
            format!("set volume output volume {choice} without output muted")
        }
        other => anyhow::bail!("unsupported volume `{other}`"),
    };
    Ok(vec![ShellCommand::new(
        "osascript",
        [String::from("-e"), script],
    )])
}

#[cfg(any(target_os = "macos", test))]
fn defaults_bool_restart(domain: &str, key: &str, value: bool, process: &str) -> Vec<ShellCommand> {
    vec![
        ShellCommand::new(
            "defaults",
            [
                "write",
                domain,
                key,
                "-bool",
                if value { "true" } else { "false" },
            ],
        ),
        ShellCommand::new("killall", [process]),
    ]
}

#[cfg(any(target_os = "macos", test))]
fn dock_position_commands(position: &str) -> anyhow::Result<Vec<ShellCommand>> {
    let position = match position {
        "left" | "bottom" | "right" => position,
        other => anyhow::bail!("unsupported dock position `{other}`"),
    };
    Ok(vec![
        ShellCommand::new(
            "defaults",
            ["write", "com.apple.dock", "orientation", position],
        ),
        ShellCommand::new("killall", ["Dock"]),
    ])
}

#[cfg(any(target_os = "macos", test))]
fn keep_awake_argv() -> (&'static str, &'static [&'static str]) {
    ("caffeinate", &["-d", "-i"])
}

#[cfg(target_os = "macos")]
fn parse_on_off(payload: &str) -> anyhow::Result<bool> {
    match payload {
        "on" => Ok(true),
        "off" => Ok(false),
        other => anyhow::bail!("unsupported toggle `{other}`"),
    }
}

#[cfg(any(target_os = "macos", test))]
struct ChildSlot {
    child: Mutex<Option<std::process::Child>>,
}

#[cfg(any(target_os = "macos", test))]
impl ChildSlot {
    fn new() -> Self {
        Self {
            child: Mutex::new(None),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Option<std::process::Child>> {
        self.child.lock().unwrap_or_else(|err| err.into_inner())
    }

    fn is_running(&self) -> bool {
        let mut guard = self.lock();
        let running = match guard.as_mut() {
            Some(child) => child_running(child),
            None => false,
        };
        if !running {
            *guard = None;
        }
        running
    }

    #[cfg(all(test, unix))]
    fn pid(&self) -> Option<u32> {
        self.lock().as_ref().map(std::process::Child::id)
    }

    fn set_enabled(&self, enabled: bool, program: &str, args: &[&str]) -> anyhow::Result<()> {
        let mut guard = self.lock();
        if enabled {
            if let Some(child) = guard.as_mut()
                && child_running(child)
            {
                return Ok(());
            }
            reap_child(guard.take());
            let mut command = std::process::Command::new(program);
            command
                .args(args)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null());
            let child = command
                .spawn()
                .map_err(|err| anyhow::anyhow!("failed to spawn {program}: {err}"))?;
            *guard = Some(child);
            Ok(())
        } else {
            reap_child(guard.take());
            Ok(())
        }
    }
}

#[cfg(any(target_os = "macos", test))]
impl Drop for ChildSlot {
    fn drop(&mut self) {
        let mut guard = self.child.lock().unwrap_or_else(|err| err.into_inner());
        reap_child(guard.take());
    }
}

#[cfg(any(target_os = "macos", test))]
fn child_running(child: &mut std::process::Child) -> bool {
    matches!(child.try_wait(), Ok(None))
}

#[cfg(any(target_os = "macos", test))]
fn reap_child(child: Option<std::process::Child>) {
    let Some(mut child) = child else {
        return;
    };
    let _ = child.kill();
    let _ = child.wait();
}

#[cfg(target_os = "macos")]
enum WifiDeviceCache {
    Unknown,
    Missing,
    Found(String),
}

#[cfg(target_os = "macos")]
struct DirectRuntime {
    appearance: util::Cache<AppearanceReading>,
    wifi_device: Mutex<WifiDeviceCache>,
    wifi_power: util::Cache<bool>,
    volume: util::Cache<VolumeSettings>,
    dock_autohide: util::Cache<bool>,
    dock_position: util::Cache<String>,
    hidden_files: util::Cache<bool>,
    file_extensions: util::Cache<bool>,
    desktop_icons: util::Cache<bool>,
    keep_awake: ChildSlot,
}

#[cfg(target_os = "macos")]
impl DirectRuntime {
    fn new() -> Self {
        let ttl = Duration::from_secs(2);
        Self {
            appearance: util::Cache::new(ttl),
            wifi_device: Mutex::new(WifiDeviceCache::Unknown),
            wifi_power: util::Cache::new(ttl),
            volume: util::Cache::new(ttl),
            dock_autohide: util::Cache::new(ttl),
            dock_position: util::Cache::new(ttl),
            hidden_files: util::Cache::new(ttl),
            file_extensions: util::Cache::new(ttl),
            desktop_icons: util::Cache::new(ttl),
            keep_awake: ChildSlot::new(),
        }
    }

    fn clear_caches(&self) {
        self.appearance.clear();
        self.wifi_power.clear();
        self.volume.clear();
        self.dock_autohide.clear();
        self.dock_position.clear();
        self.hidden_files.clear();
        self.file_extensions.clear();
        self.desktop_icons.clear();
    }

    async fn snapshot(
        &self,
        controls: &[DirectControl],
        cancel: &CancellationToken,
    ) -> DirectSnapshot {
        let mut snap = DirectSnapshot::default();
        if controls.contains(&DirectControl::DarkMode)
            || controls.contains(&DirectControl::Appearance)
        {
            let reading = self.appearance(cancel).await;
            snap.dark = reading.dark;
            snap.auto = reading.auto;
        }
        if controls.contains(&DirectControl::Wifi) {
            snap.wifi_device = self.wifi_device(cancel).await;
            if let Some(device) = snap.wifi_device.clone() {
                snap.wifi_on = self.wifi_power(&device, cancel).await;
            }
        }
        if controls.contains(&DirectControl::Mute) || controls.contains(&DirectControl::Volume) {
            let volume = self.volume_settings(cancel).await;
            snap.muted = volume.muted;
            snap.output_volume = volume.output;
        }
        if controls.contains(&DirectControl::DockAutoHide) {
            snap.dock_autohide = self
                .cached_bool(
                    &self.dock_autohide,
                    &["read", "com.apple.dock", "autohide"],
                    false,
                    cancel,
                )
                .await;
        }
        if controls.contains(&DirectControl::DockPosition) {
            snap.dock_position = self.dock_position(cancel).await;
        }
        if controls.contains(&DirectControl::HiddenFiles) {
            snap.hidden_files = self
                .cached_bool(
                    &self.hidden_files,
                    &["read", "com.apple.finder", "AppleShowAllFiles"],
                    false,
                    cancel,
                )
                .await;
        }
        if controls.contains(&DirectControl::FileExtensions) {
            snap.file_extensions = self
                .cached_bool(
                    &self.file_extensions,
                    &["read", "NSGlobalDomain", "AppleShowAllExtensions"],
                    false,
                    cancel,
                )
                .await;
        }
        if controls.contains(&DirectControl::DesktopIcons) {
            snap.desktop_icons = self
                .cached_bool(
                    &self.desktop_icons,
                    &["read", "com.apple.finder", "CreateDesktop"],
                    true,
                    cancel,
                )
                .await;
        }
        if controls.contains(&DirectControl::KeepAwake) {
            snap.keep_awake = self.keep_awake.is_running();
        }
        snap
    }

    async fn appearance(&self, cancel: &CancellationToken) -> AppearanceReading {
        if let Some(hit) = self.appearance.get() {
            return hit;
        }
        let style = read_cmd("defaults", &["read", "-g", "AppleInterfaceStyle"], cancel).await;
        let auto = read_cmd(
            "defaults",
            &["read", "-g", "AppleInterfaceStyleSwitchesAutomatically"],
            cancel,
        )
        .await;
        let reading = AppearanceReading {
            dark: parse_interface_style(&style.stdout, style.ok),
            auto: defaults_bool(&auto.stdout, auto.ok, false),
        };
        self.appearance.set(reading.clone());
        reading
    }

    async fn wifi_device(&self, cancel: &CancellationToken) -> Option<String> {
        {
            let guard = self
                .wifi_device
                .lock()
                .unwrap_or_else(|err| err.into_inner());
            match &*guard {
                WifiDeviceCache::Found(device) => return Some(device.clone()),
                WifiDeviceCache::Missing => return None,
                WifiDeviceCache::Unknown => {}
            }
        }
        let output = read_cmd("networksetup", &["-listallhardwareports"], cancel).await;
        if !output.ok && output.stdout.trim().is_empty() {
            return None;
        }
        let device = parse_wifi_device(&output.stdout);
        let mut guard = self
            .wifi_device
            .lock()
            .unwrap_or_else(|err| err.into_inner());
        *guard = match &device {
            Some(name) => WifiDeviceCache::Found(name.clone()),
            None => WifiDeviceCache::Missing,
        };
        device
    }

    async fn wifi_power(&self, device: &str, cancel: &CancellationToken) -> bool {
        if let Some(hit) = self.wifi_power.get() {
            return hit;
        }
        let output = read_cmd("networksetup", &["-getairportpower", device], cancel).await;
        let on = parse_airport_power(&output.stdout).unwrap_or(false);
        if output.ok {
            self.wifi_power.set(on);
        }
        on
    }

    async fn volume_settings(&self, cancel: &CancellationToken) -> VolumeSettings {
        if let Some(hit) = self.volume.get() {
            return hit;
        }
        let output = read_cmd("osascript", &["-e", "get volume settings"], cancel).await;
        let parsed = parse_volume_settings(&output.stdout);
        if output.ok {
            self.volume.set(parsed.clone());
        }
        parsed
    }

    async fn dock_position(&self, cancel: &CancellationToken) -> String {
        if let Some(hit) = self.dock_position.get() {
            return hit;
        }
        let output = read_cmd(
            "defaults",
            &["read", "com.apple.dock", "orientation"],
            cancel,
        )
        .await;
        let value = parse_dock_orientation(&output.stdout, output.ok).to_owned();
        self.dock_position.set(value.clone());
        value
    }

    async fn cached_bool(
        &self,
        cache: &util::Cache<bool>,
        args: &[&str],
        missing: bool,
        cancel: &CancellationToken,
    ) -> bool {
        if let Some(hit) = cache.get() {
            return hit;
        }
        let output = read_cmd("defaults", args, cancel).await;
        let value = defaults_bool(&output.stdout, output.ok, missing);
        cache.set(value);
        value
    }
}

#[cfg(target_os = "macos")]
impl OsSystemPlugin {
    async fn attach_direct_controls(
        &self,
        query: &str,
        triggered: bool,
        mut items: Vec<SearchItem>,
        cancel: &CancellationToken,
    ) -> Vec<SearchItem> {
        if cancel.is_cancelled() {
            return items;
        }
        let controls = relevant_direct_controls(query, triggered);
        if controls.is_empty() {
            return items;
        }
        let snapshot = self.direct.snapshot(&controls, cancel).await;
        items.extend(
            controls
                .iter()
                .copied()
                .map(|control| direct_item(control, &snapshot)),
        );
        util::sort_items(&mut items);
        items
    }

    async fn apply_direct(
        &self,
        action_id: &str,
        payload: &str,
        cancel: &CancellationToken,
    ) -> anyhow::Result<PluginActionOutcome> {
        let toast = self.perform_direct(action_id, payload, cancel).await?;
        self.direct.clear_caches();
        Ok(direct_outcome(toast))
    }

    async fn perform_direct(
        &self,
        action_id: &str,
        payload: &str,
        cancel: &CancellationToken,
    ) -> anyhow::Result<String> {
        match action_id {
            "direct:dark-mode" => {
                let dark = parse_on_off(payload)?;
                run_all(&explicit_appearance_commands(dark), cancel).await?;
                Ok(if dark {
                    "Dark Mode on"
                } else {
                    "Dark Mode off"
                }
                .to_owned())
            }
            "direct:appearance" => match payload {
                "light" => {
                    run_all(&explicit_appearance_commands(false), cancel).await?;
                    Ok("Appearance set to Light".to_owned())
                }
                "dark" => {
                    run_all(&explicit_appearance_commands(true), cancel).await?;
                    Ok("Appearance set to Dark".to_owned())
                }
                "auto" => {
                    run_all(&auto_appearance_commands(), cancel).await?;
                    Ok("Appearance set to Auto".to_owned())
                }
                other => anyhow::bail!("unsupported appearance `{other}`"),
            },
            "direct:wifi" => {
                let on = parse_on_off(payload)?;
                let Some(device) = self.direct.wifi_device(cancel).await else {
                    anyhow::bail!("Wi-Fi device not found");
                };
                run_all(&wifi_power_commands(&device, on), cancel).await?;
                Ok(format!("Wi-Fi {}", if on { "on" } else { "off" }))
            }
            "direct:mute" => {
                let muted = parse_on_off(payload)?;
                run_all(&mute_commands(muted), cancel).await?;
                Ok(if muted {
                    "Sound muted"
                } else {
                    "Sound unmuted"
                }
                .to_owned())
            }
            "direct:volume" => {
                let commands = volume_commands(payload)?;
                run_all(&commands, cancel).await?;
                Ok(if payload == "mute" {
                    "Sound muted".to_owned()
                } else {
                    format!("Volume set to {payload}%")
                })
            }
            "direct:dock-autohide" => {
                let enabled = parse_on_off(payload)?;
                run_all(
                    &defaults_bool_restart("com.apple.dock", "autohide", enabled, "Dock"),
                    cancel,
                )
                .await?;
                Ok(format!(
                    "Dock auto-hide {}",
                    if enabled { "on" } else { "off" }
                ))
            }
            "direct:dock-position" => {
                let commands = dock_position_commands(payload)?;
                run_all(&commands, cancel).await?;
                Ok(format!("Dock moved to {payload}"))
            }
            "direct:finder-hidden-files" => {
                let shown = parse_on_off(payload)?;
                run_all(
                    &defaults_bool_restart(
                        "com.apple.finder",
                        "AppleShowAllFiles",
                        shown,
                        "Finder",
                    ),
                    cancel,
                )
                .await?;
                Ok(if shown {
                    "Hidden files shown"
                } else {
                    "Hidden files hidden"
                }
                .to_owned())
            }
            "direct:finder-file-extensions" => {
                let shown = parse_on_off(payload)?;
                run_all(
                    &defaults_bool_restart(
                        "NSGlobalDomain",
                        "AppleShowAllExtensions",
                        shown,
                        "Finder",
                    ),
                    cancel,
                )
                .await?;
                Ok(if shown {
                    "File extensions shown".to_owned()
                } else {
                    "File extensions hidden".to_owned()
                })
            }
            "direct:finder-desktop-icons" => {
                let shown = parse_on_off(payload)?;
                run_all(
                    &defaults_bool_restart("com.apple.finder", "CreateDesktop", shown, "Finder"),
                    cancel,
                )
                .await?;
                Ok(if shown {
                    "Desktop icons shown"
                } else {
                    "Desktop icons hidden"
                }
                .to_owned())
            }
            "direct:keep-awake" => {
                let on = parse_on_off(payload)?;
                let (program, args) = keep_awake_argv();
                self.direct.keep_awake.set_enabled(on, program, args)?;
                Ok(if on {
                    "Keep awake on"
                } else {
                    "Keep awake off"
                }
                .to_owned())
            }
            other => anyhow::bail!("unsupported system action `{other}`"),
        }
    }
}

#[cfg(target_os = "macos")]
async fn read_cmd(program: &str, args: &[&str], cancel: &CancellationToken) -> CommandOutput {
    match util::run_command(&ShellCommand::new(program, args.iter().copied()), cancel).await {
        Ok(output) => output,
        Err(_) => CommandOutput {
            ok: false,
            stdout: String::new(),
            stderr: String::new(),
        },
    }
}

#[cfg(target_os = "macos")]
async fn run_all(commands: &[ShellCommand], cancel: &CancellationToken) -> anyhow::Result<()> {
    for command in commands {
        let output = util::run_command(command, cancel).await?;
        if !output.ok {
            return Err(util::command_error(&command.program, &output));
        }
    }
    Ok(())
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
        let root = tempfile::tempdir().unwrap();
        let root = root.path();
        std::fs::create_dir_all(root.join("nested")).unwrap();
        std::fs::create_dir_all(root.join(".hidden")).unwrap();
        std::fs::create_dir_all(root.join("Trip.photoslibrary")).unwrap();
        std::fs::write(root.join("keep.png"), b"png").unwrap();
        std::fs::write(root.join("nested").join("also.jpg"), b"jpg").unwrap();
        std::fs::write(root.join("notes.txt"), b"nope").unwrap();
        std::fs::write(root.join(".hidden").join("secret.png"), b"nope").unwrap();
        std::fs::write(root.join("Trip.photoslibrary").join("lib.heic"), b"nope").unwrap();
        let root_buf = root.to_path_buf();
        let found = discover_wallpapers(std::slice::from_ref(&root_buf), 20);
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

    fn plugin_payload(action: &ItemAction) -> String {
        match action {
            ItemAction::ExecutePlugin {
                action_id, payload, ..
            } => {
                format!("{action_id}:{payload}")
            }
            other => format!("{other:?}"),
        }
    }

    #[test]
    fn direct_controls_match_eleven_keywords_and_skip_unrelated_queries() {
        let cases = [
            ("深色模式", DirectControl::DarkMode),
            ("dark mode", DirectControl::DarkMode),
            ("外观", DirectControl::Appearance),
            ("appearance", DirectControl::Appearance),
            ("wifi", DirectControl::Wifi),
            ("无线网络", DirectControl::Wifi),
            ("静音", DirectControl::Mute),
            ("mute", DirectControl::Mute),
            ("音量", DirectControl::Volume),
            ("volume", DirectControl::Volume),
            ("程序坞", DirectControl::DockAutoHide),
            ("dock", DirectControl::DockPosition),
            ("隐藏文件", DirectControl::HiddenFiles),
            ("扩展名", DirectControl::FileExtensions),
            ("桌面图标", DirectControl::DesktopIcons),
            ("防休眠", DirectControl::KeepAwake),
            ("保持唤醒", DirectControl::KeepAwake),
            ("caffeinate", DirectControl::KeepAwake),
        ];
        for (query, control) in cases {
            assert!(
                matched_direct_controls(query).contains(&control),
                "{query} should match {control:?}"
            );
        }
        assert!(matched_direct_controls("darkroom photography").is_empty());
        assert!(matched_direct_controls("hello world").is_empty());
        assert!(relevant_direct_controls("bluetooth", false).is_empty());
        assert!(relevant_direct_controls("sys bluetooth", true).is_empty());
        assert_eq!(
            relevant_direct_controls("   ", true),
            DirectControl::ALL.to_vec()
        );
        assert_eq!(
            matched_direct_controls("dock"),
            vec![DirectControl::DockAutoHide, DirectControl::DockPosition]
        );
        let dark = matched_direct_controls("dark");
        assert!(dark.contains(&DirectControl::DarkMode));
        assert!(dark.contains(&DirectControl::Appearance));
        assert!(!dark.contains(&DirectControl::Wifi));
    }

    #[test]
    fn direct_controls_parse_macos_output_and_build_live_items() {
        assert!(parse_interface_style("Dark\n", true));
        assert!(!parse_interface_style("", false));
        assert!(defaults_bool("YES", true, false));
        assert!(defaults_bool("true", true, false));
        assert!(defaults_bool("1", true, false));
        assert!(!defaults_bool("NO", true, true));
        assert!(!defaults_bool("0", true, true));
        assert!(!defaults_bool("false", true, true));
        assert!(!defaults_bool("", false, false));
        assert!(defaults_bool("", false, true));
        assert_eq!(parse_dock_orientation("", false), "bottom");
        assert_eq!(parse_dock_orientation("left\n", true), "left");
        assert_eq!(parse_dock_orientation("RIGHT", true), "right");
        assert_eq!(parse_dock_orientation("nope", true), "bottom");

        let ports = "\
Hardware Port: Ethernet
Device: en0
Ethernet Address: aa:bb

Hardware Port: Wi-Fi
Device: en1
Ethernet Address: cc:dd

Hardware Port: Thunderbolt Bridge
Device: bridge0
";
        assert_eq!(parse_wifi_device(ports).as_deref(), Some("en1"));
        assert_eq!(
            parse_wifi_device("Hardware Port: AirPort\nDevice: en2\n").as_deref(),
            Some("en2")
        );
        assert!(parse_wifi_device("Hardware Port: Ethernet\nDevice: en0\n").is_none());
        assert_eq!(parse_airport_power("Wi-Fi Power (en1): On\n"), Some(true));
        assert_eq!(parse_airport_power("Wi-Fi Power (en1): Off"), Some(false));

        let muted = parse_volume_settings(
            "output volume:0, input volume:50, alert volume:100, output muted:true",
        );
        assert!(muted.muted);
        assert_eq!(muted.output, 0);
        assert_eq!(selected_volume_choice(muted.output, muted.muted), "mute");
        let audible_zero = parse_volume_settings(
            "output volume:0, input volume:0, alert volume:0, output muted:false",
        );
        assert!(!audible_zero.muted);
        assert_eq!(
            selected_volume_choice(audible_zero.output, audible_zero.muted),
            "mute"
        );
        assert_ne!(selected_volume_choice(0, true), "25");
        let mid = parse_volume_settings(
            "output volume:50, input volume:40, alert volume:75, output muted:false",
        );
        assert_eq!(selected_volume_choice(mid.output, mid.muted), "50");
        assert_eq!(selected_volume_choice(50, true), "mute");
        assert_eq!(selected_volume_choice(100, false), "100");
        assert_eq!(selected_volume_choice(30, false), "25");

        let mut snap = DirectSnapshot {
            dark: true,
            auto: true,
            ..Default::default()
        };
        let dark = direct_item(DirectControl::DarkMode, &snap);
        assert_eq!(dark.id, "os-system:direct:dark-mode");
        assert_eq!(dark.subtitle, "Auto");
        assert!(matches!(
            dark.control,
            Some(ItemControl::Toggle { checked: true, .. })
        ));
        assert_eq!(plugin_payload(&dark.primary_action), "direct:dark-mode:off");
        let ItemControl::Toggle { action, .. } = dark.control.clone().unwrap() else {
            panic!("toggle");
        };
        assert_eq!(action, dark.primary_action);
        assert!(
            dark.secondary_actions
                .iter()
                .any(|action| action.label == "Open System Settings")
        );
        match &dark.secondary_actions[0].action {
            ItemAction::OpenUrl { url } => assert!(url.contains("Appearance-Settings")),
            other => panic!("expected settings url, got {other:?}"),
        }

        let appearance = direct_item(DirectControl::Appearance, &snap);
        assert_eq!(appearance.id, "os-system:direct:appearance");
        let ItemControl::Choices { selected, options } = appearance.control.clone().unwrap() else {
            panic!("choices");
        };
        assert_eq!(selected, "auto");
        assert_eq!(
            plugin_payload(&appearance.primary_action),
            "direct:appearance:light"
        );
        assert_eq!(options.len(), 3);

        snap.muted = true;
        snap.output_volume = 0;
        let volume = direct_item(DirectControl::Volume, &snap);
        assert_eq!(volume.id, "os-system:direct:volume");
        let ItemControl::Choices { selected, .. } = volume.control.unwrap() else {
            panic!("volume");
        };
        assert_eq!(selected, "mute");
        assert_eq!(plugin_payload(&volume.primary_action), "direct:volume:25");

        snap.dock_position = "bottom".to_owned();
        let dock = direct_item(DirectControl::DockPosition, &snap);
        assert_eq!(dock.id, "os-system:direct:dock-position");
        assert_eq!(
            plugin_payload(&dock.primary_action),
            "direct:dock-position:right"
        );
        assert!(direct_action_restarts_ui("direct:dock-position"));
        assert!(direct_action_restarts_ui("direct:finder-hidden-files"));
        assert!(!direct_action_restarts_ui("direct:wifi"));

        let hidden = direct_item(DirectControl::HiddenFiles, &snap);
        assert_eq!(hidden.id, "os-system:direct:hidden-files");
        assert_eq!(
            plugin_payload(&hidden.primary_action),
            "direct:finder-hidden-files:on"
        );
        let icons = direct_item(DirectControl::DesktopIcons, &snap);
        assert!(matches!(
            icons.control,
            Some(ItemControl::Toggle { checked: true, .. })
        ));
        assert_eq!(icons.id, "os-system:direct:desktop-icons");

        let hide = defaults_bool_restart("com.apple.dock", "autohide", true, "Dock");
        assert_eq!(hide[0].args[4], "true");
        assert_eq!(hide[1].program, "killall");
        assert_eq!(hide[1].args, ["Dock"]);
        let position = dock_position_commands("left").unwrap();
        assert!(position[0].args.iter().any(|arg| arg == "left"));
        assert_eq!(position[1].args, ["Dock"]);
        let volume_script = volume_commands("50").unwrap();
        assert!(volume_script[0].args[1].contains("output volume 50"));
        assert!(volume_script[0].args[1].contains("without output muted"));
        let mute = volume_commands("mute").unwrap();
        assert!(mute[0].args[1].contains("with output muted"));
        assert!(volume_commands("0").is_err());
        let explicit = explicit_appearance_commands(true);
        assert!(
            explicit
                .iter()
                .any(|command| command.args.iter().any(|arg| arg == "false"))
        );
        assert!(explicit.iter().any(|command| {
            command
                .args
                .iter()
                .any(|arg| arg.contains("dark mode to true"))
        }));
        assert_eq!(keep_awake_argv().0, "caffeinate");
        assert_eq!(keep_awake_argv().1, ["-d", "-i"]);
        let outcome = direct_outcome("Dark Mode on");
        assert!(!outcome.close_launcher);
        assert!(outcome.refresh_results);
        assert_eq!(outcome.toast.as_deref(), Some("Dark Mode on"));
    }

    #[cfg(unix)]
    #[test]
    fn caffeinate_slot_toggles_and_drop_reaps_without_killall() {
        let slot = ChildSlot::new();
        assert!(!slot.is_running());
        slot.set_enabled(true, "sleep", &["30"]).unwrap();
        let pid = slot.pid().expect("pid");
        assert!(slot.is_running());
        assert!(pid_alive(pid));
        slot.set_enabled(true, "sleep", &["30"]).unwrap();
        assert_eq!(slot.pid(), Some(pid));
        slot.set_enabled(false, "sleep", &["30"]).unwrap();
        assert!(!slot.is_running());
        assert!(!pid_alive(pid));
        slot.set_enabled(true, "sleep", &["30"]).unwrap();
        let pid = slot.pid().expect("respawned");
        drop(slot);
        assert!(!pid_alive(pid));
    }

    #[cfg(unix)]
    fn pid_alive(pid: u32) -> bool {
        std::process::Command::new("kill")
            .args(["-0", &pid.to_string()])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .is_ok_and(|status| status.success())
    }
}
