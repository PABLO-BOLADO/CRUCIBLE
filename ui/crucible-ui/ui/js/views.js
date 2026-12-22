// The screens. Each one reads answers of the engine host and shows them twice
// over: in plain words for a person who needs to know what to do next, and in
// full (ids, hashes, raw documents) for a person who needs to check it.
// Nothing shown in plain words is absent from the technical detail.

"use strict";

(function (C) {
    const { h, fmt, hash, value, badge, table, kv, detail, raw, state, failure, bar, actor } = C.dom;
    const L = C.labels;
    const J = C.journey;

    const link = (href, text, cls) => h("a", { href, class: cls || null, text });
    const runHref = (ctx, view, arg) => "#/p/" + ctx.pid + "/" + ctx.rid + (view ? "/" + view : "") + (arg !== undefined ? "/" + arg : "");
    // An engine code: plain words in Guided, the code in mono beside them in
    // Technical (the .tech elements are hidden in Guided by the stylesheet).
    const codeLabel = (code) => (code === null || code === undefined || code === "") ? "—"
        : [h("span", { text: L.plain(code) }), h("span", { class: "tech", text: " " }), h("code", { class: "tech", text: String(code) })];
    const badgeCode = (prefix, code, toneName) => h("span", { class: "badge", dataset: { tone: toneName || "neutral" } },
        prefix || "", h("span", { text: L.plain(code) }), h("span", { class: "tech", text: " " }), h("code", { class: "tech", text: String(code) }));
    // Engine prose that embeds a code: plain sentence in Guided, the codes in
    // mono after it in Technical.
    const proseText = (text) => [h("span", { text: L.prose(text) }),
        ...L.embeddedCodes(text).flatMap((c) => [h("span", { class: "tech", text: " " }), h("code", { class: "tech", text: c })])];
    const page = (title, lead, ...body) => h("div", { class: "page" },
        h("header", { class: "page-head" }, h("h1", { text: title }), lead ? h("p", { class: "lead", text: lead }) : null), body);
    const section = (title, ...body) => h("section", { class: "block" }, title ? h("h2", { text: title }) : null, body);
    const tone = (stage) => ({ CLOSED: "ok", SUPERSEDED: "neutral", ABANDONED: "neutral", ACTIVE: "info" }[stage] || "info");

    // The engine writes "after the re-baseline" for every re-plan. The run
    // alone does not say whether a design change or a re-baseline caused it;
    // when the audit trail has a design change applied, say so, and otherwise
    // use the neutral sentence until the data says more.
    const REBASELINE_NOTE = /after the re-baseline/i;

    function hasReplan(s) {
        return ((s && s.history) || []).some((e) => e && (e.act === "GATE 2 (re-plan)" || REBASELINE_NOTE.test(e.note || "")));
    }

    async function planContext(ctx) {
        const answer = await C.api.get("audit.events", { project_id: ctx.pid });
        if (!answer.ok) return {};
        const kinds = (answer.result.events || []).map((e) => String(e.kind || "").toUpperCase());
        if (kinds.includes("DESIGN_CHANGE_APPLIED")) return { designChange: true };
        if (kinds.some((kind) => kind.includes("REBASELIN"))) return { rebaseline: true };
        return {};
    }

    function recordedNote(entry, context) {
        if (!entry) return "";
        const note = String(entry.note || "");
        if (entry.act === "GATE 2 (re-plan)" || REBASELINE_NOTE.test(note)) {
            if (context && context.designChange) return "the plan is proposed again after the design change";
            if (context && context.rebaseline) return "the plan is proposed again after the re-baseline";
            return "the plan must be proposed again";
        }
        return note;
    }

    function runFailure(ctx) {
        return C.actions && C.actions.getFailure ? C.actions.getFailure(ctx) : null;
    }

    function failurePanel(ctx, record) {
        if (!record) return null;
        const panel = C.errors.panel(record.answer, {
            dismiss: () => C.actions.clearFailure(ctx),
            title: record.panelTitle, action: record.panelAction,
        });
        return h("div", { class: "run-failure", dataset: { runFailure: "1" } }, panel);
    }

    const evidence = (ctx, name, project) => C.api.get("evidence.get",
        project ? { name, project_id: ctx.pid } : { name, project_id: ctx.pid, run_id: ctx.rid });

    const refreshView = () => window.dispatchEvent(new HashChangeEvent("hashchange"));

    // ---- Design changes: approved over the hashed document, then applied --
    //
    // A Supervisor approves the change document (design_change.approve): the
    // host records DESIGN_CHANGE_APPROVED over the BLAKE3 of the file, and
    // design_change.apply accepts only that exact document. A plan is signed
    // over the design, so the change comes before sign-off 1.
    function designChangesCard(ctx, st, events) {
        if (!st) return null;
        const stage = J.norm(st.stage || "");
        if (stage !== "CREATED" && stage !== "PLANNED") return null;
        const live = C.app.source.kind === "live";
        const sess = C.app.session || {};
        const caps = new Set(sess.capabilities || []);
        const canApprove = live && caps.has("APPROVE_DESIGN_CHANGE");
        const canPlan = live && caps.has("RUN");
        const all = events || [];
        const idInput = h("input", { type: "text", id: "dc-change-id", autocomplete: "off", spellcheck: "false", placeholder: "DC-A-01" });
        const status = h("div", { class: "dc-status", "aria-live": "polite" });
        const problem = h("div", { "aria-live": "polite" });
        const latest = (kind, id) => [...all].reverse().find((e) => e && e.kind === kind && e.data && e.data.change_id === id) || null;
        const approveButton = h("button", { type: "button", class: "primary", "data-act-button": "", "data-dc-approve": "", text: "Approve the design change" });
        const applyButton = h("button", { type: "button", "data-act-button": "", "data-dc-apply": "", text: "Apply the design change" });
        const replanButton = h("button", { type: "button", "data-act-button": "", "data-dc-replan": "", text: "Propose the mapping again" });
        const currentId = () => idInput.value.trim();
        const sync = () => {
            const id = currentId();
            const approved = id ? latest("DESIGN_CHANGE_APPROVED", id) : null;
            const applied = id ? latest("DESIGN_CHANGE_APPLIED", id) : null;
            const rows = [];
            if (!id) {
                rows.push(h("p", { class: "muted", text: "Enter the identifier of the design change (for example DC-A-01) to review its approval and apply it." }));
            } else if (applied) {
                rows.push(h("p", { text: "Design change " + id + " is applied: casebook version " + (applied.data.casebook_version || "—") + ", verification " + (applied.data.verification || "—") + "." }),
                    h("p", { class: "muted", text: "Propose the mapping again so the plan covers the new design before sign-off 1." }));
            } else if (approved) {
                rows.push(h("p", { text: "Design change " + id + " is approved by a Supervisor over its document fingerprint." }),
                    h("p", { class: "muted", text: "Apply it to the study design of the target. The destination is the simulated vault (vaultsim)." }));
            } else {
                rows.push(h("p", { class: "muted", text: "Design change " + id + " has no approval yet. A Supervisor approves the document first; only then can it be applied." }));
            }
            rows.push(kv([
                ["Change", id || null],
                approved ? ["Approval event", approved.event_id] : null,
                approved && approved.data.document_hash ? ["Approved document fingerprint", approved.data.document_hash] : null,
                applied ? ["Applied as casebook version", applied.data.casebook_version] : null,
                applied ? ["Verification", applied.data.verification] : null,
                applied && Array.isArray(applied.data.added) ? ["Items added", applied.data.added.join(", ")] : null,
            ].filter(Boolean)));
            status.replaceChildren(...rows);
            approveButton.disabled = !canApprove || !id || !!applied;
            applyButton.disabled = !canApprove || !id || !approved || !!applied;
            replanButton.disabled = !canPlan || !applied;
        };
        const act = async (button, spec) => {
            const id = currentId();
            if (!id) return;
            problem.replaceChildren();
            const answer = await C.actions.act(Object.assign({
                button, method: spec.method,
                params: { project_id: ctx.pid, run_id: ctx.rid, change_id: id },
            }, spec));
            if (answer === null) return;
            if (answer.ok) refreshView();
            else problem.replaceChildren(C.errors.panel(answer, { dismiss: () => problem.replaceChildren() }));
        };
        approveButton.addEventListener("click", () => act(approveButton, {
            title: "Approve this design change?",
            working: "Approving the design change…",
            done: "The design change is approved.",
            lines: [
                "You approve design change " + currentId() + " as a Supervisor. The engine host reads the change document and records its BLAKE3 fingerprint in DESIGN_CHANGE_APPROVED. A later Apply accepts only the exact document whose fingerprint matches.",
                h("p", { class: "tech muted", text: "Method design_change.approve · capability APPROVE_DESIGN_CHANGE" }),
            ],
            method: "design_change.approve",
        }));
        applyButton.addEventListener("click", () => act(applyButton, {
            title: "Apply this design change?",
            working: "Applying the design change…",
            done: "The design change is applied.",
            lines: [
                "The engine host checks the approval against the change document, applies the new design and verifies that the target holds exactly the approved additions. The destination is the simulated vault (vaultsim). The plan must then be proposed again, because the design changed.",
                h("p", { class: "tech muted", text: "Method design_change.apply · capability APPROVE_DESIGN_CHANGE" }),
            ],
            method: "design_change.apply",
        }));
        replanButton.addEventListener("click", () => act(replanButton, {
            title: "Propose the mapping again?",
            working: "Proposing the mapping again…",
            done: "The mapping plan is proposed again.",
            lines: [
                "The plan is proposed again against the new design. The earlier acknowledgements of required evidence no longer cover the new plan and must be given again before sign-off 1.",
                h("p", { class: "tech muted", text: "Method gate.plan · capability RUN" }),
            ],
            method: "gate.plan",
        }));
        idInput.addEventListener("input", sync);
        const why = !live ? "This is a recorded run: it can be read, not changed."
            : (!caps.has("APPROVE_DESIGN_CHANGE")
                ? "Approving or applying a design change needs the role Supervisor (permission: " + L.plain("APPROVE_DESIGN_CHANGE") + "). You hold: " + ((sess.roles || []).join(", ") || "no role") + "."
                : null);
        sync();
        if (!idInput.value) {
            const fromEvents = [...all].reverse().map((e) => e && e.data && e.data.change_id).filter(Boolean)[0];
            if (fromEvents) { idInput.value = fromEvents; sync(); }
        }
        return section("Design changes",
            h("p", { class: "muted", text: "A design change adds a new item, a new form or a code to the target study design. A Supervisor approves the change document first and only then can it be applied. The approval is over the BLAKE3 fingerprint of the file itself, not over a value the file declares." }),
            h("div", { class: "field" }, h("label", { for: "dc-change-id", text: "Design change identifier" }), idInput),
            why ? h("p", { class: "why", text: why }) : null,
            h("div", { class: "actions" }, approveButton, applyButton, replanButton),
            status, problem);
    }

    // ---- Required evidence for sign-off 1 --------------------------------
    //
    // gate.signoff1 requires EVIDENCE_ACKNOWLEDGED per date column and per
    // required item, tied to the current plan hash (evidence.required /
    // evidence.ack). The card lists them and acknowledges them one by one.
    const EVIDENCE_KIND_PLAIN = {
        date_column: "A column whose values are read as dates. Check how its dates are parsed.",
        required_item: "A mapping into an item the target requires. Check that the value is there.",
    };

    function itemParts(item) {
        const text = String(item);
        const at = text.lastIndexOf("#");
        return at > 0 ? [text.slice(0, at), text.slice(at + 1)] : [text, ""];
    }

    async function evidenceReview(ctx, st, events) {
        if (!st) return null;
        const stage = J.norm(st.stage || "");
        if (stage !== "PLANNED") return null;
        // A recorded run is read-only and does not capture the required list.
        if (C.app.source.kind !== "live") return null;
        const title = "Required evidence before sign-off 1";
        const lead = "Before the Supervisor signs the mapping plan, the evidence of two kinds of mapping must be reviewed and acknowledged one by one: a date column (how its dates are read) and a required item (an item the target requires). Each acknowledgement is recorded under your Windows account and covers this exact plan; if the plan changes, the evidence must be acknowledged again.";
        const sess = C.app.session || {};
        const caps = new Set(sess.capabilities || []);
        if (!caps.has("APPROVE_GATE2")) {
            return h("section", { class: "block", dataset: { evidenceReview: "1" }, "aria-label": title },
                h("h2", { text: title }),
                h("p", { class: "muted", text: lead }),
                h("p", { class: "why", text: "Required evidence is reviewed and acknowledged by a Supervisor (permission: " + L.plain("APPROVE_GATE2") + "). You hold: " + ((sess.roles || []).join(", ") || "no role") + "." }));
        }
        const required = await C.api.get("evidence.required", { project_id: ctx.pid, run_id: ctx.rid });
        if (!required.ok) {
            return section(title, h("p", { class: "muted", text: lead }), failure(required, "Required evidence"));
        }
        const items = (required.result && required.result.items) || [];
        const planHash = ((st.artifacts && st.artifacts.PLANNED || {}).digests || {}).plan_hash || "";
        const allEvents = events || [];
        const acknowledgedBy = (entry) => [...allEvents].reverse().find((e) => e && e.kind === "EVIDENCE_ACKNOWLEDGED"
            && e.data && e.data.run_id === ctx.rid && Number(e.data.signoff) === 1
            && e.data.plan_hash === planHash && e.data.item === entry.item
            && e.data.evidence_hash === entry.evidence_hash) || null;
        const problem = h("div", { "aria-live": "polite" });
        const ackButton = (entry) => {
            const acked = acknowledgedBy(entry);
            const button = h("button", { type: "button", dataset: { evidenceAck: entry.item }, text: acked ? "Acknowledged" : "Acknowledge this evidence" });
            if (acked) { button.disabled = true; return button; }
            button.addEventListener("click", async () => {
                problem.replaceChildren();
                const [pair, mapping] = itemParts(entry.item);
                const answer = await C.actions.act({
                    title: "Acknowledge this evidence?",
                    working: "Acknowledging the evidence…",
                    done: "The evidence is acknowledged.",
                    button,
                    lines: [
                        "You acknowledge the " + L.plain(entry.kind).toLowerCase() + " of " + pair + (mapping ? " (" + mapping + ")" : "") + ". The engine host records EVIDENCE_ACKNOWLEDGED over the plan's fingerprint of this mapping's evidence, tied to plan " + planHash + ". The plan cannot be signed while any required item lacks its acknowledgement.",
                        h("p", { class: "tech muted", text: "Method evidence.ack · capability APPROVE_GATE2 · item " + entry.item }),
                    ],
                    method: "evidence.ack",
                    params: { project_id: ctx.pid, run_id: ctx.rid, item: entry.item, evidence_hash: entry.evidence_hash },
                });
                if (answer === null) return;
                if (answer.ok) refreshView();
                else problem.replaceChildren(C.errors.panel(answer, { dismiss: () => problem.replaceChildren() }));
            });
            return button;
        };
        const count = items.filter((entry) => acknowledgedBy(entry)).length;
        const done = items.length > 0 && count === items.length;
        return h("section", { class: "block", dataset: { evidenceReview: "1" }, "aria-label": title },
            h("h2", { text: title }),
            h("p", { class: "muted", text: lead }),
            items.length
                ? h("p", { class: "evidence-count", role: "status" }, badge(count + " of " + items.length + " acknowledged", done ? "ok" : "warn"))
                : state("empty", "No required evidence to acknowledge", "This plan has no date columns and no required items for sign-off 1 to acknowledge."),
            items.length ? table([
                { label: "What to review", cell: (entry) => [h("strong", { text: L.plain(entry.kind) }), h("span", { class: "tech", text: " " }), h("code", { class: "tech", text: entry.kind }),
                    h("br"), h("span", { class: "muted", text: EVIDENCE_KIND_PLAIN[entry.kind] || "" })] },
                { label: "Mapping", cell: (entry) => { const [pair, mapping] = itemParts(entry.item); return [h("span", { text: L.pair(pair) }), mapping ? h("span", { class: "muted", text: " · " + mapping }) : null]; } },
                { label: "Status", cell: (entry) => { const acked = acknowledgedBy(entry); return acked
                    ? [badge("Acknowledged", "ok"), h("span", { class: "tech muted", text: " " + acked.event_id })]
                    : badge("Not acknowledged", "warn"); } },
                { label: "Action", cell: (entry) => ackButton(entry) },
            ], items) : null,
            detail("Technical detail: required evidence and the plan hash",
                kv([["Plan hash", planHash], ["Method", "evidence.required / evidence.ack"], ["Capability", "APPROVE_GATE2"], ["Items", items.length]]),
                items.length ? table([
                    { label: "Item", cell: (entry) => h("code", { text: entry.item }) },
                    { label: "Kind", cell: (entry) => h("code", { text: entry.kind }) },
                    { label: "Evidence hash", cell: (entry) => hash(entry.evidence_hash) },
                    { label: "Acknowledgement", cell: (entry) => { const acked = acknowledgedBy(entry); return acked ? [actor(acked.actor), h("span", { class: "tech muted", text: " " + acked.event_id })] : h("span", { class: "muted", text: "—" }); } },
                ], items) : null,
                raw("Raw answer: evidence.required", required.result)),
            problem);
    }

    function tiles(items) {
        return h("div", { class: "tiles" }, items.filter(Boolean).map((t) =>
            h("div", { class: "tile", dataset: { tone: t.tone || "neutral" } },
                h("div", { class: "tile-value" + (t.text !== undefined ? " words" : ""), text: t.text !== undefined ? t.text : fmt(t.value) }),
                h("div", { class: "tile-label", text: t.label }),
                t.note ? h("div", { class: "tile-note", text: t.note }) : null)));
    }

    function countsTable(counts, only) {
        const keys = only ? only.filter((k) => counts[k] !== undefined) : Object.keys(counts);
        if (!keys.length) return null;
        return table([
            {
                label: "Figure", cell: (k) => [
                    h("span", { text: L.count(k.split(":")[0]) + (k.includes(":") ? " — " + L.pair(k.split(":").slice(1).join(":")) : "") }),
                    h("code", { class: "tech key", text: k })],
            },
            {
                label: "Value", num: true, cell: (k) => {
                    const zero = L.MUST_BE_ZERO.has(k.split(":")[0]);
                    const clean = Number(counts[k]) === 0;
                    return h("span", { class: zero ? (clean ? "good" : "bad") : null, text: fmt(counts[k]) + (zero && clean ? " ✓" : "") });
                },
            },
        ], keys);
    }

    const digestsTable = (digests) => Object.keys(digests).length ? table([
        { label: "Name", cell: (k) => h("code", { text: k }) },
        { label: "Digest or reference", cell: (k) => value(digests[k]) },
    ], Object.keys(digests)) : null;

    // ---- Portfolio ------------------------------------------------------

    const when = (ms) => new Date(ms).toISOString().replace("T", " ").replace(/\.\d+Z$/, " UTC");
    const STAGE_ORDER = J.STEPS.map((step) => step.stage);
    // The board column of a run that ended before closing (abandoned or
    // superseded by a corrective child).
    const ENDED_STAGE = "ENDED";
    const BOARD_STAGES = STAGE_ORDER.concat([ENDED_STAGE]);
    const isTerminalRun = (run) => !!run && (run.state === "SUPERSEDED" || run.state === "ABANDONED");
    const currentRunOf = (runs) => {
        const all = runs || [];
        return all.filter((run) => !isTerminalRun(run)).slice(-1)[0] || all.slice(-1)[0] || null;
    };

    // A blocker is a figure that must be zero and is not, a failed
    // precondition, or a stopped or aborted extract: only what the host
    // already records in run.state and audit.events.
    function blockersOf(st, events) {
        const out = [];
        const seen = new Set();
        if (st && st.artifacts) {
            for (const stage of Object.keys(st.artifacts)) {
                const counts = (st.artifacts[stage] || {}).counts || {};
                for (const key of Object.keys(counts)) {
                    if (!L.MUST_BE_ZERO.has(key) || seen.has(key)) continue;
                    const n = Number(counts[key]);
                    if (n) { seen.add(key); out.push({ label: L.count(key), value: n }); }
                }
            }
        }
        for (const e of events || []) {
            if (!e) continue;
            if (e.kind === "STOP" || e.kind === "EXTRACT_ABORTED") {
                out.push({ label: L.plain(e.kind), value: null, detail: e.reason_code ? L.plain(e.reason_code) : null });
            }
            if (e.kind === "PRECONDITION_CHECKED" && e.data && e.data.result && e.data.result !== "PASS") {
                out.push({ label: "Preconditions checked: " + L.plain(e.data.result), value: null });
            }
        }
        return out;
    }

    // The rows the last GATE 3 held for a person come from decisions.list: one
    // pattern per pair, source column, target, reason code and hold. Before
    // GATE 3 the answer says so (source none_before_gate3) and the plan's
    // warnings are the figure the engine records for mappings that wait for a
    // person while the plan is not signed yet.
    function pendingDecisionsOf(st, listAnswer) {
        const r = listAnswer && listAnswer.ok ? listAnswer.result : null;
        if (r && r.source !== "none_before_gate3") {
            const patterns = Array.isArray(r.patterns) ? r.patterns : [];
            const out = patterns.slice(0, 3).map((p) => ({
                label: [L.pair(p.pair || ""), p.column || "—", "→ " + (p.target || "—"),
                    L.plain(p.reason_code), "(" + fmt(p.rows) + (Number(p.rows) === 1 ? " row)" : " rows)")].join(" · "),
                value: p.rows,
            }));
            if (patterns.length > 3) {
                out.push({ label: "+ " + fmt(patterns.length - 3) + " more pattern(s)", value: null });
            }
            return out;
        }
        if (!r || !st) return [];
        const stage = J.norm(st.stage || "");
        const warnings = Number((((st.artifacts || {}).PLANNED || {}).counts || {}).warnings || 0);
        if (warnings && stage === "PLANNED") {
            return [{ label: L.count("warnings") + ": " + fmt(warnings), value: warnings }];
        }
        return [];
    }

    async function studyCard(p) {
        const pid = p.project_id;
        const [runsAnswer, eventsAnswer] = await Promise.all([
            C.api.get("run.list", { project_id: pid }),
            C.api.get("audit.events", { project_id: pid }),
        ]);
        const runs = runsAnswer.ok ? runsAnswer.result.runs || [] : [];
        const events = eventsAnswer.ok ? eventsAnswer.result.events || [] : [];
        const run = currentRunOf(runs);
        let st = null;
        let listAnswer = null;
        if (run) {
            const [stAnswer, list] = await Promise.all([
                C.api.get("run.state", { project_id: pid, run_id: run.run_id }),
                C.api.get("decisions.list", { project_id: pid, run_id: run.run_id }),
            ]);
            st = stAnswer.ok ? stAnswer.result : null;
            listAnswer = list;
        }
        const rawStage = st ? J.norm(st.stage || "") : "CREATED";
        const ended = rawStage === "ABANDONED" || rawStage === "SUPERSEDED" ? rawStage : null;
        // An abandoned or superseded run is not a closed delivery: it gets its
        // own board column instead of falling into CLOSED.
        const stage = ended ? ENDED_STAGE : (STAGE_ORDER.includes(rawStage) ? rawStage : "CLOSED");
        return {
            project: p, runs, events, run, st, rawStage, ended, stage,
            lastEvent: events.slice(-1)[0] || null,
            blockers: blockersOf(st, events),
            pending: pendingDecisionsOf(st, listAnswer),
            pos: st ? J.position(st) : null,
        };
    }

    function kanbanCard(card) {
        const p = card.project;
        const run = card.run;
        const href = "#/p/" + encodeURIComponent(p.project_id) + (run ? "/" + encodeURIComponent(run.run_id) : "");
        const sub = [p.source_profile && p.source_profile.name, "→", p.target_application].filter(Boolean).join(" ");
        let last;
        if (card.lastEvent) {
            last = h("span", {}, codeLabel(card.lastEvent.kind), " · ", actor(card.lastEvent.actor), " · ",
                h("span", { class: "study-when", text: card.lastEvent.ts_unix_ms ? when(card.lastEvent.ts_unix_ms) : "—" }));
        } else if (card.st && (card.st.history || []).length) {
            const entry = card.st.history.slice(-1)[0];
            last = h("span", {}, codeLabel(entry.act), " · ", actor(entry.actor));
        } else {
            last = h("span", { class: "muted", text: run ? "No act recorded by the host yet" : "No run yet" });
        }
        const blockers = card.blockers.length
            ? h("ul", { class: "kanban-list" }, card.blockers.map((b) => h("li", {},
                b.label + (b.value !== null && b.value !== undefined ? ": " + fmt(b.value) : ""),
                b.detail ? h("span", { class: "tech muted", text: " (" + b.detail + ")" }) : null)))
            : h("span", { class: "muted", text: run ? "None reported" : "—" });
        const pending = card.pending.length
            ? h("ul", { class: "kanban-list" }, card.pending.map((x) => h("li", { text: x.label })))
            : h("span", { class: "muted", text: run ? "None reported" : "—" });
        return h("article", { class: "kanban-card", dataset: { project: p.project_id, stage: card.stage } },
            h("header", { class: "kanban-card-head" },
                h("a", { class: "study-name", href, text: p.project_id }),
                run ? h("span", { class: "kanban-run", text: run.run_id }) : null),
            sub ? h("p", { class: "kanban-sub muted", text: sub }) : null,
            h("div", { class: "study-badges" },
                badgeCode("", p.state, tone(p.state)),
                run ? badgeCode("", run.state, tone(run.state)) : badge("No run yet", "neutral"),
                card.ended ? badgeCode("", card.ended, tone(card.ended)) : null),
            h("dl", { class: "kanban-facts" },
                h("div", {}, h("dt", { text: "Last act" }), h("dd", {}, last)),
                h("div", {}, h("dt", { text: "Blockers" }), h("dd", {}, blockers)),
                h("div", {}, h("dt", { text: "Pending decisions" }), h("dd", {}, pending))),
            card.pos ? h("p", { class: "kanban-progress muted", text: (card.pos.reached + 1) + " of " + card.pos.total + " steps reached" }) : null,
            h("a", { class: "study-open", href, text: run ? "Open the run →" : "Open the study →" }));
    }

    async function portfolioBoard(projects, toggle) {
        const cards = await Promise.all(projects.map(studyCard));
        const search = h("input", { type: "search", id: "portfolio-search", placeholder: "Search study, run, last act or blocker…", "aria-label": "Search studies" });
        const boardLabel = (stage) => stage === ENDED_STAGE ? "Ended (abandoned or superseded)" : L.plain(stage);
        const stageSel = h("select", { id: "portfolio-stage", "aria-label": "Filter by stage" },
            h("option", { value: "all", text: "All stages" }),
            BOARD_STAGES.map((stage) => h("option", { value: stage, text: boardLabel(stage) })));
        const runStates = [...new Set(cards.map((card) => card.run ? card.run.state : "NO_RUN"))];
        const stateSel = h("select", { id: "portfolio-state", "aria-label": "Filter by run state" },
            h("option", { value: "all", text: "All run states" }),
            runStates.map((state) => h("option", { value: state, text: state === "NO_RUN" ? "No run yet" : L.plain(state) })));
        const onlyBlocked = h("input", { type: "checkbox", id: "portfolio-blocked" });
        const onlyPending = h("input", { type: "checkbox", id: "portfolio-pending" });
        const count = h("p", { class: "muted portfolio-count", role: "status" });
        const slots = new Map();
        const board = h("div", { class: "kanban-board", role: "list", "aria-label": "Studies by stage of their run" });
        for (const stage of BOARD_STAGES) {
            const empty = h("p", { class: "kanban-empty", text: "No study in this stage" });
            const cardsSlot = h("div", { class: "kanban-cards" });
            const heading = h("header", { class: "kanban-col-head" },
                h("h2", {}, boardLabel(stage), h("span", { class: "tech" }, " "), h("code", { class: "tech", text: stage })),
                h("span", { class: "kanban-count", text: "0" }));
            const col = h("section", { class: "kanban-col", dataset: { stage } }, heading, cardsSlot, empty);
            slots.set(stage, { cardsSlot, empty, count: heading.querySelector(".kanban-count"), members: [] });
            board.append(col);
        }
        for (const card of cards) {
            card.el = kanbanCard(card);
            card.el.setAttribute("role", "listitem");
            card.search = [
                card.project.project_id, card.run ? card.run.run_id : "no run",
                card.project.state, card.project.target_application,
                card.project.source_profile && card.project.source_profile.name,
                card.project.mapping_template || "",
                card.run ? card.run.state : "", card.stage,
                card.lastEvent ? card.lastEvent.kind : "",
                ...card.blockers.map((b) => b.label + " " + (b.detail || "")),
                ...card.pending.map((x) => x.label),
            ].join(" ").toLowerCase();
            const slot = slots.get(card.stage);
            slot.cardsSlot.append(card.el);
            slot.members.push(card);
        }
        const draw = () => {
            const q = search.value.trim().toLowerCase();
            const stage = stageSel.value;
            const state = stateSel.value;
            const wantBlocked = onlyBlocked.checked;
            const wantPending = onlyPending.checked;
            let shown = 0;
            for (const stageName of BOARD_STAGES) {
                const slot = slots.get(stageName);
                let n = 0;
                for (const card of slot.members) {
                    const runState = card.run ? card.run.state : "NO_RUN";
                    const match = (!q || card.search.includes(q))
                        && (stage === "all" || card.stage === stage)
                        && (state === "all" || runState === state)
                        && (!wantBlocked || card.blockers.length > 0)
                        && (!wantPending || card.pending.length > 0);
                    card.el.hidden = !match;
                    if (match) n += 1;
                }
                slot.count.textContent = fmt(n);
                slot.empty.hidden = n > 0;
                slot.empty.textContent = n > 0 ? "" : (slot.members.length ? "No study matches these filters" : "No study in this stage");
                shown += n;
            }
            count.textContent = shown + " of " + cards.length + " studies shown";
        };
        search.addEventListener("input", draw);
        stageSel.addEventListener("change", draw);
        stateSel.addEventListener("change", draw);
        onlyBlocked.addEventListener("change", draw);
        onlyPending.addEventListener("change", draw);
        draw();
        const note = h("p", { class: "muted", text: "Pending decisions come from decisions.list: the rows the last GATE 3 held for a person, grouped by pattern. Before GATE 3 they come from the plan's warnings while a run waits at the mapping plan." });
        return page("Portfolio", "Every study being migrated, one card per study and run, placed by the stage of its run. The board is read-only: a card moves when the engine record moves.",
            h("div", { class: "toolbar kanban-filters" },
                search,
                h("label", { for: "portfolio-stage", text: "Stage" }), stageSel,
                h("label", { for: "portfolio-state", text: "State" }), stateSel,
                h("label", { class: "check-inline" }, onlyBlocked, " With blockers"),
                h("label", { class: "check-inline" }, onlyPending, " With pending decisions"),
                h("span", { class: "spacer" }), toggle),
            count, board, note,
            detail("Technical detail: how this board is built",
                kv([["Answers read", "project.list, run.list, run.state, audit.events, decisions.list"],
                    ["Columns", BOARD_STAGES.join(", ")],
                    ["Blockers", "counts that must be zero and are not, in the run state; a failed precondition; a stopped or aborted extract"],
                    ["Pending decisions", "decisions.list: the rows the last GATE 3 held for a person, grouped by pattern; before GATE 3, the plan's warnings while the run stays at PLANNED"],
                    ["Portfolio methods", "the host answers portfolio.status (docs/20 §7.2.1); this board reads project.list, run.list, run.state, audit.events and decisions.list, and the exception dashboard is not drawn yet"]])));
    }

    function portfolioList(projects, toggle) {
        const rows = projects.map(studyRow);
        const holder = h("div", { class: "study-list" },
            h("div", { class: "study-list-head", "aria-hidden": "true" },
                h("span", { text: "Study" }), h("span", { text: "Status" }),
                h("span", { text: "Last act" }), h("span", { text: "What now" })),
            h("ul", { class: "study-list-body" }, rows.map((r) => r.el)));
        // One study costs a few calls; they run in parallel and each line is
        // painted as its own answers arrive.
        for (const row of rows) {
            loadStudy(row).catch(() => {
                row.next.className = "study-next muted";
                row.next.replaceChildren(h("span", { text: "This study could not be loaded" }));
            });
        }
        return page("Portfolio", "Each study being migrated, one line each: its state, its last act and what to do next. Open one to see the full run.",
            h("div", { class: "toolbar" }, h("span", { class: "spacer" }), toggle),
            holder,
            h("div", { class: "actions" }, link("#/new", "Set up a new study", "button")));
    }

    function welcomePage() {
        return page("Welcome to CRUCIBLE", "Move a legacy study into the target with a signed mapping plan, two sign-offs and every value accounted for.",
            h("section", { class: "welcome" },
                h("p", { text: "The engine host reports no studies yet. Open the demo study to walk the twelve steps on the generated A_control example, or set up a new study from a configuration file." }),
                h("div", { class: "actions" },
                    link("#/p/prj_demo", "Open the demo study", "button primary"),
                    link("#/new", "New study", "button")),
                h("p", { class: "muted", text: "Open the demo study opens prj_demo, the demonstration project of the portable package. On first start the engine host writes roles.toml for your account and registers prj_demo from the portable configuration; if the project does not exist yet, the set-up screen opens so you can register it from the configuration file." }),
                h("p", { class: "tech muted", text: "project.list returned no projects. With [runtime].first_start_project = true the host registers the declared project on an empty data root; project.create on the set-up screen registers one by hand." })),
            detail("Technical detail: what this screen is waiting for",
                kv([["Answer read", "project.list"], ["Projects", "0"], ["Demo project", "prj_demo"], ["New study", "project.create on the set-up screen"]])));
    }

    function studyRow(p) {
        const idLink = link("#/p/" + encodeURIComponent(p.project_id), p.project_id, "study-name");
        const sub = h("span", { class: "study-sub muted",
            text: [p.source_profile && p.source_profile.name, "→", p.target_application].filter(Boolean).join(" ") });
        const status = h("div", { class: "study-status" });
        const last = h("div", { class: "study-last muted", text: "Loading…" });
        const next = h("div", { class: "study-next muted", text: "Loading…" });
        const el = h("li", { class: "study-row", dataset: { project: p.project_id } },
            h("div", { class: "study-who" },
                h("span", { class: "study-key", text: "Study" }),
                h("div", { class: "study-title" }, idLink, sub)),
            h("div", { class: "study-cell" },
                h("span", { class: "study-key", text: "Status" }), status),
            h("div", { class: "study-cell" },
                h("span", { class: "study-key", text: "Last act" }), last),
            h("div", { class: "study-cell" },
                h("span", { class: "study-key", text: "What now" }), next));
        return { project: p, el, idLink, status, last, next };
    }

    async function loadStudy(row) {
        const p = row.project;
        const pid = p.project_id;
        const [runs, events] = await Promise.all([
            C.api.get("run.list", { project_id: pid }),
            C.api.get("audit.events", { project_id: pid }),
        ]);
        const all = runs.ok ? runs.result.runs || [] : [];
        const current = all.filter((r) => r.state !== "SUPERSEDED" && r.state !== "ABANDONED").slice(-1)[0] || all.slice(-1)[0] || null;
        const href = "#/p/" + encodeURIComponent(pid) + (current ? "/" + encodeURIComponent(current.run_id) : "");
        row.idLink.setAttribute("href", href);

        const setStatus = (pos) => {
            row.status.replaceChildren(h("span", { class: "study-badges" },
                badgeCode("", p.state, tone(p.state)),
                current ? badgeCode("Run " + current.run_id + " · ", current.state, tone(current.state)) : null),
                pos ? h("span", { class: "study-progress muted", text: (pos.reached + 1) + " of " + pos.total + " steps" }) : null);
        };
        setStatus(null);

        // The last act is the last event of the audit trail: what, who, when.
        const list = events.ok ? events.result.events || [] : [];
        const lastEvent = list.slice(-1)[0];
        if (lastEvent) {
            row.last.className = "study-last";
            row.last.replaceChildren(
                h("span", { class: "study-last-what" }, codeLabel(lastEvent.kind)),
                " · ", actor(lastEvent.actor), " · ",
                h("span", { class: "study-when", text: lastEvent.ts_unix_ms ? when(lastEvent.ts_unix_ms) : "—" }));
        }

        if (!runs.ok) {
            row.next.className = "study-next muted";
            row.next.replaceChildren(h("span", { text: "The run list is not available" }));
            if (!lastEvent) {
                row.last.className = "study-last muted";
                row.last.replaceChildren(h("span", { text: "—" }));
            }
            return;
        }

        if (!current) {
            row.next.className = "study-next";
            row.next.replaceChildren(
                h("span", { class: "study-next-title", text: "Set up the study" }),
                h("span", { class: "study-next-role muted", text: "Role: Operator or Supervisor" }),
                h("a", { class: "study-open", href, text: "Open the study →" }));
            if (!lastEvent) {
                row.last.className = "study-last muted";
                row.last.replaceChildren(h("span", { text: "No run yet" }));
            }
            return;
        }

        const stAnswer = await C.api.get("run.state", { project_id: pid, run_id: current.run_id });
        const st = stAnswer.ok ? stAnswer.result : null;
        if (!st) {
            row.next.className = "study-next muted";
            row.next.replaceChildren(h("span", { text: "Run state not available" }));
            if (!lastEvent) {
                row.last.className = "study-last muted";
                row.last.replaceChildren(h("span", { text: "No act recorded yet" }));
            }
            return;
        }
        const pos = J.position(st);
        setStatus(pos);
        if (!lastEvent) {
            const hist = (st.history || []).slice(-1)[0];
            row.last.className = "study-last";
            if (hist) {
                row.last.replaceChildren(
                    h("span", { class: "study-last-what" }, codeLabel(hist.act)),
                    " · ", actor(hist.actor), " · ",
                    h("span", { class: "study-when", text: "—" }));
            } else {
                row.last.replaceChildren(h("span", { class: "muted", text: "No act recorded yet" }));
            }
        }
        const adv = J.advice(st, C.app.session, C.app.source.kind);
        row.next.className = "study-next";
        row.next.replaceChildren(
            h("span", { class: "study-next-title", text: adv.title }),
            h("span", { class: "study-next-role muted", text: adv.step ? "Role: " + adv.step.roles : "No step pending" }),
            h("a", { class: "study-open", href, text: "Open the run →" }));
    }

    async function portfolio() {
        const list = await C.api.get("project.list", {});
        if (!list.ok) {
            return page("Portfolio", null, failure(list, "The list of studies"), projectOpener());
        }
        const projects = list.result.projects || [];
        if (!projects.length) return welcomePage();
        const mode = C.app.portfolioMode || "board";
        const toggle = h("div", { class: "view-toggle", role: "group", "aria-label": "How to see the portfolio" },
            h("button", { type: "button", dataset: { view: "board" }, "aria-pressed": String(mode === "board"), text: "Board" }),
            h("button", { type: "button", dataset: { view: "list" }, "aria-pressed": String(mode === "list"), text: "List" }));
        toggle.addEventListener("click", (e) => {
            const button = e.target.closest ? e.target.closest("button[data-view]") : null;
            if (!button) return;
            C.app.portfolioMode = button.dataset.view;
            window.dispatchEvent(new HashChangeEvent("hashchange"));
        });
        if (mode === "list") return portfolioList(projects, toggle);
        return portfolioBoard(projects, toggle);
    }

    function projectOpener() {
        const input = h("input", { type: "text", id: "open-project", placeholder: "prj_…", autocomplete: "off", spellcheck: "false" });
        return section("Open a study by its id",
            h("form", {
                class: "inline-form",
                onsubmit: (e) => { e.preventDefault(); if (input.value.trim()) location.hash = "#/p/" + input.value.trim(); },
            }, h("label", { for: "open-project", text: "Project id" }), input, h("button", { type: "submit", class: "primary", text: "Open" })));
    }

    // ---- One run: the journey ------------------------------------------

    function stepper(ctx, st) {
        const pos = J.position(st);
        return h("ol", { class: "stepper" }, J.STEPS.map((step, i) => {
            const status = i <= pos.reached ? "done" : (pos.next === step ? "next" : "todo");
            return h("li", { dataset: { status } },
                h("a", { href: runHref(ctx, "step", i), title: step.gate },
                    h("span", { class: "step-dot", "aria-hidden": "true", text: status === "done" ? "✓" : String(i + 1) }),
                    h("span", { class: "step-name", text: step.title }),
                    h("span", { class: "step-gate tech", text: step.gate }),
                    h("span", { class: "sr-only", text: " — " + status })));
        }));
    }

    function adviceCard(ctx, st) {
        const adv = J.advice(st, C.app.session, C.app.source.kind);
        const actions = [];
        if (adv.step && !adv.blocked) {
            actions.push(h("button", { type: "button", class: "primary", "data-act-button": "", text: adv.step.verb, onclick: (e) => C.actions.perform(ctx, st, adv.step, e.currentTarget) }));
        } else if (adv.step) {
            actions.push(h("button", { type: "button", class: "primary", disabled: true, "aria-describedby": "why-blocked", text: adv.step.verb }));
        }
        if (adv.view) actions.push(link(runHref(ctx, adv.view), "Review the outcome", "button"));
        return h("section", { class: "advice", dataset: { tone: adv.tone }, "aria-label": "What to do now" },
            h("p", { class: "eyebrow", text: "What to do now" }),
            h("h2", { text: adv.title }),
            h("p", { text: adv.text }),
            adv.blocked ? h("p", { class: "why", id: "why-blocked", text: adv.blocked }) : null,
            adv.step ? h("p", { class: "tech muted", text: "Method " + adv.step.method + " · capabilities " + J.capabilitiesOf(adv.step).join(" + ") + " · " + adv.step.gate }) : null,
            actions.length ? h("div", { class: "actions" }, actions) : null);
    }

    async function overview(ctx) {
        const [project, st, close] = await Promise.all([
            C.api.get("project.get", { project_id: ctx.pid }),
            C.api.get("run.state", { project_id: ctx.pid, run_id: ctx.rid }),
            evidence(ctx, "close_act", true),
        ]);
        if (!st.ok) return page(ctx.pid, null, failure(st, "The state of this run"));
        const s = st.result;
        const planCtx = hasReplan(s) ? await planContext(ctx) : {};
        let evidenceCard = null;
        if (J.norm(s.stage || "") === "PLANNED") {
            const eventsAnswer = await C.api.get("audit.events", { project_id: ctx.pid });
            evidenceCard = await evidenceReview(ctx, s, eventsAnswer.ok ? eventsAnswer.result.events || [] : []);
        }
        const failed = runFailure(ctx);
        const prj = project.ok ? project.result.project : null;
        const verified = (s.artifacts.VERIFIED || s.artifacts.REHEARSED || {}).counts || {};
        const which = s.artifacts.VERIFIED ? "the simulated vault (vaultsim)" : "the rehearsal";
        const outcomes = close.ok ? close.result.document.row_outcomes : null;
        const notLoaded = outcomes ? Object.entries(outcomes).filter(([k]) => k !== "LOADED").reduce((a, [, v]) => a + Number(v), 0) : null;
        const headline = Object.keys(verified).length ? tiles([
            outcomes ? { label: "Rows loaded into the target", value: outcomes.LOADED, tone: "ok" }
                : { label: "Subjects written in " + which, value: verified.casebooks_written, tone: "ok" },
            outcomes ? { label: "Rows not loaded, each with its reason", value: notLoaded, tone: notLoaded ? "info" : "ok", note: "See the loss register" } : null,
            { label: "Cells read back equal from " + which, value: verified.equal, tone: "ok" },
            { label: "Cells that read back different", value: verified.readback_mismatch, tone: Number(verified.readback_mismatch) ? "bad" : "ok" },
            verified.unexplained_abv !== undefined
                ? { label: "Cells with no explanation", value: verified.unexplained_abv, tone: Number(verified.unexplained_abv) ? "bad" : "ok" } : null,
        ]) : null;
        const pos = J.position(s);
        const steps = table([
            { label: "#", num: true, cell: (r) => r.i + 1 },
            { label: "Step", cell: (r) => [link(runHref(ctx, "step", r.i), r.step.title), h("span", { class: "tech muted", text: " " + r.step.gate })] },
            { label: "Status", cell: (r) => r.done ? badge("Done", "ok") : (r.next ? badge("Next", "info") : badge("Not yet", "neutral")) },
            { label: "What happened", cell: (r) => r.entry ? proseText(recordedNote(r.entry, planCtx)) : h("span", { class: "muted", text: r.done ? r.step.done : r.step.plain }) },
            { label: "By", class: "tech", cell: (r) => r.entry ? actor(r.entry.actor) : "" },
        ], J.STEPS.map((step, i) => ({ step, i, entry: J.entryFor(s, step), done: i <= pos.reached, next: pos.next === step })));
        return page(ctx.pid, prj ? "Migration of a " + prj.source_profile.name + " study into " + prj.target_application + "." : null,
            h("div", { class: "meta-row" }, badge("Run " + ctx.rid, "neutral"), badgeCode("", s.stage, tone(s.stage)),
                prj ? badgeCode("Project ", prj.state, tone(prj.state)) : null,
                s.wrote_to_prod ? badge("Wrote to the simulated vault (vaultsim)", "info") : badge("Simulated vault (vaultsim) untouched", "neutral")),
            adviceCard(ctx, s),
            failurePanel(ctx, failed),
            evidenceCard,
            section("Where this run stands", stepper(ctx, s)),
            headline ? section("The result at a glance", headline, h("p", {}, link(runHref(ctx, "outcome"), "See the outcome row by row →"))) : null,
            section("Step by step", steps),
            detail("Technical detail: identifiers and inputs",
                kv([["Extract (frozen copy of the legacy study)", s.extract_hash], ["Plan", ((s.artifacts.PLANNED || {}).digests || {}).plan_hash],
                    prj ? ["Sink", prj.sink] : null, prj ? ["Mapping template", prj.mapping_template] : null,
                    prj ? ["Idempotency domain", prj.idempotency_domain] : null, prj ? ["Idempotency key id", prj.idem_key_id] : null,
                    prj ? ["Engine version", prj.engine_version] : null])),
            prj ? raw("Raw document: project", prj) : null);
    }

    async function stepView(ctx, arg) {
        const i = Number(arg);
        const step = J.STEPS[i];
        if (!step) return page("Unknown step", null, state("empty", "There is no such step"));
        const st = await C.api.get("run.state", { project_id: ctx.pid, run_id: ctx.rid });
        if (!st.ok) return page(step.title, null, failure(st, "The state of this run"));
        const s = st.result;
        const planCtx = hasReplan(s) ? await planContext(ctx) : {};
        const failed = runFailure(ctx);
        const failureHere = failed && (failed.stepIndex === i || failed.stepIndex < 0) ? failed : null;
        const art = s.artifacts[step.stage] || { counts: {}, digests: {}, files: {} };
        const entries = (s.history || []).filter((e) => J.norm(e.to) === step.stage);
        const pos = J.position(s);
        const done = i <= pos.reached;
        let late = null;
        let designCard = null;
        let evidenceCard = null;
        if (i === 1) {
            const events = await C.api.get("audit.events", { project_id: ctx.pid });
            designCard = designChangesCard(ctx, s, events.ok ? events.result.events || [] : []);
        }
        if (i === 2 && J.norm(s.stage || "") === "PLANNED") {
            const events = await C.api.get("audit.events", { project_id: ctx.pid });
            evidenceCard = await evidenceReview(ctx, s, events.ok ? events.result.events || [] : []);
        }
        if (i === 3) {
            const events = await C.api.get("audit.events", { project_id: ctx.pid });
            late = retransformCard(ctx, s, events.ok ? events.result.events || [] : []);
        }
        const headline = (L.HEADLINE[step.stage] || []).filter((k) => art.counts[k] !== undefined);
        const others = Object.keys(art.counts).filter((k) => !headline.includes(k));
        const nDigests = Object.keys(art.digests).length;
        const nFiles = Object.keys(art.files).length;
        return page(step.title, step.plain,
            h("div", { class: "meta-row" }, badge(step.gate, "neutral"),
                done ? badge("Done", "ok") : (pos.next === step ? badge("Next", "info") : badge("Not yet", "neutral")),
                h("span", { class: "tech muted", text: "method " + step.method + " · capabilities " + J.capabilitiesOf(step).join(" + ") + " · stage " + step.stage })),
            !done && pos.next === step ? adviceCard(ctx, s) : null,
            failurePanel(ctx, failureHere),
            evidenceCard,
            designCard,
            late,
            !done && pos.next !== step ? state("empty", "This step has not happened yet", "The steps before it must be done first.") : null,
            headline.length ? section("Key figures", tiles(headline.map((k) => ({
                label: L.count(k), value: art.counts[k],
                tone: L.MUST_BE_ZERO.has(k) ? (Number(art.counts[k]) ? "bad" : "ok") : "neutral",
            })))) : null,
            step.view ? h("p", {}, link(runHref(ctx, step.view), "Open the related evidence →")) : null,
            entries.length ? section("What was recorded", table([
                { label: "Act", cell: (e) => codeLabel(e.act) },
                { label: "What happened", cell: (e) => proseText(recordedNote(e, planCtx)) },
                { label: "By", cell: (e) => actor(e.actor) },
            ], entries)) : null,
            others.length ? (others.length > 30
                ? detail("All figures of this step (" + others.length + ")", countsTable(art.counts, others))
                : section("All figures of this step", countsTable(art.counts, others))) : null,
            nDigests ? detail("Technical detail: digests (" + nDigests + ")", digestsTable(art.digests)) : null,
            nFiles ? detail("Technical detail: evidence files (" + nFiles + ")", table([
                { label: "File, relative to the run", cell: (k) => h("code", { text: k }) },
                { label: "Content hash", cell: (k) => hash(art.files[k]) },
            ], Object.keys(art.files))) : null,
            h("nav", { class: "pager", "aria-label": "Steps" },
                i > 0 ? link(runHref(ctx, "step", i - 1), "← " + J.STEPS[i - 1].title) : h("span"),
                i + 1 < J.STEPS.length ? link(runHref(ctx, "step", i + 1), J.STEPS[i + 1].title + " →") : h("span")));
    }

    // ---- The mapping plan -----------------------------------------------

    const opText = (op) => op.op + Object.entries(op).filter(([k]) => k !== "op")
        .map(([k, v]) => " " + k + "=" + (typeof v === "object" ? JSON.stringify(v) : v)).join("");

    async function plan(ctx) {
        const [answer, stAnswer, eventsAnswer] = await Promise.all([
            evidence(ctx, "plan"),
            C.api.get("run.state", { project_id: ctx.pid, run_id: ctx.rid }),
            C.api.get("audit.events", { project_id: ctx.pid }),
        ]);
        if (!answer.ok) return page("Mapping plan", null, failure(answer, "The mapping plan"));
        const doc = answer.result.document;
        const designCard = designChangesCard(ctx, stAnswer.ok ? stAnswer.result : null,
            eventsAnswer.ok ? eventsAnswer.result.events || [] : []);
        const rows = [];
        for (const object of doc.objects || []) {
            for (const p of object.pairs || []) {
                for (const col of p.columns || []) rows.push({ object: object.target, col });
            }
        }
        const review = rows.filter((r) => r.col.status !== "AUTO_APPROVED");
        const filter = h("select", { id: "plan-filter" },
            h("option", { value: "all", text: "All mappings (" + rows.length + ")" }),
            h("option", { value: "review", text: "Only those flagged for a person (" + review.length + ")" }));
        const holder = h("div");
        const draw = () => {
            const shown = filter.value === "review" ? review : rows;
            holder.replaceChildren(table([
                { label: "Target form", cell: (r) => r.object },
                { label: "Legacy column(s)", cell: (r) => h("code", { text: (r.col.source || []).join(" + ") || "—" }) },
                { label: "Target item", cell: (r) => h("code", { text: r.col.target || "—" }) },
                { label: "How", cell: (r) => codeLabel(r.col.disposition) },
                {
                    label: "Status", cell: (r) => badge(L.plain(r.col.status),
                        r.col.status === "AUTO_APPROVED" ? "ok" : "info"),
                },
                { label: "What it may lose", cell: (r) => (r.col.lossy || []).map((x) => x.loses).join("; ") || h("span", { class: "muted", text: "nothing" }) },
                { label: "Operations", class: "tech", cell: (r) => h("ol", { class: "ops" }, (r.col.ops || []).map((op) => h("li", {}, h("code", { text: opText(op) })))) },
                { label: "Score (bp)", num: true, class: "tech", cell: (r) => fmt(r.col.score_bp) },
                { label: "Margin (bp)", num: true, class: "tech", cell: (r) => fmt(r.col.margin_bp) },
                { label: "Status code", class: "tech", cell: (r) => h("code", { text: r.col.status }) },
                { label: "Evidence", class: "tech", cell: (r) => hash(r.col.evidence_hash) },
            ], shown));
        };
        filter.addEventListener("change", draw);
        draw();
        return page("Mapping plan", "Where every legacy column goes in the target study design. The supervisor signs this plan before any data is transformed.",
            tiles([{ label: "Target forms", value: (doc.objects || []).length }, { label: "Column mappings", value: rows.length },
                { label: "Flagged for a person", value: review.length, tone: "info" }, { label: "Load order", text: (doc.load_order || []).join(" → ") }]),
            h("p", {}, link(runHref(ctx, "steps"), "Open the ordered steps and their proofs →")),
            section("Mappings", h("div", { class: "toolbar" }, h("label", { for: "plan-filter", text: "Show" }), filter), holder),
            designCard,
            detail("Technical detail: what the plan was computed from", kv(Object.entries(doc.inputs || {}).map(([k, v]) => [k, v]))),
            raw("Raw document: plan (" + doc.schema + ")", doc));
    }

    // ---- Decisions ------------------------------------------------------

    function runMatchesEvent(e, rid) {
        const data = (e && e.data) || {};
        const subject = (e && e.subject) || {};
        const run = (subject && subject.run) || data.run || data.run_id || (e && e.run_id);
        return !run || run === rid;
    }

    // GATE 3 can run again until sign-off 2 to apply a decision recorded after
    // it (crates/crucible-engine/src/host.rs gate_transform). The chain lists
    // its events in order, so a decision event after the last GATE 3 event of
    // the run is one the transformed data does not hold yet.
    function hasLateDecision(st, events, rid) {
        const stage = J.norm((st && st.stage) || "");
        if (stage !== "TRANSFORMED" && stage !== "CHECKED" && stage !== "REHEARSED") return false;
        let lastTransform = -1;
        let lastDecision = -1;
        (events || []).forEach((e, i) => {
            if (!e || !runMatchesEvent(e, rid)) return;
            const data = e.data || {};
            if (data.stage === "TRANSFORMED" && (!e.kind || e.kind === "TRANCHE_WRITTEN")) lastTransform = i;
            if (typeof data.decisions_hash === "string" && data.decisions_hash) lastDecision = i;
        });
        return lastDecision >= 0 && lastDecision > lastTransform;
    }

    function retransformCard(ctx, st, events) {
        if (!hasLateDecision(st, events, ctx.rid)) return null;
        const sess = C.app.session || {};
        const caps = new Set(sess.capabilities || []);
        const why = C.app.source.kind === "recorded"
            ? "This is a recorded run: it can be read, not changed."
            : (!caps.has("RUN")
                ? "This step needs the role Operator or Supervisor (permission: " + L.plain("RUN") + "). You hold: " + ((sess.roles || []).join(", ") || "no role") + "."
                : null);
        const problem = h("div", { "aria-live": "polite" });
        const run = async (e) => {
            problem.replaceChildren();
            const answer = await C.actions.act({
                title: "Transform again to apply the new decision?",
                working: "Transforming the data again…",
                done: "The transform ran again with the new decision.",
                button: e.currentTarget,
                lines: [
                    "GATE 3 runs again with the plan that sign-off 1 signed and with every decision recorded since. The transformed data is written again; the design checks (GATE 4) and the rehearsal (GATE 4.5) that came after it no longer describe this run and must be run again before sign-off 2. Sign-off 1 stays in force, and the earlier results stay in the history.",
                    h("p", { class: "tech muted", text: "Method gate.transform · capability RUN" }),
                ],
                method: "gate.transform", params: { project_id: ctx.pid, run_id: ctx.rid },
            });
            if (answer === null) return;
            if (answer.ok) {
                C.actions.clearFailure(ctx);
                window.dispatchEvent(new HashChangeEvent("hashchange"));
            } else {
                problem.replaceChildren(C.errors.panel(answer, { dismiss: () => problem.replaceChildren() }));
            }
        };
        return h("section", { class: "advice", dataset: { tone: why ? "wait" : "act", retransform: "1" }, "aria-label": "Transform again" },
            h("p", { class: "eyebrow", text: "A decision was recorded after the transform" }),
            h("h2", { text: "Apply the late decision" }),
            h("p", { text: "GATE 3 wrote the transformed data before this decision. GATE 3 can run again until sign-off 2 to apply it. The design checks and the rehearsal are redone as well, and their earlier results no longer describe the run." }),
            h("p", { class: "tech muted", text: "Method gate.transform · capability RUN · GATE 3" }),
            why ? h("p", { class: "why", text: why }) : null,
            h("div", { class: "actions" }, h("button", { type: "button", class: "primary", disabled: !!why, "data-act-button": "", text: "Transform again to apply the new decision", onclick: run })),
            problem);
    }

    // A policy rule is either a plain rule name (date_policy) or an operation
    // object (CHANGE_OPS: { op, event, applies_to, ... }). Show its operation
    // and the event it applies to, never the object itself.
    function policyRule(r) {
        if (r.rule) return typeof r.rule === "object" ? JSON.stringify(r.rule) : String(r.rule);
        const op = r.operation;
        if (!op) return "—";
        if (typeof op !== "object") return String(op);
        const parts = [];
        if (op.op) parts.push(String(op.op));
        if (op.event) parts.push("event " + op.event);
        if (op.applies_to) parts.push("applies when " + String(op.applies_to).replace(/_/g, " "));
        return parts.length ? parts.join(" · ") : "—";
    }

    // The rows that still wait for a person after GATE 3, by the address a
    // decision uses. The document carries columns and reasons, never a value.
    function worklist(doc) {
        const rows = doc.rows || [];
        const title = "Rows waiting for a decision (" + fmt(doc.open_rows || 0) + ")";
        if (!rows.length) return section(title, state("empty", "Nothing waits", "Every row of this run is settled; sign-off 2 is not blocked by any of them."));
        const where = { HELD: "Held: not loaded until it is decided", IN_B_UNDECIDED: "In the prepared data, breaks a declared rule", EVENT_ROW: "Visit row that opened no visit" };
        const bare = (text) => String(text || "").split(".").pop();
        return section(title,
            h("p", { class: "muted", text: "Sign-off 2 is refused while this list is not empty. Correct the row below, or accept the cells as a group; then transform again."
                + (rows.length < doc.open_rows ? " The first " + fmt(rows.length) + " rows are listed; decide the rest by pattern." : "") }),
            table([
                { label: "Row", cell: (r) => h("code", { text: r.dataset + " row " + (r.xpt_row === null || r.xpt_row === undefined ? "?" : r.xpt_row) }) },
                { label: "Form", cell: (r) => r.form || "—" },
                { label: "What is wrong", cell: (r) => { const codes = Array.from(new Set((r.defects || []).map((d) => d.reason_code))); return codes.length ? h("span", {}, codes.map((c) => h("div", {}, codeLabel(c)))) : "—"; } },
                { label: "Columns", cell: (r) => Array.from(new Set((r.defects || []).map((d) => bare(d.column)).filter(Boolean))).join(", ") || "—" },
                { label: "State", cell: (r) => where[r.state] || r.state },
            ], rows.slice(0, 200)),
            rows.length > 200 ? h("p", { class: "muted", text: "Showing 200 of " + fmt(rows.length) + " listed rows. The full list is in the raw document." }) : null,
            raw("Raw document: open rows", doc));
    }

    async function decisions(ctx) {
        const [answer, runs, st, events, work, decisionsAnswer] = await Promise.all([
            evidence(ctx, "decisions"),
            C.api.get("run.list", { project_id: ctx.pid }),
            C.api.get("run.state", { project_id: ctx.pid, run_id: ctx.rid }),
            C.api.get("audit.events", { project_id: ctx.pid }),
            evidence(ctx, "worklist"),
            C.api.get("decisions.list", { project_id: ctx.pid, run_id: ctx.rid }),
        ]);
        const thisRun = runs.ok ? (runs.result.runs || []).find((r) => r.run_id === ctx.rid) : null;
        const runState = st.ok ? st.result : null;
        const recorder = C.decide.panel(ctx, {
            state: thisRun ? thisRun.state : (runState ? "ACTIVE" : null),
            stage: runState ? runState.stage : null,
        });
        const late = runState ? retransformCard(ctx, runState, events.ok ? events.result.events || [] : []) : null;
        const waitingRows = work.ok ? worklist(work.result.document) : null;
        // The open decisions of the run come from decisions.list: the rows the
        // last GATE 3 held for a person, one pattern per pair, source column,
        // target, reason code and hold. Before GATE 3 the answer says so
        // (source none_before_gate3) and the plan's warnings are the figure the
        // engine records for mappings that wait for a person.
        const plannedCounts = (((runState || {}).artifacts || {}).PLANNED || {}).counts || {};
        const planWarnings = Number(plannedCounts.warnings || 0);
        const openSection = (() => {
            if (!decisionsAnswer.ok) {
                if (decisionsAnswer.kind === "locked") {
                    return section("Open decisions", state("locked", "You cannot see the open decisions", decisionsAnswer.message));
                }
                if (decisionsAnswer.kind === "absent" && decisionsAnswer.missing) {
                    return section("Open decisions", state("empty", "No transformed rows yet", "The rows the engine holds for a person appear after GATE 3 transforms the run."));
                }
                return section("Open decisions", failure(decisionsAnswer, "The open decisions"));
            }
            const r = decisionsAnswer.result || {};
            const beforeGate3 = state("empty", "No transformed rows yet", "The rows the engine holds for a person appear after GATE 3 transforms the run.");
            if (r.source === "none_before_gate3") {
                const fallback = planWarnings && runState && J.norm(runState.stage || "") === "PLANNED"
                    ? h("p", { class: "muted", text: "Before GATE 3 the plan flags " + fmt(planWarnings) + " warning(s) for a person: the mappings wait for a decision while the run stays at the mapping plan." })
                    : null;
                return section("Open decisions", beforeGate3, fallback);
            }
            const patterns = Array.isArray(r.patterns) ? r.patterns : [];
            const patternCount = Number(r.open_patterns || patterns.length);
            const rowCount = Number(r.open_rows || patterns.reduce((a, p) => a + Number(p.rows || 0), 0));
            const rows = patterns.length
                ? table([
                    { label: "Source → target", cell: (p) => L.pair(p.pair || "") },
                    { label: "Source column", cell: (p) => h("code", { text: p.column || "—" }) },
                    { label: "Target item", cell: (p) => h("code", { text: p.target || "—" }) },
                    { label: "Reason", cell: (p) => codeLabel(p.reason_code) },
                    { label: "Held as", cell: (p) => badgeCode("", p.held || "", p.held === "pending_decision" ? "warn" : "neutral") },
                    { label: "Rows", num: true, cell: (p) => fmt(p.rows) },
                    { label: "Sample rows", class: "tech", cell: (p) => (Array.isArray(p.sample_rows) && p.sample_rows.length ? p.sample_rows.map((n) => fmt(n)).join(", ") : "—") },
                ], patterns)
                : state("empty", "No open decision", "No transformed row is held for a person: nothing waits for a decision in this run.");
            return section("Open decisions (" + fmt(patternCount) + (patternCount === 1 ? " pattern, " : " patterns, ")
                    + fmt(rowCount) + (rowCount === 1 ? " row)" : " rows)"),
                h("p", { class: "muted", text: "The rows the last GATE 3 held for a person, grouped by pair, source column, target, reason code and hold. A decided row is no longer held after the next transform, so this is what is still open." }),
                rows);
        })();
        const recordedSection = (() => {
            if (!decisionsAnswer.ok) return null;
            const recorded = (decisionsAnswer.result && decisionsAnswer.result.recorded && typeof decisionsAnswer.result.recorded === "object") ? decisionsAnswer.result.recorded : {};
            const keys = Object.keys(recorded);
            if (!keys.length) return null;
            const totalRecorded = keys.reduce((a, k) => a + Number(recorded[k] || 0), 0);
            const titles = {
                policies: "Policies", amendments: "Accepted patterns", column_decisions: "Column decisions",
                row_decisions: "Row decisions", sponsor_decisions: "Sponsor decisions",
                did_not_occur: "Visits declared as not occurred", load_dependencies: "Load dependencies",
            };
            return section("Recorded decisions (" + fmt(totalRecorded) + ")",
                h("p", { class: "muted", text: "How many decisions of each kind the run has recorded (decisions.json)." }),
                table([
                    { label: "Kind of decision", cell: (k) => h("span", {}, titles[k] || L.plain(k), " ", h("code", { class: "tech", text: k })) },
                    { label: "Recorded", num: true, cell: (k) => fmt(recorded[k]) },
                ], keys));
        })();
        if (!answer.ok) {
            return page("Decisions", "Everything a person decides in this run. Each decision is recorded and enters the hashes that the sign-offs cover.",
                answer.kind === "absent" && answer.missing ? state("empty", "No decision is recorded yet", "A run that needs none goes through with the template alone.")
                    : failure(answer, "The decisions of this run"), late, openSection, waitingRows, recordedSection, recorder);
        }
        const d = answer.result.document;
        // A scope names a dataset and optionally one column or a list of
        // columns, and one site or a list of sites. A missing part is absent,
        // never printed as "null" or an empty gap.
        const scope = (s) => {
            if (!s) return "—";
            const parts = [s.dataset];
            if (s.column) parts.push(s.column);
            if (Array.isArray(s.columns) && s.columns.length) parts.push(s.columns.join(", "));
            if (s.site) parts.push("site " + s.site);
            if (Array.isArray(s.sites) && s.sites.length) parts.push((s.sites.length > 1 ? "sites " : "site ") + s.sites.join(", "));
            return parts.filter(Boolean).join(" · ") || "—";
        };
        const columnsOf = (r) => (Array.isArray(r.cells) ? r.cells.map((c) => c && c.column).filter(Boolean).join(", ") : "");
        const code = (text) => h("code", { text });
        const groups = [
            ["Policies", "Rules a supervisor set for a whole column or site, for example how to read an ambiguous date.", d.policies, [
                { label: "Id", cell: (r) => code(r.id || "—") },
                { label: "Kind", cell: (r) => r.kind ? codeLabel(r.kind) : "—" },
                { label: "Rule", cell: (r) => policyRule(r) }, { label: "Applies to", cell: (r) => scope(r.scope) },
                { label: "Set by", cell: (r) => h("span", {}, actor(r.identity || ""), r.role ? " (" + r.role + ")" : "") }]],
            ["Accepted patterns", "Groups of cells the engine flagged and a person accepted or corrected as a group. A group may be an accepted pattern or an operation applied to a kind of cells.", d.amendments, [
                { label: "Id", cell: (r) => code(r.id || "—") },
                { label: "Action", cell: (r) => r.action ? codeLabel(r.action) : "—" },
                { label: "Kind", cell: (r) => r.kind ? codeLabel(r.kind) : "—" },
                { label: "Pattern", cell: (r) => r.pattern || "—" },
                { label: "Applies to", cell: (r) => scope(r.scope) },
                { label: "Cells", num: true, cell: (r) => Array.isArray(r.cells) ? fmt(r.cells.length) : (typeof r.cells === "number" ? fmt(r.cells) : "—") },
                { label: "Profile", class: "tech", cell: (r) => (r.profile_before || r.profile_after)
                    ? ((r.profile_before || "—") + " → " + (r.profile_after || "—")) : "—" }]],
            ["Column decisions", "Legacy columns with no place in the target design, and what was decided for each. A decision without a column is a decision on the whole dataset.", d.column_decisions, [
                { label: "Column", cell: (r) => r.column ? code(r.dataset + "." + r.column) : [code(r.dataset || "—"), " — whole dataset"] },
                { label: "Decision", cell: (r) => r.action ? codeLabel(r.action) : "—" },
                { label: "Why", cell: (r) => codeLabel(r.reason_code) }, { label: "Content", cell: (r) => r.triage ? codeLabel(r.triage) : "—" },
                { label: "Outcome", cell: (r) => r.source_outcome ? codeLabel(r.source_outcome) : "—" }, { label: "Sponsor sign-off", cell: (r) => r.sponsor_signoff || "—" }]],
            ["Row decisions", "Single rows a person corrected, excluded or accepted. Corrected values are withheld: this screen shows identifiers only.", d.row_decisions, [
                { label: "Record", cell: (r) => code(r.record_id || (r.dataset && r.xpt_row !== null && r.xpt_row !== undefined ? r.dataset + " row " + r.xpt_row : "—")) },
                { label: "Form", cell: (r) => r.dataset || "—" },
                { label: "Action", cell: (r) => r.action ? codeLabel(r.action) : "—" }, { label: "Why", cell: (r) => codeLabel(r.reason_code) },
                { label: "Columns", cell: (r) => columnsOf(r) || "—" },
                { label: "Sponsor sign-off", cell: (r) => r.sponsor_signoff || "—" }]],
            ["Sponsor decisions", "What the sponsor decided not to carry, with the design change it refers to.", d.sponsor_decisions, [
                { label: "Id", cell: (r) => code(r.id || "—") }, { label: "About", cell: (r) => r.subject_of_decision ? proseText(r.subject_of_decision) : "—" },
                { label: "Decision", cell: (r) => r.decision ? codeLabel(r.decision) : "—" }, { label: "Rows end as", cell: (r) => r.rows_outcome ? codeLabel(r.rows_outcome) : "—" },
                { label: "Design change", cell: (r) => r.design_change || "—" }]],
            ["Visits declared as not occurred", "Scheduled visits with no data, recorded as 'did not occur' with a reason.", d.did_not_occur, [
                { label: "Subject", cell: (r) => code(r.subject || "—") }, { label: "Site", cell: (r) => r.site || "—" },
                { label: "Visit", cell: (r) => r.event || "—" }, { label: "Reason", cell: (r) => r.dno_reason ? codeLabel(r.dno_reason) : "—" }, { label: "Basis", cell: (r) => r.basis || "—" }]],
            ["Load dependencies", "Forms that must be loaded after others.", d.load_dependencies, [
                { label: "Id", cell: (r) => code(r.id || "—") }, { label: "Dependent", cell: (r) => (r.dependent && r.dependent.form) || "—" },
                { label: "Depends on", cell: (r) => (r.depends_on && r.depends_on.form) || "—" }, { label: "Effect", cell: (r) => r.effect ? proseText(r.effect) : "—" }]],
        ].filter(([, , list]) => list && list.length);
        const total = groups.reduce((a, [, , list]) => a + list.length, 0);
        return page("Decisions", "Everything a person decided in this run. Each decision is recorded and enters the hashes that the sign-offs cover.",
            total ? tiles(groups.map(([title, , list]) => ({ label: title, value: list.length })))
                : state("empty", "No decision was needed", "The run went through with the template alone."),
            late,
            openSection,
            waitingRows,
            groups.map(([title, lead, list, cols]) => section(title + " (" + list.length + ")", h("p", { class: "muted", text: lead }), table(cols, list))),
            recordedSection,
            recorder,
            d.query_status_map ? detail("Technical detail: query status map",
                kv(Object.entries(d.query_status_map).map(([k, v]) => [k, typeof v === "object" && v !== null ? JSON.stringify(v) : v]))) : null,
            raw("Raw document: decisions", d));
    }

    // ---- Sign-offs and cutover -----------------------------------------

    async function signoffs(ctx) {
        const [s1, s2, cut, ext] = await Promise.all([
            evidence(ctx, "signoff1"), evidence(ctx, "signoff2"), evidence(ctx, "cutover"), evidence(ctx, "signoffs", true)]);
        const hard = [s1, s2, cut, ext].find((a) => !a.ok && a.kind !== "absent");
        if (hard) return page("Sign-offs and cutover", null, failure(hard, "The sign-offs"));
        const card = (title, lead, answer, rows) => section(title, h("p", { class: "muted", text: lead }),
            answer.ok ? kv(rows(answer.result.document)) : state("empty", "Not signed yet"));
        const c = cut.ok ? cut.result.document : null;
        const lw = (c && c.load_window) || {};
        const fr = (c && c.source_freeze_ref) || {};
        return page("Sign-offs and cutover", "Who approved what. Every signature is over a hash, so it covers exactly one version of the evidence.",
            card("Sign-off 1 — the mapping plan", "A supervisor approves the plan before any data is transformed.", s1,
                (d) => [["Signed by", actor(d.actor)], ["Plan hash signed", d.plan_hash]]),
            card("Sign-off 2 — the rehearsal evidence", "The release owner approves the load after reading the rehearsal.", s2,
                (d) => [["Signed by", actor(d.actor)], ["Work packages covered", d.tranches],
                    ["Root of the work packages", d.tranche_set_root], ["Lineage root, legacy → transformed", d.lineage_root_ab]]),
            section("Cutover record", h("p", { class: "muted", text: "The go / no-go decision and the conditions of the load window." }),
                c ? [kv([["Decision", badgeCode("", c.decision, c.decision === "GO" ? "ok" : "bad")], ["Source frozen by", actor(fr.declared_by)],
                    ["Change reference", fr.reference], ["Planned window (hours)", lw.planned_hours],
                    ["Measured load rate (records/hour)", lw.measured_records_per_hour], ["Measured API hours", lw.measured_api_hours],
                    ["Rollback criteria", c.rollback_criteria], ["Access control on the target", c.destination_access_control],
                    ["Final extract", c.final_extract_hash], ["Sign-off 2 event", c.approval_gate4], ["Source fingerprint event", c.source_fingerprint_event]]),
                c.decision === "NO_GO" ? h("p", { class: "why", text: "A NO-GO is recorded and signed, and the run stays at sign-off 2: nothing is loaded, and a new cutover record is needed for a later window." }) : null,
                table([{ label: "Checklist item", cell: (r) => r.item },
                    { label: "Status", cell: (r) => badge(r.status, r.status === "OK" ? "ok" : "warn") }], c.checklist || []),
                raw("Raw document: cutover (" + c.schema + ")", c)] : state("empty", "No cutover record yet")),
            section("External sign-offs", h("p", { class: "muted", text: "Documents signed outside the tool, for example the sponsor's acceptance test. The tool keeps their hash, not their content." }),
                ext.ok && ext.result.document.length ? table([{ label: "Reference", cell: (r) => r.reference }, { label: "Role", cell: (r) => r.role },
                    { label: "Document hash", cell: (r) => hash(r.document_hash) }], ext.result.document) : state("empty", "None attached")));
    }

    // ---- Outcome: what happened to every row ----------------------------

    async function outcome(ctx) {
        const [st, close] = await Promise.all([
            C.api.get("run.state", { project_id: ctx.pid, run_id: ctx.rid }), evidence(ctx, "close_act", true)]);
        if (!st.ok) return page("Outcome", null, failure(st, "The state of this run"));
        const s = st.result;
        const prod = s.artifacts.VERIFIED, test = s.artifacts.REHEARSED;
        if (!prod && !test) {
            return page("Outcome", null, state("empty", "Nothing has been loaded yet", "The outcome appears after the rehearsal in the test environment."));
        }
        const final = close.ok ? close.result.document.final_row_status : null;
        const figures = ["casebooks_before", "casebooks_written", "casebooks_after", "equal", "units_equal", "rule_effect", "derived_only_in_v",
            "only_in_v_values", "readback_mismatch", "missing_in_v", "unexpected_in_v", "unexplained_abv", "preexisting_changed", "dest_rejected", "held"];
        const compare = (title, lead, art) => art ? section(title, h("p", { class: "muted", text: lead }),
            bar([{ label: "Read back equal", n: Number(art.counts.equal || 0), tone: "ok" },
                { label: "Derived by the target", n: Number(art.counts.derived_only_in_v || 0), tone: "info" },
                { label: "Already in the target", n: Number(art.counts.only_in_v_values || 0), tone: "neutral" },
                { label: "Read back different", n: Number(art.counts.readback_mismatch || 0), tone: "bad" }], true),
            countsTable(art.counts, figures),
            detail("Technical detail: snapshots of the target", kv(Object.entries(art.digests).map(([k, v]) => [k, v])))) : null;
        let rowsSection = null;
        if (final) {
            const statuses = Object.keys(L.ROW_STATUS);
            rowsSection = section("What happened to every row",
                h("p", { class: "muted", text: "One line per source-to-target pair. Every legacy row ends in exactly one of these states." }),
                table([{ label: "Source → target", cell: (p) => L.pair(p) },
                    { label: "Share", class: "bar-cell", cell: (p) => bar(statuses.map((k) => ({ label: L.ROW_STATUS[k][0], n: Number(final[p][k] || 0), tone: L.ROW_STATUS[k][1] }))) },
                    ...statuses.map((k) => ({
                        label: L.ROW_STATUS[k][0], num: true,
                        cell: (p) => Number(final[p][k]) ? fmt(final[p][k]) : h("span", { class: "muted", text: "0" }),
                    }))], Object.keys(final)),
                h("p", {}, link(runHref(ctx, "loss"), "Every row that was not loaded is listed, with its reason, in the loss register →")));
        }
        return page("Outcome", "What reached the simulated vault (vaultsim), and the proof that it equals the transformed data.",
            compare("Readback from the simulated vault (vaultsim)", "The transformed data (B) was written to the simulated vault (vaultsim) and read back (V), then compared cell by cell.", prod),
            rowsSection,
            compare("Rehearsal in the test environment", "The same package, written first to a test copy of the simulated vault (vaultsim).", test));
    }

    // ---- Loss register --------------------------------------------------

    async function loss(ctx) {
        const answer = await evidence(ctx, "loss_register", true);
        if (!answer.ok) {
            return page("Loss register", null, answer.kind === "absent"
                ? state("empty", "No loss register yet", "It is written when the project is closed.") : failure(answer, "The loss register"));
        }
        const doc = answer.result.document;
        const entries = doc.entries || [];
        const totals = doc.totals || {};
        const reasons = Object.entries(totals.by_reason_code || {}).filter(([, n]) => Number(n));
        const cats = Object.entries(totals.by_category || {}).filter(([, n]) => Number(n));
        const search = h("input", { type: "search", id: "loss-search", placeholder: "Filter by reason, column, form…", "aria-label": "Filter the entries" });
        const holder = h("div");
        const where = (e) => [e.source && (e.source.pair || e.source.object), e.source && e.source.column].filter(Boolean).join(" · ") || "—";
        const draw = () => {
            const q = search.value.trim().toLowerCase();
            const shown = q ? entries.filter((e) => JSON.stringify(e).toLowerCase().includes(q)) : entries;
            holder.replaceChildren(h("p", { class: "muted", role: "status", text: shown.length + " of " + entries.length + " entries" }), table([
                { label: "#", num: true, cell: (e) => e.entry },
                { label: "What", cell: (e) => L.CATEGORIES[e.category] || e.category },
                { label: "Where", cell: (e) => h("code", { text: where(e) }) },
                { label: "Count", num: true, cell: (e) => fmt(e.count) },
                { label: "Why", cell: (e) => codeLabel(e.reason_code) },
                { label: "Ends as", cell: (e) => codeLabel(e.outcome) },
                { label: "Explanation", cell: (e) => proseText(e.text) },
                { label: "Decision", class: "tech", cell: (e) => e.decision ? [h("span", { text: L.plain(e.decision.kind) }), " ", h("code", { class: "tech", text: e.decision.kind }), " ", hash(e.decision.ref)] : "—" },
                { label: "Content digest", class: "tech", cell: (e) => hash(e.content_digest) },
            ], shown));
        };
        search.addEventListener("input", draw);
        draw();
        return page("Loss register", "Everything from the legacy study that did not reach the target as data, item by item, each with its reason and the decision behind it. Nothing is lost silently.",
            section("By kind", tiles(cats.map(([k, n]) => ({ label: L.CATEGORIES[k] || k, value: n })))),
            section("By reason", table([
                { label: "Reason", cell: ([k]) => codeLabel(k) },
                { label: "Items", num: true, cell: ([, n]) => fmt(n) }], reasons)),
            section("Entries", h("div", { class: "toolbar" }, search), holder),
            detail("Technical detail: what this register is bound to", kv([["Register schema", doc.schema], ["Extract", doc.extract_hash], ["Plan", doc.plan_hash],
                ["Target design contract", doc.contract_hash], ["Audit archive", doc.audit_archive]])));
    }

    // ---- Close act ------------------------------------------------------

    // Closing the project: the external sign-offs, then the act signed twice,
    // by a Supervisor and by a Release owner (project.close, called twice).
    // Shown while the project is not CLOSED; every condition is the host's.
    async function closing(ctx) {
        const [project, runs, events, attached] = await Promise.all([
            C.api.get("project.get", { project_id: ctx.pid }),
            C.api.get("run.list", { project_id: ctx.pid }),
            C.api.get("audit.events", { project_id: ctx.pid }),
            evidence(ctx, "signoffs", true),
        ]);
        if (!project.ok || project.result.project.state === "CLOSED") return null;
        const all = runs.ok ? runs.result.runs || [] : [];
        const active = all.filter((r) => r.state === "ACTIVE");
        const closedRuns = all.filter((r) => r.state === "CLOSED");
        const list = events.ok ? events.result.events || [] : [];
        const lastOf = (kind) => list.filter((e) => e.kind === kind).slice(-1)[0];
        const signed = lastOf("CLOSE_ACT_SIGNED");
        const closed = lastOf("PROJECT_CLOSED");
        const pending = signed && !(closed && closed.data && closed.data.act_hash === signed.data.act_hash) ? signed : null;
        const signoffs = attached.ok && Array.isArray(attached.result.document) ? attached.result.document : [];
        const live = C.app.source.kind === "live";
        const sess = C.app.session || {};
        const caps = new Set(sess.capabilities || []);
        const holds = (cap, roles) => !live ? "This is a recorded run: it can be read, not changed."
            : caps.has(cap) ? null : "This act needs the role " + roles + " (permission: " + L.plain(cap) + "). You hold: " + ((sess.roles || []).join(", ") || "no role") + ".";
        const refresh = () => window.dispatchEvent(new HashChangeEvent("hashchange"));

        const ready = !active.length && closedRuns.length > 0;
        const conditions = h("ul", { class: "checks" },
            h("li", { dataset: { ok: String(!active.length) }, text: active.length ? "Run " + active.map((r) => r.run_id).join(", ") + " is still active. Every run must be closed, replaced or abandoned." : "No run is still active." }),
            h("li", { dataset: { ok: String(closedRuns.length > 0) }, text: closedRuns.length ? "At least one run is closed (" + closedRuns.map((r) => r.run_id).join(", ") + ")." : "No run is closed yet. The act is built from the last closed run." }),
            h("li", { dataset: { ok: String(signoffs.length > 0) }, text: signoffs.length ? signoffs.length + " external sign-off(s) attached." : "No external sign-off is attached yet. The act names the ones that are." }));

        const attachBlocked = holds("ATTACH_SIGNOFF", "Supervisor or Release");
        const role = h("input", { type: "text", id: "x-role", required: true, autocomplete: "off", placeholder: "sponsor_qa" });
        const reference = h("input", { type: "text", id: "x-ref", required: true, autocomplete: "off", placeholder: "UAT-SAMPLING-0001" });
        const documentPath = h("input", { type: "text", id: "x-path", required: true, autocomplete: "off", spellcheck: "false", placeholder: "C:\\documents\\UAT-sampling-plan.pdf" });
        const attachProblem = h("div", { "aria-live": "polite" });
        const attach = async (e) => {
            e.preventDefault();
            const params = { project_id: ctx.pid, role: role.value.trim(), reference: reference.value.trim(), document_path: documentPath.value.trim() };
            if (!params.role || !params.reference || !params.document_path) {
                attachProblem.replaceChildren(state("error", "The sign-off is not complete", "Name the role and the reference, and give the path of the signed document on this machine."));
                return;
            }
            attachProblem.replaceChildren();
            const answer = await C.actions.act({
                title: "Attach this sign-off?", working: "Attaching the sign-off…", done: "The sign-off is attached.",
                button: e.submitter || e.target.querySelector('button[type="submit"]'),
                lines: ["The engine host reads the signed document at that path, computes its BLAKE3 fingerprint itself and keeps a copy with the sign-off. The close act will name the document by that fingerprint.",
                    h("p", {}, params.role + " · " + params.reference + " · ", h("code", { text: params.document_path })),
                    h("p", { class: "tech muted", text: "Method signoff.attach · capability ATTACH_SIGNOFF" })],
                method: "signoff.attach", params,
            });
            if (answer === null) return;
            if (answer.ok) refresh();
            else attachProblem.replaceChildren(C.errors.panel(answer, { dismiss: () => attachProblem.replaceChildren() }));
        };

        const signBlocked = holds("APPROVE_CLOSE", "Supervisor or Release") || (pending || ready ? null : "The conditions above are not met yet.");
        const signProblem = h("div", { "aria-live": "polite" });
        // What no file can say: the first signature carries both answers.
        const keep = h("select", { id: "c-extract", required: true },
            h("option", { value: "", text: "Choose…" }),
            h("option", { value: "purge", text: "Purge it after the 30-day correction window" }),
            h("option", { value: "keep", text: "Keep it" }));
        const testReason = h("input", { type: "text", id: "c-test-records", required: true, autocomplete: "off", placeholder: "The sponsor reviews the rehearsal before the test vault is reset" });
        const sign = async (e) => {
            signProblem.replaceChildren();
            const params = { project_id: ctx.pid };
            if (!pending) {
                if (!keep.value || !testReason.value.trim()) {
                    signProblem.replaceChildren(state("error", "Two answers are missing", "Say what happens to the extract, and why the records of the rehearsal stay in the test vault."));
                    (keep.value ? testReason : keep).focus();
                    return;
                }
                params.retain_extract = keep.value === "keep";
                params.test_records_reason = testReason.value.trim();
            }
            const answer = await C.actions.act({
                title: pending ? "Add the second signature?" : "Sign the close act?", working: "Signing the close act…",
                done: pending ? "The act has its second signature." : "The act is built and signed once.",
                button: e && e.currentTarget ? e.currentTarget : null,
                lines: [pending
                    ? h("p", {}, "You sign the act ", hash(pending.data.act_hash), " that ", pending.actor ? actor(pending.actor) : "the first signer", " signed as " + pending.data.role + ". The act is not rebuilt: you sign the same bytes. The project is then closed.")
                    : "The engine builds the close act from the last closed run and signs it under your role. The project stays open until the other role signs the same act.",
                    h("p", { class: "tech muted", text: "Method project.close · capability APPROVE_CLOSE · signature " + (pending ? "2" : "1") + " of 2" })],
                method: "project.close", params,
            });
            if (answer === null) return;
            if (answer.ok) refresh();
            else signProblem.replaceChildren(C.errors.panel(answer, { dismiss: () => signProblem.replaceChildren() }));
        };

        return h("section", { class: "advice", dataset: { tone: signBlocked ? "wait" : "act" }, "aria-label": "Close the project" },
            h("p", { class: "eyebrow", text: "Close the project" }),
            h("h2", { text: pending ? "The act waits for its second signature" : "The close act is signed twice" }),
            h("p", { text: "A Supervisor and a Release owner each sign the same act. The first signature builds the act; the second closes the project. A closed act is never changed: a later correction reopens the project and signs a new act that names the old one." }),
            pending ? kv([["Act signed once", pending.data.act_hash], ["First signature", pending.actor ? actor(pending.actor) : "—"], ["Signed as", pending.data.role]]) : conditions,
            signBlocked ? h("p", { class: "why", text: signBlocked }) : null,
            pending || signBlocked ? null : h("div", { class: "setup-form" },
                h("div", { class: "field" }, h("label", { for: "c-extract", text: "The extract of the source, after the close" }), keep),
                h("div", { class: "field" }, h("label", { for: "c-test-records", text: "Why the records of the rehearsal stay in the test vault" }), testReason)),
            h("div", { class: "actions" }, h("button", { type: "button", class: "primary", disabled: !!signBlocked, "data-act-button": "", onclick: sign,
                text: pending ? "Add the second signature" : "Sign the close act (1 of 2)" })),
            signProblem,
            pending ? null : detail("Attach an external sign-off (for example the sponsor's QA)",
                signoffs.length ? table([{ label: "Role", cell: (r) => r.role }, { label: "Reference", cell: (r) => h("span", { text: r.reference }) },
                    { label: "Document hash", cell: (r) => hash(r.document_hash) }], signoffs) : null,
                h("form", { class: "setup-form", onsubmit: attach, novalidate: true },
                    h("div", { class: "field" }, h("label", { for: "x-role", text: "Role of the signer" }), role),
                    h("div", { class: "field" }, h("label", { for: "x-ref", text: "Reference of the signed document" }), reference),
                    h("div", { class: "field" }, h("label", { for: "x-path", text: "Path of the signed document on this machine" }),
                        h("div", { class: "browse-row" }, documentPath, h("button", {
                            type: "button", class: "browse", text: "Browse…", "aria-label": "Browse for the signed document", disabled: !!attachBlocked,
                            onclick: async () => { const chosen = await C.wizard.browse({ pick: "file", ext: ["pdf", "docx", "doc", "xlsx", "txt", "msg", "eml", "png", "jpg"] }, documentPath.value.trim()); if (chosen) documentPath.value = chosen; },
                        })),
                        h("small", { class: "muted", text: "The engine host reads this file, computes its BLAKE3 fingerprint itself and keeps a copy with the sign-off." })),
                    attachBlocked ? h("p", { class: "why", text: attachBlocked }) : null,
                    h("div", { class: "actions" }, h("button", { type: "submit", disabled: !!attachBlocked, "data-act-button": "", text: "Attach the sign-off" }))),
                attachProblem));
    }

    // ---- Operations of a closed project (W6/W7) --------------------------
    //
    // Minimal cards in the existing dual style: the plain sentence is what a
    // person does; the technical line names the method and capability. A
    // recorded run is read only; every act is the host's.
    function closedOperations(ctx, d) {
        const live = C.app.source.kind === "live";
        const caps = new Set((C.app.session || {}).capabilities || []);
        const why = (cap, roles) => !live ? "This is a recorded run: it can be read, not changed."
            : caps.has(cap) ? null : "This needs " + roles + " (permission: " + L.plain(cap) + "). You hold: " + (((C.app.session || {}).roles || []).join(", ") || "no role") + ".";
        const refresh = () => window.dispatchEvent(new HashChangeEvent("hashchange"));
        const run = async (button, title, working, done, method, params, lines) => {
            const answer = await C.actions.act({ title, working, done, button, lines,
                method, params });
            if (answer !== null && answer.ok) refresh();
            return answer;
        };
        const backupPath = h("input", { type: "text", id: "op-backup-output", autocomplete: "off", spellcheck: "false", placeholder: "C:\\backup\\crucible-backup.bin" });
        const backupProblem = h("div", { "aria-live": "polite" });
        const backupWhy = why("BACKUP", "Operator, Supervisor or Release");
        const createBackup = async (e) => {
            e.preventDefault();
            backupProblem.replaceChildren();
            const output = backupPath.value.trim();
            if (!output) { backupProblem.replaceChildren(state("error", "No archive path", "Give the path of the backup file to write.")); return; }
            const answer = await run(e.submitter || e.target.querySelector('button[type="submit"]'), "Write a backup of the data root?", "Writing the backup manifest and copying the files…", "The backup is written.", "backup.create", { output },
                [h("p", {}, "The host writes one archive with a signed manifest listing every file and its fingerprint. The archive holds what is on disk encrypted as it is."),
                 h("p", { class: "tech muted", text: "Method backup.create · capability BACKUP" })]);
            if (answer && !answer.ok) backupProblem.replaceChildren(C.errors.panel(answer, { dismiss: () => backupProblem.replaceChildren() }));
        };
        const archivePath = h("input", { type: "text", id: "op-restore-archive", autocomplete: "off", spellcheck: "false", placeholder: "C:\\backup\\crucible-backup.bin" });
        const targetPath = h("input", { type: "text", id: "op-restore-target", autocomplete: "off", spellcheck: "false", placeholder: "C:\\CRUCIBLE-data-restored" });
        const restoreProblem = h("div", { "aria-live": "polite" });
        const restoreWhy = why("BACKUP", "Operator, Supervisor or Release");
        const restore = async (e) => {
            e.preventDefault();
            restoreProblem.replaceChildren();
            const archive = archivePath.value.trim();
            const target = targetPath.value.trim();
            if (!archive || !target) { restoreProblem.replaceChildren(state("error", "Missing path", "Give the archive and a new empty folder.")); return; }
            const answer = await run(e.submitter || e.target.querySelector('button[type="submit"]'), "Restore this backup into a new folder?", "Verifying the manifest, restoring and running audit verify…", "The backup is restored and verified.", "backup.restore", { archive, target },
                [h("p", {}, "The host checks the manifest signature and every file fingerprint, writes the files into the new folder, runs audit verify on each project and records RESTORE_VERIFIED."),
                 h("p", { class: "tech muted", text: "Method backup.restore · capability BACKUP" })]);
            if (answer && !answer.ok) restoreProblem.replaceChildren(C.errors.panel(answer, { dismiss: () => restoreProblem.replaceChildren() }));
        };
        const purgeProblem = h("div", { "aria-live": "polite" });
        const purgeWhy = why("PURGE", "Release");
        const purge = async (e) => {
            e.preventDefault();
            purgeProblem.replaceChildren();
            const answer = await run(e.submitter || e.currentTarget, "Execute the purge the close act declares?", "Purging the files the act does not retain…", "The purge is carried out.", "purge.execute", { project_id: ctx.pid },
                [h("p", {}, "This keeps the chains, manifests, plans, reports, acts, ledger, archive and signatures, and deletes what the close act lists for purge. The deleted paths and their fingerprints are recorded in PURGE_EXECUTED."),
                 h("p", { class: "tech muted", text: "Method purge.execute · capability PURGE · only after CLOSED and the purge hold" })]);
            if (answer && !answer.ok) purgeProblem.replaceChildren(C.errors.panel(answer, { dismiss: () => purgeProblem.replaceChildren() }));
        };
        const rotateWhy = why("KEY_ROTATE", "Supervisor or Release");
        const rotateProblem = h("div", { "aria-live": "polite" });
        const rotateKey = async (e) => {
            e.preventDefault();
            rotateProblem.replaceChildren();
            const answer = await run(e.currentTarget, "Rotate the project data key?", "Re-encrypting the project files with the new key…", "The data key is rotated.", "key.rotate", { project_id: ctx.pid },
                [h("p", {}, "The host generates a new data key, re-encrypts every encrypted file of the project and records DATA_KEY_ROTATED with the old and new fingerprints."),
                 h("p", { class: "tech muted", text: "Method key.rotate · capability KEY_ROTATE" })]);
            if (answer && !answer.ok) rotateProblem.replaceChildren(C.errors.panel(answer, { dismiss: () => rotateProblem.replaceChildren() }));
        };
        return section("Operations (backup, restore, purge, key rotation)", h("p", { class: "muted", text: "Backup and restore work on the whole data root; the purge executes what this close act declares; key rotation re-encrypts the project's files." }),
            detail("Backup the data root", h("form", { class: "setup-form", onsubmit: createBackup, novalidate: true },
                h("div", { class: "field" }, h("label", { for: "op-backup-output", text: "Archive file to write" }), backupPath),
                backupWhy ? h("p", { class: "why", text: backupWhy }) : null,
                h("div", { class: "actions" }, h("button", { type: "submit", class: "primary", disabled: !!backupWhy, "data-act-button": "", text: "Create the backup" })), backupProblem)),
            detail("Restore a backup into a new folder", h("form", { class: "setup-form", onsubmit: restore, novalidate: true },
                h("div", { class: "field" }, h("label", { for: "op-restore-archive", text: "Backup archive" }),
                    C.files.withPicker(archivePath, { title: "Choose the backup archive", directory: false, label: "backup archive" })),
                h("div", { class: "field" }, h("label", { for: "op-restore-target", text: "New empty folder" }),
                    C.files.withPicker(targetPath, { title: "Choose a new empty folder", directory: true, label: "restore folder" })),
                restoreWhy ? h("p", { class: "why", text: restoreWhy }) : null,
                h("div", { class: "actions" }, h("button", { type: "submit", class: "primary", disabled: !!restoreWhy, "data-act-button": "", text: "Restore and verify" })), restoreProblem)),
            detail("Purge what the close act does not retain", h("div", {},
                h("p", { class: "muted", text: "Kept: " + ((d.retained || []).join("; ") || "—") }),
                h("p", { class: "muted", text: "Purged after the hold: " + ((d.purge_after || []).join("; ") || "—") }),
                purgeWhy ? h("p", { class: "why", text: purgeWhy }) : null,
                h("div", { class: "actions" }, h("button", { type: "button", class: "primary", disabled: !!purgeWhy, "data-act-button": "", onclick: purge, text: "Execute the purge" })), purgeProblem)),
            detail("Rotate the project data key", h("div", {},
                rotateWhy ? h("p", { class: "why", text: rotateWhy }) : null,
                h("div", { class: "actions" }, h("button", { type: "button", disabled: !!rotateWhy, "data-act-button": "", onclick: rotateKey, text: "Rotate the data key" })), rotateProblem)));
    }

    async function closeAct(ctx) {
        const [answer, closingPanel] = await Promise.all([evidence(ctx, "close_act", true), closing(ctx)]);
        if (!answer.ok) {
            return page("Close act", null, answer.kind === "absent"
                ? state("empty", "The project is not closed yet", "The close act is written when a supervisor and the release owner both sign the close.")
                : failure(answer, "The close act"), closingPanel);
        }
        const d = answer.result.document;
        const ledger = d.ledger || {};
        const sign = (list) => (list || []).length ? table([{ label: "Reference", cell: (r) => r.reference }, { label: "Role", cell: (r) => r.role },
            { label: "Document hash", cell: (r) => hash(r.document_hash) }], list) : state("empty", "None attached");
        return page("Close act", "The single signed document that closes the migration. It names every run, every hash a reviewer needs, and what is kept and for how long.",
            closingPanel,
            tiles(Object.entries(d.row_outcomes || {}).map(([k, n]) => ({
                label: "Rows: " + L.plain(k), value: n, tone: k === "LOADED" ? "ok" : "info" }))),
            section("What a reviewer checks", kv([["Audit chain root", d.chain_root], ["Lineage root, legacy → transformed", d.lineage_root_ab],
                ["Lineage root, legacy → transformed → target", d.lineage_root_abv], ["Loss register", d.loss_register], ["Audit archive", d.audit_archive],
                ["Ledger root", ledger.root], ["Ledger, simulated vault (vaultsim)", ledger.prod], ["Ledger, test", ledger.test]])),
            section("Runs named by the act", table([{ label: "Run", cell: (r) => r.run_id }, { label: "State", cell: (r) => badgeCode("", r.state, tone(r.state)) },
                { label: "Run manifest", cell: (r) => hash(r.run_manifest) }], d.runs || [])),
            section("Kept, and purged after the hold", kv([["Kept", (d.retained || []).join("; ")],
                ["Purged after the hold", (d.purge_after || []).join("; ")], ["Purge hold (days)", d.purge_hold_days]])),
            section("External sign-offs", sign(d.external_signoffs)),
            closedOperations(ctx, d),
            detail("Technical detail: design changes applied (" + (d.design_changes || []).length + ")",
                h("ul", { class: "plain" }, (d.design_changes || []).map((x) => h("li", {}, hash(x))))),
            raw("Raw document: close act (" + d.schema + ")", d));
    }

    // ---- Audit trail ----------------------------------------------------

    async function audit(ctx) {
        const answer = await C.api.get("audit.events", { project_id: ctx.pid });
        if (!answer.ok) return page("Audit trail", null, failure(answer, "The audit trail"));
        const events = answer.result.events || [];
        return page("Audit trail", "Every act on this study, in order. Each entry carries the hash of the one before it, so an entry cannot be changed or removed without breaking the chain.",
            table([{ label: "#", num: true, cell: (e) => e.seq }, { label: "When", class: "nowrap", cell: (e) => when(e.ts_unix_ms) },
                { label: "What", cell: (e) => codeLabel(e.kind) },
                { label: "Gate", cell: (e) => [h("span", { text: L.gate(e.gate) }), e.gate ? [h("span", { class: "tech", text: " " }), h("code", { class: "tech", text: String(e.gate) })] : null] },
                { label: "Who", class: "nowrap", cell: (e) => e.actor ? actor(e.actor) : h("span", { class: "muted", text: "—" }) },
                { label: "Event id", class: "tech", cell: (e) => h("code", { text: e.event_id }) },
                { label: "Previous entry", class: "tech", cell: (e) => hash(e.prev) },
                { label: "Data", class: "tech", cell: (e) => detail("show", h("pre", { class: "raw", text: JSON.stringify(e.data, null, 2) })) }], events),
            h("p", { class: "muted", text: "The engine's command 'crucible audit verify' recomputes the whole chain and its anchors." }));
    }

    // ---- Preconditions (GATE 0) ----------------------------------------

    async function preflight(ctx) {
        const answer = await evidence(ctx, "preflight", true);
        if (!answer.ok) return page("Preconditions", null, failure(answer, "The preconditions check"));
        const d = answer.result.document;
        const toneOf = { PASS: "ok", FAIL: "bad", DEFERRED: "warn" };
        const deferred = (d.assertions || []).filter((a) => a.status === "DEFERRED").length;
        return page("Preconditions", "Before any byte of the legacy study is read, the engine checks the machine it runs on. A failed blocking check stops everything.",
            h("div", { class: "meta-row" }, badgeCode("Result ", d.result, d.result === "PASS" ? "ok" : "warn"),
                badgeCode("Profile ", d.profile, "neutral"),
                h("span", { class: "tech muted", text: "exit code " + d.exit_code + " · scope " + d.scope })),
            deferred ? h("p", { class: "why", text: deferred + " check(s) are marked 'Deferred': they were not evaluated under the profile '" + L.plain(d.profile) + "' and are stated as such, not as passed." }) : null,
            table([{ label: "#", num: true, cell: (a) => a.number },
                { label: "Check", cell: (a) => [h("span", { text: L.pretty(a.name) }), h("span", { class: "tech", text: " " }), h("code", { class: "tech", text: String(a.name) })] },
                { label: "Blocking", cell: (a) => a.blocking ? "Yes" : "No" },
                { label: "Status", cell: (a) => badgeCode("", a.status, toneOf[a.status] || "neutral") },
                { label: "Detail", class: "tech", cell: (a) => a.detail ? h("code", { text: JSON.stringify(a.detail) }) : "" }], d.assertions || []),
            raw("Raw document: preflight (" + d.schema + ")", d));
    }

    // ---- Plan steps (U5) and the data grid (U6) ---------------------------

    // The ordered operations of one mapping, in plain words. The Technical
    // reading shows the operation object itself in mono beside it.
    function opPlain(op) {
        const parts = [L.plain(op.op)];
        if (op.to !== undefined) parts.push("to " + (typeof op.to === "string" ? L.plain(op.to) : JSON.stringify(op.to)));
        if (op.rules !== undefined) parts.push(typeof op.rules === "string" ? op.rules : op.rules.join(", "));
        if (op.table !== undefined) parts.push("table " + op.table);
        if (op.sentinels !== undefined) parts.push("sentinels: " + (typeof op.sentinels === "string" ? op.sentinels : JSON.stringify(op.sentinels)));
        if (op.value !== undefined) {
            const v = op.value && typeof op.value === "object" && Object.prototype.hasOwnProperty.call(op.value, "v") ? op.value.v : op.value;
            parts.push("value " + JSON.stringify(v));
        }
        if (op.separator !== undefined) parts.push("separator " + JSON.stringify(op.separator));
        if (op.side !== undefined) parts.push("side: " + op.side);
        if (op.hyphens !== undefined) parts.push("hyphens: " + op.hyphens.replace(/_/g, " "));
        if (op.factor !== undefined) parts.push("factor " + op.factor);
        return parts.filter(Boolean).join(" · ");
    }


    // ---- Step editor (U5): plan.preview_column and plan.edit_steps --------
    //
    // The ordered operations of one mapping are edited as JSON. Every existing
    // step is one editable JSON object with its `op` label in snake_case (for
    // example {"op":"trim","side":"both"}); Add adds a direct copy
    // {"op":"identity"} that can be edited. Preview asks plan.preview_column for
    // the first rows of the source column with the steps in editing, without
    // saving them (PLAN_PROPOSE + READ_PHI; a locked answer is shown as such).
    // Save as draft asks plan.edit_steps for a new draft plan and its hash
    // (PLAN_PROPOSE) and warns when sign-off 1 covered the previous hash and
    // must be repeated. The editor is shown only to an account that holds
    // PLAN_PROPOSE on a live host.
    function stepsEditor(ctx, mappings) {
        const live = C.app.source.kind === "live";
        const caps = new Set(((C.app.session || {}).capabilities) || []);
        if (!live || !caps.has("PLAN_PROPOSE")) return null;
        const editable = mappings.filter((m) => m.col && m.col.mapping_id);
        if (!editable.length) return null;
        let current = editable[0];
        let rows = [];
        let busy = false;

        const newSummary = () => h("span", { class: "pe-step-plain muted" });
        const newInput = () => {
            const input = h("textarea", { rows: "2", spellcheck: "false", autocomplete: "off", class: "pe-step-json" });
            input.addEventListener("input", syncSummary);
            return input;
        };
        const mappingSelect = h("select", { id: "pe-mapping", "aria-label": "Mapping to edit" },
            editable.map((m) => h("option", { value: m.col.mapping_id,
                text: m.col.mapping_id + " · " + L.pair(m.pair) + " · " + (m.col.source || []).join(" + ") + " → " + (m.col.target || "—") })));
        const list = h("div", { class: "pe-steps" });
        const result = h("div", { class: "pe-result", "aria-live": "polite" });
        const addButton = h("button", { type: "button", text: "Add a step" });
        const previewButton = h("button", { type: "button", text: "Preview" });
        const saveButton = h("button", { type: "button", class: "primary", text: "Save as draft" });

        const syncSummary = () => {
            for (const row of rows) {
                let text = "JSON is not valid";
                try {
                    const parsed = JSON.parse(row.input.value);
                    text = (parsed && typeof parsed === "object" && !Array.isArray(parsed) && typeof parsed.op === "string" && parsed.op.trim())
                        ? opPlain(parsed) : "Needs an \"op\" string (for example {\"op\":\"identity\"})";
                } catch (_) { text = "JSON is not valid"; }
                row.summary.textContent = text;
            }
        };
        const paint = () => {
            if (!rows.length) {
                list.replaceChildren(state("empty", "No step: direct copy", "This mapping copies the column as it is. Add a step to change it."));
                return;
            }
            list.replaceChildren(...rows.map((row, index) => {
                row.input.id = "pe-step-" + index;
                row.input.setAttribute("aria-label", "Step " + (index + 1) + " as JSON");
                return h("div", { class: "pe-step" },
                    h("div", { class: "pe-step-head" },
                        h("span", { class: "pe-step-number", text: "Step " + (index + 1) }),
                        row.summary,
                        h("span", { class: "spacer" }),
                        h("button", { type: "button", disabled: index === 0, title: "Move this step up", text: "Up", onclick: () => move(index, -1) }),
                        h("button", { type: "button", disabled: index === rows.length - 1, title: "Move this step down", text: "Down", onclick: () => move(index, 1) }),
                        h("button", { type: "button", title: "Remove this step", text: "Remove", onclick: () => { rows.splice(index, 1); syncSummary(); paint(); } })),
                    row.input);
            }));
        };
        const move = (index, delta) => {
            const other = index + delta;
            if (other < 0 || other >= rows.length) return;
            const tmp = rows[index];
            rows[index] = rows[other];
            rows[other] = tmp;
            paint();
        };
        const setMapping = (m) => {
            current = m;
            rows = (m.col.ops || []).map((op) => {
                const input = newInput();
                input.value = JSON.stringify(op);
                return { input, summary: newSummary() };
            });
            result.replaceChildren();
            syncSummary();
            paint();
        };
        const readAll = () => {
            const out = [];
            for (let i = 0; i < rows.length; i += 1) {
                let parsed;
                try { parsed = JSON.parse(rows[i].input.value.trim()); }
                catch (err) { return { error: "Step " + (i + 1) + " is not valid JSON: " + err.message }; }
                if (!parsed || typeof parsed !== "object" || Array.isArray(parsed) || typeof parsed.op !== "string" || !parsed.op.trim()) {
                    return { error: "Step " + (i + 1) + " must be a JSON object with an \"op\" string, for example {\"op\":\"identity\"}." };
                }
                out.push(parsed);
            }
            return { steps: out };
        };
        const showRefusal = (answer, method, title) => {
            if (answer.kind === "locked") {
                result.replaceChildren(state("locked", title, answer.message));
            } else if (answer.kind === "absent") {
                result.replaceChildren(state("absent", "needs host method " + method, answer.message));
            } else {
                result.replaceChildren(C.errors && C.errors.panel
                    ? C.errors.panel(answer, { dismiss: () => result.replaceChildren() })
                    : failure(answer, method));
            }
        };
        const runPreview = async () => {
            if (busy) return;
            const parsed = readAll();
            if (parsed.error) { result.replaceChildren(state("error", "The steps cannot be read", parsed.error)); return; }
            busy = true;
            previewButton.disabled = true;
            saveButton.disabled = true;
            result.replaceChildren();
            let answer;
            try {
                answer = await C.api.call("plan.preview_column", {
                    project_id: ctx.pid, run_id: ctx.rid,
                    mapping_id: current.col.mapping_id, steps: parsed.steps, limit: 20,
                });
            } catch (err) {
                answer = { ok: false, kind: "error", message: String((err && err.message) || err) };
            }
            busy = false;
            previewButton.disabled = false;
            saveButton.disabled = false;
            if (!answer.ok) { showRefusal(answer, "plan.preview_column", "You cannot see the column values"); return; }
            const d = answer.result || {};
            const previewRows = Array.isArray(d.rows) ? d.rows : [];
            const coverage = d.coverage && typeof d.coverage === "object" ? d.coverage : {};
            const byFlag = coverage.by_flag && typeof coverage.by_flag === "object" ? coverage.by_flag : {};
            const flagKeys = Object.keys(byFlag).filter((k) => Number(byFlag[k]));
            const source = Array.isArray(d.source) && d.source.length ? d.source : (current.col.source || []);
            result.replaceChildren(
                h("h3", { class: "pe-result-title", text: "Preview of " + (d.mapping_id || current.col.mapping_id) + ": " + source.join(" + ") + " → " + (d.target || current.col.target || "—") }),
                coverage.rows !== undefined ? tiles([
                    { label: "Rows in the column", value: coverage.rows },
                    { label: "Read as they are", value: coverage.ok, tone: Number(coverage.flagged) ? "neutral" : "ok" },
                    { label: "Flagged rows", value: coverage.flagged, tone: Number(coverage.flagged) ? "warn" : "ok" },
                ]) : null,
                flagKeys.length ? h("p", { class: "muted", text: "Flags: " + flagKeys.map((k) => L.plain(k) + " " + fmt(byFlag[k])).join(" · ") }) : null,
                previewRows.length
                    ? table([
                        { label: "Address", cell: (r) => h("code", { text: r.address || "—" }) },
                        { label: "RAW", cell: (r) => (Array.isArray(r.raw) && r.raw.length
                            ? h("span", { class: "grid-values", text: r.raw.join(" · ") }) : h("span", { class: "muted", text: "—" })) },
                        { label: "Result", cell: (r) => (r.result === null || r.result === undefined
                            ? h("span", { class: "muted", text: "—" }) : h("span", { class: "grid-values", text: String(r.result) })) },
                        { label: "Flags", cell: (r) => (Array.isArray(r.flags) && r.flags.length
                            ? h("span", {}, r.flags.flatMap((c, i) => [i ? ", " : null, codeLabel(c)]))
                            : h("span", { class: "muted", text: "—" })) },
                    ], previewRows)
                    : state("empty", "No rows in the preview", "The column has no legacy rows to preview."),
                h("p", { class: "tech muted", text: "Method plan.preview_column · PLAN_PROPOSE + READ_PHI · preview only: the steps are not saved and the plan hash does not change." }));
        };
        const runSave = async (button) => {
            if (busy) return;
            const parsed = readAll();
            if (parsed.error) { result.replaceChildren(state("error", "The steps cannot be read", parsed.error)); return; }
            result.replaceChildren();
            const answer = await C.actions.act({
                title: "Save these steps as a draft plan?",
                working: "Saving the draft plan…",
                done: "The draft plan is saved.",
                button,
                lines: [
                    "The engine host writes a new draft plan with the " + fmt(parsed.steps.length) + " step(s) of mapping " + current.col.mapping_id + " and recomputes the plan hash. Every other mapping keeps its steps.",
                    "Steps can change only while the plan is not signed (stage PLANNED). The mapping goes back to review, so sign-off 1 asks for its evidence again; a re-plan keeps the edit.",
                    h("p", { class: "tech muted", text: "Method plan.edit_steps · capability PLAN_PROPOSE" }),
                ],
                method: "plan.edit_steps",
                params: { project_id: ctx.pid, run_id: ctx.rid, mapping_id: current.col.mapping_id, steps: parsed.steps },
            });
            if (answer === null) return;
            if (!answer.ok) { showRefusal(answer, "plan.edit_steps", "You cannot change the steps of the plan"); return; }
            const d = answer.result || {};
            const invalidated = d.signoff1_invalidated === true;
            result.replaceChildren(
                h("h3", { class: "pe-result-title", text: "Draft saved for " + (d.mapping_id || current.col.mapping_id) }),
                invalidated ? h("p", { class: "why", text: "Sign-off 1 no longer covers the plan: it was signed over the previous plan hash. A Supervisor must sign the plan again before the run moves on." }) : null,
                kv([
                    ["Mapping", d.mapping_id || current.col.mapping_id],
                    ["Status", d.status || "DRAFT"],
                    ["Previous plan hash", d.previous_plan_hash || null],
                    ["New plan hash", d.plan_hash || null],
                    ["Steps saved", Array.isArray(d.steps) ? fmt(d.steps.length) : fmt(parsed.steps.length)],
                    ["Sign-off 1 invalidated", invalidated ? "Yes — sign-off 1 must be repeated" : "No"],
                ]),
                h("div", { class: "actions" }, h("button", { type: "button", text: "Reload the plan", onclick: () => refreshView() })),
                h("p", { class: "tech muted", text: "Method plan.edit_steps · PLAN_PROPOSE · status " + (d.status || "DRAFT") }));
        };

        mappingSelect.addEventListener("change", () => {
            const found = editable.find((m) => m.col.mapping_id === mappingSelect.value);
            if (found) setMapping(found);
        });
        addButton.addEventListener("click", () => {
            const input = newInput();
            input.value = JSON.stringify({ op: "identity" });
            rows.push({ input, summary: newSummary() });
            syncSummary();
            paint();
            input.focus();
        });
        previewButton.addEventListener("click", runPreview);
        saveButton.addEventListener("click", () => runSave(saveButton));
        setMapping(current);

        return h("div", { class: "pe-editor" },
            h("div", { class: "toolbar pe-mapping-row" },
                h("label", { for: "pe-mapping", text: "Mapping" }), mappingSelect,
                h("span", { class: "spacer" }),
                addButton, previewButton, saveButton),
            h("p", { class: "muted", text: "Edit the ordered steps of one mapping as JSON: every step is one object whose \"op\" names the operation in snake_case, for example {\"op\":\"trim\",\"side\":\"both\"}. Up and Down change the order, Remove deletes a step, and Add a step adds a direct copy {\"op\":\"identity\"} that you can edit. Preview shows the first rows of the source column with these steps, without saving them. Save as draft writes the new steps into a draft plan and changes the plan hash; after sign-off 1 the plan must be signed again." }),
            list,
            result);
    }

    async function steps(ctx) {
        const [planAnswer, stAnswer, eventsAnswer] = await Promise.all([
            evidence(ctx, "plan"),
            C.api.get("run.state", { project_id: ctx.pid, run_id: ctx.rid }),
            C.api.get("audit.events", { project_id: ctx.pid }),
        ]);
        if (!planAnswer.ok) {
            return page("Plan steps", "The ordered operations of the mapping plan, each with its state and its proofs.",
                planAnswer.kind === "absent" && planAnswer.missing
                    ? state("empty", "No mapping plan yet", "The steps appear when the engine proposes the plan (GATE 2).")
                    : failure(planAnswer, "The mapping plan"));
        }
        const doc = planAnswer.result.document;
        const st = stAnswer.ok ? stAnswer.result : null;
        const events = eventsAnswer.ok ? eventsAnswer.result.events || [] : [];
        const mappings = [];
        for (const object of doc.objects || []) {
            for (const pair of object.pairs || []) {
                for (const col of pair.columns || []) mappings.push({ target: object.target, pair: pair.pair || object.target, col });
            }
        }
        const stepCount = mappings.reduce((sum, m) => sum + Math.max((m.col.ops || []).length, 1), 0);
        const flagged = mappings.filter((m) => m.col.status === "NEEDS_REVIEW");
        const filter = h("select", { id: "steps-filter", "aria-label": "Filter the plan steps" },
            h("option", { value: "all", text: "All steps (" + mappings.length + " mappings)" }),
            h("option", { value: "review", text: "Flagged for a person (" + flagged.length + ")" }));
        const holder = h("div");
        const pager = h("div", { class: "steps-pager" });
        const PAGE = 15;
        let pageIndex = 0;
        const opList = (ops) => ops.length
            ? h("ol", { class: "ops plan-ops" }, ops.map((op) => h("li", {}, h("span", { text: opPlain(op) }), h("span", { class: "tech" }, " "), h("code", { class: "tech", text: opText(op) }))))
            : h("span", { class: "muted", text: "Direct copy: no operation" });
        const rowFor = (m, i) => {
            const proof = [
                h("div", {}, "Conformance ", h("strong", { text: fmt(m.col.expected_conformance_bp) + " bp" }),
                    m.col.score_bp !== undefined ? h("span", {}, " · score ", h("strong", { text: fmt(m.col.score_bp) + " bp" })) : null,
                    m.col.margin_bp !== undefined ? h("span", {}, " · margin ", h("strong", { text: fmt(m.col.margin_bp) + " bp" })) : null),
                h("div", { class: "tech muted", text: "mapping " + (m.col.mapping_id || "—") + (m.col.template && m.col.template.entry ? " · template " + m.col.template.entry : "") }),
                h("div", {}, "Evidence ", hash(m.col.evidence_hash)),
                (m.col.lossy || []).length ? h("div", { class: "muted", text: "May lose: " + m.col.lossy.map((x) => x.loses + " (" + x.op + ")").join("; ") }) : null,
            ];
            return h("tr", {},
                h("td", { class: "num", text: fmt(i + 1) }),
                h("td", {}, h("span", { text: L.pair(m.pair) }), h("br"), h("code", { text: m.col.target || "—" })),
                h("td", {}, h("code", { text: (m.col.source || []).join(" + ") || "—" })),
                h("td", {}, opList(m.col.ops || [])),
                h("td", {}, badgeCode("", m.col.status, m.col.status === "AUTO_APPROVED" ? "ok" : "warn")),
                h("td", {}, proof));
        };
        const draw = () => {
            const show = filter.value === "review" ? flagged : mappings;
            if (!show.length) {
                pager.replaceChildren();
                holder.replaceChildren(state("empty", "No step flagged for a person", "Every mapping of this plan is approved by the template or already decided."));
                return;
            }
            const pages = Math.max(1, Math.ceil(show.length / PAGE));
            if (pageIndex >= pages) pageIndex = pages - 1;
            const from = pageIndex * PAGE;
            const pageRows = show.slice(from, from + PAGE);
            holder.replaceChildren(h("div", { class: "table-wrap plan-steps-wrap" }, h("table", { class: "grid plan-steps" },
                h("caption", { class: "sr-only", text: "Ordered steps of the mapping plan with status and proofs" }),
                h("thead", {}, h("tr", {},
                    h("th", { scope: "col", class: "num", text: "#" }),
                    h("th", { scope: "col", text: "Form and target item" }),
                    h("th", { scope: "col", text: "Legacy column(s)" }),
                    h("th", { scope: "col", text: "Ordered steps" }),
                    h("th", { scope: "col", text: "Status" }),
                    h("th", { scope: "col", text: "Proofs" }))),
                h("tbody", {}, pageRows.map((m) => rowFor(m, mappings.indexOf(m)))))));
            pager.replaceChildren(
                h("button", { type: "button", disabled: pageIndex === 0, text: "← Previous", onclick: () => { if (pageIndex > 0) { pageIndex -= 1; draw(); } } }),
                h("span", { class: "muted", role: "status", text: "Mappings " + fmt(from + 1) + "–" + fmt(Math.min(show.length, from + PAGE)) + " of " + fmt(show.length) }),
                h("button", { type: "button", disabled: pageIndex >= pages - 1, text: "Next →", onclick: () => { if (pageIndex < pages - 1) { pageIndex += 1; draw(); } } }));
        };
        filter.addEventListener("change", () => { pageIndex = 0; draw(); });
        draw();
        const eventRows = [];
        for (const source of doc.event_sources || []) {
            for (const [label, field] of [["Visit event", "event"], ["Visit date", "event_date"], ["Visit group", "event_group"]]) {
                const part = source[field];
                if (!part) continue;
                eventRows.push(h("tr", {},
                    h("td", { text: label }),
                    h("td", {}, h("code", { text: (part.source || []).join(" + ") || "—" })),
                    h("td", {}, opList(part.ops || [])),
                    h("td", {}, badge("From the legacy visit rows", "neutral"))));
            }
        }
        const editBlocked = C.app.source.kind === "recorded" ? "This is a recorded run: it can be read, not changed." : null;
        return page("Plan steps", "The ordered operations of the mapping plan, one mapping after another, each with its state and its proofs. The order and the operations are part of the plan hash.",
            tiles([
                { label: "Plan version", value: doc.plan_version },
                { label: "Target mappings", value: mappings.length },
                { label: "Ordered steps", value: stepCount },
                { label: "Flagged for a person", value: flagged.length, tone: flagged.length ? "warn" : "ok" },
            ]),
            section("Steps", h("div", { class: "toolbar" }, h("label", { for: "steps-filter", text: "Show" }), filter), holder, pager),
            eventRows.length ? section("Visit events and dates", h("div", { class: "table-wrap" }, h("table", { class: "grid" },
                h("thead", {}, h("tr", {},
                    h("th", { scope: "col", text: "Field" }), h("th", { scope: "col", text: "Legacy column(s)" }),
                    h("th", { scope: "col", text: "Ordered steps" }), h("th", { scope: "col", text: "Status" }))),
                h("tbody", {}, eventRows)))) : null,
            section("Editing these steps",
                editBlocked ? h("p", { class: "why", text: editBlocked }) : null,
                stepsEditor(ctx, mappings),
                designChangesCard(ctx, st, events),
                h("p", {}, "To change what a step does without editing the operations, record a decision (policy, amendment, row or column) or approve a design change: ",
                    link(runHref(ctx, "decisions"), "open the decisions editor →"))),
            detail("Technical detail: plan and proof sources",
                kv([["Plan", (doc.plan_id || "—") + " version " + (doc.plan_version === undefined ? "—" : doc.plan_version)],
                    ["Plan hash", ((st && st.artifacts && st.artifacts.PLANNED || {}).digests || {}).plan_hash || null],
                    ["Evidence document", "evidence.get name plan"], ["Operations vocabulary", "docs/21 §4; order is part of plan_hash"],
                    ["Step methods", "plan.edit_steps (PLAN_PROPOSE: saves a draft plan and its hash), plan.preview_column (PLAN_PROPOSE + READ_PHI: up to 20 rows of RAW → result with flags, not saved; docs/20 §7.2.3)"],
                    ["Decisions editor", "policy.decide, amendment.apply, row.decide, column.decide, sponsor.signoff, plan.declare"],
                    ["Design change methods", "design_change.approve, design_change.apply"]])));
    }

    // ---- Data grid (U6): grid.page ----------------------------------------

    // One page of the grid of a pair: the outcome of every legacy row (as the
    // close act computes it), the reason codes and defects of a held row, the
    // RAW values the transform read and the values written to the target
    // (grid.page). The answer carries cell values, so the host needs BOARD and
    // READ_PHI and records CELL_VALUE_VIEWED coalesced per range (H-211). A run
    // without GATE 3 answers PRECONDITION_FAILED.
    const GRID_OUTCOMES = ["LOADED", "PENDING", "NO_INFORMATION", "SPONSOR_DECLINED"];
    const GRID_OUTCOME_TONE = { LOADED: "ok", PENDING: "warn", NO_INFORMATION: "info", SPONSOR_DECLINED: "info" };
    // RowOutcome in plain words. LOADED is also the name of a run stage ("Load
    // package written") in the shared dictionary, so the row outcome is worded
    // here; the other three match the dictionary.
    const GRID_OUTCOME_TEXT = {
        LOADED: "Loaded into the target",
        PENDING: "Waiting for a person to decide",
        NO_INFORMATION: "No information to carry",
        SPONSOR_DECLINED: "Declined by the sponsor",
    };
    const gridOutcomeText = (code) => GRID_OUTCOME_TEXT[code] || L.plain(code);
    const gridOutcomeBadge = (code) => {
        const outcome = String(code || "");
        return h("span", { class: "badge", dataset: { tone: GRID_OUTCOME_TONE[outcome] || "neutral" } },
            h("span", { text: gridOutcomeText(outcome) }), h("span", { class: "tech", text: " " }),
            h("code", { class: "tech", text: outcome }));
    };
    const gridCodes = (answer) => [answer.reason_code, answer.reason, answer.message, answer.detail]
        .filter((part) => part !== null && part !== undefined && part !== "")
        .map((part) => String(part).toUpperCase());

    function gridValuesCell(pairs) {
        if (!pairs.length) return h("span", { class: "muted", text: "—" });
        return h("span", { class: "grid-values", text: pairs.join(", ") });
    }

    function gridRawCell(row) {
        const raw = row.raw || {};
        const letters = Object.keys(raw).sort();
        if (letters.length) {
            return gridValuesCell(letters.map((letter) => letter + "=" + raw[letter]));
        }
        const defects = Array.isArray(row.defects) ? row.defects : [];
        const children = [];
        if (row.raw_digest) {
            children.push(h("span", { class: "muted grid-held" }, "held — RAW digest ", hash(row.raw_digest)));
        } else if (defects.length || row.outcome === "PENDING") {
            children.push(h("span", { class: "muted grid-held", text: "held — no RAW value kept" }));
        }
        if (defects.length) {
            children.push(h("ul", { class: "grid-defects" }, defects.map((d) => h("li", {},
                h("code", { text: d.column || "—" }), " → ", h("code", { text: d.target || "—" }), ": ", codeLabel(d.reason)))));
        }
        if (!children.length) return h("span", { class: "muted", text: "—" });
        return h("div", { class: "grid-held-block" }, children);
    }

    function gridLoadedCell(row) {
        const loaded = Array.isArray(row.loaded) ? row.loaded : [];
        const parts = [];
        for (const entry of loaded) {
            const items = (entry && entry.items) || {};
            const names = Object.keys(items);
            if (names.length) {
                parts.push(names.map((item) => item + "=" + items[item]).join(", "));
            }
        }
        return gridValuesCell(parts);
    }

    function gridRow(row, pairName) {
        const outcome = String(row.outcome || "");
        const reasons = Array.isArray(row.reason_codes) ? row.reason_codes : [];
        return h("tr", { dataset: { row: String(row.row_ordinal) } },
            h("td", {}, h("span", { text: L.pair(pairName || "") })),
            h("td", {}, gridOutcomeBadge(outcome)),
            h("td", {}, reasons.length
                ? h("span", {}, reasons.flatMap((c, i) => [i ? ", " : null, codeLabel(c)]))
                : h("span", { class: "muted", text: "—" })),
            h("td", {}, h("code", { text: row.address || "—" })),
            h("td", {}, gridRawCell(row)),
            h("td", {}, gridLoadedCell(row)));
    }

    async function dataGrid(ctx) {
        const DEFAULT_LIMIT = 25;
        const PAGE_LIMITS = [25, 50, 100];
        const req = { pair: "", outcome: "all", reason: "all", limit: DEFAULT_LIMIT, cursor: 0 };
        let last = null;
        let serial = 0;

        const [closeAnswer, lossAnswer, stAnswer, firstAnswer] = await Promise.all([
            evidence(ctx, "close_act", true),
            evidence(ctx, "loss_register", true),
            C.api.get("run.state", { project_id: ctx.pid, run_id: ctx.rid }),
            C.api.get("grid.page", { project_id: ctx.pid, run_id: ctx.rid, limit: DEFAULT_LIMIT }),
        ]);
        const st = stAnswer.ok ? stAnswer.result : null;
        const close = closeAnswer.ok ? closeAnswer.result.document : null;
        const final = close ? close.final_row_status : null;
        const loss = lossAnswer.ok ? lossAnswer.result.document : null;
        const byReason = (loss && loss.totals && loss.totals.by_reason_code) || {};
        const knownReasons = Object.keys(byReason).filter((key) => Number(byReason[key]));

        const pairSelect = h("select", { id: "grid-pair", "aria-label": "Pair or form" });
        const outcomeSelect = h("select", { id: "grid-outcome", "aria-label": "Filter by outcome" },
            h("option", { value: "all", text: "All outcomes" }),
            GRID_OUTCOMES.map((key) => h("option", { value: key, text: gridOutcomeText(key) })));
        const reasonSelect = h("select", { id: "grid-reason", "aria-label": "Filter by reason code" },
            h("option", { value: "all", text: "All reason codes" }));
        const pageSize = h("select", { id: "grid-page-size", "aria-label": "Rows per page" },
            PAGE_LIMITS.map((n) => h("option", { value: String(n), text: n + " rows" })));
        const rowJump = h("input", {
            type: "number", id: "grid-row", min: "1", step: "1", placeholder: "Row",
            title: "The page starts at this row (the cursor is its position)", "aria-label": "Go to row",
        });
        const prevButton = h("button", { type: "button", text: "Previous" });
        const nextButton = h("button", { type: "button", text: "Next" });
        const count = h("p", { class: "muted grid-count", role: "status" });
        const holder = h("div", { class: "data-grid-rows" });

        const controls = [pairSelect, outcomeSelect, reasonSelect, pageSize, rowJump, prevButton, nextButton];
        const enable = (on) => { for (const el of controls) el.disabled = !on; };
        enable(false);

        const reasonOption = (code) => {
            if (!code) return;
            if (![...reasonSelect.options].some((o) => o.value === code)) {
                reasonSelect.append(h("option", { value: code, text: L.plain(code) }));
            }
        };
        for (const code of knownReasons) reasonOption(code);

        const draw = (answer) => {
            if (!answer.ok) {
                last = null;
                count.textContent = "";
                enable(false);
                const codes = gridCodes(answer);
                if (answer.kind === "locked") {
                    holder.replaceChildren(state("locked", "You cannot see the cell values",
                        answer.message || "Reading the RAW and loaded values of the rows needs the BOARD and READ_PHI capabilities of your account."));
                } else if (codes.some((c) => c.includes("PRECONDITION_FAILED"))) {
                    holder.replaceChildren(state("empty", "No transformed rows yet",
                        "The row grid appears after GATE 3 transforms the run. Nothing has been transformed in this run yet."));
                } else {
                    holder.replaceChildren(failure(answer, "The data grid"));
                }
                return;
            }
            const r = answer.result || {};
            last = r;
            const pairs = Array.isArray(r.pairs) ? r.pairs : (r.pair ? [r.pair] : []);
            pairSelect.replaceChildren(...pairs.map((name) => h("option", { value: name, text: L.pair(name) })));
            if (r.pair) { req.pair = r.pair; pairSelect.value = r.pair; }
            const rows = Array.isArray(r.rows) ? r.rows : [];
            for (const row of rows) for (const code of (Array.isArray(row.reason_codes) ? row.reason_codes : [])) reasonOption(code);
            if (req.reason !== "all") reasonOption(req.reason);
            reasonSelect.value = req.reason;
            outcomeSelect.value = req.outcome;
            pageSize.value = String(req.limit);
            enable(true);
            prevButton.dataset.cursor = r.prev_cursor === null || r.prev_cursor === undefined ? "" : String(r.prev_cursor);
            nextButton.dataset.cursor = r.next_cursor === null || r.next_cursor === undefined ? "" : String(r.next_cursor);
            prevButton.disabled = prevButton.dataset.cursor === "";
            nextButton.disabled = nextButton.dataset.cursor === "";
            const total = Number(r.total || 0);
            const offset = Number(r.offset || 0);
            const counts = r.counts || {};
            const breakdown = Object.keys(counts).filter((k) => Number(counts[k]))
                .map((k) => gridOutcomeText(k) + " " + fmt(counts[k])).join(" · ");
            count.textContent = (total
                ? "Rows " + fmt(offset + 1) + "–" + fmt(offset + rows.length) + " of " + fmt(total)
                : "No rows")
                + (r.pair ? " · " + L.pair(r.pair) : "")
                + (breakdown ? " · " + breakdown : "")
                + (req.reason !== "all" ? " · filtered by " + L.plain(req.reason) : "");
            if (!rows.length) {
                holder.replaceChildren(state("empty", "No rows match these filters",
                    total === 0 ? "No legacy row of this pair has the selected outcome and reason code." : "This page has no rows."));
                return;
            }
            holder.replaceChildren(h("div", { class: "table-wrap data-grid-wrap" },
                h("table", { class: "grid data-grid" },
                    h("caption", { class: "sr-only", text: "One page of the data grid: outcome, reason code, address, RAW value and loaded value of each legacy row" }),
                    h("thead", {}, h("tr", {},
                        h("th", { scope: "col", text: "Pair / form" }), h("th", { scope: "col", text: "Outcome" }),
                        h("th", { scope: "col", text: "Reason code" }), h("th", { scope: "col", text: "Address" }),
                        h("th", { scope: "col", text: "RAW value" }), h("th", { scope: "col", text: "Loaded value" }))),
                    h("tbody", {}, rows.map((row) => gridRow(row, r.pair || ""))))));
        };

        const fetchPage = async () => {
            const mine = ++serial;
            holder.setAttribute("aria-busy", "true");
            const params = { project_id: ctx.pid, run_id: ctx.rid, limit: req.limit };
            if (req.pair) params.pair = req.pair;
            if (req.outcome !== "all") params.outcome = req.outcome;
            if (req.reason !== "all") params.reason_code = req.reason;
            if (req.cursor > 0) params.cursor = req.cursor;
            const answer = await C.api.get("grid.page", params);
            if (mine !== serial) return;
            holder.removeAttribute("aria-busy");
            draw(answer);
        };

        const reload = () => { req.cursor = 0; fetchPage(); };
        pairSelect.addEventListener("change", () => { req.pair = pairSelect.value; reload(); });
        outcomeSelect.addEventListener("change", () => { req.outcome = outcomeSelect.value; reload(); });
        reasonSelect.addEventListener("change", () => { req.reason = reasonSelect.value; reload(); });
        pageSize.addEventListener("change", () => {
            const n = Number(pageSize.value);
            req.limit = PAGE_LIMITS.includes(n) ? n : DEFAULT_LIMIT;
            reload();
        });
        const jumpToRow = () => {
            const text = String(rowJump.value === null || rowJump.value === undefined ? "" : rowJump.value).trim();
            if (!text) return;
            const n = Number.parseInt(text, 10);
            if (!Number.isFinite(n)) return;
            const total = last ? Number(last.total || 0) : 0;
            // "Go to row N" asks the host for the page that starts at row N: the
            // cursor is the position of that row (counted from 0).
            req.cursor = Math.max(0, total ? Math.min(n - 1, total - 1) : n - 1);
            fetchPage();
        };
        rowJump.addEventListener("change", jumpToRow);
        rowJump.addEventListener("keydown", (e) => { if (e.key === "Enter") { e.preventDefault(); jumpToRow(); } });
        const moveTo = (button) => {
            const cursor = button.dataset.cursor;
            if (cursor === "" || cursor === undefined) return;
            req.cursor = Number(cursor) || 0;
            fetchPage();
        };
        prevButton.addEventListener("click", () => moveTo(prevButton));
        nextButton.addEventListener("click", () => moveTo(nextButton));

        draw(firstAnswer);

        const pairSection = final
            ? section("Outcomes by pair and form",
                h("p", { class: "muted", text: "Counts the host records for each source-to-target pair in the close act. The row-level RAW and loaded values below come from grid.page." }),
                table([{ label: "Source → target", cell: (r) => L.pair(r.pair) }, { label: "Outcome", cell: (r) => codeLabel(r.k) },
                    { label: "Count", num: true, cell: (r) => fmt(r.n) }],
                    Object.keys(final).flatMap((pair) => Object.keys(final[pair]).filter((k) => Number(final[pair][k])).map((k) => ({ pair, k, n: final[pair][k] })))))
            : section("Outcomes by pair and form",
                state("empty", "No closed run yet", "The per-pair row outcomes are written in the close act; they appear once the project is closed. The rows below come from grid.page."));

        return page("Data grid", "A read-only, paginated view of the outcome of every legacy row, with the RAW value and the value loaded into the target, filtered by pair, outcome and reason code.",
            pairSection,
            section("Rows",
                h("div", { class: "toolbar" },
                    h("label", { for: "grid-pair", text: "Pair" }), pairSelect,
                    h("label", { for: "grid-outcome", text: "Outcome" }), outcomeSelect,
                    h("label", { for: "grid-reason", text: "Reason code" }), reasonSelect,
                    h("label", { for: "grid-page-size", text: "Page size" }), pageSize,
                    h("label", { for: "grid-row", text: "Go to row" }), rowJump,
                    h("span", { class: "spacer" }),
                    prevButton, nextButton),
                count,
                holder),
            detail("Technical detail: the grid and its privacy",
                kv([["Method", "grid.page (docs/20 §7.2.3): one entry per legacy row of a pair in row order"],
                    ["Parameters", "project_id, run_id, pair, outcome, reason_code, cursor (the position of the first row), limit 25, 50 or 100 (at most 100)"],
                    ["Answer", "pair, pairs, total, offset, limit, rows, next_cursor, prev_cursor, counts"],
                    ["Row", "row_ordinal, address, outcome (LOADED, PENDING, NO_INFORMATION, SPONSOR_DECLINED), reason_codes, raw{letter: value}, loaded[{b_id, items}], defects[{column, target, reason}], raw_digest"],
                    ["Held rows", "a held row has no B row: its RAW values are not in B, so it shows its defects and the digest of its RAW cells"],
                    ["Privacy", "BOARD + READ_PHI: the answer carries cell values; every page with rows records CELL_VALUE_VIEWED (pair, row range, layer A_RAW+B), coalesced per actor, run, pair and range (H-211)"],
                    ["Before GATE 3", "the host answers PRECONDITION_FAILED: the run has no transformed rows yet"],
                    ["Outcomes and reason codes", "evidence.get name close_act (final_row_status) and loss_register (reason codes); the per-row outcome is row_outcome::outcomes_of, as the close act"],
                    ["Run stage", st ? st.stage : "—"]])));
    }

    C.views = { portfolio, overview, step: stepView, steps, plan, decisions, signoffs, outcome, grid: dataGrid, loss, close: closeAct, audit, preflight, page, section };
})(window.CRUCIBLE);
