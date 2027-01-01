//! Host CPU load and memory. Linux `/proc` reads are omitted because the guest cannot use `std::fs`.

use spark_plugin_guest::HostApi;

use super::executil::{self, Ran};
use super::model::{HostOs, HostStats};
use super::parse::{memory_from_sources, parse_loadavg};

pub(crate) fn collect_host_stats(host: &impl HostApi, os: HostOs) -> HostStats {
    if host.is_canceled() {
        return HostStats::default();
    }
    match os {
        HostOs::Macos => collect_macos_stats(host),
        HostOs::Linux => HostStats::default(),
        HostOs::Windows => HostStats::default(),
    }
}

fn collect_macos_stats(host: &impl HostApi) -> HostStats {
    let mem = executil::run(host, "sysctl", ["-n", "hw.memsize"]).ok();
    if host.is_canceled() {
        return HostStats::default();
    }
    let vm = executil::run(host, "vm_stat", None::<String>).ok();
    if host.is_canceled() {
        return HostStats::default();
    }
    let load = executil::run(host, "sysctl", ["-n", "vm.loadavg"]).ok();
    HostStats {
        load: load.as_ref().and_then(load_from),
        memory_bytes: memory_from(mem.as_ref(), vm.as_ref()),
    }
}

fn load_from(output: &Ran) -> Option<[f64; 3]> {
    (output.exit_code == 0)
        .then(|| parse_loadavg(&output.stdout))
        .flatten()
}

fn memory_from(mem: Option<&Ran>, vm: Option<&Ran>) -> Option<u64> {
    match (mem, vm) {
        (Some(mem), Some(vm)) if mem.exit_code == 0 && vm.exit_code == 0 => {
            memory_from_sources(&mem.stdout, &vm.stdout)
        }
        _ => None,
    }
}
