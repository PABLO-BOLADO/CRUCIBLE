"""CLI (docs/25 §7.4).

    python -m crucible_testdata <set>          generate one set (V_vault, A_control, B_poor, C_massive)
    python -m crucible_testdata all            every registered set in order, then verify
    python -m crucible_testdata verify [set]   regenerate into a temporary folder and compare with MANIFEST.json
    python -m crucible_testdata list           registered sets
    python -m crucible_testdata resident [--check]   resident run A -> B -> C into work/resident.db (H-253),
                                               writes RESIDENT_EXPECTED.json (or compares with it)

Setting the environment variable ``CRUCIBLE_TESTDATA_OUT=<folder>`` makes
``python -m crucible_testdata <set>`` write ``<folder>/<set>`` instead of the
committed ``testdata/<set>`` (used by the portable packaging script to build the
demo study in a temporary folder).

``learn-marginals`` is reserved for C_massive (registered by that set's module as ``learn_marginals``).
Exit codes: 0 ok; 1 verification failed or unknown command.
"""

from __future__ import annotations

import json
import os
import sys
import tempfile
import time
from pathlib import Path

from . import sets
from .manifest import build_manifest, compare_manifests, load_manifest
from .paths import TESTDATA_ROOT


def _build(name: str, out_root: Path | None = None) -> dict:
    return sets.get(name).build(out_root)


def verify(names: list[str]) -> int:
    failed = 0
    for name in names:
        committed_dir = TESTDATA_ROOT / name
        if not (committed_dir / "MANIFEST.json").exists():
            print(f"[verify] {name}: no committed MANIFEST.json, skipped")
            continue
        expected = load_manifest(committed_dir)
        with tempfile.TemporaryDirectory(prefix="crucible_verify_") as tmp:
            _build(name, Path(tmp))
            actual = build_manifest(Path(tmp) / name, name, expected["seed"], upstream=expected.get("upstream"))
        diffs = compare_manifests(expected, actual)
        if diffs:
            failed += 1
            print(f"[verify] {name}: {len(diffs)} difference(s)")
            for d in diffs[:50]:
                print("   ", d)
        else:
            print(f"[verify] {name}: OK ({len(actual['files'])} files identical)")
    return 1 if failed else 0


def main(argv: list[str] | None = None) -> int:
    argv = list(sys.argv[1:] if argv is None else argv)
    if not argv or argv[0] in ("-h", "--help"):
        print(__doc__)
        return 0
    cmd = argv[0]
    if cmd == "list":
        for name in sets.SETS:
            print(name, "(available)" if name in sets.available() else "(not implemented)")
        return 0
    if cmd == "verify":
        return verify(argv[1:] or sets.available())
    if cmd == "all":
        t0 = time.perf_counter()
        for name in sets.available():
            print(json.dumps(_build(name)))
        rc = verify(sets.available())
        print(f"[all] {time.perf_counter() - t0:.1f} s")
        return rc
    if cmd == "resident":
        from .resident import main as resident_main

        return resident_main(argv[1:])
    if cmd == "learn-marginals":
        mod = sets.get("C_massive")
        return mod.learn_marginals()
    if cmd in sets.SETS:
        out_env = os.environ.get("CRUCIBLE_TESTDATA_OUT")
        print(json.dumps(_build(cmd, Path(out_env) if out_env else None), indent=2))
        return 0
    print(f"unknown command {cmd!r}\n{__doc__}", file=sys.stderr)
    return 1


if __name__ == "__main__":
    sys.exit(main())
