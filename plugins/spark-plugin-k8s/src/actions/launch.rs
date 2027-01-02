use spark_plugin_guest::{ActionOutcome, ExecRequest, HostApi};

use super::terminal::terminal_launch_for_host;
use crate::model::ForwardPayload;
use crate::parse::{require_forward_target, require_token};

pub(crate) fn build_exec_args(pod: &str) -> Result<Vec<String>, String> {
    let pod = require_token(pod)?;
    Ok(vec![
        "kubectl".to_owned(),
        "exec".to_owned(),
        "-it".to_owned(),
        pod.to_owned(),
        "--".to_owned(),
        "sh".to_owned(),
    ])
}

pub(crate) fn build_logs_args(pod: &str) -> Result<Vec<String>, String> {
    let pod = require_token(pod)?;
    Ok(vec![
        "kubectl".to_owned(),
        "logs".to_owned(),
        "-f".to_owned(),
        pod.to_owned(),
    ])
}

pub(crate) fn build_forward_args(payload: &ForwardPayload) -> Result<Vec<String>, String> {
    let target = require_forward_target(&payload.target)?.to_owned();
    if payload.local == 0 || payload.remote == 0 {
        return Err("invalid kubernetes port".to_owned());
    }
    let mapping = format!("{}:{}", payload.local, payload.remote);
    require_token(&mapping)?;
    Ok(vec![
        "kubectl".to_owned(),
        "port-forward".to_owned(),
        target,
        mapping,
    ])
}

pub(crate) fn validate_terminal_argv(args: &[String]) -> Result<(), String> {
    if args.first().map(String::as_str) != Some("kubectl") {
        return Err("refusing to launch a non-kubectl command".to_owned());
    }
    if args.iter().any(|arg| !is_launch_arg(arg)) {
        return Err("invalid kubernetes identifier".to_owned());
    }
    Ok(())
}

fn is_launch_arg(arg: &str) -> bool {
    matches!(arg, "--" | "-it" | "-f")
        || (crate::parse::is_safe_k8s_token(arg) && !arg.starts_with('-'))
}

pub(crate) fn launch_terminal(
    host: &impl HostApi,
    os: &str,
    argv: &[String],
) -> Result<(), String> {
    validate_terminal_argv(argv)?;
    let hint = host.get_context().ok().and_then(|ctx| ctx.frontmost_app);
    let command = terminal_launch_for_host(host, os, hint.as_deref(), argv);
    super::validate_exec_request(&command.program, &command.args)?;
    host.spawn_detached(&ExecRequest {
        program: command.program,
        args: command.args,
        cwd: None,
        env: Vec::new(),
        stdin: None,
        timeout_ms: None,
    })
    .map_err(|err| format!("failed to open a terminal: {err}"))
}

pub(crate) fn switched_context_outcome(name: &str) -> ActionOutcome {
    ActionOutcome {
        close_launcher: false,
        toast: Some(format!("Switched k8s context to {name}")),
        copy_text: None,
        open_url: None,
        replace_query: None,
        refresh_results: true,
    }
}

pub(crate) fn switched_namespace_outcome(name: &str) -> ActionOutcome {
    ActionOutcome {
        close_launcher: false,
        toast: Some(format!("Switched namespace to {name}")),
        copy_text: None,
        open_url: None,
        replace_query: None,
        refresh_results: true,
    }
}

pub(crate) fn port_forward_outcome(target: &str, local: u16) -> ActionOutcome {
    ActionOutcome {
        close_launcher: true,
        toast: Some(format!("Port-forwarding {target} → localhost:{local}")),
        copy_text: Some(format!("http://127.0.0.1:{local}")),
        open_url: None,
        replace_query: None,
        refresh_results: false,
    }
}

pub(crate) fn streaming_outcome(toast: String) -> ActionOutcome {
    ActionOutcome {
        close_launcher: true,
        toast: Some(toast),
        copy_text: None,
        open_url: None,
        replace_query: None,
        refresh_results: false,
    }
}
