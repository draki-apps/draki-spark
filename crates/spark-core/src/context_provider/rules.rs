use super::FrontmostAppRef;

pub(super) struct AppRule {
    bundles: &'static [&'static str],
    prefixes: &'static [&'static str],
    names: &'static [&'static str],
}

pub(super) const FINDER_RULE: AppRule = AppRule {
    bundles: &["com.apple.finder"],
    prefixes: &[],
    names: &["Finder"],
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
        "org.kde.konsole",
        "org.wezfurlong.wezterm",
    ],
    prefixes: &[],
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
        "Konsole",
        "konsole",
        "wezterm",
        "ghostty",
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
    ],
    prefixes: &[],
    names: &[
        "Path Finder",
        "ForkLift",
        "QSpace",
        "QSpace Pro",
        "Commander One",
    ],
};

pub(super) fn app_matches(app: &FrontmostAppRef, rule: AppRule) -> bool {
    if !bundle_missing(app) {
        return rule.bundles.iter().any(|bundle| has_bundle(app, bundle))
            || rule
                .prefixes
                .iter()
                .any(|prefix| bundle_starts_with(app, prefix));
    }
    rule.names.iter().any(|name| name_eq(app, name))
}

pub(super) fn bundle_missing(app: &FrontmostAppRef) -> bool {
    app.bundle_id.as_deref().map(str::is_empty).unwrap_or(true)
}

pub(super) fn has_bundle(app: &FrontmostAppRef, expected: &str) -> bool {
    app.bundle_id.as_deref() == Some(expected)
}

fn bundle_starts_with(app: &FrontmostAppRef, prefix: &str) -> bool {
    app.bundle_id
        .as_deref()
        .is_some_and(|bundle| bundle.starts_with(prefix))
}

pub(super) fn name_eq(app: &FrontmostAppRef, expected: &str) -> bool {
    app.name
        .as_deref()
        .is_some_and(|name| name.eq_ignore_ascii_case(expected))
}
