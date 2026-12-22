"""CLI of the random realistic defect injector (docs/25 §11).

    python -m crucible_testdata.inject --set <set dir> --seed <int> --rate <fraction> \
        [--kinds k1,k2] [--weights k1=w1,k2=w2] --out <dir>
"""

from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path

from .engine import inject_package


def _parse_weights(text: str) -> dict[str, float]:
    out = {}
    for part in text.split(","):
        part = part.strip()
        if not part:
            continue
        if "=" not in part:
            raise ValueError(f"bad --weights entry {part!r}; expected kind=weight")
        k, v = part.split("=", 1)
        out[k.strip()] = float(v)
    return out


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        prog="python -m crucible_testdata.inject",
        description="Inject deterministic random realistic defects into a generic_odm source package.",
    )
    parser.add_argument("--set", required=True, help="set directory (its source/ package is read)")
    parser.add_argument("--seed", required=True, type=int)
    parser.add_argument("--rate", required=True, type=float, help="fraction of rows sampled for defects")
    parser.add_argument("--kinds", default=None, help="comma-separated subset of kinds (default: all)")
    parser.add_argument("--weights", default=None, help="optional comma-separated kind=weight overrides")
    parser.add_argument("--out", required=True, help="output directory (gets source/ and INJECTED.json)")
    args = parser.parse_args(argv)

    kinds = None
    if args.kinds:
        kinds = [k.strip() for k in args.kinds.split(",") if k.strip()]
    weights = _parse_weights(args.weights) if args.weights else None
    try:
        doc = inject_package(Path(args.set), args.seed, args.rate, Path(args.out), kinds, weights)
    except Exception as exc:  # noqa: BLE001 - CLI reports and exits 1
        print(f"inject: {exc}", file=sys.stderr)
        return 1
    summary = {
        "out": str(Path(args.out)),
        "input_hash": doc.get("input_hash"),
        "seed": doc.get("seed"),
        "rate": doc.get("rate"),
        "kinds": doc.get("kinds"),
        "summary": doc.get("summary"),
        "skipped_kinds": doc.get("skipped_kinds"),
    }
    print(json.dumps(summary, indent=2, ensure_ascii=True))
    return 0


if __name__ == "__main__":
    sys.exit(main())
