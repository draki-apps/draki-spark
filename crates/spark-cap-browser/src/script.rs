//! AppleScript sources. Application names are allowlisted literals, never user text.
#![cfg_attr(not(target_os = "macos"), allow(dead_code))]

use crate::catalog::{BrowserEngine, BrowserSpec, allowed_app_name};

const PAGE_JS: &str = "(function(){var node=document.querySelector('article')||document.querySelector('main')||document.body;var html=node?node.innerHTML:'';return (document.title||'')+String.fromCharCode(31)+html;})()";

pub(crate) fn list_script(spec: BrowserSpec) -> Option<String> {
    match spec.engine {
        BrowserEngine::Chromium => Some(chromium_list_script(allowed_app_name(&spec)?)),
        BrowserEngine::Safari => Some(safari_list_script()),
        BrowserEngine::Firefox => None,
    }
}

pub(crate) fn active_script(spec: BrowserSpec) -> Option<String> {
    match spec.engine {
        BrowserEngine::Chromium => Some(chromium_active_script(allowed_app_name(&spec)?)),
        BrowserEngine::Safari => Some(safari_active_script()),
        BrowserEngine::Firefox => None,
    }
}

pub(crate) fn focus_script(spec: BrowserSpec, window_index: u32, tab_index: u32) -> Option<String> {
    if window_index == 0 || tab_index == 0 {
        return None;
    }
    match spec.engine {
        BrowserEngine::Chromium => Some(chromium_focus_script(
            allowed_app_name(&spec)?,
            window_index,
            tab_index,
        )),
        BrowserEngine::Safari => Some(safari_focus_script(window_index, tab_index)),
        BrowserEngine::Firefox => None,
    }
}

pub(crate) fn page_script(spec: BrowserSpec) -> Option<String> {
    let app = allowed_app_name(&spec)?;
    match spec.engine {
        BrowserEngine::Chromium => Some(format!(
            "tell application \"{app}\"\n\
             if (count of windows) is 0 then return \"\"\n\
             tell active tab of front window\n\
             return execute javascript \"{PAGE_JS}\"\n\
             end tell\n\
             end tell\n"
        )),
        BrowserEngine::Safari => Some(
            "tell application \"Safari\"\n\
             if (count of windows) is 0 then return \"\"\n\
             return do JavaScript \"{js}\" in current tab of front window\n\
             end tell\n"
                .replace("{js}", PAGE_JS),
        ),
        BrowserEngine::Firefox => None,
    }
}

fn chromium_list_script(app: &str) -> String {
    format!(
        r#"tell application "{app}"
  set fieldSep to character id 31
  set recordSep to character id 30
  set output to ""
  set totalEmitted to 0
  set windowIndex to 0
  repeat with w in windows
    if totalEmitted >= 512 then exit repeat
    set windowIndex to windowIndex + 1
    set activeIndex to 0
    try
      set activeIndex to active tab index of w
    end try
    set tabIndex to 0
    repeat with t in tabs of w
      if totalEmitted >= 512 then exit repeat
      set tabIndex to tabIndex + 1
      set marker to "0"
      if tabIndex is activeIndex and windowIndex is 1 then set marker to "1"
      set tabUrl to ""
      set tabTitle to ""
      try
        set tabUrl to URL of t
      end try
      try
        set tabTitle to title of t
      end try
      set output to output & (windowIndex as text) & fieldSep & (tabIndex as text) & fieldSep & marker & fieldSep & tabUrl & fieldSep & tabTitle & recordSep
      set totalEmitted to totalEmitted + 1
    end repeat
  end repeat
  return output
end tell"#
    )
}

fn safari_list_script() -> String {
    r#"tell application "Safari"
  set fieldSep to character id 31
  set recordSep to character id 30
  set output to ""
  set totalEmitted to 0
  set windowIndex to 0
  repeat with w in windows
    if totalEmitted >= 512 then exit repeat
    set windowIndex to windowIndex + 1
    set activeIndex to 0
    try
      set activeIndex to index of current tab of w
    end try
    set tabIndex to 0
    repeat with t in tabs of w
      if totalEmitted >= 512 then exit repeat
      set tabIndex to tabIndex + 1
      set marker to "0"
      if tabIndex is activeIndex and windowIndex is 1 then set marker to "1"
      set tabUrl to ""
      set tabTitle to ""
      try
        set tabUrl to URL of t
      end try
      try
        set tabTitle to name of t
      end try
      set output to output & (windowIndex as text) & fieldSep & (tabIndex as text) & fieldSep & marker & fieldSep & tabUrl & fieldSep & tabTitle & recordSep
      set totalEmitted to totalEmitted + 1
    end repeat
  end repeat
  return output
end tell"#
        .to_owned()
}

fn chromium_active_script(app: &str) -> String {
    format!(
        r#"tell application "{app}"
  if (count of windows) is 0 then return ""
  set t to active tab of front window
  set tabUrl to ""
  set tabTitle to ""
  try
    set tabUrl to URL of t
  end try
  try
    set tabTitle to title of t
  end try
  return tabTitle & (character id 31) & tabUrl
end tell"#
    )
}

fn safari_active_script() -> String {
    r#"tell application "Safari"
  if (count of windows) is 0 then return ""
  set t to current tab of front window
  set tabUrl to ""
  set tabTitle to ""
  try
    set tabUrl to URL of t
  end try
  try
    set tabTitle to name of t
  end try
  return tabTitle & (character id 31) & tabUrl
end tell"#
        .to_owned()
}

fn chromium_focus_script(app: &str, window_index: u32, tab_index: u32) -> String {
    format!(
        r#"tell application "{app}"
  activate
  set index of window {window_index} to 1
  set active tab index of front window to {tab_index}
end tell"#
    )
}

fn safari_focus_script(window_index: u32, tab_index: u32) -> String {
    format!(
        r#"tell application "Safari"
  activate
  set index of window {window_index} to 1
  set current tab of front window to tab {tab_index} of front window
end tell"#
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::BROWSERS;

    #[test]
    fn scripts_use_allowlisted_names_and_numeric_indexes_only() {
        let mut chrome = BROWSERS[0];
        chrome.app_name = "Nope\"; evil";
        let listed = list_script(chrome).unwrap();
        assert!(listed.contains("tell application \"Google Chrome\""));
        assert!(!listed.contains("Nope"));
        assert!(!listed.contains("evil"));
        assert!(!listed.contains("do shell script"));
        let focus = focus_script(chrome, 2, 4).unwrap();
        assert!(focus.contains("window 2"));
        assert!(focus.contains("to 4"));
        assert!(focus_script(chrome, 0, 1).is_none());
        let page = page_script(chrome).unwrap();
        assert!(page.contains("execute javascript"));
        assert!(page.contains("document.body"));
        assert!(!page.contains("http://"));
        assert!(!page.contains("https://"));
        let safari = page_script(BROWSERS[5]).unwrap();
        assert!(safari.starts_with("tell application \"Safari\""));
        assert!(safari.contains("do JavaScript"));
        assert!(safari.contains("document.body"));
        assert!(!safari.contains("https://"));
        assert!(
            active_script(chrome)
                .unwrap()
                .contains("tell application \"Google Chrome\"")
        );
        assert!(
            active_script(BROWSERS[5])
                .unwrap()
                .contains("tell application \"Safari\"")
        );
    }
}
