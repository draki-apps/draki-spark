use spark_plugin_guest::ActionKind;

use crate::items::items_from_ports;
use crate::model::{PortRow, matches_global_query, split_host_port};
use crate::parse::{parse_lsof_output, parse_netstat_output, parse_ss_output};

fn row(port: u16, pid: u32, proto: &str, process: &str, bind: &str, user: &str) -> PortRow {
    PortRow {
        port,
        pid,
        proto: proto.to_owned(),
        process: process.to_owned(),
        user: user.to_owned(),
        bind: bind.to_owned(),
    }
}

#[test]
fn parses_macos_lsof_and_dedups_dual_stack() {
    let sample = "\
COMMAND     PID USER   FD   TYPE             DEVICE SIZE/OFF NODE NAME
node       1234 dev   20u  IPv4 0x1      0t0  TCP 127.0.0.1:3000 (LISTEN)
node       1234 dev   21u  IPv6 0x2      0t0  TCP *:3000 (LISTEN)
node       1234 dev   23u  IPv6 0x3      0t0  TCP [::]:3000 (LISTEN)
python     2222 dev    5u  IPv4 0x4      0t0  TCP 127.0.0.1:8080 (LISTEN)
postgres    333 dev    7u  IPv6 0x5      0t0  TCP [::1]:5432 (LISTEN)
Brave\\x20   863 dev   44u  IPv4 0x6      0t0  UDP *:5353
Brave\\x20   863 dev   45u  IPv6 0x7      0t0  UDP *:5353
identitys   739 dev    7u  IPv4 0x8      0t0  UDP *:*
ssh         50 dev    3u  IPv4 0x9      0t0  TCP 10.0.0.1:22->10.0.0.2:50000 (ESTABLISHED)
";
    let rows = parse_lsof_output(sample);
    assert_eq!(rows.len(), 4);
    assert_eq!(rows[0], row(3000, 1234, "TCP", "node", "*", "dev"));
    assert_eq!(rows[1], row(5353, 863, "UDP", "Brave", "*", "dev"));
    assert_eq!(rows[2], row(5432, 333, "TCP", "postgres", "[::1]", "dev"));
    assert_eq!(
        rows[3],
        row(8080, 2222, "TCP", "python", "127.0.0.1", "dev")
    );
    assert!(rows.iter().all(|item| item.port != 22));
}

#[test]
fn parses_lsof_multibyte_utf8_commands_and_tcp_username() {
    let sample = "\
\\xe5\\xbe\\xae\\xe4\\xbf\\xa1 4096 tcp 12u IPv4 0x10 0t0 TCP 127.0.0.1:9000 (LISTEN)
";
    let rows = parse_lsof_output(sample);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0], row(9000, 4096, "TCP", "微信", "127.0.0.1", "tcp"));
}

#[test]
fn parses_linux_ss_listeners_including_netid_zone_and_commas_in_process() {
    let sample = "\
LISTEN 0 128 0.0.0.0:22 0.0.0.0:* users:((\"sshd\",pid=800,fd=3))
LISTEN 0 511 127.0.0.1:5173 0.0.0.0:* users:((\"vite\",pid=9123,fd=19))
LISTEN 0 511 [::1]:5173 [::]:* users:((\"vite\",pid=9123,fd=19))
LISTEN 0 4096 127.0.0.53%lo:53 0.0.0.0:* users:((\"systemd-resolve\",pid=612,fd=14))
tcp LISTEN 0 128 [fe80::1]%eth0:8443 [::]:* users:((\"proxy,worker\",pid=7700,fd=8),(pid=7701,fd=9))
udp UNCONN 0 0 0.0.0.0:5353 0.0.0.0:* users:((\"avahi-daemon\",pid=410,fd=12))
";
    let rows = parse_ss_output(sample);
    assert_eq!(rows.len(), 6);
    assert_eq!(rows[0], row(22, 800, "TCP", "sshd", "0.0.0.0", ""));
    assert_eq!(
        rows[1],
        row(53, 612, "TCP", "systemd-resolve", "127.0.0.53%lo", "")
    );
    assert_eq!(rows[2].port, 5173);
    assert_eq!(rows[2].pid, 9123);
    assert_eq!(rows[2].process, "vite");
    assert_eq!(
        rows[3],
        row(5353, 410, "UDP", "avahi-daemon", "0.0.0.0", "")
    );
    assert_eq!(
        rows[4],
        row(8443, 7700, "TCP", "proxy,worker", "[fe80::1%eth0]", "")
    );
    assert_eq!(
        rows[5],
        row(8443, 7701, "TCP", "unknown", "[fe80::1%eth0]", "")
    );
    assert!(split_host_port("0.0.0.0:0").is_none());
    assert!(split_host_port("[::]:0").is_none());
}

#[test]
fn parses_windows_netstat_udp_localized_states_and_utf8_bom_tasklist() {
    let netstat = "\
\u{feff}Active Connections

  Proto  Local Address          Foreign Address        State           PID
  TCP    0.0.0.0:3000           0.0.0.0:0              LISTENING       4412
  TCP    127.0.0.1:3000         0.0.0.0:0              LISTENING       4412
  TCP    10.0.0.8:51234         1.2.3.4:443            ESTABLISHED     4412
  TCP    [::1]:8080             [::]:0                 ABHÖREN         5500
  TCP    127.0.0.1:9090         0.0.0.0:0              IN ASCOLTO      6600
  UDP    0.0.0.0:5353           *:*                                    7700
";
    let tasklist = "\
\u{feff}\"node.exe\",\"4412\",\"Console\",\"1\",\"12,345 K\"
\"Code.exe\",\"5500\",\"Console\",\"1\",\"80,000 K\"
\"prometheus.exe\",\"6600\",\"Services\",\"0\",\"40,000 K\"
\"mdns.exe\",\"7700\",\"Services\",\"0\",\"8,000 K\"
";
    let rows = parse_netstat_output(netstat, tasklist);
    assert_eq!(rows.len(), 4);
    assert_eq!(rows[0], row(3000, 4412, "TCP", "node", "0.0.0.0", ""));
    assert_eq!(rows[1], row(5353, 7700, "UDP", "mdns", "0.0.0.0", ""));
    assert_eq!(rows[2], row(8080, 5500, "TCP", "Code", "[::1]", ""));
    assert_eq!(
        rows[3],
        row(9090, 6600, "TCP", "prometheus", "127.0.0.1", "")
    );
}

#[test]
fn filters_by_port_process_and_pid_and_prefers_exact_port() {
    let rows = vec![
        row(8080, 50, "TCP", "node", "127.0.0.1", "dev"),
        row(3000, 77, "TCP", "python", "*", "dev"),
        row(3001, 1234, "TCP", "vite", "*", "dev"),
        row(13000, 9, "TCP", "other", "*", "dev"),
        row(4000, 12345, "UDP", "node", "*", "dev"),
    ];
    let by_port = items_from_ports(&rows, "port 3000", 20);
    assert_eq!(by_port.len(), 2);
    assert_eq!(by_port[0].title, ":3000 · python");
    assert_eq!(by_port[1].title, ":13000 · other");
    assert!(by_port[0].score > by_port[1].score);

    let by_name = items_from_ports(&rows, "node", 20);
    assert_eq!(by_name.len(), 2);
    assert_eq!(by_name[0].title, ":4000 · node");
    assert_eq!(by_name[1].title, ":8080 · node");

    let by_pid = items_from_ports(&rows, "1234", 20);
    assert_eq!(by_pid.len(), 1);
    assert_eq!(by_pid[0].title, ":3001 · vite");

    let node = &by_port[0];
    assert_eq!(node.subtitle, "PID 77 · * · TCP · dev");
    assert_eq!(node.badge.as_deref(), Some(":3000"));
    let preview = node.preview_text.as_deref().unwrap_or("");
    for needle in [
        "Port",
        "3000",
        "Bind Address",
        "Protocol",
        "TCP",
        "Process",
        "python",
        "PID",
        "77",
        "User",
        "dev",
        "http://127.0.0.1:3000",
    ] {
        assert!(preview.contains(needle), "{preview}");
    }
    assert_eq!(node.primary_action.kind, ActionKind::PluginExecute);
    assert_eq!(node.primary_action.id, "term");
    assert_eq!(node.primary_action.target, "77");
    assert_eq!(node.secondary_actions.len(), 4);
    assert_eq!(node.secondary_actions[0].label, "Force Kill (SIGKILL)");
    assert_eq!(node.secondary_actions[0].kind, ActionKind::PluginExecute);
    assert_eq!(node.secondary_actions[0].id, "kill");
    assert_eq!(node.secondary_actions[0].target, "77");
    assert_eq!(
        node.secondary_actions[1].label,
        "Open http://127.0.0.1:3000"
    );
    assert_eq!(node.secondary_actions[1].kind, ActionKind::OpenUrl);
    assert_eq!(node.secondary_actions[1].target, "http://127.0.0.1:3000");
    assert_eq!(node.secondary_actions[2].label, "Copy Port");
    assert_eq!(node.secondary_actions[2].kind, ActionKind::CopyText);
    assert_eq!(node.secondary_actions[2].target, "3000");
    assert_eq!(node.secondary_actions[3].label, "Copy PID");
    assert_eq!(node.secondary_actions[3].kind, ActionKind::CopyText);
    assert_eq!(node.secondary_actions[3].target, "77");
}

#[test]
fn global_query_matches_port_phrases_only() {
    for query in [
        "端口",
        "端口占用",
        "杀端口",
        "kill port",
        "Kill Port",
        "port 3000",
        "PORT 8080",
        "  port   80  ",
        "端口3000",
    ] {
        assert!(matches_global_query(query), "{query}");
    }
    for query in [
        "",
        "   ",
        "report",
        "portfolio",
        "important",
        "airport",
        "kill",
        "3000",
        "process",
        "open safari",
        "port 3000 extra",
        "support",
    ] {
        assert!(!matches_global_query(query), "{query}");
    }
}
