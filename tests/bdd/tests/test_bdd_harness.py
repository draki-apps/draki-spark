"""Unit tests for Spark BDD artifacts, status tracking, feature tags, and platform config."""

from __future__ import annotations

import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from spark_bdd import config
from spark_bdd.artifacts import ScenarioArtifacts, ScenarioRecord, generate_review_html, scenario_slug
from spark_bdd.ci_manifest_audit import (
    audit_composite_actions_dir,
    find_composite_action_issues,
    normalize_step_if,
    parse_yaml_mapping,
)
from spark_bdd.status_tracker import (
    assert_single_shard_tags,
    discover_scenarios,
    parse_existing_statuses,
    update_status_file,
)


class HarnessTests(unittest.TestCase):
    def test_feature_tags_are_one_shard_and_all_three_platforms_each(self) -> None:
        features = config.BDD_ROOT / "features"
        discovered = discover_scenarios(features)
        self.assertGreaterEqual(len(discovered), len(config.SHARDS))
        assert_single_shard_tags(features)
        for feature, name, tags in discovered:
            self.assertTrue(
                {"linux", "macos", "windows"} <= tags,
                f"{feature} :: {name} missing 3-OS tags: {sorted(tags)}",
            )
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
                "@bdd_core_search @bdd_settings_and_sync\nFeature: Multi\nScenario: Two shards\n  When x\n",
                encoding="utf-8",
            )
            with self.assertRaisesRegex(AssertionError, r"bdd_core_search.*bdd_settings_and_sync"):
                assert_single_shard_tags(two_dir)

    def test_status_tables_track_pass_fail_platform_updates_and_skip_tags(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            features = root / "features"
            features.mkdir()
            (features / "05_settings.feature").write_text(
                "@bdd_settings_and_sync @linux @macos @windows @skip-windows\n"
                "Feature: Settings\n"
                "Scenario: Open settings\n  When something\n",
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
                    ("features/05_settings.feature", "Open settings"): True,
                    ("features/01_core.feature", "Search google"): True,
                    ("features/01_core.feature", "Broken calc"): False,
                },
                summary_note="linux run (2/3 passed)",
                status_path=status,
                features_dir=features,
            )
            body = status.read_text(encoding="utf-8")
            self.assertRegex(body, r"(?m)^Last updated: \d{4}-\d{2}-\d{2}$")
            self.assertIn("## Platform scenarios", body)
            self.assertIn("## Platform-neutral scenarios", body)
            self.assertIn("| 1 | `features/05_settings.feature` | Open settings | [x] | [?] | - |", body)
            self.assertIn("| 2 | `features/01_core.feature` | Search google | [x] |", body)
            self.assertIn("| 3 | `features/01_core.feature` | Broken calc | [ ] |", body)

            update_status_file(
                platform="macos",
                executed={("features/05_settings.feature", "Open settings"): False},
                summary_note="macos run (0/1 passed)",
                status_path=status,
                features_dir=features,
            )
            parsed = parse_existing_statuses(status)
            self.assertEqual(parsed[("features/05_settings.feature", "Open settings")]["linux"], "[x]")
            self.assertEqual(parsed[("features/05_settings.feature", "Open settings")]["macos"], "[ ]")
            self.assertEqual(parsed[("features/05_settings.feature", "Open settings")]["windows"], "-")
            self.assertEqual(parsed[("features/01_core.feature", "Search google")]["status"], "[x]")
            self.assertEqual(parsed[("features/01_core.feature", "Broken calc")]["status"], "[ ]")

    def test_route_video_drop_previous_and_review_html_escaping(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            artifacts = ScenarioArtifacts(
                root,
                feature="features/01_core_search.feature",
                scenario="Open launcher",
            )
            src_pass = root / "raw_pass.mp4"
            src_pass.write_bytes(b"mp4-pass")
            video = artifacts.route_video(src_pass, passed=True)
            self.assertEqual(video.name, f"{scenario_slug('Open launcher')}.mp4")
            self.assertIn("videos/success", video.as_posix())
            self.assertFalse(src_pass.exists())
            self.assertEqual(video.read_bytes(), b"mp4-pass")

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

            ok_video = artifacts.video_path(passed=True)
            ok_video.write_bytes(b"mp4")
            artifacts.record_result(
                ScenarioRecord(
                    feature="features/01_core_search.feature",
                    scenario="Open launcher",
                    shard="bdd_core_search",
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
                feature="features/01_core_search.feature",
                scenario="Broken <script>alert(1)</script>",
            )
            xss_video = xss_artifacts.video_path(passed=False)
            xss_video.write_bytes(b"mp4-fail")
            xss_artifacts.record_result(
                ScenarioRecord(
                    feature="features/01_core_search.feature",
                    scenario="Broken <script>alert(1)</script>",
                    shard="bdd_core_search",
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

    def test_clipboard_shortcut_matches_each_platform(self) -> None:
        cases = (
            ("darwin", "Alt+Cmd+V"),
            ("linux", "Ctrl+Shift+V"),
            ("win32", "Ctrl+Shift+V"),
        )
        for plat, expected in cases:
            with self.subTest(platform=plat), patch.object(config.sys, "platform", plat):
                self.assertEqual(config.clipboard_shortcut(), expected)

    def test_composite_actions_reject_workflow_only_contexts_and_preserve_always_upload(self) -> None:
        bad_sample = (
            "name: Sample\n"
            "description: Sample\n"
            "env:\n"
            "  FOO: bar\n"
            "inputs:\n"
            "  job-status:\n"
            "    description: |\n"
            "      Current job status (pass ${{ job.status }}).\n"
            "    default: ${{ github.sha }}\n"
            "runs:\n"
            "  using: composite\n"
            "  steps:\n"
            "    - shell: bash\n"
            "      if: always() && matrix.os == 'ubuntu-24.04'\n"
            "      run: echo ${{ secrets['API_TOKEN'] }}\n"
            "    - shell: bash\n"
            "      if: inputs.job-status != 'skipped' && needs.build.result != 'linux'\n"
            "      run: echo hi\n"
        )
        valid_sample = (
            "name: Valid\n"
            "description: Valid composite action\n"
            "inputs:\n"
            "  job-status:\n"
            "    description: Current job status from caller.\n"
            "    required: true\n"
            "runs:\n"
            "  using: composite\n"
            "  steps:\n"
            "    - id: run-job\n"
            "      if: runner.os == 'Linux' && inputs.job-status != 'job.status'\n"
            "      uses: actions/upload-artifact@v7\n"
            "      with:\n"
            "        name: artifact-${{ github.run_id }}-${{ steps.run-job.outputs.ver }}\n"
        )
        for prefer_pyyaml in (True, False):
            with self.subTest(prefer_pyyaml=prefer_pyyaml):
                bad_issues = find_composite_action_issues(bad_sample, prefer_pyyaml=prefer_pyyaml)
                self.assertEqual(len(bad_issues), 7, bad_issues)
                self.assertTrue(any("env: top-level `env`" in i for i in bad_issues), bad_issues)
                self.assertTrue(
                    any("inputs.job-status.description: metadata field" in i for i in bad_issues),
                    bad_issues,
                )
                self.assertTrue(
                    any("inputs.job-status.default: metadata field" in i for i in bad_issues),
                    bad_issues,
                )
                self.assertTrue(any("disallowed context `job.`" in i for i in bad_issues), bad_issues)
                self.assertTrue(
                    any("runs.steps[0].if: disallowed context `matrix.`" in i for i in bad_issues),
                    bad_issues,
                )
                self.assertTrue(
                    any("runs.steps[1].if: disallowed context `needs.`" in i for i in bad_issues),
                    bad_issues,
                )
                self.assertTrue(any("disallowed context `secrets[`" in i for i in bad_issues), bad_issues)
                self.assertEqual(
                    find_composite_action_issues("", prefer_pyyaml=prefer_pyyaml),
                    ["root: manifest must be a YAML mapping"],
                )
                self.assertEqual(find_composite_action_issues(valid_sample, prefer_pyyaml=prefer_pyyaml), [])

        with tempfile.TemporaryDirectory() as tmp:
            tmp_actions = Path(tmp)
            (tmp_actions / "ok").mkdir()
            (tmp_actions / "ok" / "action.yml").write_text(valid_sample, encoding="utf-8")
            (tmp_actions / "broken").mkdir()
            (tmp_actions / "broken" / "action.yaml").write_text(
                "name: Broken\ndescription: ${{ vars.X }}\nruns:\n  using: composite\n  steps: []\n",
                encoding="utf-8",
            )
            dir_errors = audit_composite_actions_dir(tmp_actions)
            self.assertTrue(all(err.startswith("broken/action.yaml: ") for err in dir_errors), dir_errors)
            self.assertGreaterEqual(len(dir_errors), 2)

        actions_dir = config.REPO_ROOT / ".github" / "actions"
        self.assertGreaterEqual(len(list(actions_dir.glob("*/action.yml"))), 5)
        self.assertEqual(audit_composite_actions_dir(actions_dir), [])

        upload_doc = parse_yaml_mapping(
            (actions_dir / "upload-bdd-artifacts" / "action.yml").read_text(encoding="utf-8")
        )
        self.assertIsInstance(upload_doc, dict)
        assert isinstance(upload_doc, dict)
        self.assertIs(upload_doc["inputs"]["label"]["required"], True)
        self.assertIs(upload_doc["inputs"]["job-status"]["required"], True)

        steps = upload_doc["runs"]["steps"]
        self.assertEqual(len(steps), 2)
        videos_step, traces_step = steps

        self.assertEqual(normalize_step_if(videos_step["if"]), "always()")
        self.assertEqual(videos_step["with"]["if-no-files-found"], "error")
        self.assertIn("tests/bdd/ci-artifacts/videos", videos_step["with"]["path"])
        self.assertIn("tests/bdd/ci-artifacts/review.html", videos_step["with"]["path"])

        traces_cond = normalize_step_if(traces_step["if"])
        self.assertRegex(
            traces_cond,
            r"""^(?:always\(\)\s*&&\s*inputs\.job-status\s*==\s*['"]failure['"]|"""
            r"""inputs\.job-status\s*==\s*['"]failure['"]\s*&&\s*always\(\))$""",
        )
        self.assertEqual(traces_step["with"]["if-no-files-found"], "ignore")
        self.assertIn("tests/bdd/ci-artifacts/traces", traces_step["with"]["path"])


if __name__ == "__main__":
    unittest.main()
