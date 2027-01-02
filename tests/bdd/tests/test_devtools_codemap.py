"""Unit tests for Draki v0.3.0 IPC/TCP transports, StateApi.inspect, and sidecar CodeMap symbolization."""

from __future__ import annotations

import json
import tempfile
import unittest
from pathlib import Path

from _fake_devtools import FAKE_BUILD_ID_HEX, FakeDevToolsHarness
from spark_bdd.devtools_client import (
    DevToolsClient,
    DevToolsCodeMapError,
    DevToolsCodeMapMismatchError,
    normalize_windows_pipe_name,
    symbolize_inspect_response,
)


class DevToolsInspectAndCodeMapTests(unittest.TestCase):
    def test_ipc_and_tcp_transports_inspect_and_offline_codemap_symbolization(self) -> None:
        for transport in ("auto", "tcp"):
            with (
                self.subTest(transport=transport),
                FakeDevToolsHarness(transport=transport) as fake,
                tempfile.TemporaryDirectory() as tmp,
                DevToolsClient(fake.endpoint) as client,
            ):
                health = client.health()
                self.assertTrue(health["ok"])
                self.assertEqual(health["build_id_hex"], FAKE_BUILD_ID_HEX)
                self.assertEqual(client.diagnostics()["jank_frames"], 0)
                self.assertEqual(client.snapshot()["current_url"], "/")

                raw_inspect = client.inspect()
                self.assertFalse(raw_inspect.symbolized)
                self.assertEqual(raw_inspect.codemap_status, "none")

                codemap_path = Path(tmp) / "spark.draki-codemap.json"
                codemap_path.write_text(
                    json.dumps(
                        {
                            "version": 1,
                            "engine": "gpui",
                            "buildId": FAKE_BUILD_ID_HEX,
                            "nodes": [
                                {
                                    "uid": 101,
                                    "id": "page:Home#shell",
                                    "tag": "GpuiGlass",
                                    "source": {"file": "app/page.tsx", "line": 42, "col": 5},
                                    "componentStack": ["LauncherPage"],
                                }
                            ],
                        }
                    ),
                    encoding="utf-8",
                )
                symbolized = symbolize_inspect_response(raw_inspect, codemap_path, strict=True)
                self.assertTrue(symbolized.symbolized)
                self.assertEqual(symbolized.codemap_status, "loaded")
                shell = next(node for node in symbolized.nodes if node.uid == 101)
                self.assertEqual(shell.node_id, "page:Home#shell")
                self.assertEqual(shell.component_stack, ("LauncherPage",))
                assert shell.source is not None
                self.assertEqual((shell.source.file, shell.source.line), ("app/page.tsx", 42))

                mismatch = symbolize_inspect_response(
                    raw_inspect,
                    {"version": 1, "buildId": "deadbeefcafebabe", "nodes": []},
                    strict=False,
                )
                self.assertFalse(mismatch.symbolized)
                self.assertEqual(mismatch.codemap_status, "build_id_mismatch")
                self.assertIn("build_id mismatch", mismatch.codemap_error or "")

                bad_root = symbolize_inspect_response(raw_inspect, [], strict=False)  # type: ignore[arg-type]
                self.assertFalse(bad_root.symbolized)
                self.assertEqual(bad_root.codemap_status, "error")
                self.assertIn("root must be an object", bad_root.codemap_error or "")

                with self.assertRaisesRegex(DevToolsCodeMapMismatchError, "build_id mismatch") as cm_mismatch:
                    symbolize_inspect_response(
                        raw_inspect,
                        {"version": 1, "buildId": "deadbeefcafebabe", "nodes": []},
                        strict=True,
                    )
                self.assertEqual(cm_mismatch.exception.code, -32005)
                with self.assertRaisesRegex(DevToolsCodeMapError, "root must be an object") as cm_err:
                    symbolize_inspect_response(raw_inspect, [], strict=True)  # type: ignore[arg-type]
                self.assertNotIsInstance(cm_err.exception, DevToolsCodeMapMismatchError)
                self.assertEqual(cm_err.exception.code, -32004)

    def test_windows_pipe_name_normalization(self) -> None:
        self.assertEqual(normalize_windows_pipe_name("spark-bdd-123"), r"\\.\pipe\spark-bdd-123")
        self.assertEqual(normalize_windows_pipe_name("dir/sub:1"), r"\\.\pipe\dir-sub-1")
        self.assertEqual(normalize_windows_pipe_name(r"\\.\pipe\draki-gpui-1"), r"\\.\pipe\draki-gpui-1")
        for blank in ("   ", r"\\.\pipe\\", "/"):
            with self.assertRaisesRegex(ValueError, "empty windows named pipe name"):
                normalize_windows_pipe_name(blank)


if __name__ == "__main__":
    unittest.main()
