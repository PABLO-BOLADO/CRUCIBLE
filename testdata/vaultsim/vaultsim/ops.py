"""``vaultsim init`` and ``vaultsim edit``."""

from __future__ import annotations

import csv
from pathlib import Path

from . import db as vdb
from .design import Design
from .keys import KEY_FIELDS, make_key, parse_key
from .values import check_value


def read_sites(path: Path) -> list[dict]:
    with open(path, "r", encoding="utf-8", newline="") as fh:
        return [dict(site=r["site"], name=r["name"], country=r["country"], tz=r["tz"]) for r in csv.DictReader(fh)]


def init_vault(design_path: Path, sites_path: Path, study: str, out: Path, label: str | None = None,
               sites_filter: set | None = None) -> None:
    """Create an empty vault instance for ``study`` from a design and a sites file."""
    text = Path(design_path).read_text(encoding="utf-8")
    design = Design.from_json_text(text)
    sites = read_sites(sites_path)
    if sites_filter:
        sites = [s for s in sites if s["site"] in sites_filter]
    con = vdb.create_vault(out, text, sites, study=study, casebook_version=design.casebook_version, label=label)
    vdb.finalize(con)


class EditError(ValueError):
    pass


def edit_value(db_path: Path, key: str, value: str, unit: str | None = None, user: str = "site.user",
               reason: str = "Site correction after load") -> dict:
    """A site user edits one item value after the load (docs/25 §2.9; test 71).

    The item must exist and the value must be valid for the item; the change is written with
    ``written_by = 'site'`` and audited."""
    parts = parse_key(key)
    if len(parts) != len(KEY_FIELDS):
        raise EditError("--key must be an item key (10 parts)")
    con = vdb.connect(db_path)
    try:
        design = Design.from_json_text(vdb.design_json(con))
        f = design.form(parts[5])
        ig = f.item_group(parts[7]) if f else None
        it = ig.item(parts[9]) if ig else None
        if it is None:
            raise EditError(f"no item {parts[5]}.{parts[7]}.{parts[9]} in the design")
        if it.derived_by:
            raise EditError(f"{it.name} is derived by {it.derived_by}; it cannot be edited")
        where = " AND ".join(f"{c} = ?" for c in KEY_FIELDS)
        row = con.execute(f"SELECT value, unit FROM item WHERE {where}", parts).fetchone()
        if row is None:
            raise EditError(f"no stored value at {key}")
        new_unit = unit if unit is not None else row["unit"]
        problem = check_value(design, it, value, new_unit)
        if problem:
            raise EditError(f"value {value!r} is not valid for {it.name}: {problem}")
        t = vdb.tick(con)
        con.execute(f"UPDATE item SET value = ?, unit = ?, written_by = 'site' WHERE {where}",
                    (value, new_unit, *parts))
        vdb.audit(con, t, user, parts, "update", row["value"], value, reason)
        con.commit()
        return {"key": make_key(*parts), "old": row["value"], "new": value, "time": t}
    finally:
        con.close()


def add_sites(db_path: Path, sites_path: Path) -> dict:
    """``vaultsim add-sites``: register sites in an existing vault (docs/25 §2.9; A_control's sites in the
    resident, H-253). A site that already exists with the same attributes is skipped; with other attributes
    it is refused (``EditError``)."""
    sites = read_sites(sites_path)
    con = vdb.connect(db_path)
    try:
        added, same = [], []
        for s in sorted(sites, key=lambda s: s["site"]):
            r = con.execute("SELECT name, country, tz FROM site WHERE site = ?", (s["site"],)).fetchone()
            if r is not None:
                if (r["name"], r["country"], r["tz"]) != (s["name"], s["country"], s["tz"]):
                    raise EditError(f"site {s['site']} exists with other attributes")
                same.append(s["site"])
                continue
            con.execute("INSERT INTO site (site, name, country, tz) VALUES (:site, :name, :country, :tz)", s)
            added.append(s["site"])
        if added:
            t = vdb.tick(con)
            n = con.execute("SELECT COALESCE(MAX(seq), 0) FROM vault_audit").fetchone()[0]
            con.executemany(
                "INSERT INTO vault_audit (seq, time, user, object_level, object_key, action, old, new, reason) "
                "VALUES (?, ?, 'study.admin', 'site', ?, 'create', NULL, NULL, 'add-sites')",
                [(n + i, t, s) for i, s in enumerate(added, 1)])
        con.commit()
        return {"added": added, "already_present": same}
    finally:
        con.close()


def set_migration(db_path: Path, migration: str | None) -> dict:
    """``vaultsim set-migration``: name the study migration (project) the next loads belong to (H-253). The
    S11 load and volume budget is counted per migration id; ``None`` clears it."""
    con = vdb.connect(db_path)
    try:
        if migration:
            vdb.meta_set(con, "migration", migration)
        else:
            con.execute("DELETE FROM meta WHERE key = 'migration'")
        con.commit()
        return {"migration": migration}
    finally:
        con.close()
