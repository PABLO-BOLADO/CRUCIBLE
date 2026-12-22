"""HTTP test double of the Vault REST API, over a ``vaultsim`` SQLite database (W4).

Stdlib only (``http.server``); it **binds only 127.0.0.1** and opens no other socket. It is
CRUCIBLE's own test double (not the vendor's product) and only shapes the public REST surface
that ``crates/crucible-load`` uses. Public sources and what is an interpretation:

Authentication (docs/09 §2; Veeva API reference item F1 / F3 / G1):
  * ``POST /api/{v}/auth`` with form ``username`` + ``password`` (also ``GET /api/{v}/auth`` with
    query parameters, because the SDK and the Vault-Toolbox documentation disagree on the verb,
    docs/09 §2 ⚠️ conflict); returns ``sessionId``, ``userId``, ``vaultIds`` and ``vaultId``.
  * ``POST /api/{v}/keep-alive``.
  * The session goes in ``Authorization: <sessionId>`` (``Bearer <sessionId>`` also accepted).
  * ``/auth`` has a 1-minute limit (20 logins per minute, matching ``LOGINS_PER_MINUTE`` in
    ``crates/crucible-load/src/edc_api.rs`` and docs/23 §10); over it the call fails with 429.
  * Source: docs/09 §2 (F1/F3/G1), docs/23 §5.2, docs/10? — the public pages are
    <https://developer-cdms.veevavault.com/api/26.1> (S1, Clinical Data API 26.1),
    <https://general.veevavault.dev/vault-api/api-reference/> (platform API).

Clinical Data API batch load (docs/23 §5.2 and §10, S1; JSON bodies are exactly those of
``Call::to_json`` in ``crates/crucible-load/src/edc_api.rs``):
  * ``POST /api/{v}/clinicaldata/subjects``          create subjects (1–100)
  * ``POST /api/{v}/clinicaldata/events/dates``      set event dates (1–100)
  * ``POST /api/{v}/clinicaldata/events/did-not-occur`` mark events did-not-occur (1–100)
  * ``POST /api/{v}/clinicaldata/forms/data``        set form data (1–25 forms × 1–100 items)
  * ``POST /api/{v}/clinicaldata/forms/submit``      submit one form (runs the study rules)
  * ``GET  /api/{v}/clinicaldata/jobs/{jobId}``      job status; every mutating call is
    synchronous in the double and leaves a ``COMPLETED`` job. Job status polling is one call
    per 10 s in the public limits (docs/23 §10).
  ⚠️ The exact Clinical Data API path names are not recorded in ``docs/23``/``docs/09`` beyond
  the API reference base (S1) and the call shapes; the paths above are **chosen for this test
  double** and documented in ``testdata/vaultsim/README.md``. The JSON bodies and limits are
  those of the crate.
  Every upsert response has ``{"results": [{"status": "SUCCESS:CREATED" | "SUCCESS:UPDATED" |
  "FAILURE", "message": ...}]}`` (``map_upsert_response`` in ``edc_api.rs``); ``SUCCESS:UPDATED``
  is returned even when nothing changed, as the public documentation says (docs/23 §5.2).

Platform API object records (secondary sink ``sink_vault_objects``; docs/09 §7.1–§7.2, A4/A5,
B1–B3, F4, G1; ``vault_objects.rs``):
  * ``POST /api/{v}/vobjects/{obj}`` with ``{"records": [{ "idParam": ..., fields... }]}``,
    at most 500 records and 50 MB; headers ``X-VaultAPI-ClientID``, optional
    ``X-VaultAPI-MigrationMode: true`` and ``X-VaultAPI-NoTriggers: true``; response
    ``{"data": {"results": [{"id_param_value", "status", "event", "errors"}]}}`` in input
    order; ``SUCCESS``/created__sys → created, ``SUCCESS``/updated__sys → updated,
    ``WARNING`` → unchanged, ``FAILURE`` → rejected; headers ``X-VaultAPI-BurstLimit*`` and
    ``X-VaultAPI-ResponseDelay``. Duplicate ``idParam`` fails the whole batch (400).
  * ``GET /api/{v}/vobjects/{obj}`` (read back the object's records; ``?idParam=`` filters).

VQL readback (docs/09 §5.1, D1–D5, H-216; docs/23 §8):
  * ``GET|POST /api/{v}/query?q={VQL}`` (GET ≤ 6,000 characters, POST ≤ 50,000).
  * Supported subset: ``SELECT <fields|*> FROM <object> [WHERE <field> CONTAINS ('a', 'b') |
    <field> <op> <literal> [AND ...]] [ORDER BY <field> [ASC|DESC]] [PAGESIZE n]``; ``<op>`` is
    ``= != <> < <= > >=``. Objects built in the double: ``item`` (alias ``casebook_item``),
    ``form``, ``event``, ``subject``; any other object name is a ``/vobjects`` object stored in
    ``vobject_record``. ``CONTAINS`` (not ``IN``) is the value-list operator (H-216);
    relationship ``IN`` subqueries are not supported by the double.
  * ``PAGESIZE`` defaults to 1,000; ``PAGESIZE 0`` returns the count in
    ``responseDetails.total``; a page with more rows returns ``next_page`` / ``page_url``
    (cursor in memory, the readback resumes from the last key rather than trusting a cursor,
    H-216). ``X-VaultAPI-DescribeQuery: true`` adds ``responseDetails.describeQuery``.
  * ``vobject_record`` is created lazily on the first ``/vobjects`` write, so a vault that never
    uses the secondary sink keeps the exact schema and canonical dump of ``docs/25`` §2.8.
"""

from __future__ import annotations

import base64
import json
import re
import socket
import threading
import time as _time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from urllib.parse import parse_qs, unquote, urlsplit

from . import db as vdb
from .design import Design
from .keys import make_key
from .rules import run_rules
from .stream import CONTENT_TYPE as STREAM_CONTENT_TYPE, StreamRejected, encode_stream, parse_stream
from .values import check_date, check_value

BURST_LIMIT = 2000
BURST_WINDOW_SECONDS = 300
LOGINS_PER_MINUTE = 20
MAX_SUBJECTS_PER_CALL = 100
MAX_EVENTS_PER_CALL = 100
MAX_FORMS_PER_CALL = 25
MAX_ITEMS_PER_FORM = 100
MAX_RECORDS_PER_REQUEST = 500
MAX_BYTES_PER_REQUEST = 50 * 1024 * 1024
MAX_GET_QUERY = 6000
MAX_POST_QUERY = 50000
DEFAULT_PAGE_SIZE = 1000
MAX_PAGE_SIZE = 1000
MAX_BODY = 60 * 1024 * 1024
VOBJECT_TABLE = "vobject_record"
VOBJECT_DDL = (
    "CREATE TABLE IF NOT EXISTS vobject_record (object TEXT NOT NULL, id_param TEXT NOT NULL, "
    "fields_json TEXT NOT NULL, created_at TEXT, updated_at TEXT, PRIMARY KEY (object, id_param))"
)

#: Sources shown by ``GET /api/{v}/`` (the double's self-description; not a Vault page).
PUBLIC_SOURCES = {
    "clinical_data_api": "https://developer-cdms.veevavault.com/api/26.1 (S1; docs/23 §1.1, §5.2, §10)",
    "vault_api_auth": "docs/09 §2 (F1, F3, G1); https://general.veevavault.dev/vault-api/api-reference/",
    "vault_objects": "docs/09 §7.1–§7.2 (A4, A5, B1–B3, F4, G1); "
                     "https://general.veevavault.dev/vault-api/api-reference/25.3/vault-objects/"
                     "create-upsert-object-records/",
    "vql": "docs/09 §5.1 (D1–D5); https://general.veevavault.dev/vault-api/api-reference/",
    "rate_limits": "docs/09 §6 (G1, G2); docs/23 §10",
    "implementation_notes": "Clinical Data API paths and the job endpoints are chosen for the "
                            "vaultsim test double; the JSON bodies and limits are those of "
                            "crates/crucible-load/src/{edc_api,vault_objects}.rs",
    "vaultsim_stream": "docs/20 §12 (vaultsim.stream.v1; own format, not a Vault API endpoint): "
                       "POST /api/{v}/vaultsim/load and GET /api/{v}/vaultsim/extract",
}

_CASEBOOK_TABLES = {
    "item": ("item", ("site", "subject", "event_group", "event_group_seq", "event", "form",
                      "form_seq", "item_group", "item_group_seq", "item", "value", "unit")),
    "form": ("form", ("site", "subject", "event_group", "event_group_seq", "event", "form",
                      "form_seq", "status")),
    "event": ("event", ("site", "subject", "event_group", "event_group_seq", "event",
                        "event_date", "did_not_occur", "dno_reason")),
    "subject": ("subject", ("site", "subject", "status")),
}
_OBJECT_ALIASES = {"casebook_item": "item", "casebookitem": "item"}
_INT_FIELDS = {"event_group_seq", "form_seq", "item_group_seq", "did_not_occur"}
_KEY_FIELDS_7 = ("site", "subject", "event_group", "event_group_seq", "event", "form", "form_seq")
_KEY_FIELDS_5 = ("site", "subject", "event_group", "event_group_seq", "event")
_TOKEN_RE = re.compile(
    r"\s*(?:(?P<str>'(?:[^']|'')*')|(?P<op><=|>=|<>|!=|=|<|>)|(?P<punct>[(),])"
    r"|(?P<ident>[A-Za-z_][A-Za-z0-9_]*)|(?P<num>-?\d+(?:\.\d+)?)|(?P<star>\*))"
)
_VQL_KEYWORDS = {"SELECT", "FROM", "WHERE", "AND", "ORDER", "BY", "ASC", "DESC", "PAGESIZE",
                 "CONTAINS"}


class ApiError(Exception):
    def __init__(self, status: int, error_type: str, message: str):
        super().__init__(message)
        self.status = status
        self.error_type = error_type
        self.message = message


def _error_payload(error_type: str, message: str) -> dict:
    return {"responseStatus": "FAILURE", "responseMessage": message,
            "errors": [{"type": error_type, "message": message}]}


def _ident(name: str) -> bool:
    return bool(re.fullmatch(r"[A-Za-z_][A-Za-z0-9_]*", name or ""))


# ---------------------------------------------------------------------------
# VQL: tokenizer, parser and executor over the vaultsim tables
# ---------------------------------------------------------------------------


class _VqlQuery:
    def __init__(self, fields: list[str], object_name: str, conditions: list, order: tuple | None,
                 page_size: int):
        self.fields = fields
        self.object_name = object_name
        self.conditions = conditions  # [(field, op, [literals])]
        self.order = order            # (field, "ASC"|"DESC") | None
        self.page_size = page_size


def _tokenize(q: str) -> list[tuple[str, str]]:
    tokens: list[tuple[str, str]] = []
    pos = 0
    while pos < len(q):
        if q[pos].isspace():
            pos += 1
            continue
        m = _TOKEN_RE.match(q, pos)
        if not m or m.end() == pos:
            raise ApiError(400, "INVALID_QUERY", f"invalid VQL near position {pos}")
        kind = m.lastgroup or ""
        tokens.append((kind, m.group(kind)))
        pos = m.end()
    return tokens


def _parse_vql(q: str) -> _VqlQuery:
    if not q or not q.strip():
        raise ApiError(400, "INVALID_QUERY", "empty query")
    toks = _tokenize(q)
    i = 0

    def peek(k=0):
        return toks[i + k] if i + k < len(toks) else (None, None)

    def take():
        nonlocal i
        t = peek()
        i += 1
        return t

    def kw(word: str) -> bool:
        t = peek()
        return t[0] == "ident" and t[1].upper() == word

    def expect_kw(word: str) -> None:
        t = take()
        if not (t[0] == "ident" and t[1].upper() == word):
            raise ApiError(400, "INVALID_QUERY", f"expected {word}")

    expect_kw("SELECT")
    fields: list[str] = []
    if peek()[0] == "star":
        take()
        fields = ["*"]
    else:
        while True:
            t = take()
            if t[0] != "ident":
                raise ApiError(400, "INVALID_QUERY", "select list expects field names")
            fields.append(t[1])
            if peek()[0] == "punct" and peek()[1] == ",":
                take()
                continue
            break
    expect_kw("FROM")
    t = take()
    if t[0] != "ident":
        raise ApiError(400, "INVALID_QUERY", "FROM expects an object name")
    object_name = t[1]

    conditions: list = []
    if kw("WHERE"):
        take()
        while True:
            t = take()
            if t[0] != "ident":
                raise ApiError(400, "INVALID_QUERY", "WHERE expects a field name")
            field = t[1]
            op_tok = take()
            if op_tok[0] == "ident" and op_tok[1].upper() == "CONTAINS":
                op = "CONTAINS"
                if take() != ("punct", "("):
                    raise ApiError(400, "INVALID_QUERY", "CONTAINS expects (")
                values = []
                while True:
                    lit = take()
                    if lit[0] not in ("str", "num"):
                        raise ApiError(400, "INVALID_QUERY", "CONTAINS expects literals")
                    values.append(lit[1])
                    if peek() == ("punct", ","):
                        take()
                        continue
                    break
                if take() != ("punct", ")"):
                    raise ApiError(400, "INVALID_QUERY", "CONTAINS expects )")
                conditions.append((field, op, values))
            elif op_tok[0] == "op":
                lit = take()
                if lit[0] not in ("str", "num"):
                    raise ApiError(400, "INVALID_QUERY", f"{op_tok[1]} expects a literal")
                conditions.append((field, op_tok[1], [lit[1]]))
            else:
                raise ApiError(400, "INVALID_QUERY", "unsupported WHERE operator")
            if kw("AND"):
                take()
                continue
            break

    order = None
    if kw("ORDER"):
        take()
        expect_kw("BY")
        t = take()
        if t[0] != "ident":
            raise ApiError(400, "INVALID_QUERY", "ORDER BY expects a field")
        direction = "ASC"
        if kw("ASC"):
            take()
        elif kw("DESC"):
            take()
            direction = "DESC"
        order = (t[1], direction)

    page_size = DEFAULT_PAGE_SIZE
    if kw("PAGESIZE"):
        take()
        t = take()
        if t[0] != "num" or not re.fullmatch(r"\d+", t[1]):
            raise ApiError(400, "INVALID_QUERY", "PAGESIZE expects a non-negative integer")
        page_size = int(t[1])
        if page_size > MAX_PAGE_SIZE:
            raise ApiError(400, "INVALID_QUERY", f"PAGESIZE above {MAX_PAGE_SIZE} is not supported")
    if i != len(toks):
        raise ApiError(400, "INVALID_QUERY", f"unexpected token {toks[i][1]!r}")
    return _VqlQuery(fields, object_name, conditions, order, page_size)


def _literal_value(field: str, raw: str) -> object:
    if raw.startswith("'") and raw.endswith("'") and len(raw) >= 2:
        return raw[1:-1].replace("''", "'")
    if field in _INT_FIELDS and re.fullmatch(r"-?\d+", raw):
        return int(raw)
    return raw


class VaultApiServer:
    """The HTTP front over one ``vaultsim`` SQLite database. Binds 127.0.0.1 only."""

    def __init__(self, db_path: Path | str, *, host: str = "127.0.0.1", port: int = 0,
                 users: dict[str, str] | None = None, vault_id: str = "vaultsim",
                 version: str = "26.1", login_limit: int = LOGINS_PER_MINUTE):
        if host != "127.0.0.1":
            raise ValueError("VaultApiServer only binds 127.0.0.1 (no other host is allowed)")
        self.db_path = Path(db_path)
        self.host = host
        self.version = version
        self.vault_id = vault_id
        self.users = dict(users) if users is not None else {"cdms.migration.user": "vaultsim"}
        self.login_limit = login_limit
        self._lock = threading.RLock()
        self._sessions: dict[str, dict] = {}
        self._session_counter = 0
        self._jobs: dict[str, dict] = {}
        self._job_counter = 0
        self._calls_in_window = 0
        self._window_start = _time.monotonic()
        self._login_times: list[float] = []
        handler = type("VaultApiHandler", (_Handler,), {"api": self})
        self._httpd = ThreadingHTTPServer((host, port), handler)
        self._httpd.daemon_threads = True

    # --- lifecycle -------------------------------------------------------------
    @property
    def server_address(self) -> tuple[str, int]:
        return self._httpd.server_address[0], self._httpd.server_address[1]

    @property
    def port(self) -> int:
        return self.server_address[1]

    @property
    def base_url(self) -> str:
        return f"http://127.0.0.1:{self.port}"

    def serve_forever(self) -> None:
        self._httpd.serve_forever(poll_interval=0.05)

    def start(self) -> threading.Thread:
        t = threading.Thread(target=self.serve_forever, name="vaultsim-http", daemon=True)
        t.start()
        return t

    def close(self) -> None:
        self._httpd.server_close()

    def stop(self) -> None:
        self._httpd.shutdown()
        self._httpd.server_close()

    def __enter__(self) -> "VaultApiServer":
        self.start()
        return self

    def __exit__(self, *exc) -> None:
        self.stop()

    # --- request entry point (called by the handler under the lock) ------------
    def handle(self, method: str, target: str, headers: dict[str, str], body: bytes) -> tuple[int, dict, bytes]:
        with self._lock:
            self._note_call()
            status, payload = 500, _error_payload("INTERNAL_ERROR", "unexpected error")
            try:
                status, payload = self._route(method, target, headers, body)
            except ApiError as e:
                status, payload = e.status, _error_payload(e.error_type, e.message)
            except Exception as e:  # pragma: no cover - defensive
                status, payload = 500, _error_payload("INTERNAL_ERROR", str(e))
            if isinstance(payload, (bytes, bytearray)):
                headers = self._response_headers()
                headers["Content-Type"] = STREAM_CONTENT_TYPE
                return status, headers, bytes(payload)
            text = json.dumps(payload, ensure_ascii=False, separators=(",", ":")).encode("utf-8")
            return status, self._response_headers(), text

    def _note_call(self) -> None:
        now = _time.monotonic()
        if now - self._window_start >= BURST_WINDOW_SECONDS:
            self._window_start = now
            self._calls_in_window = 0
        self._calls_in_window += 1

    def _response_headers(self) -> dict[str, str]:
        remaining = max(0, BURST_LIMIT - self._calls_in_window)
        return {
            "Content-Type": "application/json; charset=utf-8",
            "X-VaultAPI-BurstLimit": str(BURST_LIMIT),
            "X-VaultAPI-BurstLimitRemaining": str(remaining),
            "X-VaultAPI-ResponseDelay": "0",
            "X-VaultAPI-ExecutionId": f"exec-{self._calls_in_window}",
        }

    # --- routing -------------------------------------------------------------
    def _route(self, method: str, target: str, headers: dict[str, str], body: bytes) -> tuple[int, dict]:
        split = urlsplit(target)
        path = split.path
        qs = parse_qs(split.query, keep_blank_values=True)
        if path == "/" or path == "/api":
            return 200, {"responseStatus": "SUCCESS", "responseMessage": "vaultsim HTTP test double",
                         "apiVersion": self.version, "vaultId": self.vault_id,
                         "endpoints": list(PUBLIC_SOURCES), "sources": PUBLIC_SOURCES}
        if not path.startswith("/api/"):
            raise ApiError(404, "NOT_FOUND", "path not found")
        rest = path[len("/api/"):]
        parts = [unquote(p) for p in rest.split("/") if p != ""]
        if len(parts) < 2:
            raise ApiError(404, "NOT_FOUND", "path not found")
        version, head = parts[0], parts[1]
        tail = parts[2:]
        if version != self.version:
            raise ApiError(404, "UNSUPPORTED_VERSION", f"this test double serves API version {self.version}")

        if head == "auth" and not tail:
            if method not in ("GET", "POST"):
                raise ApiError(405, "METHOD_NOT_ALLOWED", "use GET or POST for /auth")
            return 200, self._auth(method, headers, qs, body)
        if head == "keep-alive" and not tail:
            if method != "POST":
                raise ApiError(405, "METHOD_NOT_ALLOWED", "POST /keep-alive")
            sess = self._require_session(headers)
            return 200, {"responseStatus": "SUCCESS", "responseMessage": "", "sessionId": sess["sessionId"]}
        if head == "query" and not tail:
            if method not in ("GET", "POST"):
                raise ApiError(405, "METHOD_NOT_ALLOWED", "use GET or POST for /query")
            sess = self._require_session(headers)
            return 200, self._query(method, headers, qs, body)
        if head == "vobjects" and len(tail) == 1:
            self._require_session(headers)
            object_name = tail[0]
            if not _ident(object_name):
                raise ApiError(400, "INVALID_OBJECT", "invalid object name")
            if method == "POST":
                return 200, self._vobjects_post(object_name, headers, body)
            if method == "GET":
                return 200, self._vobjects_get(object_name, headers, qs)
            raise ApiError(405, "METHOD_NOT_ALLOWED", "use POST or GET for /vobjects/{obj}")
        if head == "vaultsim" and len(tail) == 1 and tail[0] in ("load", "extract"):
            self._require_session(headers)
            if tail[0] == "load":
                self._method(method, "POST")
                return 200, self._vaultsim_load(headers, body, qs)
            self._method(method, "GET")
            from .extract import extract_files

            return 200, encode_stream("extract", extract_files(self.db_path).items())
        if head == "clinicaldata":
            self._require_session(headers)
            if len(tail) == 1 and tail[0] == "subjects":
                self._method(method, "POST")
                return 200, self._clinical("create_subjects", headers, body)
            if len(tail) == 2 and tail[0] == "events" and tail[1] == "dates":
                self._method(method, "POST")
                return 200, self._clinical("set_event_dates", headers, body)
            if len(tail) == 2 and tail[0] == "events" and tail[1] == "did-not-occur":
                self._method(method, "POST")
                return 200, self._clinical("mark_did_not_occur", headers, body)
            if len(tail) == 2 and tail[0] == "forms" and tail[1] == "data":
                self._method(method, "POST")
                return 200, self._clinical("set_form_data", headers, body)
            if len(tail) == 2 and tail[0] == "forms" and tail[1] == "submit":
                self._method(method, "POST")
                return 200, self._clinical("submit_form", headers, body)
            if len(tail) == 2 and tail[0] == "jobs":
                self._method(method, "GET")
                return 200, self._job_status(tail[1])
            if len(tail) == 1 and tail[0] == "jobs":
                self._method(method, "GET")
                return 200, {"responseStatus": "SUCCESS", "responseMessage": "",
                             "jobs": [self._job_brief(j["jobId"]) for j in self._jobs.values()]}
            raise ApiError(404, "NOT_FOUND", "unknown clinical data endpoint")
        if head == "jobs" and len(tail) == 1:
            self._require_session(headers)
            self._method(method, "GET")
            return 200, self._job_status(tail[0])
        raise ApiError(404, "NOT_FOUND", "path not found")

    def _vaultsim_load(self, headers: dict[str, str], body: bytes, qs: dict) -> dict:
        """Load a ``vaultsim.stream.v1`` package received over loopback HTTP (L1, docs/20 §12).

        Nothing is written to disk by the stream: the body is validated in memory and loaded
        in one SQLite transaction. Query parameters: ``rules=on|off`` (default off) and
        ``migration=<id>`` (same meaning as ``load --migration``)."""
        from .loader import PackageRejected, load_package_files

        ctype = headers.get("content-type", "").split(";")[0].strip().lower()
        if ctype and ctype != STREAM_CONTENT_TYPE:
            raise ApiError(415, "UNSUPPORTED_MEDIA_TYPE",
                           f"Content-Type must be {STREAM_CONTENT_TYPE}")
        rules_raw = (qs.get("rules") or ["off"])[-1]
        if rules_raw not in ("on", "off"):
            raise ApiError(400, "INVALID_ARGUMENT", "rules must be on or off")
        migration = (qs.get("migration") or [None])[-1] or None
        try:
            files = parse_stream(body, expected_kind="package")
        except StreamRejected as e:
            raise ApiError(400, "INVALID_STREAM", str(e)) from None
        try:
            res = load_package_files(self.db_path, files, rules=rules_raw == "on",
                                     migration=migration)
        except PackageRejected as e:
            raise ApiError(400, "PACKAGE_REJECTED", str(e)) from None
        return {"responseStatus": "SUCCESS", "responseMessage": "", "load_no": res.load_no,
                "package_hash": res.package_hash, "counts": res.counts,
                "rule_effects": res.rule_effects}

    @staticmethod
    def _method(method: str, expected: str) -> None:
        if method != expected:
            raise ApiError(405, "METHOD_NOT_ALLOWED", f"use {expected}")

    # --- authentication --------------------------------------------------------
    def _auth(self, method: str, headers: dict[str, str], qs: dict, body: bytes) -> dict:
        now = _time.monotonic()
        self._login_times = [t for t in self._login_times if now - t < 60.0]
        if len(self._login_times) >= self.login_limit:
            raise ApiError(429, "LOGIN_RATE_LIMIT", "too many logins in one minute (limit 20)")
        params: dict = {}
        if method == "GET":
            for k, v in qs.items():
                params[k] = v[-1] if v else ""
        else:
            params = self._form_or_json(headers, body)
        # GET may also carry query parameters; POST may put them in the query string
        for k, v in qs.items():
            params.setdefault(k, v[-1] if v else "")
        username = params.get("username")
        password = params.get("password")
        if not isinstance(username, str) or not isinstance(password, str) \
                or self.users.get(username) != password:
            raise ApiError(401, "INVALID_CREDENTIALS", "invalid username or password")
        self._login_times.append(now)
        self._session_counter += 1
        sid = f"session-{self._session_counter:06d}"
        self._sessions[sid] = {"sessionId": sid, "userId": username, "vaultId": self.vault_id,
                               "created": now, "lastSeen": now}
        return {"responseStatus": "SUCCESS", "responseMessage": "", "sessionId": sid,
                "userId": username, "vaultIds": [self.vault_id], "vaultId": self.vault_id}

    def _require_session(self, headers: dict[str, str]) -> dict:
        raw = headers.get("authorization", "")
        sid = raw.strip()
        if sid.lower().startswith("bearer "):
            sid = sid[7:].strip()
        sess = self._sessions.get(sid)
        if sess is None:
            raise ApiError(401, "INVALID_SESSION_ID", "session is missing, invalid or expired")
        sess["lastSeen"] = _time.monotonic()
        return sess

    def _session_user(self, headers: dict[str, str]) -> str:
        return self._require_session(headers)["userId"]

    # --- body parsing ----------------------------------------------------------
    @staticmethod
    def _decode_body(body: bytes) -> str:
        try:
            return body.decode("utf-8") if body else ""
        except UnicodeDecodeError:
            raise ApiError(400, "INVALID_ENCODING", "request body is not UTF-8") from None

    @classmethod
    def _form_or_json(cls, headers: dict[str, str], body: bytes) -> dict:
        text = cls._decode_body(body).strip()
        if not text:
            return {}
        ctype = headers.get("content-type", "").lower()
        if text.startswith("{") and ("json" in ctype or "form" not in ctype):
            try:
                value = json.loads(text)
            except json.JSONDecodeError as e:
                raise ApiError(400, "INVALID_JSON", f"invalid JSON: {e}") from None
            if not isinstance(value, dict):
                raise ApiError(400, "INVALID_BODY", "JSON body must be an object")
            return value
        parsed = parse_qs(text, keep_blank_values=True)
        return {k: v[-1] if v else "" for k, v in parsed.items()}

    @classmethod
    def _json_body(cls, headers: dict[str, str], body: bytes) -> dict:
        text = cls._decode_body(body).strip()
        if not text:
            raise ApiError(400, "INVALID_BODY", "request body is required")
        try:
            value = json.loads(text)
        except json.JSONDecodeError as e:
            raise ApiError(400, "INVALID_JSON", f"invalid JSON: {e}") from None
        if not isinstance(value, dict):
            raise ApiError(400, "INVALID_BODY", "JSON body must be an object")
        return value

    # --- jobs ------------------------------------------------------------------
    def _record_job(self, kind: str, response: dict, *, client_id: str | None = None,
                    migration_mode: bool = False, no_triggers: bool = False) -> str:
        self._job_counter += 1
        jid = f"JOB-{self._job_counter:06d}"
        job = {
            "jobId": jid, "type": kind, "status": "COMPLETED", "responseStatus": "SUCCESS",
            "response": response, "clientId": client_id, "migrationMode": migration_mode,
            "noTriggers": no_triggers, "createdAt": None,
        }
        if isinstance(response.get("jobMeta"), dict):
            job["createdAt"] = response["jobMeta"].get("time")
            job["response"] = {k: v for k, v in response.items() if k != "jobMeta"}
        self._jobs[jid] = job
        return jid

    def _job_brief(self, jid: str) -> dict:
        j = self._jobs[jid]
        return {k: j[k] for k in ("jobId", "type", "status", "createdAt")}

    def _job_status(self, jid: str) -> dict:
        if jid not in self._jobs:
            raise ApiError(404, "JOB_NOT_FOUND", f"no job {jid}")
        j = self._jobs[jid]
        return {"responseStatus": "SUCCESS", "responseMessage": "", "jobId": j["jobId"],
                "type": j["type"], "status": j["status"], "createdAt": j["createdAt"],
                "results": j["response"].get("results", []),
                "response": j["response"]}

    # --- clinical data calls ---------------------------------------------------
    def _clinical(self, kind: str, headers: dict[str, str], body: bytes) -> dict:
        payload = self._json_body(headers, body)
        user = self._session_user(headers)
        con = vdb.connect(self.db_path)
        try:
            design = Design.from_json_text(vdb.design_json(con))
            time = vdb.tick(con)
            if kind == "create_subjects":
                results = self._create_subjects(con, design, payload, user, time)
                extra = {}
            elif kind == "set_event_dates":
                results = self._set_event_dates(con, design, payload, user, time)
                extra = {}
            elif kind == "mark_did_not_occur":
                results = self._mark_did_not_occur(con, design, payload, user, time)
                extra = {}
            elif kind == "set_form_data":
                results = self._set_form_data(con, design, payload, user, time)
                extra = {}
            elif kind == "submit_form":
                results, extra = self._submit_form(con, design, payload, user, time)
            else:  # pragma: no cover
                raise ApiError(500, "INTERNAL_ERROR", "unknown clinical call")
            con.commit()
        finally:
            con.close()
        response = {"responseStatus": "SUCCESS", "responseMessage": "", "results": results,
                    "jobMeta": {"time": time}}
        jid = self._record_job(kind, response, client_id=headers.get("x-vaultapi-clientid"))
        out = {k: v for k, v in response.items() if k != "jobMeta"}
        out["jobId"] = jid
        out["jobStatus"] = "COMPLETED"
        out.update(extra)
        return out

    @staticmethod
    def _first_event(design: Design):
        if not design.event_groups:
            return None, None
        eg = sorted(design.event_groups, key=lambda g: g.order)[0]
        if not eg.events:
            return eg, None
        ev = sorted(eg.events, key=lambda e: e.order)[0]
        return eg, ev

    def _ensure_first_event(self, con, design: Design, site: str, subject: str) -> None:
        eg, ev = self._first_event(design)
        if eg is None or ev is None:
            return
        if con.execute("SELECT 1 FROM event_group WHERE site=? AND subject=? AND event_group=? AND "
                       "event_group_seq=1", (site, subject, eg.name)).fetchone() is None:
            con.execute("INSERT INTO event_group VALUES (?, ?, ?, 1, NULL)", (site, subject, eg.name))
        if con.execute("SELECT 1 FROM event WHERE site=? AND subject=? AND event_group=? AND event_group_seq=1 "
                       "AND event=?", (site, subject, eg.name, ev.name)).fetchone() is None:
            con.execute("INSERT INTO event (site, subject, event_group, event_group_seq, event, event_date, "
                        "did_not_occur, dno_reason, load_no) VALUES (?, ?, ?, 1, ?, NULL, 0, NULL, NULL)",
                        (site, subject, eg.name, ev.name))

    def _create_subjects(self, con, design: Design, payload: dict, user: str, time: str) -> list:
        site = payload.get("site")
        subjects = payload.get("subjects")
        if not isinstance(site, str) or not site:
            raise ApiError(400, "INVALID_BODY", "site is required")
        if not isinstance(subjects, list) or not (1 <= len(subjects) <= MAX_SUBJECTS_PER_CALL) \
                or any(not isinstance(s, str) or not s for s in subjects):
            raise ApiError(400, "INVALID_BODY", f"subjects must be 1 to {MAX_SUBJECTS_PER_CALL} names")
        site_ok = con.execute("SELECT 1 FROM site WHERE site = ?", (site,)).fetchone() is not None
        results = []
        for subj in subjects:
            if not site_ok:
                results.append({"id": subj, "status": "FAILURE", "message": "SITE_NOT_FOUND"})
                continue
            exists = con.execute("SELECT 1 FROM subject WHERE site=? AND subject=?", (site, subj)).fetchone()
            if exists is None:
                con.execute("INSERT INTO subject (site, subject, status, source_system, source_id, source_user, "
                            "source_type, source_created, load_no) VALUES (?, ?, 'enrolled', NULL, NULL, NULL, "
                            "NULL, NULL, NULL)", (site, subj))
                vdb.audit(con, time, user, (site, subj), "create")
                self._ensure_first_event(con, design, site, subj)
                results.append({"id": subj, "status": "SUCCESS:CREATED", "event": "created__sys"})
            else:
                self._ensure_first_event(con, design, site, subj)
                results.append({"id": subj, "status": "SUCCESS:UPDATED", "event": "updated__sys"})
        return results

    @staticmethod
    def _event_design(design: Design, eg_name: str, ev_name: str):
        g = design.event_group(eg_name)
        if g is None:
            return None, None
        return g, g.event(ev_name)

    def _event_row(self, con, parts5: tuple):
        return con.execute("SELECT event_date, did_not_occur, dno_reason FROM event WHERE site=? AND subject=? "
                           "AND event_group=? AND event_group_seq=? AND event=?", parts5).fetchone()

    def _validate_event_request(self, con, design: Design, row: dict, *, need_date: bool = False):
        """Returns (error_message | None, parts5 | None, design_event | None)."""
        if not isinstance(row, dict):
            return "INVALID_ITEM", None, None
        vals = [row.get(k) for k in ("site", "subject", "event_group", "event", "event_group_seq")]
        site, subj, eg, ev, egseq = row.get("site"), row.get("subject"), row.get("event_group"), \
            row.get("event"), row.get("event_group_seq")
        if not all(isinstance(v, str) and v for v in (site, subj, eg, ev)):
            return "KEY_INCOMPLETE", None, None
        if isinstance(egseq, bool) or not isinstance(egseq, int) or egseq < 1:
            return "SEQUENCE_INVALID", None, None
        if con.execute("SELECT 1 FROM site WHERE site = ?", (site,)).fetchone() is None:
            return "SITE_NOT_FOUND", None, None
        if con.execute("SELECT 1 FROM subject WHERE site=? AND subject=?", (site, subj)).fetchone() is None:
            return "SUBJECT_NOT_FOUND", None, None
        g, e = self._event_design(design, eg, ev)
        if g is None or e is None:
            return "EVENT_NOT_IN_DESIGN", None, None
        if not g.repeating and egseq != 1:
            return "SEQUENCE_INVALID", None, None
        return None, (site, subj, eg, egseq, ev), e

    def _set_event_dates(self, con, design: Design, payload: dict, user: str, time: str) -> list:
        events = payload.get("events")
        if not isinstance(events, list) or not (1 <= len(events) <= MAX_EVENTS_PER_CALL):
            raise ApiError(400, "INVALID_BODY", f"events must be 1 to {MAX_EVENTS_PER_CALL} objects")
        results = []
        for row in events:
            key = self._event_key_label(row)
            problem, parts, e = self._validate_event_request(con, design, row)
            if problem:
                results.append({"id": key, "status": "FAILURE", "message": problem})
                continue
            date = row.get("date")
            if not isinstance(date, str) or not date:
                results.append({"id": key, "status": "FAILURE", "message": "DATE_REQUIRED"})
                continue
            if not e.has_date:
                results.append({"id": key, "status": "FAILURE", "message": "EVENT_HAS_NO_DATE"})
                continue
            reason = check_date(date)
            if reason:
                results.append({"id": key, "status": "FAILURE", "message": reason})
                continue
            existing = self._event_row(con, parts)
            if existing is not None:
                if existing["did_not_occur"] == 1:
                    results.append({"id": key, "status": "FAILURE", "message": "EVENT_DID_NOT_OCCUR"})
                    continue
                old_date = existing["event_date"]
                con.execute("UPDATE event SET event_date = ? WHERE site=? AND subject=? AND event_group=? AND "
                            "event_group_seq=? AND event=?", (date, *parts))
                vdb.audit(con, time, user, parts, "update", old_date, date)
                results.append({"id": key, "status": "SUCCESS:UPDATED", "event": "updated__sys"})
            else:
                if con.execute("SELECT 1 FROM event_group WHERE site=? AND subject=? AND event_group=? AND "
                               "event_group_seq=?", parts[:4]).fetchone() is None:
                    con.execute("INSERT INTO event_group VALUES (?, ?, ?, ?, NULL)", parts[:4])
                con.execute("INSERT INTO event (site, subject, event_group, event_group_seq, event, event_date, "
                            "did_not_occur, dno_reason, load_no) VALUES (?, ?, ?, ?, ?, ?, 0, NULL, NULL)",
                            (*parts, date))
                vdb.audit(con, time, user, parts, "create", None, date)
                results.append({"id": key, "status": "SUCCESS:CREATED", "event": "created__sys"})
        return results

    def _mark_did_not_occur(self, con, design: Design, payload: dict, user: str, time: str) -> list:
        events = payload.get("events")
        if not isinstance(events, list) or not (1 <= len(events) <= MAX_EVENTS_PER_CALL):
            raise ApiError(400, "INVALID_BODY", f"events must be 1 to {MAX_EVENTS_PER_CALL} objects")
        reasons = set(design.codelists.get("DNOREASON", []))
        results = []
        for row in events:
            key = self._event_key_label(row)
            problem, parts, e = self._validate_event_request(con, design, row)
            if problem:
                results.append({"id": key, "status": "FAILURE", "message": problem})
                continue
            reason = row.get("reason")
            if reason is not None and (not isinstance(reason, str) or (reasons and reason not in reasons)):
                results.append({"id": key, "status": "FAILURE", "message": "CODELIST_CODE_UNKNOWN"})
                continue
            existing = self._event_row(con, parts)
            if existing is not None:
                if existing["event_date"] is not None:
                    results.append({"id": key, "status": "FAILURE", "message": "DATE_ON_DID_NOT_OCCUR"})
                    continue
                old = existing["dno_reason"]
                con.execute("UPDATE event SET did_not_occur = 1, dno_reason = ?, event_date = NULL WHERE "
                            "site=? AND subject=? AND event_group=? AND event_group_seq=? AND event=?",
                            (reason, *parts))
                vdb.audit(con, time, user, parts, "did_not_occur", old, reason)
                results.append({"id": key, "status": "SUCCESS:UPDATED", "event": "updated__sys"})
            else:
                if con.execute("SELECT 1 FROM event_group WHERE site=? AND subject=? AND event_group=? AND "
                               "event_group_seq=?", parts[:4]).fetchone() is None:
                    con.execute("INSERT INTO event_group VALUES (?, ?, ?, ?, NULL)", parts[:4])
                con.execute("INSERT INTO event (site, subject, event_group, event_group_seq, event, event_date, "
                            "did_not_occur, dno_reason, load_no) VALUES (?, ?, ?, ?, ?, NULL, 1, ?, NULL)",
                            (*parts, reason))
                vdb.audit(con, time, user, parts, "did_not_occur", None, reason)
                results.append({"id": key, "status": "SUCCESS:CREATED", "event": "created__sys"})
        return results

    @staticmethod
    def _event_key_label(row) -> str:
        if not isinstance(row, dict):
            return ""
        return "|".join(str(row.get(k, "")) for k in _KEY_FIELDS_5)

    def _decode_value(self, raw):
        """WireValue.to_json(): string, number, bool, or {"value", "unit"}. Returns (text, unit, error)."""
        if isinstance(raw, dict):
            if "value" not in raw:
                return None, None, "ITEM_ENTRY_INVALID"
            if set(raw) - {"value", "unit"}:
                return None, None, "UNKNOWN_FIELD"
            val, unit = raw.get("value"), raw.get("unit")
            if unit is not None and not isinstance(unit, str):
                return None, None, "UNIT_INVALID"
        else:
            val, unit = raw, None
        if isinstance(val, bool):
            text = "true" if val else "false"
        elif isinstance(val, str):
            text = val
        elif isinstance(val, (int, float)):
            text = str(val)
        else:
            return None, None, "VALUE_INVALID"
        return text, unit, None

    def _set_form_data(self, con, design: Design, payload: dict, user: str, time: str) -> list:
        forms = payload.get("forms")
        if not isinstance(forms, list) or not (1 <= len(forms) <= MAX_FORMS_PER_CALL):
            raise ApiError(400, "INVALID_BODY", f"forms must be 1 to {MAX_FORMS_PER_CALL} objects")
        for form_req in forms:
            if not isinstance(form_req, dict):
                raise ApiError(400, "INVALID_BODY", "each form must be an object")
            items = form_req.get("items")
            if not isinstance(items, dict) or not (1 <= len(items) <= MAX_ITEMS_PER_FORM):
                raise ApiError(400, "INVALID_BODY", f"each form carries 1 to {MAX_ITEMS_PER_FORM} items")
            missing = [k for k in _KEY_FIELDS_7 if k not in form_req]
            if missing:
                raise ApiError(400, "INVALID_BODY", f"form key fields missing: {missing}")
        results = []
        for form_req in forms:
            key7 = tuple(form_req.get(k) for k in _KEY_FIELDS_7)
            label = "|".join(str(k) for k in key7)
            con.execute("SAVEPOINT api_form")
            try:
                result = self._set_one_form(con, design, form_req, key7, user, time)
                if result["status"].startswith("FAILURE"):
                    con.execute("ROLLBACK TO api_form")
                con.execute("RELEASE api_form")
                results.append(result)
            except ApiError:
                con.execute("ROLLBACK TO api_form")
                con.execute("RELEASE api_form")
                raise
            except Exception as e:  # keep other forms working; report the failure
                con.execute("ROLLBACK TO api_form")
                con.execute("RELEASE api_form")
                results.append({"id": label, "status": "FAILURE", "message": str(e)})
        return results

    def _set_one_form(self, con, design: Design, form_req: dict, key7: tuple, user: str, time: str) -> dict:
        site, subj, eg, egseq, ev, fname, fseq = key7
        label = "|".join(str(k) for k in key7)
        if not all(isinstance(v, str) and v for v in (site, subj, eg, ev, fname)):
            return {"id": label, "status": "FAILURE", "message": "KEY_INCOMPLETE"}
        if isinstance(egseq, bool) or not isinstance(egseq, int) or egseq < 1 \
                or isinstance(fseq, bool) or not isinstance(fseq, int) or fseq < 1:
            return {"id": label, "status": "FAILURE", "message": "SEQUENCE_INVALID"}
        if con.execute("SELECT 1 FROM site WHERE site=?", (site,)).fetchone() is None:
            return {"id": label, "status": "FAILURE", "message": "SITE_NOT_FOUND"}
        row = self._event_row(con, (site, subj, eg, egseq, ev))
        if con.execute("SELECT 1 FROM subject WHERE site=? AND subject=?", (site, subj)).fetchone() is None \
                or row is None:
            return {"id": label, "status": "FAILURE", "message": "EVENT_NOT_FOUND"}
        if row["did_not_occur"] == 1:
            return {"id": label, "status": "FAILURE", "message": "EVENT_DID_NOT_OCCUR"}
        g = design.event_group(eg)
        e = g.event(ev) if g else None
        form = design.form(fname)
        if e is None or form is None or fname not in e.forms:
            return {"id": label, "status": "FAILURE", "message": "FORM_NOT_IN_EVENT"}
        if not form.repeating and fseq != 1:
            return {"id": label, "status": "FAILURE", "message": "SEQUENCE_INVALID"}
        externally_owned = form_req.get("externally_owned", True)
        if not isinstance(externally_owned, bool):
            externally_owned = bool(externally_owned)
        # decode and validate every item before writing anything
        planned = []  # (item_group_name, item_def, text, unit_or_none, change_reason)
        item_index: dict[str, tuple] = {}
        for ig in form.item_groups:
            for it in ig.items:
                item_index[it.name] = (ig, it)
        for name, entry in form_req["items"].items():
            if not isinstance(name, str) or name not in item_index:
                return {"id": label, "status": "FAILURE", "message": f"ITEM_NOT_IN_FORM: {name}"}
            ig, it = item_index[name]
            if it.derived_by:
                return {"id": label, "status": "FAILURE", "message": f"ITEM_NOT_WRITABLE: {name}"}
            if not isinstance(entry, dict) or "value" not in entry:
                return {"id": label, "status": "FAILURE", "message": f"ITEM_ENTRY_INVALID: {name}"}
            if set(entry) - {"value", "change_reason"}:
                return {"id": label, "status": "FAILURE", "message": f"UNKNOWN_FIELD: {name}"}
            change_reason = entry.get("change_reason")
            if change_reason is not None and not isinstance(change_reason, str):
                return {"id": label, "status": "FAILURE", "message": f"CHANGE_REASON_INVALID: {name}"}
            text, unit, problem = self._decode_value(entry.get("value"))
            if problem:
                return {"id": label, "status": "FAILURE", "message": f"{problem}: {name}"}
            if unit is not None and it.type != "unit":
                return {"id": label, "status": "FAILURE", "message": f"UNIT_NOT_ALLOWED: {name}"}
            if text == "":
                planned.append((ig.name, it, "", None, change_reason))
                continue
            stored_unit = None
            if it.type == "unit":
                stored_unit = unit if unit is not None else design.unit_codelists[it.unit_codelist]["default"]
            reason = check_value(design, it, text, unit)
            if reason:
                return {"id": label, "status": "FAILURE", "message": f"VALUE_INVALID: {name}: {reason}"}
            planned.append((ig.name, it, text, stored_unit, change_reason))
        form_exists = con.execute("SELECT 1 FROM form WHERE site=? AND subject=? AND event_group=? AND "
                                  "event_group_seq=? AND event=? AND form=? AND form_seq=?",
                                  key7).fetchone() is not None
        if not form_exists:
            con.execute("INSERT INTO form (site, subject, event_group, event_group_seq, event, form, form_seq, "
                        "status, source_system, source_id, source_user, source_type, source_created, load_no) "
                        "VALUES (?, ?, ?, ?, ?, ?, ?, 'in_progress', NULL, NULL, NULL, NULL, NULL, NULL)", key7)
            vdb.audit(con, time, user, key7, "create")
        for ig_name, it, text, stored_unit, change_reason in planned:
            ig_key = (*key7, ig_name, 1)
            same_group = [p for p in planned if p[0] == ig_name]
            existing_item = con.execute(
                "SELECT value, unit FROM item WHERE site=? AND subject=? AND event_group=? AND event_group_seq=? "
                "AND event=? AND form=? AND form_seq=? AND item_group=? AND item_group_seq=? AND item=?",
                (*ig_key, it.name)).fetchone()
            if text == "":
                if existing_item is not None:
                    con.execute("DELETE FROM item WHERE site=? AND subject=? AND event_group=? AND event_group_seq=? "
                                "AND event=? AND form=? AND form_seq=? AND item_group=? AND item_group_seq=? AND "
                                "item=?", (*ig_key, it.name))
                    vdb.audit(con, time, user, (*ig_key, it.name), "delete", existing_item["value"], None,
                              change_reason or "api")
                continue
            if existing_item is None and con.execute(
                    "SELECT 1 FROM item_group WHERE site=? AND subject=? AND event_group=? AND event_group_seq=? "
                    "AND event=? AND form=? AND form_seq=? AND item_group=? AND item_group_seq=?", ig_key
            ).fetchone() is None:
                con.execute("INSERT INTO item_group VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, NULL)", ig_key)
            ikey = (*ig_key, it.name)
            if existing_item is None:
                con.execute(
                    "INSERT INTO item (site, subject, event_group, event_group_seq, event, form, form_seq, "
                    "item_group, item_group_seq, item, value, unit, written_by, source_system, source_id, "
                    "source_user, source_type, source_created, load_no) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, "
                    "?, 'api', NULL, NULL, NULL, NULL, NULL, NULL)", (*ikey, text, stored_unit))
                vdb.audit(con, time, user, ikey, "insert", None, text, change_reason or "api")
            else:
                con.execute(
                    "UPDATE item SET value=?, unit=?, written_by='api' WHERE site=? AND subject=? AND "
                    "event_group=? AND event_group_seq=? AND event=? AND form=? AND form_seq=? AND item_group=? "
                    "AND item_group_seq=? AND item=?", (text, stored_unit, *ikey))
                vdb.audit(con, time, user, ikey, "update", existing_item["value"], text, change_reason or "api")
        return {"id": label, "status": "SUCCESS:UPDATED" if form_exists else "SUCCESS:CREATED",
                "event": "updated__sys" if form_exists else "created__sys",
                "externally_owned": externally_owned}

    def _submit_form(self, con, design: Design, payload: dict, user: str, time: str) -> tuple[list, dict]:
        missing = [k for k in _KEY_FIELDS_7 if k not in payload]
        if missing:
            raise ApiError(400, "INVALID_BODY", f"form key fields missing: {missing}")
        key7 = tuple(payload.get(k) for k in _KEY_FIELDS_7)
        label = "|".join(str(k) for k in key7)
        site, subj, eg, egseq, ev, fname, fseq = key7
        if not all(isinstance(v, str) and v for v in (site, subj, eg, ev, fname)) \
                or any(isinstance(v, bool) or not isinstance(v, int) for v in (egseq, fseq)):
            return [{"id": label, "status": "FAILURE", "message": "KEY_INCOMPLETE"}], {"rule_effects": {}}
        row = con.execute("SELECT status FROM form WHERE site=? AND subject=? AND event_group=? AND "
                          "event_group_seq=? AND event=? AND form=? AND form_seq=?", key7).fetchone()
        if row is None:
            return [{"id": label, "status": "FAILURE", "message": "FORM_NOT_FOUND"}], {"rule_effects": {}}
        con.execute("UPDATE form SET status = 'submitted' WHERE site=? AND subject=? AND event_group=? AND "
                    "event_group_seq=? AND event=? AND form=? AND form_seq=?", key7)
        vdb.audit(con, time, user, key7, "submit", row["status"], "submitted")
        effects = run_rules(con, design, None, time, only_form_key=key7)
        return [{"id": label, "status": "SUCCESS:UPDATED", "event": "updated__sys"}], {"rule_effects": effects}

    # --- /vobjects -------------------------------------------------------------
    def _ensure_vobject_table(self, con) -> None:
        con.execute(VOBJECT_DDL)

    def _vobjects_post(self, object_name: str, headers: dict[str, str], body: bytes) -> dict:
        payload = self._json_body(headers, body)
        records = payload.get("records")
        if not isinstance(records, list) or not (1 <= len(records) <= MAX_RECORDS_PER_REQUEST):
            raise ApiError(400, "INVALID_BODY", f"records must be 1 to {MAX_RECORDS_PER_REQUEST} objects")
        canonical: list[tuple[str, str]] = []
        seen: set[str] = set()
        size = 0
        for rec in records:
            if not isinstance(rec, dict):
                raise ApiError(400, "INVALID_BODY", "each record must be an object")
            id_param = rec.get("idParam")
            if not isinstance(id_param, str) or not id_param:
                raise ApiError(400, "INVALID_BODY", "each record needs a non-empty string idParam")
            if id_param in seen:
                raise ApiError(400, "DUPLICATE_ID_PARAM",
                               "a duplicate idParam fails the whole batch")
            seen.add(id_param)
            fields = {k: v for k, v in rec.items() if k != "idParam"}
            text = json.dumps(fields, sort_keys=True, ensure_ascii=False, separators=(",", ":"))
            size += len(text.encode("utf-8"))
            canonical.append((id_param, text))
        if size > MAX_BYTES_PER_REQUEST:
            raise ApiError(400, "BATCH_TOO_LARGE", "a bulk request carries at most 50 MB")
        user = self._session_user(headers)
        client_id = headers.get("x-vaultapi-clientid")
        migration_mode = headers.get("x-vaultapi-migrationmode", "").lower() == "true"
        no_triggers = headers.get("x-vaultapi-notriggers", "").lower() == "true"
        con = vdb.connect(self.db_path)
        try:
            self._ensure_vobject_table(con)
            time = vdb.tick(con)
            results = []
            for id_param, text in canonical:
                existing = con.execute("SELECT fields_json FROM vobject_record WHERE object=? AND id_param=?",
                                       (object_name, id_param)).fetchone()
                if existing is None:
                    con.execute("INSERT INTO vobject_record (object, id_param, fields_json, created_at, updated_at) "
                                "VALUES (?, ?, ?, ?, ?)", (object_name, id_param, text, time, time))
                    self._audit_vobject(con, time, user, object_name, id_param, "create", None, text,
                                        client_id, migration_mode, no_triggers)
                    results.append({"id_param_value": id_param, "status": "SUCCESS",
                                    "event": "created__sys", "errors": []})
                elif existing["fields_json"] == text:
                    con.execute("UPDATE vobject_record SET updated_at=? WHERE object=? AND id_param=?",
                                (time, object_name, id_param))
                    results.append({"id_param_value": id_param, "status": "WARNING",
                                    "event": "updated__sys", "errors": []})
                else:
                    con.execute("UPDATE vobject_record SET fields_json=?, updated_at=? WHERE object=? AND "
                                "id_param=?", (text, time, object_name, id_param))
                    self._audit_vobject(con, time, user, object_name, id_param, "update",
                                        existing["fields_json"], text, client_id, migration_mode, no_triggers)
                    results.append({"id_param_value": id_param, "status": "SUCCESS",
                                    "event": "updated__sys", "errors": []})
            con.commit()
        finally:
            con.close()
        response = {"responseStatus": "SUCCESS", "responseMessage": "",
                    "data": {"results": results}, "jobMeta": {"time": time}}
        jid = self._record_job(f"vobjects:{object_name}", response, client_id=client_id,
                               migration_mode=migration_mode, no_triggers=no_triggers)
        return {"responseStatus": "SUCCESS", "responseMessage": "", "jobId": jid,
                "jobStatus": "COMPLETED", "data": {"results": results}}

    def _audit_vobject(self, con, time: str, user: str, object_name: str, id_param: str, action: str,
                       old, new, client_id, migration_mode: bool, no_triggers: bool) -> None:
        seq = con.execute("SELECT COALESCE(MAX(seq), 0) + 1 FROM vault_audit").fetchone()[0]
        reason = f"api client={client_id or 'unknown'} migration_mode={str(migration_mode).lower()} " \
                 f"no_triggers={str(no_triggers).lower()}"
        con.execute("INSERT INTO vault_audit (seq, time, user, object_level, object_key, action, old, new, reason) "
                    "VALUES (?, ?, ?, 'vobject', ?, ?, ?, ?, ?)",
                    (seq, time, user, f"{object_name}|{id_param}", action, old, new, reason))

    def _vobjects_get(self, object_name: str, headers: dict[str, str], qs: dict) -> dict:
        con = vdb.connect(self.db_path)
        try:
            has_table = con.execute("SELECT 1 FROM sqlite_master WHERE type='table' AND name=?",
                                    (VOBJECT_TABLE,)).fetchone() is not None
            if not has_table:
                return {"responseStatus": "SUCCESS", "responseMessage": "", "data": []}
            want = (qs.get("idParam") or qs.get("id") or [None])[-1]
            if want:
                row = con.execute("SELECT fields_json FROM vobject_record WHERE object=? AND id_param=?",
                                  (object_name, want)).fetchone()
                rows = [] if row is None else [self._vobject_row(want, row["fields_json"])]
            else:
                rows = [self._vobject_row(idp, f) for idp, f in con.execute(
                    "SELECT id_param, fields_json FROM vobject_record WHERE object=? ORDER BY id_param",
                    (object_name,))]
            return {"responseStatus": "SUCCESS", "responseMessage": "", "data": rows}
        finally:
            con.close()

    @staticmethod
    def _vobject_row(id_param: str, fields_json: str) -> dict:
        row = {"id": id_param, "id_param": id_param}
        row.update(json.loads(fields_json))
        return row

    # --- VQL -------------------------------------------------------------------
    def _query(self, method: str, headers: dict[str, str], qs: dict, body: bytes) -> dict:
        if method == "GET":
            q = qs["q"][0] if "q" in qs else None
            if q is not None and len(q) > MAX_GET_QUERY:
                raise ApiError(400, "QUERY_TOO_LONG", f"GET query is at most {MAX_GET_QUERY} characters")
            next_token = (qs.get("next_page") or [None])[-1]
        else:
            text = self._decode_body(body).strip()
            ctype = headers.get("content-type", "").lower()
            params = {}
            if text.startswith("{"):
                try:
                    params = json.loads(text)
                except json.JSONDecodeError as e:
                    raise ApiError(400, "INVALID_JSON", f"invalid JSON: {e}") from None
                if not isinstance(params, dict):
                    raise ApiError(400, "INVALID_BODY", "JSON body must be an object")
            else:
                parsed = parse_qs(text, keep_blank_values=True)
                params = {k: v[-1] if v else "" for k, v in parsed.items()}
            for k, v in qs.items():
                params.setdefault(k, v[-1] if v else "")
            q = params.get("q")
            if not isinstance(q, str) and q is not None:
                raise ApiError(400, "INVALID_BODY", "q must be a string")
            if q is not None and len(q) > MAX_POST_QUERY:
                raise ApiError(400, "QUERY_TOO_LONG", f"POST query is at most {MAX_POST_QUERY} characters")
            next_token = params.get("next_page")
        offset = 0
        if next_token:
            try:
                decoded = json.loads(base64.urlsafe_b64decode(next_token.encode("ascii")).decode("utf-8"))
                q = decoded["q"]
                offset = int(decoded["offset"])
            except Exception:
                raise ApiError(400, "INVALID_CURSOR", "next_page cursor is not valid") from None
        if not isinstance(q, str) or not q.strip():
            raise ApiError(400, "INVALID_QUERY", "the q parameter (VQL) is required")
        parsed = _parse_vql(q.strip())
        con = vdb.connect(self.db_path)
        try:
            return self._run_vql(con, parsed, q.strip(), offset, headers)
        finally:
            con.close()

    def _run_vql(self, con, parsed: _VqlQuery, raw_q: str, offset: int, headers: dict[str, str]) -> dict:
        object_raw = parsed.object_name
        canonical_obj = _OBJECT_ALIASES.get(object_raw, object_raw)
        builtin = _CASEBOOK_TABLES.get(canonical_obj)
        vobject = builtin is None
        if builtin is not None:
            table, allowed_cols = builtin
            allowed = set(allowed_cols) | {"id"}
        else:
            if not _ident(object_raw):
                raise ApiError(400, "INVALID_QUERY", "invalid object name")
            table, allowed_cols, allowed = VOBJECT_TABLE, (), None
            has_table = con.execute("SELECT 1 FROM sqlite_master WHERE type='table' AND name=?",
                                    (VOBJECT_TABLE,)).fetchone() is not None
            if not has_table:
                fields = parsed.fields
                return self._vql_response(parsed, [], 0, offset, object_raw, None, raw_q, headers,
                                          empty_fields=fields)
        if parsed.fields != ["*"]:
            for f in parsed.fields:
                if builtin is not None and f not in allowed:
                    raise ApiError(400, "INVALID_QUERY", f"unknown field {f!r} of {object_raw}")
                if vobject and not _ident(f):
                    raise ApiError(400, "INVALID_QUERY", f"invalid field {f!r}")

        def column(field: str) -> str:
            if builtin is not None:
                if field == "id":
                    parts = {
                        "item": ("site", "subject", "event_group", "event_group_seq", "event", "form",
                                 "form_seq", "item_group", "item_group_seq", "item"),
                        "form": ("site", "subject", "event_group", "event_group_seq", "event", "form",
                                 "form_seq"),
                        "event": ("site", "subject", "event_group", "event_group_seq", "event"),
                        "subject": ("site", "subject"),
                    }[canonical_obj]
                    return " || '|' || ".join(f't."{c}"' for c in parts)
                if field not in allowed_cols:
                    raise ApiError(400, "INVALID_QUERY", f"unknown field {field!r} of {object_raw}")
                return f'"{field}"'
            if field in ("id", "id_param"):
                return "t.id_param"
            if not _ident(field):
                raise ApiError(400, "INVALID_QUERY", f"invalid field {field!r}")
            return f"json_extract(t.fields_json, '$.{field}')"

        where_sql: list[str] = []
        where_args: list = []
        for field, op, values in parsed.conditions:
            if builtin is not None:
                if field not in allowed_cols:
                    if field == "id":
                        raise ApiError(400, "INVALID_QUERY", "id is not a filterable field of this object")
                    raise ApiError(400, "INVALID_QUERY", f"unknown field {field!r} of {object_raw}")
                col = f'"{field}"'
            else:
                if not _ident(field):
                    raise ApiError(400, "INVALID_QUERY", f"invalid field {field!r}")
                col = "t.id_param" if field in ("id", "id_param") \
                    else f"json_extract(t.fields_json, '$.{field}')"
            if op == "CONTAINS":
                ph = ", ".join("?" for _ in values)
                where_sql.append(f"{col} IN ({ph})")
                where_args.extend(_literal_value(field, v) for v in values)
            else:
                where_sql.append(f"{col} {op} ?")
                where_args.append(_literal_value(field, values[0]))
        order_sql = ""
        if parsed.order:
            f, direction = parsed.order
            order_sql = f" ORDER BY {column(f)} {direction}"
        if vobject:
            base_from = f"{VOBJECT_TABLE} t WHERE t.object = ?"
            base_args: list = [object_raw]
        else:
            base_from = f'"{table}" t'
            base_args = []
        if where_sql:
            base_from += (" AND " if vobject else " WHERE ") + " AND ".join(where_sql)
        count_sql = f"SELECT COUNT(*) FROM {base_from}"
        total = con.execute(count_sql, base_args + where_args).fetchone()[0]
        rows: list[dict] = []
        if parsed.page_size > 0:
            data_sql = f"SELECT * FROM {base_from}{order_sql} LIMIT ? OFFSET ?"
            fetched = con.execute(data_sql, base_args + where_args + [parsed.page_size, offset]).fetchall()
            for r in fetched:
                rows.append(self._vql_row(r, canonical_obj, builtin, parsed.fields, object_raw))
        next_page = None
        page_url = None
        if parsed.page_size > 0 and offset + len(rows) < total:
            token = base64.urlsafe_b64encode(json.dumps(
                {"q": raw_q, "offset": offset + len(rows)}, separators=(",", ":")).encode("utf-8")).decode("ascii")
            next_page = token
            page_url = f"/api/{self.version}/query?next_page={token}"
        return self._vql_response(parsed, rows, total, offset, object_raw, next_page, raw_q, headers,
                                  page_url=page_url)

    @staticmethod
    def _vql_row(row, canonical_obj: str, builtin, fields: list[str], object_raw: str) -> dict:
        if builtin is not None:
            cols = list(row.keys())
            base = {c: row[c] for c in cols}
            key_fields = {
                "item": 10, "form": 7, "event": 5, "subject": 2,
            }.get(canonical_obj, 0)
            if key_fields:
                base["id"] = "|".join(str(base[c]) for c in (
                    "site", "subject", "event_group", "event_group_seq", "event", "form", "form_seq",
                    "item_group", "item_group_seq", "item")[:key_fields])
            if fields == ["*"]:
                return base
            return {f: base.get(f) for f in fields}
        idp = row["id_param"]
        base = {"id": idp, "id_param": idp}
        base.update(json.loads(row["fields_json"]))
        if fields == ["*"]:
            return base
        return {f: base.get(f) for f in fields}

    def _vql_response(self, parsed: _VqlQuery, rows: list[dict], total: int, offset: int,
                      object_raw: str, next_page: str | None, raw_q: str, headers: dict[str, str],
                      *, page_url: str | None = None, empty_fields: list[str] | None = None) -> dict:
        details = {"object": object_raw, "pageSize": parsed.page_size, "total": total, "offset": offset}
        if headers.get("x-vaultapi-describequery", "").lower() == "true":
            if empty_fields:
                fields = empty_fields
            elif parsed.fields == ["*"]:
                fields = sorted(rows[0].keys()) if rows else []
            else:
                fields = list(parsed.fields)
            details["describeQuery"] = {"object": object_raw, "fields": fields}
        out = {"responseStatus": "SUCCESS", "responseMessage": "", "responseDetails": details,
               "data": rows}
        if next_page:
            out["next_page"] = next_page
            out["page_url"] = page_url
        return out


class _Handler(BaseHTTPRequestHandler):
    api: VaultApiServer
    protocol_version = "HTTP/1.1"
    server_version = "vaultsim-http/1"
    sys_version = ""

    def log_message(self, fmt, *args):  # silence the test double
        return

    def _read_body(self) -> bytes:
        length = self.headers.get("Content-Length")
        if length is None:
            return b""
        try:
            n = int(length)
        except ValueError:
            raise ApiError(400, "INVALID_LENGTH", "Content-Length is not a number") from None
        if n < 0 or n > MAX_BODY:
            raise ApiError(413, "BODY_TOO_LARGE", "request body is too large")
        return self.rfile.read(n)

    def _respond(self, method: str) -> None:
        try:
            body = self._read_body()
            hdrs = {k.lower(): v for k, v in self.headers.items()}
            status, headers, payload = self.api.handle(method, self.path, hdrs, body)
        except ApiError as e:
            status, headers = e.status, self.api._response_headers()
            payload = json.dumps(_error_payload(e.error_type, e.message),
                                 ensure_ascii=False, separators=(",", ":")).encode("utf-8")
        self.close_connection = True
        self.send_response(status)
        for k, v in headers.items():
            self.send_header(k, v)
        self.send_header("Content-Length", str(len(payload)))
        self.send_header("Connection", "close")
        self.end_headers()
        self.wfile.write(payload)

    def do_GET(self):  # noqa: N802
        self._respond("GET")

    def do_POST(self):  # noqa: N802
        self._respond("POST")

    def do_PUT(self):  # noqa: N802
        self._respond("PUT")

    def do_DELETE(self):  # noqa: N802
        self._respond("DELETE")


__all__ = ["VaultApiServer", "PUBLIC_SOURCES", "ApiError"]
