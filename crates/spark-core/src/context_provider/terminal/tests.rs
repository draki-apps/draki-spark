use std::fs;
use std::path::{Path, PathBuf};

use super::super::ContextProviderRegistry;
use super::super::support::{TempTree, app_ref};
use super::linux_proc::{
    parse_proc_children_file, parse_proc_stat_foreground, proc_comm_name,
    resolve_procfs_terminal_cwd_at,
};
use super::windows_cwd::{
    WinProcRow, choose_windows_terminal_target, decode_peb_cwd_utf16,
    parse_windows_terminal_title_cwd,
};
use super::{
    Descendant, accept_directory, choose_descendant, is_interactive_shell, parse_lsof_cwd,
    parse_pgrep_children, parse_ps_tty,
};

#[test]
fn parses_lsof_fn_cwd_record() {
    let path = parse_lsof_cwd("p123\nfcwd\nn/var/tmp/demo/bar\n").expect("cwd");
    assert_eq!(path, PathBuf::from("/var/tmp/demo/bar"));
    assert!(parse_lsof_cwd("p123\nftxt\nn/usr/bin/zsh\n").is_none());
    assert!(parse_lsof_cwd("p9\nn/var/tmp/demo/bar\nfcwd\n").is_none());
    assert!(parse_lsof_cwd("").is_none());
}

#[test]
fn prefers_foreground_and_deep_shells_across_unix_and_windows() {
    let descendants = vec![
        Descendant {
            pid: 10,
            depth: 1,
            name: "zsh".to_string(),
            foreground: false,
        },
        Descendant {
            pid: 50,
            depth: 3,
            name: "node".to_string(),
            foreground: true,
        },
        Descendant {
            pid: 12,
            depth: 2,
            name: "-fish".to_string(),
            foreground: false,
        },
    ];
    let chosen = choose_descendant(&descendants).unwrap();
    assert_eq!(chosen.pid, 12);

    let fg_wins = vec![
        Descendant {
            pid: 90,
            depth: 2,
            name: "zsh".to_string(),
            foreground: false,
        },
        Descendant {
            pid: 40,
            depth: 1,
            name: "bash".to_string(),
            foreground: true,
        },
    ];
    assert_eq!(choose_descendant(&fg_wins).unwrap().pid, 40);

    let plain = vec![
        Descendant {
            pid: 4,
            depth: 3,
            name: "ruby".to_string(),
            foreground: false,
        },
        Descendant {
            pid: 9,
            depth: 2,
            name: "node".to_string(),
            foreground: false,
        },
    ];
    assert_eq!(choose_descendant(&plain).unwrap().pid, 4);
    assert!(is_interactive_shell("/bin/bash"));
    assert!(is_interactive_shell("nu"));
    assert!(is_interactive_shell(
        r"C:\Program Files\PowerShell\7\pwsh.exe"
    ));
    assert!(is_interactive_shell("powershell.exe"));
    assert!(is_interactive_shell("cmd.exe"));
    assert!(!is_interactive_shell("ssh"));

    let tty = parse_ps_tty("  10 S    node\n  22 S+   zsh\n  21 S+   less\n").unwrap();
    assert_eq!(tty, (22, "zsh".to_string()));
    assert_eq!(
        parse_pgrep_children("15 zsh\n16 /bin/bash\n"),
        vec![(15, "zsh".to_string()), (16, "/bin/bash".to_string())]
    );
}

fn write_mock_proc_node(
    proc_root: &Path,
    pid: i32,
    comm: &str,
    children: &[i32],
    stat_fg: (i32, i32),
) {
    let task_dir = proc_root
        .join(pid.to_string())
        .join("task")
        .join(pid.to_string());
    fs::create_dir_all(&task_dir).unwrap();
    fs::write(
        proc_root.join(pid.to_string()).join("comm"),
        format!("{comm}\n"),
    )
    .unwrap();
    let joined: Vec<String> = children.iter().map(i32::to_string).collect();
    fs::write(task_dir.join("children"), joined.join(" ")).unwrap();
    let (pgrp, tpgid) = stat_fg;
    let stat = format!("{pid} ({comm}) S 1 {pgrp} 1 34816 {tpgid} 0\n");
    fs::write(proc_root.join(pid.to_string()).join("stat"), stat).unwrap();
}

#[test]
fn linux_gnome_terminals_match_and_walk_procfs_children_to_cwd() {
    let registry = ContextProviderRegistry::with_defaults();
    for bundle in [
        "org.gnome.Terminal",
        "org.gnome.Console",
        "app.devsuite.Ptyxis",
        "org.gnome.Ptyxis",
        "org.kde.konsole",
        "org.wezfurlong.wezterm",
        "io.alacritty.Alacritty",
        "net.kovidgoyal.kitty",
    ] {
        assert_eq!(
            registry.matching_provider_id(&app_ref(Some(bundle), None)),
            Some("terminal"),
            "{bundle}"
        );
    }
    for name in [
        "GNOME Terminal",
        "gnome-terminal",
        "Console",
        "kgx",
        "Ptyxis",
        "ptyxis",
        "kitty",
        "wezterm",
        "alacritty",
    ] {
        assert_eq!(
            registry.matching_provider_id(&app_ref(None, Some(name))),
            Some("terminal"),
            "{name}"
        );
    }
    assert_eq!(
        parse_proc_children_file("  15 16\n42\n0\n"),
        vec![15, 16, 42]
    );
    assert_eq!(proc_comm_name(" zsh\n").as_deref(), Some("zsh"));
    assert!(parse_proc_stat_foreground(
        "402 (zsh) S 300 402 402 34816 402 4194304"
    ));
    assert!(!parse_proc_stat_foreground(
        "401 (zsh) S 300 401 401 34816 999 4194304"
    ));

    let temp = TempTree::new("procfs");
    let proc_root = temp.path().join("proc");
    let tab_idle = temp.path().join("idle-dir");
    let tab_active = temp.path().join("active-spark");
    fs::create_dir_all(&tab_idle).unwrap();
    fs::create_dir_all(&tab_active).unwrap();

    // Model ptyxis (100) -> ptyxis-agent (200) -> idle zsh (301) + foreground zsh (302).
    write_mock_proc_node(&proc_root, 100, "ptyxis", &[200], (100, -1));
    write_mock_proc_node(&proc_root, 200, "ptyxis-agent", &[301, 302], (200, -1));
    write_mock_proc_node(&proc_root, 301, "zsh", &[], (301, 888));
    write_mock_proc_node(&proc_root, 302, "zsh", &[405], (302, 302));
    write_mock_proc_node(&proc_root, 405, "cargo", &[], (405, 405));
    fs::write(
        proc_root.join("301").join("cwd"),
        tab_idle.to_string_lossy().as_bytes(),
    )
    .unwrap();
    fs::write(
        proc_root.join("302").join("cwd"),
        tab_active.to_string_lossy().as_bytes(),
    )
    .unwrap();

    let resolved = resolve_procfs_terminal_cwd_at(&proc_root, 100).expect("ptyxis cwd");
    assert_eq!(resolved, tab_active);
}

#[test]
fn windows_terminal_tree_and_title_cwd_helpers_resolve_active_shell() {
    let rows = vec![
        WinProcRow {
            pid: 1000,
            parent_pid: 400,
            exe_name: "WindowsTerminal.exe".to_owned(),
        },
        WinProcRow {
            pid: 1100,
            parent_pid: 1000,
            exe_name: "OpenConsole.exe".to_owned(),
        },
        WinProcRow {
            pid: 1200,
            parent_pid: 1000,
            exe_name: "pwsh.exe".to_owned(),
        },
        WinProcRow {
            pid: 1300,
            parent_pid: 1200,
            exe_name: "rg.exe".to_owned(),
        },
    ];
    assert_eq!(choose_windows_terminal_target(&rows, 1000), Some(1200));
    assert_eq!(
        parse_windows_terminal_title_cwd(r"PS C:\Work\Spark> "),
        Some(PathBuf::from(r"C:\Work\Spark"))
    );
    assert_eq!(
        parse_windows_terminal_title_cwd(r"Administrator: Windows PowerShell - D:\Repos\App\"),
        Some(PathBuf::from(r"D:\Repos\App"))
    );
    assert!(parse_windows_terminal_title_cwd("Windows PowerShell").is_none());
}

#[test]
fn peb_cwd_utf16_decoder_truncates_at_interior_nul_and_preserves_drive_root() {
    let mut raced: Vec<u16> = r"C:\Work\Spark\".encode_utf16().collect();
    raced.push(0);
    raced.extend(r"Stale\Subdir\".encode_utf16());
    assert_eq!(
        decode_peb_cwd_utf16(&raced),
        Some(PathBuf::from(r"C:\Work\Spark"))
    );

    let mut root_raced: Vec<u16> = r"C:\".encode_utf16().collect();
    root_raced.push(0);
    root_raced.extend(r"OldDir".encode_utf16());
    assert_eq!(
        decode_peb_cwd_utf16(&root_raced),
        Some(PathBuf::from(r"C:\"))
    );

    let clean: Vec<u16> = r"D:\Repos\App\".encode_utf16().collect();
    assert_eq!(
        decode_peb_cwd_utf16(&clean),
        Some(PathBuf::from(r"D:\Repos\App"))
    );

    let mut leading_nul = vec![0u16];
    leading_nul.extend(r"C:\Work".encode_utf16());
    assert_eq!(decode_peb_cwd_utf16(&leading_nul), None);
    assert_eq!(decode_peb_cwd_utf16(&[]), None);
}

#[test]
fn root_cwd_is_kept_only_for_a_real_shell() {
    assert!(accept_directory(PathBuf::from("/"), true).is_some());
    assert!(accept_directory(PathBuf::from("/"), false).is_none());
    assert!(accept_directory(PathBuf::from(""), true).is_none());
    let missing = PathBuf::from("/this/spark/context/directory/does/not/exist");
    assert!(accept_directory(missing, true).is_none());
}
