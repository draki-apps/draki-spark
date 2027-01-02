"""Regression unit tests for Settings permission card parsing and hermetic FixturePresets."""

from __future__ import annotations

import json
import unittest
from pathlib import Path

from _fake_devtools import FakeDevToolsHarness, _node
from spark_bdd.devtools_client import DevToolsClient
from spark_bdd.drivers.pages import SparkAppDriver
from spark_bdd.fixture_builder import FixtureWorkspace
from spark_bdd.fixture_presets import FixturePresets
from spark_bdd.platform_backend import DevToolsBackend


class SettingsPermissionsAndPresetIsolationTests(unittest.TestCase):
    def test_permission_rows_ignores_sidebar_nav_labels_at_matching_y(self) -> None:
        with FakeDevToolsHarness() as fake, FixtureWorkspace() as ws:
            app = SparkAppDriver(workspace=ws, platform_backend=DevToolsBackend(platform_name="linux"))
            app.client = DevToolsClient(fake.endpoint)
            try:
                # Draki v0.3.0 two-column layout: sidebar buttons (`Permissions`, `Sync`) emit
                # outer Button nodes with `data-testid="spark-tab-*"` (`text=None`) and inner
                # child `Text` nodes (`test_id=None`) at the exact same y as permission cards.
                fake.set_nodes(
                    [
                        _node(
                            "page:Settings#0",
                            "spark-settings-overlay",
                            "Container",
                            None,
                            0,
                            0,
                            680,
                            540,
                            "settings",
                        ),
                        _node(
                            "page:Settings#1",
                            "spark-tab-permissions",
                            "Button",
                            None,
                            16,
                            215,
                            148,
                            32,
                            "settings",
                        ),
                        _node("page:Settings#1t", None, "Text", "Permissions", 44, 223, 84, 16, "settings"),
                        _node(
                            "page:Settings#2",
                            "spark-tab-sync",
                            "Button",
                            None,
                            16,
                            375,
                            148,
                            32,
                            "settings",
                        ),
                        _node("page:Settings#2t", None, "Text", "Sync", 44, 383, 40, 16, "settings"),
                        _node(
                            "page:Settings#10",
                            "spark-permission-title",
                            "Text",
                            "Accessibility",
                            200,
                            222,
                            140,
                            18,
                            "settings",
                        ),
                        _node(
                            "page:Settings#11",
                            "spark-permission-status",
                            "Text",
                            "Granted",
                            590,
                            223,
                            60,
                            16,
                            "settings",
                        ),
                        _node(
                            "page:Settings#12",
                            "spark-permission-title",
                            "Text",
                            "Automation (Apple Events)",
                            200,
                            382,
                            190,
                            18,
                            "settings",
                        ),
                        _node(
                            "page:Settings#13",
                            "spark-permission-status",
                            "Text",
                            "Not Granted",
                            575,
                            383,
                            75,
                            16,
                            "settings",
                        ),
                        _node(
                            "page:Settings#14",
                            "spark-permission-title",
                            "Text",
                            "Screen Recording",
                            200,
                            690,
                            150,
                            18,
                            "settings",
                        ),
                        _node(
                            "page:Settings#15",
                            "spark-permission-status",
                            "Text",
                            "Not Granted",
                            575,
                            691,
                            75,
                            16,
                            "settings",
                        ),
                    ]
                )
                self.assertEqual(
                    app.settings.permission_rows(),
                    [
                        {"title": "Accessibility", "status_label": "Granted", "status": "granted"},
                        {
                            "title": "Automation (Apple Events)",
                            "status_label": "Not Granted",
                            "status": "missing",
                        },
                        {"title": "Screen Recording", "status_label": "Not Granted", "status": "missing"},
                    ],
                )

            finally:
                app.stop()

    def test_permission_rows_geometric_fallback_excludes_sidebar_and_maps_locales(self) -> None:
        with FakeDevToolsHarness() as fake, FixtureWorkspace() as ws:
            app = SparkAppDriver(workspace=ws, platform_backend=DevToolsBackend(platform_name="linux"))
            app.client = DevToolsClient(fake.endpoint)
            try:
                fake.set_nodes(
                    [
                        _node(
                            "page:Settings#0",
                            "spark-settings-overlay",
                            "Container",
                            None,
                            0,
                            0,
                            680,
                            540,
                            "settings",
                        ),
                        _node(
                            "page:Settings#1",
                            "spark-tab-permissions",
                            "Button",
                            None,
                            16,
                            215,
                            148,
                            32,
                            "settings",
                        ),
                        _node("page:Settings#1t", None, "Text", "权限", 44, 223, 84, 16, "settings"),
                        _node("page:Settings#10", None, "Text", "辅助功能", 200, 222, 140, 18, "settings"),
                        _node("page:Settings#11", None, "Text", "已授权", 590, 223, 60, 16, "settings"),
                        _node("page:Settings#12", None, "Text", "Full Disk Access", 200, 310, 150, 18, "settings"),
                        _node("page:Settings#13", None, "Text", "系统管理", 575, 311, 75, 16, "settings"),
                        _node("page:Settings#14", None, "Text", "Not Granted", 575, 420, 75, 16, "settings"),
                    ]
                )
                self.assertEqual(
                    app.settings.permission_rows(),
                    [
                        {"title": "辅助功能", "status_label": "已授权", "status": "granted"},
                        {
                            "title": "Full Disk Access",
                            "status_label": "系统管理",
                            "status": "not_applicable",
                        },
                    ],
                )
            finally:
                app.stop()

    def test_presets_seal_host_apps_and_home_dir_preventing_windows_start_menu_pollution(self) -> None:
        with FixtureWorkspace() as ws:
            self.assertEqual(ws.root, ws.root.resolve())
            presets = FixturePresets(ws)
            presets.seed_browser_snippets_quicklinks()
            doc = json.loads(ws.materialize().read_text(encoding="utf-8"))
            self.assertEqual(doc["apps"], [])
            self.assertEqual(doc["home_dir"], str((ws.root / "home").resolve()))
            self.assertTrue(Path(doc["home_dir"]).is_dir())
            quicklinks = json.loads((ws.config_dir / "quicklinks.json").read_text(encoding="utf-8"))
            self.assertEqual(quicklinks["quicklinks"][0]["keyword"], "doc")

        with FixtureWorkspace() as ws_apps:
            presets_apps = FixturePresets(ws_apps)
            presets_apps.seed_core_apps_and_workspace()
            doc_apps = json.loads(ws_apps.materialize().read_text(encoding="utf-8"))
            self.assertEqual([item["name"] for item in doc_apps["apps"]], ["Terminal", "Notes"])
            self.assertTrue((Path(doc_apps["home_dir"]) / "terminal-notes.md").is_file())

        with FixtureWorkspace() as ws_preseeded:
            custom_home = ws_preseeded.root / "custom-home"
            custom_home.mkdir()
            ws_preseeded.with_home_dir(custom_home).with_apps(
                [{"name": "Zed", "path": "/Applications/Zed.app"}]
            )
            FixturePresets(ws_preseeded).mark_onboarding_done()
            doc_preseeded = json.loads(ws_preseeded.materialize().read_text(encoding="utf-8"))
            self.assertEqual(doc_preseeded["home_dir"], str(custom_home))
            self.assertEqual([item["name"] for item in doc_preseeded["apps"]], ["Zed"])
            self.assertFalse((ws_preseeded.root / "home").exists())

        with FixtureWorkspace() as ws_vim:
            FixturePresets(ws_vim).seed_vim_browse_workspace()
            doc_vim = json.loads(ws_vim.materialize().read_text(encoding="utf-8"))
            self.assertEqual(doc_vim["apps"], [])
            self.assertEqual(doc_vim["home_dir"], str((ws_vim.root / "home").resolve()))


if __name__ == "__main__":
    unittest.main()
