//! Filter and sort process rows the same way the builtin manager does.

use spark_plugin_guest::Scorer;

use super::model::{MAX_PROCESS_ROWS, ProcessRow, SortMode, TopQuery};
use super::names::{process_basename, process_display_name};

pub(crate) fn select_rows(rows: &[ProcessRow], query: &TopQuery) -> Vec<ProcessRow> {
    let mut scorer = Scorer::new(&query.filter);
    let mut matched = Vec::new();
    for row in rows {
        let display = process_display_name(&row.command);
        let basename = process_basename(&row.command);
        let pid = row.pid.to_string();
        if scorer
            .score(&[
                display.as_str(),
                basename.as_str(),
                row.command.as_str(),
                row.user.as_str(),
                pid.as_str(),
            ])
            .is_some()
        {
            matched.push(row.clone());
        }
    }
    sort_rows(&mut matched, query.sort);
    matched.truncate(MAX_PROCESS_ROWS);
    matched
}

pub(crate) fn sort_rows(rows: &mut [ProcessRow], mode: SortMode) {
    match mode {
        SortMode::Cpu => rows.sort_by(|left, right| {
            right
                .cpu
                .total_cmp(&left.cpu)
                .then(right.rss_kb.cmp(&left.rss_kb))
                .then(left.pid.cmp(&right.pid))
        }),
        SortMode::Memory => rows.sort_by(|left, right| {
            right
                .rss_kb
                .cmp(&left.rss_kb)
                .then(right.cpu.total_cmp(&left.cpu))
                .then(left.pid.cmp(&right.pid))
        }),
        SortMode::Pid => rows.sort_by_key(|row| row.pid),
    }
}
