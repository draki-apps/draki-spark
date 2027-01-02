"""Regression tests for GitHub Actions workflow runner pools, single-hop BDD DAGs, and release deduplication."""

from __future__ import annotations

import unittest

from spark_bdd import config
from spark_bdd.ci_manifest_audit import normalize_step_if, parse_yaml_mapping


def _as_needs_list(raw_needs: object) -> list[str]:
    if isinstance(raw_needs, list):
        return [str(item) for item in raw_needs]
    if isinstance(raw_needs, str):
        stripped = raw_needs.strip()
        if stripped.startswith("[") and stripped.endswith("]"):
            return [part.strip().strip("'\"") for part in stripped[1:-1].split(",") if part.strip()]
        return [stripped] if stripped else []
    return []


class CiWorkflowTests(unittest.TestCase):
    def test_workflows_use_current_runners_single_hop_bdd_and_deduped_release_publish(self) -> None:
        workflows_dir = config.REPO_ROOT / ".github" / "workflows"
        actions_dir = config.REPO_ROOT / ".github" / "actions"
        workflow_files = sorted({*workflows_dir.glob("*.yml"), *workflows_dir.glob("*.yaml")})
        self.assertGreaterEqual(len(workflow_files), 7)
        raw_workflows = {wf.name: wf.read_text(encoding="utf-8") for wf in workflow_files}
        stage_raw = (actions_dir / "stage-bdd-runner" / "action.yml").read_text(encoding="utf-8")
        allowed_runners = {"ubuntu-24.04", "ubuntu-latest", "macos-latest", "windows-latest"}

        for prefer_pyyaml in (True, False):
            with self.subTest(prefer_pyyaml=prefer_pyyaml):
                docs: dict[str, dict[object, object]] = {}
                for wf_name, raw_text in raw_workflows.items():
                    parsed = parse_yaml_mapping(raw_text, prefer_pyyaml=prefer_pyyaml)
                    self.assertIsInstance(parsed, dict, wf_name)
                    assert isinstance(parsed, dict)
                    docs[wf_name] = parsed
                    jobs = parsed.get("jobs")
                    self.assertIsInstance(jobs, dict, wf_name)
                    assert isinstance(jobs, dict)
                    for job_id, job_cfg in jobs.items():
                        self.assertIsInstance(job_cfg, dict, f"{wf_name}:{job_id}")
                        assert isinstance(job_cfg, dict)
                        if "uses" in job_cfg and "runs-on" not in job_cfg:
                            continue
                        runs_on = job_cfg.get("runs-on")
                        if runs_on == "${{ matrix.os }}":
                            matrix = job_cfg["strategy"]["matrix"]  # type: ignore[index]
                            matrix_oses = (
                                list(matrix["os"])
                                if "os" in matrix
                                else [entry["os"] for entry in matrix["include"]]
                            )
                            self.assertEqual(matrix_oses, ["ubuntu-24.04", "macos-latest", "windows-latest"])
                        else:
                            self.assertIn(runs_on, allowed_runners, f"{wf_name}:{job_id}")

                stage_doc = parse_yaml_mapping(stage_raw, prefer_pyyaml=prefer_pyyaml)
                self.assertIsInstance(stage_doc, dict)
                assert isinstance(stage_doc, dict)

                bdd_jobs = docs["check-bddtest.yml"]["jobs"]  # type: ignore[assignment]
                assert isinstance(bdd_jobs, dict)
                self.assertEqual(bdd_jobs["build-bdd-host"]["runs-on"], "ubuntu-24.04")
                self.assertEqual(bdd_jobs["bddtest-macos"]["runs-on"], "macos-latest")
                self.assertEqual(bdd_jobs["bddtest-windows"]["runs-on"], "windows-latest")
                self.assertEqual(
                    _as_needs_list(bdd_jobs["bddtest-shard"]["needs"]),
                    ["build-wasm-plugins", "build-bdd-host"],
                )
                linux_stage = next(
                    s
                    for s in bdd_jobs["bddtest-shard"]["steps"]
                    if s.get("uses") == "./.github/actions/stage-bdd-runner"
                )
                self.assertEqual(linux_stage["with"]["host-artifact"], "bdd-host-linux")
                for native_job in ("bddtest-macos", "bddtest-windows"):
                    self.assertEqual(_as_needs_list(bdd_jobs[native_job]["needs"]), ["build-wasm-plugins"])
                    native_stage = next(
                        s
                        for s in bdd_jobs[native_job]["steps"]
                        if s.get("uses") == "./.github/actions/stage-bdd-runner"
                    )
                    self.assertNotIn("host-artifact", native_stage.get("with", {}))

                host_input = stage_doc["inputs"]["host-artifact"]
                self.assertIs(host_input["required"], False)
                self.assertEqual(host_input["default"], "")
                dl_step = next(s for s in stage_doc["runs"]["steps"] if s.get("name") == "Download DevTools host")
                self.assertEqual(normalize_step_if(dl_step["if"]), "inputs.host-artifact != ''")

                rp_doc = docs["release-please.yml"]
                rp_job = rp_doc["jobs"]["release-please"]  # type: ignore[index]
                self.assertEqual(
                    rp_job["outputs"]["fallback_publish"],
                    "${{ steps.dispatch-mode.outputs.fallback_publish }}",
                )
                dispatch_step = next(s for s in rp_job["steps"] if s.get("id") == "dispatch-mode")
                self.assertEqual(
                    dispatch_step["env"]["RELEASE_PLEASE_TOKEN"],
                    "${{ secrets.RELEASE_PLEASE_TOKEN }}",
                )
                self.assertIn('echo "fallback_publish=false" >> "$GITHUB_OUTPUT"', dispatch_step["run"])
                self.assertIn('echo "fallback_publish=true" >> "$GITHUB_OUTPUT"', dispatch_step["run"])

                pub_call = rp_doc["jobs"]["publish-release"]  # type: ignore[index]
                self.assertEqual(pub_call["uses"], "./.github/workflows/publish-release.yml")
                self.assertEqual(
                    normalize_step_if(str(pub_call["if"])),
                    "needs.release-please.outputs.releases_created == 'true' && "
                    "needs.release-please.outputs.fallback_publish == 'true'",
                )

                pub_doc = docs["publish-release.yml"]
                pub_on = pub_doc.get("on") or pub_doc.get(True)
                self.assertIsInstance(pub_on, dict)
                assert isinstance(pub_on, dict)
                self.assertIn("v*", str(pub_on["push"]["tags"]))  # type: ignore[index]
                self.assertIn("workflow_call", pub_on)
                self.assertEqual(
                    pub_doc["concurrency"]["group"],  # type: ignore[index]
                    "publish-release-${{ inputs.release_tag || github.ref_name }}",
                )


if __name__ == "__main__":
    unittest.main()
