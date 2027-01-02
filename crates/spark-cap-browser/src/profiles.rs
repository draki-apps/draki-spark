//! Cross-OS browser profile discovery with strict symlink rejection and bounded scan caps.
//!
//! Discovers Chrome, Chromium, Arc, Brave, Edge, Vivaldi, Safari, and Firefox profiles across
//! macOS, Linux (XDG, Flatpak, Snap), and Windows (AppData & packaged Microsoft Store installs).

use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use spark_plugin_sdk::browser_config::{ChromiumInstall, EnabledBrowsers};

use crate::fs_guard::{is_real_dir, real_regular_file_meta};

pub const MAX_PROFILES_PER_ROOT: usize = 16;
const DISCOVERY_CACHE_TTL: Duration = Duration::from_millis(500);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HostPlatform {
    Macos,
    Linux,
    Windows,
}

impl HostPlatform {
    pub const fn current() -> Self {
        #[cfg(target_os = "windows")]
        {
            Self::Windows
        }
        #[cfg(target_os = "linux")]
        {
            Self::Linux
        }
        #[cfg(not(any(target_os = "windows", target_os = "linux")))]
        {
            Self::Macos
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrowserProfileKind {
    Chromium,
    Firefox,
    Safari,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscoveredProfile {
    pub browser_id: String,
    pub browser_name: String,
    pub profile_name: String,
    pub kind: BrowserProfileKind,
    pub profile_dir: PathBuf,
    pub bookmarks_path: Option<PathBuf>,
    pub history_db_path: Option<PathBuf>,
}

struct ChromiumFamilySpec {
    /// Source-toggle id checked against [`EnabledBrowsers::allows`] (`"chrome"` covers Chromium).
    toggle_id: &'static str,
    browser_id: &'static str,
    name: &'static str,
    macos: &'static [&'static str],
    linux: &'static [&'static str],
    windows: &'static [&'static str],
}

const CHROMIUM_SPECS: &[ChromiumFamilySpec] = &[
    ChromiumFamilySpec {
        toggle_id: "chrome",
        browser_id: "chrome",
        name: "Chrome",
        macos: &["Library/Application Support/Google/Chrome"],
        linux: &[
            ".config/google-chrome",
            ".var/app/com.google.Chrome/config/google-chrome",
        ],
        windows: &["AppData/Local/Google/Chrome/User Data"],
    },
    ChromiumFamilySpec {
        toggle_id: "chrome",
        browser_id: "chromium",
        name: "Chromium",
        macos: &["Library/Application Support/Chromium"],
        linux: &[
            ".config/chromium",
            "snap/chromium/common/chromium",
            ".var/app/org.chromium.Chromium/config/chromium",
        ],
        windows: &["AppData/Local/Chromium/User Data"],
    },
    ChromiumFamilySpec {
        toggle_id: "arc",
        browser_id: "arc",
        name: "Arc",
        macos: &["Library/Application Support/Arc/User Data"],
        linux: &[".config/Arc/User Data"],
        windows: &[
            "AppData/Local/Arc/User Data",
            "AppData/Local/Packages/TheBrowserCompany.Arc_ttt1ap7aakyb4/LocalCache/Local/Arc/User Data",
        ],
    },
    ChromiumFamilySpec {
        toggle_id: "brave",
        browser_id: "brave",
        name: "Brave",
        macos: &["Library/Application Support/BraveSoftware/Brave-Browser"],
        linux: &[
            ".config/BraveSoftware/Brave-Browser",
            ".var/app/com.brave.Browser/config/BraveSoftware/Brave-Browser",
        ],
        windows: &["AppData/Local/BraveSoftware/Brave-Browser/User Data"],
    },
    ChromiumFamilySpec {
        toggle_id: "edge",
        browser_id: "edge",
        name: "Edge",
        macos: &["Library/Application Support/Microsoft Edge"],
        linux: &[
            ".config/microsoft-edge",
            ".var/app/com.microsoft.Edge/config/microsoft-edge",
        ],
        windows: &["AppData/Local/Microsoft/Edge/User Data"],
    },
    ChromiumFamilySpec {
        toggle_id: "vivaldi",
        browser_id: "vivaldi",
        name: "Vivaldi",
        macos: &["Library/Application Support/Vivaldi"],
        linux: &[
            ".config/vivaldi",
            ".var/app/com.vivaldi.Vivaldi/config/vivaldi",
        ],
        windows: &["AppData/Local/Vivaldi/User Data"],
    },
];

pub(crate) fn chromium_installs_in(
    home_dir: &Path,
    platform: HostPlatform,
) -> Vec<ChromiumInstall> {
    if !is_real_dir(home_dir) {
        return Vec::new();
    }
    let mut out = Vec::new();
    for spec in CHROMIUM_SPECS {
        let rels = match platform {
            HostPlatform::Macos => spec.macos,
            HostPlatform::Linux => spec.linux,
            HostPlatform::Windows => spec.windows,
        };
        for rel in rels {
            let dir = home_dir.join(rel);
            if is_real_dir(&dir) {
                out.push(ChromiumInstall {
                    id: spec.toggle_id,
                    name: spec.name,
                    user_data_dir: dir,
                });
            }
        }
    }
    out
}

pub(crate) fn host_home_dir() -> Option<PathBuf> {
    let os_val = std::env::var_os("HOME")
        .filter(|v| !v.is_empty())
        .or_else(|| std::env::var_os("USERPROFILE").filter(|v| !v.is_empty()))?;
    let path = PathBuf::from(os_val);
    is_real_dir(&path).then_some(path)
}

struct CachedDiscovery {
    home: PathBuf,
    platform: HostPlatform,
    enabled: EnabledBrowsers,
    at: Instant,
    profiles: Vec<DiscoveredProfile>,
}

fn discovery_cache() -> &'static Mutex<Option<CachedDiscovery>> {
    static CACHE: OnceLock<Mutex<Option<CachedDiscovery>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(None))
}

/// Discovers real (non-symlinked) browser profiles for the active host user.
pub fn discover_browser_profiles(enabled: EnabledBrowsers) -> Vec<DiscoveredProfile> {
    let Some(home) = host_home_dir() else {
        return Vec::new();
    };
    let platform = HostPlatform::current();
    {
        let guard = discovery_cache()
            .lock()
            .unwrap_or_else(|err| err.into_inner());
        if let Some(cached) = guard.as_ref()
            && cached.home == home
            && cached.platform == platform
            && cached.enabled == enabled
            && cached.at.elapsed() < DISCOVERY_CACHE_TTL
        {
            return cached.profiles.clone();
        }
    }
    let found = discover_browser_profiles_in(&home, platform, enabled);
    let mut guard = discovery_cache()
        .lock()
        .unwrap_or_else(|err| err.into_inner());
    *guard = Some(CachedDiscovery {
        home,
        platform,
        enabled,
        at: Instant::now(),
        profiles: found.clone(),
    });
    found
}

/// Hermetic cross-OS profile discovery rooted under `home_dir` (rejecting all symlinks).
pub fn discover_browser_profiles_in(
    home_dir: &Path,
    platform: HostPlatform,
    enabled: EnabledBrowsers,
) -> Vec<DiscoveredProfile> {
    if !is_real_dir(home_dir) {
        return Vec::new();
    }
    let mut profiles = Vec::new();

    for spec in CHROMIUM_SPECS {
        if !enabled.allows(spec.toggle_id) {
            continue;
        }
        let rels = match platform {
            HostPlatform::Macos => spec.macos,
            HostPlatform::Linux => spec.linux,
            HostPlatform::Windows => spec.windows,
        };
        for rel in rels {
            let root = home_dir.join(rel);
            if !root_chain_is_symlink_free(home_dir, &root) {
                continue;
            }
            discover_chromium_root(&root, spec.browser_id, spec.name, &mut profiles);
        }
    }

    if platform == HostPlatform::Macos && enabled.allows("safari") {
        let safari_dir = home_dir.join("Library/Safari");
        if root_chain_is_symlink_free(home_dir, &safari_dir) {
            let bookmarks = safari_dir.join("Bookmarks.plist");
            let history = safari_dir.join("History.db");
            let bookmarks_path = real_regular_file_meta(&bookmarks).map(|_| bookmarks);
            let history_db_path = real_regular_file_meta(&history).map(|_| history);
            if bookmarks_path.is_some() || history_db_path.is_some() {
                profiles.push(DiscoveredProfile {
                    browser_id: "safari".to_owned(),
                    browser_name: "Safari".to_owned(),
                    profile_name: "Default".to_owned(),
                    kind: BrowserProfileKind::Safari,
                    profile_dir: safari_dir,
                    bookmarks_path,
                    history_db_path,
                });
            }
        }
    }

    if enabled.allows("firefox") {
        let ff_rels: &[&str] = match platform {
            HostPlatform::Macos => &["Library/Application Support/Firefox/Profiles"],
            HostPlatform::Linux => &[
                ".mozilla/firefox",
                "snap/firefox/common/.mozilla/firefox",
                ".var/app/org.mozilla.firefox/.mozilla/firefox",
            ],
            HostPlatform::Windows => &["AppData/Roaming/Mozilla/Firefox/Profiles"],
        };
        for rel in ff_rels {
            let root = home_dir.join(rel);
            if !root_chain_is_symlink_free(home_dir, &root) {
                continue;
            }
            discover_firefox_root(&root, &mut profiles);
        }
    }

    profiles
}

fn root_chain_is_symlink_free(home_dir: &Path, target: &Path) -> bool {
    if !is_real_dir(target) {
        return false;
    }
    let Ok(rel) = target.strip_prefix(home_dir) else {
        return false;
    };
    let mut cur = home_dir.to_path_buf();
    for component in rel.components() {
        cur.push(component);
        if !is_real_dir(&cur) {
            return false;
        }
    }
    true
}

fn discover_chromium_root(
    root: &Path,
    browser_id: &str,
    browser_name: &str,
    out: &mut Vec<DiscoveredProfile>,
) {
    let Ok(entries) = std::fs::read_dir(root) else {
        return;
    };
    let mut candidates: Vec<(String, PathBuf)> = entries
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().to_str()?.to_owned();
            if name != "Default" && !name.starts_with("Profile ") {
                return None;
            }
            let path = entry.path();
            is_real_dir(&path).then_some((name, path))
        })
        .collect();

    candidates.sort_by(|a, b| {
        (a.0 != "Default")
            .cmp(&(b.0 != "Default"))
            .then_with(|| a.0.cmp(&b.0))
    });

    for (profile_name, profile_dir) in candidates.into_iter().take(MAX_PROFILES_PER_ROOT) {
        let bm = profile_dir.join("Bookmarks");
        let hist = profile_dir.join("History");
        let bookmarks_path = real_regular_file_meta(&bm).map(|_| bm);
        let history_db_path = real_regular_file_meta(&hist).map(|_| hist);
        if bookmarks_path.is_none() && history_db_path.is_none() {
            continue;
        }
        out.push(DiscoveredProfile {
            browser_id: browser_id.to_owned(),
            browser_name: browser_name.to_owned(),
            profile_name,
            kind: BrowserProfileKind::Chromium,
            profile_dir,
            bookmarks_path,
            history_db_path,
        });
    }
}

fn discover_firefox_root(root: &Path, out: &mut Vec<DiscoveredProfile>) {
    let Ok(entries) = std::fs::read_dir(root) else {
        return;
    };
    let mut candidates: Vec<(String, PathBuf)> = entries
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().to_str()?.to_owned();
            if name.starts_with('.') || name.eq_ignore_ascii_case("Crash Reports") {
                return None;
            }
            let path = entry.path();
            is_real_dir(&path).then_some((name, path))
        })
        .collect();

    candidates.sort_by(|a, b| a.0.cmp(&b.0));

    for (profile_name, profile_dir) in candidates.into_iter().take(MAX_PROFILES_PER_ROOT) {
        let places = profile_dir.join("places.sqlite");
        let Some(_) = real_regular_file_meta(&places) else {
            continue;
        };
        out.push(DiscoveredProfile {
            browser_id: "firefox".to_owned(),
            browser_name: "Firefox".to_owned(),
            profile_name,
            kind: BrowserProfileKind::Firefox,
            profile_dir,
            bookmarks_path: Some(places.clone()),
            history_db_path: Some(places),
        });
    }
}
