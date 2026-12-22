#!/usr/bin/env python3
"""TEST HARNESS ONLY — one-command end-to-end run of the migration of A_control.

Orchestrates, in order:

  2. prepare.py — clean data root, roles.toml, project config, target copy,
     and starts the real engine host (crucible-engine.exe);
  1. bridge.py — serves the static interface and bridges window.__TAURI__ to
     the host over the named pipe;
  3. walk.mjs — the scripted human drives the real interface in a browser,
     with video recording and screenshots;
  4. check.py — compares the result with testdata/A_control/EXPECTED.json and
     runs audit.verify through the bridge.

Everything it creates lives under the work directory (by default
%TEMP%\\crucible-e2e, overridable with --work-dir or CRUCIBLE_E2E_WORK),
which is deleted and recreated on every run. Only the processes this script
started are stopped at the end (the host by the PID saved in host.json, the
bridge by the Popen handle). Exit code: 0 if the walk completed and every
check passed, 1 otherwise.

This file is NOT part of the product.
"""

from __future__ import annotations

import argparse
import ctypes
import json
import os
import shutil
import subprocess
import sys
import tempfile
import threading
import time
import urllib.request
from ctypes import wintypes
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO_ROOT = HERE.parents[1]
UI_DIR = REPO_ROOT / "ui" / "crucible-ui" / "ui"
WORK_DIR = Path(
    os.environ.get(
        "CRUCIBLE_E2E_WORK",
        str(Path(tempfile.gettempdir()) / "crucible-e2e"),
    )
)
TOOLS_DIR = Path(
    os.environ.get(
        "CRUCIBLE_E2E_TOOLS",
        str(Path(tempfile.gettempdir()) / "crucible-e2e-tools"),
    )
)
DEFAULT_FFMPEG_VENV = Path(
    os.environ.get(
        "CRUCIBLE_E2E_FFMPEG_VENV",
        str(Path(tempfile.gettempdir()) / "crucible-e2e-ffmpeg-venv"),
    )
)
sys.path.insert(0, str(HERE))
import prepare  # noqa: E402  (same directory, the harness module)

NO_WINDOW = getattr(subprocess, "CREATE_NO_WINDOW", 0)
NEW_PROCESS_GROUP = getattr(subprocess, "CREATE_NEW_PROCESS_GROUP", 0)


class HostMemorySampler(threading.Thread):
    """Samples the host's working set and records its peak (GetProcessMemoryInfo)."""

    def __init__(self, pid: int, interval: float = 0.25):
        super().__init__(daemon=True)
        self.pid = pid
        self.interval = interval
        self.stop_event = threading.Event()
        self.samples = 0
        self.peak_ws = 0
        self.peak_peak = 0

    def run(self) -> None:
        process_query_limited_information = 0x1000
        process_vm_read = 0x0010

        class ProcessMemoryCounters(ctypes.Structure):
            _fields_ = [
                ("cb", wintypes.DWORD),
                ("PageFaultCount", wintypes.DWORD),
                ("PeakWorkingSetSize", ctypes.c_size_t),
                ("WorkingSetSize", ctypes.c_size_t),
                ("QuotaPeakPagedPoolUsage", ctypes.c_size_t),
                ("QuotaPagedPoolUsage", ctypes.c_size_t),
                ("QuotaPeakNonPagedPoolUsage", ctypes.c_size_t),
                ("QuotaNonPagedPoolUsage", ctypes.c_size_t),
                ("PagefileUsage", ctypes.c_size_t),
                ("PeakPagefileUsage", ctypes.c_size_t),
            ]

        kernel32 = ctypes.WinDLL("kernel32", use_last_error=True)
        psapi = ctypes.WinDLL("psapi", use_last_error=True)
        kernel32.OpenProcess.restype = wintypes.HANDLE
        kernel32.OpenProcess.argtypes = [wintypes.DWORD, wintypes.BOOL, wintypes.DWORD]
        kernel32.CloseHandle.argtypes = [wintypes.HANDLE]
        psapi.GetProcessMemoryInfo.argtypes = [
            wintypes.HANDLE,
            ctypes.c_void_p,
            wintypes.DWORD,
        ]
        handle = kernel32.OpenProcess(
            process_query_limited_information | process_vm_read, False, self.pid
        )
        if not handle:
            return
        try:
            while not self.stop_event.is_set():
                counters = ProcessMemoryCounters()
                counters.cb = ctypes.sizeof(ProcessMemoryCounters)
                if psapi.GetProcessMemoryInfo(handle, ctypes.byref(counters), counters.cb):
                    self.peak_ws = max(self.peak_ws, int(counters.WorkingSetSize))
                    self.peak_peak = max(self.peak_peak, int(counters.PeakWorkingSetSize))
                    self.samples += 1
                self.stop_event.wait(self.interval)
        finally:
            kernel32.CloseHandle(handle)

    def stop(self) -> dict:
        self.stop_event.set()
        self.join(timeout=5)
        peak = self.peak_peak or self.peak_ws
        return {
            "peak_working_set_bytes": peak,
            "peak_mb": round(peak / (1024 * 1024), 1),
            "samples": self.samples,
        }


def wait_http(url: str, timeout: float = 20.0) -> bytes:
    deadline = time.time() + timeout
    last_error = None
    while time.time() < deadline:
        try:
            with urllib.request.urlopen(url, timeout=5) as response:
                if response.status == 200:
                    return response.read()
        except Exception as err:  # noqa: BLE001
            last_error = err
        time.sleep(0.2)
    raise RuntimeError(f"the bridge did not answer {url}: {last_error}")


def main() -> int:
    parser = argparse.ArgumentParser(description="TEST HARNESS ONLY — end-to-end run of the migration")
    parser.add_argument(
        "--host",
        choices=list(prepare.HOST_KINDS),
        default=os.environ.get("CRUCIBLE_E2E_HOST", "test"),
        help="test = examples/e2e_host.exe with scripted GATE 0 probes (default); "
        "real = crucible-engine.exe with the real probes of this machine",
    )
    parser.add_argument(
        "--work-dir",
        default=str(WORK_DIR),
        help="work directory (data root, screenshots, video, guide); default: CRUCIBLE_E2E_WORK or e2e-ui",
    )
    parser.add_argument(
        "--resume",
        action="store_true",
        help="keep the existing data root and continue the walk from the host state (skips gates already done)",
    )
    parser.add_argument(
        "--speedup",
        action="store_true",
        help="also produce an accelerated copy of the video when ffmpeg is in PATH",
    )
    parser.add_argument(
        "--speedup-factor",
        type=float,
        default=float(os.environ.get("CRUCIBLE_E2E_SPEEDUP_FACTOR", "8")),
        help="speed factor of the accelerated video (default 8)",
    )
    parser.add_argument(
        "--display-account",
        default=None,
        help='COSMETIC alias for published material only (e.g. "STUDY\\m.reyes"): '
        "the bridge replaces the real Windows account name and SID in text sent to "
        "the browser; the host, the data and check.py keep the real identity",
    )
    parser.add_argument(
        "--display-sid",
        default=None,
        help="fixed fictitious SID shown instead of the real one when --display-account is used",
    )
    parser.add_argument(
        "--short-video",
        action="store_true",
        help="also build the edited MP4 (accelerated waits), chapters.json and the .vtt",
    )
    parser.add_argument(
        "--ffmpeg-venv",
        default=str(DEFAULT_FFMPEG_VENV),
        help="virtual environment that holds imageio-ffmpeg (its ffmpeg binary is used, nothing is installed); "
        "default: CRUCIBLE_E2E_FFMPEG_VENV or %%TEMP%%\\crucible-e2e-ffmpeg-venv",
    )
    args = parser.parse_args()
    started = time.time()
    work_dir = Path(args.work_dir)
    # prepare.py reads its paths at import time; keep them in step with --work-dir.
    prepare.WORK_DIR = work_dir
    prepare.DATA_ROOT = work_dir / "data"
    prepare.PID_FILE = work_dir / "host.json"
    prepare.STDERR_LOG = work_dir / "host.stderr.log"
    prepare.STDOUT_LOG = work_dir / "host.stdout.log"
    os.environ["CRUCIBLE_E2E_WORK"] = str(work_dir)
    os.environ["CRUCIBLE_E2E_TOOLS"] = str(TOOLS_DIR)
    os.environ["CRUCIBLE_E2E_VIDEO_DIR"] = str(work_dir / "video")
    os.environ["CRUCIBLE_E2E_GUIDE_DIR"] = str(work_dir / "guide")
    os.environ["CRUCIBLE_E2E_HOST"] = args.host
    os.environ["CRUCIBLE_E2E_SPEEDUP"] = "1" if args.speedup else "0"
    os.environ["CRUCIBLE_E2E_SPEEDUP_FACTOR"] = str(args.speedup_factor)

    if args.resume:
        if not prepare.DATA_ROOT.is_dir():
            print(f"run_e2e: --resume but no data root under {work_dir}", file=sys.stderr)
            return 1
        # A host left over by this same harness (same host.json) is stopped by
        # its saved PID so the data root can be served again.
        if prepare.pipe_is_listening():
            saved = prepare._saved_host()
            pid = prepare._read_pid()
            if pid is not None and prepare._pid_is_our_engine(pid):
                stopped = prepare.stop_host()
                print(f"run_e2e: stopped the harness host left on the pipe: {stopped}", flush=True)
            else:
                print(
                    f"run_e2e: --resume but the pipe is held by a host this harness did not start ({saved})",
                    file=sys.stderr,
                )
                return 1
        print(f"run_e2e: resuming in {work_dir} (data root kept)", flush=True)
    else:
        # A clean work directory on every run (data root, screenshots, video, guide).
        if work_dir.exists():
            shutil.rmtree(work_dir)
    work_dir.mkdir(parents=True, exist_ok=True)
    screenshots_dir = work_dir / "screenshots"
    video_dir = work_dir / "video"
    guide_dir = work_dir / "guide"
    screenshots_dir.mkdir(parents=True, exist_ok=True)
    video_dir.mkdir(parents=True, exist_ok=True)
    guide_dir.mkdir(parents=True, exist_ok=True)

    if not UI_DIR.is_dir():
        print(f"run_e2e: interface directory not found: {UI_DIR}", file=sys.stderr)
        return 1
    executable = prepare.host_exe(args.host)
    if not executable.is_file():
        build = (
            "cargo build -j 6 -p crucible-engine --example e2e_host"
            if args.host == "test"
            else "cargo build -j 6 -p crucible-engine --bin crucible-engine"
        )
        print(
            f"run_e2e: {args.host} host not built: {executable}\n"
            f"build it with CARGO_TARGET_DIR={prepare.TARGET_DIR} "
            f"RUSTUP_TOOLCHAIN=stable-x86_64-pc-windows-msvc {build}",
            file=sys.stderr,
        )
        return 1
    if not (TOOLS_DIR / "node_modules" / "playwright-core" / "package.json").is_file():
        print(
            f"run_e2e: playwright-core is not installed under {TOOLS_DIR}\n"
            "install it with: npm init -y && npm i playwright-core",
            file=sys.stderr,
        )
        return 1

    host_started = False
    bridge_process = None
    sampler = None
    exit_code = 1
    try:
        # ---- 2. Prepare the data root and start the real host ---------------
        print("== 2. prepare: clean data root, roles.toml, project config, target, host ==", flush=True)
        prepared = prepare.prepare(reset=not args.resume)
        print(json.dumps(prepared, indent=2), flush=True)
        host = prepare.start_host(Path(prepared["config_path"]), host_kind=args.host)
        host_started = True
        print(
            f"{args.host} host started: pid {host['pid']} exe {host['exe']} "
            f"(config {host['config']}) banner={host.get('banner')!r}",
            flush=True,
        )
        sampler = HostMemorySampler(host["pid"])
        sampler.start()

        # ---- 1. The bridge (static interface + __TAURI__.core.invoke) --------
        print("== 1. bridge: serving the interface and forwarding to the host ==", flush=True)
        bridge_command = [
            sys.executable,
            str(HERE / "bridge.py"),
            "--ui-dir",
            str(UI_DIR),
            "--port",
            "0",
        ]
        if args.display_account:
            bridge_command += ["--display-account", args.display_account]
            if args.display_sid:
                bridge_command += ["--display-sid", args.display_sid]
        bridge_process = subprocess.Popen(
            bridge_command,
            stdout=subprocess.PIPE,
            stderr=None,
            text=True,
            encoding="utf-8",
            errors="replace",
            creationflags=NO_WINDOW | NEW_PROCESS_GROUP,
        )
        ready_line = bridge_process.stdout.readline().strip()
        if not ready_line.startswith("BRIDGE_READY "):
            raise RuntimeError(
                f"bridge.py did not start (exit code {bridge_process.poll()}): {ready_line!r}"
            )
        _, host_addr, port_text = ready_line.split()
        base_url = f"http://{host_addr}:{port_text}"
        index_html = wait_http(f"{base_url}/index.html").decode("utf-8")
        if '<script src="/__bridge.js"></script>' not in index_html:
            raise RuntimeError("the bridge did not inject /__bridge.js into index.html")
        bridge_js = wait_http(f"{base_url}/__bridge.js").decode("utf-8")
        if "TEST HARNESS ONLY" not in bridge_js or "window.__TAURI__" not in bridge_js:
            raise RuntimeError("the bridge served an unexpected /__bridge.js")
        print(f"bridge ready at {base_url} (pid {bridge_process.pid})", flush=True)

        # ---- 3. The scripted human walks the real interface ------------------
        print("== 3. walk: the scripted human drives the real interface ==", flush=True)
        result_file = work_dir / "result.json"
        walk_env = dict(os.environ)
        walk_env["CRUCIBLE_E2E_WORK"] = str(work_dir)
        walk_env["CRUCIBLE_E2E_VIDEO_DIR"] = str(video_dir)
        walk_env["CRUCIBLE_E2E_GUIDE_DIR"] = str(guide_dir)
        # Verification tokens: the walk searches the DOM of every capture for
        # the real account name and SID (they must not appear with the alias).
        try:
            who = subprocess.run(
                ["whoami"], capture_output=True, text=True, encoding="utf-8",
                errors="replace", creationflags=NO_WINDOW,
            ).stdout.strip()
        except Exception:  # noqa: BLE001
            who = ""
        user_part = who.split("\\")[-1] if who else ""
        tokens = [
            prepared.get("sid") or "",
            who,
            who.upper() if who else "",
            user_part,
            user_part.upper() if user_part else "",
        ]
        walk_env["CRUCIBLE_E2E_FORBIDDEN_IDENTITY"] = json.dumps(
            sorted({t for t in tokens if t and len(t) >= 4})
        )
        if args.display_account:
            walk_env["CRUCIBLE_E2E_DISPLAY_ACCOUNT"] = args.display_account
        walk_env.setdefault("PLAYWRIGHT_BROWSERS_PATH", str(TOOLS_DIR / "pw-browsers"))
        walk = subprocess.run(
            [
                "node",
                str(HERE / "walk.mjs"),
                base_url,
                prepared["config_path"],
                str(screenshots_dir),
                str(result_file),
            ],
            env=walk_env,
            creationflags=NO_WINDOW | NEW_PROCESS_GROUP,
        )
        print(f"walk.mjs exited with code {walk.returncode}", flush=True)

        # ---- 4. The check against EXPECTED.json and audit.verify -------------
        print("== 4. check: EXPECTED.json and audit.verify through the bridge ==", flush=True)
        check = subprocess.run(
            [
                sys.executable,
                str(HERE / "check.py"),
                "--work-dir",
                str(work_dir),
                "--data-root",
                prepared["data_root"],
                "--bridge-url",
                base_url,
                "--host-kind",
                args.host,
            ],
            capture_output=True,
            text=True,
            encoding="utf-8",
            errors="replace",
            creationflags=NO_WINDOW | NEW_PROCESS_GROUP,
        )
        if check.stdout:
            sys.stdout.write(check.stdout)
            sys.stdout.flush()
        if check.stderr:
            sys.stderr.write(check.stderr)
            sys.stderr.flush()
        print(f"check.py exited with code {check.returncode}", flush=True)
        exit_code = 0 if (walk.returncode == 0 and check.returncode == 0) else 1
        if args.short_video:
            print("== 5. short video: accelerated waits, chapters and subtitles ==", flush=True)
            edit = subprocess.run(
                [
                    sys.executable,
                    str(HERE / "edit_video.py"),
                    "--work-dir",
                    str(work_dir),
                    "--venv",
                    args.ffmpeg_venv,
                ],
                capture_output=True,
                text=True,
                encoding="utf-8",
                errors="replace",
                creationflags=NO_WINDOW | NEW_PROCESS_GROUP,
            )
            if edit.stdout:
                sys.stdout.write(edit.stdout)
                sys.stdout.flush()
            if edit.stderr:
                sys.stderr.write(edit.stderr)
                sys.stderr.flush()
            print(f"edit_video.py exited with code {edit.returncode}", flush=True)
            if edit.returncode != 0:
                exit_code = 1
        if sampler is not None:
            memory = sampler.stop()
            (work_dir / "host_memory.json").write_text(
                json.dumps(memory, indent=2), encoding="utf-8"
            )
            print(
                f"host peak working set: {memory['peak_mb']} MiB "
                f"({memory['peak_working_set_bytes']} bytes, {memory['samples']} samples)",
                flush=True,
            )
    except Exception as err:  # noqa: BLE001
        print(f"run_e2e: {err}", file=sys.stderr)
        exit_code = 1
    finally:
        # Stop only the processes this script started.
        if bridge_process is not None:
            try:
                bridge_process.terminate()
                bridge_process.wait(timeout=10)
            except Exception:  # noqa: BLE001
                try:
                    bridge_process.kill()
                except Exception:  # noqa: BLE001
                    pass
            print(f"bridge stopped (pid {bridge_process.pid})", flush=True)
        if sampler is not None and sampler.is_alive():
            memory = sampler.stop()
            (work_dir / "host_memory.json").write_text(
                json.dumps(memory, indent=2), encoding="utf-8"
            )
            print(f"host peak working set: {memory['peak_mb']} MiB", flush=True)
        if host_started:
            stopped = prepare.stop_host()
            print(f"engine host stop: {stopped}", flush=True)

    duration = time.time() - started
    shots = sorted(screenshots_dir.glob("*.png"))
    videos = sorted(video_dir.glob("*"))
    print("\n== e2e summary ==")
    print(f"host mode: {args.host}")
    print(f"duration: {duration:.1f} s")
    print(f"screenshots: {len(shots)} under {screenshots_dir}")
    for item in videos:
        print(f"video: {item}")
    print(f"data root: {prepare.DATA_ROOT}")
    print(f"guide: {guide_dir}")
    print(f"shots.json: {guide_dir / 'shots.json'}")
    print(f"exit code: {exit_code}")
    return exit_code


if __name__ == "__main__":
    raise SystemExit(main())
