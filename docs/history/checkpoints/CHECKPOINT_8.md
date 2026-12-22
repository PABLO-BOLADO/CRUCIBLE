# CHECKPOINT 8 - Phase 8 (started)

> **Phase 8 is started, not finished.** docs/15 section 2 asks for the Tauri 2
> interface with **every screen of `docs/10`** and the criteria U1–U38 of its
> section 33. What is here: the **foundation** — the crate graph, the client of
> the engine host, the view models, the state catalogue, the inventory of the
> criteria and a shell that builds and runs. What is not: the screens
> themselves.

## 1. What was built

| Milestone | What it is |
| --- | --- |
| 8a | `ui/`: a **separate crate graph** for the interface (D-152), with its own lock and its own `deny.toml`, because Tauri 2 pulls `tokio`, which the engine's graph bans. |
| 8b | `ui/crucible-ui-core`: the JSON-RPC client over a **transport trait** — the named pipe in production, a double in the tests — with the id check, the mapping of the host's errors (`code`, `exit_code`, `reason_code`) and the refusal to retry on its own. |
| 8c | The view models of the screens the host can answer today (Connection, projects, runs), which carry ids, states and digests and **never a cell value** (U10). |
| 8d | The state catalogue of docs/10 §20.1: loading, empty, ready, error, locked, stale — and the rule that only a `Ready` screen offers an action. |
| 8e | `criteria`: the inventory of U1–U38. Each criterion says what enforces it today, which method of the host it waits for, or that no screen implements it yet. Nothing claims a criterion without saying why. |
| 8f | `ui/crucible-ui`: the Tauri 2 shell with the commands `connect`, `call`, `runs`, `criteria`, `version` and a static frontend (no bundler) with the Connection screen, the run listing, a method console and the criteria inventory. |

**Verified:** `cargo test --manifest-path ui/Cargo.toml` → 17 passed;
`cargo build -p crucible-ui` and `cargo clippy --workspace --all-targets -- -D
warnings` in `ui/` are clean.

## 2. What the criteria inventory says

Of the 38 criteria of docs/10 §33, the foundation enforces **11** and names the
mechanism or the test for each; **19** wait for a method of the host that does
not exist yet (`plan.impact`, `approve.gate4`, `rows.review`, `verify.postload`,
`portfolio.status`, `design_change.propose`, …); **8** have no screen at all
(the grid of 10⁷ rows, the decision queue, the accessibility audit, the
inspection mode, the screenshot policy, the documentation reviews).

The enforced ones are the ones a client can honour without a screen: no action
without its audit event (U3), exit code 7 for a missing capability (U4), closing
the interface never stops a run (U9), no value in a message or a view model
(U10), re-authentication verified by the host and not by the client (U14), the
stale state (U16), the close act's pair sums and two signatures (U20), the
cutover `GO` before GATE 5 (U23), the immutability and sequence of the act
(U24), `LOADED_UNCHANGED` apart from created and updated (U26) and no "send"
action with the package sink (U34).

## 3. What is not here, and why

- **The screens.** docs/10 describes 41 screens; the shell renders the
  Connection screen, the run listing, a method console and the criteria
  inventory. The grid, the decision queue, the sign-offs, the step editor, the
  board, the cell inspector, the load and readback, the cutover, the close act,
  the portfolio, the template library, the design change and the rest are not
  built: most of them need a method of the host that Phase 7 has not wired
  (D-154), and the rest is interface work that this session did not reach.
- **The accessibility audit (U8)** and the **screenshot policy (U17)**: not
  started.
- **No screenshot of the running window** was taken: the shell builds and the
  commands are exercised by the tests of `crucible-ui-core`, but nobody has
  looked at the window on a screen.

## 4. What remains, in order

1. The engine methods of Phase 7 (the run state machine), which unblock the
   screens that wait for them.
2. The screens of docs/10, in the order of the flow of its section 1.
3. The accessibility audit, the screenshot policy and the two documentation
   reviews (U22, U30).
