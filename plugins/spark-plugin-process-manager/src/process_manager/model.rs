//! Process rows, host stats, and sort modes shared by listing and ranking.

pub(crate) const MAX_PROCESS_ROWS: usize = 40;
pub(crate) const SUMMARY_SCORE: i64 = 2_000_000;
pub(crate) const PROCESS_SCORE_BASE: i64 = 1_000_000;
pub(crate) const DEFAULT_LIMIT: usize = 50;

pub(crate) const GLOBAL_QUERIES: &[&str] = &[
    "top",
    "进程",
    "进程管理",
    "活动监视器",
    "任务管理器",
    "cpu占用",
    "内存占用",
    "activity monitor",
    "process manager",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SortMode {
    Cpu,
    Memory,
    Pid,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TopQuery {
    pub sort: SortMode,
    pub filter: String,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ProcessRow {
    pub pid: u32,
    pub ppid: u32,
    pub user: String,
    pub cpu: f64,
    pub pmem: f64,
    pub rss_kb: u64,
    pub etime: String,
    pub state: String,
    pub command: String,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct VmStat {
    pub page_size: u64,
    pub pages_free: u64,
    pub pages_active: u64,
    pub pages_inactive: u64,
    pub pages_speculative: u64,
    pub pages_wired: u64,
    pub pages_compressor: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct SummaryInput {
    pub cpu_percent: f64,
    pub load: Option<[f64; 3]>,
    pub memory_bytes: Option<u64>,
    pub sort: SortMode,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct HostStats {
    pub load: Option<[f64; 3]>,
    pub memory_bytes: Option<u64>,
    pub cpu_percent: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum HostOs {
    Macos,
    Linux,
    Windows,
}

pub(crate) fn host_os_from(name: &str) -> HostOs {
    match name.trim().to_ascii_lowercase().as_str() {
        "macos" | "darwin" | "mac" => HostOs::Macos,
        "windows" | "win32" | "win" => HostOs::Windows,
        _ => HostOs::Linux,
    }
}

pub(crate) fn effective_limit(limit: u32) -> usize {
    if limit == 0 {
        DEFAULT_LIMIT
    } else {
        usize::try_from(limit).unwrap_or(DEFAULT_LIMIT)
    }
}
