"""Reusable OO domain fixture presets for Spark recorded E2E BDD scenarios."""

from __future__ import annotations

import json
from pathlib import Path

from spark_bdd.fixture_builder import FixtureWorkspace

_KUBECONFIG = """apiVersion: v1
kind: Config
current-context: prod-cluster
contexts:
  - name: prod-cluster
    context:
      cluster: prod
      namespace: prod
"""

_DOCKER_PS_STDOUT = (
    "a1b2c3d4e5f6\tapi-gateway\tnginx:1.27\trunning\tUp 2 hours\t0.0.0.0:8080->80/tcp\n"
    "f6e5d4c3b2a1\tpostgres-db\tpostgres:16\texited\tExited (0) 1 hour ago\t\n"
)

_K8S_PODS_PAYLOAD = {
    "items": [
        {
            "metadata": {"name": "checkout-api-7f9b", "namespace": "prod"},
            "status": {
                "phase": "Running",
                "podIP": "10.0.1.42",
                "containerStatuses": [{"ready": True, "restartCount": 0}],
            },
            "spec": {"containers": [{"ports": [{"containerPort": 8080}]}]},
        },
        {
            "metadata": {"name": "worker-jobs-3a1c", "namespace": "prod"},
            "status": {
                "phase": "Running",
                "podIP": "10.0.1.43",
                "containerStatuses": [{"ready": True, "restartCount": 1}],
            },
            "spec": {"containers": [{"ports": [{"containerPort": 9090}]}]},
        },
    ]
}

_PS_STDOUT = (
    "4101 1 dev 78.5 2.1 120000 01:12:00 R /usr/bin/worker-cpu-hot --threads 4\n"
    "4102 1 dev 3.2 44.0 2097152 02:30:00 S /usr/bin/cache-mem-heavy --size 2g\n"
)

_TASKLIST_STDOUT = (
    '"worker-cpu-hot.exe","4101","Console","1","120,000 K"\n'
    '"cache-mem-heavy.exe","4102","Console","1","2,097,152 K"\n'
    '"node-dev.exe","5101","Console","1","64,000 K"\n'
    '"api-server.exe","5102","Console","1","96,000 K"\n'
)

_VM_STAT_STDOUT = (
    "Mach Virtual Memory Statistics: (page size of 16384 bytes)\n"
    "Pages free: 100000.\n"
    "Pages active: 200000.\n"
    "Pages wired down: 50000.\n"
)

_LSOF_STDOUT = (
    "node-dev 5101 dev 21u IPv4 0x1 0t0 TCP 127.0.0.1:3000 (LISTEN)\n"
    "api-server 5102 dev 22u IPv4 0x2 0t0 TCP *:8080 (LISTEN)\n"
)

_SS_STDOUT = (
    'LISTEN 0 128 127.0.0.1:3000 0.0.0.0:* users:(("node-dev",pid=5101,fd=21))\n'
    'LISTEN 0 128 0.0.0.0:8080 0.0.0.0:* users:(("api-server",pid=5102,fd=22))\n'
)

_NETSTAT_STDOUT = (
    "  TCP    127.0.0.1:3000         0.0.0.0:0              LISTENING       5101\n"
    "  TCP    0.0.0.0:8080           0.0.0.0:0              LISTENING       5102\n"
)


class FixturePresets:
    """Domain fixture builders bound to one scenario's isolated `FixtureWorkspace`."""

    def __init__(self, workspace: FixtureWorkspace) -> None:
        self.workspace = workspace

    def mark_onboarding_done(self) -> FixtureWorkspace:
        self.workspace.isolate_host_discovery()
        return self.workspace.with_preferences({"onboarding_completed": True, "language": "en"})

    def seed_core_apps_and_workspace(self) -> None:
        self.mark_onboarding_done()
        self.workspace.with_apps(
            [
                {
                    "name": "Terminal",
                    "path": "/Applications/Terminal.app",
                    "bundle_id": "com.apple.Terminal",
                    "keywords": ["shell", "cli"],
                },
                {
                    "name": "Notes",
                    "path": "/Applications/Notes.app",
                    "bundle_id": "com.apple.Notes",
                    "keywords": ["memo"],
                },
            ]
        )
        self.workspace.write_home_file("terminal-notes.md", "# Terminal Setup\nNotes about shells.\n")

    def seed_browse_workspace(self) -> Path:
        self.mark_onboarding_done()
        self.workspace.write_file("docs/guide.md", "# Spark Guide\nBrowse and preview.\n")
        self.workspace.write_file("alpha.rs", 'pub fn greet() -> &\'static str {\n    "hello spark"\n}\n')
        self.workspace.write_file("notes.txt", "Plain workspace notes.\n")
        return self.workspace.work_dir

    def seed_live_grep_workspace(self) -> Path:
        self.mark_onboarding_done()
        self.workspace.write_file(
            "src/lib.rs",
            (
                'pub const UPPER_TOKEN: &str = "AlphaNeedle";\n'
                'pub const LOWER_TOKEN: &str = "alphaneedle";\n'
                "pub fn helper() -> usize { 42 }\n"
            ),
        )
        self.workspace.with_active_context(
            frontmost_pid=3001,
            frontmost_app="Terminal",
            frontmost_bundle_id="com.apple.Terminal",
            active_dir=self.workspace.work_dir,
        )
        return self.workspace.work_dir

    def seed_clipboard_entries(self, entries: list[str]) -> None:
        self.mark_onboarding_done()
        self.workspace.with_clipboard_seed(entries)

    def seed_vim_browse_workspace(self) -> Path:
        self.workspace.isolate_host_discovery()
        self.workspace.with_preferences({"onboarding_completed": True, "language": "en", "vim_mode": True})
        self.workspace.write_file("sub_alpha/nested.txt", "Nested file inside sub_alpha.\n")
        self.workspace.write_file("beta.rs", "fn beta() -> i32 { 7 }\n")
        return self.workspace.work_dir

    def seed_marks_workspace(self, slot: str = "a") -> tuple[Path, Path]:
        letter = slot.strip().lower()
        if len(letter) != 1 or not ("a" <= letter <= "z"):
            raise ValueError(f"Mark slot must be a single ASCII letter a-z, got {slot!r}")
        self.workspace.isolate_host_discovery()
        self.workspace.with_preferences({"onboarding_completed": True, "language": "en", "vim_mode": True})
        alpha_dir = self.workspace.root / "alpha_dir"
        alpha_dir.mkdir(parents=True, exist_ok=True)
        (alpha_dir / "alpha_marker.txt").write_text("Alpha mark destination\n", encoding="utf-8")
        work_sub = self.workspace.work_dir / "work_sub"
        work_sub.mkdir(parents=True, exist_ok=True)
        (work_sub / "sub_marker.txt").write_text("Work sub destination\n", encoding="utf-8")
        self.workspace.with_marks_seed(
            [
                {
                    "slot": letter,
                    "label": "AlphaDir",
                    "kind": "dir",
                    "target": str(alpha_dir),
                    "icon_key": "folder",
                }
            ]
        )
        return alpha_dir, work_sub

    def seed_devops_exec_stubs(self) -> None:
        self.mark_onboarding_done()
        self.workspace.with_host_os("linux")
        self.workspace.write_home_file(".kube/config", _KUBECONFIG)
        self.workspace.with_exec_stub("docker", args_exact=["version"], stdout="27.0.0\n")
        self.workspace.with_exec_stub("docker", args_contains=["ps", "-a"], stdout=_DOCKER_PS_STDOUT)
        self.workspace.with_exec_stub(
            "kubectl",
            args_contains=["get", "pods", "-o", "json"],
            stdout=json.dumps(_K8S_PODS_PAYLOAD),
        )
        self.workspace.with_exec_stub("ps", args_contains=["-axo"], stdout=_PS_STDOUT)
        self.workspace.with_exec_stub("tasklist", args_contains=["/FO", "CSV"], stdout=_TASKLIST_STDOUT)
        self.workspace.with_exec_stub("sysctl", args_exact=["-n", "hw.memsize"], stdout="17179869184\n")
        self.workspace.with_exec_stub("sysctl", args_exact=["-n", "vm.loadavg"], stdout="{ 1.50 1.25 1.10 }\n")
        self.workspace.with_exec_stub("vm_stat", stdout=_VM_STAT_STDOUT)
        self.workspace.with_exec_stub("lsof", args_contains=["-nP"], stdout=_LSOF_STDOUT)
        self.workspace.with_exec_stub("ss", args_contains=["-tlnpH"], stdout=_SS_STDOUT)
        self.workspace.with_exec_stub("netstat", args_contains=["-ano"], stdout=_NETSTAT_STDOUT)

    def seed_browser_snippets_quicklinks(self) -> None:
        self.mark_onboarding_done()
        active_tab = {
            "browser": "Chrome",
            "window_id": 1,
            "tab_index": 1,
            "title": "Draki Docs",
            "url": "https://draki.dev/guide?utm_source=bdd",
            "active": True,
            "html": (
                "<html><head><title>Draki Docs</title></head>"
                "<body><h1>Draki Guide</h1><p>Fast GPUI launcher.</p></body></html>"
            ),
        }
        other_tab = {
            "browser": "Chrome",
            "window_id": 1,
            "tab_index": 2,
            "title": "Rust Book",
            "url": "https://doc.rust-lang.org/book/",
            "active": False,
        }
        self.workspace.with_browser_tabs([active_tab, other_tab])
        self.workspace.with_active_context(
            frontmost_pid=4010,
            frontmost_app="Google Chrome",
            frontmost_bundle_id="com.google.Chrome",
            active_browser_tab=active_tab,
        )
        self.workspace.with_snippets(
            [
                {
                    "id": "welcome-note",
                    "name": "Welcome Greeting",
                    "keywords": ["greet", "welcome"],
                    "body": "Hello ${1:Name}, welcome to Spark!",
                }
            ]
        )
        self.workspace.with_quicklinks(
            [
                {
                    "id": "rust-docs",
                    "name": "Rust Docs",
                    "keyword": "doc",
                    "url_template": "https://docs.rs/{query}",
                }
            ]
        )

    def seed_os_system_and_ax_macos(self) -> None:
        self.mark_onboarding_done()
        self.workspace.with_host_os("macos")
        self.workspace.with_plugin_overrides(
            {
                "os-system": True,
                "window-switcher": True,
                "window-manager": True,
                "menu-bar": True,
            }
        )
        self.workspace.with_os_permissions({"accessibility": "granted"})
        self.workspace.with_active_context(
            frontmost_pid=4242,
            frontmost_app="Code",
            frontmost_bundle_id="com.microsoft.VSCode",
        )
        self.workspace.with_exec_stub(
            "defaults",
            args_exact=["read", "-g", "AppleInterfaceStyle"],
            exit_code=1,
            stdout="",
            stateful_key="apple-interface-style",
        )
        self.workspace.with_exec_stub(
            "defaults",
            args_exact=["read", "-g", "AppleInterfaceStyle"],
            exit_code=0,
            stdout="Dark\n",
            stateful_key="apple-interface-style",
        )
        self.workspace.with_exec_stub(
            "defaults",
            args_exact=["read", "-g", "AppleInterfaceStyleSwitchesAutomatically"],
            exit_code=0,
            stdout="0\n",
        )
        self.workspace.with_exec_stub("defaults", args_contains=["write", "-g"], exit_code=0, stdout="")
        self.workspace.with_exec_stub("osascript", args_contains=["-e"], exit_code=0, stdout="")
        self.workspace.with_ax_windows(
            [
                {
                    "window_id": 101,
                    "pid": 4242,
                    "app_name": "Code",
                    "bundle_id": "com.microsoft.VSCode",
                    "title": "draki-spark — Code",
                    "focused": True,
                },
                {
                    "window_id": 102,
                    "pid": 4243,
                    "app_name": "Terminal",
                    "bundle_id": "com.apple.Terminal",
                    "title": "Terminal — zsh",
                    "focused": False,
                },
            ]
        )
        self.workspace.with_ax_menus(
            [
                {"path": ["File", "Save All"], "shortcut": "Alt+Cmd+S", "enabled": True},
                {"path": ["View", "Command Palette"], "shortcut": "Shift+Cmd+P", "enabled": True},
            ]
        )

    def seed_missing_accessibility_macos(self) -> None:
        self.mark_onboarding_done()
        self.workspace.with_host_os("macos")
        self.workspace.with_plugin_overrides({"window-manager": True})
        self.workspace.with_os_permissions({"accessibility": "missing"})

    def seed_settings_management_data(self) -> None:
        self.mark_onboarding_done()
        self.workspace.with_host_os("macos")
        self.workspace.with_os_permissions({"accessibility": "granted", "screen_recording": "missing"})
        alpha_dir = self.workspace.root / "mark_alpha"
        beta_dir = self.workspace.root / "mark_beta"
        alpha_dir.mkdir(parents=True, exist_ok=True)
        beta_dir.mkdir(parents=True, exist_ok=True)
        self.workspace.with_marks_seed(
            [
                {"slot": "a", "label": "AlphaBox", "kind": "dir", "target": str(alpha_dir), "icon_key": "folder"},
                {"slot": "b", "label": "BetaBox", "kind": "dir", "target": str(beta_dir), "icon_key": "folder"},
            ]
        )
        self.workspace.with_snippets(
            [{"id": "standup", "name": "Daily Standup", "keywords": ["daily"], "body": "Yesterday / Today"}]
        )
        self.workspace.with_quicklinks(
            [
                {
                    "id": "crates",
                    "name": "Crates IO",
                    "keyword": "cr",
                    "url_template": "https://crates.io/search?q={query}",
                }
            ]
        )

    def seed_directory_ring_workspace(self) -> Path:
        self.mark_onboarding_done()
        self.workspace.write_file(
            "Cargo.toml",
            '[package]\nname = "ring-demo"\nversion = "0.1.0"\nedition = "2024"\n',
        )
        self.workspace.write_file(
            "src/lib.rs",
            'pub const RING_NEEDLE: &str = "StackedRingToken";\n',
        )
        self.workspace.with_active_context(
            frontmost_pid=3010,
            frontmost_app="Terminal",
            frontmost_bundle_id="com.apple.Terminal",
            active_dir=self.workspace.work_dir,
        )
        return self.workspace.work_dir

    def seed_non_vim_clipboard_and_workspace(self) -> Path:
        self.workspace.isolate_host_discovery()
        self.workspace.with_preferences(
            {
                "onboarding_completed": True,
                "language": "en",
                "vim_mode": False,
            }
        )
        self.workspace.write_file(
            "notes.md",
            "# Split Preview Notes\nTiered escape verification.\n",
        )
        self.workspace.with_clipboard_seed(['fn deploy_gate() {\n    println!("tiered-escape-ok");\n}'])
        return self.workspace.work_dir

    def seed_rich_non_file_previews(self) -> None:
        self.mark_onboarding_done()
        self.workspace.with_clipboard_seed(['fn deploy_check() {\n    println!("v0.4 rich preview");\n}'])
        self.workspace.with_snippets(
            [
                {
                    "id": "release-gate",
                    "name": "Release Checklist",
                    "keywords": ["release", "v04"],
                    "body": "Release ${1:version}\nVerify cross-OS BDD\nShip artifact",
                }
            ]
        )
