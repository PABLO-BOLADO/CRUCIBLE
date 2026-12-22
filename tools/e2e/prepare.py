#!/usr/bin/env python3
"""TEST HARNESS ONLY — preparation of the data root and the engine host.

This script is NOT part of the product. It prepares the working data of the
end-to-end test of the A_control study inside the work directory and starts /
stops the real engine host executable.

What it creates:

* a clean data root ``<work>/data``;
* ``<work>/data/config/roles.toml`` with the SID of the current Windows
  account holding the four roles.

  **The human bypass of the test.** A real migration needs two different
  people for the two approvals (a Supervisor for the plan and the close, a
  Release owner for the load and the close) and an Operator for the
  computing steps. The harness has no people: it gives the one Windows account
  that runs it all four roles. The engine records the collapsed separation of
  duties itself (``SAME_ACTOR_BOTH_APPROVALS``); the product is not changed.

* the project configuration ``prj_a-control.toml`` equivalent to the one of
  ``crates/crucible-engine/tests/test_run_from_host.rs`` for A_control;
* a fresh copy of the simulated target ``<work>/data/target/vault.db`` from
  ``testdata/V_vault/vault.db``;
* the start and stop of the selected host with ``--config <project toml>``:
  ``examples/e2e_host.exe`` (the default, with the GATE 0 machine probes
  scripted) or ``crucible-engine.exe`` (the product binary, real probes).

The generated source data (``testdata/A_control/source``, ``V_vault``,
``vaultsim``, ``.venv``) is only read from the committed test data directory;
nothing is written there.
"""

from __future__ import annotations

import argparse
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[2]
WORK_DIR = Path(
    os.environ.get(
        "CRUCIBLE_E2E_WORK",
        str(Path(tempfile.gettempdir()) / "crucible-e2e"),
    )
)
DATA_ROOT = WORK_DIR / "data"
TESTDATA = Path(
    os.environ.get(
        "CRUCIBLE_E2E_TESTDATA",
        str(REPO_ROOT / "testdata"),
    )
)
TARGET_DIR = Path(os.environ.get("CARGO_TARGET_DIR") or str(REPO_ROOT / "target"))
REAL_ENGINE_EXE = Path(
    os.environ.get(
        "CRUCIBLE_ENGINE_EXE",
        str(TARGET_DIR / "debug" / "crucible-engine.exe"),
    )
)
TEST_HOST_EXE = Path(
    os.environ.get(
        "CRUCIBLE_E2E_HOST_EXE",
        str(TARGET_DIR / "debug" / "examples" / "e2e_host.exe"),
    )
)
HOST_KINDS = ("real", "test")
PIPE_NAME = r"\\.\pipe\crucible"
PROJECT_ID = "prj_a-control"
UNICODE_VERSION = "18.0.0"
PID_FILE = WORK_DIR / "host.json"
STDERR_LOG = WORK_DIR / "host.stderr.log"
STDOUT_LOG = WORK_DIR / "host.stdout.log"


def host_kind_of(kind: str | None) -> str:
    value = (kind or os.environ.get("CRUCIBLE_E2E_HOST") or "test").lower()
    if value not in HOST_KINDS:
        raise ValueError(f"unknown host kind {value!r}; expected real or test")
    return value


def host_exe(kind: str | None = None) -> Path:
    """The executable of the host: the product binary or the test example."""
    return REAL_ENGINE_EXE if host_kind_of(kind) == "real" else TEST_HOST_EXE

ROLES = ["Operator", "Supervisor", "Auditor", "Release"]

# Children of the harness get no visible console window (and a detached host
# with no console at all would make every child console app open one on the
# user's desktop). The host is started with its own invisible console.
NO_WINDOW = getattr(subprocess, "CREATE_NO_WINDOW", 0)
NEW_PROCESS_GROUP = getattr(subprocess, "CREATE_NEW_PROCESS_GROUP", 0)


def current_sid() -> str:
    """The SID of the Windows account that runs the harness (`whoami /user`)."""
    out = subprocess.run(
        ["whoami", "/user"],
        capture_output=True,
        text=True,
        encoding="utf-8",
        errors="replace",
        check=True,
        creationflags=NO_WINDOW,
    ).stdout
    match = re.search(r"S-\d+(?:-\d+)+", out)
    if not match:
        raise RuntimeError(f"could not read the SID from whoami /user: {out!r}")
    return match.group(0)


def toml_path(path: Path) -> str:
    """A path as a TOML basic string body: backslashes escaped."""
    return str(path).replace("\\", "\\\\")


def write_roles(data_root: Path, sid: str) -> Path:
    config_dir = data_root / "config"
    config_dir.mkdir(parents=True, exist_ok=True)
    path = config_dir / "roles.toml"
    roles = ", ".join(f'"{role}"' for role in ROLES)
    path.write_text(
        "# TEST HARNESS ONLY: one Windows account holds the four roles so that the\n"
        "# scripted person can walk the whole migration without other people.\n"
        "# The engine records SAME_ACTOR_BOTH_APPROVALS on the two close signatures.\n"
        f'schema = "crucible.roles.v1"\n\n'
        f"[[actor]]\n"
        f'sid = "{sid}"\n'
        f"roles = [{roles}]\n",
        encoding="utf-8",
    )
    return path


def write_project_config(data_root: Path) -> Path:
    """The project configuration of A_control, as the host test writes it."""
    set_dir = TESTDATA / "A_control"
    design = TESTDATA / "V_vault" / "cde.json"
    target_db = data_root / "target" / "vault.db"
    python = TESTDATA / ".venv" / "Scripts" / "python.exe"
    pythonpath = TESTDATA / "vaultsim"
    config_path = data_root / f"{PROJECT_ID}.toml"
    text = f'''schema = "crucible.config.v1"

[semantics]
rows_per_block = 1000000
max_manual_review_records = 50
max_decisions_per_run = 120
tau_auto_bp = 3500
s_min_assign_bp = 4000
max_null_rate_required_bp = 500
v_sample_rows = 100000
unicode_version = "{UNICODE_VERSION}"
tzdb_version = "2025b"

[source]
encoding = "utf-8"
timezone = "Europe/Madrid"
path = "{toml_path(set_dir / "source")}"

[runtime]
project = "{PROJECT_ID}"
data_root = "{toml_path(data_root)}"
n_workers = 0
batch_rows = 65536
worker_mem_bytes = 2147483648
coordinator_mem_bytes = 1073741824
profile_mem_bytes = 1073741824
oom_max_halvings = 4
max_bytes_per_block = 268435456
min_free_disk_bytes = 21474836480
availability_mode = "hold"
inactivity_lock_minutes = 10

[runtime.security]
require_bitlocker = true
require_firewall_block = true
disallow_synced_data_root = true
allow_dev_unsigned = true
# TEST HARNESS ONLY: one Windows account holds both close roles, so the host
# records SAME_ACTOR_BOTH_APPROVALS and the walk can close with two signatures.
allow_single_identity_close_for_tests = true
# TEST HARNESS ONLY: the browser walk cannot type a Windows password, so the
# acts of the reauth list are served without one; their events say so.
reauth_bypass_for_tests = true

[project]
idempotency_domain = "{PROJECT_ID} x vault-test"
target_application = "vault-edc"
sink = "sink_edc_migrator_package"
source_profile = "generic_odm"
source_profile_version = 1
mapping_template = "generic_odm/cdash-core@3"

[project.identity_prod]
kind = "File"
dsn = "{toml_path(target_db)}"
api_version = "26.1"
hosts = []

[project.identity_prod.extra]
study = "{PROJECT_ID}"
cde_file = "{toml_path(design)}"

[project.identity_test]
kind = "File"
dsn = "{toml_path(target_db)}"
api_version = "26.1"
hosts = []

[project.identity_test.extra]
study = "{PROJECT_ID}"
environment = "test"
cde_file = "{toml_path(design)}"

[study]
template = "{toml_path(set_dir / "template" / "mapping_template.json")}"
rulepack_seed = "{toml_path(set_dir / "template" / "rulepack_seed.json")}"
bindings = "{toml_path(set_dir / "template" / "study_bindings.json")}"
design = "{toml_path(design)}"
sites = "{toml_path(set_dir / "sites.csv")}"
design_changes = "{toml_path(set_dir / "design_changes")}"
source_system = "CRUCIBLE"
target_kind = "simulated"
target_python = "{toml_path(python)}"
target_module = "vaultsim"
target_pythonpath = "{toml_path(pythonpath)}"
target_db = "{toml_path(target_db)}"
'''
    config_path.write_text(text, encoding="utf-8")
    return config_path


def prepare(reset: bool = True) -> dict:
    """Creates the clean data root, the roles, the config and the target."""
    for required in (
        TESTDATA / "A_control" / "source",
        TESTDATA / "A_control" / "template" / "mapping_template.json",
        TESTDATA / "A_control" / "template" / "rulepack_seed.json",
        TESTDATA / "A_control" / "template" / "study_bindings.json",
        TESTDATA / "A_control" / "sites.csv",
        TESTDATA / "A_control" / "design_changes" / "DC-A-01.json",
        TESTDATA / "V_vault" / "cde.json",
        TESTDATA / "V_vault" / "vault.db",
        TESTDATA / ".venv" / "Scripts" / "python.exe",
        TESTDATA / "vaultsim" / "vaultsim" / "__init__.py",
    ):
        if not required.exists():
            raise FileNotFoundError(f"test data missing: {required}")
    if reset and DATA_ROOT.exists():
        shutil.rmtree(DATA_ROOT)
    DATA_ROOT.mkdir(parents=True, exist_ok=True)
    sid = current_sid()
    roles_path = write_roles(DATA_ROOT, sid)
    target_db = DATA_ROOT / "target" / "vault.db"
    target_db.parent.mkdir(parents=True, exist_ok=True)
    if reset or not target_db.exists():
        # On resume the target database already holds the work of the run.
        shutil.copyfile(TESTDATA / "V_vault" / "vault.db", target_db)
    config_path = write_project_config(DATA_ROOT)
    return {
        "work_dir": str(WORK_DIR),
        "data_root": str(DATA_ROOT),
        "sid": sid,
        "roles_path": str(roles_path),
        "config_path": str(config_path),
        "target_db": str(target_db),
    }


def pipe_is_listening() -> bool:
    try:
        stream = open(PIPE_NAME, "r+b", buffering=0)
    except OSError:
        return False
    try:
        stream.close()
    except OSError:
        pass
    return True


def _read_pid() -> int | None:
    if not PID_FILE.exists():
        return None
    try:
        data = json.loads(PID_FILE.read_text(encoding="utf-8"))
        return int(data.get("pid"))
    except (ValueError, OSError, TypeError):
        return None


def _saved_host() -> dict:
    if not PID_FILE.exists():
        return {}
    try:
        return json.loads(PID_FILE.read_text(encoding="utf-8"))
    except (ValueError, OSError, TypeError):
        return {}


def _pid_is_our_engine(pid: int) -> bool:
    """True when the PID is alive and its image is the host this harness started."""
    saved = _saved_host()
    expected_image = Path(saved.get("exe") or "").name.lower()
    if not expected_image:
        expected_image = "e2e_host.exe"
    out = subprocess.run(
        ["tasklist", "/FI", f"PID eq {pid}", "/FO", "CSV", "/NH"],
        capture_output=True,
        text=True,
        encoding="utf-8",
        errors="replace",
        creationflags=NO_WINDOW,
    ).stdout.lower()
    return expected_image in out


def start_host(config_path: Path | None = None, host_kind: str | None = None) -> dict:
    """Starts the host for the prepared data root.

    `host_kind` is "test" (the e2e_host example with scripted GATE 0 machine
    probes, the default) or "real" (the product binary with the real probes of
    this machine).
    """
    kind = host_kind_of(host_kind)
    executable = host_exe(kind)
    if pipe_is_listening():
        raise RuntimeError(
            f"another engine host is already listening on {PIPE_NAME}; "
            "the harness never stops a process it did not start"
        )
    if not executable.is_file():
        raise FileNotFoundError(
            f"{kind} host not built: {executable}"
            + (
                " (build it with: cargo build -j 6 -p crucible-engine --example e2e_host)"
                if kind == "test"
                else ""
            )
        )
    if config_path is None:
        config_path = DATA_ROOT / f"{PROJECT_ID}.toml"
    if not config_path.is_file():
        raise FileNotFoundError(f"project configuration missing: {config_path}")
    stdout_file = open(STDOUT_LOG, "w", encoding="utf-8")
    stderr_file = open(STDERR_LOG, "w", encoding="utf-8")
    # CREATE_NO_WINDOW, never DETACHED_PROCESS: the host keeps an invisible
    # console so its Python children attach to it instead of opening a window.
    creationflags = NO_WINDOW | NEW_PROCESS_GROUP
    process = subprocess.Popen(
        [str(executable), "--config", str(config_path)],
        stdin=subprocess.DEVNULL,
        stdout=stdout_file,
        stderr=stderr_file,
        creationflags=creationflags,
        close_fds=True,
    )
    stdout_file.close()
    stderr_file.close()
    PID_FILE.write_text(
        json.dumps(
            {
                "pid": process.pid,
                "exe": str(executable),
                "host_kind": kind,
                "config": str(config_path),
            },
            indent=2,
        ),
        encoding="utf-8",
    )
    deadline = time.time() + 30.0
    while time.time() < deadline:
        code = process.poll()
        if code is not None:
            detail = ""
            if STDERR_LOG.exists():
                detail = STDERR_LOG.read_text(encoding="utf-8", errors="replace").strip()
            PID_FILE.unlink(missing_ok=True)
            raise RuntimeError(f"the {kind} host exited with code {code}: {detail}")
        if pipe_is_listening():
            stdout_text = (
                STDOUT_LOG.read_text(encoding="utf-8", errors="replace")
                if STDOUT_LOG.exists()
                else ""
            )
            if kind == "test" and "TEST HOST: machine preconditions are scripted" not in stdout_text:
                raise RuntimeError(
                    "the test host did not print its banner "
                    f"'TEST HOST: machine preconditions are scripted': {stdout_text!r}"
                )
            return {
                "pid": process.pid,
                "config": str(config_path),
                "host_kind": kind,
                "exe": str(executable),
                "banner": stdout_text.strip(),
            }
        time.sleep(0.2)
    raise RuntimeError("the engine host did not open the pipe within 30 seconds")


def stop_host() -> dict:
    """Stops only the engine host this harness started (by its saved PID)."""
    pid = _read_pid()
    if pid is None:
        return {"stopped": False, "reason": "no pid file"}
    if not _pid_is_our_engine(pid):
        saved = _saved_host()
        PID_FILE.unlink(missing_ok=True)
        return {
            "stopped": False,
            "reason": f"pid {pid} is not the host started by the harness ({saved.get('exe')})",
        }
    subprocess.run(
        ["taskkill", "/PID", str(pid), "/T", "/F"],
        capture_output=True,
        text=True,
        encoding="utf-8",
        errors="replace",
        creationflags=NO_WINDOW,
    )
    deadline = time.time() + 10.0
    while time.time() < deadline and _pid_is_our_engine(pid):
        time.sleep(0.1)
    PID_FILE.unlink(missing_ok=True)
    return {"stopped": not _pid_is_our_engine(pid), "pid": pid}


def main() -> int:
    parser = argparse.ArgumentParser(description="TEST HARNESS ONLY — prepare the e2e data root and the host")
    parser.add_argument("action", choices=["prepare", "start", "stop", "status"], nargs="?", default="prepare")
    parser.add_argument("--host", choices=list(HOST_KINDS), default=os.environ.get("CRUCIBLE_E2E_HOST", "test"))
    args = parser.parse_args()
    if args.action == "prepare":
        print(json.dumps(prepare(), indent=2))
    elif args.action == "start":
        print(json.dumps(start_host(host_kind=args.host), indent=2))
    elif args.action == "stop":
        print(json.dumps(stop_host(), indent=2))
    else:
        print(
            json.dumps(
                {
                    "pipe_listening": pipe_is_listening(),
                    "pid": _read_pid(),
                    "data_root_exists": DATA_ROOT.exists(),
                },
                indent=2,
            )
        )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
