#!/usr/bin/env python3
"""TEST HARNESS ONLY — the product talks to the host through the Tauri shell.

This module is part of the end-to-end test harness (tools/e2e/). It is NOT
part of the product: in production the static pages under
``ui/crucible-ui/ui`` run inside Tauri and reach the engine host through the
Rust commands ``connect`` and ``call`` of ``ui/crucible-ui/src/main.rs``.

The bridge reproduces that boundary in a browser for the harness:

* it serves the static pages of the interface on 127.0.0.1;
* when it serves ``index.html`` it injects ``<script src="/__bridge.js">``
  before the first ``<script>`` of the page, without changing the file on
  disk;
* ``/__bridge.js`` defines ``window.__TAURI__ = { core: { invoke } }``;
* ``--display-account "STUDY\\m.reyes"`` is a COSMETIC alias for published
  material only: the text going to the browser has the real Windows account
  name and SID replaced by the alias and the fixed display SID, and text coming
  back from the browser is mapped to the real values again. The host, the data
  root and check.py always see the real identity.
* ``POST /__invoke`` forwards ``connect`` / ``call`` to the engine host over
  the named pipe ``\\\\.\\pipe\\crucible`` using the same frame format, the
  same JSON-RPC ids and the same error mapping as ``crucible-ui-core``, and
  answers with the exact shapes of ``main.rs``.

Calls are serialized: the host answers one request at a time per connection
and the Tauri shell locks its client while a call is in flight.

Only the Python standard library is used.
"""

from __future__ import annotations

import argparse
import ctypes
import json
import mimetypes
import struct
import sys
import threading
from ctypes import wintypes
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from urllib.parse import unquote, urlsplit

PIPE_NAME = r"\\.\pipe\crucible"
MAX_MESSAGE_BYTES = 1024 * 1024
# Cosmetic alias for published material (never sent to the host as identity).
DEFAULT_DISPLAY_SID = "S-1-5-21-1000000001-2000000002-3000000003-1001"

# The two values of `crucible_core::{ENGINE_VERSION, UNICODE_VERSION}` that the
# Tauri command `version` reports. The harness only uses them for that command;
# the session values always come from the host (`session.hello`).
ENGINE_VERSION = "0.1.0"
UNICODE_VERSION = "18.0.0"

BRIDGE_JS = """// TEST HARNESS ONLY — the product talks to the host through the Tauri shell.
// Injected by tools/e2e/bridge.py; it is never served by the product.
(function () {
    "use strict";
    async function invoke(command, args) {
        const response = await fetch("/__invoke", {
            method: "POST",
            headers: { "Content-Type": "application/json", "X-Crucible-Client": "browser" },
            body: JSON.stringify({ cmd: command, args: args || {} }),
        });
        if (!response.ok) {
            return { kind: "error", message: "The test bridge failed: HTTP " + response.status };
        }
        return response.json();
    }
    window.__TAURI__ = { core: { invoke } };
})();
"""


class HostRpcError(Exception):
    """An error answer of the JSON-RPC host, mapped like UiError::Rpc."""

    def __init__(
        self,
        code: int,
        message: str,
        exit_code: int,
        reason_code: str | None,
        reason: str | None = None,
        detail: str | None = None,
        failed=None,
    ):
        super().__init__(message)
        self.code = code
        self.message = message
        self.exit_code = exit_code
        self.reason_code = reason_code
        self.reason = reason
        self.detail = detail
        self.failed = failed

    def ui_message(self) -> str:
        # UiError::Rpc::message in ui/crucible-ui-core/src/client.rs: the
        # original message, with no suffix added here.
        return self.message

    def is_capability_denied(self) -> bool:
        return self.exit_code == 7


class TransportError(Exception):
    """UiError::Transport / UiError::Protocol."""

    def __init__(self, kind: str, message: str):
        super().__init__(message)
        self.kind = kind  # "transport" | "protocol"
        self.message = message


GENERIC_READ = 0x8000_0000
GENERIC_WRITE = 0x4000_0000
OPEN_EXISTING = 3
FILE_ATTRIBUTE_NORMAL = 0x80
# The client asks for identification level, as ClientPipe::connect_verified
# does (crates/crucible-engine/src/pipe.rs): the host reads the caller's SID
# and can never act as the caller.
SECURITY_SQOS_PRESENT = 0x0010_0000
SECURITY_IDENTIFICATION = 0x0002_0000
ERROR_PIPE_BUSY = 231
ERROR_BROKEN_PIPE = 109
INVALID_HANDLE_VALUE = ctypes.c_void_p(-1).value

_kernel32 = ctypes.WinDLL("kernel32", use_last_error=True)
_kernel32.CreateFileW.restype = wintypes.HANDLE
_kernel32.CreateFileW.argtypes = [
    wintypes.LPCWSTR,
    wintypes.DWORD,
    wintypes.DWORD,
    wintypes.LPVOID,
    wintypes.DWORD,
    wintypes.DWORD,
    wintypes.HANDLE,
]
_kernel32.ReadFile.argtypes = [
    wintypes.HANDLE,
    wintypes.LPVOID,
    wintypes.DWORD,
    ctypes.POINTER(wintypes.DWORD),
    wintypes.LPVOID,
]
_kernel32.WriteFile.argtypes = [
    wintypes.HANDLE,
    wintypes.LPCVOID,
    wintypes.DWORD,
    ctypes.POINTER(wintypes.DWORD),
    wintypes.LPVOID,
]
_kernel32.CloseHandle.argtypes = [wintypes.HANDLE]


class WinPipe:
    """One handle of the named pipe, read and written with Win32 calls."""

    def __init__(self, handle: int, pipe_name: str):
        self.handle = handle
        self.pipe_name = pipe_name

    @classmethod
    def open(cls, pipe_name: str) -> "WinPipe":
        handle = _kernel32.CreateFileW(
            pipe_name,
            GENERIC_READ | GENERIC_WRITE,
            0,
            None,
            OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL | SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION,
            None,
        )
        if handle == INVALID_HANDLE_VALUE or handle is None:
            error = ctypes.get_last_error()
            what = "pipe: busy" if error == ERROR_PIPE_BUSY else "pipe: connect"
            raise NotConnectedError(f"code=IO exit=10 addr={what} (os error {error})")
        return cls(handle, pipe_name)

    def write_all(self, data: bytes) -> None:
        view = memoryview(data)
        while view:
            chunk = bytes(view)
            buffer = ctypes.create_string_buffer(chunk, len(chunk))
            written = wintypes.DWORD(0)
            ok = _kernel32.WriteFile(self.handle, buffer, len(chunk), ctypes.byref(written), None)
            if not ok or written.value == 0:
                raise OSError(f"pipe write failed (os error {ctypes.get_last_error()})")
            view = view[written.value :]

    def read_some(self, n: int) -> bytes:
        buffer = ctypes.create_string_buffer(n)
        got = wintypes.DWORD(0)
        ok = _kernel32.ReadFile(self.handle, buffer, n, ctypes.byref(got), None)
        if not ok or got.value == 0:
            error = ctypes.get_last_error()
            if not ok and error != ERROR_BROKEN_PIPE:
                raise OSError(f"pipe read failed (os error {error})")
            return b""
        return buffer.raw[: got.value]

    def read_exact(self, n: int) -> bytes:
        chunks = b""
        while len(chunks) < n:
            part = self.read_some(n - len(chunks))
            if not part:
                raise EOFError("short read")
            chunks += part
        return chunks

    def close(self) -> None:
        if self.handle:
            _kernel32.CloseHandle(self.handle)
            self.handle = None


class HostLink:
    """The named-pipe client of the engine host, as `EngineClient` has it."""

    def __init__(
        self,
        pipe_name: str = PIPE_NAME,
        display_account: str | None = None,
        display_sid: str | None = None,
    ):
        self.pipe_name = pipe_name
        self.stream = None
        self.next_id = 1
        # One call at a time: the Tauri shell holds `Mutex<Option<EngineClient>>`.
        self.lock = threading.Lock()
        self.display_account = display_account
        self.display_sid = display_sid or DEFAULT_DISPLAY_SID
        self.real_name: str | None = None
        self.real_sid: str | None = None

    # -- cosmetic display alias (published material only) -------------------

    def learn_identity(self, actor: dict) -> None:
        if isinstance(actor, dict):
            sid = actor.get("sid")
            name = actor.get("name")
            if isinstance(sid, str) and sid:
                self.real_sid = sid
            if isinstance(name, str) and name:
                self.real_name = name

    def _identity_pairs(self, to_browser: bool):
        if not self.display_account and not self.display_sid:
            return []
        pairs = []
        real_name = self.real_name or ""
        real_sid = self.real_sid or ""
        alias_name = self.display_account or ""
        alias_sid = self.display_sid or DEFAULT_DISPLAY_SID
        alias_user = alias_name.split("\\")[-1] if alias_name else ""
        if to_browser:
            if real_name and alias_name:
                pairs.append((real_name, alias_name))
                if "\\" in real_name:
                    domain, user = real_name.split("\\", 1)
                    alias_domain = alias_name.split("\\")[0] if "\\" in alias_name else ""
                    if user and alias_user and user != real_name:
                        pairs.append((user, alias_user))
                    if domain and alias_domain and domain != user:
                        pairs.append((domain, alias_domain))
                # Case variants the host may render.
                for real, alias in list(pairs):
                    if real.lower() != real:
                        pairs.append((real.lower(), alias))
                    if real.upper() != real:
                        pairs.append((real.upper(), alias))
            if real_sid and alias_sid:
                pairs.append((real_sid, alias_sid))
        else:
            if real_name and alias_name:
                pairs.append((alias_name, real_name))
                real_user = real_name.split("\\")[-1] if "\\" in real_name else real_name
                if alias_user and real_user:
                    pairs.append((alias_user, real_user))
            if real_sid and alias_sid:
                pairs.append((alias_sid, real_sid))
        # Longest first so a full name is replaced before its user part.
        pairs.sort(key=lambda item: len(item[0]), reverse=True)
        seen = set()
        unique = []
        for real, alias in pairs:
            if not real or real in seen or real == alias:
                continue
            seen.add(real)
            unique.append((real, alias))
        return unique

    def _translate(self, value, to_browser: bool):
        pairs = self._identity_pairs(to_browser)
        if not pairs:
            return value

        def walk(item):
            if isinstance(item, str):
                out = item
                for real, alias in pairs:
                    if real in out:
                        out = out.replace(real, alias)
                return out
            if isinstance(item, list):
                return [walk(x) for x in item]
            if isinstance(item, dict):
                return {k: walk(v) for k, v in item.items()}
            return item

        return walk(value)

    def to_browser(self, value):
        return self._translate(value, True)

    def from_browser(self, value):
        return self._translate(value, False)

    # -- framing (crates/crucible-engine/src/rpc.rs) -----------------------

    @staticmethod
    def _encode_frame(message: dict) -> bytes:
        body = json.dumps(message, ensure_ascii=False, separators=(",", ":")).encode("utf-8")
        if len(body) > MAX_MESSAGE_BYTES:
            raise TransportError("protocol", "the answer carries no result")
        return struct.pack(">I", len(body)) + body

    def _write_frame(self, message: dict) -> None:
        self.stream.write_all(self._encode_frame(message))

    def _read_frame(self) -> dict | None:
        try:
            header = self.stream.read_exact(4)
        except EOFError:
            return None
        length = struct.unpack(">I", header)[0]
        if length > MAX_MESSAGE_BYTES:
            raise TransportError("protocol", "the host answered something unexpected")
        try:
            body = self.stream.read_exact(length)
        except EOFError as exc:
            raise TransportError("transport", "the host closed the channel") from exc
        try:
            return json.loads(body.decode("utf-8"))
        except (UnicodeDecodeError, json.JSONDecodeError) as exc:
            raise TransportError("protocol", "the host answered something unexpected") from exc

    # -- pipe lifecycle -----------------------------------------------------

    def _close_locked(self) -> None:
        if self.stream is not None:
            try:
                self.stream.close()
            except OSError:
                pass
            self.stream = None

    def close(self) -> None:
        with self.lock:
            self._close_locked()

    def _open_pipe(self) -> None:
        self._close_locked()
        self.stream = WinPipe.open(self.pipe_name)

    def _call_locked(self, method: str, params) -> object:
        if self.stream is None:
            raise NotConnectedError("not connected")
        request_id = self.next_id
        self.next_id += 1
        request = {
            "jsonrpc": "2.0",
            "id": request_id,
            "method": method,
            "params": params if params is not None else {},
        }
        try:
            self._write_frame(request)
            answer = self._read_frame()
        except NotConnectedError:
            raise
        except (OSError, BrokenPipeError, EOFError) as exc:
            raise TransportError("transport", f"code=IO exit=10 addr=rpc: write") from exc
        except TransportError as exc:
            if exc.kind == "transport":
                raise
            raise
        if answer is None:
            raise TransportError("transport", "the host closed the channel")
        if answer.get("id") != request_id:
            raise TransportError("protocol", "the answer is for another request")
        if "error" in answer:
            error = answer.get("error") or {}
            data = error.get("data") or {}
            raise HostRpcError(
                code=int(error.get("code") or 0),
                message=str(error.get("message") or "error"),
                exit_code=int(data.get("exit_code") or 1),
                reason_code=data.get("reason_code"),
                reason=data.get("reason"),
                detail=data.get("detail"),
                failed=data.get("failed"),
            )
        if "result" not in answer:
            raise TransportError("protocol", "the answer carries no result")
        return answer["result"]

    # -- Tauri commands (ui/crucible-ui/src/main.rs) ------------------------

    @staticmethod
    def _error_value(kind: str, message: str) -> dict:
        return {"kind": kind, "message": message}

    @staticmethod
    def _rpc_error_value(err: "HostRpcError") -> dict:
        # The same shape as `error_value` in ui/crucible-ui/src/main.rs.
        kind = "locked" if err.is_capability_denied() else "error"
        answer = {
            "kind": kind,
            "message": err.ui_message(),
            "code": err.code,
            "exit_code": err.exit_code,
        }
        if err.reason_code is not None:
            answer["reason_code"] = err.reason_code
        if err.reason is not None:
            answer["reason"] = err.reason
        if err.detail is not None:
            answer["detail"] = err.detail
        if isinstance(err.failed, list) and err.failed:
            answer["failed"] = err.failed
        elif err.failed is not None and not isinstance(err.failed, list):
            answer["failed"] = err.failed
        return answer

    @staticmethod
    def _ui_error(err: Exception) -> dict:
        if isinstance(err, NotConnectedError):
            return {"kind": "error", "message": f"The engine host is not available: {err}"}
        if isinstance(err, TransportError):
            if err.kind == "protocol":
                return {
                    "kind": "error",
                    "message": f"The host answered something unexpected: {err.message}",
                }
            return {"kind": "error", "message": f"The channel with the host failed: {err.message}"}
        if isinstance(err, HostRpcError):
            return HostLink._rpc_error_value(err)
        return {"kind": "error", "message": f"The channel with the host failed: {err}"}

    def connect(self, image=None) -> dict:
        """The Tauri command `connect`: open the pipe and call session.hello."""
        del image  # main.rs checks the server image; the harness trusts the pipe.
        with self.lock:
            try:
                self._open_pipe()
                self.next_id = 1
                hello = self._call_locked("session.hello", {})
            except Exception as err:  # noqa: BLE001 - mapped like main.rs
                self._close_locked()
                return self._ui_error(err)
            if not isinstance(hello, dict):
                hello = {}
            actor = hello.get("actor") or {}
            self.learn_identity(actor)
            # SessionView::from_result in ui/crucible-ui-core/src/model.rs.
            return {
                "kind": "ready",
                "engine_version": hello.get("engine_version"),
                "unicode_version": hello.get("unicode_version"),
                "actor_sid": actor.get("sid"),
                "actor_name": actor.get("name"),
                "roles": hello.get("roles") or [],
                "capabilities": hello.get("capabilities") or [],
                "signature_profile": hello.get("signature_profile"),
            }

    def call(self, method: str, params) -> dict:
        """The Tauri command `call`: {kind:"ready",result} or an error."""
        with self.lock:
            try:
                result = self._call_locked(method, params if params is not None else {})
            except Exception as err:  # noqa: BLE001 - mapped like main.rs
                return self._ui_error(err)
            return {"kind": "ready", "result": result}

    def runs(self, project_id: str) -> dict:
        """The Tauri command `runs` (not used by the static pages, kept for parity)."""
        answer = self.call("run.list", {"project_id": project_id})
        if answer.get("kind") != "ready":
            return answer
        result = answer.get("result")
        items = result.get("runs") if isinstance(result, dict) else None
        if not isinstance(items, list):
            return self._ui_error(TransportError("protocol", "run.list carries no runs"))
        runs = []
        for item in items:
            if not isinstance(item, dict):
                continue
            runs.append(
                {
                    "run_id": item.get("run_id"),
                    "state": item.get("state"),
                    "extract_hash": item.get("extract_hash"),
                    "parent_run": item.get("parent_run"),
                    "scope": item.get("scope"),
                }
            )
        return {"kind": "ready", "runs": runs}


class NotConnectedError(Exception):
    """UiError::NotConnected; the message is the Display of the pipe error."""


class BridgeHandler(BaseHTTPRequestHandler):
    server_version = "CrucibleE2EBridge/1.0 (TEST HARNESS ONLY)"

    # -- helpers ------------------------------------------------------------

    @property
    def ui_dir(self) -> Path:
        return self.server.ui_dir

    @property
    def host(self) -> HostLink:
        return self.server.host

    def log_message(self, fmt: str, *args) -> None:  # quieter than the default
        sys.stderr.write("[bridge] " + (fmt % args) + "\n")

    def _send(self, status: int, body: bytes, content_type: str) -> None:
        self.send_response(status)
        self.send_header("Content-Type", content_type)
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Cache-Control", "no-store")
        self.send_header("X-Crucible-Test-Harness", "bridge (not the product)")
        self.end_headers()
        self.wfile.write(body)

    # -- GET ----------------------------------------------------------------

    def do_GET(self) -> None:  # noqa: N802 (http.server API)
        path = unquote(urlsplit(self.path).path)
        if path == "/__bridge.js":
            self._send(200, BRIDGE_JS.encode("utf-8"), "text/javascript; charset=utf-8")
            return
        if path == "/":
            path = "/index.html"
        relative = path.lstrip("/")
        root = self.ui_dir.resolve()
        candidate = (root / relative).resolve()
        try:
            candidate.relative_to(root)
        except ValueError:
            self._send(403, b"forbidden", "text/plain; charset=utf-8")
            return
        if candidate.is_dir():
            candidate = candidate / "index.html"
        if not candidate.is_file():
            self._send(404, b"not found", "text/plain; charset=utf-8")
            return
        body = candidate.read_bytes()
        if candidate.name == "index.html" and candidate.parent == root:
            text = body.decode("utf-8")
            marker = "<script"
            at = text.find(marker)
            if at >= 0:
                injected = '<script src="/__bridge.js"></script>\n    '
                text = text[:at] + injected + text[at:]
            body = text.encode("utf-8")
        content_type = mimetypes.guess_type(candidate.name)[0] or "application/octet-stream"
        if content_type.startswith("text/") or content_type in ("application/javascript",):
            content_type += "; charset=utf-8"
        self._send(200, body, content_type)

    # -- POST ---------------------------------------------------------------

    def do_POST(self) -> None:  # noqa: N802
        path = urlsplit(self.path).path
        if path != "/__invoke":
            self._send(404, b"not found", "text/plain; charset=utf-8")
            return
        try:
            length = int(self.headers.get("Content-Length") or 0)
            payload = json.loads(self.rfile.read(length).decode("utf-8"))
        except (ValueError, UnicodeDecodeError):
            self._send_json(400, {"kind": "error", "message": "The test bridge got an invalid request."})
            return
        cmd = payload.get("cmd")
        args = payload.get("args") or {}
        # The cosmetic alias is applied only to requests of the browser page,
        # never to check.py or any direct client of the bridge.
        alias = (
            bool(self.server.display_account)
            and self.headers.get("X-Crucible-Client") == "browser"
        )
        if alias:
            args = self.host.from_browser(args)
        if cmd == "connect":
            answer = self.host.connect(args.get("image"))
        elif cmd == "call":
            answer = self.host.call(args.get("method") or "", args.get("params") or {})
        elif cmd == "criteria":
            # main.rs compiles the criteria inventory into the shell; the
            # harness serves the empty list the specification asks for.
            answer = {"criteria": []}
        elif cmd == "runs":
            answer = self.host.runs(args.get("project_id") or "")
        elif cmd == "version":
            answer = {"engine_version": ENGINE_VERSION, "unicode_version": UNICODE_VERSION}
        else:
            answer = {"kind": "error", "message": f"unknown command {cmd}"}
        if alias:
            answer = self.host.to_browser(answer)
        self._send_json(200, answer)

    def _send_json(self, status: int, payload) -> None:
        body = json.dumps(payload, ensure_ascii=False).encode("utf-8")
        self._send(status, body, "application/json; charset=utf-8")


class BridgeServer(ThreadingHTTPServer):
    daemon_threads = True
    allow_reuse_address = True

    def __init__(self, address, ui_dir: Path, host: HostLink,
                 display_account: str | None = None, display_sid: str | None = None):
        super().__init__(address, BridgeHandler)
        self.ui_dir = ui_dir
        self.host = host
        self.display_account = display_account
        self.display_sid = display_sid or DEFAULT_DISPLAY_SID


def make_server(
    ui_dir: Path,
    pipe_name: str = PIPE_NAME,
    port: int = 0,
    display_account: str | None = None,
    display_sid: str | None = None,
) -> BridgeServer:
    """Builds the HTTP server bound to 127.0.0.1:<port> (0 picks a free port)."""
    host = HostLink(pipe_name, display_account=display_account, display_sid=display_sid)
    return BridgeServer(
        ("127.0.0.1", port), ui_dir, host,
        display_account=display_account, display_sid=display_sid,
    )


def main() -> int:
    parser = argparse.ArgumentParser(description="TEST HARNESS ONLY — browser bridge to the CRUCIBLE host")
    parser.add_argument("--ui-dir", required=True, help="directory of the static interface (ui/crucible-ui/ui)")
    parser.add_argument("--port", type=int, default=0, help="port on 127.0.0.1 (default: pick a free one)")
    parser.add_argument("--pipe", default=PIPE_NAME, help="named pipe of the engine host")
    parser.add_argument(
        "--display-account",
        default=None,
        help="COSMETIC alias for published material only (e.g. STUDY\\m.reyes): "
        "replaces the real account name and SID in text sent to the browser",
    )
    parser.add_argument(
        "--display-sid",
        default=DEFAULT_DISPLAY_SID,
        help="fixed fictitious SID shown instead of the real one (cosmetic, published material only)",
    )
    args = parser.parse_args()
    ui_dir = Path(args.ui_dir).resolve()
    if not (ui_dir / "index.html").is_file():
        print(f"bridge: no index.html under {ui_dir}", file=sys.stderr)
        return 2
    server = make_server(
        ui_dir, args.pipe, args.port,
        display_account=args.display_account, display_sid=args.display_sid,
    )
    host, port = server.server_address
    # The runner reads this line to learn the chosen port.
    print(f"BRIDGE_READY {host} {port}", flush=True)
    try:
        server.serve_forever()
    except KeyboardInterrupt:
        pass
    finally:
        server.host.close()
        server.server_close()
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
