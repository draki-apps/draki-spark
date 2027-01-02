"""Low-level NDJSON JSON-RPC 2.0 transport over local IPC (`ipc://`) and TCP (`tcp://`)."""

from __future__ import annotations

import json
import os
import socket
import sys
import threading
import time
from typing import Any

from ._devtools_types import (
    ERR_CODEMAP_ERROR,
    ERR_CODEMAP_MISMATCH,
    ERR_EXPORT_FAILED,
    ERR_WINDOW_NOT_FOUND,
    DevToolsCodeMapError,
    DevToolsCodeMapMismatchError,
    DevToolsError,
    DevToolsExportError,
    DevToolsWindowNotFoundError,
)


def _peek_named_pipe_available(fd: int) -> int:
    """Return bytes ready to read on a Windows named-pipe fd via `kernel32.PeekNamedPipe`."""
    import ctypes
    import msvcrt
    from ctypes import wintypes

    kernel32 = ctypes.WinDLL("kernel32", use_last_error=True)
    kernel32.PeekNamedPipe.argtypes = [
        wintypes.HANDLE,
        wintypes.LPVOID,
        wintypes.DWORD,
        wintypes.LPDWORD,
        wintypes.LPDWORD,
        wintypes.LPDWORD,
    ]
    kernel32.PeekNamedPipe.restype = wintypes.BOOL
    handle = wintypes.HANDLE(msvcrt.get_osfhandle(fd))
    available = wintypes.DWORD(0)
    if not kernel32.PeekNamedPipe(handle, None, 0, None, ctypes.byref(available), None):
        raise ctypes.WinError(ctypes.get_last_error())
    return int(available.value)


def normalize_windows_pipe_name(raw: str) -> str:
    """Normalize an `ipc://` target into a Windows named pipe path (`\\\\.\\pipe\\...`)."""
    trimmed = raw.strip()
    prefix = "\\\\.\\pipe\\"
    if trimmed.lower().startswith(prefix):
        suffix = trimmed[len(prefix) :].strip("\\/")
        if not suffix:
            raise ValueError("empty windows named pipe name")
        return f"{prefix}{suffix}"
    cleaned = trimmed.strip("\\/")
    if not cleaned:
        raise ValueError("empty windows named pipe name")
    sanitized = "".join("-" if ch in ("\\", "/", ":") else ch for ch in cleaned)
    return f"{prefix}{sanitized}"


class JsonRpcTransport:
    """Thread-safe line-delimited JSON-RPC 2.0 transport over Unix socket, Named Pipe, or TCP."""

    def __init__(self, endpoint: str, *, timeout: float = 5.0) -> None:
        self.endpoint = endpoint.strip()
        self.timeout = timeout
        self._lock = threading.Lock()
        self._next_id = 1
        self._sock: socket.socket | None = None
        self._pipe_fd: int | None = None
        self._rx_buf = bytearray()

    def close(self) -> None:
        with self._lock:
            self._reset()

    def _reset(self) -> None:
        if self._sock is not None:
            try:
                self._sock.close()
            except OSError:
                pass
            self._sock = None
        if self._pipe_fd is not None:
            try:
                os.close(self._pipe_fd)
            except OSError:
                pass
            self._pipe_fd = None
        self._rx_buf.clear()

    def _ensure_connected(self, timeout: float) -> None:
        if self._sock is not None or self._pipe_fd is not None:
            if self._sock is not None:
                self._sock.settimeout(timeout)
            return
        if self.endpoint.startswith("ipc://"):
            target = self.endpoint[len("ipc://") :]
            if sys.platform == "win32":
                pipe_name = normalize_windows_pipe_name(target)
                deadline = time.monotonic() + timeout
                while True:
                    try:
                        self._pipe_fd = os.open(pipe_name, os.O_RDWR | os.O_BINARY)
                        return
                    except OSError:
                        if time.monotonic() >= deadline:
                            raise
                        time.sleep(0.01)
            sock = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
            sock.settimeout(timeout)
            try:
                sock.connect(target)
            except OSError:
                sock.close()
                raise
            self._sock = sock
            return
        if self.endpoint.startswith("tcp://"):
            addr = self.endpoint[len("tcp://") :]
            host, sep, port_str = addr.rpartition(":")
            if not sep:
                raise DevToolsError(f"Invalid TCP DevTools endpoint: {self.endpoint!r}")
            host = host.strip("[]") or "127.0.0.1"
            sock = socket.create_connection((host, int(port_str)), timeout=timeout)
            sock.settimeout(timeout)
            self._sock = sock
            return
        raise DevToolsError(f"Unsupported DevTools endpoint scheme: {self.endpoint!r}")

    def _send_all(self, data: bytes) -> None:
        if self._sock is not None:
            self._sock.sendall(data)
            return
        if self._pipe_fd is not None:
            view = memoryview(data)
            sent = 0
            while sent < len(data):
                written = os.write(self._pipe_fd, view[sent:])
                if written <= 0:
                    raise DevToolsError("Short write to Windows named pipe")
                sent += written
            return
        raise DevToolsError("DevTools transport is not connected")

    def _read_pipe_chunk(self, deadline: float) -> bytes:
        assert self._pipe_fd is not None
        if sys.platform != "win32":
            return os.read(self._pipe_fd, 65536)
        while True:
            try:
                available = _peek_named_pipe_available(self._pipe_fd)
            except OSError as exc:
                raise EOFError(f"DevTools named pipe closed: {exc}") from exc
            if available > 0:
                return os.read(self._pipe_fd, min(available, 65536))
            if time.monotonic() >= deadline:
                raise TimeoutError(f"Timed out waiting for DevTools response on {self.endpoint}")
            time.sleep(0.005)

    def _read_line(self, timeout: float) -> bytes:
        deadline = time.monotonic() + timeout
        while True:
            nl = self._rx_buf.find(b"\n")
            if nl != -1:
                line = bytes(self._rx_buf[:nl])
                del self._rx_buf[: nl + 1]
                return line
            remaining = deadline - time.monotonic()
            if remaining <= 0:
                raise TimeoutError(f"Timed out waiting for DevTools response on {self.endpoint}")
            if self._sock is not None:
                self._sock.settimeout(remaining)
                chunk = self._sock.recv(65536)
            elif self._pipe_fd is not None:
                chunk = self._read_pipe_chunk(deadline)
            else:
                raise DevToolsError("DevTools transport is not connected")
            if not chunk:
                raise EOFError("DevTools IPC peer closed connection")
            self._rx_buf.extend(chunk)

    def call(
        self,
        method: str,
        params: dict[str, Any] | None = None,
        *,
        timeout: float | None = None,
    ) -> Any:
        eff_timeout = self.timeout if timeout is None else timeout
        with self._lock:
            req_id = self._next_id
            self._next_id += 1
            frame = (
                json.dumps(
                    {"jsonrpc": "2.0", "id": req_id, "method": method, "params": params or {}},
                    separators=(",", ":"),
                ).encode("utf-8")
                + b"\n"
            )
            for attempt in range(2):
                try:
                    self._ensure_connected(eff_timeout)
                    self._send_all(frame)
                    raw_line = self._read_line(eff_timeout)
                    break
                except (OSError, EOFError) as exc:
                    self._reset()
                    if attempt == 1 or isinstance(exc, TimeoutError):
                        raise DevToolsError(
                            f"DevTools RPC `{method}` transport error on {self.endpoint}: {exc}"
                        ) from exc
        try:
            resp = json.loads(raw_line.decode("utf-8"))
        except Exception as exc:
            raise DevToolsError(f"Invalid JSON-RPC response for `{method}`: {exc}") from exc
        if not isinstance(resp, dict):
            raise DevToolsError(f"Malformed JSON-RPC response for `{method}`: {resp!r}")
        if resp.get("error") is not None:
            err_obj = resp["error"]
            code = int(err_obj.get("code", -32603))
            message = str(err_obj.get("message", "unknown rpc error"))
            if code == ERR_WINDOW_NOT_FOUND:
                raise DevToolsWindowNotFoundError(message, code=code)
            if code == ERR_EXPORT_FAILED:
                raise DevToolsExportError(message, code=code)
            if code == ERR_CODEMAP_MISMATCH:
                raise DevToolsCodeMapMismatchError(message, code=code)
            if code == ERR_CODEMAP_ERROR:
                raise DevToolsCodeMapError(message, code=code)
            raise DevToolsError(f"DevTools RPC `{method}` error ({code}): {message}", code=code)
        result = resp.get("result")
        return result["return"] if isinstance(result, dict) and "return" in result else result
