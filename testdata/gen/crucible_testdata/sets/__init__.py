"""Registry of test sets.

A set module exposes::

    SET_NAME: str                     # "V_vault"
    REGENERATED_ONLY: tuple[str, ...]  # paths (relative to the set folder) that are not committed
    def build(out_root: Path | None = None) -> dict   # writes testdata/<SET_NAME>/ (or out_root/<SET_NAME>/)

``build`` must write ``seed.json``, ``EXPECTED.json`` and, last, ``MANIFEST.json``, and return a short
summary dict (counts, timings) for the CLI. Register new sets in ``SETS`` (order = ``all`` order).
"""

from __future__ import annotations

import importlib

SETS = {
    "V_vault": "crucible_testdata.sets.v_vault",
    "A_control": "crucible_testdata.sets.a_control",
    "B_poor": "crucible_testdata.sets.b_poor",
    "C_massive": "crucible_testdata.sets.c_massive",
    "N_nhanes": "crucible_testdata.sets.n_nhanes",
    "R_rave": "crucible_testdata.sets.r_rave",
    "R_ist": "crucible_testdata.sets.r_ist",
    "V_ist": "crucible_testdata.sets.v_ist",  # after R_ist: it reads the R_ist ODM
    "I_inform": "crucible_testdata.sets.i_inform",
}


def get(name: str):
    if name not in SETS:
        raise KeyError(f"unknown set {name!r}; known: {', '.join(SETS)}")
    return importlib.import_module(SETS[name])


def available() -> list[str]:
    out = []
    for name, mod in SETS.items():
        try:
            importlib.import_module(mod)
            out.append(name)
        except ModuleNotFoundError:
            pass
    return out
