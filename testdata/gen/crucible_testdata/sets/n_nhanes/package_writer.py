"""Write a ``source/`` package of N_nhanes (docs/25 §6.2): XPTs, ``odm.xml`` with the synthetic history,
``queries.csv``, ``attributes.csv`` and ``package.json``. Same layout as A_control's; only the constants
and the rows that the defect variant adds (``pkg.no_odm``, ``pkg.orphans``) differ."""

from __future__ import annotations

from pathlib import Path

from ...writers.csvs import write_attributes_csv, write_package_json, write_queries_csv
from ...writers.odm import AdminData, AuditRecord, Location, OdmWriter, Signature, SignatureDef, User
from ...writers.xpt import write_xpt
from .common import (
    CRA_MONITOR,
    CRF_DATASETS,
    DM_REVIEWER,
    ODM_FILE_OID,
    ODM_MDV_OID,
    SIGNATURE_DEF_OID,
    SOURCE_SYSTEM,
    STUDY,
    local_to_utc,
    site_users,
)
from .convert import DATASET_LABELS, NhPackage


def site_location(site: str) -> str:
    return f"SITE.{site}"


def write_xpts(pkg: NhPackage, src: Path) -> dict[str, int]:
    rows = {}
    for name, d in pkg.datasets.items():
        rows[name] = write_xpt(src / f"{name}.xpt", name, d.columns, d.rows, file_label=DATASET_LABELS[name])
    return rows


def write_odm(pkg: NhPackage, hist, path: Path) -> dict:
    keys = sorted(set(pkg.subjects) | set(pkg.orphans))
    sites = sorted({s for s, _ in keys})
    users = []
    for s in sites:
        u = site_users(s)
        for role in ("crc1", "crc2", "pi"):
            users.append(User(u[role], u[role], location_refs=(site_location(s),)))
    users += [User(DM_REVIEWER, DM_REVIEWER), User(CRA_MONITOR, CRA_MONITOR)]
    admin = AdminData(
        users=users,
        locations=[Location(site_location(s), f"Pseudo-site {s} (NHANES masked variance unit)") for s in sites],
        signature_defs=[SignatureDef(SIGNATURE_DEF_OID, "Investigator approval of the casebook",
                                     "I approve the data of this casebook as accurate and complete.")],
    )
    ds_order = {n: k for k, n in enumerate(CRF_DATASETS)}
    per_subject: dict[str, list] = {}
    for name in CRF_DATASETS:
        d = pkg.datasets[name]
        for i, info in enumerate(d.info):
            if (name, i) in pkg.no_odm:
                continue
            per_subject.setdefault(info.subject, []).append(
                (info.event_order, info.event_oid, int(info.event_seq), ds_order[name], int(info.form_seq),
                 int(info.ig_seq), name, i))
    item_cols = {n: [(c, pkg.datasets[n].col(c)) for c in pkg.datasets[n].item_columns()] for n in CRF_DATASETS}

    with OdmWriter(path, file_oid=ODM_FILE_OID, study_oid=STUDY, mdv_oid=ODM_MDV_OID, admin=admin,
                   source_system=SOURCE_SYSTEM) as w:
        for site, subj in keys:
            sig = hist.signatures.get(subj)
            signature = None
            if sig is not None:
                signature = Signature(sig[2], site_location(sig[0]), SIGNATURE_DEF_OID,
                                      local_to_utc(pkg.tz[sig[0]], sig[1]))
            entries = sorted(per_subject.get(subj, []))
            with w.subject(subj, site_ref=site_location(site), signature=signature):
                k = 0
                while k < len(entries):
                    ev_key = entries[k][:3]
                    with w.event(ev_key[1], repeat_key=str(ev_key[2])):
                        while k < len(entries) and entries[k][:3] == ev_key:
                            f_key = entries[k][3:5]
                            name = entries[k][6]
                            with w.form(name, repeat_key=str(f_key[1])):
                                while k < len(entries) and entries[k][:3] == ev_key and entries[k][3:5] == f_key:
                                    _, _, _, _, _, igseq, name, i = entries[k]
                                    _item_group(w, pkg, hist, name, i, item_cols[name])
                                    k += 1
    return w.counts.as_dict()


def _item_group(w: OdmWriter, pkg: NhPackage, hist, name: str, i: int, cols) -> None:
    d = pkg.datasets[name]
    info = d.info[i]
    row = d.rows[i]
    ins = hist.inserts[name][i]
    loc = site_location(info.site)
    tz = pkg.tz[info.site]
    ins_audit = AuditRecord(ins.user, loc, local_to_utc(tz, ins.local), source_id=info.record_id)
    with w.item_group(info.ig_oid, repeat_key=info.ig_seq, record_id=info.record_id):
        for col, ci in cols:
            v = row[ci]
            if not v:
                continue
            up = hist.updates.get((name, i, col))
            if up is None:
                w.item(col, v, "Insert", audit=ins_audit)
            else:
                w.item(col, up.previous, "Insert", audit=ins_audit)
                w.item(col, v, "Update", audit=AuditRecord(up.user, loc, local_to_utc(tz, up.local),
                                                          reason_for_change=up.reason, source_id=info.record_id))


def package_datasets(pkg: NhPackage, rows: dict[str, int]) -> list[dict]:
    out = []
    for name, d in pkg.datasets.items():
        out.append({
            "name": name,
            "file": f"{name}.xpt",
            "kind": d.kind,
            "rows": rows[name],
            "in_odm": d.in_odm,
            "label": DATASET_LABELS[name],
            "columns": [{"xpt": c.name, "item_oid": c.name if d.roles[c.name] in ("item", "unit") and d.in_odm else None,
                         "label": c.label, "role": d.roles[c.name]} for c in d.columns],
        })
    return out


def write_package(pkg: NhPackage, hist, src: Path) -> dict:
    src.mkdir(parents=True, exist_ok=True)
    rows = write_xpts(pkg, src)
    odm_counts = write_odm(pkg, hist, src / "odm.xml")
    n_msgs = write_queries_csv(src / "queries.csv", hist.queries)
    n_attr = write_attributes_csv(src / "attributes.csv", hist.attributes)
    write_package_json(src / "package.json", STUDY, SOURCE_SYSTEM, package_datasets(pkg, rows))
    return {"rows": rows, "odm": odm_counts, "query_messages": n_msgs, "attributes": n_attr}
