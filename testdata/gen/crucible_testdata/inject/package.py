"""Reading, copying and rewriting a ``generic_odm`` source package (docs/25 §6.2).

Only the XPT files that actually change are rewritten (with the shared :func:`write_xpt`, which
fixes header times), so untouched datasets stay byte-identical to the input. ``odm.xml`` is
patched as a stream: a changed CRF cell gets a new last ``ItemData`` transaction (``Update``, or
``Remove``/``IsNull`` when the cell is cleared), so the ODM history still ends on the XPT value.
"""

from __future__ import annotations

import csv
import io
import json
import re
import shutil
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any

from ..determinism import remove_tree, sha256_file
from ..writers.odm import xml_escape
from ..writers.xpt import XptColumn, read_xpt, write_xpt

COLUMN_NAMES = (
    "STUDYID", "SITEID", "SUBJID", "EVENTOID", "EVENTSEQ", "FORMOID", "FORMSEQ", "IGOID",
    "IGSEQ", "RECORDID", "VISIT", "VISITNUM",
)


def col_letters(index: int) -> str:
    """Bijective base-26 column letters (docs/02 §B.4), 0-based index."""
    n = index + 1
    out = ""
    while n > 0:
        n -= 1
        out = chr(ord("A") + n % 26) + out
        n //= 26
    return out


@dataclass
class Column:
    xpt: str
    item_oid: str | None
    label: str
    role: str
    index: int
    xpt_type: str
    letter: str

    @property
    def is_structural(self) -> bool:
        return self.role == "structural" or self.xpt in COLUMN_NAMES

    @property
    def is_item(self) -> bool:
        return bool(self.item_oid) and self.role in ("item", "unit", "lab", "continuation")


@dataclass
class Dataset:
    name: str
    file: str
    kind: str
    in_odm: bool
    label: str
    columns: list[Column]
    rows: list[list[Any]]
    meta_label: str = ""
    base_rows: int = 0
    dirty: bool = False

    def col(self, name: str) -> Column | None:
        for c in self.columns:
            if c.xpt == name:
                return c
        return None

    def index(self, name: str) -> int | None:
        c = self.col(name)
        return None if c is None else c.index

    def row_dict(self, row: list[Any]) -> dict[str, Any]:
        return {c.xpt: row[c.index] for c in self.columns}


class PackageError(RuntimeError):
    """The input is not a supported generic_odm package."""


class GenericPackage:
    def __init__(self, source_dir: Path):
        self.source_dir = Path(source_dir)
        pkg_path = self.source_dir / "package.json"
        if not pkg_path.exists():
            raise PackageError(f"{self.source_dir}: no package.json (not a generic_odm package)")
        with open(pkg_path, "r", encoding="utf-8") as fh:
            self.meta: dict = json.load(fh)
        if self.meta.get("format") != "crucible-generic-odm-package" or self.meta.get("profile") != "generic_odm":
            raise PackageError(
                f"{self.source_dir}: unsupported package format {self.meta.get('format')!r} "
                f"(profile {self.meta.get('profile')!r}); the injector supports generic_odm "
                "(crucible-generic-odm-package) only (R_rave and I_inform use vendor-like formats)"
            )
        self.study = self.meta.get("study", self.source_dir.name)
        self.datasets: dict[str, Dataset] = {}
        for d in self.meta.get("datasets", []):
            name = d["name"]
            path = self.source_dir / d["file"]
            xmeta, rows = read_xpt(path)
            cols = []
            pkg_cols = d.get("columns", [])
            if [c.get("xpt") for c in pkg_cols] != xmeta["columns"]:
                raise PackageError(
                    f"{path}: package.json columns {[c.get('xpt') for c in pkg_cols]} differ from "
                    f"the XPT columns {xmeta['columns']}"
                )
            for i, (pc, xtype) in enumerate(zip(pkg_cols, xmeta["types"])):
                cols.append(
                    Column(
                        xpt=pc["xpt"],
                        item_oid=pc.get("item_oid"),
                        label=pc.get("label") or xmeta["labels"][i],
                        role=pc.get("role") or "item",
                        index=i,
                        xpt_type=xtype,
                        letter=col_letters(i),
                    )
                )
            ds = Dataset(
                name=name,
                file=d["file"],
                kind=d.get("kind", "crf"),
                in_odm=bool(d.get("in_odm")),
                label=d.get("label", ""),
                columns=cols,
                rows=rows,
                meta_label=xmeta.get("label", ""),
                base_rows=len(rows),
            )
            self.datasets[name] = ds

    # --- helpers -------------------------------------------------------------------------
    @property
    def datasets_in_order(self) -> list[Dataset]:
        return list(self.datasets.values())

    def total_rows(self) -> int:
        return sum(d.base_rows for d in self.datasets.values())

    def subject_keys(self) -> set[str]:
        out: set[str] = set()
        dm = self.datasets.get("DM")
        if dm is None:
            return out
        ci = dm.index("SUBJID")
        if ci is None:
            return out
        for r in dm.rows:
            v = r[ci]
            if isinstance(v, str) and v:
                out.add(v)
        return out

    def row_site_subject(self, ds: Dataset, row: list[Any]) -> tuple[str | None, str | None]:
        si = ds.index("SITEID")
        ui = ds.index("SUBJID")
        site = row[si] if si is not None and isinstance(row[si], str) else None
        subject = row[ui] if ui is not None and isinstance(row[ui], str) else None
        return site, subject

    def mark_dirty(self, ds: Dataset) -> None:
        ds.dirty = True

    # --- output --------------------------------------------------------------------------
    def copy_source(self, out_source: Path) -> None:
        out_source = Path(out_source)
        if out_source.exists():
            remove_tree(out_source)
        out_source.parent.mkdir(parents=True, exist_ok=True)
        shutil.copytree(self.source_dir, out_source, dirs_exist_ok=True)

    def write_data(
        self,
        out_source: Path,
        odm_updates: dict[str, dict[str, str | None]] | None = None,
        odm_renames: dict[str, str] | None = None,
        csv_renames: dict[str, str] | None = None,
    ) -> dict[str, list[dict]]:
        """Write changed XPTs, package.json, odm.xml and legacy CSVs into ``out_source``."""
        changed_xpts = []
        for ds in self.datasets.values():
            if not ds.dirty:
                continue
            path = out_source / ds.file
            columns = [XptColumn(c.xpt, c.label[:40], c.xpt_type) for c in ds.columns]
            write_xpt(path, ds.name, columns, ds.rows, file_label=ds.meta_label)
            changed_xpts.append({"dataset": ds.name, "file": ds.file, "rows": len(ds.rows)})
        if any(len(d.rows) != d.base_rows for d in self.datasets.values()):
            for entry in self.meta["datasets"]:
                entry["rows"] = len(self.datasets[entry["name"]].rows)
            self._write_package_json(out_source / "package.json")
        if odm_updates or odm_renames:
            odm = out_source / self.meta.get("odm", "odm.xml")
            if odm.exists():
                rewrite_odm(odm, odm_updates or {}, odm_renames or {})
        if csv_renames:
            for key in ("queries", "attributes"):
                p = out_source / self.meta.get(key, f"{key}.csv")
                if p.exists():
                    rename_csv_subject(p, csv_renames)
        return {"changed_xpts": changed_xpts}

    def _write_package_json(self, path: Path) -> None:
        from ..determinism import write_json

        write_json(path, self.meta)


# --------------------------------------------------------------------------------------------
# ODM streaming patch
# --------------------------------------------------------------------------------------------
_RE_RECORD = re.compile(rb'xcr:RecordID="([^"]*)"')
_RE_ITEM_OID = re.compile(rb'<ItemData [^>]*ItemOID="([^"]*)"')
_RE_USER = re.compile(rb'<UserRef UserOID="([^"]*)"')
_RE_LOC = re.compile(rb'<LocationRef LocationOID="([^"]*)"')
_RE_DT = re.compile(rb"<DateTimeStamp>([^<]*)</DateTimeStamp>")


def _first_admin_defaults(odm_path: Path) -> tuple[bytes, bytes]:
    """First UserRef and LocationRef in AdminData (small prefix scan); fallback literals."""
    user, loc = b"test.dataentry1", b"SITE.unknown"
    with open(odm_path, "rb") as fh:
        chunk = fh.read(1 << 20)
    m = re.search(rb'<User OID="([^"]*)"', chunk)
    if m:
        user = m.group(1)
    m = re.search(rb'<Location OID="([^"]*)"', chunk)
    if m:
        loc = m.group(1)
    return user, loc


def rewrite_odm(
    odm_path: Path,
    updates: dict[str, dict[str, str | None]],
    renames: dict[str, str],
) -> None:
    """Stream-patch ``odm.xml``.

    ``updates`` maps RECORDID -> ordered ``{ItemOID: new value or None}``. For each matching
    ``ItemGroupData`` the new ``ItemData`` transactions are emitted just before its closing tag,
    reusing the record's own UserRef/LocationRef/DateTimeStamp. ``renames`` maps old SubjectKey ->
    new SubjectKey.
    """
    if not updates and not renames:
        return
    default_user, default_loc = _first_admin_defaults(odm_path)
    temp = odm_path.with_suffix(odm_path.suffix + ".tmp")
    rename_bytes = [
        (b'SubjectKey="' + xml_escape(old).encode("utf-8") + b'"',
         b'SubjectKey="' + xml_escape(new).encode("utf-8") + b'"')
        for old, new in sorted(renames.items())
    ]
    current: str | None = None
    group_indent = b""
    item_indent: bytes | None = None
    user = default_user
    loc = default_loc
    dt = b"2026-01-01T00:00:00Z"
    with open(odm_path, "rb") as fin, open(temp, "wb") as fout:
        for line in fin:
            if b"<SubjectData " in line and rename_bytes:
                for old_b, new_b in rename_bytes:
                    if old_b in line:
                        line = line.replace(old_b, new_b)
            if b"<ItemGroupData " in line:
                m = _RE_RECORD.search(line)
                current = m.group(1).decode("utf-8", "replace") if m else None
                group_indent = line[: len(line) - len(line.lstrip(b" "))]
                item_indent = None
                user, loc, dt = default_user, default_loc, b"2026-01-01T00:00:00Z"
                fout.write(line)
                continue
            if current is not None:
                if b"<ItemData " in line and item_indent is None:
                    item_indent = line[: len(line) - len(line.lstrip(b" "))]
                m = _RE_USER.search(line)
                if m:
                    user = m.group(1)
                m = _RE_LOC.search(line)
                if m:
                    loc = m.group(1)
                m = _RE_DT.search(line)
                if m:
                    dt = m.group(1)
                if b"</ItemGroupData>" in line:
                    rec_updates = updates.get(current)
                    if rec_updates:
                        indent = item_indent if item_indent is not None else group_indent + b"  "
                        inner = indent + b"  "
                        for item_oid, value in rec_updates.items():
                            oid_b = xml_escape(item_oid).encode("utf-8")
                            if value is None:
                                attrs = b'<ItemData ItemOID="' + oid_b + b'" TransactionType="Remove" IsNull="Yes">'
                            else:
                                val_b = xml_escape(value).encode("utf-8")
                                attrs = (b'<ItemData ItemOID="' + oid_b + b'" TransactionType="Update" Value="' + val_b + b'">')
                            src_b = xml_escape(current).encode("utf-8")
                            fout.write(indent + attrs + b"\n")
                            fout.write(inner + b"<AuditRecord>\n")
                            fout.write(inner + b"  <UserRef UserOID=\"" + user + b"\"/>\n")
                            fout.write(inner + b"  <LocationRef LocationOID=\"" + loc + b"\"/>\n")
                            fout.write(inner + b"  <DateTimeStamp>" + dt + b"</DateTimeStamp>\n")
                            fout.write(inner + b"  <ReasonForChange>Data entry correction</ReasonForChange>\n")
                            fout.write(inner + b"  <SourceID>" + src_b + b"</SourceID>\n")
                            fout.write(inner + b"</AuditRecord>\n")
                            fout.write(indent + b"</ItemData>\n")
                    fout.write(line)
                    current = None
                    continue
            fout.write(line)
    temp.replace(odm_path)


def rename_csv_subject(path: Path, renames: dict[str, str]) -> None:
    """Replace SUBJID values of a legacy CSV, keeping RFC 4180 minimal quoting and LF."""
    with open(path, "r", encoding="utf-8", newline="") as fh:
        rows = list(csv.reader(fh))
    if not rows:
        return
    header = rows[0]
    if "SUBJID" not in header:
        return
    idx = header.index("SUBJID")
    changed = False
    for r in rows[1:]:
        if idx < len(r) and r[idx] in renames:
            r[idx] = renames[r[idx]]
            changed = True
    if not changed:
        return
    buf = io.StringIO()
    w = csv.writer(buf, lineterminator="\n", quoting=csv.QUOTE_MINIMAL)
    w.writerows(rows)
    from ..determinism import write_text

    write_text(path, buf.getvalue())


def package_input_hash(source_dir: Path) -> str:
    """SHA-256 over the sorted (relative path, file sha256) pairs of the source package."""
    import hashlib

    h = hashlib.sha256()
    files = sorted(p for p in Path(source_dir).rglob("*") if p.is_file())
    for p in files:
        rel = p.relative_to(source_dir).as_posix()
        h.update(rel.encode("utf-8"))
        h.update(b"\0")
        h.update(sha256_file(p).encode("ascii"))
        h.update(b"\n")
    return "sha256:" + h.hexdigest()
