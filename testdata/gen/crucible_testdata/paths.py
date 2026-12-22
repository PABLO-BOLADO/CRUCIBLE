"""Well-known locations under ``testdata/``."""

from __future__ import annotations

from pathlib import Path

GEN_ROOT = Path(__file__).resolve().parents[1]          # testdata/gen
TESTDATA_ROOT = GEN_ROOT.parent                          # testdata/
VAULTSIM_ROOT = TESTDATA_ROOT / "vaultsim"
REQUIREMENTS_LOCK = TESTDATA_ROOT / "requirements.lock"
CT_LOCK = GEN_ROOT / "ct.lock.json"


def set_dir(set_name: str, out_root: Path | None = None) -> Path:
    """Output folder of a set (``testdata/<set>`` unless ``out_root`` is given)."""
    return (out_root or TESTDATA_ROOT) / set_name


def ensure_vaultsim_importable() -> None:
    """Put ``testdata/vaultsim`` on ``sys.path`` (the generator builds ``vault.db`` through
    vaultsim's schema). A no-op when ``vaultsim`` is already importable."""
    import importlib.util
    import sys

    if importlib.util.find_spec("vaultsim") is None:
        sys.path.insert(0, str(VAULTSIM_ROOT))
