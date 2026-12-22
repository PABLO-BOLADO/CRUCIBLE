// Recording a decision of a run. A decision changes what the run will load,
// so it is a person's act: the engine host checks the capability, records an
// event that names the decision, and keeps what was typed out of that event.
//
// The six kinds are the six decision methods of the host. A row decision has
// a form of its own, because it is the one a reviewer records most. The
// others are written as the document the engine reads, starting from an
// example with the engine's own field names; no field is invented here.
//
// A value typed in a row decision is sent to the engine host and is never
// shown again on these screens (the decisions screen lists identifiers only).

"use strict";

(function (C) {
    const { h, detail, state } = C.dom;

    const ROW_ACTIONS = [
        ["CORRECT", "Correct — migrate the row with the values signed here"],
        ["SKIP", "Skip — the row carries no information and is not sent"],
        ["SPONSOR_DECLINED", "Sponsor declined — an external signed decision excludes it"],
        ["QUARANTINE", "Quarantine — hold the row until someone answers"],
        ["RELEASE_QUARANTINE", "Release — a quarantined row goes on"],
    ];

    const KINDS = [
        {
            key: "row", title: "One row", method: "row.decide", capability: "INTERVENE", roles: "Supervisor",
            plain: "Correct, skip, quarantine or release one row of the legacy study. The row is named by its dataset and its row number in the legacy file.",
        },
        {
            key: "dno", title: "A visit that did not occur", method: "plan.declare", capability: "DECIDE", roles: "Supervisor", param: "did_not_occur", list: true,
            plain: "A scheduled visit with no data is recorded as 'did not occur', with its reason, so that the target shows it as such instead of leaving it open.",
            example: { site: "001", subject: "XP301-001-8001", event: "WK24", dno_reason: "MISSED", basis: "scheduled event with no SV row" },
        },
        {
            key: "column", title: "A column that is not carried", method: "column.decide", capability: "DECIDE", roles: "Supervisor", param: "decision",
            plain: "A legacy column with no place in the target design: what is decided for it, and what happens to its content.",
            example: { dataset: "CM", column: "CMDOSTXT", reason_code: "NO_TARGET_ITEM", triage: "EMPTY", source_outcome: "NO_INFORMATION", action: "INTENTIONAL_DROP" },
        },
        {
            key: "policy", title: "A policy for a column or a site", method: "policy.decide", capability: "DECIDE", roles: "Supervisor", param: "policy",
            plain: "A rule set once for a whole column or site, for example how the dates of one site are read. A policy with the same id replaces the earlier one.",
            example: { id: "POL-DATE-002", kind: "date_policy", scope: { dataset: "LBLOC", column: "LBDAT", site: "002" }, rule: "date-dmy" },
        },
        {
            key: "amendment", title: "A pattern accepted as a group", method: "amendment.apply", capability: "DECIDE", roles: "Supervisor", param: "amendment",
            plain: "A group of cells the engine flagged with the same pattern, accepted or corrected together.",
            example: { id: "AMD-01", action: "ACCEPT", pattern: "PAT-BP20", cells: [{ dataset: "VS", xpt_row: 4, column: "SYSBP" }], profile_before: "T4", profile_after: "T2" },
        },
        {
            key: "sponsor", title: "A decision of the sponsor", method: "sponsor.signoff", capability: "ATTACH_SIGNOFF", roles: "Supervisor or Release", param: "decision",
            plain: "An external, signed decision of the sponsor's data owner, for example not to carry a column. It is recorded by its reference.",
            example: { id: "SPN-01", decision: "SPONSOR_DECLINED", subject_of_decision: "DM.ETHOTH", design_change: null, rows_outcome: "ARCHIVED_ONLY" },
        },
    ];

    function blocked(kind) {
        if (C.app.source.kind === "recorded") return "This is a recorded run: it can be read, not changed.";
        const sess = C.app.session || {};
        if (!new Set(sess.capabilities || []).has(kind.capability)) {
            return "This decision needs the role " + kind.roles + " (permission: " + C.labels.plain(kind.capability) + "). You hold: " + ((sess.roles || []).join(", ") || "no role") + ".";
        }
        return null;
    }

    const field = (id, label, input, help) => h("div", { class: "field" }, h("label", { for: id, text: label }), input,
        help ? h("small", { class: "muted", text: help }) : null);

    // "COLUMN=value" lines into the map the engine reads.
    function parseValues(text) {
        const out = {};
        for (const line of text.split(/\r?\n/)) {
            if (!line.trim()) continue;
            const at = line.indexOf("=");
            if (at < 1) return { error: "Each line is COLUMN=value. This line has no '=': " + line.trim().slice(0, 40) };
            out[line.slice(0, at).trim()] = line.slice(at + 1);
        }
        return { values: out };
    }

    function rowForm(ctx, kind, done) {
        const dataset = h("input", { type: "text", id: "d-dataset", required: true, autocomplete: "off", spellcheck: "false", placeholder: "DM" });
        const row = h("input", { type: "number", id: "d-row", required: true, min: "1", step: "1", placeholder: "1" });
        const action = h("select", { id: "d-action" }, ROW_ACTIONS.map(([v, label]) => h("option", { value: v, text: label })));
        const reason = h("input", { type: "text", id: "d-reason", autocomplete: "off", spellcheck: "false", placeholder: "REQUIRED_MISSING" });
        const record = h("input", { type: "text", id: "d-record", autocomplete: "off", spellcheck: "false" });
        const signoff = h("input", { type: "text", id: "d-signoff", autocomplete: "off", spellcheck: "false", placeholder: "SPN-01" });
        const values = h("textarea", { id: "d-values", rows: "3", spellcheck: "false", autocomplete: "off", placeholder: "SEX=F" });
        const valuesField = field("d-values", "Corrected values, one per line as COLUMN=value", values,
            "Only for Correct. What you type is sent to the engine host and is not shown again on these screens.");
        const signoffField = field("d-signoff", "Reference of the sponsor's decision", signoff, "Only for Sponsor declined.");
        const sync = () => { valuesField.hidden = action.value !== "CORRECT"; signoffField.hidden = action.value !== "SPONSOR_DECLINED"; };
        action.addEventListener("change", sync);
        sync();
        const problem = h("div", { "aria-live": "polite" });
        const why = blocked(kind);
        const submit = async (e) => {
            e.preventDefault();
            const n = Number(row.value);
            if (!dataset.value.trim() || !Number.isInteger(n) || n < 1) {
                problem.replaceChildren(state("error", "The row is not named", "Give the dataset (for example DM) and the row number in the legacy file, counted from 1."));
                return;
            }
            const decision = { dataset: dataset.value.trim(), xpt_row: n, action: action.value };
            if (action.value === "CORRECT") {
                const parsed = parseValues(values.value);
                if (parsed.error || !Object.keys(parsed.values).length) {
                    problem.replaceChildren(state("error", "The corrected values are not readable", parsed.error || "A correction names at least one column and its value."));
                    return;
                }
                decision.value = parsed.values;
                decision.cells = Object.keys(parsed.values).map((column) => ({ dataset: decision.dataset, xpt_row: n, column }));
            }
            if (reason.value.trim()) decision.reason_code = reason.value.trim();
            if (record.value.trim()) decision.record_id = record.value.trim();
            if (action.value === "SPONSOR_DECLINED" && signoff.value.trim()) decision.sponsor_signoff = signoff.value.trim();
            const columns = decision.value ? Object.keys(decision.value) : [];
            problem.replaceChildren();
            const answer = await C.actions.act({
                title: "Record this row decision?", working: "Recording the decision…", done: "The decision is recorded.",
                button: e.submitter || e.target.querySelector('button[type="submit"]'),
                lines: [decision.action + " on row " + n + " of " + decision.dataset + (columns.length ? ", columns " + columns.join(", ") : "") + ". A later decision on the same row replaces this one; both stay in the audit trail.",
                    h("p", { class: "tech muted", text: "Method row.decide · capability INTERVENE" })],
                method: kind.method, params: { project_id: ctx.pid, run_id: ctx.rid, decision },
            });
            if (answer === null) return;
            values.value = "";
            if (answer.ok) done();
            else problem.replaceChildren(C.errors.panel(answer, { dismiss: () => problem.replaceChildren() }));
        };
        return h("form", { class: "setup-form", onsubmit: submit, novalidate: true },
            field("d-dataset", "Dataset", dataset), field("d-row", "Row number in the legacy file", row, "Counted from 1, as the engine reports it (xpt_row)."),
            field("d-action", "What is decided", action), valuesField, signoffField,
            field("d-reason", "Reason code (optional)", reason, "The engine's reason code of the finding this answers, if any."),
            field("d-record", "Record id (optional)", record),
            why ? h("p", { class: "why", text: why }) : null,
            h("div", { class: "actions" }, h("button", { type: "submit", class: "primary", disabled: !!why, "data-act-button": "", text: "Record the decision" })),
            problem);
    }

    function documentForm(ctx, kind, done) {
        const id = "d-json-" + kind.key;
        const text = h("textarea", { id, rows: "9", spellcheck: "false", autocomplete: "off" });
        text.value = JSON.stringify(kind.example, null, 2);
        const problem = h("div", { "aria-live": "polite" });
        const why = blocked(kind);
        const submit = async (e) => {
            e.preventDefault();
            let parsed;
            try { parsed = JSON.parse(text.value); } catch (err) {
                problem.replaceChildren(state("error", "The decision is not JSON", err.message));
                return;
            }
            if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) {
                problem.replaceChildren(state("error", "The decision is one JSON object", "It starts with { and ends with }."));
                return;
            }
            const params = { project_id: ctx.pid, run_id: ctx.rid };
            params[kind.param] = kind.list ? [parsed] : parsed;
            problem.replaceChildren();
            const answer = await C.actions.act({
                title: "Record this decision?", working: "Recording the decision…", done: "The decision is recorded.",
                button: e.submitter || e.target.querySelector('button[type="submit"]'),
                lines: [kind.plain, h("pre", { class: "raw", text: JSON.stringify(parsed, null, 2) }),
                    h("p", { class: "tech muted", text: "Method " + kind.method + " · capability " + kind.capability })],
                method: kind.method, params,
            });
            if (answer === null) return;
            if (answer.ok) done();
            else problem.replaceChildren(C.errors.panel(answer, { dismiss: () => problem.replaceChildren() }));
        };
        return h("form", { class: "setup-form", onsubmit: submit, novalidate: true },
            field(id, "The decision, as the engine reads it", text,
                "The example uses the engine's field names with values from its test study. Replace every value; remove a field that does not apply."),
            why ? h("p", { class: "why", text: why }) : null,
            h("div", { class: "actions" }, h("button", { type: "submit", class: "primary", disabled: !!why, "data-act-button": "", text: "Record the decision" })),
            problem);
    }

    // From sign-off 2 on, the decisions are the ones sign-off 2 signed with
    // the set to load: the host refuses any new one and so does this screen.
    const CLOSED_STAGES = new Set(["SIGNED_OFF_2", "CUTOVER", "LOADED", "VERIFIED", "REPORTED", "CLOSED", "ABANDONED", "SUPERSEDED"]);

    // The panel the decisions screen shows for a run that can still change.
    function panel(ctx, info) {
        const runInfo = typeof info === "string" ? { state: info, stage: null } : (info || {});
        const runState = runInfo.state;
        const stage = runInfo.stage ? C.journey.norm(runInfo.stage) : null;
        const closed = (stage && CLOSED_STAGES.has(stage)) || (runState && runState !== "ACTIVE");
        if (closed) {
            const why = stage && stage === "SIGNED_OFF_2"
                ? "Sign-off 2 signed the decisions together with the set to load. A new decision recorded after sign-off 2 would change what was signed; the engine refuses it. A change now needs a new run."
                : (runState && runState !== "ACTIVE" && stage !== "ABANDONED" && stage !== "SUPERSEDED"
                    ? "This run is " + C.labels.plain(stage || runState).toLowerCase() + "; its decisions are signed and can be read, not changed. A change needs a new run."
                    : (stage === "ABANDONED" || stage === "SUPERSEDED"
                        ? "This run was " + C.labels.plain(stage).toLowerCase() + "; its decisions can be read, not changed."
                        : "The run is past sign-off 2: its decisions are signed and can be read, not changed. A change needs a new run."));
            return h("section", { class: "block", "aria-label": "Record a decision", dataset: { decisionsClosed: "1" } },
                h("h2", { text: "Record a decision" }),
                state("locked", "Decisions are closed for this run", why));
        }
        const done = () => window.dispatchEvent(new HashChangeEvent("hashchange"));
        return h("section", { class: "block", "aria-label": "Record a decision" },
            h("h2", { text: "Record a decision" }),
            h("p", { class: "muted", text: "Each decision is recorded under your Windows account, enters the hashes the sign-offs cover, and leaves an event in the audit trail that names the decision, never the value typed." }),
            KINDS.map((kind) => {
                const el = detail(kind.title, h("p", { text: kind.plain }),
                    h("p", { class: "tech muted", text: "Method " + kind.method + " · capability " + kind.capability }),
                    kind.key === "row" ? rowForm(ctx, kind, done) : documentForm(ctx, kind, done));
                el.className = "decide-kind";
                return el;
            }));
    }

    C.decide = { panel, KINDS };
})(window.CRUCIBLE);
