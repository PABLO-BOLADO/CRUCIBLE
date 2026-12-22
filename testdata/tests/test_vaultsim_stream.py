"""vaultsim.stream.v1 (L1): load via stdin and extract via stdout, no plaintext on disk."""

from __future__ import annotations

import hashlib
import json
import os
import sqlite3
import subprocess
import sys
from pathlib import Path
from urllib.error import HTTPError
from urllib.parse import urlencode
from urllib.request import Request, urlopen

import pytest

from vaultsim.extract import extract, extract_files
from vaultsim.http_api import VaultApiServer
from vaultsim.loader import PackageRejected, load_package
from vaultsim.stream import (
    CONTENT_TYPE,
    StreamRejected,
    encode_stream,
    parse_stream,
)
from vaultsim.template import write_package

VAULTSIM_DIR = Path(__file__).resolve().parents[1] / "vaultsim"
SITE = "005"
SUBJ = "XP301-005-0001"
USER = "cdms.migration.user"
PASSWORD = "vaultsim"
PROV = {"source_system": "LEGACY-EDC", "source_user": "site005.crc1", "source_type": "migration",
        "source_created": "2024-04-02T09:00:00Z"}


def ev(event, date="2024-04-02", subject=SUBJ, site=SITE, **kw):
    r = {"site": site, "subject": subject, "event_group": event, "event_group_seq": "1", "event": event,
         "event_date": date, "did_not_occur": "false", **PROV, "source_id": f"{subject}/{event}"}
    r.update(kw)
    return r


def key(event, form, igseq="1", subject=SUBJ, site=SITE, form_seq="1", eg=None):
    return {"site": site, "subject": subject, "event_group": eg or event, "event_group_seq": "1", "event": event,
            "form": form, "form_seq": form_seq, "item_group": form, "item_group_seq": str(igseq), **PROV}


def dm(**kw):
    r = {**key("SCR", "DM"), "RFICDAT": "2024-04-01", "BRTHDAT": "1970-06-15", "AGE": "50", "AGEU": "YEARS",
         "SEX": "F", "RACE": "WHITE", "COUNTRY": "USA"}
    r.update(kw)
    return r


def vs(event="SCR", **kw):
    r = {**key(event, "VS"), "VSPERF": "Y", "VSORRES_SYSBP": "120", "VSORRES_SYSBP__UNIT": "MMHG",
         "VSORRES_DIABP": "80", "VSORRES_DIABP__UNIT": "MMHG", "VSORRES_TEMP": "36.8",
         "VSORRES_TEMP__UNIT": "C", "VSORRES_WEIGHT": "80.0", "VSORRES_WEIGHT__UNIT": "KG",
         "VSORRES_HEIGHT": "175.0", "VSORRES_HEIGHT__UNIT": "CM"}
    r.update(kw)
    return r


def lb(event, igseq, test="ALB", **kw):
    r = {**key(event, "LB", igseq), "LBSRC": "CENTRAL", "LBDAT": "2024-04-02", "LBTESTCD": test,
         "LBORRES": "4.1", "LBORRESU": "G_DL"}
    r.update(kw)
    return r


def make_package(tmp_path, design) -> Path:
    p = tmp_path / "pkg"
    write_package(
        p, design,
        events=[ev("SCR"), ev("BL", "2024-04-20"), ev("LOGS", None)],
        forms={"DM": [dm()],
               "VS": [vs(), vs("BL", VSORRES_HEIGHT="", VSORRES_HEIGHT__UNIT="")],
               "LB": [lb("SCR", 1), lb("SCR", 2, "ALP", LBORRES="80", LBORRESU="U_L")],
               "AE": [{**key("LOGS", "AE"), "AETERM": "Headache", "AESTDAT": "2024-05-UN", "AESER": "N"}]},
    )
    return p


def package_files(pkg_dir: Path) -> list[tuple[str, bytes]]:
    out: list[tuple[str, bytes]] = []
    manifest = pkg_dir / "crucible_manifest.json"
    if manifest.exists():
        out.append(("crucible_manifest.json", manifest.read_bytes()))
    for p in sorted((pkg_dir / "data").glob("*.csv")):
        out.append((f"data/{p.name}", p.read_bytes()))
    return out


def run_cli(args, *, cwd, stdin_bytes=None):
    env = dict(os.environ)
    env["PYTHONPATH"] = str(VAULTSIM_DIR)
    return subprocess.run(
        [sys.executable, "-m", "vaultsim", *args],
        input=stdin_bytes, capture_output=True, cwd=cwd, env=env, check=False,
    )


def sqlite_sha(path: Path) -> str:
    from crucible_testdata.determinism import sqlite_dump_sha256

    return sqlite_dump_sha256(path)


def test_stream_roundtrip_matches_file_mode_and_writes_no_files(tmp_path, vault_copy, design):
    pkg = make_package(tmp_path, design)
    files = package_files(pkg)
    stream = encode_stream("package", files)
    assert stream == encode_stream("package", files)  # deterministic

    db_file = tmp_path / "vault_file.db"
    db_stream = tmp_path / "vault_stream.db"
    db_file.write_bytes(vault_copy.read_bytes())
    db_stream.write_bytes(vault_copy.read_bytes())

    res_file = load_package(db_file, pkg, rules=True)

    work_load = tmp_path / "empty_load"
    work_extract = tmp_path / "empty_extract"
    work_load.mkdir()
    work_extract.mkdir()
    proc = run_cli(["load", "--stdin", "--db", str(db_stream), "--rules", "on"],
                   cwd=work_load, stdin_bytes=stream)
    assert proc.returncode == 0, proc.stderr.decode("utf-8", "replace")
    answer = json.loads(proc.stdout.decode("utf-8"))
    assert answer["load_no"] == res_file.load_no
    assert answer["package_hash"] == res_file.package_hash
    assert answer["counts"] == res_file.counts
    assert answer["rule_effects"] == res_file.rule_effects
    assert list(work_load.iterdir()) == []

    # The vault after the stream load is the same database as after the file load.
    assert sqlite_sha(db_stream) == sqlite_sha(db_file)

    # Readback through the stream equals the file extract, file by file.
    out_dir = tmp_path / "extract_files"
    counts = extract(db_file, out_dir)
    file_extract = {p.name: p.read_bytes() for p in sorted(out_dir.glob("*.csv"))}
    assert set(file_extract) == set(counts)
    proc = run_cli(["extract", str(db_stream), "--stdout"], cwd=work_extract)
    assert proc.returncode == 0, proc.stderr.decode("utf-8", "replace")
    assert list(work_extract.iterdir()) == []
    stream_extract = parse_stream(proc.stdout, expected_kind="extract")
    assert set(stream_extract) == set(file_extract)
    for name, data in file_extract.items():
        assert stream_extract[name] == data

    # The in-memory extract API agrees as well.
    extracted = extract_files(db_stream)
    assert {name: bytes(data) for name, data in extracted.items()} == file_extract

    # The package stream itself is validated before any row is loaded.
    assert "data/DM.csv" in parse_stream(stream, expected_kind="package")


def test_stream_with_altered_hash_is_rejected_before_loading(tmp_path, vault_copy, design):
    pkg = make_package(tmp_path, design)
    stream = encode_stream("package", package_files(pkg))

    # 1. A changed payload byte is detected by the frame SHA-256.
    header_end = stream.index(b"\n", stream.index(b"@@vaultsim.stream.v1 file")) + 1
    tampered_payload = bytearray(stream)
    tampered_payload[header_end] = ord("X") if tampered_payload[header_end] != ord("X") else ord("Y")
    with pytest.raises(StreamRejected, match="SHA-256 mismatch|header disagrees|manifest"):
        parse_stream(bytes(tampered_payload), expected_kind="package")

    # 2. A manifest hash that disagrees with the frame header is refused.
    manifest_text = stream.split(b"\n", 1)[0]
    marker = b'"sha256":"'
    pos = manifest_text.index(marker) + len(marker)
    altered = bytearray(stream)
    altered[pos] = ord("0") if altered[pos] != ord("0") else ord("1")
    with pytest.raises(StreamRejected):
        parse_stream(bytes(altered), expected_kind="package")

    # Through the CLI: exit code 2, nothing loaded, no files created.
    db = tmp_path / "v.db"
    db.write_bytes(vault_copy.read_bytes())
    before = sqlite_sha(db)
    work = tmp_path / "work"
    work.mkdir()
    proc = run_cli(["load", "--stdin", "--db", str(db)], cwd=work, stdin_bytes=bytes(tampered_payload))
    assert proc.returncode == 2
    assert proc.stderr.startswith(b"package refused:")
    assert list(work.iterdir()) == []
    assert sqlite_sha(db) == before
    con = sqlite3.connect(db)
    assert con.execute("SELECT COUNT(*) FROM load_log").fetchone()[0] == 0
    con.close()

    # A stream of the wrong kind is refused too.
    extract_stream = encode_stream("extract", [("events.csv", b"site\n")])
    with pytest.raises(StreamRejected, match="expected a 'package' stream"):
        parse_stream(extract_stream, expected_kind="package")


def test_http_stream_load_and_extract(tmp_path, vault_copy, design):
    pkg = make_package(tmp_path, design)
    stream = encode_stream("package", package_files(pkg))
    db_file = tmp_path / "file.db"
    db_http = tmp_path / "http.db"
    db_file.write_bytes(vault_copy.read_bytes())
    db_http.write_bytes(vault_copy.read_bytes())
    res_file = load_package(db_file, pkg, rules=True)
    out_dir = tmp_path / "x"
    extract(db_file, out_dir)
    expected_extract = {p.name: p.read_bytes() for p in sorted(out_dir.glob("*.csv"))}

    server = VaultApiServer(db_http, users={USER: PASSWORD}, vault_id="http-stream")
    with server:
        base = server.base_url
        req = Request(base + "/api/26.1/auth", data=urlencode({"username": USER, "password": PASSWORD}).encode(),
                      headers={"Content-Type": "application/x-www-form-urlencoded"}, method="POST")
        with urlopen(req) as r:
            sess = json.loads(r.read().decode("utf-8"))["sessionId"]

        def call(method, path, *, data=None, headers=None):
            try:
                with urlopen(Request(base + path, data=data, headers=headers or {}, method=method)) as r:
                    return r.status, r.read(), dict(r.headers)
            except HTTPError as e:
                return e.code, e.read(), dict(e.headers)

        # Authentication is required.
        status, _, _ = call("POST", "/api/26.1/vaultsim/load?rules=on", data=stream,
                            headers={"Content-Type": CONTENT_TYPE})
        assert status == 401

        status, body, _ = call(
            "POST", "/api/26.1/vaultsim/load?rules=on", data=stream,
            headers={"Authorization": sess, "Content-Type": CONTENT_TYPE},
        )
        assert status == 200, body
        answer = json.loads(body.decode("utf-8"))
        assert answer["load_no"] == res_file.load_no
        assert answer["package_hash"] == res_file.package_hash
        assert answer["counts"] == res_file.counts
        assert answer["rule_effects"] == res_file.rule_effects
        assert sqlite_sha(db_http) == sqlite_sha(db_file)

        status, body, hdrs = call("GET", "/api/26.1/vaultsim/extract", headers={"Authorization": sess})
        assert status == 200
        assert hdrs.get("Content-Type") == CONTENT_TYPE
        parsed = parse_stream(body, expected_kind="extract")
        assert {k: bytes(v) for k, v in parsed.items()} == expected_extract

        # Tampered stream over HTTP: 400 INVALID_STREAM, nothing loaded.
        bad = bytearray(stream)
        hdr_end = bad.index(b"\n", bad.index(b"@@vaultsim.stream.v1 file")) + 1
        bad[hdr_end] = ord("X") if bad[hdr_end] != ord("X") else ord("Y")
        status, body, _ = call(
            "POST", "/api/26.1/vaultsim/load", data=bytes(bad),
            headers={"Authorization": sess, "Content-Type": CONTENT_TYPE},
        )
        assert status == 400
        assert json.loads(body.decode("utf-8"))["errors"][0]["type"] == "INVALID_STREAM"

        # Wrong content type is refused.
        status, _, _ = call(
            "POST", "/api/26.1/vaultsim/load", data=stream,
            headers={"Authorization": sess, "Content-Type": "application/json"},
        )
        assert status == 415


def test_stream_format_detects_truncation_and_unexpected_files(tmp_path, vault_copy):
    stream = encode_stream("package", [("data/DM.csv", b"header\nvalue\n")])
    with pytest.raises(StreamRejected, match="truncated|LF-terminated"):
        parse_stream(stream[:-10], expected_kind="package")
    assert hashlib.sha256(b"header\nvalue\n").hexdigest() in stream.decode("utf-8")
    with pytest.raises(StreamRejected, match="end marker"):
        parse_stream(stream + b"extra", expected_kind="package")
    with pytest.raises(ValueError, match="invalid stream file name"):
        encode_stream("package", [("../evil.csv", b"x")])
    with pytest.raises(ValueError, match="duplicate"):
        encode_stream("package", [("data/DM.csv", b"x"), ("data/DM.csv", b"y")])
    # A syntactically valid stream whose package carries a file the loader refuses.
    from vaultsim.loader import load_package_files

    files = parse_stream(encode_stream("package", [("mapping/readme.txt", b"x")]), expected_kind="package")
    with pytest.raises(PackageRejected, match="unexpected file"):
        load_package_files(vault_copy, files)
