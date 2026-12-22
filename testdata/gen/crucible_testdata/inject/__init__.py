"""Random realistic defect injector for ``generic_odm`` source packages (docs/25 §11).

The injector copies a set's ``source/`` package, injects a deterministic sample of realistic
data-management defects into its XPT rows (and updates ``odm.xml`` / the legacy CSVs when the
defect requires it) and writes ``INJECTED.json`` with the RAW original and injected values and
the outcome each defect should have under the engine's taxonomy (docs/03).

Entry points::

    python -m crucible_testdata.inject --set <set dir> --seed <int> --rate <fraction> --out <dir>
    python -m crucible_testdata.inject.score --injected <dir>/INJECTED.json --run <run dir>

Only the ``generic_odm`` package format (``package.json`` format
``crucible-generic-odm-package``, profile ``generic_odm``) is supported; R_rave and I_inform use
vendor-like formats and are refused with a clear message.
"""

from __future__ import annotations

from .catalogue import DEFAULT_WEIGHTS, KINDS, catalogue_doc
from .engine import inject_package

__version__ = "1.0.0"

__all__ = ["DEFAULT_WEIGHTS", "KINDS", "catalogue_doc", "inject_package", "__version__"]
