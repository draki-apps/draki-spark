//! Execute start/stop/rm/refresh in place and hand interactive commands to a terminal.

use spark_plugin_guest::{ActionOutcome, HostApi};

use crate::cache::invalidate_cache;
use crate::host_exec::{command_error, detect_cli, run_mutation};
use crate::model::{host_os_from_name, plan_action};
use crate::terminal::{launch_for_host, spawn_launch};

pub(crate) fn run_execute(
    host: &impl HostApi,
    action_id: &str,
    payload: &str,
) -> Result<ActionOutcome, String> {
    if host.is_canceled() {
        return Err("cancelled".to_owned());
    }
    if action_id == "refresh" {
        invalidate_cache(host);
        return Ok(outcome("Refreshed Docker list", false, true));
    }
    let target = payload.trim();
    let plan = plan_action(action_id, target)?;
    let Some(cli) = detect_cli(host) else {
        return Err(
            "container CLI not found — install Docker, OrbStack, or Podman and start the engine"
                .to_owned(),
        );
    };
    if host.is_canceled() {
        return Err("cancelled".to_owned());
    }
    if plan.close_launcher {
        let mut argv = Vec::with_capacity(plan.args.len() + 1);
        argv.push(cli.to_owned());
        argv.extend(plan.args.iter().cloned());
        let os = host_os(host)?;
        let launch = launch_for_host(host, os, &argv)?;
        spawn_launch(host, &launch)?;
        if action_id == "run-image" {
            invalidate_cache(host);
        }
        return Ok(outcome(&plan.toast, true, false));
    }
    let output = run_mutation(host, cli, plan.args)?;
    if !output.ok {
        return Err(command_error(cli, &output));
    }
    invalidate_cache(host);
    Ok(outcome(&plan.toast, false, true))
}

fn host_os(host: &impl HostApi) -> Result<crate::model::HostOs, String> {
    let context = host.get_context()?;
    Ok(host_os_from_name(&context.os))
}

fn outcome(toast: &str, close_launcher: bool, refresh_results: bool) -> ActionOutcome {
    ActionOutcome {
        close_launcher,
        toast: Some(toast.to_owned()),
        copy_text: None,
        open_url: None,
        replace_query: None,
        refresh_results,
    }
}
