use crate::clients::{Socket, best_client, parse_clients, parse_pid_args, socket_from_args};

const CLIENTS: &str = "\
10135\t/dev/ttys000\tattached,UTF-8\t1798784662\t/workspace/me/draki-spark\t10290\t/dev/ttys004\tzsh
20135\t/dev/ttys001\tattached,focused,UTF-8\t1798784000\t/workspace/me/notes\t20290\t/dev/ttys005\tnvim
30135\t/dev/ttys002\tattached,UTF-8\t1798789999\t/workspace/me/other\t30290\t/dev/ttys006\tzsh
garbage
";

#[test]
fn parses_every_client_field() {
    let clients = parse_clients(CLIENTS);
    assert_eq!(clients.len(), 3);
    let first = &clients[0];
    assert_eq!(first.pid, 10135);
    assert_eq!(first.tty, "/dev/ttys000");
    assert_eq!(first.activity, 1_798_784_662);
    assert_eq!(first.pane_path, "/workspace/me/draki-spark");
    assert_eq!(first.pane_pid, Some(10290));
    assert_eq!(first.pane_tty, "/dev/ttys004");
    assert_eq!(first.pane_command, "zsh");
    assert!(!first.focused());
    assert!(clients[1].focused());
}

#[test]
fn keeps_paths_with_spaces_and_tolerates_short_rows() {
    let clients = parse_clients("7\t/dev/tty1\t\t\t/workspace/me/My Project\n8\tx\ty\n");
    assert_eq!(clients.len(), 1);
    assert_eq!(clients[0].pane_path, "/workspace/me/My Project");
    assert_eq!(clients[0].activity, 0);
    assert_eq!(clients[0].pane_pid, None);
}

#[test]
fn focused_client_beats_more_recent_activity() {
    let clients = parse_clients(CLIENTS);
    let best = best_client(&clients, &[10135, 20135, 30135]).unwrap();
    assert_eq!(best.pid, 20135, "focused wins");
    let best = best_client(&clients, &[10135, 30135]).unwrap();
    assert_eq!(best.pid, 30135, "then most recent activity");
}

#[test]
fn only_clients_owned_by_the_terminal_are_considered() {
    let clients = parse_clients(CLIENTS);
    assert_eq!(best_client(&clients, &[10135]).unwrap().pid, 10135);
    assert!(best_client(&clients, &[4242]).is_none());
    assert!(best_client(&[], &[10135]).is_none());
}

#[test]
fn extracts_custom_sockets_getopt_style() {
    assert_eq!(
        socket_from_args("tmux -L work attach -t main"),
        Some(Socket::Name("work".into()))
    );
    assert_eq!(
        socket_from_args("/opt/homebrew/bin/tmux -Lwork"),
        Some(Socket::Name("work".into()))
    );
    assert_eq!(
        socket_from_args("tmux -u -S /tmp/pair.sock new -s pair"),
        Some(Socket::Path("/tmp/pair.sock".into()))
    );
    assert_eq!(
        socket_from_args("tmux -2uS/tmp/x.sock"),
        Some(Socket::Path("/tmp/x.sock".into()))
    );
    assert_eq!(
        socket_from_args("tmux -f ~/.tmux.alt.conf -L alt"),
        Some(Socket::Name("alt".into()))
    );
    assert_eq!(socket_from_args("tmux"), None);
    assert_eq!(socket_from_args("tmux attach -L notasocket"), None);
    assert_eq!(socket_from_args("tmux -f -L"), None, "-L consumed by -f");
    assert_eq!(socket_from_args(""), None);
}

#[test]
fn socket_args_render_flags() {
    assert_eq!(Socket::Name("w".into()).args(), ["-L", "w"]);
    assert_eq!(Socket::Path("/s".into()).args(), ["-S", "/s"]);
}

#[test]
fn parses_pid_args_rows() {
    let rows = parse_pid_args("  101 tmux -L work\n102 tmux\nnope\n");
    assert_eq!(
        rows,
        vec![(101, "tmux -L work".to_owned()), (102, "tmux".to_owned())]
    );
}
