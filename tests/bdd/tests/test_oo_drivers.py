"""Unit tests for DevToolsClient, DevToolsBackend, FixtureWorkspace, and MockHttpServer."""

from __future__ import annotations

import json
import os
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import requests

from _fake_devtools import TINY_PNG, FakeDevToolsHarness
from spark_bdd.devtools_client import DevToolsClient, DevToolsError, DevToolsWindowNotFoundError
from spark_bdd.fixture_builder import FixtureWorkspace
from spark_bdd.mock_http import MockHttpServer
from spark_bdd.platform_backend import DevToolsBackend, create_platform_backend, normalize_modifiers


class DevToolsClientTests(unittest.TestCase):
    def test_windows_nodes_screenshot_commands_and_jsonrpc_errors(self) -> None:
        with FakeDevToolsHarness() as fake, tempfile.TemporaryDirectory() as tmp:
            with DevToolsClient(fake.endpoint) as client:
                windows = client.windows()
                self.assertEqual([w.label for w in windows], ["main", "settings"])
                self.assertTrue(windows[0].focused)
                self.assertEqual(windows[1].route, "/settings")

                nodes_resp = client.nodes()
                self.assertEqual(nodes_resp.frame_seq, 7)
                shell = next(n for n in nodes_resp.nodes if n.test_id == "spark-shell")
                self.assertEqual(shell.window_label, "main")
                # Legacy `page:Settings#` without explicit `window_label` maps to `"settings"`.
                overlay = next(n for n in nodes_resp.nodes if n.test_id == "spark-settings-overlay")
                self.assertEqual(overlay.window_label, "settings")

                png_path = client.screenshot(Path(tmp) / "shot.png", window="settings")
                self.assertEqual(png_path.read_bytes(), TINY_PNG)
                shot_calls = [c for c in fake.rpc_calls if c["method"] == "StateApi.screenshot"]
                self.assertEqual(shot_calls[-1]["params"], {"inline_base64": True, "window_label": "settings"})

                # JSON-RPC error codes raise typed DevToolsError subclasses.
                with self.assertRaises(DevToolsWindowNotFoundError) as ctx_404:
                    client.screenshot(Path(tmp) / "missing.png", window="missing")
                self.assertEqual(ctx_404.exception.code, -32001)
                with self.assertRaises(DevToolsError) as ctx_400:
                    client.command({"type": "bad_command"})
                self.assertEqual(ctx_400.exception.code, -32601)
                with self.assertRaises(DevToolsError) as ctx_500:
                    client.command({"type": "server_boom"})
                self.assertEqual(ctx_500.exception.code, -32603)

                fake.take_commands()
                client.focus_window("settings", await_frame=True, timeout_ms=3200)
                client.focus_input("webdav-url", window_label="settings")
                client.click_node("spark-theme-dark", button="right", window_label="settings")
                client.type_into("spark-query", "简体中文 rust!", clear=True, window_label="main")
                client.press_key("k", modifiers=["platform"], window_label="main")
                client.insert_text("你好 Spark", window_label="main")
                client.close_window("settings", await_frame=True)

                cmds = fake.take_commands()
                self.assertEqual(len(cmds), 8)
                self.assertEqual(
                    cmds[0],
                    (
                        {"type": "focus_window", "label": "settings"},
                        {"await_frame": True, "timeout_ms": 3200},
                    ),
                )
                self.assertEqual(
                    cmds[1],
                    (
                        {"type": "focus_input", "id": "webdav-url", "window_label": "settings"},
                        {"await_frame": True, "timeout_ms": 2000},
                    ),
                )
                self.assertEqual(
                    cmds[2],
                    (
                        {
                            "type": "click_node",
                            "test_id": "spark-theme-dark",
                            "button": "right",
                            "window_label": "settings",
                        },
                        {"await_frame": True, "timeout_ms": 2000},
                    ),
                )
                self.assertEqual(
                    cmds[3],
                    (
                        {
                            "type": "type_into",
                            "test_id": "spark-query",
                            "text": "简体中文 rust!",
                            "clear": True,
                            "window_label": "main",
                        },
                        {"await_frame": True, "timeout_ms": 2000},
                    ),
                )
                self.assertEqual(
                    cmds[4],
                    (
                        {
                            "type": "inject_input",
                            "event": {"action": "key_down", "key": "k", "modifiers": ["platform"]},
                            "window_label": "main",
                        },
                        {},
                    ),
                )
                self.assertEqual(
                    cmds[5],
                    (
                        {
                            "type": "inject_input",
                            "event": {"action": "key_up", "key": "k", "modifiers": ["platform"]},
                            "window_label": "main",
                        },
                        {"await_frame": True, "timeout_ms": 2000},
                    ),
                )
                self.assertEqual(
                    cmds[6],
                    (
                        {
                            "type": "inject_input",
                            "event": {"action": "insert_text", "text": "你好 Spark"},
                            "window_label": "main",
                        },
                        {"await_frame": True, "timeout_ms": 2000},
                    ),
                )
                self.assertEqual(
                    cmds[7],
                    (
                        {"type": "close_window", "label": "settings"},
                        {"await_frame": True, "timeout_ms": 2000},
                    ),
                )


class PlatformBackendTests(unittest.TestCase):
    @patch.dict(os.environ, {"SPARK_BDD_LEGACY_BACKEND": "0"}, clear=False)
    def test_default_backend_is_devtools_and_normalizes_primary_modifier(self) -> None:
        self.assertIsInstance(create_platform_backend("linux"), DevToolsBackend)
        self.assertIsInstance(create_platform_backend("macos"), DevToolsBackend)
        self.assertIsInstance(create_platform_backend("windows"), DevToolsBackend)
        self.assertEqual(normalize_modifiers(["primary", "shift"], platform_name="macos"), ["platform", "shift"])
        self.assertEqual(normalize_modifiers(["primary", "shift"], platform_name="linux"), ["control", "shift"])
        self.assertEqual(normalize_modifiers(["cmdorctrl", "opt"], platform_name="windows"), ["control", "alt"])

    def test_devtools_backend_drives_windows_keys_and_screenshots(self) -> None:
        with FakeDevToolsHarness() as fake, tempfile.TemporaryDirectory() as tmp:
            backend = DevToolsBackend(platform_name="linux")
            with DevToolsClient(fake.endpoint) as client:
                geom = backend.find_window(title_hint="Spark Settings", client=client)
                self.assertIsNotNone(geom)
                assert geom is not None
                self.assertEqual(geom.label, "settings")
                fake.take_commands()
                backend.press_key("primary+k", client=client, window_label="main")
                cmds = fake.take_commands()
                self.assertEqual(
                    cmds[0][0],
                    {
                        "type": "inject_input",
                        "event": {"action": "key_down", "key": "k", "modifiers": ["control"]},
                        "window_label": "main",
                    },
                )
                shot = backend.screenshot(Path(tmp) / "backend.png", region=geom, client=client)
                self.assertIsNotNone(shot)
                assert shot is not None
                self.assertEqual(shot.read_bytes(), TINY_PNG)

    def test_devtools_backend_falls_back_to_nodes_and_trace_when_v023_endpoints_absent(self) -> None:
        with (
            FakeDevToolsHarness(enable_windows_api=False, enable_screenshot_api=False) as fake,
            tempfile.TemporaryDirectory() as tmp,
        ):
            backend = DevToolsBackend(platform_name="macos")
            with DevToolsClient(fake.endpoint) as client:
                geom = backend.find_window(title_hint="Spark Settings", client=client)
                self.assertIsNotNone(geom)
                assert geom is not None
                self.assertEqual(geom.label, "settings")
                shot = backend.screenshot(Path(tmp) / "fallback.png", region=geom, client=client)
                self.assertIsNotNone(shot)
                assert shot is not None
                self.assertEqual(shot.read_bytes(), TINY_PNG)


class FixtureWorkspaceTests(unittest.TestCase):
    def test_materialize_matches_schema_rs_and_cleans_up_raii(self) -> None:
        with FixtureWorkspace() as ws:
            root = ws.root
            self.assertIn(ws, FixtureWorkspace._live)
            written = ws.write_file("nested/hello.rs", "fn main() {}\n")
            self.assertTrue(written.is_file())
            with self.assertRaisesRegex(ValueError, "escapes work_dir"):
                ws.write_file("../escape.txt", "nope")
            with self.assertRaisesRegex(ValueError, "escapes work_dir"):
                ws.write_file("/etc/passwd", "nope")
            with self.assertRaisesRegex(ValueError, "single ASCII letter"):
                ws.with_marks_seed([{"slot": "9", "label": "Bad", "kind": "dir", "target": "/tmp"}])
            with self.assertRaisesRegex(ValueError, "Mark kind must be one of"):
                ws.with_marks_seed([{"slot": "a", "label": "Bad", "kind": "bogus", "target": "/tmp"}])
            with self.assertRaisesRegex(ValueError, "Unsupported host_os"):
                ws.with_host_os("solaris")
            with self.assertRaisesRegex(ValueError, "escapes home_dir"):
                ws.write_home_file("../outside", "nope")

            kube_file = ws.write_home_file(".kube/config", "current-context: test\n")
            self.assertTrue(kube_file.is_file())
            ws.with_host_os("Darwin").with_apps(
                [{"name": "Terminal", "path": "/Applications/Terminal.app", "bundle_id": "com.apple.Terminal"}]
            ).with_active_context(
                frontmost_pid=42,
                frontmost_app="Finder",
                frontmost_bundle_id="com.apple.finder",
                active_dir=ws.work_dir,
                selected_files=[written],
                text_field_focused=True,
            ).with_browser_tabs(
                [
                    {
                        "browser": "Chrome",
                        "window_id": 1,
                        "tab_index": 2,
                        "title": "Rust",
                        "url": "https://www.rust-lang.org/",
                        "active": True,
                    }
                ]
            ).with_exec_stub(
                "docker", args_exact=["ps"], stdout="api\tUp\n", stateful_key="docker-ps"
            ).with_os_permissions({"accessibility": "granted", "screen_recording": "denied"}).with_ax_windows(
                [{"window_id": 7, "pid": 42, "app_name": "Code", "bundle_id": "com.vscode", "title": "spark"}]
            ).with_ax_menus([{"path": ["File", "Save"], "shortcut": "Cmd+S", "enabled": True}]).with_secrets(
                {"github_token": "tok_test"}
            ).with_ocr_text("Detected OCR").with_picked_color("#38BDF8").with_clipboard_seed(
                ["first clip", "second clip"]
            ).with_marks_seed(
                [{"slot": "A", "label": "Work", "kind": "dir", "target": str(ws.work_dir)}]
            ).with_plugin_overrides({"os-system": True, "window-switcher": True}).with_preferences(
                {"vim_mode": True, "language": "zh-CN", "onboarding_completed": True}
            ).with_snippets([{"name": "Sig", "keywords": ["sig"], "body": "Best regards"}]).with_quicklinks(
                [{"name": "Docs", "keyword": "doc", "url_template": "https://docs.rs/{query}"}]
            )

            doc = json.loads(ws.materialize().read_text(encoding="utf-8"))
            self.assertEqual(
                set(doc.keys()),
                {
                    "host_os",
                    "home_dir",
                    "apps",
                    "active_context",
                    "browser_tabs",
                    "exec_stubs",
                    "os_permissions",
                    "ax_windows",
                    "ax_menus",
                    "secrets",
                    "ocr_text",
                    "picked_color",
                    "clipboard_seed",
                    "marks_seed",
                    "recorded_actions",
                },
            )
            self.assertEqual(doc["host_os"], "macos")
            self.assertEqual(doc["home_dir"], str((ws.root / "home").resolve()))
            self.assertEqual(doc["apps"][0]["name"], "Terminal")
            self.assertEqual(doc["active_context"]["active_dir"], str(ws.work_dir))
            self.assertEqual(doc["active_context"]["selected_files"], [str(written)])
            self.assertEqual(doc["browser_tabs"][0]["url"], "https://www.rust-lang.org/")
            self.assertEqual(doc["exec_stubs"][0]["args_exact"], ["ps"])
            self.assertEqual(doc["os_permissions"], {"accessibility": "granted", "screen_recording": "denied"})
            self.assertEqual(doc["ax_windows"][0]["title"], "spark")
            self.assertEqual(doc["ax_menus"][0]["path"], ["File", "Save"])
            self.assertEqual(doc["secrets"], {"github_token": "tok_test"})
            self.assertEqual(doc["ocr_text"], "Detected OCR")
            self.assertEqual(doc["picked_color"], "#38BDF8")
            self.assertEqual(doc["clipboard_seed"], ["first clip", "second clip"])
            self.assertEqual(doc["marks_seed"][0]["slot"], "a")
            self.assertEqual(doc["recorded_actions"], [])

            plugins_state = json.loads((ws.config_dir / "plugins_state.json").read_text(encoding="utf-8"))
            self.assertTrue(plugins_state["overrides"]["os-system"])
            prefs = json.loads((ws.config_dir / "preferences.json").read_text(encoding="utf-8"))
            self.assertEqual(prefs["locale"], "zh-CN")
            hotkey = json.loads((ws.config_dir / "hotkey.json").read_text(encoding="utf-8"))
            self.assertFalse(hotkey["needs_onboarding"])
            snippets = json.loads((ws.config_dir / "snippets.json").read_text(encoding="utf-8"))
            self.assertEqual(snippets["snippets"][0]["id"], "sig")
            quicklinks = json.loads((ws.config_dir / "quicklinks.json").read_text(encoding="utf-8"))
            self.assertEqual(quicklinks["quicklinks"][0]["keyword"], "doc")

        self.assertFalse(root.exists())
        self.assertNotIn(ws, FixtureWorkspace._live)


class MockHttpServerTests(unittest.TestCase):
    def test_webdav_crud_auth_edge_cases_and_teardown(self) -> None:
        with MockHttpServer() as server:
            saved_url = server.url("/api/release")
            server.add_json_route("/api/release", {"version": "0.3.0"})
            server.enable_webdav("/dav", username="alice", password="secret")

            rel = requests.get(saved_url, timeout=3.0)
            self.assertEqual(rel.status_code, 200)
            self.assertEqual(rel.json(), {"version": "0.3.0"})
            self.assertEqual(requests.get(server.url("/nope"), timeout=3.0).status_code, 404)

            unauth = requests.request("PROPFIND", server.url("/dav"), timeout=3.0)
            self.assertEqual(unauth.status_code, 401)
            self.assertIn("Basic", unauth.headers.get("WWW-Authenticate", ""))
            wrong = requests.request("PROPFIND", server.url("/dav"), auth=("alice", "bad"), timeout=3.0)
            self.assertEqual(wrong.status_code, 401)

            auth = ("alice", "secret")
            pf = requests.request("PROPFIND", server.url("/dav"), auth=auth, timeout=3.0)
            self.assertEqual(pf.status_code, 207)
            self.assertIn("<d:href>/dav</d:href>", pf.text)

            # 409 Conflict when parent collection is missing.
            self.assertEqual(
                requests.request("MKCOL", server.url("/dav/missing/child"), auth=auth, timeout=3.0).status_code,
                409,
            )
            self.assertEqual(
                requests.put(server.url("/dav/missing/file.json"), data=b"{}", auth=auth, timeout=3.0).status_code,
                409,
            )

            self.assertEqual(
                requests.request("MKCOL", server.url("/dav/spark"), auth=auth, timeout=3.0).status_code,
                201,
            )
            # 405 on duplicate MKCOL and PUT onto collection.
            self.assertEqual(
                requests.request("MKCOL", server.url("/dav/spark"), auth=auth, timeout=3.0).status_code,
                405,
            )
            self.assertEqual(
                requests.put(server.url("/dav/spark"), data=b"x", auth=auth, timeout=3.0).status_code,
                405,
            )

            payload_v1 = b'{"version":1,"files":{"preferences.json":{"theme":"dark"}}}'
            put1 = requests.put(server.url("/dav/spark/config.json"), data=payload_v1, auth=auth, timeout=3.0)
            self.assertEqual(put1.status_code, 201)
            etag_v1 = put1.headers.get("ETag", "")
            self.assertTrue(etag_v1)

            put_reqs = [r for r in server.requests(method="PUT") if r.path == "/dav/spark/config.json"]
            self.assertEqual(len(put_reqs), 1)
            self.assertEqual(put_reqs[0].body, payload_v1)

            get1 = requests.get(server.url("/dav/spark/config.json"), auth=auth, timeout=3.0)
            self.assertEqual(get1.status_code, 200)
            self.assertEqual(get1.content, payload_v1)
            self.assertEqual(get1.headers.get("ETag"), etag_v1)

            # Overwrite returns 204 with updated ETag.
            payload_v2 = b'{"version":2,"files":{}}'
            put2 = requests.put(server.url("/dav/spark/config.json"), data=payload_v2, auth=auth, timeout=3.0)
            self.assertEqual(put2.status_code, 204)
            self.assertNotEqual(put2.headers.get("ETag"), etag_v1)

            # Recursive DELETE on collection removes nested files.
            self.assertEqual(
                requests.delete(server.url("/dav/spark"), auth=auth, timeout=3.0).status_code,
                204,
            )
            self.assertEqual(
                requests.get(server.url("/dav/spark/config.json"), auth=auth, timeout=3.0).status_code,
                404,
            )

        self.assertEqual(server.port, 0)
        self.assertNotIn(server, MockHttpServer._active)
        with self.assertRaisesRegex(RuntimeError, "not been started"):
            _ = server.base_url
        with self.assertRaises(requests.ConnectionError):
            requests.get(saved_url, timeout=1.0)


if __name__ == "__main__":
    unittest.main()
