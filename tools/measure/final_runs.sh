#!/usr/bin/env bash
# The final measured runs for delivery/RESULTS.md §1–4 and §6–7: each set runs
# through the host on the build of this checkout, one after the other, with
#   - its output stamped line by line (unix ms) in <out>/<set>.log,
#   - the private memory of the test process sampled every 2 s in <out>/<set>.mem.csv,
#   - the data roots kept (CRUCIBLE_KEEP_SCRATCH) and measured gate by gate with
#     tools/measure/gate_times.py into <out>/<set>.gates.md and .json.
# <out>/SUMMARY.md gathers the build, the test results, the checks against
# EXPECTED.json and the gate tables. Nothing is copied into RESULTS.md: the
# owner of that file takes the figures from the summary.
#
# Usage (Git Bash, from the root of the checkout to measure):
#   tools/measure/final_runs.sh <out-dir> [set ...]
# Sets: a_control b_poor c_massive n_nhanes resident r_ist (default: all but
# resident, which takes about 3.5 h; name it to include it).
#
# Environment: the usual test variables (RUSTUP_TOOLCHAIN, CARGO_TARGET_DIR,
# CRUCIBLE_VAULTSIM_PYTHON, CRUCIBLE_VERIFIER_PYTHON, TMP/TEMP). It waits until
# no cargo or rustc runs (one heavy build at a time).
set -u
out=${1:?usage: final_runs.sh <out-dir> [set ...]}
shift
sets=("$@")
[ ${#sets[@]} -eq 0 ] && sets=(a_control b_poor c_massive n_nhanes r_ist)
mkdir -p "$out"
here=$(cd "$(dirname "$0")" && pwd)
python=${CRUCIBLE_VERIFIER_PYTHON:-python}
tmp_root=$(cygpath -u "${TMP:-/tmp}" 2>/dev/null || echo "${TMP:-/tmp}")
summary="$out/SUMMARY.md"

test_of() {
    case "$1" in
        a_control) echo "test_run_from_host a_control_runs_from_the_host_and_matches_its_expected" ;;
        b_poor) echo "test_run_from_host b_poor_runs_from_the_host_and_matches_its_expected" ;;
        c_massive) echo "test_run_from_host c_massive_runs_from_the_host_and_matches_its_expected" ;;
        n_nhanes) echo "test_run_from_host n_nhanes_runs_from_the_host_and_its_seeded_defects_are_accounted" ;;
        resident) echo "test_run_from_host the_three_sets_migrate_into_one_resident_vault" ;;
        r_ist) echo "test_r_ist_from_host r_ist_runs_from_the_host_to_the_close_act" ;;
        *) return 1 ;;
    esac
}

while tasklist | grep -qiE "^(cargo|rustc)\.exe"; do sleep 30; done

{
    echo "# Final measured runs"
    echo
    echo "- Commit: \`$(git rev-parse --short HEAD)\` on \`$(git rev-parse --abbrev-ref HEAD)\`$(git diff --quiet HEAD || echo ' (working tree has changes)')"
    echo "- Started: $(date -u +%Y-%m-%dT%H:%M:%SZ)"
    echo "- Machine: $(powershell -NoProfile -Command '(Get-CimInstance Win32_Processor).Name + \" · \" + [math]::Round((Get-CimInstance Win32_ComputerSystem).TotalPhysicalMemory/1GB) + \" GB · \" + (Get-CimInstance Win32_OperatingSystem).Caption' | tr -d '\r')"
    echo "- Toolchain: $(rustc --version) · release profile"
    echo "- Sets: ${sets[*]}"
    echo
} > "$summary"

export CRUCIBLE_KEEP_SCRATCH=1
cargo test --release -p crucible-engine --test test_run_from_host --no-run > "$out/build.log" 2>&1 || {
    echo "The build failed: see build.log." >> "$summary"
    exit 1
}
[ -f crates/crucible-engine/tests/test_r_ist_from_host.rs ] &&
    cargo test --release -p crucible-engine --test test_r_ist_from_host --no-run >> "$out/build.log" 2>&1

for set in "${sets[@]}"; do
    spec=$(test_of "$set") || { echo "unknown set $set" >&2; continue; }
    read -r binary name <<< "$spec"
    if [ ! -f "crates/crucible-engine/tests/$binary.rs" ]; then
        printf '## %s\n\nNot run: `%s.rs` is not in this checkout.\n\n' "$set" "$binary" >> "$summary"
        continue
    fi
    marker="$out/$set.started"
    touch "$marker"
    stop="$out/$set.stop"
    rm -f "$stop"
    powershell -NoProfile -ExecutionPolicy Bypass -File "$(cygpath -w "$here/sample_memory.ps1")" \
        -Name "$binary" -Out "$(cygpath -w "$out/$set.mem.csv")" -Stop "$(cygpath -w "$stop")" &
    sampler=$!
    started=$(date +%s)
    cargo test --release -p crucible-engine --test "$binary" "$name" -- \
        --exact --ignored --nocapture --test-threads=1 2>&1 |
        "$python" -u -c 'import sys,time
for line in sys.stdin: sys.stdout.write(f"{int(time.time()*1000)}\t{line}"); sys.stdout.flush()' \
        > "$out/$set.log"
    rc=${PIPESTATUS[0]}
    ended=$(date +%s)
    touch "$stop"
    wait "$sampler" 2>/dev/null
    {
        printf '## %s\n\n' "$set"
        printf -- '- Test: `%s::%s` → **%s** (exit %s), %s min wall clock\n' \
            "$binary" "$name" "$([ "$rc" -eq 0 ] && echo passed || echo FAILED)" "$rc" \
            "$(( (ended - started + 30) / 60 ))"
        peak() { tail -n +2 "$out/$set.mem.csv" 2>/dev/null | cut -d, -f"$1" | sort -n | tail -1; }
        printf -- '- Peak private memory: %s MB in all (engine %s MB, Python helpers %s MB; separate peaks)\n\n' \
            "$(peak 2)" "$(peak 3)" "$(peak 4)"
        echo '```text'
        cut -f2- "$out/$set.log" | grep -E '^(===|  (ok  |FAIL|diff) )|^test result|panicked' || true
        echo '```'
        echo
    } >> "$summary"
    for root in "$tmp_root"/crucible-engine-*/; do
        root=${root%/}
        [ "$root" -nt "$marker" ] || [ -n "$(find "$root" -maxdepth 4 -newer "$marker" -name '*.jsonl' -print -quit 2>/dev/null)" ] || continue
        ls "$root"/projects/*/audit/chains/*.jsonl > /dev/null 2>&1 || continue
        label="$set · $(basename "$root")"
        "$python" "$here/gate_times.py" "$(cygpath -w "$root")" --memory "$(cygpath -w "$out/$set.mem.csv")" \
            --label "$label" --json "$(cygpath -w "$out/$set.$(basename "$root").gates.json")" \
            --markdown "$(cygpath -w "$out/$set.$(basename "$root").gates.md")" > /dev/null &&
            cat "$out/$set.$(basename "$root").gates.md" >> "$summary"
    done
done
echo "- Ended: $(date -u +%Y-%m-%dT%H:%M:%SZ)" >> "$summary"
echo "Summary: $summary"
