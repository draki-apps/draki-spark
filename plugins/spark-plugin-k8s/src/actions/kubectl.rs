use spark_plugin_guest::{ExecRequest, ExecResponse, HostApi};

use super::launch::{switched_context_outcome, switched_namespace_outcome};
use crate::cache::invalidate_cache;
use crate::items::{kubectl_error_item, truncate_chars, unreachable_item};
use crate::model::{EXEC_TIMEOUT_MS, Fetch, NAMESPACE_JSONPATH};
use crate::parse::{is_safe_k8s_token, require_token};

const ALLOWLISTED_PROGRAMS: &[&str] = &[
    "kubectl",
    "osascript",
    "open",
    "ptyxis",
    "kgx",
    "gnome-terminal",
    "xterm",
    "wt",
    "powershell",
    "pwsh",
    "cmd",
];

pub(crate) fn validate_exec_request(program: &str, args: &[String]) -> Result<(), String> {
    if program.is_empty()
        || program.starts_with('-')
        || program.contains(['/', '\\'])
        || has_unsafe_chars(program)
        || !ALLOWLISTED_PROGRAMS.contains(&program)
    {
        return Err(format!(
            "refusing to run non-allowlisted program `{program}`"
        ));
    }
    for arg in args {
        if arg.is_empty() || has_unsafe_chars(arg) {
            return Err("refusing to run command with unsafe argument".to_owned());
        }
    }
    Ok(())
}

fn has_unsafe_chars(value: &str) -> bool {
    value.chars().any(|ch| {
        !matches!(ch, '\t' | '\n') && (ch.is_control() || matches!(ch, '\u{2028}' | '\u{2029}'))
    })
}

pub(crate) fn namespace_args() -> Vec<String> {
    vec![
        "get".to_owned(),
        "namespaces".to_owned(),
        "-o".to_owned(),
        NAMESPACE_JSONPATH.to_owned(),
    ]
}

pub(crate) fn get_json_args(kind: &str, namespace: Option<&str>) -> Vec<String> {
    let safe_kind = match kind {
        "pods" | "svc" | "namespaces" => kind,
        _ => "pods",
    };
    let mut args = vec!["get".to_owned(), safe_kind.to_owned()];
    if let Some(namespace) = namespace.filter(|name| is_safe_k8s_token(name)) {
        args.push("-n".to_owned());
        args.push(namespace.to_owned());
    }
    args.push("-o".to_owned());
    args.push("json".to_owned());
    args
}

pub(crate) fn kubectl_request(args: Vec<String>) -> Result<ExecRequest, String> {
    validate_exec_request("kubectl", &args)?;
    Ok(ExecRequest {
        program: "kubectl".to_owned(),
        args,
        cwd: None,
        env: Vec::new(),
        stdin: None,
        timeout_ms: Some(EXEC_TIMEOUT_MS),
    })
}

pub(crate) fn kubectl_stdout(host: &impl HostApi, args: Vec<String>) -> Fetch<String> {
    if host.is_canceled() {
        return Fetch::Cancelled;
    }
    let Ok(request) = kubectl_request(args) else {
        return Fetch::Guide(kubectl_error_item("refused unsafe kubectl arguments"));
    };
    match host.exec_command(&request) {
        Err(err) => classify_error(host, &err),
        Ok(output) => classify_output(output),
    }
}

fn classify_error(host: &impl HostApi, err: &str) -> Fetch<String> {
    let lowered = err.to_ascii_lowercase();
    if host.is_canceled() || lowered.contains("cancelled") || lowered.contains("canceled") {
        Fetch::Cancelled
    } else {
        Fetch::Guide(kubectl_error_item(err))
    }
}

fn classify_output(output: ExecResponse) -> Fetch<String> {
    if output.exit_code != 0 {
        let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
        return Fetch::Guide(unreachable_item(&stderr));
    }
    Fetch::Ready(String::from_utf8_lossy(&output.stdout).into_owned())
}

pub(crate) fn run_kubectl(host: &impl HostApi, args: Vec<String>) -> Result<(), String> {
    if host.is_canceled() {
        return Err("canceled".to_owned());
    }
    let request = kubectl_request(args)?;
    match host.exec_command(&request) {
        Err(err) => {
            let lowered = err.to_ascii_lowercase();
            if lowered.contains("cancelled") || lowered.contains("canceled") {
                Err("canceled".to_owned())
            } else {
                Err(err)
            }
        }
        Ok(output) if output.exit_code != 0 => {
            let stderr = String::from_utf8_lossy(&output.stderr);
            let detail = stderr.trim();
            if detail.is_empty() {
                Err("kubectl exited with an error".to_owned())
            } else {
                Err(format!(
                    "kubectl exited with an error: {}",
                    truncate_chars(detail, 180)
                ))
            }
        }
        Ok(_) => Ok(()),
    }
}

pub(crate) fn switch_context(
    host: &impl HostApi,
    name: &str,
) -> Result<spark_plugin_guest::ActionOutcome, String> {
    let name = require_token(name)?;
    run_kubectl(
        host,
        vec![
            "config".to_owned(),
            "use-context".to_owned(),
            name.to_owned(),
        ],
    )?;
    invalidate_cache(host);
    Ok(switched_context_outcome(name))
}

pub(crate) fn switch_namespace(
    host: &impl HostApi,
    name: &str,
) -> Result<spark_plugin_guest::ActionOutcome, String> {
    let name = require_token(name)?;
    let flag = format!("--namespace={name}");
    run_kubectl(
        host,
        vec![
            "config".to_owned(),
            "set-context".to_owned(),
            "--current".to_owned(),
            flag,
        ],
    )?;
    invalidate_cache(host);
    Ok(switched_namespace_outcome(name))
}
