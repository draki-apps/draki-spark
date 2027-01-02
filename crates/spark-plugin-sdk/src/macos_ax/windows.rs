use super::ffi::{
    AX_ACTION_UNSUPPORTED, AX_API_DISABLED, AxNames, CfRef, activate_pid, array_at, array_len,
    array_type, cg_owner_name, cg_owner_pid, cg_window_alpha, cg_window_layer, cg_window_name,
    cg_window_onscreen, copy_array, copy_bool, copy_raw_window_list, copy_string, create_app,
    dict_bool, dict_f64, dict_i32, dict_string, dict_type, ensure_access, is_type, map_ax_error,
    perform, set_bool, set_timeout,
};
use super::{AxApp, AxCallError, AxWindow, CgWindow, pick_window_index};

const MAX_CG_WINDOWS: usize = 10_000;
const MAX_APP_WINDOWS: usize = 200;

pub(super) fn copy_cg_windows() -> Vec<CgWindow> {
    // Exclude desktop elements. Off-screen (minimized / other Space) windows stay.
    let list_ptr = copy_raw_window_list();
    let Some(list) = CfRef::from_owned(list_ptr) else {
        return Vec::new();
    };
    if !is_type(list.as_ptr(), array_type()) {
        return Vec::new();
    }
    let count = array_len(list.as_ptr()).min(MAX_CG_WINDOWS);
    let mut windows = Vec::with_capacity(count);
    for index in 0..count {
        let dict = array_at(list.as_ptr(), index);
        if !is_type(dict, dict_type()) {
            continue;
        }
        windows.push(CgWindow {
            pid: dict_i32(dict, cg_owner_pid()).unwrap_or(-1),
            owner: dict_string(dict, cg_owner_name()),
            title: dict_string(dict, cg_window_name()),
            layer: dict_i32(dict, cg_window_layer()).unwrap_or(i32::MAX),
            onscreen: dict_bool(dict, cg_window_onscreen()).unwrap_or(false),
            alpha: dict_f64(dict, cg_window_alpha()).unwrap_or(1.0),
        });
    }
    windows
}

pub(super) fn copy_ax_app(pid: i32) -> AxApp {
    let empty = AxApp {
        pid,
        app_name: String::new(),
        windows: Vec::new(),
    };
    if pid <= 0 {
        return empty;
    }
    let Some(app) = create_app(pid) else {
        return empty;
    };
    let Some(names) = AxNames::new() else {
        return empty;
    };
    set_timeout(app.as_ptr(), 0.12);
    let app_name = copy_string(app.as_ptr(), &names.title);
    let Some(windows) = copy_array(app.as_ptr(), &names.windows) else {
        return AxApp {
            pid,
            app_name,
            windows: Vec::new(),
        };
    };
    let count = array_len(windows.as_ptr()).min(MAX_APP_WINDOWS);
    let mut listed = Vec::with_capacity(count);
    for index in 0..count {
        let element = array_at(windows.as_ptr(), index);
        if element.is_null() {
            listed.push(AxWindow {
                title: String::new(),
                minimized: false,
                subrole: String::new(),
            });
            continue;
        }
        set_timeout(element, 0.08);
        listed.push(AxWindow {
            title: copy_string(element, &names.title),
            minimized: copy_bool(element, &names.minimized).unwrap_or(false),
            subrole: copy_string(element, &names.subrole),
        });
    }
    AxApp {
        pid,
        app_name,
        windows: listed,
    }
}

pub(super) fn focus_window(pid: i32, index: usize, title: &str) -> Result<String, AxCallError> {
    ensure_access()?;
    if pid <= 0 {
        return Err(AxCallError::Failed("invalid window target".to_owned()));
    }
    let _ = activate_pid(pid);
    let Some(app) = create_app(pid) else {
        return Err(AxCallError::Failed(
            "couldn't reach that application".to_owned(),
        ));
    };
    let Some(names) = AxNames::new() else {
        return Err(AxCallError::Failed(
            "couldn't prepare Accessibility attributes".to_owned(),
        ));
    };
    set_timeout(app.as_ptr(), 0.2);
    let Some(windows) = copy_array(app.as_ptr(), &names.windows) else {
        return Err(AxCallError::Failed(
            "couldn't find windows for that app".to_owned(),
        ));
    };
    let count = array_len(windows.as_ptr()).min(MAX_APP_WINDOWS);
    let mut titles = Vec::with_capacity(count);
    for slot in 0..count {
        let element = array_at(windows.as_ptr(), slot);
        if element.is_null() {
            titles.push(String::new());
            continue;
        }
        set_timeout(element, 0.08);
        titles.push(copy_string(element, &names.title));
    }
    let Some(chosen) = pick_window_index(&titles, index, title) else {
        return Err(AxCallError::Failed(
            "that window is no longer open".to_owned(),
        ));
    };
    let element = array_at(windows.as_ptr(), chosen);
    if element.is_null() {
        return Err(AxCallError::Failed(
            "that window is no longer open".to_owned(),
        ));
    }
    set_timeout(element, 0.2);
    let unminimize = set_bool(element, &names.minimized, false);
    let raised = perform(element, &names.raise);
    let made_main = set_bool(element, &names.main_attr, true);
    let _ = set_bool(element, &names.focused, true);
    for code in [unminimize, raised, made_main] {
        if code == AX_API_DISABLED {
            return Err(AxCallError::Untrusted);
        }
    }
    if unminimize != 0 && raised != 0 && made_main != 0 && raised != AX_ACTION_UNSUPPORTED {
        return Err(map_ax_error(raised, "couldn't focus that window"));
    }
    let shown = titles
        .get(chosen)
        .map(|value| value.trim())
        .filter(|value| !value.is_empty())
        .unwrap_or(title.trim());
    if shown.is_empty() {
        Ok("window".to_owned())
    } else {
        Ok(shown.to_owned())
    }
}
