"""Unit tests for Spark v0.4 BDD page objects, fixture presets, and zh-CN i18n auditing."""

from __future__ import annotations

import json
import re
import tempfile
import unittest
from pathlib import Path
from unittest.mock import MagicMock

from _fake_devtools import _node
from spark_bdd import config
from spark_bdd._devtools_types import LiveNodesResponse, parse_live_nodes_response
from spark_bdd.artifacts import ScenarioArtifacts
from spark_bdd.drivers import SparkAppDriver
from spark_bdd.fixture_builder import FixtureWorkspace
from spark_bdd.i18n_audit import (
    assert_no_broken_i18n_texts,
    catalog_parity_issues,
    find_broken_i18n_texts,
    flatten_locale_dict,
    load_locale_catalog_keys,
)
from spark_bdd.platform_backend import DevToolsBackend
from spark_bdd.world import ScenarioWorld

_ICU_SAMPLE_VARS = {
    "count": "3",
    "shortcut": "⌘,",
    "hotkey": "Alt+Space",
    "page": "1",
    "total": "4",
    "permission": "辅助功能",
    "plugin": "窗口管理",
    "description": "窗口控制",
    "detail": "permission denied",
    "id": "accessibility",
}


def _live_nodes(raw_nodes: list[dict[str, object]]) -> LiveNodesResponse:
    return parse_live_nodes_response(
        {
            "frame_seq": 9,
            "viewport_width": 720.0,
            "viewport_height": 520.0,
            "nodes": raw_nodes,
        }
    )


class V04ContextSwitcherAndShortcutTests(unittest.TestCase):
    def test_context_switcher_reads_stacked_deck_and_clicks_sibling_pills(self) -> None:
        nodes = [
            _node("p#0", "spark-shell", "Container", None, 0, 0, 720, 520),
            _node("p#1", "spark-trigger-pill", "Container", None, 16, 14, 72, 24),
            _node("p#2", "spark-trigger-pill-label", "Text", "Files", 24, 18, 44, 16),
            _node("p#3", "spark-mode-pills", "Row", None, 16, 48, 520, 28),
            _node("p#4", "spark-mode-stack", "Stack", None, 38, 48, 76, 26),
            _node("p#5", "spark-mode-pill", "Button", None, 38, 48, 74, 24),
            _node("p#6", "spark-mode-pill-label", "Text", "Files", 50, 52, 42, 16),
            _node("p#7", "spark-mode-pill", "Button", None, 122, 48, 84, 24),
            _node("p#8", "spark-mode-pill-label", "Text", "Live Grep", 132, 52, 64, 16),
            _node("p#9", "spark-mode-pill", "Button", None, 214, 48, 124, 24),
            _node("p#10", "spark-mode-pill-label", "Text", "Package Registry", 224, 52, 104, 16),
            _node("p#11", "spark-mode-cycle-btn", "Button", "Tab", 348, 48, 48, 22),
            _node("p#12", "spark-mode-count", "Text", "3 tools", 404, 52, 52, 14),
        ]
        with FixtureWorkspace() as ws:
            app = SparkAppDriver(workspace=ws, platform_backend=DevToolsBackend(platform_name="linux"))
            client = MagicMock()
            client.nodes.return_value = _live_nodes(nodes)
            app.client = client

            self.assertEqual(app.switcher.pill_labels(), ["Files", "Live Grep", "Package Registry"])
            self.assertEqual(app.switcher.active_pill_label(), "Files")
            self.assertEqual(app.switcher.tools_count_text(), "3 tools")
            self.assertEqual(
                app.switcher.wait_tools(["Files", "Live Grep", "Package Registry"]),
                ["Files", "Live Grep", "Package Registry"],
            )
            self.assertEqual(app.switcher.wait_active_tool("Files"), "Files")

            app.switcher.click_pill("Package Registry")
            injected = [
                call.args[0]
                for call in client.inject_input.call_args_list
                if call.args and call.args[0].get("action") in {"mouse_down", "mouse_up"}
            ]
            self.assertEqual(
                [(ev["action"], ev["x"], ev["y"]) for ev in injected],
                [("mouse_down", 276.0, 60.0), ("mouse_up", 276.0, 60.0)],
            )

            app.switcher.click_cycle_button()
            client.click_node.assert_called_once_with(
                "spark-mode-cycle-btn",
                button="left",
                window_label="main",
                await_frame=True,
            )

            with self.assertRaisesRegex(ValueError, "non-empty"):
                app.switcher.click_pill("   ")
            with self.assertRaisesRegex(AssertionError, "No visible spark-mode-pill"):
                app.switcher.click_pill("Nonexistent Tool")

    def test_cross_os_drawer_and_preview_shortcuts_map_primary_modifier_per_os(self) -> None:
        cases = (
            ("macos", ["platform"]),
            ("linux", ["control"]),
            ("windows", ["control"]),
        )
        for plat, expected_mods in cases:
            with self.subTest(platform=plat), FixtureWorkspace() as ws:
                app = SparkAppDriver(workspace=ws, platform_backend=DevToolsBackend(platform_name=plat))
                client = MagicMock()
                app.client = client
                app.launcher.toggle_drawer_shortcut()
                app.launcher.toggle_preview_shortcut()
                self.assertEqual(
                    [(call.args[0], call.kwargs.get("modifiers")) for call in client.press_key.call_args_list],
                    [("k", expected_mods), ("p", expected_mods)],
                )


class V04RichPreviewAndUniversalCloseTests(unittest.TestCase):
    def test_rich_detail_preview_reads_body_stats_meta_and_universal_close(self) -> None:
        open_nodes = [
            _node("p#0", "spark-shell", "Container", None, 0, 0, 720, 520),
            _node("p#1", "spark-preview-btn", "Button", "Preview", 520, 490, 64, 22),
            _node("p#2", "spark-close-preview-btn", "Button", "Close", 590, 490, 60, 22),
            _node("p#3", "spark-preview-pane", "Container", None, 272, 60, 448, 420),
            _node("p#4", "spark-preview-close-btn", "Button", None, 690, 70, 20, 20),
            _node("p#5", "spark-rich-text-preview", "Column", None, 280, 106, 432, 360),
            _node("p#6", "spark-preview-stats-bar", "Row", None, 284, 112, 420, 24),
            _node("p#7", None, "Text", "3", 290, 116, 12, 14),
            _node("p#8", None, "Text", "lines", 306, 116, 32, 14),
            _node("p#9", "spark-preview-meta-list", "Container", None, 284, 144, 420, 36),
            _node("p#10", None, "Text", "Mode", 292, 152, 48, 14),
            _node("p#11", None, "Text", "Fill…", 356, 152, 48, 14),
            _node("p#12", "spark-preview-detail-code", "Container", None, 284, 188, 420, 120),
            _node(
                "p#13",
                "spark-preview-detail-body",
                "Text",
                "Release ${1:version}\nVerify cross-OS BDD",
                292,
                196,
                400,
                80,
            ),
        ]
        closed_nodes = [
            item
            for item in open_nodes
            if item.get("test_id") not in {"spark-preview-pane", "spark-rich-text-preview"}
        ]

        with FixtureWorkspace() as ws:
            app = SparkAppDriver(workspace=ws, platform_backend=DevToolsBackend(platform_name="macos"))
            client = MagicMock()
            client.nodes.return_value = _live_nodes(open_nodes)
            app.client = client

            self.assertTrue(app.preview.is_rich_detail())
            self.assertEqual(app.preview.stats_bar_texts(), ["3", "lines"])
            self.assertEqual(app.preview.meta_list_texts(), ["Mode", "Fill…"])
            self.assertIn("Verify cross-OS BDD", app.preview.wait_rich_detail_text("Verify cross-OS BDD"))
            self.assertEqual(app.preview.wait_stats_contain("lines"), ["3", "lines"])

            state = {"open": True}

            def _nodes_after_close(*_args: object, **_kwargs: object) -> LiveNodesResponse:
                return _live_nodes(open_nodes if state["open"] else closed_nodes)

            def _click_side_effect(test_id: str, **_kwargs: object) -> dict[str, object]:
                if test_id in {"spark-preview-close-btn", "spark-close-preview-btn"}:
                    state["open"] = False
                elif test_id == "spark-preview-btn":
                    state["open"] = True
                return {"ok": True}

            client.nodes.side_effect = _nodes_after_close
            client.click_node.side_effect = _click_side_effect

            app.preview.close_via_header()
            self.assertFalse(state["open"])
            app.preview.open_via_footer()
            self.assertTrue(state["open"])
            app.preview.close_via_footer()
            self.assertFalse(state["open"])


class V04LocalizationAndPresetsTests(unittest.TestCase):
    def test_real_en_and_zh_cn_catalogs_have_parity_and_zero_false_positives(self) -> None:
        self.assertEqual(catalog_parity_issues(), [])
        keys = load_locale_catalog_keys()
        self.assertIn("settings.general.appearanceTitle", keys)
        self.assertIn("shell.footer.actions", keys)
        self.assertIn("help.guidesCount", keys)

        zh_path = config.REPO_ROOT / "locales" / "zh-CN.json"
        zh_flat = flatten_locale_dict(json.loads(zh_path.read_text(encoding="utf-8")))
        rendered_samples = [
            re.sub(
                r"(?<!\{)\{([a-zA-Z0-9_]+)\}(?!\})",
                lambda match: _ICU_SAMPLE_VARS.get(match.group(1), "val"),
                template,
            )
            for template in zh_flat.values()
        ]
        rendered_samples.extend(
            [
                "已保存到 snippets.json",
                "已保存到 quicklinks.json",
                "已保存到 marks.json",
                "https://crates.io/search?q={query}",
                "日期：{{date}}",
            ]
        )
        self.assertEqual(find_broken_i18n_texts(rendered_samples, catalog_keys=keys), [])

    def test_find_broken_i18n_texts_catches_raw_keys_icu_leaks_and_missing_markers(self) -> None:
        keys = frozenset({"settings.general.appearanceTitle", "shell.footer.actions"})
        bad_samples = [
            "settings.general.appearanceTitle",
            "Click shell.footer.actions now",
            "help.newMissingGuideTitle",
            "{count} 个结果",
            "设置 ({shortcut})",
            "[missing: zh-CN.settings.title]",
        ]
        detected = find_broken_i18n_texts(bad_samples, catalog_keys=keys)
        self.assertEqual(detected, sorted(bad_samples))
        with self.assertRaisesRegex(AssertionError, "Broken or untranslated i18n keys"):
            assert_no_broken_i18n_texts(["外观", "settings.nav.help"], catalog_keys=keys)

    def test_settings_help_tab_and_world_i18n_check_and_v04_presets(self) -> None:
        settings_nodes = [
            _node("s#0", "spark-settings-overlay", "Container", None, 0, 0, 680, 540, "settings"),
            _node("s#1", "spark-tab-help", "Button", "帮助", 20, 320, 110, 28, "settings"),
            _node("s#2", "spark-help-viewer", "Column", None, 190, 40, 460, 460, "settings"),
            _node("s#3", None, "Text", "46 篇文档", 540, 96, 72, 16, "settings"),
            _node("m#0", "spark-shell", "Container", "操作", 0, 0, 720, 520, "main"),
        ]
        with tempfile.TemporaryDirectory() as tmp:
            world = ScenarioWorld(ScenarioArtifacts(Path(tmp), feature="features/06.feature", scenario="zh-CN"))
            try:
                ring_dir = world.presets.seed_directory_ring_workspace()
                self.assertTrue((ring_dir / "Cargo.toml").is_file())
                self.assertTrue((ring_dir / "src" / "lib.rs").is_file())
                self.assertEqual(world.workspace.to_fixture_dict()["apps"], [])

                world.presets.seed_non_vim_clipboard_and_workspace()
                prefs = json.loads((world.workspace.config_dir / "preferences.json").read_text(encoding="utf-8"))
                self.assertIs(prefs["vim_mode"], False)

                world.presets.seed_rich_non_file_previews()
                snippets = json.loads((world.workspace.config_dir / "snippets.json").read_text(encoding="utf-8"))
                self.assertEqual(snippets["snippets"][0]["name"], "Release Checklist")

                app = SparkAppDriver(
                    workspace=world.workspace,
                    platform_backend=DevToolsBackend(platform_name="linux"),
                )
                client = MagicMock()
                client.nodes.return_value = _live_nodes(settings_nodes)
                app.client = client
                world.app = app

                app.settings.select_tab("help")
                client.click_node.assert_called_once_with(
                    "spark-tab-help",
                    button="left",
                    window_label="settings",
                    await_frame=True,
                )
                world.assert_no_broken_i18n()

                leaked_nodes = [
                    *settings_nodes,
                    _node("s#4", None, "Text", "help.titles.marks", 200, 140, 120, 16, "settings"),
                ]
                client.nodes.return_value = _live_nodes(leaked_nodes)
                with self.assertRaisesRegex(AssertionError, "help.titles.marks"):
                    world.assert_no_broken_i18n()
            finally:
                world.workspace.cleanup()

    def test_close_via_escape_handles_single_tier_tabs_and_two_tier_help_view(self) -> None:
        general_nodes = [
            _node("s#0", "spark-settings-overlay", "Container", None, 0, 0, 680, 540, "settings"),
            _node("s#1", "spark-tab-general", "Button", "常规", 20, 80, 110, 28, "settings"),
            _node("m#0", "spark-shell", "Container", "操作", 0, 0, 720, 520, "main"),
        ]
        help_viewer_only = [
            *general_nodes,
            _node("s#3", "spark-help-viewer", "Column", None, 190, 60, 460, 440, "settings"),
        ]
        help_back_only = [
            *general_nodes,
            _node("s#2", "spark-help-back-btn", "Button", "返回", 200, 16, 56, 24, "settings"),
        ]
        closed_nodes = [_node("m#0", "spark-shell", "Container", "操作", 0, 0, 720, 520, "main")]

        with FixtureWorkspace() as ws:
            app = SparkAppDriver(workspace=ws, platform_backend=DevToolsBackend(platform_name="macos"))
            client = MagicMock()
            app.client = client

            state: dict[str, object] = {"view": "general", "stuck": False}
            escapes: list[tuple[str, object, object, object]] = []

            def _nodes_for_state(*_args: object, **_kwargs: object) -> LiveNodesResponse:
                if state["view"] == "help_viewer":
                    return _live_nodes(help_viewer_only)
                if state["view"] == "help_back":
                    return _live_nodes(help_back_only)
                if state["view"] == "general":
                    return _live_nodes(general_nodes)
                return _live_nodes(closed_nodes)

            def _press_key(key: str, **kwargs: object) -> dict[str, object]:
                if key == "escape":
                    view = str(state["view"])
                    escapes.append(
                        (
                            view,
                            kwargs.get("window_label"),
                            kwargs.get("modifiers"),
                            kwargs.get("await_frame"),
                        )
                    )
                    if not state["stuck"] and kwargs.get("window_label") == "settings":
                        state["view"] = "general" if view.startswith("help") else "closed"
                return {"ok": True}

            client.nodes.side_effect = _nodes_for_state
            client.press_key.side_effect = _press_key

            app.settings.close_via_escape()
            self.assertEqual(escapes, [("general", "settings", [], True)])
            self.assertEqual(state["view"], "closed")

            for help_state in ("help_viewer", "help_back"):
                escapes.clear()
                state["view"] = help_state
                app.settings.close_via_escape()
                self.assertEqual(
                    escapes,
                    [
                        (help_state, "settings", [], True),
                        ("general", "settings", [], True),
                    ],
                )
                self.assertEqual(state["view"], "closed")

            escapes.clear()
            state["view"] = "general"
            state["stuck"] = True
            with self.assertRaisesRegex(AssertionError, "spark-settings-overlay"):
                app.settings.close_via_escape(timeout=0.02)


if __name__ == "__main__":
    unittest.main()
