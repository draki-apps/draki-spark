//! Loads the real bundled `spark-plugin-tmux` component and drives `resolve_context` end to end.
//!
//! The live test starts a private tmux server (`-L spark-ctx-<pid>`), attaches a real client
//! under this test process through `script` (so the client is a descendant of the "terminal"
//! pid), and checks that the resolved directory follows the active pane. It skips when the
//! release wasm, `tmux`, or `script` is unavailable.

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use spark_core::{AsyncClose, FrontmostAppRef};
use spark_plugin_host::WasmPluginHost;
use tokio_util::sync::CancellationToken;

const BUDGET: Duration = Duration::from_millis(1_500);

fn plugins_root() -> PathBuf {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    manifest_dir
        .canonicalize()
        .unwrap_or(manifest_dir)
        .join("../../plugins")
}

fn tmux_wasm() -> PathBuf {
    plugins_root().join("target/wasm32-wasip2/release/spark_plugin_tmux.wasm")
}

fn host(root: &Path) -> WasmPluginHost {
    let plugin_dir = root.join("tmux");
    std::fs::create_dir_all(&plugin_dir).unwrap();
    std::fs::copy(
        plugins_root().join("spark-plugin-tmux/spark-plugin.toml"),
        plugin_dir.join("spark-plugin.toml"),
    )
    .unwrap();
    std::fs::copy(tmux_wasm(), plugin_dir.join("spark_plugin_tmux.wasm")).unwrap();
    WasmPluginHost::new(vec![plugin_dir], root.join("cache"), root.join("data")).unwrap()
}

fn terminal(pid: u32) -> FrontmostAppRef {
    FrontmostAppRef {
        pid: Some(pid as i32),
        bundle_id: Some("com.mitchellh.ghostty".to_string()),
        name: Some("Ghostty".to_string()),
    }
}

fn have(program: &str) -> bool {
    Command::new("sh")
        .args(["-c", &format!("command -v {program}")])
        .stdout(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

fn wasm_ready() -> bool {
    if tmux_wasm().is_file() {
        return true;
    }
    eprintln!("skipping: build bundled plugins first (`just build-wasm`)");
    false
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn claims_terminals_only_and_abstains_without_tmux() {
    if !wasm_ready() || cfg!(windows) {
        return;
    }
    let root = tempfile::tempdir().unwrap();
    let host = host(root.path());
    let safari = FrontmostAppRef {
        pid: Some(1),
        bundle_id: Some("com.apple.Safari".to_string()),
        name: Some("Safari".to_string()),
    };
    assert!(!host.claims_context(&safari));
    assert!(host.claims_context(&terminal(1)));
    assert_eq!(host.context_provider_ids(&terminal(1)), vec!["tmux"]);

    // A leaf process has no tmux client below it: the plugin returns Ok(None). (The live test
    // below attaches a client under this test process, so a separate pid keeps them independent.)
    let mut leaf = Command::new("sleep")
        .arg("10")
        .spawn()
        .expect("spawn sleep");
    let started = Instant::now();
    let ctx = host
        .resolve_context(&terminal(leaf.id()), BUDGET, CancellationToken::new())
        .await;
    let _ = leaf.kill();
    let _ = leaf.wait();
    assert!(
        ctx.is_none(),
        "plain processes fall through to built-ins: {ctx:?}"
    );
    assert!(started.elapsed() < BUDGET);
    host.close().await;
}

struct TmuxServer {
    socket: String,
    client: Option<Child>,
}

impl TmuxServer {
    fn tmux(&self, args: &[&str]) -> std::process::Output {
        Command::new("tmux")
            .arg("-L")
            .arg(&self.socket)
            .args(args)
            .output()
            .expect("run tmux")
    }

    fn attach_client(&mut self) {
        let mut command = Command::new("script");
        if cfg!(target_os = "macos") {
            command.args([
                "-q",
                "/dev/null",
                "tmux",
                "-L",
                &self.socket,
                "attach",
                "-t",
                "ctx",
            ]);
        } else {
            let inner = format!("tmux -L {} attach -t ctx", self.socket);
            command.args(["-qfc", &inner, "/dev/null"]);
        }
        let child = command
            // tmux refuses terminals without `clear` (CI and agent shells often export TERM=dumb).
            .env("TERM", "xterm-256color")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("spawn script");
        self.client = Some(child);
    }

    fn wait_for_client(&self) -> bool {
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            let out = self.tmux(&["list-clients", "-F", "#{client_pid}"]);
            if !String::from_utf8_lossy(&out.stdout).trim().is_empty() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        false
    }
}

impl Drop for TmuxServer {
    fn drop(&mut self) {
        let socket_path = self.tmux(&["display-message", "-p", "#{socket_path}"]);
        let socket_path = String::from_utf8_lossy(&socket_path.stdout)
            .trim()
            .to_string();
        let _ = self.tmux(&["kill-server"]);
        if let Some(mut child) = self.client.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        if socket_path.contains(&self.socket) {
            let _ = std::fs::remove_file(socket_path);
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn resolves_the_active_pane_of_a_custom_socket_client() {
    if !wasm_ready() || cfg!(windows) || !have("tmux") || !have("script") {
        eprintln!("skipping live tmux test");
        return;
    }
    let root = tempfile::tempdir().unwrap();
    let first = root.path().join("first pane");
    let second = root.path().join("second");
    std::fs::create_dir_all(&first).unwrap();
    std::fs::create_dir_all(&second).unwrap();
    let first = first.canonicalize().unwrap();
    let second = second.canonicalize().unwrap();

    let mut server = TmuxServer {
        socket: format!("spark-ctx-{}", std::process::id()),
        client: None,
    };
    let created = server.tmux(&[
        "-f",
        "/dev/null",
        "new-session",
        "-d",
        "-s",
        "ctx",
        "-x",
        "80",
        "-y",
        "24",
        "-c",
        first.to_str().unwrap(),
    ]);
    assert!(created.status.success(), "{created:?}");
    let window = server.tmux(&[
        "new-window",
        "-d",
        "-t",
        "ctx",
        "-c",
        second.to_str().unwrap(),
    ]);
    assert!(window.status.success(), "{window:?}");
    server.attach_client();
    assert!(server.wait_for_client(), "tmux client never attached");

    let host = host(root.path());
    let app = terminal(std::process::id());
    let ctx = host
        .resolve_context(&app, BUDGET, CancellationToken::new())
        .await
        .expect("tmux pane context");
    assert_eq!(ctx.provider_id, "tmux");
    assert_eq!(ctx.source_pid, Some(std::process::id() as i32));
    assert_eq!(ctx.active_dir.as_deref(), Some(first.as_path()));

    // Switching the active window moves the resolved directory with it.
    assert!(
        server
            .tmux(&["select-window", "-t", "ctx:1"])
            .status
            .success()
    );
    let started = Instant::now();
    let ctx = host
        .resolve_context(&app, BUDGET, CancellationToken::new())
        .await
        .expect("tmux pane context after switching");
    assert_eq!(ctx.active_dir.as_deref(), Some(second.as_path()));
    eprintln!("warm resolve_context took {:?}", started.elapsed());
    host.close().await;
}

/// Manual probe of a real terminal: `SPARK_LIVE_TERMINAL_PID=<pid> cargo test -p spark-plugin-host
/// --test tmux_context_provider -- --ignored --nocapture`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "needs a running terminal pid in SPARK_LIVE_TERMINAL_PID"]
async fn probes_a_live_terminal_pid() {
    let Some(pid) = std::env::var("SPARK_LIVE_TERMINAL_PID")
        .ok()
        .and_then(|value| value.parse::<u32>().ok())
    else {
        eprintln!("set SPARK_LIVE_TERMINAL_PID");
        return;
    };
    if !wasm_ready() {
        return;
    }
    let root = tempfile::tempdir().unwrap();
    let host = host(root.path());
    for round in 0..3 {
        let started = Instant::now();
        let ctx = host
            .resolve_context(&terminal(pid), BUDGET, CancellationToken::new())
            .await;
        eprintln!("round {round}: {:?} -> {ctx:?}", started.elapsed());
    }
    host.close().await;
}
