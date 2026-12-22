# `verifier-py` — the independent verifier of CRUCIBLE

A third party verifies without trusting the tool (docs/08 §2). This package
re-implements, **from the specification and against the pinned vectors**, what
the engine defines. It shares no code with the Rust crates and needs nothing
but the Python standard library: BLAKE3 is implemented here, so the verifier
runs on a machine with no network and no wheels.

## Scope: the full verifier (docs/15 §2, Phase 6)

| What | Where | Vectors |
| --- | --- | --- |
| The canonical cell encoding, RAW and INTERP (docs/02 A.3, A.4) | `canonical.py` | `canonical.jsonl` (24) |
| The keyed digests and the four key domains (docs/02 A.6, A.7) | `hashes.py`, `blake3.py` | `digest.jsonl` (24) |
| The comparison form, the composite key and `key_hash` (docs/02 A.9) | `canonical.py` | `keymap.jsonl` (9) |
| The Merkle tree of docs/20 §1.2.1 | `merkle.py` | `merkle.jsonl` (7) |
| The closed regex dialect and its translator (docs/21 §0.4) | `regex_dialect.py` | `regex.jsonl` (35) |
| The **seventeen operations** (docs/21 §1) | `ops.py` | `ops.jsonl` (215 of 215) |
| The B ↔ A lineage closure and `lineage_root_ab` (docs/04 §4.9) | `lineage.py` | recomputed from the evidence |
| The signed GATE 4 report (docs/04 §4.1–§4.9) | `report.py` | the digest of the canonical bytes |
| The **age decryptor** (docs/14 §4.2, §10) | `age.py` | `age.jsonl` (7, written by the reference `age` crate) |
| The **Parquet subset** of the layout (docs/20 §10.2) | `parquet.py` | read back from a real extract |
| **Auditor 2 of GATE 3.2**: the transformation of A into B (docs/04 §3.2) | `extract.py`, `design.py`, `plan.py`, `decisions.py`, `chain.py`, `events.py`, `transform.py`, `auditor.py` | the digests of B of a real run |

Phase 5 delivered `identity`, `cast` and `parse_date`; Phase 6 added the other
fourteen, the Parquet reader and the age decryptor. The source-type tables are
still to come; a vector this verifier does not implement is reported as `skipped`, never as a
pass.

## Auditor 2 of GATE 3.2 (D-169)

`python -m crucible_verifier transform --config <study.toml> --run <run dir>
--extract <extract dir> [--design <cde.json>] [--design-changes <dir>]
[--applied <applied.json>] --out <document.json>` reads the extract of A, the
plan, the rulepack, the template, the design and the signed decisions of the
run, applies the operations with its own `ops.py` — it calls no Rust and reads
no B — and writes the digests of B per pair and per block. The engine starts it
before its own transformation and reads its document after it; a digest that
differs refuses the run (docs/04 §3.2.4, level 1).

Nothing in the document is a value of A: pairs, digests, control totals and
tranche identifiers only.

## Running it

```powershell
$env:PYTHONPATH = "verifier-py"
python -m crucible_verifier vectors --dir tests/vectors --rulepack testdata/B_poor/rulepack
python -m crucible_verifier lineage --evidence <closure>.jsonl --manifest <closure>.json --pair DM->DM
python -m crucible_verifier report  --document <report>.json --digest b3:...
python -m crucible_verifier transform --config <study.toml> --run <run> --extract <extract> --out <document.json>
```

`cargo xtask ci` runs the first command (step 4, `vectors(verifier-py)`) and
then the five tests of `test_113_verifier_lineage.rs` with the same
interpreter, which is `CRUCIBLE_VERIFIER_PYTHON` or `python`.

## The age decryptor (docs/14 §4.2, §10)

`age.py` implements X25519 (RFC 7748), ChaCha20-Poly1305 (RFC 8439),
HKDF-SHA256, HMAC-SHA256, scrypt and Bech32 in pure Python, and reads the age
v1 header, its stanzas, the header MAC and the STREAM payload, one chunk at a
time, **to memory**.

> **What its vectors prove.** `tests/vectors/age.jsonl` is written by the
> **reference `age` crate** from the engine and pinned in the repository:
>
> ```text
> cargo run -p crucible-core --example emit_age_vectors > tests/vectors/age.jsonl
> ```
>
> This verifier decrypts those files, so the vectors are **interoperability
> with the reference implementation**: the header, the X25519 stanza, the
> header MAC, the STREAM payload with its 64 KiB chunking, and the refusal of
> a tampered header, a tampered payload and a wrong identity.
>
> What is still **not** covered: this module's own encryptor (CRUCIBLE never
> writes age from Python) and its **scrypt** path, for which no reference file
> is pinned (`IMPLEMENTATION_NOTES.md` D-139).

## The Unicode version (docs/02 §A.5b)

The engine pins the tables of its normalization crate (`18.0.0`). The verifier
**never uses the interpreter's `unicodedata` without saying so**: it prints the
version it ships and the version the evidence declares, and `canonical.check_unicode_version`
refuses when they differ. The vectors pin their expected bytes, so a
divergence shows as a failed vector; a **real evidence package** needs vendored
tables of the declared version, which is a Phase 6 item.

## What is deliberately not here

* No value ever reaches a log: the verifier prints identifiers, digests and
  counts, and a failure message carries the address of the cell, never its
  value.
* No clock, no randomness, no dictionary-order dependency in anything that is
  hashed or decided.
