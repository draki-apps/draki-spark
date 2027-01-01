use super::{PreviewEngine, PreviewItem};

impl PreviewEngine {
    pub(super) fn query_docker(&self, body: &str) -> Vec<PreviewItem> {
        let q = body.trim().to_ascii_lowercase();
        let containers = [
            ("spark-postgres", "postgres:17-alpine", "5432/tcp"),
            ("spark-redis", "redis:7.4-alpine", "6379/tcp"),
            ("spark-webdav", "bytemark/webdav", "8080/tcp"),
        ];
        containers
            .into_iter()
            .enumerate()
            .filter(|(_, (name, image, _))| {
                q.is_empty()
                    || name.contains(&q)
                    || image.contains(&q)
            })
            .map(|(idx, (name, image, port))| {
                let stopped = self.stopped_containers.contains(name);
                let status = if stopped { "Exited" } else { "Up 3h" };
                PreviewItem {
                    id: format!("dk:{name}"),
                    title: name.to_string(),
                    subtitle: format!("{image} · {port} · Press Enter to {}", if stopped { "start" } else { "stop" }),
                    badge: status.to_string(),
                    icon_key: "docker".to_string(),
                    swatch_hex: String::new(),
                    primary_action: "docker_toggle".to_string(),
                    payload: name.to_string(),
                    copy_text: format!("docker exec -it {name} sh"),
                    preview_title: name.to_string(),
                    preview_subtitle: format!("Container · {status}"),
                    preview_body: format!(
                        "Container: {name}\nImage:     {image}\nPorts:     {port}\nStatus:    {status}\n\nPress Enter to toggle Running / Stopped in this live preview."
                    ),
                    preview_path: String::new(),
                    control_kind: String::new(),
                    control_key: String::new(),
                    control_on: false,
                    control_value: String::new(),
                    choice_a: String::new(),
                    choice_b: String::new(),
                    choice_c: String::new(),
                    score: 9_400 - (idx as i64 * 15),
                }
            })
            .collect()
    }

    pub(super) fn query_k8s(&self, body: &str) -> Vec<PreviewItem> {
        let q = body.trim().to_ascii_lowercase();
        ["prod-us-east", "staging-eu-west", "kind-local"]
            .into_iter()
            .enumerate()
            .filter(|(_, ctx)| q.is_empty() || ctx.contains(&q))
            .map(|(idx, ctx)| {
                let active = self.active_k8s_ctx == ctx;
                PreviewItem {
                    id: format!("k8s:{ctx}"),
                    title: ctx.to_string(),
                    subtitle: if active {
                        "Active kubeconfig context".to_string()
                    } else {
                        "Press Enter to switch kubectl context".to_string()
                    },
                    badge: if active { "Current" } else { "Context" }.to_string(),
                    icon_key: "kubernetes".to_string(),
                    swatch_hex: String::new(),
                    primary_action: "k8s_ctx".to_string(),
                    payload: ctx.to_string(),
                    copy_text: format!("kubectl config use-context {ctx}"),
                    preview_title: format!("Kubernetes · {ctx}"),
                    preview_subtitle: "Parsed locally from ~/.kube/config".to_string(),
                    preview_body: format!(
                        "Context:   {ctx}\nNamespace: default\nPods:      api-gateway-7d8f (Running)\n           worker-queue-4b1c (Running)\n\nPort Forward:\n  kubectl port-forward svc/api-gateway 8080:80"
                    ),
                    preview_path: String::new(),
                    control_kind: String::new(),
                    control_key: String::new(),
                    control_on: false,
                    control_value: String::new(),
                    choice_a: String::new(),
                    choice_b: String::new(),
                    choice_c: String::new(),
                    score: if active { 9_800 } else { 9_100 - (idx as i64 * 15) },
                }
            })
            .collect()
    }

    pub(super) fn query_ports(&self, body: &str) -> Vec<PreviewItem> {
        let q = body.trim().to_ascii_lowercase();
        let ports: &[(u16, &str, u32)] = &[
            (3000, "node (astro dev)", 41820),
            (5432, "postgres", 18442),
            (8080, "cargo-run (api)", 52109),
        ];
        ports
            .iter()
            .filter(|(p, proc_name, _)| {
                !self.freed_ports.contains(p)
                    && (q.is_empty()
                        || p.to_string().contains(&q)
                        || proc_name.to_ascii_lowercase().contains(&q))
            })
            .enumerate()
            .map(|(idx, (port, proc_name, pid))| PreviewItem {
                id: format!("port:{port}"),
                title: format!(":{port} · {proc_name}"),
                subtitle: format!("PID {pid} · TCP LISTEN · Press Enter to send SIGTERM"),
                badge: format!(":{port}"),
                icon_key: "network".to_string(),
                swatch_hex: String::new(),
                primary_action: "kill_port".to_string(),
                payload: port.to_string(),
                copy_text: format!("kill -TERM {pid}"),
                preview_title: format!("Port :{port}"),
                preview_subtitle: format!("{proc_name} (PID {pid})"),
                preview_body: format!(
                    "Address:  127.0.0.1:{port}\nProcess:  {proc_name}\nPID:      {pid}\nSafety:   Spark blocks PID <= 1 and its own PID.\n\nPress Enter to free :{port} in this live preview."
                ),
                preview_path: String::new(),
                control_kind: String::new(),
                control_key: String::new(),
                control_on: false,
                control_value: String::new(),
                choice_a: String::new(),
                choice_b: String::new(),
                choice_c: String::new(),
                score: 9_400 - (idx as i64 * 15),
            })
            .collect()
    }

    pub(super) fn query_ssh(&self, body: &str) -> Vec<PreviewItem> {
        let q = body.trim().to_ascii_lowercase();
        let hosts = [
            ("prod-edge-01", "ubuntu@203.0.113.10", "Jump: bastion"),
            ("build-linux", "ci@198.51.100.24", "Direct · Ed25519"),
            ("home-nas", "admin@192.168.1.20", "LAN · Port 2222"),
        ];
        hosts
            .into_iter()
            .enumerate()
            .filter(|(_, (alias, addr, _))| {
                q.is_empty() || alias.contains(&q) || addr.contains(&q)
            })
            .map(|(idx, (alias, addr, meta))| PreviewItem {
                id: format!("ssh:{alias}"),
                title: alias.to_string(),
                subtitle: format!("{addr} · {meta}"),
                badge: "SSH".to_string(),
                icon_key: "terminal".to_string(),
                swatch_hex: String::new(),
                primary_action: "toast".to_string(),
                payload: format!("Opening terminal: ssh {alias}"),
                copy_text: format!("ssh {alias}"),
                preview_title: format!("ssh {alias}"),
                preview_subtitle: format!("~/.ssh/config · {meta}"),
                preview_body: format!(
                    "Host {alias}\n  HostName {addr}\n  IdentityFile ~/.ssh/id_ed25519\n\nCommand:\n  ssh {alias}"
                ),
                preview_path: String::new(),
                control_kind: String::new(),
                control_key: String::new(),
                control_on: false,
                control_value: String::new(),
                choice_a: String::new(),
                choice_b: String::new(),
                choice_c: String::new(),
                score: 9_300 - (idx as i64 * 15),
            })
            .collect()
    }

    pub(super) fn query_clipboard(&self, body: &str) -> Vec<PreviewItem> {
        let q = body.trim().to_ascii_lowercase();
        self.clipboard_history
            .iter()
            .enumerate()
            .filter(|(_, (title, val, src))| {
                q.is_empty()
                    || title.to_ascii_lowercase().contains(&q)
                    || val.to_ascii_lowercase().contains(&q)
                    || src.to_ascii_lowercase().contains(&q)
            })
            .map(|(idx, (title, val, src))| PreviewItem {
                id: format!("cb:{idx}"),
                title: title.clone(),
                subtitle: src.clone(),
                badge: if src.contains("OCR") {
                    "OCR".to_string()
                } else {
                    "Clip".to_string()
                },
                icon_key: "clipboard".to_string(),
                swatch_hex: String::new(),
                primary_action: "copy".to_string(),
                payload: val.clone(),
                copy_text: val.clone(),
                preview_title: "Clipboard Entry".to_string(),
                preview_subtitle: src.clone(),
                preview_body: val.clone(),
                preview_path: String::new(),
                control_kind: String::new(),
                control_key: String::new(),
                control_on: false,
                control_value: String::new(),
                choice_a: String::new(),
                choice_b: String::new(),
                choice_c: String::new(),
                score: 9_400 - (idx as i64 * 15),
            })
            .collect()
    }

    pub(super) fn query_crates(&self, body: &str) -> Vec<PreviewItem> {
        let q = body.trim().to_ascii_lowercase();
        let deps = [
            ("tokio", "1.42", "1.44.2"),
            ("serde_json", "1.0.135", "1.0.140"),
            ("reqwest", "0.13.0", "0.13.2"),
        ];
        deps.into_iter()
            .enumerate()
            .filter(|(_, (name, _, _))| q.is_empty() || name.contains(&q))
            .map(|(idx, (name, cur, latest))| {
                let updated = self.updated_deps.contains(name);
                PreviewItem {
                    id: format!("crate:{name}"),
                    title: format!("{name}  {cur} -> {latest}"),
                    subtitle: if updated {
                        "Updated in ~/projects/spark/Cargo.toml".to_string()
                    } else {
                        "Outdated in Cargo.toml · Press Enter for 1-click update".to_string()
                    },
                    badge: if updated { "Up to date" } else { "Update" }.to_string(),
                    icon_key: "package".to_string(),
                    swatch_hex: String::new(),
                    primary_action: "update_dep".to_string(),
                    payload: name.to_string(),
                    copy_text: format!("{name} = \"{latest}\""),
                    preview_title: format!("crates.io · {name}"),
                    preview_subtitle: "~/projects/spark/Cargo.toml".to_string(),
                    preview_body: format!(
                        "Manifest: ~/projects/spark/Cargo.toml\nCurrent:  {cur}\nLatest:   {latest}\nStatus:   {}\n\nPreserves comments, features, and ^ / ~ / = prefixes.",
                        if updated { "Updated" } else { "Update available" }
                    ),
                    preview_path: "~/projects/spark/Cargo.toml".to_string(),
                    control_kind: String::new(),
                    control_key: String::new(),
                    control_on: false,
                    control_value: String::new(),
                    choice_a: String::new(),
                    choice_b: String::new(),
                    choice_c: String::new(),
                    score: 9_400 - (idx as i64 * 15),
                }
            })
            .collect()
    }

    pub(super) fn query_zip(&self, _body: &str) -> Vec<PreviewItem> {
        vec![PreviewItem {
            id: "zip:create".to_string(),
            title: "Compress Cargo.toml -> Cargo.toml.zip".to_string(),
            subtitle: "Active Finder selection · Supports -p password & ZIP-bomb guard".to_string(),
            badge: "ZIP".to_string(),
            icon_key: "archive".to_string(),
            swatch_hex: String::new(),
            primary_action: "zip_compress".to_string(),
            payload: "~/projects/spark/Cargo.toml".to_string(),
            copy_text: "~/projects/spark/Cargo.toml.zip".to_string(),
            preview_title: "ZIP Archive & Encrypt".to_string(),
            preview_subtitle: "Non-clobbering archive output".to_string(),
            preview_body: "Selected: ~/projects/spark/Cargo.toml (4.1 KB)\nOutput:   ~/projects/spark/Cargo.toml.zip\nSecurity: Central directory checked before extraction (rejects > 50k entries, > 2 GiB, ratio > 100:1, symlinks, Zip-Slip).".to_string(),
            preview_path: "~/projects/spark/Cargo.toml".to_string(),
            control_kind: String::new(),
            control_key: String::new(),
            control_on: false,
            control_value: String::new(),
            choice_a: String::new(),
            choice_b: String::new(),
            choice_c: String::new(),
            score: 9_300,
        }]
    }
}
