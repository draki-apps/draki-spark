"""Regression tests for GitHub Actions workflow runner pools, single-hop BDD DAGs, and release deduplication."""

from __future__ import annotations

import os
import stat
import subprocess
import tempfile
import unittest
from pathlib import Path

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

                for apt_step_job in ("build-bdd-host", "bddtest-shard"):
                    apt_steps = [
                        s for s in bdd_jobs[apt_step_job]["steps"] if "Install Linux" in str(s.get("name", ""))
                    ]
                    self.assertEqual(len(apt_steps), 1, apt_step_job)
                    self.assertIn("scripts/ci-apt-install.sh", str(apt_steps[0]["run"]))
                    self.assertNotIn("sudo apt-get", str(apt_steps[0]["run"]))

                xvfb_step = next(
                    s for s in bdd_jobs["bddtest-shard"]["steps"] if s.get("name") == "Run BDD shard under Xvfb"
                )
                self.assertIn("tests/bdd/docker/xvfb-run-bdd.sh", str(xvfb_step["run"]))

    def test_xvfb_wrapper_preserves_exit_trap_and_detaches_daemon_stdio(self) -> None:
        raw_wrapper = (config.BDD_ROOT / "docker" / "xvfb-run-bdd.sh").read_text(encoding="utf-8")
        lines = [line.strip() for line in raw_wrapper.splitlines() if not line.lstrip().startswith("#")]
        wrapper = "\n".join(lines)
        self.assertIn("trap cleanup EXIT INT TERM", wrapper)
        self.assertNotIn('exec "$@"', wrapper)
        self.assertNotIn("exec bash", wrapper)
        self.assertIn('export WINIT_UNIX_BACKEND="${WINIT_UNIX_BACKEND:-x11}"', wrapper)
        for bg_prefix in ("Xvfb ", "dunst ", "openbox "):
            bg_lines = [ln for ln in lines if ln.startswith(bg_prefix)]
            self.assertEqual(len(bg_lines), 1, bg_prefix)
            self.assertIn("</dev/null", bg_lines[0])
            self.assertIn("2>&1 &", bg_lines[0])
        dbus_lines = [ln for ln in lines if "dbus-launch " in ln]
        self.assertEqual(len(dbus_lines), 1)
        self.assertIn("</dev/null", dbus_lines[0])
        self.assertIn("2>/tmp/dbus-launch.log", dbus_lines[0])

    @unittest.skipIf(os.name == "nt", "POSIX shell script failover test")
    def test_ci_apt_install_recovers_from_throttled_azure_ubuntu_mirror(self) -> None:
        script = config.REPO_ROOT / "scripts" / "ci-apt-install.sh"
        self.assertTrue(script.is_file())
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            fake_bin = root / "bin"
            fake_bin.mkdir()
            mirrors = root / "apt-mirrors.txt"
            initial_mirrors = (
                "http://azure.archive.ubuntu.com/ubuntu/\tpriority:1\n"
                "https://archive.ubuntu.com/ubuntu/\tpriority:2\n"
            )
            mirrors.write_text(initial_mirrors, encoding="utf-8")
            sources_dir = root / "sources.list.d"
            sources_dir.mkdir()
            ubuntu_sources = sources_dir / "ubuntu.sources"
            ubuntu_sources.write_text(
                "Types: deb\nURIs: http://azure.archive.ubuntu.com/ubuntu/\nSuites: noble\n",
                encoding="utf-8",
            )
            calls_log = root / "apt-calls.log"

            fake_timeout = fake_bin / "timeout"
            fake_timeout.write_text(
                "#!/usr/bin/env python3\n"
                "import os, signal, subprocess, sys\n"
                "args = sys.argv[1:]\n"
                "while args and args[0].startswith('--'):\n"
                "    args.pop(0)\n"
                "limit = float(args[0])\n"
                "proc = subprocess.Popen(args[1:], start_new_session=True)\n"
                "try:\n"
                "    sys.exit(proc.wait(timeout=limit))\n"
                "except subprocess.TimeoutExpired:\n"
                "    os.killpg(proc.pid, signal.SIGKILL)\n"
                "    proc.wait()\n"
                "    sys.exit(124)\n",
                encoding="utf-8",
            )
            fake_timeout.chmod(fake_timeout.stat().st_mode | stat.S_IEXEC)

            fake_apt = fake_bin / "apt-get"
            fake_apt.write_text(
                "#!/usr/bin/env python3\n"
                "import os, pathlib, sys, time\n"
                "mirrors = pathlib.Path(os.environ['FAKE_MIRRORS']).read_text(encoding='utf-8')\n"
                "always_hang = os.environ.get('FAKE_ALWAYS_HANG') == '1'\n"
                "log = pathlib.Path(os.environ['FAKE_APT_LOG'])\n"
                "with log.open('a', encoding='utf-8') as fh:\n"
                "    fh.write(' '.join(sys.argv[1:]) + '\\n')\n"
                "if '--download-only' in sys.argv and (always_hang or 'azure.archive.ubuntu.com' in mirrors):\n"
                "    time.sleep(5.0)\n"
                "sys.exit(0)\n",
                encoding="utf-8",
            )
            fake_apt.chmod(fake_apt.stat().st_mode | stat.S_IEXEC)

            base_env = dict(os.environ)
            base_env.update(
                {
                    "PATH": f"{fake_bin}{os.pathsep}{base_env.get('PATH', '')}",
                    "SPARK_APT_SUDO": "",
                    "SPARK_APT_UPDATE_TIMEOUT": "2",
                    "SPARK_APT_DOWNLOAD_TIMEOUT": "0.2",
                    "SPARK_APT_MIRRORS_FILE": str(mirrors),
                    "SPARK_APT_SOURCES_LIST": str(root / "sources.list"),
                    "SPARK_APT_SOURCES_DIR": str(sources_dir),
                    "FAKE_MIRRORS": str(mirrors),
                    "FAKE_APT_LOG": str(calls_log),
                }
            )
            completed = subprocess.run(
                ["bash", str(script), "xvfb", "ffmpeg", "fonts-noto-cjk"],
                env=base_env,
                capture_output=True,
                text=True,
                timeout=10.0,
                check=False,
            )
            self.assertEqual(completed.returncode, 0, completed.stderr)
            self.assertNotIn("azure.archive.ubuntu.com", mirrors.read_text(encoding="utf-8"))
            self.assertIn("mirrors.edge.kernel.org", mirrors.read_text(encoding="utf-8"))
            rewritten_sources = ubuntu_sources.read_text(encoding="utf-8")
            self.assertIn("URIs: https://mirrors.edge.kernel.org/ubuntu/", rewritten_sources)
            self.assertIn("Suites: noble", rewritten_sources)
            invocations = calls_log.read_text(encoding="utf-8").splitlines()
            self.assertGreaterEqual(len(invocations), 4, invocations)
            self.assertNotIn("--download-only", invocations[-1])
            self.assertIn("fonts-noto-cjk", invocations[-1])

            # Exhaustion path: all 3 download attempts time out -> tier-2 fallback & non-zero exit without unpack.
            mirrors.write_text(initial_mirrors, encoding="utf-8")
            calls_log.unlink()
            fail_env = dict(base_env, FAKE_ALWAYS_HANG="1")
            failed = subprocess.run(
                ["bash", str(script), "xvfb"],
                env=fail_env,
                capture_output=True,
                text=True,
                timeout=10.0,
                check=False,
            )
            self.assertEqual(failed.returncode, 1)
            self.assertIn("http://archive.ubuntu.com/ubuntu/\tpriority:1", mirrors.read_text(encoding="utf-8"))
            fail_calls = calls_log.read_text(encoding="utf-8").splitlines()
            self.assertTrue(
                all("update" in call or "--download-only" in call for call in fail_calls),
                fail_calls,
            )


if __name__ == "__main__":
    unittest.main()
