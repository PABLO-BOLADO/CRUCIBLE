"""Command line of vaultsim (docs/25 §2.9).

    python -m vaultsim init --design cde.json --sites sites.csv --study XP-301 --out vault.db
    python -m vaultsim load --stdin --db <db> [--rules on|off] [--inject <file>] [--migration <id>]
    python -m vaultsim extract <db> --stdout
    python -m vaultsim load-package <pkg> --db <db> [--rules on|off] [--inject <file>]   [legacy]
    python -m vaultsim report <db> --load <n> [--out <dir>]
    python -m vaultsim extract <db> --out <dir>                                         [legacy]
    python -m vaultsim edit <db> --key <item key> --value <v> [--unit <u>] [--user <u>] [--reason <r>]
    python -m vaultsim apply-design-change <change.json> --db <db> [--design <cde.json>] [--out-design <cde.json>]
    python -m vaultsim add-sites <db> --sites <sites.csv>
    python -m vaultsim snapshot <db> [--out <hashes.json>]
    python -m vaultsim set-migration <db> --id <migration id>   (S11 budget per migration; --id "" clears)
    python -m vaultsim serve <db> [--port 8765] [--user <u> --password <p>]
        HTTP test double of the Vault REST API on 127.0.0.1 only (W4; see vaultsim/http_api.py).

``load --stdin`` and ``extract --stdout`` use the ``vaultsim.stream.v1`` stream format
(docs/20 §12): the package arrives on standard input and the extract leaves on standard output;
no data is read from or written to disk. The file-based forms are kept for compatibility and
marked legacy.

Exit codes: 0 ok; 2 package/stream refused (nothing loaded), invalid edit, design change refused
(nothing written) or site conflict (also argument errors).
"""

from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(prog="vaultsim", description="CRUCIBLE's test double of the Vault EDC target")
    sub = ap.add_subparsers(dest="cmd", required=True)

    p = sub.add_parser("init", help="create an empty vault instance")
    p.add_argument("--design", required=True, type=Path)
    p.add_argument("--sites", required=True, type=Path)
    p.add_argument("--study", required=True)
    p.add_argument("--out", required=True, type=Path)
    p.add_argument("--label")

    p = sub.add_parser("load", help="load a vaultsim.stream.v1 package from stdin (L1; nothing touches disk)")
    p.add_argument("--stdin", action="store_true", required=True, help="read the package stream from standard input")
    p.add_argument("--db", required=True, type=Path)
    p.add_argument("--rules", choices=("on", "off"), default="off")
    p.add_argument("--inject", type=Path)
    p.add_argument("--migration", help="study migration id (S11 budget per migration)")

    p = sub.add_parser("load-package", help="[legacy] load a sink_edc_migrator_package directory from disk")
    p.add_argument("package", type=Path)
    p.add_argument("--db", required=True, type=Path)
    p.add_argument("--rules", choices=("on", "off"), default="off")
    p.add_argument("--inject", type=Path)
    p.add_argument("--migration", help="study migration id (S11 budget per migration)")

    p = sub.add_parser("report", help="write the load report sheets as CSV")
    p.add_argument("db", type=Path)
    p.add_argument("--load", required=True, type=int)
    p.add_argument("--out", type=Path)

    p = sub.add_parser("extract", help="study-data-extract double (stream on stdout by default)")
    p.add_argument("db", type=Path)
    out_group = p.add_mutually_exclusive_group(required=True)
    out_group.add_argument("--stdout", action="store_true",
                           help="write the extract as a vaultsim.stream.v1 stream to standard output (L1; no files)")
    out_group.add_argument("--out", type=Path, help="[legacy] write the extract CSV files into this directory")

    p = sub.add_parser("edit", help="a site user edits a value after the load")
    p.add_argument("db", type=Path)
    p.add_argument("--key", required=True)
    p.add_argument("--value", required=True)
    p.add_argument("--unit")
    p.add_argument("--user", default="site.user")
    p.add_argument("--reason", default="Site correction after load")

    p = sub.add_parser("apply-design-change", help="apply an approved crucible.design_change.v1 (new casebook version)")
    p.add_argument("change", type=Path)
    p.add_argument("--db", required=True, type=Path)
    p.add_argument("--design", type=Path, help="optional: must equal the vault's current design")
    p.add_argument("--out-design", type=Path, help="optional: write the new cde.json here")

    p = sub.add_parser("add-sites", help="register sites in an existing vault")
    p.add_argument("db", type=Path)
    p.add_argument("--sites", required=True, type=Path)

    p = sub.add_parser("set-migration", help="name the study migration the next loads count against (S11)")
    p.add_argument("db", type=Path)
    p.add_argument("--id", required=True)

    p = sub.add_parser("snapshot", help="per-casebook hash snapshot")
    p.add_argument("db", type=Path)
    p.add_argument("--out", type=Path)

    p = sub.add_parser("serve", help="HTTP test double of the Vault REST API (127.0.0.1 only)")
    p.add_argument("db", type=Path)
    p.add_argument("--host", default="127.0.0.1", help="only 127.0.0.1 is allowed")
    p.add_argument("--port", type=int, default=8765, help="0 picks a free loopback port")
    p.add_argument("--user", default="cdms.migration.user")
    p.add_argument("--password", default="vaultsim")
    p.add_argument("--vault-id", default="vaultsim")
    p.add_argument("--version", default="26.1")

    a = ap.parse_args(argv)
    if a.cmd == "serve":
        from .http_api import VaultApiServer

        try:
            srv = VaultApiServer(a.db, host=a.host, port=a.port, users={a.user: a.password},
                                 vault_id=a.vault_id, version=a.version)
        except (ValueError, OSError) as e:
            print(f"serve refused: {e}", file=sys.stderr)
            return 2
        print(json.dumps({"url": srv.base_url, "db": str(a.db), "user": a.user,
                          "vaultId": a.vault_id, "version": a.version}, indent=2), flush=True)
        try:
            srv.serve_forever()
        except KeyboardInterrupt:
            pass
        finally:
            srv.close()
        return 0
    if a.cmd == "apply-design-change":
        from .design_change import DesignChangeRefused, apply_design_change, load_change

        try:
            v = apply_design_change(a.db, load_change(a.change), out_design=a.out_design, design_path=a.design)
        except (DesignChangeRefused, ValueError) as e:
            print(f"design change refused: {e}", file=sys.stderr)
            return 2
        print(json.dumps({"casebook_version": v}))
        return 0
    if a.cmd == "add-sites":
        from .ops import EditError, add_sites

        try:
            print(json.dumps(add_sites(a.db, a.sites), indent=2))
        except EditError as e:
            print(f"add-sites refused: {e}", file=sys.stderr)
            return 2
        return 0
    if a.cmd == "set-migration":
        from .ops import set_migration

        print(json.dumps(set_migration(a.db, a.id or None)))
        return 0
    if a.cmd == "snapshot":
        from .snapshot import snapshot

        snap = snapshot(a.db)
        text = json.dumps(snap, indent=2, sort_keys=True) + "\n"
        if a.out:
            a.out.write_text(text, encoding="utf-8", newline="\n")
            print(json.dumps({k: snap[k] for k in ("casebook_version", "casebooks", "root")}))
        else:
            sys.stdout.write(text)
        return 0
    if a.cmd == "init":
        from .ops import init_vault

        init_vault(a.design, a.sites, a.study, a.out, a.label)
        print(f"created {a.out}")
        return 0
    if a.cmd == "load":
        from .loader import PackageRejected, load_package_files
        from .stream import StreamRejected, parse_stream

        try:
            files = parse_stream(sys.stdin.buffer, expected_kind="package")
            res = load_package_files(a.db, files, rules=a.rules == "on", inject=a.inject, migration=a.migration)
        except (PackageRejected, StreamRejected) as e:
            print(f"package refused: {e}", file=sys.stderr)
            return 2
        print(json.dumps({"load_no": res.load_no, "package_hash": res.package_hash, "counts": res.counts,
                          "rule_effects": res.rule_effects}, indent=2, sort_keys=True))
        return 0
    if a.cmd == "load-package":
        from .loader import PackageRejected, load_package

        try:
            res = load_package(a.db, a.package, rules=a.rules == "on", inject=a.inject, migration=a.migration)
        except PackageRejected as e:
            print(f"package refused: {e}", file=sys.stderr)
            return 2
        print(json.dumps({"load_no": res.load_no, "package_hash": res.package_hash, "counts": res.counts,
                          "rule_effects": res.rule_effects}, indent=2, sort_keys=True))
        return 0
    if a.cmd == "report":
        from .report import write_report

        out = a.out or a.db.parent / f"report_load{a.load}"
        print(json.dumps(write_report(a.db, a.load, out), indent=2, sort_keys=True))
        return 0
    if a.cmd == "extract":
        if a.stdout:
            from .extract import extract_files
            from .stream import encode_stream

            stream = encode_stream("extract", extract_files(a.db).items())
            sys.stdout.buffer.write(stream)
            sys.stdout.buffer.flush()
            return 0
        from .extract import extract

        print(json.dumps(extract(a.db, a.out), indent=2, sort_keys=True))
        return 0
    if a.cmd == "edit":
        from .ops import EditError, edit_value

        try:
            print(json.dumps(edit_value(a.db, a.key, a.value, a.unit, a.user, a.reason), indent=2))
        except EditError as e:
            print(f"edit refused: {e}", file=sys.stderr)
            return 2
        return 0
    return 1


if __name__ == "__main__":  # pragma: no cover
    sys.exit(main())
