use spark_plugin_guest::HostApi;

use crate::model::KubeSnapshot;
use crate::parse::parse_kubeconfig;

pub(crate) fn load_snapshot(host: &impl HostApi) -> Result<Option<KubeSnapshot>, String> {
    if host.is_canceled() {
        return Ok(None);
    }
    let context = host.get_context()?;
    if host.is_canceled() {
        return Ok(None);
    }
    let Some(home) = context.home_dir.filter(|home| !home.trim().is_empty()) else {
        return Ok(Some(missing_snapshot("~/.kube/config", "~/.kube/config")));
    };
    let path = kubeconfig_path(&home);
    let display_path = shorten_with_home(&path, Some(&home));
    match host.fs_read_bytes(&path) {
        Ok(bytes) => {
            let text = String::from_utf8_lossy(&bytes).into_owned();
            let parsed = parse_kubeconfig(&text);
            Ok(Some(KubeSnapshot {
                path,
                display_path,
                found: true,
                current_context: parsed.current_context,
                contexts: parsed.contexts,
            }))
        }
        Err(_) => Ok(Some(missing_snapshot(&path, &display_path))),
    }
}

fn kubeconfig_path(home: &str) -> String {
    let sep = if home.contains('\\') && !home.contains('/') {
        '\\'
    } else {
        '/'
    };
    let home = home.trim_end_matches(['/', '\\']);
    if sep == '\\' {
        format!(r"{home}\.kube\config")
    } else {
        format!("{home}/.kube/config")
    }
}

pub(crate) fn shorten_with_home(path: &str, home: Option<&str>) -> String {
    let trimmed = path.trim();
    if let Some(home) = home.map(str::trim).filter(|h| !h.is_empty()) {
        let base = home.trim_end_matches(['/', '\\']);
        if let Some(rest) = trimmed.strip_prefix(base) {
            if rest.is_empty() {
                return "~".to_owned();
            }
            if let Some(rel) = rest.strip_prefix('/').or_else(|| rest.strip_prefix('\\')) {
                return format!("~/{}", rel.replace('\\', "/"));
            }
        }
    }
    trimmed.to_owned()
}

fn missing_snapshot(path: &str, display_path: &str) -> KubeSnapshot {
    KubeSnapshot {
        path: path.to_owned(),
        display_path: display_path.to_owned(),
        found: false,
        current_context: String::new(),
        contexts: Vec::new(),
    }
}
