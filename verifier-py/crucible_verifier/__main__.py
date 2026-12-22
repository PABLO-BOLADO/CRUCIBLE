"""The command line of `verifier-py`.

```
python -m crucible_verifier vectors --dir tests/vectors --rulepack <dir>
python -m crucible_verifier lineage --evidence <file> --manifest <file>
python -m crucible_verifier report  --document <file>
python -m crucible_verifier transform --config <toml> --run <dir> --extract <dir>
```

Exit code 0 when everything checked is equal, 1 otherwise. Nothing is reported
as verified that was not run.
"""

from __future__ import annotations

import argparse
import json
import os
import sys

from . import canonical, hashes, vectors

# The Unicode version the engine embeds (docs/02 A.5b): `config/crucible.toml`
# only checks it, the crate pins it.
DECLARED_UNICODE_VERSION = "18.0.0"


def _plain(path):
    """The extended-length form `\\\\?\\C:\\...` that `canonicalize` produces is
    accepted by the OS but not by every call, and it forbids forward slashes:
    the verifier works on the plain form."""
    if isinstance(path, str) and path.startswith("\\\\?\\"):
        return path[4:]
    return path


def _print_unicode_banner(stream) -> None:
    stream.write(
        "unicode: the evidence declares %s and this interpreter ships %s\n"
        % (DECLARED_UNICODE_VERSION, canonical.UNICODE_VERSION)
    )


def cmd_vectors(args) -> int:
    directory = _plain(args.dir)
    results = [
        vectors.run_canonical(os.path.join(directory, "canonical.jsonl")),
        vectors.run_digest(os.path.join(directory, "digest.jsonl")),
        vectors.run_keymap(os.path.join(directory, "keymap.jsonl")),
        vectors.run_merkle(os.path.join(directory, "merkle.jsonl")),
        vectors.run_regex(os.path.join(directory, "regex.jsonl")),
        vectors.run_tz(os.path.join(directory, "tz.jsonl")),
    ]
    age_path = os.path.join(directory, "age.jsonl")
    if os.path.exists(age_path):
        results.append(vectors.run_age(age_path))
    else:
        sys.stdout.write("age        not run: %s does not exist\n" % age_path)
    # Without a rulepack the vectors of the four operations that read one are
    # reported as skipped; the rest still run.
    results.append(
        vectors.run_ops(
            os.path.join(directory, "ops.jsonl"),
            _plain(args.rulepack) if args.rulepack else None,
        )
    )
    ok = True
    for result in results:
        sys.stdout.write(str(result) + "\n")
        for failure in result.failures:
            sys.stdout.write("  FAIL %s\n" % failure)
        ok = ok and result.ok()
    if canonical.UNICODE_VERSION != DECLARED_UNICODE_VERSION:
        # docs/02 A.5b: the verifier never uses the interpreter's tables
        # without saying so. The vectors pin their expected bytes, so a
        # divergence would show as a failed vector; a real evidence package
        # needs the vendored tables of the declared version.
        sys.stdout.write(
            "note       the NFC tables of this interpreter are not the declared ones; "
            "the vectors are checked against their pinned bytes, a real evidence "
            "package would be refused\n"
        )
    sys.stdout.write("vectors: %s\n" % ("ok" if ok else "FAILED"))
    return 0 if ok else 1


def cmd_lineage(args) -> int:
    from . import lineage

    result = lineage.verify_evidence(_plain(args.evidence), _plain(args.manifest), args.pair)
    for line in result.report():
        sys.stdout.write(line + "\n")
    return 0 if result.ok() else 1


def cmd_report(args) -> int:
    from . import report

    result = report.verify(_plain(args.document), args.digest)
    for line in result.report():
        sys.stdout.write(line + "\n")
    return 0 if result.ok() else 1


def cmd_transform(args) -> int:
    """Auditor 2 of GATE 3.2: transforms A into B with this verifier's own
    operations and writes the digests of B per pair and per block."""
    from . import auditor

    try:
        document = auditor.run_auditor(
            args.config,
            args.run,
            args.extract,
            args.design,
            args.design_changes,
            args.applied,
        )
    except Exception as error:  # noqa: BLE001 - the auditor reports, never guesses
        sys.stderr.write("auditor2: %s\n" % error)
        return 1
    if args.out:
        auditor.write_document(document, _plain(args.out))
    else:
        sys.stdout.write(json.dumps(document, sort_keys=True) + "\n")
    return 0


def main(argv=None) -> int:
    parser = argparse.ArgumentParser(prog="crucible_verifier")
    sub = parser.add_subparsers(dest="command", required=True)

    vectors_parser = sub.add_parser("vectors", help="check tests/vectors/*.jsonl")
    vectors_parser.add_argument("--dir", default="tests/vectors")
    vectors_parser.add_argument("--rulepack", default=None)
    vectors_parser.set_defaults(func=cmd_vectors)

    lineage_parser = sub.add_parser("lineage", help="recompute lineage_root_ab")
    lineage_parser.add_argument("--evidence", required=True)
    lineage_parser.add_argument("--manifest", required=True)
    lineage_parser.add_argument("--pair", default=None)
    lineage_parser.set_defaults(func=cmd_lineage)

    report_parser = sub.add_parser("report", help="verify a crucible.report.v1")
    report_parser.add_argument("--document", required=True)
    report_parser.add_argument("--digest", default=None)
    report_parser.set_defaults(func=cmd_report)

    transform_parser = sub.add_parser(
        "transform", help="Auditor 2 of GATE 3.2: the digests of B per pair and block"
    )
    transform_parser.add_argument("--config", required=True, help="the study configuration")
    transform_parser.add_argument("--run", required=True, help="the directory of the run")
    transform_parser.add_argument("--extract", required=True, help="the directory of the extract")
    transform_parser.add_argument("--design", default=None, help="the design in force")
    transform_parser.add_argument(
        "--design-changes", default=None, help="the directory of the design changes"
    )
    transform_parser.add_argument(
        "--applied", default=None, help="the design changes already applied"
    )
    transform_parser.add_argument("--out", default=None, help="where the document is written")
    transform_parser.set_defaults(func=cmd_transform)

    args = parser.parse_args(argv)
    return args.func(args)


if __name__ == "__main__":
    raise SystemExit(main())
