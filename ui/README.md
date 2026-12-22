# The CRUCIBLE interface (docs/10 §22)

A **Tauri 2** client of the single engine host of the installation. It talks to
the host with JSON-RPC over the local named pipe `\\.\pipe\crucible`; it opens
no socket, and closing the window never stops a run (U9).

## Why this is a separate workspace

Tauri 2 pulls `tokio`, which the engine's `deny.toml` bans: no crate of the
audited graph may open a socket. The interface is a client of a local pipe and
never talks to the network — docs/14 §7 gives it a firewall rule like any other
executable — but its dependency graph is not the audited one, so it is audited
apart (`ui/deny.toml`, IMPLEMENTATION_NOTES.md D-152).

```text
cargo test  --manifest-path ui/Cargo.toml
cargo build --manifest-path ui/Cargo.toml -p crucible-ui
```

## What is here

| Part | What it is |
| --- | --- |
| `crucible-ui-core` | The logic, without the shell: the JSON-RPC client over a transport (the pipe in production, a double in the tests), view models, the state catalogue of docs/10 §20.1 and the inventory of the acceptance criteria of §33 |
| `crucible-ui` | The Tauri shell: the commands `connect`, `call`, `runs`, `criteria`, `version` |
| `crucible-ui/ui/` | The frontend: static files, no build step, no dependency. `js/transport.js` (live host or recorded run), `js/dom.js` (helpers that build the screens without markup from data), `js/errors.js` (a refusal in plain words), `js/labels.js` (plain names for the engine's figures), `js/journey.js` (the twelve steps and what to do next), `js/views.js` (the screens), `js/app.js` (routing, acts, the work band and the method console), `js/files.js` (the native file chooser when the shell provides it), `js/wizard.js` (the new-study wizard: answers, in-app file browser, `project.draft`), `js/setup.js` (New study and Set-up), `js/decide.js` (record a decision on an active run), `js/acts.js` (Run tools: preflight, audit verify, goto, migration, destination snapshot, supersede, log rotation), `recording/recording.js` (a finished run, recorded from the host) |

The screens, the two reading modes (guided and technical) and the two sources
(live host, recorded run) are described in `delivery/guides/USER_GUIDE.md`.

The window opens on **All studies**, one line per study with its state, its last
act and what to do next. While an act works, a band shows the name of the step
and the elapsed time and the act buttons are disabled; the window can be closed
and the host keeps going. A refusal is explained in plain words, with its cause
and the checks that failed when the host sends them, and stays next to the step
until it is retried or closed; the codes stay in the technical detail. An actor
is shown by account name when it is the session's own account and by shortened
Windows SID otherwise. The method console keeps the study context and has a
**Back to the run** link. Long tables scroll with the page under a sticky
header.

## Opening it with no build

```text
cd ui/crucible-ui/ui
python -m http.server 8765 --bind 127.0.0.1
```

`http://127.0.0.1:8765/` opens the recorded run, read-only. The recording is
written by `crates/crucible-engine/tests/record_ui.rs` from the answers of the
host's read-only methods (`delivery/REBUILD.md` §5).

## What is not here

The interface performs the steps of a run and reads every evidence document. In
live mode it sets up a study (`New study` and `Set-up`: `project.create`,
`extract.start`, `run.create`, `site.register`), records the six kinds of
decision on an active run in the Decisions screen (`row.decide` in a form of its
own, and a JSON document for `plan.declare`, `column.decide`, `policy.decide`,
`amendment.apply` and `sponsor.signoff`), attaches external sign-offs
(`signoff.attach`) and signs the close act twice (`project.close`).
`design_change.apply`, `migration.set`, `target.snapshot`, `run.supersede`,
`contract.snapshot`, a standalone `preflight.run` and reopening a project have
no screen; they are done with the command line or the method console. The grid
(U6), the step editor (U5), the Kanban board, the portfolio (U35) and the
design-change screen (U38) of docs/10 are not implemented. `crucible_ui_core::criteria::CRITERIA`
is the inventory of U1–U38 against docs/10 §33; it was written for the
foundation and is conservative: a criterion is marked enforced only where a
test or a mechanism is named.
