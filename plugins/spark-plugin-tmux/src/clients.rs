//! `tmux list-clients` parsing, custom socket discovery, and focused-client ranking.

/// One row per attached client, describing that client's current pane.
pub(crate) const CLIENT_FORMAT: &str = "#{client_pid}\t#{client_tty}\t#{client_flags}\t#{client_activity}\t#{pane_current_path}\t#{pane_pid}\t#{pane_tty}\t#{pane_current_command}";

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TmuxClient {
    pub pid: u32,
    pub tty: String,
    pub flags: String,
    pub activity: u64,
    pub pane_path: String,
    pub pane_pid: Option<u32>,
    pub pane_tty: String,
    pub pane_command: String,
}

impl TmuxClient {
    /// tmux sets `focused` when `focus-events` is on and the terminal reports focus.
    pub fn focused(&self) -> bool {
        self.flags.split(',').any(|flag| flag.trim() == "focused")
    }
}

pub(crate) fn parse_clients(text: &str) -> Vec<TmuxClient> {
    text.lines().filter_map(parse_client).collect()
}

fn parse_client(line: &str) -> Option<TmuxClient> {
    let line = line.trim_end_matches(['\r', '\n']);
    let fields: Vec<&str> = line.split('\t').collect();
    if fields.len() < 5 {
        return None;
    }
    let field = |index: usize| fields.get(index).copied().unwrap_or("").trim().to_owned();
    Some(TmuxClient {
        pid: fields[0].trim().parse().ok()?,
        tty: field(1),
        flags: field(2),
        activity: fields[3].trim().parse().unwrap_or(0),
        pane_path: fields[4].to_owned(),
        pane_pid: fields.get(5).and_then(|pid| pid.trim().parse().ok()),
        pane_tty: field(6),
        pane_command: field(7),
    })
}

/// Among clients owned by `pids`, the focused one wins, then the most recent activity.
pub(crate) fn best_client(clients: &[TmuxClient], pids: &[u32]) -> Option<TmuxClient> {
    clients
        .iter()
        .filter(|client| pids.contains(&client.pid))
        .max_by_key(|client| (client.focused(), client.activity))
        .cloned()
}

/// A non-default tmux server selected on the client command line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Socket {
    /// `-L name`
    Name(String),
    /// `-S path`
    Path(String),
}

impl Socket {
    pub fn args(&self) -> [&str; 2] {
        match self {
            Self::Name(name) => ["-L", name.as_str()],
            Self::Path(path) => ["-S", path.as_str()],
        }
    }
}

/// Reads `-L`/`-S` from a tmux argv string (`ps -o args=`), getopt-style, before the command.
pub(crate) fn socket_from_args(args: &str) -> Option<Socket> {
    let mut tokens = args.split_whitespace();
    tokens.next()?;
    let mut socket = None;
    while let Some(token) = tokens.next() {
        if token == "--" || !token.starts_with('-') || token.len() < 2 {
            break;
        }
        let flags = &token[1..];
        for (index, flag) in flags.char_indices() {
            if !matches!(flag, 'c' | 'f' | 'L' | 'S' | 'T') {
                continue;
            }
            let inline = &flags[index + flag.len_utf8()..];
            let value = if inline.is_empty() {
                tokens.next().unwrap_or("").to_owned()
            } else {
                inline.to_owned()
            };
            match flag {
                'L' if !value.is_empty() => socket = Some(Socket::Name(value)),
                'S' if !value.is_empty() => socket = Some(Socket::Path(value)),
                _ => {}
            }
            break;
        }
    }
    socket
}

/// Parses `ps -o pid=,args=` rows into `(pid, args)`.
pub(crate) fn parse_pid_args(text: &str) -> Vec<(u32, String)> {
    text.lines()
        .filter_map(|line| {
            let (pid, args) = line.trim().split_once(char::is_whitespace)?;
            Some((pid.parse().ok()?, args.trim().to_owned()))
        })
        .collect()
}
