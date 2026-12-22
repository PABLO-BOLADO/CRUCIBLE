# Rebuild and re-verify

Everything a reviewer needs to reproduce this delivery on a Windows machine, in the order to run it.
Paths are relative to the `source/` folder of the package (the repository root).

## 1. What must be installed

| Tool | Version |
| --- | --- |
| Rust, target `x86_64-pc-windows-msvc`, with `rustfmt` and `clippy` | The exact `rustc` is recorded in `ci/toolchain.lock`; `cargo xtask ci` fails if the active one differs |
| Python 3.12 and `uv` | For the test data, the test double and the second auditor |

## 2. The test data

The generators and their seeds are the source of truth. Same generator version and same seed give
byte-identical files.

```text
uv venv --python 3.12 testdata\.venv
uv pip install --link-mode=copy --python testdata\.venv\Scripts\python.exe --require-hashes -r testdata\requirements.lock
testdata\.venv\Scripts\python.exe testdata\gen\install_paths.py
testdata\.venv\Scripts\python.exe -m crucible_testdata all
```

`all` writes every set and then verifies each against its `MANIFEST.json`. This step, and only this
step, uses the network: it downloads two pinned public inputs and refuses a file whose SHA-256 differs —
the CDISC controlled terminology release (`testdata/gen/ct.lock.json`) and the CDISC pilot study files
A_control is derived from (`testdata/A_control/UPSTREAM.lock.json`). Licences and attribution are in
`testdata/README.txt`.

## 3. One command for the engine

```text
cargo xtask ci
```

It checks the formatting, the lints, the dependency policy and the crate graph, runs the tests of the
workspace, runs the canonical vectors in Rust and again in `verifier-py`, runs the canary values through
the logs, checks the fixtures and verifies the recorded hashes. Each step prints green, red, or skipped
with its reason.

The interface is a separate workspace, because its framework brings dependencies the engine bans:

```text
cargo test --manifest-path ui\Cargo.toml
```

## 4. The end-to-end runs

Each run goes through the host's own dispatch, method by method, from `project.create` to the signed
close act, and compares every figure with the set's `EXPECTED.json`, which the **generator** wrote, not
the engine. Run them one at a time.

```powershell
$env:CRUCIBLE_VAULTSIM_PYTHON = "$PWD\testdata\.venv\Scripts\python.exe"
$env:CRUCIBLE_VERIFIER_PYTHON = "$PWD\testdata\.venv\Scripts\python.exe"

cargo test --release -p crucible-engine --test test_run_from_host a_control_runs -- --ignored --nocapture
cargo test --release -p crucible-engine --test test_run_from_host b_poor_runs    -- --ignored --nocapture
cargo test --release -p crucible-engine --test test_run_from_host c_massive_runs -- --ignored --nocapture
cargo test --release -p crucible-engine --test test_run_from_host the_three_sets -- --ignored --nocapture
```

The durations and the memory each one needs are in `RESULTS.md`. The largest set needs a machine with
32 GB of memory.

## 5. The recorded run of the interface

After the runs, this writes the file the interface replays with no engine host. Every answer in it is
what the host returned; only absolute paths of the machine are replaced.

```powershell
$env:CRUCIBLE_RECORD_ROOTS = "$env:TEMP\crucible-engine-host-run-a-control;$env:TEMP\crucible-engine-host-run-b-poor;$env:TEMP\crucible-engine-host-run-c-massive"
$env:CRUCIBLE_RECORD_OUT   = "$PWD\ui\crucible-ui\ui\recording\recording.js"
cargo test -p crucible-engine --test record_ui -- --ignored --nocapture
```

## 6. The package itself

```text
cargo xtask deliver --out <folder>
```

It copies the source, the guides and statements of `delivery/`, generates `INVENTORY.md` from the source
and writes `MANIFEST.json` with the size and BLAKE3 digest of every file.
