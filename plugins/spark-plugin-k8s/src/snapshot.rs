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
        return Ok(Some(missing_snapshot("~/.kube/config")));
    };
    let path = kubeconfig_path(&home);
    match host.fs_read_bytes(&path) {
        Ok(bytes) => {
            let text = String::from_utf8_lossy(&bytes).into_owned();
            let parsed = parse_kubeconfig(&text);
            Ok(Some(KubeSnapshot {
                path,
                found: true,
                current_context: parsed.current_context,
                contexts: parsed.contexts,
            }))
        }
        Err(_) => Ok(Some(missing_snapshot(&path))),
    }
}

fn kubeconfig_path(home: &str) -> String {
    let home = home.trim_end_matches(['/', '\\']);
    format!("{home}/.kube/config")
}

fn missing_snapshot(path: &str) -> KubeSnapshot {
    KubeSnapshot {
        path: path.to_owned(),
        found: false,
        current_context: String::new(),
        contexts: Vec::new(),
    }
}
