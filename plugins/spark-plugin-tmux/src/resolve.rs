//! Summon-time context: terminal pid -> tmux client -> focused pane directory.

use spark_plugin_guest::{FrontmostApp, HostApi, ProvidedContext};

use crate::clients::{
    CLIENT_FORMAT, Socket, TmuxClient, best_client, parse_clients, parse_pid_args, socket_from_args,
};
use crate::exec::{CONTEXT_TIMEOUT_MS, run_ok};
use crate::process::{MAX_DEPTH, PS_TREE_ARGS, descendant_tmux_pids, parse_ps_tree};

pub(crate) fn resolve_with(
    host: &impl HostApi,
    app: &FrontmostApp,
) -> Result<Option<ProvidedContext>, String> {
    let Some(root) = app.pid.filter(|pid| *pid > 1) else {
        return Ok(None);
    };
    let tree = run_ok(host, "ps", PS_TREE_ARGS, CONTEXT_TIMEOUT_MS)?;
    let tmux_pids = descendant_tmux_pids(&parse_ps_tree(&tree), root, MAX_DEPTH);
    if tmux_pids.is_empty() || host.is_canceled() {
        // Plain shell: Spark's built-in terminal provider reads its cwd.
        return Ok(None);
    }
    Ok(find_client(host, &tmux_pids).and_then(|client| context_from_client(&client)))
}

/// Default server first; clients it does not know are looked up on their `-L`/`-S` server.
fn find_client(host: &impl HostApi, tmux_pids: &[u32]) -> Option<TmuxClient> {
    let mut clients = list_clients(host, None);
    let missing: Vec<u32> = tmux_pids
        .iter()
        .copied()
        .filter(|pid| !clients.iter().any(|client| client.pid == *pid))
        .collect();
    if !missing.is_empty() && !host.is_canceled() {
        for socket in custom_sockets(host, &missing) {
            if host.is_canceled() {
                break;
            }
            clients.extend(list_clients(host, Some(&socket)));
        }
    }
    best_client(&clients, tmux_pids)
}

fn list_clients(host: &impl HostApi, socket: Option<&Socket>) -> Vec<TmuxClient> {
    let mut args: Vec<&str> = socket
        .map(|socket| socket.args().to_vec())
        .unwrap_or_default();
    args.extend(["list-clients", "-F", CLIENT_FORMAT]);
    run_ok(host, "tmux", &args, CONTEXT_TIMEOUT_MS)
        .map(|text| parse_clients(&text))
        .unwrap_or_default()
}

fn custom_sockets(host: &impl HostApi, pids: &[u32]) -> Vec<Socket> {
    let list = pids
        .iter()
        .map(u32::to_string)
        .collect::<Vec<_>>()
        .join(",");
    let Ok(text) = run_ok(
        host,
        "ps",
        &["-o", "pid=,args=", "-p", &list],
        CONTEXT_TIMEOUT_MS,
    ) else {
        return Vec::new();
    };
    let mut sockets = Vec::new();
    for (_, args) in parse_pid_args(&text) {
        if let Some(socket) = socket_from_args(&args)
            && !sockets.contains(&socket)
        {
            sockets.push(socket);
        }
    }
    sockets
}

fn context_from_client(client: &TmuxClient) -> Option<ProvidedContext> {
    let path = client.pane_path.trim_end_matches(['\r', '\n']);
    if !path.starts_with('/') {
        return None;
    }
    Some(ProvidedContext {
        active_dir: Some(path.to_owned()),
        selected_files: Vec::new(),
    })
}
