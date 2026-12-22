# End-to-end harness of the real interface (tools/e2e)

**TEST HARNESS ONLY — not part of the product.** These files exist to drive the
real static interface (`ui/crucible-ui/ui`) in a real browser against the real
engine host (`crucible-engine.exe`) through the same boundary the Tauri shell
uses (`connect` / `call` / `criteria`), with a recorded video and screenshots.
Nothing under `tools/e2e/` is shipped or imported by the product; the product
files are never modified.

## The two hosts: `--host test` (default) and `--host real`

* `--host test` starts `crates/crucible-engine/examples/e2e_host.rs`
  (`<target>\debug\examples\e2e_host.exe`), a cargo **example**, not the
  product and never in the bundle. It builds the same real `Host`, serves the
  same pipe and identifies the caller from the same Windows token, but the
  five machine answers of GATE 0 are scripted as in
  `TestProbes::default()` (BitLocker encrypted, WER disabled, unsigned with
  `allow_dev_unsigned`, disk free, data root not synced). It prints
  `TEST HOST: machine preconditions are scripted` on start. This is the mode
  that can complete a migration on a workstation whose real probes fail.
* `--host real` starts the product binary `crucible-engine.exe` with the real
  probes of the machine. On this workstation GATE 0 blocks `extract.start`
  (#2 BitLocker unavailable without elevation, #11 WER enabled); the walk stops
  at "Take the frozen copy" and `check.py` lists the failing blocking
  assertions read from the host's own `preflight/*.json` manifest.

## The scripted human (the human bypass)

A real migration separates duties: an Operator runs the computing steps, a
Supervisor signs the plan and co-signs the close, a Release owner approves the
load and co-signs the close, an Auditor reads. The harness has no people: it
gives the Windows account that runs it all four roles in
`<data-root>/config/roles.toml`. The harness project configuration sets the
explicit test switch `[runtime.security] allow_single_identity_close_for_tests = true`
(off by default; only the host tests and this harness set it), so the
second close signature is accepted and the engine records that both came from
the same account (`SAME_ACTOR_BOTH_APPROVALS`). That is the only "person" in
the test.

## Paths and environment variables

All defaults are portable: test data is read from `<repo>/testdata`, the hosts
are looked up under `CARGO_TARGET_DIR` (or `<repo>/target` when it is not
set), and the work directory, the Playwright tools and the ffmpeg virtual
environment default to folders under `%TEMP%`.

| Variable | Default | What it selects |
| --- | --- | --- |
| `CRUCIBLE_E2E_WORK` | `%TEMP%\crucible-e2e` | Work directory (data root, screenshots, video, guide); `--work-dir` overrides it |
| `CRUCIBLE_E2E_TESTDATA` | `<repo>\testdata` | Read-only test data (`A_control`, `V_vault`, `vaultsim`, `.venv`) |
| `CARGO_TARGET_DIR` | `<repo>\target` | Target directory where the built hosts are searched |
| `CRUCIBLE_ENGINE_EXE` | `<target-dir>\debug\crucible-engine.exe` | Product host used by `--host real` |
| `CRUCIBLE_E2E_HOST_EXE` | `<target-dir>\debug\examples\e2e_host.exe` | Test host used by `--host test` |
| `CRUCIBLE_E2E_TOOLS` | `%TEMP%\crucible-e2e-tools` | Folder that holds `playwright-core` and `pw-browsers` |
| `CRUCIBLE_E2E_FFMPEG_VENV` | `%TEMP%\crucible-e2e-ffmpeg-venv` | Virtual environment that holds `imageio-ffmpeg` (`--ffmpeg-venv` overrides it) |
| `CRUCIBLE_E2E_BROWSER` | installed Chrome or Edge | Browser executable used by `walk.mjs` |

## What each file does

| File | Role |
| --- | --- |
| `prepare.py` | Wipes and rebuilds the data root under the scratchpad, writes `config/roles.toml` (current SID, four roles), writes the project `prj_a-control.toml` (the same configuration as `test_run_from_host.rs` for A_control, with the test-only single-identity close switch), copies `testdata/V_vault/vault.db` to `target/vault.db`, and starts / stops the selected host (`e2e_host.exe` or `crucible-engine.exe`, `--host test\|real`) by its own saved PID. |
| `bridge.py` | Serves `ui/crucible-ui/ui` on 127.0.0.1, injects `<script src="/__bridge.js">` into `index.html` in memory, defines `window.__TAURI__ = { core: { invoke } }`, and forwards `POST /__invoke` (`connect` / `call` / `criteria`) to the host over `\\.\pipe\crucible` with the frame format and the response shapes of `ui/crucible-ui/src/main.rs`. Calls are serialized. |
| `walk.mjs` | The scripted human, Playwright (`playwright-core`, local install under the tools directory, installed Chrome/Edge): viewport 1440×900, deviceScaleFactor 2, light theme, `recordVideo`, one full-page PNG per relevant screen, per-method timings, and the other windows of the interface. Waits for the real state of the interface (persistent `#work-band`, advice card, error panel `.error-panel`), not for toasts. Any refused act captures the persistent error panel (screenshot + full text with `reason`/`detail`/`failed`) and retries once (the incident stays in `result.json`); if the second attempt is refused too the walk stops. Registers the study, takes the frozen copy (GATE 0 + GATE 1), starts a run, freezes the target contract (`contract.snapshot`), registers the sites, opens the run, presses the "What to do now" button of every step and confirms; approves design change `DC-A-01` in the **Design changes** card on the mapping plan screen (`design_change.approve`, Supervisor) and applies it through the **Method console** after the first `gate.plan`, then re-runs `gate.plan` there, as the host test does; acknowledges every required evidence item in the **Required evidence** card (`evidence.required` / `evidence.ack`) before sign-off 1; after sign-off 1 records the two A_control column decisions (`DM.DTHFL`, `QS.QSDAT`) through the **Decisions** screen (`column.decide`, the same scripted decisions as `record_decisions_after_signoff1` in the host test); on a resumed run that already passed GATE 3 it applies them from the **Transform again** card; fills the cutover form with the test's declarations and marks GO; closes the run; on the **Close act** attaches the external sign-off (`sponsor_qa`, `UAT-SAMPLING-0001`, a real document file in the work directory whose path is passed as `document_path`; the host computes its BLAKE3 itself), signs twice (`project.close` twice; the second signature records `SAME_ACTOR_BOTH_APPROVALS` with the test switch, which `check.py` checks), and checks the project is CLOSED. It also writes the product-guide screenshots under `<work>/guide/` (`portfolio.png`, `setup.png`, one per stage, `close-act.png`, `audit.png`, `decisions.png`, `signoffs.png`, `working-band.png`, `technical.png`, `dark.png`, `outcome.png`, `loss.png`) and `<work>/guide/shots.json` (for each step capture, the CSS-pixel rectangle of the act button visible in the capture, or `null`). On a resumed run it skips the acts the host already holds and best-effort recaptures missing step captures from the step views. |
| `check.py` | Compares with `testdata/A_control/EXPECTED.json`: the close act `projects/prj_a-control/close_act.json` (pair by pair row statuses, rows accounted for, rows confirmed, design changes, external sign-off), the two `CLOSE_ACT_SIGNED` events (same act hash, Supervisor + Release, same account recorded as `SAME_ACTOR_BOTH_APPROVALS`), the run-state figures (package, readback, lineage, casebooks, queries, attributes, Auditor 2), checks `project.get` is CLOSED, and runs `audit.verify` through the bridge. Prints a PASS/FAIL table; exit 0 only if all pass. |
| `run_e2e.py` | Orchestrates 2 → 1 → 3 → 4, deletes and recreates the work directory on every run (`--work-dir` selects another one), kills only its own processes (bridge Popen, host PID from `host.json`), exit code 0/1. `--resume` keeps the data root and continues from the host state (the harness skips the acts already done). `--speedup` (with `--speedup-factor N`, default 8) also produces `video/e2e-walk-fast-xN.webm` when `ffmpeg` is in `PATH`; on this workstation `ffmpeg` is NOT in `PATH`, so the option is documented and skipped without installing anything (Playwright's bundled ffmpeg under `<tools-dir>\pw-browsers` is only the recorder's and is not used). |

`walk.mjs` is also importable from another Playwright runner:

```js
import { walk } from "./walk.mjs";
await walk(page, { baseUrl, configPath, screenshotsDir, pid: "prj_a-control" });
```

## How to run

Prerequisites (no global installs):

1. Build the hosts once:
   `set CARGO_TARGET_DIR=<target-dir>` (use backslashes; omit it to build under
   `<repo>\target`) and
   `cargo build -j 6 -p crucible-engine --example e2e_host` (the default test
   host) and/or `cargo build -j 6 -p crucible-engine --bin crucible-engine`
   (only for `--host real`).
2. Local Playwright (once, under the tools directory; default
   `%TEMP%\crucible-e2e-tools`, override with `CRUCIBLE_E2E_TOOLS`):
   `cd <tools-dir>`
   → `npm init -y` → `npm i playwright-core`, and the recorder's ffmpeg
   (also local, no global install, no browser download):
   `set PLAYWRIGHT_BROWSERS_PATH=<tools-dir>\pw-browsers`
   → `node node_modules\playwright-core\cli.js install ffmpeg`.
   An installed Chrome or Edge is used via `executablePath` (override with
   `CRUCIBLE_E2E_BROWSER`).
3. Test data read-only from `<repo>\testdata`
   (`A_control`, `V_vault`, `vaultsim`, `.venv`; override with
   `CRUCIBLE_E2E_TESTDATA`).

Then:

```text
python tools\e2e\run_e2e.py                # --host test (default)
python tools\e2e\run_e2e.py --host real    # the product binary, real probes
```

Optional timeout overrides: `CRUCIBLE_E2E_STEP_TIMEOUT_MS` (default 30 min per
step), `CRUCIBLE_E2E_FAST_TIMEOUT_MS` (default 2 min), `CRUCIBLE_E2E_HEADED=1`.

Other options:

```text
python tools\e2e\run_e2e.py --work-dir <dir>            # another work directory
python tools\e2e\run_e2e.py --work-dir <dir> --resume   # keep the data root and continue
python tools\e2e\run_e2e.py --speedup --speedup-factor 8  # accelerated video if ffmpeg is in PATH
python tools\e2e\run_e2e.py --display-account "STUDY\m.reyes"  # cosmetic alias for published material
python tools\e2e\run_e2e.py --short-video             # edited MP4 + chapters.json + .vtt
```

### Cosmetic display alias (published material only)

`--display-account "STUDY\m.reyes"` (with the fixed fictitious SID
`S-1-5-21-1000000001-2000000002-3000000003-1001`, overridable with
`--display-sid`) is **purely cosmetic and only for screenshots, video and
documentation that are published**. `bridge.py` replaces the real Windows
account name and SID by the alias in every JSON answer sent to the browser
page, and maps the alias back to the real values in whatever the browser sends
to the host. The requests of `check.py` (and any client that does not send the
`X-Crucible-Client: browser` header) are not translated: the host, the data
root and `check.py` always see the real identity. It is never a security
boundary and must never be used in a real deployment.

`walk.mjs` receives the real SID and account name (`CRUCIBLE_E2E_FORBIDDEN_IDENTITY`)
and checks the DOM (visible text, text content and outer HTML) of every capture;
the walk fails if the real identity appears in any capture, and the visible
text of every guide screen is kept in `guide\screen-text.json`.

### Short video (edited MP4, chapters, subtitles)

`--short-video` runs `tools/e2e/edit_video.py` after the walk. The ffmpeg binary
is taken from the `imageio-ffmpeg` package installed in a local virtual
environment (`--ffmpeg-venv`, default `CRUCIBLE_E2E_FFMPEG_VENV` or
`%TEMP%\crucible-e2e-ffmpeg-venv`); nothing is installed on the system or in PATH.
The walk records in `result.json` the seconds of every act and of every long
wait (`waits`, band visible). The edit accelerates the wait intervals
(adaptive factor, at most x40, so the result stays between 2 and 4 minutes) and
keeps the rest at normal speed: `video\crucible-walkthrough.mp4` (H.264
1440x900, yuv420p, faststart), `video\chapters.json` (chapter title -> second in
the edited video) and `video\crucible-walkthrough.vtt` (English subtitles, one
cue per step with its Guided text). The full `video\e2e-walk.webm` is kept.

## Where the output lives

Everything is under the work directory (default `%TEMP%\crucible-e2e\`,
override with `--work-dir` or `CRUCIBLE_E2E_WORK`), wiped on each run:

* `data\` — the clean data root (host state, project key, logs, `target\vault.db`);
* `screenshots\` — numbered PNGs, one per relevant screen (and the refusal shot
  if a step is refused);
* `video\e2e-walk.webm` — the recorded walk (and `e2e-walk-fast-xN.webm` with `--speedup` if ffmpeg is in PATH);
* `guide\` — the product-guide screenshots (viewport 1440×900, deviceScaleFactor 2, light theme, Guided mode except `technical.png` and `dark.png`) and `guide\shots.json`;
* `result.json` — what the walk did, where it stopped, the screenshots, the
  video, `timings` (method → seconds) and `incidents` (refusals retried);
* `host_memory.json` — the host's peak working set sampled during the run;
* `host.stdout.log` (banner of the test host), `host.stderr.log`, `host.json`.

Nothing is written inside the repository or OneDrive (the test data is only
read).

## GATE 0 on this machine

The host uses the real probes of the machine. GATE 0 blocks `extract.start`
when the data volume cannot be proven BitLocker-encrypted (`manage-bde` needs
an elevated shell) or when Windows Error Reporting is enabled for the
executables (`HKCU\Software\Microsoft\Windows\Windows Error Reporting`). The
only documented development switch is `[runtime.security].allow_dev_unsigned =
true` (unsigned executables); there is no documented switch for the BitLocker
(#2) or WER (#11) assertions, and the harness does not force them: if they
fail, the walk stops at "Take the frozen copy", records the refusal and
`check.py` reports the failure.
