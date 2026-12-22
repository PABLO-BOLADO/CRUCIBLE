"""Make ``crucible_testdata`` and ``vaultsim`` importable in the current interpreter's environment.

Writes ``crucible-testdata.pth`` (absolute paths of ``testdata/gen`` and ``testdata/vaultsim``)
into the environment's site-packages. Run once with the venv's Python after installing the lock:

    testdata/.venv/Scripts/python.exe testdata/gen/install_paths.py     (Windows)
    testdata/.venv/bin/python testdata/gen/install_paths.py             (POSIX)
"""

import sysconfig
from pathlib import Path

here = Path(__file__).resolve().parent
site = Path(sysconfig.get_paths()["purelib"])
pth = site / "crucible-testdata.pth"
pth.write_text(f"{here}\n{here.parent / 'vaultsim'}\n", encoding="utf-8")
print(f"wrote {pth}")
