"""Thread-safe ephemeral local HTTP + in-memory WebDAV mock server for BDD scenarios."""

from __future__ import annotations

import base64
import hashlib
import json
import threading
from dataclasses import dataclass
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from typing import Any, Callable
from urllib.parse import urlsplit

RouteHandler = Callable[["RecordedRequest"], tuple[int, dict[str, str], bytes]]


@dataclass(frozen=True)
class RecordedRequest:
    """Immutable snapshot of one HTTP request observed by `MockHttpServer`."""

    method: str
    path: str
    query: str
    headers: dict[str, str]
    body: bytes


@dataclass
class _WebDavConfig:
    root_prefix: str
    username: str | None
    password: str | None
    collections: set[str]
    files: dict[str, tuple[bytes, str, str]]


class MockHttpServer:
    """Local `127.0.0.1:0` HTTP server supporting programmable JSON routes and in-memory WebDAV."""

    _active: list[MockHttpServer] = []
    _active_lock = threading.Lock()

    def __init__(self) -> None:
        self._lock = threading.Lock()
        self._routes: dict[tuple[str, str], RouteHandler] = {}
        self._requests: list[RecordedRequest] = []
        self._webdav: _WebDavConfig | None = None
        self._httpd: ThreadingHTTPServer | None = None
        self._thread: threading.Thread | None = None
        self.port: int = 0

    @property
    def base_url(self) -> str:
        if self.port == 0:
            raise RuntimeError("MockHttpServer has not been started")
        return f"http://127.0.0.1:{self.port}"

    def url(self, path: str = "/") -> str:
        suffix = path if path.startswith("/") else f"/{path}"
        return f"{self.base_url}{suffix}"

    def __enter__(self) -> MockHttpServer:
        return self.start()

    def __exit__(self, *_exc: object) -> None:
        self.stop()

    def start(self) -> MockHttpServer:
        if self._httpd is not None:
            return self
        server_ref = self

        class _Handler(BaseHTTPRequestHandler):
            protocol_version = "HTTP/1.1"

            def log_message(self, format: str, *args: object) -> None:  # noqa: A002
                del format, args

            def _dispatch(self) -> None:
                length = int(self.headers.get("Content-Length", "0") or "0")
                body = self.rfile.read(length) if length > 0 else b""
                parsed = urlsplit(self.path)
                req = RecordedRequest(
                    method=self.command.upper(),
                    path=parsed.path,
                    query=parsed.query,
                    headers={k.lower(): v for k, v in self.headers.items()},
                    body=body,
                )
                status, headers, payload = server_ref._handle(req)
                self.send_response(status)
                sent_headers = {k.lower(): v for k, v in headers.items()}
                if "content-length" not in sent_headers:
                    self.send_header("Content-Length", str(len(payload)))
                if "connection" not in sent_headers:
                    self.send_header("Connection", "close")
                for key, value in headers.items():
                    self.send_header(key, value)
                self.end_headers()
                if payload and self.command.upper() != "HEAD":
                    self.wfile.write(payload)

            do_GET = _dispatch
            do_POST = _dispatch
            do_PUT = _dispatch
            do_DELETE = _dispatch
            do_HEAD = _dispatch
            do_OPTIONS = _dispatch
            do_MKCOL = _dispatch
            do_PROPFIND = _dispatch

        httpd = ThreadingHTTPServer(("127.0.0.1", 0), _Handler)
        httpd.daemon_threads = True
        self.port = int(httpd.server_address[1])
        self._httpd = httpd
        self._thread = threading.Thread(
            target=httpd.serve_forever,
            kwargs={"poll_interval": 0.05},
            name=f"spark-bdd-mock-http-{self.port}",
            daemon=True,
        )
        self._thread.start()
        with MockHttpServer._active_lock:
            MockHttpServer._active.append(self)
        return self

    def stop(self) -> None:
        httpd = self._httpd
        thread = self._thread
        self._httpd = None
        self._thread = None
        self.port = 0
        if httpd is not None:
            httpd.shutdown()
            httpd.server_close()
        if thread is not None:
            thread.join(timeout=5.0)
        with MockHttpServer._active_lock:
            if self in MockHttpServer._active:
                MockHttpServer._active.remove(self)

    @classmethod
    def stop_all(cls) -> None:
        with cls._active_lock:
            servers = list(cls._active)
        for server in servers:
            server.stop()

    def add_route(self, path: str, handler: RouteHandler, *, method: str = "GET") -> MockHttpServer:
        key = (method.upper(), _norm_path(path))
        with self._lock:
            self._routes[key] = handler
        return self

    def add_json_route(
        self,
        path: str,
        payload: Any,
        *,
        method: str = "GET",
        status: int = 200,
        headers: dict[str, str] | None = None,
    ) -> MockHttpServer:
        encoded = json.dumps(payload, ensure_ascii=False).encode("utf-8")
        extra = dict(headers or {})
        extra.setdefault("Content-Type", "application/json; charset=utf-8")

        def _respond(_req: RecordedRequest) -> tuple[int, dict[str, str], bytes]:
            return (status, dict(extra), encoded)

        return self.add_route(path, _respond, method=method)

    def enable_webdav(
        self,
        root_prefix: str = "/dav",
        *,
        username: str | None = None,
        password: str | None = None,
    ) -> MockHttpServer:
        prefix = _norm_path(root_prefix).rstrip("/") or "/"
        with self._lock:
            self._webdav = _WebDavConfig(
                root_prefix=prefix,
                username=username,
                password=password,
                collections={prefix},
                files={},
            )
        return self

    def seed_webdav_file(
        self,
        rel_path: str,
        content: bytes | str,
        *,
        content_type: str = "application/json; charset=utf-8",
    ) -> str:
        with self._lock:
            if self._webdav is None:
                raise RuntimeError("Call enable_webdav() before seeding WebDAV files")
            raw = content.encode("utf-8") if isinstance(content, str) else bytes(content)
            full_path = _join_dav(self._webdav.root_prefix, rel_path)
            _ensure_parents(self._webdav.collections, self._webdav.root_prefix, full_path)
            etag = _etag(raw)
            self._webdav.files[full_path] = (raw, content_type, etag)
            return full_path

    def webdav_files(self) -> dict[str, bytes]:
        with self._lock:
            if self._webdav is None:
                return {}
            return {path: entry[0] for path, entry in self._webdav.files.items()}

    def requests(
        self,
        *,
        method: str | None = None,
        path_prefix: str | None = None,
    ) -> list[RecordedRequest]:
        with self._lock:
            items = list(self._requests)
        if method is not None:
            wanted = method.upper()
            items = [req for req in items if req.method == wanted]
        if path_prefix is not None:
            items = [req for req in items if req.path.startswith(path_prefix)]
        return items

    def clear_requests(self) -> None:
        with self._lock:
            self._requests.clear()

    def _handle(self, req: RecordedRequest) -> tuple[int, dict[str, str], bytes]:
        with self._lock:
            self._requests.append(req)
            handler = self._routes.get((req.method, _norm_path(req.path)))
            dav_enabled = self._webdav is not None and _in_dav_scope(self._webdav.root_prefix, req.path)
        if handler is not None:
            return handler(req)
        if dav_enabled:
            return self._handle_webdav(req)
        return (404, {"Content-Type": "application/json"}, b'{"error":"not found"}')

    def _handle_webdav(self, req: RecordedRequest) -> tuple[int, dict[str, str], bytes]:
        with self._lock:
            dav = self._webdav
            assert dav is not None
            if not _check_basic_auth(req.headers.get("authorization"), dav.username, dav.password):
                return (
                    401,
                    {
                        "Content-Type": "text/plain; charset=utf-8",
                        "WWW-Authenticate": 'Basic realm="spark-bdd-webdav"',
                    },
                    b"Unauthorized",
                )
            path = _norm_path(req.path)
            if req.method == "OPTIONS":
                return (
                    200,
                    {"DAV": "1, 2", "Allow": "OPTIONS, GET, HEAD, PUT, DELETE, MKCOL, PROPFIND"},
                    b"",
                )
            if req.method == "PROPFIND":
                if path not in dav.collections and path not in dav.files:
                    return (404, {"Content-Type": "text/plain"}, b"Not Found")
                xml = (
                    '<?xml version="1.0" encoding="utf-8"?>'
                    '<d:multistatus xmlns:d="DAV:">'
                    f"<d:response><d:href>{path}</d:href>"
                    "<d:propstat><d:status>HTTP/1.1 200 OK</d:status></d:propstat>"
                    "</d:response></d:multistatus>"
                ).encode()
                return (207, {"Content-Type": "application/xml; charset=utf-8", "DAV": "1, 2"}, xml)
            if req.method == "MKCOL":
                if path in dav.collections or path in dav.files:
                    return (405, {"Content-Type": "text/plain"}, b"Already exists")
                parent = _parent_path(path)
                if parent not in dav.collections and parent != dav.root_prefix:
                    return (409, {"Content-Type": "text/plain"}, b"Missing parent collection")
                dav.collections.add(path)
                return (201, {"Content-Type": "text/plain"}, b"Created")
            if req.method == "PUT":
                if path in dav.collections:
                    return (405, {"Content-Type": "text/plain"}, b"Cannot overwrite collection")
                parent = _parent_path(path)
                if parent not in dav.collections:
                    return (409, {"Content-Type": "text/plain"}, b"Missing parent collection")
                existed = path in dav.files
                ctype = req.headers.get("content-type", "application/octet-stream")
                etag = _etag(req.body)
                dav.files[path] = (req.body, ctype, etag)
                return (204 if existed else 201, {"ETag": etag}, b"")
            if req.method in {"GET", "HEAD"}:
                if path in dav.files:
                    body, ctype, etag = dav.files[path]
                    return (200, {"Content-Type": ctype, "ETag": etag}, body)
                if path in dav.collections:
                    return (200, {"Content-Type": "text/plain"}, b"")
                return (404, {"Content-Type": "text/plain"}, b"Not Found")
            if req.method == "DELETE":
                removed = False
                if path in dav.files:
                    del dav.files[path]
                    removed = True
                if path in dav.collections and path != dav.root_prefix:
                    prefix = path + "/"
                    dav.collections = {c for c in dav.collections if c != path and not c.startswith(prefix)}
                    dav.files = {k: v for k, v in dav.files.items() if not k.startswith(prefix)}
                    removed = True
                if removed:
                    return (204, {}, b"")
                return (404, {"Content-Type": "text/plain"}, b"Not Found")
            return (405, {"Content-Type": "text/plain"}, b"Method Not Allowed")


def _norm_path(path: str) -> str:
    cleaned = "/" + "/".join(seg for seg in path.split("/") if seg)
    return cleaned or "/"


def _parent_path(path: str) -> str:
    norm = _norm_path(path)
    if "/" not in norm.lstrip("/"):
        return "/"
    return norm.rsplit("/", 1)[0] or "/"


def _in_dav_scope(root_prefix: str, req_path: str) -> bool:
    norm = _norm_path(req_path)
    if root_prefix == "/":
        return True
    return norm == root_prefix or norm.startswith(root_prefix + "/")


def _join_dav(root_prefix: str, rel_path: str) -> str:
    clean_rel = rel_path.lstrip("/")
    if root_prefix == "/":
        return _norm_path(clean_rel)
    return _norm_path(f"{root_prefix}/{clean_rel}")


def _ensure_parents(collections: set[str], root_prefix: str, full_path: str) -> None:
    cur = _parent_path(full_path)
    to_add: list[str] = []
    while len(cur) >= len(root_prefix) and _in_dav_scope(root_prefix, cur):
        to_add.append(cur)
        if cur == root_prefix or cur == "/":
            break
        cur = _parent_path(cur)
    collections.update(to_add)


def _etag(data: bytes) -> str:
    return f'"{hashlib.sha256(data).hexdigest()[:16]}"'


def _check_basic_auth(header: str | None, username: str | None, password: str | None) -> bool:
    if username is None and password is None:
        return True
    if not header or not header.lower().startswith("basic "):
        return False
    token = header.split(" ", 1)[1].strip()
    expected = base64.b64encode(f"{username or ''}:{password or ''}".encode()).decode("ascii")
    return token == expected
