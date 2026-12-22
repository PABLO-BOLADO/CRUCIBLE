import shutil
import sys
from pathlib import Path

import pytest

TESTDATA = Path(__file__).resolve().parents[1]
for p in (TESTDATA / "gen", TESTDATA / "vaultsim"):
    if str(p) not in sys.path:
        sys.path.insert(0, str(p))


@pytest.fixture(scope="session")
def v_vault_build(tmp_path_factory):
    """A fresh V_vault built into a temporary folder (never touches testdata/V_vault)."""
    from crucible_testdata.sets import v_vault

    out = tmp_path_factory.mktemp("vv")
    summary = v_vault.build(out)
    return out / "V_vault", summary


@pytest.fixture()
def vault_copy(v_vault_build, tmp_path):
    """A scratch copy of vault.db for one test."""
    src = v_vault_build[0] / "vault.db"
    dst = tmp_path / "vault.db"
    shutil.copyfile(src, dst)
    return dst


@pytest.fixture(scope="session")
def design(v_vault_build):
    from vaultsim.design import Design

    return Design.from_file(v_vault_build[0] / "cde.json")
