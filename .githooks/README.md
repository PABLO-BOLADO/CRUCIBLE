# Git hooks of CRUCIBLE

Installed with `git config core.hooksPath .githooks` (Phase 0, docs/14 §3).

| Hook | Rule | What it does |
| --- | --- | --- |
| `pre-commit` | G10 | Rejects data artifacts (`*.parquet`, `*.age`, `*.db`, `*.sqlite`, `*.sqlite3`, `*.jsonl`, `*.cov`) outside `tests/vectors/` and `testdata/`, any path under `CRUCIBLE-data`, any file under `testdata/<set>/` that the set's `MANIFEST.json` does not list, credential patterns anywhere in the added lines, and PHI patterns in the added lines of everything except `tests/vectors/`, `docs/` and `testdata/` |
| `pre-push` | G10, G12 | Repeats the G10 path rules over the pushed range, then runs `cargo xtask ci` and lets nothing out if it fails |

## Why `tests/vectors/` is exempt from the data-file rule

The canonical vectors of docs/02 §A.8 and docs/20 §1.2 are `*.jsonl` files that
must be consumed by Rust **and** by `verifier-py`; they are test vectors, not
data (docs/14 §4.5).

## Why `testdata/<set>/` needs a manifest

H-237: a test set is synthetic or open, carries no PHI, and its manifest lists
its files, its generator, its fixed seed and its licence. A file that the
manifest does not list is refused, and so is every file of a set that has no
manifest yet: the hook fails closed.

## Credential patterns

The scan looks for a private key header, the well-known token prefixes
(`AKIA…`, `ghp_…`, `xox?-…`, `sk-…`) and an assignment of a secret:
`name`, **only blanks**, `:` or `=`, an optional quote and at least 20
characters of value. The "only blanks" rule is deliberate: it keeps prose such
as ``the caller's token**: `ImpersonateNamedPipeClient` `` out of the scan,
because a credential is written as `name = value` and never as a sentence. The
first version of this hook matched the prose and refused a legitimate commit.

## PHI patterns

The scan looks for a US-style social security number and for a date next to a
birth-date key. It is a **second barrier**, not the control: the control is that
no real study data ever enters the repository (docs/14 §4.1), enforced by the
`.gitignore`, by the data root living outside OneDrive and by the manifest rule
above.
