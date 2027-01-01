use std::path::PathBuf;

use super::ChromiumInstall;
use crate::util;

pub fn chromium_installs() -> Vec<ChromiumInstall> {
    let mut installs = Vec::new();
    let home = dirs::home_dir();
    let config = dirs::config_dir();
    let local = dirs::data_local_dir();
    let push = |installs: &mut Vec<ChromiumInstall>,
                id: &'static str,
                name: &'static str,
                path: Option<PathBuf>| {
        if let Some(user_data_dir) = path {
            installs.push(ChromiumInstall {
                id,
                name,
                user_data_dir,
            });
        }
    };
    match util::host_os() {
        util::HostOs::Macos => {
            if let Some(home) = home {
                let support = home.join("Library/Application Support");
                for (id, name, relative) in [
                    ("chrome", "Chrome", "Google/Chrome"),
                    ("arc", "Arc", "Arc/User Data"),
                    ("brave", "Brave", "BraveSoftware/Brave-Browser"),
                    ("edge", "Edge", "Microsoft Edge"),
                    ("vivaldi", "Vivaldi", "Vivaldi"),
                ] {
                    push(&mut installs, id, name, Some(support.join(relative)));
                }
            }
        }
        util::HostOs::Linux => {
            if let Some(config) = config {
                for (id, name, relative) in [
                    ("chrome", "Chrome", "google-chrome"),
                    ("arc", "Arc", "Arc/User Data"),
                    ("brave", "Brave", "BraveSoftware/Brave-Browser"),
                    ("edge", "Edge", "microsoft-edge"),
                    ("vivaldi", "Vivaldi", "vivaldi"),
                ] {
                    push(&mut installs, id, name, Some(config.join(relative)));
                }
            }
        }
        util::HostOs::Windows => {
            if let Some(local) = local {
                for (id, name, relative) in [
                    ("chrome", "Chrome", "Google/Chrome/User Data"),
                    ("arc", "Arc", "Arc/User Data"),
                    ("brave", "Brave", "BraveSoftware/Brave-Browser/User Data"),
                    ("edge", "Edge", "Microsoft/Edge/User Data"),
                    ("vivaldi", "Vivaldi", "Vivaldi/User Data"),
                ] {
                    push(&mut installs, id, name, Some(local.join(relative)));
                }
            }
        }
    }
    installs
}

pub fn firefox_profiles_dir() -> Option<PathBuf> {
    match util::host_os() {
        util::HostOs::Macos => {
            Some(dirs::home_dir()?.join("Library/Application Support/Firefox/Profiles"))
        }
        util::HostOs::Linux => Some(dirs::home_dir()?.join(".mozilla/firefox")),
        util::HostOs::Windows => Some(dirs::config_dir()?.join("Mozilla/Firefox/Profiles")),
    }
}

pub fn safari_bookmarks_path() -> Option<PathBuf> {
    safari_support_dir().map(|dir| dir.join("Bookmarks.plist"))
}

pub fn safari_history_path() -> Option<PathBuf> {
    safari_support_dir().map(|dir| dir.join("History.db"))
}

fn safari_support_dir() -> Option<PathBuf> {
    if util::host_os() != util::HostOs::Macos {
        return None;
    }
    Some(dirs::home_dir()?.join("Library/Safari"))
}
