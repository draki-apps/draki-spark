"""Shared Spark process lifecycle, DevTools IPC endpoint setup, health probing, and recording export."""

from __future__ import annotations

import os
import shutil
import signal
import socket
import subprocess
import sys
import tempfile
import time
import uuid
from dataclasses import dataclass
from pathlib import Path
from typing import Any

from spark_bdd import config
from spark_bdd.devtools_client import DevToolsClient


@dataclass
class RecordingMetrics:
    """Counters and output paths returned when a DevTools recording finishes."""

    frame_count: int = 0
    click_count: int = 0
    event_count: int = 0
    duration_ms: int = 0
    video_path: Path | None = None
    trace_path: Path | None = None


def free_port() -> int:
    """Allocate an ephemeral free TCP port on loopback (`127.0.0.1:0`)."""
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as sock:
        sock.bind(("127.0.0.1", 0))
        return int(sock.getsockname()[1])


def allocate_ipc_endpoint() -> str:
    """Allocate an owner-only local `ipc://` endpoint within OS socket length limits."""
    token = f"spark-bdd-{os.getpid()}-{uuid.uuid4().hex[:8]}"
    if sys.platform == "win32":
        return f"ipc://{token}"
    dir_name = f"draki-bdd-ipc-{os.getuid()}"
    base_dir = Path(os.environ.get("XDG_RUNTIME_DIR") or tempfile.gettempdir())
    candidate = base_dir / dir_name
    if len(str(candidate)) > 56:
        candidate = Path("/tmp") / dir_name
    sock_dir = config.ensure_private_artifacts_dir(candidate)
    return f"ipc://{sock_dir / f'{token}.sock'}"


def resolve_default_codemap_path() -> Path | None:
    """Locate `.draki/gpui/spark.draki-codemap.json` when emitted by `--devtools` codegen."""
    candidate = config.REPO_ROOT / ".draki" / "gpui" / "spark.draki-codemap.json"
    return candidate.resolve() if candidate.is_file() else None


def x11_screen_size() -> str:
    """Parse `WxH` from `DRAKI_BDD_SCREEN` (e.g. `1360x900x24` -> `1360x900`)."""
    raw = os.environ.get("DRAKI_BDD_SCREEN", "1360x900x24").strip()
    parts = [part for part in raw.lower().split("x") if part.isdigit()]
    if len(parts) >= 2:
        return f"{parts[0]}x{parts[1]}"
    return "1360x900"


def build_spark_env(
    *,
    endpoint: str | None = None,
    port: int | None = None,
    config_dir: Path,
    data_dir: Path,
    fixture_path: Path | None = None,
    record: bool = True,
    extra_env: dict[str, str] | None = None,
) -> dict[str, str]:
    """Assemble the isolated environment for launching `spark` under Draki v0.3.0 DevTools."""
    export_dir = config.ensure_private_artifacts_dir(config.resolve_artifacts_dir())
    if endpoint:
        resolved_endpoint = endpoint
    elif port is not None:
        resolved_endpoint = f"tcp://127.0.0.1:{port}"
    else:
        resolved_endpoint = allocate_ipc_endpoint()
    env = dict(os.environ)
    env.update(
        {
            "SPARK_HEADLESS_TEST": "1",
            "DRAKI_DEVTOOLS": "1",
            "DRAKI_DEVTOOLS_CONTROL": "1",
            "DRAKI_DEVTOOLS_ENDPOINT": resolved_endpoint,
            "DRAKI_DEVTOOLS_RECORD": "1" if record else "0",
            "DRAKI_DEVTOOLS_RECORD_FPS": str(config.RECORD_FPS),
            "DRAKI_DEVTOOLS_OVERLAY": "1",
            "DRAKI_DEVTOOLS_EXPORT_DIR": str(export_dir),
            "SPARK_CONFIG_DIR": str(config_dir),
            "SPARK_DATA_DIR": str(data_dir),
        }
    )
    if resolved_endpoint.startswith("tcp://"):
        env["DRAKI_DEVTOOLS_ALLOW_LOOPBACK_TCP"] = "1"
    if not env.get("DRAKI_CODEMAP", "").strip():
        codemap = resolve_default_codemap_path()
        if codemap is not None:
            env["DRAKI_CODEMAP"] = str(codemap)
    if fixture_path is not None:
        env["SPARK_BDD_FIXTURE"] = str(fixture_path)
    else:
        env.pop("SPARK_BDD_FIXTURE", None)
    if extra_env:
        env.update(extra_env)
    return env


def spawn_spark_process(
    binary: Path,
    *,
    env: dict[str, str],
    log_path: Path | None,
) -> tuple[subprocess.Popen[bytes], Any]:
    """Spawn `spark` in its own process group so teardown never leaks child processes."""
    if not binary.is_file():
        raise FileNotFoundError(f"spark binary not found at {binary}. Compile it before GUI scenarios.")
    log_handle: Any = None
    if log_path is not None:
        log_path.parent.mkdir(parents=True, exist_ok=True)
        log_handle = log_path.open("wb")
        output: Any = log_handle
    else:
        output = subprocess.DEVNULL
    popen_kwargs: dict[str, Any] = {
        "env": env,
        "stdout": output,
        "stderr": subprocess.STDOUT,
    }
    if sys.platform == "win32":
        popen_kwargs["creationflags"] = getattr(subprocess, "CREATE_NEW_PROCESS_GROUP", 0)
    else:
        popen_kwargs["start_new_session"] = True
    proc = subprocess.Popen([str(binary)], **popen_kwargs)
    return proc, log_handle


def terminate_process(proc: subprocess.Popen[bytes] | None) -> None:
    """Gracefully terminate `proc` (SIGTERM -> wait 5s -> SIGKILL -> wait 3s)."""
    if proc is None or proc.poll() is not None:
        return
    try:
        if sys.platform == "win32":
            proc.terminate()
        else:
            os.killpg(proc.pid, signal.SIGTERM)
    except ProcessLookupError:
        return
    try:
        proc.wait(timeout=5)
    except subprocess.TimeoutExpired:
        try:
            if sys.platform == "win32":
                proc.kill()
            else:
                os.killpg(proc.pid, signal.SIGKILL)
        except ProcessLookupError:
            return
        proc.wait(timeout=3)


def wait_for_devtools_health(
    client: DevToolsClient,
    *,
    endpoint: str = "",
    port: int = 0,
    timeout: float,
    ensure_alive: Any,
) -> None:
    """Poll `StateApi.health` until the DevTools JSON-RPC server answers `ok: true`."""
    target = endpoint or client.endpoint or f"port {port}"
    deadline = time.monotonic() + timeout
    last_error: Exception | None = None
    while time.monotonic() < deadline:
        ensure_alive()
        try:
            payload = client.health()
            if payload.get("ok") is True:
                return
        except Exception as exc:
            last_error = exc
        time.sleep(0.1)
    raise AssertionError(f"DevTools health at {target} was not ready: {last_error}")


def export_devtools_recording(
    client: DevToolsClient | None,
    *,
    is_running: bool,
    video_path: Path,
    trace_path: Path,
    fallback_video: Path | None = None,
) -> RecordingMetrics:
    """Stop DevTools recording and export `.draki-trace.json` and `.mp4`."""
    metrics = RecordingMetrics()
    if client is not None and is_running:
        time.sleep(0.35)
        try:
            snapshot = client.command({"type": "record_stop"})
            recorder = snapshot.get("recorder", {})
            metrics.frame_count = int(recorder.get("frame_count", 0))
            metrics.click_count = int(recorder.get("click_count", 0))
            metrics.event_count = int(recorder.get("event_count", 0))
            metrics.duration_ms = int(recorder.get("duration_ms", 0))
        except Exception as exc:
            print(f"[spark-bdd] record_stop warning: {exc}")
        trace_path.parent.mkdir(parents=True, exist_ok=True)
        resolved_trace = trace_path.parent.resolve() / trace_path.name
        try:
            client.export_recording(fmt="trace", path=resolved_trace, draw_cursor=True)
            if resolved_trace.is_file() and resolved_trace.stat().st_size > 0:
                metrics.trace_path = trace_path
        except Exception as exc:
            print(f"[spark-bdd] trace export warning: {exc}")
        if metrics.frame_count > 0:
            video_path.parent.mkdir(parents=True, exist_ok=True)
            resolved_video = video_path.parent.resolve() / video_path.name
            try:
                client.export_recording(fmt="mp4", path=resolved_video, draw_cursor=True)
                if resolved_video.is_file() and resolved_video.stat().st_size > 0:
                    metrics.video_path = video_path
            except Exception as exc:
                print(f"[spark-bdd] mp4 export warning: {exc}")
    if metrics.video_path is None and fallback_video is not None:
        if fallback_video.is_file() and fallback_video.stat().st_size > 0:
            video_path.parent.mkdir(parents=True, exist_ok=True)
            if fallback_video.resolve() != video_path.resolve():
                shutil.move(str(fallback_video), video_path)
            metrics.video_path = video_path
    return metrics


class X11FallbackRecorder:
    """Optional Linux Xvfb `ffmpeg x11grab` backup when DevTools frame capture produces 0 frames."""

    def __init__(self) -> None:
        self._proc: subprocess.Popen[bytes] | None = None
        self._path: Path | None = None

    def start(self, session_tag: int | str = 0) -> None:
        if not sys.platform.startswith("linux") or not os.environ.get("DISPLAY"):
            return
        if shutil.which("ffmpeg") is None:
            return
        tag = str(session_tag) if session_tag else uuid.uuid4().hex[:8]
        path = config.resolve_artifacts_dir() / "videos" / f"x11grab-{tag}.mp4"
        path.parent.mkdir(parents=True, exist_ok=True)
        display = os.environ.get("DISPLAY", ":99")
        command = [
            "ffmpeg",
            "-y",
            "-loglevel",
            "error",
            "-f",
            "x11grab",
            "-framerate",
            str(config.RECORD_FPS),
            "-video_size",
            x11_screen_size(),
            "-i",
            display,
            "-pix_fmt",
            "yuv420p",
            str(path),
        ]
        self._proc = subprocess.Popen(
            command,
            stdin=subprocess.PIPE,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
        )
        self._path = path

    def finish(self, *, discard: bool = False) -> Path | None:
        proc = self._proc
        path = self._path
        self._proc = None
        self._path = None
        if proc is not None and proc.poll() is None:
            if proc.stdin is not None:
                try:
                    proc.stdin.write(b"q")
                    proc.stdin.close()
                except Exception:
                    proc.send_signal(signal.SIGINT)
            try:
                proc.wait(timeout=8)
            except subprocess.TimeoutExpired:
                proc.kill()
                proc.wait(timeout=3)
        if discard and path is not None and path.exists():
            path.unlink()
            return None
        return path
