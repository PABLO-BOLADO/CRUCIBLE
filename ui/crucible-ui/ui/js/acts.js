// Run tools: the acts the engine host serves outside the twelve steps of a
// run, which no other screen calls. Each card says in plain words what the
// act does and who may do it, names the method and capability in Technical,
// asks before anything is written, and shows the host's answer as it came.
//
//   preflight.run    GATE 0 again on this machine (RUN)
//   audit.verify     every chain, anchor and signature of the study (AUDIT_VERIFY)
//   goto             where a cell address or a legacy key lives in the extract (BOARD)
//   migration.set    the migration the loads of the run count against (RUN)
//   target.snapshot  the state of the destination before a resident step (RUN)
//   contract.snapshot  the destination contract frozen for this run (EXTRACT)
//   run.supersede    a corrective child run covers this run (RUN)
//   log.rotate       the application log is rotated now (CONFIG_CHANGE)
//
// Nothing here is decided by the interface: a refusal is the host's, shown
// with its reason.

"use strict";

(function (C) {
    const { h, hash, kv, raw, state, table } = C.dom;
    const L = C.labels;

    // The roles of docs/03 §12.3 for the capabilities used here.
    const ROLES = {
        RUN: "Operator or Supervisor",
        EXTRACT: "Operator or Supervisor",
        CONFIG_CHANGE: "Operator or Supervisor",
        AUDIT_VERIFY: "any role",
        BOARD: "any role",
    };

    function refusedWhy(cap) {
        if (C.app.source.kind !== "live") return "This is a recorded run: it can be read, not changed.";
        const sess = C.app.session || {};
        if (new Set(sess.capabilities || []).has(cap)) return null;
        return "This needs " + ROLES[cap] + " (permission: " + L.plain(cap) + "). You hold: " + ((sess.roles || []).join(", ") || "no role") + ".";
    }

    const field = (id, label, attrs) => h("div", { class: "field" }, h("label", { for: id, text: label }),
        h("input", Object.assign({ type: "text", id, autocomplete: "off", spellcheck: "false" }, attrs || {})));

    // One card: its explanation, its inputs, one button, and two areas for
    // the answer and for a refusal.
    function card(spec) {
        const why = refusedWhy(spec.capability);
        const result = h("div", { class: "act-result", "aria-live": "polite" });
        const problem = h("div", { "aria-live": "polite" });
        const button = h("button", { type: "submit", class: spec.primary ? "primary" : null, disabled: !!why, "data-act-button": "", text: spec.verb });
        const form = h("form", {
            class: "act-form",
            onsubmit: async (e) => {
                e.preventDefault();
                problem.replaceChildren();
                const params = spec.params();
                if (params === null) return;
                if (params.error) { problem.replaceChildren(state("error", params.error[0], params.error[1])); return; }
                let answer;
                if (spec.read) {
                    button.disabled = true;
                    try { answer = await C.api.call(spec.method, params); } catch (err) { answer = { ok: false, kind: "error", message: String((err && err.message) || err) }; }
                    button.disabled = false;
                } else {
                    answer = await C.actions.act({
                        title: spec.confirm, working: spec.working, done: spec.done, button,
                        lines: [...spec.lines, h("p", { class: "tech muted", text: "Method " + spec.method + " · capability " + spec.capability })],
                        method: spec.method, params,
                    });
                    if (answer === null) return;
                }
                if (answer.ok) result.replaceChildren(...[].concat(spec.show(answer.result)), raw("Raw answer: " + spec.method, answer.result));
                else problem.replaceChildren(C.errors.panel(answer, { dismiss: () => problem.replaceChildren() }));
            },
        }, spec.inputs || [], h("div", { class: "actions" }, button));
        return h("section", { class: "block act-card", dataset: { act: spec.method } },
            h("h3", { text: spec.title }),
            h("p", { text: spec.plain }),
            h("p", { class: "tech muted", text: "Method " + spec.method + " · capability " + spec.capability + " · " + ROLES[spec.capability] }),
            why ? h("p", { class: "why", text: why }) : null,
            form, problem, result);
    }

    async function tools(ctx) {
        const [st, runs] = await Promise.all([
            C.api.get("run.state", { project_id: ctx.pid, run_id: ctx.rid }),
            C.api.get("run.list", { project_id: ctx.pid }),
        ]);
        const run = { project_id: ctx.pid, run_id: ctx.rid };
        const stage = st.ok ? st.result.stage : null;
        const others = runs.ok ? (runs.result.runs || []).filter((r) => r.run_id !== ctx.rid) : [];

        const preflight = card({
            title: "Check this machine again (GATE 0)", method: "preflight.run", capability: "RUN", verb: "Run the preconditions check",
            plain: "Runs the preconditions of GATE 0 again — disk, memory, the vault double, the configuration — and writes a new signed preconditions manifest for this run. A failed blocking check is shown with its reason.",
            confirm: "Run the preconditions check again?", working: "Checking the machine…", done: "The preconditions check ran.",
            lines: ["The host evaluates every precondition and writes a new signed manifest. Nothing of the study is changed."],
            params: () => run,
            show: (r) => kv([["Result", L.plain(r.result)], ["Exit code", r.exit_code], ["Manifest", hash(r.manifest_hash), "tech"],
                ["Failed checks", ((r.manifest || {}).assertions || []).filter((a) => a.status === "FAIL").map((a) => L.pretty(a.name)).join(", ") || "none"]]),
        });

        const audit = card({
            title: "Verify the audit trail", method: "audit.verify", capability: "AUDIT_VERIFY", verb: "Verify every chain", primary: true,
            plain: "Recomputes every event chain of the study, its anchors and their signatures, and writes a signed verification report. Anyone who can see the study can run it; it changes nothing.",
            confirm: "Verify the audit trail of this study?", working: "Recomputing every chain…", done: "The audit trail was verified.",
            lines: ["The host reads every chain from the first event, checks each link, anchor and signature, and writes a signed report. No event is added or changed."],
            params: () => ({ project_id: ctx.pid }),
            show: (r) => {
                const d = r.report || {};
                const bad = (d.chains || []).filter((c) => c.status !== "OK").length + (d.anchors || []).filter((a) => a.status !== "OK").length;
                return [h("p", { class: bad ? "why" : null, text: bad ? bad + " chain(s) or anchor(s) failed: see their status below." : "Every chain and anchor verifies." }),
                    table([{ label: "Chain", cell: (c) => c.chain }, { label: "Events", num: true, cell: (c) => c.events }, { label: "Status", cell: (c) => c.status }], d.chains || []),
                    kv([["Anchors", (d.anchors || []).length], ["Global root", d.global_root ? hash(d.global_root) : "—", "tech"], ["Report", hash(r.report_hash), "tech"]])];
            },
        });

        const addrInput = field("act-goto-addr", "Cell address: dataset, column letters and row (for example DM!C12)", { placeholder: "DM!C12" });
        const keyInput = field("act-goto-key", "or a legacy key", { placeholder: "" });
        const gotoCard = card({
            title: "Find a cell in the extract", method: "goto", capability: "BOARD", verb: "Find it", read: true,
            plain: "Gives where a cell address, or the legacy key of a row, lives in the extract this run is pinned to: the object, the row, the column and the block. It reads only.",
            inputs: [addrInput, keyInput],
            params: () => {
                const addr = addrInput.querySelector("input").value.trim();
                const key = keyInput.querySelector("input").value.trim();
                if (!addr && !key) return { error: ["Nothing to find", "Give a cell address or a legacy key."] };
                return addr ? Object.assign({ addr }, run) : Object.assign({ key }, run);
            },
            show: (r) => kv([["Object", r.object], ["Address", r.address], ["Row", r.row], ["Column", r.column], ["Block", r.block, "tech"], ["Qualified address", r.qualified_address, "tech"]]),
        });

        const migrationInput = field("act-migration-id", "Migration id", { placeholder: "MIG-2026-01" });
        const migration = card({
            title: "Set the migration of the destination", method: "migration.set", capability: "RUN", verb: "Set the migration",
            plain: "Names the migration that the loads of this run count against in the destination. A resident vault that receives several studies keeps one migration per step, so its non-regression check knows which loads belong to which step.",
            inputs: [migrationInput],
            confirm: "Set the migration of the destination?", working: "Setting the migration…", done: "The migration is set.",
            lines: ["The destination records this migration id; the following loads of the run are counted against it."],
            params: () => {
                const id = migrationInput.querySelector("input").value.trim();
                return id ? Object.assign({ migration_id: id }, run) : { error: ["No migration id", "Give the id of the migration."] };
            },
            show: (r) => kv(Object.entries(r || {}).map(([k, v]) => [L.pretty(k), typeof v === "object" ? JSON.stringify(v) : v])),
        });

        const snapshot = card({
            title: "Snapshot the destination", method: "target.snapshot", capability: "RUN", verb: "Take the snapshot",
            plain: "Records the state of the destination before this run touches it: its casebook version, how many casebooks it holds and a fingerprint of each. After the load, the same snapshot proves that what was already there did not change.",
            confirm: "Take a snapshot of the destination?", working: "Reading the destination…", done: "The snapshot is taken.",
            lines: ["The host reads the destination and writes the snapshot under this run. The destination is not changed."],
            params: () => run,
            show: (r) => kv([["Casebook version", r.casebook_version], ["Casebooks", r.casebooks], ["Root", r.root ? hash(r.root) : "—", "tech"]]),
        });

        const contract = card({
            title: "Freeze the destination contract", method: "contract.snapshot", capability: "EXTRACT", verb: "Freeze the contract",
            plain: "Reads the destination's contract — its API version, its casebook version and the contract document itself — and freezes it for this run, signed. The plan is checked against this contract, and a later change of the destination is seen as a difference, not followed silently.",
            confirm: "Freeze the destination contract for this run?", working: "Reading the destination contract…", done: "The contract is frozen.",
            lines: ["The host reads the contract of each destination identity, writes it signed, records it as the GATE 0 contract check and accepts it in the study. The run must be ACTIVE."],
            params: () => run,
            show: (r) => table([{ label: "Identity", cell: (c) => c.identity }, { label: "API version", cell: (c) => c.api_version },
                { label: "Casebook version", cell: (c) => c.casebook_version }, { label: "Contract", class: "tech", cell: (c) => hash(c.contract_hash) }], r.contracts || []),
        });

        const childSelect = h("select", { id: "act-supersede-child" },
            h("option", { value: "", text: others.length ? "Choose the corrective run" : "No other run of this study" }),
            others.map((r) => h("option", { value: r.run_id, text: r.run_id + (r.state ? " · " + L.plain(r.state) : "") })));
        const supersede = card({
            title: "Supersede this run with a corrective run", method: "run.supersede", capability: "RUN", verb: "Supersede this run",
            plain: "Marks this run as covered by a corrective child run that repairs every discrepancy it left. The host refuses unless this run wrote to the destination and the child covers each discrepancy. The run and its evidence stay in the history.",
            inputs: [h("div", { class: "field" }, h("label", { for: "act-supersede-child", text: "Corrective run" }), childSelect)],
            confirm: "Supersede this run?", working: "Checking the corrective run…", done: "The run is superseded.",
            lines: ["This run moves to SUPERSEDED and names its child. It cannot be undone; the evidence of both runs is kept."],
            params: () => childSelect.value ? Object.assign({ child_run: childSelect.value }, run) : { error: ["No corrective run", "Choose the run that covers this one."] },
            show: (r) => kv([["Stage", L.plain(r.stage)], ["Superseded by", r.superseded_by]]),
        });

        const rotate = card({
            title: "Rotate the application log", method: "log.rotate", capability: "CONFIG_CHANGE", verb: "Rotate the log now",
            plain: "Closes the current application log of this installation and starts a new one. The audit trail of the studies is not a log and is never rotated.",
            confirm: "Rotate the application log now?", working: "Rotating the log…", done: "The log is rotated.",
            lines: ["The host closes the current log file and opens a new one. No study is changed."],
            params: () => ({}),
            show: () => h("p", { text: "The application log was rotated." }),
        });

        return C.views.page("Run tools", "Acts of the engine host outside the twelve steps: checks, the destination of a resident vault, a corrective run and the installation's log." + (stage ? " This run is at " + L.plain(stage) + "." : ""),
            C.views.section("Checks", preflight, audit, gotoCard),
            C.views.section("Destination", contract, migration, snapshot),
            C.views.section("Corrective run", supersede),
            C.views.section("Installation", rotate));
    }

    C.views.tools = tools;
    C.acts = { tools, ROLES };
})(window.CRUCIBLE);
