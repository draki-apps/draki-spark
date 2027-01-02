//! Cross-OS prerequisite and optional helper availability probes for Linux and Windows.
//!
//! Instead of displaying static macOS TCC copy on non-macOS hosts, Settings → Permissions
//! inspects `PATH` and session environment variables so users can see which desktop
//! helpers (`wtype`/`ydotool`, `secret-tool`, `wmctrl`, `tesseract`, `pdftoppm`,
//! `rsvg-convert`, PowerShell/WinRT, Windows Shell, Credential Manager) are ready vs missing.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use super::{OsPermissionStatus, PermissionState};

/// Probes real prerequisite and helper cards for the active non-macOS platform.
#[must_use]
pub fn list_platform_diagnostics() -> Vec<OsPermissionStatus> {
    list_diagnostics_for_os(
        std::env::consts::OS,
        is_wayland_session(
            std::env::var("XDG_SESSION_TYPE").ok().as_deref(),
            std::env::var("WAYLAND_DISPLAY").ok().as_deref(),
        ),
        command_exists_in_env,
    )
}

/// Pure cross-OS diagnostic builder for deterministic unit testing on every host OS.
#[must_use]
pub fn list_diagnostics_for_os(
    os: &str,
    wayland: bool,
    exists: impl Fn(&str) -> bool,
) -> Vec<OsPermissionStatus> {
    if os.eq_ignore_ascii_case("windows") {
        windows_diagnostics(&exists)
    } else {
        linux_diagnostics(wayland, &exists)
    }
}

/// Detects whether a Linux desktop session is running under Wayland.
#[must_use]
pub fn is_wayland_session(xdg_session_type: Option<&str>, wayland_display: Option<&str>) -> bool {
    xdg_session_type.is_some_and(|kind| kind.trim().eq_ignore_ascii_case("wayland"))
        || wayland_display.is_some_and(|disp| !disp.trim().is_empty())
}

/// Checks whether `binary` resolves to an executable file inside `dirs`.
#[must_use]
pub fn has_executable_in_paths(binary: &str, dirs: &[PathBuf], pathext: &[String]) -> bool {
    let trimmed = binary.trim();
    if trimmed.is_empty() {
        return false;
    }
    for dir in dirs {
        if is_executable_file(&dir.join(trimmed)) {
            return true;
        }
        for ext in pathext {
            let clean = ext.trim().trim_start_matches('.');
            if !clean.is_empty() && is_executable_file(&dir.join(format!("{trimmed}.{clean}"))) {
                return true;
            }
        }
    }
    false
}

fn command_exists_in_env(binary: &str) -> bool {
    let Some(raw_path) = std::env::var_os("PATH") else {
        return false;
    };
    let dirs: Vec<PathBuf> = std::env::split_paths(&raw_path).collect();
    let pathext = parse_pathext(std::env::var_os("PATHEXT").as_deref());
    has_executable_in_paths(binary, &dirs, &pathext)
}

fn parse_pathext(raw: Option<&OsStr>) -> Vec<String> {
    let Some(value) = raw.and_then(OsStr::to_str) else {
        return if cfg!(windows) {
            vec![
                "EXE".to_string(),
                "CMD".to_string(),
                "BAT".to_string(),
                "PS1".to_string(),
            ]
        } else {
            Vec::new()
        };
    };
    value
        .split(';')
        .map(|part| part.trim().trim_start_matches('.').to_string())
        .filter(|part| !part.is_empty())
        .collect()
}

fn is_executable_file(path: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    if !meta.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}

fn linux_diagnostics(wayland: bool, exists: &impl Fn(&str) -> bool) -> Vec<OsPermissionStatus> {
    let has_wtype = exists("wtype");
    let has_ydotool = exists("ydotool");
    let has_xdotool = exists("xdotool");
    let (input_ready, input_en, input_zh) = if wayland {
        let ready = has_wtype || has_ydotool;
        let en = if ready {
            "Installed (`wtype` / `ydotool`) for Wayland snippet and emoji text injection."
        } else {
            "Missing optional helper: install `wtype` or `ydotool` for Wayland snippet auto-paste."
        };
        let zh = if ready {
            "已安装 `wtype` / `ydotool`，支持 Wayland 文本片段与表情自动输入。"
        } else {
            "缺少可选工具：请安装 `wtype` 或 `ydotool` 以在 Wayland 下自动粘贴文本片段。"
        };
        (ready, en, zh)
    } else {
        let ready = has_xdotool || has_ydotool || has_wtype;
        let en = if ready {
            "Installed (`xdotool` / `ydotool`) for X11 snippet and emoji text injection."
        } else {
            "Missing optional helper: install `xdotool` or `ydotool` for X11 snippet auto-paste."
        };
        let zh = if ready {
            "已安装 `xdotool` / `ydotool`，支持 X11 文本片段与表情自动输入。"
        } else {
            "缺少可选工具：请安装 `xdotool` 或 `ydotool` 以在 X11 下自动粘贴文本片段。"
        };
        (ready, en, zh)
    };

    let has_secret = exists("secret-tool");
    let has_wmctrl = exists("wmctrl");
    let has_tesseract = exists("tesseract");
    let has_pdf = exists("pdftoppm");
    let has_svg = exists("rsvg-convert");
    let preview_ready = has_pdf && has_svg;
    let (preview_en, preview_zh) = match (has_pdf, has_svg) {
        (true, true) => (
            "Installed (`pdftoppm` and `rsvg-convert`) for PDF page and SVG previews.".to_string(),
            "已安装 `pdftoppm` 与 `rsvg-convert`，支持 PDF 页面与 SVG 预览。".to_string(),
        ),
        (true, false) => (
            "`pdftoppm` installed; missing `rsvg-convert` (`librsvg2-bin`) for SVG previews."
                .to_string(),
            "已安装 `pdftoppm`；缺少 `rsvg-convert`（`librsvg2-bin`）用于 SVG 预览。".to_string(),
        ),
        (false, true) => (
            "`rsvg-convert` installed; missing `pdftoppm` (`poppler-utils`) for PDF previews."
                .to_string(),
            "已安装 `rsvg-convert`；缺少 `pdftoppm`（`poppler-utils`）用于 PDF 预览。".to_string(),
        ),
        (false, false) => (
            "Missing optional helpers: install `poppler-utils` (`pdftoppm`) and `librsvg2-bin` (`rsvg-convert`)."
                .to_string(),
            "缺少可选预览工具：请安装 `poppler-utils`（`pdftoppm`）和 `librsvg2-bin`（`rsvg-convert`）。"
                .to_string(),
        ),
    };

    vec![
        helper_card(
            "linux-text-injection",
            if wayland {
                (
                    "Wayland Text Injection (wtype / ydotool)",
                    "Wayland 文本输入辅助 (wtype / ydotool)",
                )
            } else {
                (
                    "X11 Text Injection (xdotool / ydotool)",
                    "X11 文本输入辅助 (xdotool / ydotool)",
                )
            },
            (input_en, input_zh),
            (
                "Snippets · Clipboard Paste · Emoji",
                "文本片段 · 剪贴板粘贴 · 表情",
            ),
            input_ready,
        ),
        helper_card(
            "linux-secret-tool",
            (
                "Keyring Helper (secret-tool)",
                "系统密钥环工具 (secret-tool)",
            ),
            if has_secret {
                (
                    "Installed (`secret-tool`) for GNOME Keyring / libsecret credential storage.",
                    "已安装 `secret-tool`，支持 GNOME Keyring / libsecret 加密存储。",
                )
            } else {
                (
                    "Missing optional helper: install `libsecret-tools` (`secret-tool`) for encrypted sync secrets.",
                    "缺少可选工具：请安装 `libsecret-tools`（`secret-tool`）以加密保存同步凭据。",
                )
            },
            ("WebDAV Sync · Plugin Secrets", "WebDAV 同步 · 插件凭据"),
            has_secret,
        ),
        helper_card(
            "linux-wmctrl",
            (
                "Window Control Helper (wmctrl)",
                "窗口控制辅助工具 (wmctrl)",
            ),
            if has_wmctrl {
                (
                    "Installed (`wmctrl`) for X11 / XWayland window switching and tiling.",
                    "已安装 `wmctrl`，支持 X11 / XWayland 窗口切换与平铺。",
                )
            } else {
                (
                    "Missing optional helper: install `wmctrl` for X11 / XWayland window switching and tiling.",
                    "缺少可选工具：请安装 `wmctrl` 以支持窗口切换与平铺。",
                )
            },
            ("Window Switcher · Window Tiling", "窗口切换 · 窗口平铺"),
            has_wmctrl,
        ),
        helper_card(
            "linux-tesseract",
            (
                "Offline OCR Engine (tesseract)",
                "本地文字识别引擎 (tesseract)",
            ),
            if has_tesseract {
                (
                    "Installed (`tesseract`) for local screen and clipboard image OCR.",
                    "已安装 `tesseract`，支持本地屏幕与图片文字识别。",
                )
            } else {
                (
                    "Missing optional helper: install `tesseract-ocr` for local screen and image text recognition.",
                    "缺少可选工具：请安装 `tesseract-ocr` 以启用本地屏幕与图片文字识别。",
                )
            },
            (
                "Screen OCR · Clipboard Image OCR",
                "屏幕取词 · 图片文字识别",
            ),
            has_tesseract,
        ),
        helper_card(
            "linux-preview-renderers",
            (
                "Document & SVG Preview (pdftoppm / rsvg-convert)",
                "文档与 SVG 预览 (pdftoppm / rsvg-convert)",
            ),
            (&preview_en, &preview_zh),
            ("File Preview · PDF · SVG", "文件预览 · PDF · SVG"),
            preview_ready,
        ),
    ]
}

fn windows_diagnostics(exists: &impl Fn(&str) -> bool) -> Vec<OsPermissionStatus> {
    let has_ps = exists("pwsh") || exists("powershell");
    let has_shell = exists("explorer") || exists("cmd");
    let has_vault = exists("cmdkey");
    let has_pdf = exists("pdftoppm");
    vec![
        helper_card(
            "windows-shell-host",
            (
                "Windows Shell & Win32 Window Control",
                "Windows Shell 与窗口控制",
            ),
            if has_shell {
                (
                    "Win32 Shell and window management APIs are ready without extra OS privacy prompts.",
                    "Win32 Shell 与窗口管理接口已就绪，无需额外隐私授权。",
                )
            } else {
                (
                    "Windows Shell executable (`explorer.exe`) was not found on PATH.",
                    "未在 PATH 中检测到 Windows Shell（`explorer.exe`）。",
                )
            },
            (
                "Window Tiling · App Launcher · Clipboard",
                "窗口平铺 · 应用启动 · 剪贴板",
            ),
            has_shell,
        ),
        helper_card(
            "windows-powershell-winrt",
            (
                "PowerShell & WinRT Automation",
                "PowerShell 与 WinRT 自动化桥接",
            ),
            if has_ps {
                (
                    "Installed (`pwsh` / `powershell`) for WinRT OCR, toast actions, and system commands.",
                    "已检测到 PowerShell，支持 WinRT 屏幕取词与系统命令自动化。",
                )
            } else {
                (
                    "Missing prerequisite: ensure `pwsh` or `powershell.exe` is available on PATH for WinRT helpers.",
                    "缺少运行环境：请确保 `pwsh` 或 `powershell.exe` 在 PATH 中可用。",
                )
            },
            (
                "Screen OCR · System Commands · Automation",
                "屏幕取词 · 系统命令 · 自动化",
            ),
            has_ps,
        ),
        helper_card(
            "windows-credential-vault",
            (
                "Windows Credential Manager (cmdkey)",
                "Windows 凭据管理器 (cmdkey)",
            ),
            if has_vault {
                (
                    "Windows Credential Vault is ready for encrypted WebDAV sync and plugin tokens.",
                    "Windows 凭据保险库已就绪，可用于加密存储 WebDAV 同步与插件令牌。",
                )
            } else {
                (
                    "Missing helper: `cmdkey.exe` was not found on PATH for Credential Vault checks.",
                    "未在 PATH 中检测到 `cmdkey.exe` 凭据管理工具。",
                )
            },
            ("WebDAV Sync · Plugin Secrets", "WebDAV 同步 · 插件凭据"),
            has_vault,
        ),
        helper_card(
            "windows-pdf-renderer",
            (
                "Optional PDF Rasterizer (pdftoppm)",
                "可选 PDF 渲染工具 (pdftoppm)",
            ),
            if has_pdf {
                (
                    "Installed (`pdftoppm`) for high-DPI multi-page PDF thumbnail rendering.",
                    "已安装 `pdftoppm`，支持高清多页 PDF 缩略图渲染。",
                )
            } else {
                (
                    "Optional helper not installed: install Poppler (`pdftoppm`) for rendered PDF page previews.",
                    "未安装可选工具：安装 Poppler（`pdftoppm`）可启用 PDF 页面渲染预览。",
                )
            },
            ("File Preview · PDF Pages", "文件预览 · PDF 页面"),
            has_pdf,
        ),
    ]
}

fn helper_card(
    id: &str,
    title: (&str, &str),
    description: (&str, &str),
    features: (&str, &str),
    ready: bool,
) -> OsPermissionStatus {
    OsPermissionStatus {
        id: id.to_string(),
        title_en: title.0.to_string(),
        title_zh: title.1.to_string(),
        description_en: description.0.to_string(),
        description_zh: description.1.to_string(),
        features_en: features.0.to_string(),
        features_zh: features.1.to_string(),
        status: if ready {
            PermissionState::Granted
        } else {
            PermissionState::Missing
        },
        settings_url: String::new(),
    }
}
