use super::FrontmostAppRef;

pub(super) struct AppRule {
    bundles: &'static [&'static str],
    prefixes: &'static [&'static str],
    exes: &'static [&'static str],
    names: &'static [&'static str],
}

pub(super) const FINDER_RULE: AppRule = AppRule {
    bundles: &[
        "com.apple.finder",
        "org.gnome.Nautilus",
        "org.gnome.NautilusDevel",
        "nautilus",
    ],
    prefixes: &[],
    exes: &["explorer.exe", "nautilus"],
    names: &[
        "Finder",
        "File Explorer",
        "Windows Explorer",
        "Files",
        "Nautilus",
    ],
};

pub(super) const TERMINAL_RULE: AppRule = AppRule {
    bundles: &[
        "com.mitchellh.ghostty",
        "com.googlecode.iterm2",
        "com.apple.Terminal",
        "dev.warp.Warp-Stable",
        "dev.warp.Warp",
        "com.github.wez.wezterm",
        "org.alacritty",
        "io.alacritty.Alacritty",
        "net.kovidgoyal.kitty",
        "org.tabby",
        "co.zeit.hyper",
        "org.gnome.Terminal",
        "org.gnome.Console",
        "org.gnome.Console.Devel",
        "app.devsuite.Ptyxis",
        "org.gnome.Ptyxis",
        "org.gnome.Ptyxis.Devel",
        "org.kde.konsole",
        "org.wezfurlong.wezterm",
        "org.codeberg.dnkl.foot",
        "com.gexperts.Tilix",
        "Microsoft.WindowsTerminal",
    ],
    prefixes: &["Microsoft.WindowsTerminal_"],
    exes: &[
        "kgx",
        "ptyxis",
        "gnome-terminal",
        "gnome-terminal-server",
        "kitty",
        "alacritty",
        "wezterm",
        "wezterm-gui",
        "ghostty",
        "konsole",
        "foot",
        "tilix",
        "WindowsTerminal.exe",
        "wt.exe",
        "pwsh.exe",
        "powershell.exe",
        "cmd.exe",
        "alacritty.exe",
        "wezterm-gui.exe",
        "kitty.exe",
        "ghostty.exe",
        "mintty.exe",
        "ConEmu64.exe",
        "Tabby.exe",
        "Hyper.exe",
        "Warp.exe",
    ],
    names: &[
        "Ghostty",
        "iTerm2",
        "iTerm",
        "Terminal",
        "Warp",
        "WezTerm",
        "Alacritty",
        "alacritty",
        "kitty",
        "Tabby",
        "Hyper",
        "GNOME Terminal",
        "gnome-terminal",
        "gnome-terminal-server",
        "Console",
        "GNOME Console",
        "kgx",
        "Ptyxis",
        "ptyxis",
        "Konsole",
        "konsole",
        "wezterm",
        "wezterm-gui",
        "ghostty",
        "foot",
        "Tilix",
        "Windows Terminal",
        "WindowsTerminal",
        "PowerShell",
        "pwsh",
        "powershell",
        "Command Prompt",
        "cmd",
    ],
};

pub(super) const EDITOR_RULE: AppRule = AppRule {
    bundles: &[
        "com.microsoft.VSCode",
        "com.microsoft.VSCodeInsiders",
        "com.todesktop.230313mzl4w4u92",
        "com.exafunction.windsurf",
        "dev.zed.Zed",
        "com.sublimetext.4",
        "com.apple.dt.Xcode",
    ],
    prefixes: &["com.jetbrains."],
    exes: &[
        "Code.exe",
        "Code - Insiders.exe",
        "Cursor.exe",
        "Windsurf.exe",
        "Zed.exe",
        "sublime_text.exe",
        "code",
        "code-insiders",
        "cursor",
        "zed",
        "windsurf",
    ],
    names: &[
        "Code",
        "Visual Studio Code",
        "Code - Insiders",
        "Visual Studio Code - Insiders",
        "Cursor",
        "Windsurf",
        "Zed",
        "Sublime Text",
        "Xcode",
        "IntelliJ IDEA",
        "RustRover",
        "WebStorm",
        "PyCharm",
        "GoLand",
        "CLion",
        "DataGrip",
        "Rider",
        "RubyMine",
        "PhpStorm",
    ],
};

pub(super) const FILE_MANAGER_RULE: AppRule = AppRule {
    bundles: &[
        "com.cocoatech.PathFinder",
        "com.binarynights.ForkLift-3",
        "com.binarynights.ForkLift",
        "com.aone.qspace",
        "com.aone.qspacepro",
        "com.eltima.cmd1",
        "org.kde.dolphin",
        "org.xfce.thunar",
        "nemo",
    ],
    prefixes: &[],
    exes: &[
        "TotalCMD64.exe",
        "TOTALCMD.EXE",
        "dopus.exe",
        "Files.exe",
        "dolphin",
        "thunar",
        "nemo",
        "pcmanfm",
    ],
    names: &[
        "Path Finder",
        "ForkLift",
        "QSpace",
        "QSpace Pro",
        "Commander One",
        "Dolphin",
        "Thunar",
        "Nemo",
        "Total Commander",
        "Directory Opus",
    ],
};

pub(super) fn app_matches(app: &FrontmostAppRef, rule: AppRule) -> bool {
    if let Some(raw_bundle) = app
        .bundle_id
        .as_deref()
        .map(str::trim)
        .filter(|b| !b.is_empty())
    {
        let normalized = raw_bundle.strip_suffix(".desktop").unwrap_or(raw_bundle);
        if rule
            .bundles
            .iter()
            .any(|bundle| normalized == *bundle || raw_bundle == *bundle)
            || rule
                .prefixes
                .iter()
                .any(|prefix| normalized.starts_with(prefix))
        {
            return true;
        }
        if let Some(exe_name) = extract_exe_candidate(normalized) {
            return rule
                .exes
                .iter()
                .any(|candidate| exe_name.eq_ignore_ascii_case(candidate));
        }
        return false;
    }
    rule.names.iter().any(|name| name_eq(app, name))
}

fn extract_exe_candidate(bundle: &str) -> Option<&str> {
    let is_path_or_exe = bundle.contains('/')
        || bundle.contains('\\')
        || (bundle.len() > 4 && bundle[bundle.len() - 4..].eq_ignore_ascii_case(".exe"));
    if is_path_or_exe {
        return bundle.rsplit(['/', '\\']).find(|part| !part.is_empty());
    }
    if !bundle.contains('.') {
        return Some(bundle);
    }
    None
}

#[cfg_attr(target_os = "windows", allow(dead_code))]
pub(super) fn bundle_missing(app: &FrontmostAppRef) -> bool {
    app.bundle_id
        .as_deref()
        .map(str::trim)
        .map(str::is_empty)
        .unwrap_or(true)
}

#[cfg_attr(target_os = "windows", allow(dead_code))]
pub(super) fn has_bundle(app: &FrontmostAppRef, expected: &str) -> bool {
    app.bundle_id
        .as_deref()
        .map(str::trim)
        .map(|val| val.strip_suffix(".desktop").unwrap_or(val))
        == Some(expected)
}

pub(super) fn name_eq(app: &FrontmostAppRef, expected: &str) -> bool {
    app.name
        .as_deref()
        .is_some_and(|name| name.trim().eq_ignore_ascii_case(expected))
}
