"""``python -m crucible_testdata.sets.r_ist --full [--out DIR]``: all 19,435 patients, not committed."""

import json
import sys
from pathlib import Path

from ...paths import TESTDATA_ROOT
from . import build_full


def main(argv: list[str]) -> int:
    if not argv or argv[0] != "--full":
        print(__doc__)
        return 1
    out = Path(argv[2]) if len(argv) >= 3 and argv[1] == "--out" else TESTDATA_ROOT / "work" / "R_ist_full"
    print(json.dumps(build_full(out), indent=2))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
