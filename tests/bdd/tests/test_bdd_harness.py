"""Unit tests for Spark BDD artifacts, status tracking, and feature tags."""

from __future__ import annotations

import sys
import tempfile
import unittest
from pathlib import Path

from spark_bdd import config
from spark_bdd.artifacts import ScenarioArtifacts, ScenarioRecord, generate_review_html, scenario_slug
from spark_bdd.drivers.spark_cli import SparkCliDriver
from spark_bdd.status_tracker import (
    assert_single_shard_tags,
    discover_scenarios,
    parse_existing_statuses,
    update_status_file,
)


class HarnessTests(unittest.TestCase):
    def test_feature_tags_are_one_shard_each(self) -> None:
        features = config.BDD_ROOT / "features"
        discovered = discover_scenarios(features)
        self.assertGreaterEqual(len(discovered), 20)
        assert_single_shard_tags(features)
        gui = [item for item in discovered if "bdd_gui_launcher" in item[2]]
        self.assertEqual(len(gui), 3)
        for _feature, _name, tags in gui:
            self.assertTrue({"linux", "macos", "windows"} <= tags)
        shards = {next(tag for tag in tags if tag.startswith("bdd_")) for _f, _n, tags in discovered}
        self.assertEqual(
            shards,
            {
                "bdd_core_search",
                "bdd_files_and_clipboard",
                "bdd_plugins_and_wasm",
                "bdd_context_and_hotkeys",
                "bdd_gui_launcher",
            },
        )

    def test_status_tables_keep_unrun_rows_and_continuous_numbers(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            features = root / "features"
            features.mkdir()
            (features / "05_gui.feature").write_text(
                "@bdd_gui_launcher @linux @macos\nFeature: GUI\nScenario: Open launcher\n  When something\n",
                encoding="utf-8",
            )
            (features / "01_core.feature").write_text(
                "@bdd_core_search\nFeature: Core\nScenario: Search google\n  When something\n",
                encoding="utf-8",
            )
            status = root / "BDD_STATUS.md"
            update_status_file(
                platform="linux",
                executed={("features/01_core.feature", "Search google"): True},
                summary_note="linux run (1/1 passed)",
                status_path=status,
                features_dir=features,
            )
            body = status.read_text(encoding="utf-8")
            self.assertIn("Last updated:", body)
            self.assertIn("## Platform scenarios", body)
            self.assertIn("## Platform-neutral scenarios", body)
            self.assertIn("| 1 | `features/05_gui.feature` | Open launcher | [?] | [?] | - |", body)
            self.assertIn("| 2 | `features/01_core.feature` | Search google | [x] |", body)
            parsed = parse_existing_statuses(status)
            self.assertEqual(parsed[("features/05_gui.feature", "Open launcher")]["windows"], "-")
            self.assertEqual(parsed[("features/01_core.feature", "Search google")]["status"], "[x]")
            update_status_file(
                platform="macos",
                executed={},
                summary_note="macos run (0/0 passed)",
                status_path=status,
                features_dir=features,
            )
            parsed = parse_existing_statuses(status)
            self.assertEqual(parsed[("features/01_core.feature", "Search google")]["status"], "[x]")
            self.assertEqual(parsed[("features/05_gui.feature", "Open launcher")]["linux"], "[?]")

    def test_review_html_embeds_success_and_failed_videos(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            artifacts = ScenarioArtifacts(
                root,
                feature="features/05_gui_launcher.feature",
                scenario="Open launcher",
            )
            video = artifacts.video_path(passed=True)
            video.write_bytes(b"mp4")
            self.assertEqual(video.name, f"{scenario_slug('Open launcher')}.mp4")
            self.assertIn("videos/success", video.as_posix())
            artifacts.record_result(
                ScenarioRecord(
                    feature="features/05_gui_launcher.feature",
                    scenario="Open launcher",
                    shard="bdd_gui_launcher",
                    platform="linux",
                    passed=True,
                    duration_s=1.5,
                    frame_count=12,
                    click_count=1,
                    event_count=4,
                    video_rel=video.relative_to(root).as_posix(),
                    trace_rel=None,
                    screenshot_rel=None,
                    log_rel=None,
                )
            )
            failed_artifacts = ScenarioArtifacts(
                root,
                feature="features/05_gui_launcher.feature",
                scenario="Broken launcher",
            )
            failed_video = failed_artifacts.video_path(passed=False)
            failed_video.write_bytes(b"mp4-fail")
            failed_artifacts.record_result(
                ScenarioRecord(
                    feature="features/05_gui_launcher.feature",
                    scenario="Broken launcher",
                    shard="bdd_gui_launcher",
                    platform="linux",
                    passed=False,
                    duration_s=0.9,
                    frame_count=5,
                    click_count=0,
                    event_count=1,
                    video_rel=failed_video.relative_to(root).as_posix(),
                    trace_rel=None,
                    screenshot_rel=None,
                    log_rel=None,
                    error="boom",
                )
            )
            review = generate_review_html(root)
            html = review.read_text(encoding="utf-8")
            self.assertIn("<video", html)
            self.assertIn("videos/success/Open_launcher.mp4", html)
            self.assertIn("videos/failed/Broken_launcher.mp4", html)
            self.assertIn("PASS", html)
            self.assertIn("FAIL", html)
            self.assertIn("boom", html)

    def test_spotlight_assertion_rejects_a_live_conflict_mismatch(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            driver = SparkCliDriver(Path(tmp), Path(tmp), binary=Path(tmp) / "missing")
            driver.last_inspect = {
                "macos_spotlight_enabled": False,
                "input_source_conflict": True,
                "active_hotkey": "Alt+Space",
                "guidance": (
                    "macOS Spotlight shortcut is not enabled. "
                    "Input Sources (symbolic hotkeys 60/61) also use Cmd+Space."
                ),
            }
            driver.require_spotlight(enabled=False, conflict=True)
            driver.last_inspect["input_source_conflict"] = False
            with self.assertRaises(AssertionError):
                driver.require_spotlight(enabled=False, conflict=True)

    def test_clipboard_shortcut_matches_the_host(self) -> None:
        expected = "Alt+Cmd+V" if sys.platform == "darwin" else "Ctrl+Shift+V"
        self.assertEqual(config.clipboard_shortcut(), expected)


if __name__ == "__main__":
    unittest.main()
