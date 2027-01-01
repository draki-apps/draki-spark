//! Host CPU load and memory across macOS (`sysctl`/`vm_stat`), Linux (`/proc`), and Windows (`powershell`).

use spark_plugin_guest::HostApi;

use super::executil::{self, Ran};
use super::model::{HostOs, HostStats};
use super::parse::{
    memory_from_sources, parse_loadavg, parse_proc_loadavg, parse_proc_meminfo,
    parse_uptime_loadavg, parse_windows_host_stats,
};

pub(crate) const WINDOWS_STATS_SCRIPT: &str = "$os=Get-CimInstance Win32_OperatingSystem;Write-Output \"TotalVisibleMemorySize=$($os.TotalVisibleMemorySize)\";Write-Output \"FreePhysicalMemory=$($os.FreePhysicalMemory)\";Get-CimInstance Win32_Processor|ForEach-Object{Write-Output \"LoadPercentage=$($_.LoadPercentage)\"}";

pub(crate) fn collect_host_stats(host: &impl HostApi, os: HostOs) -> HostStats {
    if host.is_canceled() {
        return HostStats::default();
    }
    match os {
        HostOs::Macos => collect_macos_stats(host),
        HostOs::Linux => collect_linux_stats(host),
        HostOs::Windows => collect_windows_stats(host),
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
        cpu_percent: None,
    }
}

fn collect_linux_stats(host: &impl HostApi) -> HostStats {
    let mem_bytes =
        read_linux_file(host, "/proc/meminfo").and_then(|text| parse_proc_meminfo(&text));
    if host.is_canceled() {
        return HostStats::default();
    }
    let load = read_linux_file(host, "/proc/loadavg")
        .and_then(|text| parse_proc_loadavg(&text))
        .or_else(|| {
            executil::run(host, "uptime", None::<String>)
                .ok()
                .filter(|ran| ran.exit_code == 0)
                .and_then(|ran| parse_uptime_loadavg(&ran.stdout))
        });
    HostStats {
        load,
        memory_bytes: mem_bytes,
        cpu_percent: None,
    }
}

fn collect_windows_stats(host: &impl HostApi) -> HostStats {
    let out = executil::run(
        host,
        "powershell",
        [
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            WINDOWS_STATS_SCRIPT,
        ],
    )
    .ok();
    let Some(ran) = out.filter(|ran| ran.exit_code == 0) else {
        return HostStats::default();
    };
    let (memory_bytes, cpu_percent) = parse_windows_host_stats(&ran.stdout);
    HostStats {
        load: None,
        memory_bytes,
        cpu_percent,
    }
}

fn read_linux_file(host: &impl HostApi, path: &str) -> Option<String> {
    if let Ok(bytes) = host.fs_read_bytes(path)
        && let Ok(text) = String::from_utf8(bytes)
    {
        return Some(text);
    }
    executil::run(host, "cat", [path])
        .ok()
        .filter(|ran| ran.exit_code == 0)
        .map(|ran| ran.stdout)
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
