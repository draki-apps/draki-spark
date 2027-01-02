//! Validated kubectl mutations and terminal launches. Argv is never shell-joined except
//! inside the macOS AppleScript string, which is escaped after `validate_terminal_argv`.

mod kubectl;
pub(crate) mod launch;
pub(crate) mod terminal;

pub(crate) use kubectl::{
    get_json_args, kubectl_stdout, namespace_args, switch_context, switch_namespace,
    validate_exec_request,
};
pub(crate) use launch::{
    build_exec_args, build_forward_args, build_logs_args, launch_terminal, port_forward_outcome,
    streaming_outcome,
};
