use spark_plugin_guest::{ActionOutcome, HostApi};

use crate::actions::{
    build_exec_args, build_forward_args, build_logs_args, launch_terminal, port_forward_outcome,
    streaming_outcome, switch_context, switch_namespace,
};
use crate::cache::invalidate_cache;
use crate::model::{ForwardPayload, NamePayload, PodPayload};
use crate::parse::require_token;

pub(crate) fn run_execute(
    host: &impl HostApi,
    action_id: &str,
    payload: &str,
) -> Result<ActionOutcome, String> {
    if host.is_canceled() {
        return Err("canceled".to_owned());
    }
    match action_id {
        "refresh" => {
            invalidate_cache(host);
            Ok(ActionOutcome {
                close_launcher: false,
                toast: Some("Refreshed Kubernetes view".to_owned()),
                copy_text: None,
                open_url: None,
                replace_query: None,
                refresh_results: true,
            })
        }
        "use-context" => {
            let name = decode_name(payload)?;
            let name = require_token(&name)?.to_owned();
            switch_context(host, &name)
        }
        "set-namespace" => {
            let name = decode_name(payload)?;
            let name = require_token(&name)?.to_owned();
            switch_namespace(host, &name)
        }
        "exec" => {
            let pod = decode_pod(payload)?;
            let args = build_exec_args(&pod)?;
            launch_checked(host, &args)?;
            Ok(streaming_outcome(format!("Exec into {pod}")))
        }
        "logs" => {
            let pod = decode_pod(payload)?;
            let args = build_logs_args(&pod)?;
            launch_checked(host, &args)?;
            Ok(streaming_outcome(format!("Streaming logs for {pod}")))
        }
        "port-forward" => {
            let forward = decode_forward(payload)?;
            let args = build_forward_args(&forward)?;
            launch_checked(host, &args)?;
            Ok(port_forward_outcome(&forward.target, forward.local))
        }
        "copy-context" | "copy-namespace" | "copy-pod" | "copy-pf" | "copy-pf-name"
        | "copy-cluster-info" | "copy-get-contexts" | "copy-get-json" | "copy-get-ns" => {
            Ok(spark_plugin_guest::outcome_copy(payload.to_owned()))
        }
        other => Err(format!("unsupported kubernetes action `{other}`")),
    }
}

fn launch_checked(host: &impl HostApi, args: &[String]) -> Result<(), String> {
    let os = host
        .get_context()
        .map(|ctx| ctx.os)
        .unwrap_or_else(|_| "linux".to_owned());
    launch_terminal(host, &os, args)
}

fn decode_name(payload: &str) -> Result<String, String> {
    let parsed: NamePayload = serde_json::from_str(payload)
        .map_err(|_| "invalid kubernetes action payload".to_owned())?;
    Ok(parsed.name)
}

fn decode_pod(payload: &str) -> Result<String, String> {
    let parsed: PodPayload = serde_json::from_str(payload)
        .map_err(|_| "invalid kubernetes action payload".to_owned())?;
    Ok(parsed.pod)
}

fn decode_forward(payload: &str) -> Result<ForwardPayload, String> {
    serde_json::from_str(payload).map_err(|_| "invalid kubernetes action payload".to_owned())
}
