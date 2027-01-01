"""Unit tests for Spark BDD artifacts, status tracking, feature tags, and CLI assertions."""

from __future__ import annotations

import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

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
        self.assertGreaterEqual(len(discovered), 1)
        assert_single_shard_tags(features)
        gui = [item for item in discovered if "bdd_gui_launcher" in item[2]]
        self.assertGreaterEqual(len(gui), 1)
        for _feature, _name, tags in gui:
            self.assertTrue({"linux", "macos", "windows"} <= tags)
        shards = {next(tag for tag in tags if tag.startswith("bdd_")) for _f, _n, tags in discovered}
        self.assertEqual(shards, {f"bdd_{shard}" for shard in config.SHARDS})

    def test_assert_single_shard_tags_rejects_zero_and_multiple_shards(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            zero_dir = Path(tmp) / "zero"
            zero_dir.mkdir()
            (zero_dir / "a.feature").write_text(
                "Feature: Missing\nScenario: No shard\n  When x\n",
                encoding="utf-8",
            )
            with self.assertRaisesRegex(AssertionError, r"has shard tags \[\]"):
                assert_single_shard_tags(zero_dir)

            two_dir = Path(tmp) / "two"
            two_dir.mkdir()
            (two_dir / "b.feature").write_text(
                "@bdd_core_search @bdd_gui_launcher\nFeature: Multi\nScenario: Two shards\n  When x\n",
                encoding="utf-8",
            )
            with self.assertRaisesRegex(AssertionError, r"bdd_core_search.*bdd_gui_launcher"):
                assert_single_shard_tags(two_dir)

    def test_status_tables_track_pass_fail_platform_updates_and_skip_tags(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            features = root / "features"
            features.mkdir()
            (features / "05_gui.feature").write_text(
                "@bdd_gui_launcher @linux @macos @windows @skip-windows\n"
                "Feature: GUI\n"
                "Scenario: Open launcher\n  When something\n",
                encoding="utf-8",
            )
            (features / "01_core.feature").write_text(
                "@bdd_core_search\n"
                "Feature: Core\n"
                "Scenario: Search google\n  When something\n"
                "Scenario: Broken calc\n  When something\n",
                encoding="utf-8",
            )
            status = root / "BDD_STATUS.md"
            update_status_file(
                platform="linux",
                executed={
                    ("features/05_gui.feature", "Open launcher"): True,
                    ("features/01_core.feature", "Search google"): True,
                    ("features/01_core.feature", "Broken calc"): False,
                },
                summary_note="linux run (2/3 passed)",
                status_path=status,
                features_dir=features,
            )
            body = status.read_text(encoding="utf-8")
            self.assertIn("Last updated:", body)
            self.assertIn("## Platform scenarios", body)
            self.assertIn("## Platform-neutral scenarios", body)
            self.assertIn("| 1 | `features/05_gui.feature` | Open launcher | [x] | [?] | - |", body)
            self.assertIn("| 2 | `features/01_core.feature` | Search google | [x] |", body)
            self.assertIn("| 3 | `features/01_core.feature` | Broken calc | [ ] |", body)

            update_status_file(
                platform="macos",
                executed={("features/05_gui.feature", "Open launcher"): False},
                summary_note="macos run (0/1 passed)",
                status_path=status,
                features_dir=features,
            )
            parsed = parse_existing_statuses(status)
            self.assertEqual(parsed[("features/05_gui.feature", "Open launcher")]["linux"], "[x]")
            self.assertEqual(parsed[("features/05_gui.feature", "Open launcher")]["macos"], "[ ]")
            self.assertEqual(parsed[("features/05_gui.feature", "Open launcher")]["windows"], "-")
            self.assertEqual(parsed[("features/01_core.feature", "Search google")]["status"], "[x]")
            self.assertEqual(parsed[("features/01_core.feature", "Broken calc")]["status"], "[ ]")

    def test_route_video_drop_previous_and_review_html_escaping(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            artifacts = ScenarioArtifacts(
                root,
                feature="features/05_gui_launcher.feature",
                scenario="Open launcher",
            )
            src_pass = root / "raw_pass.mp4"
            src_pass.write_bytes(b"mp4-pass")
            video = artifacts.route_video(src_pass, passed=True)
            self.assertEqual(video.name, f"{scenario_slug('Open launcher')}.mp4")
            self.assertIn("videos/success", video.as_posix())
            self.assertFalse(src_pass.exists())
            self.assertEqual(video.read_bytes(), b"mp4-pass")

            # Routing same scenario to failed removes stale success MP4.
            src_fail = root / "raw_fail.mp4"
            src_fail.write_bytes(b"mp4-fail")
            failed_video = artifacts.route_video(src_fail, passed=False)
            self.assertIn("videos/failed", failed_video.as_posix())
            self.assertFalse(video.exists())

            trace = artifacts.trace_path(passed=False)
            trace.write_text("{}", encoding="utf-8")
            shot = artifacts.screenshot_path()
            shot.write_bytes(b"png")
            artifacts.drop_previous()
            self.assertFalse(failed_video.exists())
            self.assertFalse(trace.exists())
            self.assertFalse(shot.exists())

            # Re-create artifacts and test review HTML embedding + XSS escaping.
            ok_video = artifacts.video_path(passed=True)
            ok_video.write_bytes(b"mp4")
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
                    video_rel=ok_video.relative_to(root).as_posix(),
                    trace_rel=None,
                    screenshot_rel=None,
                    log_rel=None,
                )
            )
            xss_artifacts = ScenarioArtifacts(
                root,
                feature="features/05_gui_launcher.feature",
                scenario="Broken <script>alert(1)</script>",
            )
            xss_video = xss_artifacts.video_path(passed=False)
            xss_video.write_bytes(b"mp4-fail")
            xss_artifacts.record_result(
                ScenarioRecord(
                    feature="features/05_gui_launcher.feature",
                    scenario="Broken <script>alert(1)</script>",
                    shard="bdd_gui_launcher",
                    platform="linux",
                    passed=False,
                    duration_s=0.9,
                    frame_count=5,
                    click_count=0,
                    event_count=1,
                    video_rel=xss_video.relative_to(root).as_posix(),
                    trace_rel=None,
                    screenshot_rel=None,
                    log_rel=None,
                    error="boom <script>evil()</script>",
                )
            )
            review = generate_review_html(root)
            rendered = review.read_text(encoding="utf-8")
            self.assertIn("<video", rendered)
            self.assertIn("videos/success/Open_launcher.mp4", rendered)
            self.assertIn("videos/failed/", rendered)
            self.assertIn("PASS", rendered)
            self.assertIn("FAIL", rendered)
            self.assertNotIn("<script>alert(1)</script>", rendered)
            self.assertNotIn("<script>evil()</script>", rendered)
            self.assertIn("&lt;script&gt;alert(1)&lt;/script&gt;", rendered)
            self.assertIn("boom &lt;script&gt;evil()&lt;/script&gt;", rendered)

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

    def test_clipboard_shortcut_matches_each_platform(self) -> None:
        cases = (
            ("darwin", "Alt+Cmd+V"),
            ("linux", "Ctrl+Shift+V"),
            ("win32", "Ctrl+Shift+V"),
        )
        for plat, expected in cases:
            with self.subTest(platform=plat), patch.object(config.sys, "platform", plat):
                self.assertEqual(config.clipboard_shortcut(), expected)


if __name__ == "__main__":
    unittest.main()
