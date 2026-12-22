// The shell of the interface: where the answers come from, which screen is
// shown, and the two ways of reading it.
//
// Guided     plain words, the next thing to do, the technical detail folded.
// Technical  the same screens with every id, hash and raw document open.
//
// The interface holds no state of the study: every figure on a screen is an
// answer of the engine host, and no value of a cell is ever shown here.

"use strict";

(function (C) {
    const { h, hash, state, failure, table, badge } = C.dom;
    const $ = (id) => document.getElementById(id);

    C.app = { source: null, session: null, mode: "guided", lastCtx: null, busy: false, job: null, failures: new Map() };

    // ---- Long acts: one persistent band, one pressed button ---------------

    function mmss(ms) {
        const total = Math.max(0, Math.floor(ms / 1000));
        const minutes = String(Math.floor(total / 60)).padStart(2, "0");
        const seconds = String(total % 60).padStart(2, "0");
        return minutes + ":" + seconds;
    }

    function startBusy(name, button) {
        if (C.app.busy) return null;
        C.app.busy = true;
        const main = $("main");
        if (main) main.setAttribute("aria-busy", "true");
        let restoreText = null;
        if (button && button.isConnected) {
            restoreText = button.textContent;
            button.disabled = true;
            button.setAttribute("aria-busy", "true");
            button.dataset.busyWorking = "1";
            button.replaceChildren(h("span", { class: "spinner", "aria-hidden": "true" }), "Working…");
        }
        for (const el of document.querySelectorAll("[data-act-button]")) {
            if (el === button || el.disabled) continue;
            el.disabled = true;
            el.dataset.busyLocked = "1";
        }
        const band = $("work-band");
        const label = $("work-label");
        const timer = $("work-timer");
        if (label) label.textContent = name || "Working";
        if (timer) timer.textContent = "00:00";
        if (band) band.hidden = false;
        const startedAt = Date.now();
        const tick = () => { if (timer) timer.textContent = mmss(Date.now() - startedAt); };
        tick();
        C.app.job = {
            startedAt, button, restoreText,
            timerId: setInterval(tick, 250),
        };
        return C.app.job;
    }

    function stopBusy() {
        const job = C.app.job;
        if (job && job.timerId) clearInterval(job.timerId);
        if (job && job.button && job.button.isConnected) {
            job.button.disabled = false;
            job.button.removeAttribute("aria-busy");
            delete job.button.dataset.busyWorking;
            if (job.restoreText !== null) job.button.textContent = job.restoreText;
        }
        for (const el of document.querySelectorAll("[data-busy-locked]")) {
            delete el.dataset.busyLocked;
            if (el.isConnected) el.disabled = false;
        }
        C.app.busy = false;
        C.app.job = null;
        const main = $("main");
        if (main) main.removeAttribute("aria-busy");
        const band = $("work-band");
        if (band) band.hidden = true;
        const timer = $("work-timer");
        if (timer) timer.textContent = "00:00";
    }

    // Called after every route paint: a repaint during a long act must not
    // drop the band or re-enable the acts of the screen underneath it.
    function syncBusy() {
        if (!C.app.busy) return;
        const main = $("main");
        if (main) main.setAttribute("aria-busy", "true");
        for (const el of document.querySelectorAll("[data-act-button]")) {
            if (el.disabled) continue;
            el.disabled = true;
            el.dataset.busyLocked = "1";
        }
    }

    // ---- Answers ---------------------------------------------------------

    const cache = new Map();
    // The name of the last method asked of the host is kept on window so a
    // harness (or the console) can see what a screen was waiting for when a
    // wait times out. window.__lastHostMethod is set on every call.
    C.api = {
        async get(method, params) {
            window.__lastHostMethod = method;
            const key = method + "|" + JSON.stringify(params || {});
            if (C.app.source.kind === "recorded" && cache.has(key)) return cache.get(key);
            const answer = await C.app.source.call(method, params || {});
            if (C.app.source.kind === "recorded") cache.set(key, answer);
            return answer;
        },
        call: (method, params) => {
            window.__lastHostMethod = method;
            return C.app.source.call(method, params || {});
        },
    };

    // ---- Acts that change something: always confirmed, always explained --

    const CUTOVER_FIELDS = [
        ["freeze_declared_by", "Who declared the source frozen", "text", true],
        ["freeze_reference", "Change reference of the freeze", "text", true],
        ["window_from", "Load window, from (ISO 8601)", "text", true],
        ["window_to", "Load window, to (ISO 8601)", "text", true],
        ["measured_records_per_hour", "Measured load rate (records per hour)", "number", false],
        ["measured_api_hours", "Measured API hours", "text", false],
        ["access_control", "Access control on the target during the load", "text", false],
        ["rollback_criteria", "Rollback criteria", "text", false],
    ];

    function confirmAct(title, lines, fields) {
        return new Promise((resolve) => {
            const dialog = $("confirm");
            const inputs = (fields || []).map(([name, label, type, required]) => {
                const input = h("input", { type, id: "f-" + name, name, required, autocomplete: "off" });
                return h("div", { class: "field" }, h("label", { for: "f-" + name, text: label + (required ? "" : " (optional)") }), input);
            });
            const go = fields ? h("fieldset", { class: "field check" },
                h("legend", { text: "Decision" }),
                h("label", { class: "choice" }, h("input", { type: "radio", name: "go", value: "GO", checked: true }),
                    " GO — record the cutover and allow GATE 5 to write the load package"),
                h("label", { class: "choice" }, h("input", { type: "radio", name: "go", value: "NO_GO" }),
                    " NO-GO — record the decision and stop before the load")) : null;
            const form = h("form", { method: "dialog" },
                h("h2", { text: title }),
                lines.map((line) => line instanceof Node ? line : h("p", { text: line })),
                inputs, go,
                h("p", { class: "why", text: "This act is recorded in the audit trail under your Windows account and cannot be undone." }),
                h("div", { class: "actions" },
                    h("button", { type: "button", text: "Cancel", onclick: () => { dialog.close(); resolve(null); } }),
                    h("button", { type: "submit", class: "primary", text: "Confirm" })));
            form.addEventListener("submit", (e) => {
                e.preventDefault();
                const values = {};
                for (const [name, , type] of fields || []) {
                    const v = form.elements[name].value.trim();
                    if (v) values[name] = type === "number" ? Number(v) : v;
                }
                if (fields) {
                    const choice = form.querySelector('input[name="go"]:checked');
                    values.go = !!choice && choice.value === "GO";
                }
                dialog.close();
                resolve(values);
            });
            dialog.replaceChildren(form);
            dialog.showModal();
        });
    }

    C.actions = {
        // One act outside the twelve steps of a run (setting a study up):
        // explained, confirmed, performed, and its answer handed back.
        // Returns null when the person cancels.
        async act(spec) {
            if (C.app.busy) return null;
            const values = await confirmAct(spec.title, spec.lines, null);
            if (values === null) return null;
            if (C.app.busy) return null;
            const name = spec.name || String(spec.title || "").replace(/\?+$/, "");
            startBusy(name, spec.button || null);
            let answer;
            try {
                answer = await C.api.call(spec.method, spec.params);
            } catch (err) {
                answer = { ok: false, kind: "error", message: String((err && err.message) || err) };
            }
            stopBusy();
            if (answer.ok) toast(spec.done, "ok");
            return answer;
        },
        async perform(ctx, st, step, button) {
            if (C.app.busy) return;
            const params = { project_id: ctx.pid, run_id: ctx.rid };
            const lines = [step.plain];
            if (step.signs === "plan_hash") {
                params.plan_hash = ((st.artifacts.PLANNED || {}).digests || {}).plan_hash;
                lines.push(h("p", {}, "You sign the plan with hash ", hash(params.plan_hash), ". ",
                    h("a", { href: "#/p/" + ctx.pid + "/" + ctx.rid + "/plan", onclick: () => $("confirm").close(), text: "Read the mapping plan" }), " before you sign."));
            }
            if (step.form === "cutover") {
                lines.push("GO moves the run to CUTOVER and allows GATE 5, which writes the load package, to run. NO-GO writes and signs the same cutover record with decision NO-GO, records it in the audit trail, and leaves the run at sign-off 2: nothing is written, and a later window needs a new cutover record.");
            }
            lines.push(h("p", { class: "tech muted", text: "Method " + step.method + " · capabilities " + C.journey.capabilitiesOf(step).join(" + ") }));
            const values = await confirmAct(step.verb + "?", lines, step.form === "cutover" ? CUTOVER_FIELDS : null);
            if (values === null) return;
            if (C.app.busy) return;
            C.actions.clearFailure(ctx);
            startBusy(step.title, button || null);
            let answer;
            try {
                answer = await C.api.call(step.method, Object.assign(params, values));
            } catch (err) {
                answer = { ok: false, kind: "error", message: String((err && err.message) || err) };
            }
            stopBusy();
            if (answer.ok) {
                C.actions.clearFailure(ctx);
                toast(step.done, "ok");
            } else if (step.form === "cutover" && values && values.go === false) {
                // The host writes and signs the NO-GO record and then refuses
                // to advance: the run stays at sign-off 2, nothing is loaded.
                C.actions.setFailure(ctx, answer, step, {
                    panelTitle: "NO-GO recorded and signed; the run stays at sign-off 2",
                    panelAction: "The cutover record with decision NO-GO is written, signed and in the audit trail. The run did not advance and nothing was loaded. Sign-off 2 stays in force; a later window needs a new cutover record, and a decision recorded before sign-off 2 can still be applied by running GATE 3 again.",
                });
            } else {
                C.actions.setFailure(ctx, answer, step);
            }
            route();
        },
        setFailure(ctx, answer, step, extra) {
            const key = ctx.pid + "|" + ctx.rid;
            const stepIndex = step ? C.journey.STEPS.indexOf(step) : -1;
            C.app.failures.set(key, Object.assign({ answer, stepIndex, stepTitle: step ? step.title : "" }, extra || {}));
        },
        getFailure(ctx) {
            return C.app.failures.get(ctx.pid + "|" + ctx.rid) || null;
        },
        clearFailure(ctx) {
            C.app.failures.delete(ctx.pid + "|" + ctx.rid);
            for (const el of document.querySelectorAll("[data-run-failure]")) el.remove();
        },
        syncBusy,
    };

    function toast(text, tone) {
        const el = $("toast");
        el.textContent = text;
        el.dataset.tone = tone;
        el.hidden = false;
        clearTimeout(toast.timer);
        if (tone !== "bad") toast.timer = setTimeout(() => { el.hidden = true; }, 6000);
    }

    // ---- Technical screens ----------------------------------------------

    async function consoleView() {
        const method = h("input", { type: "text", id: "c-method", value: "session.hello", spellcheck: "false", autocomplete: "off" });
        const params = h("textarea", { id: "c-params", rows: "6", spellcheck: "false" });
        params.value = "{}";
        const out = h("pre", { class: "raw", "aria-live": "polite", text: "" });
        // A design change is applied to the plan: the host accepts it only
        // before sign-off 1 (stage PLANNED or earlier). After that the plan is
        // signed and a change of the design needs a new run.
        const why = h("p", { class: "why", hidden: true });
        const call = h("button", { type: "submit", class: "primary", text: "Call" });
        let blocked = false;
        const sync = async () => {
            blocked = false;
            why.hidden = true;
            why.textContent = "";
            call.disabled = false;
            if (method.value.trim() !== "design_change.apply") return;
            const ctx = C.app.lastCtx;
            if (!ctx) return;
            const st = await C.api.get("run.state", { project_id: ctx.pid, run_id: ctx.rid });
            if (!st.ok) return;
            const stage = C.journey.norm((st.result && st.result.stage) || "");
            if (stage !== "CREATED" && stage !== "PLANNED") {
                blocked = true;
                why.hidden = false;
                why.textContent = "A design change can only be applied before sign-off 1. This run is at " + C.labels.plain(stage).toLowerCase() + " (" + stage + ") and its plan is signed; a change of the design now needs a new run.";
                call.disabled = true;
            }
        };
        method.addEventListener("input", sync);
        method.addEventListener("change", sync);
        sync();
        const run = async (e) => {
            e.preventDefault();
            if (blocked) return;
            let parsed;
            try { parsed = JSON.parse(params.value || "{}"); } catch (err) { out.textContent = "The parameters are not JSON: " + err.message; return; }
            const answer = await C.api.call(method.value.trim(), parsed);
            if (answer.ok) {
                out.textContent = JSON.stringify(answer.result, null, 2);
            } else {
                const { ok, kind, ...rest } = answer;
                out.textContent = JSON.stringify(Object.assign({ refused: kind }, rest), null, 2);
            }
        };
        const back = C.app.lastCtx
            ? h("p", {}, h("a", { class: "button", href: "#/p/" + C.app.lastCtx.pid + "/" + C.app.lastCtx.rid, text: "← Back to the run" }))
            : null;
        return C.views.page("Method console", "Every screen of this interface is made of the methods below. Call one directly to see exactly what the engine host answers.",
            back,
            h("form", { class: "console", onsubmit: run },
                h("div", { class: "field" }, h("label", { for: "c-method", text: "Method" }), method),
                h("div", { class: "field" }, h("label", { for: "c-params", text: "Parameters (JSON)" }), params),
                why,
                h("div", { class: "actions" }, call)),
            C.app.source.kind === "recorded" ? h("p", { class: "why", text: "Recorded run: only the read methods that were captured are answered (" + [...C.transport.READ_METHODS].join(", ") + ")." }) : null,
            out);
    }

    async function criteriaView() {
        if (!C.app.source.criteria) {
            return C.views.page("Acceptance criteria", null, state("absent", "Available inside the application", "The inventory of the acceptance criteria is compiled into the application shell."));
        }
        const answer = await C.app.source.criteria();
        const tones = { enforced: "ok", waits: "warn", not_started: "neutral" };
        const names = { enforced: "Enforced", waits: "Waits for an engine method", not_started: "Not started" };
        return C.views.page("Acceptance criteria", "The interface's own inventory of its acceptance criteria: what is enforced today, and what is not.",
            table([{ label: "Id", cell: (c) => c.id }, { label: "Criterion", cell: (c) => c.text },
                { label: "Status", cell: (c) => badge(names[c.status] || c.status, tones[c.status]) }, { label: "Evidence", cell: (c) => c.evidence }], answer.criteria || []));
    }

    async function connectView() {
        const sess = C.app.session;
        return C.views.page("Connection", "This window is a client of the engine host. Closing it never stops a run.",
            C.app.source.kind === "recorded"
                ? state("locked", "You are reading a recorded run", "Every answer on these screens was captured from the engine host for a finished run and is replayed read-only. " + (C.app.source.note || ""))
                : state("empty", "Connected to the engine host", "Over the local named pipe \\\\.\\pipe\\crucible. No network is used."),
            sess ? C.dom.kv([["You are", (sess.actor_name || (sess.actor && sess.actor.name) || "") ], ["Windows SID", sess.actor_sid || (sess.actor && sess.actor.sid)],
                ["Your roles", (sess.roles || []).join(", ") || "none"],
                ["What you may do", (sess.capabilities || []).length
                    ? h("span", {}, (sess.capabilities || []).flatMap((c, i) => [i ? ", " : "",
                        h("span", { text: C.labels.plain(c) }), h("span", { class: "tech", text: " " }), h("code", { class: "tech", text: c })]))
                    : "nothing"],
                ["Engine version", sess.engine_version], ["Unicode version", sess.unicode_version], ["Signature profile", sess.signature_profile]]) : null,
            sess && sess.signature_profile !== "signed" ? h("p", { class: "why", text: "Signature profile '" + sess.signature_profile + "': this build is not signed with a release key. A signed release installation is." }) : null);
    }

    async function helpView() {
        const steps = C.journey.STEPS;
        const words = [
            ["Legacy study", "The study as it is in the old system. CRUCIBLE takes one frozen copy of it and never changes it. Technical name: A."],
            ["Transformed data", "The legacy data after the signed mapping plan was applied to it. Technical name: B."],
            ["Target", "The new study in Vault EDC. In this delivery the target is the simulated vault (vaultsim): CRUCIBLE writes to a test copy first, and to the simulated vault (vaultsim) only after two signatures. Technical name: V."],
            ["Hash (digest)", "A short fingerprint of a file. If one character of the file changes, the fingerprint changes. Every signature here is over a hash, so it covers exactly one version."],
            ["Run", "One attempt to migrate a study from one frozen copy. A run that is replaced by a corrective run stays in the record."],
            ["Sign-off", "A person's approval, recorded under their Windows account. There are two: one for the plan, one for the load. Before sign-off 1 a Supervisor also acknowledges the required evidence, one item at a time."],
            ["Required evidence", "The date columns and the required target items of the plan that the Supervisor reviews and acknowledges before signing it. Each acknowledgement is tied to the plan's hash, so a new plan needs them again."],
            ["Design change", "A change to the target study design. A Supervisor approves the change document over its file fingerprint, then it is applied. The destination is the simulated vault (vaultsim)."],
            ["Readback", "After the load, the target (V) is read again and compared with the transformed data (B), cell by cell."],
            ["Loss register", "The list of everything that did not reach the target as data, each item with its reason and the decision behind it."],
            ["Close act", "The signed document that closes the migration and names every hash a reviewer needs."],
        ];
        const roles = [
            ["Operator", "Runs the steps that compute: read the study, propose the plan, transform, check, rehearse."],
            ["Supervisor", "Approves the mapping plan (sign-off 1) after acknowledging its required evidence, approves and applies design changes, makes the decisions, and co-signs the close."],
            ["Release", "Approves the load (sign-off 2), records the go / no-go, runs GATE 5 and GATE 5.5 against the simulated vault (vaultsim), and co-signs the close."],
            ["Auditor", "Reads everything and checks the audit trail. Changes nothing."],
        ];
        return C.views.page("How a migration works", "A study is moved in twelve steps. Nothing is written to the simulated vault (vaultsim) before two people have signed, and every value is accounted for at the end.",
            C.views.section("The twelve steps", table([{ label: "#", num: true, cell: (r) => steps.indexOf(r) + 1 }, { label: "Step", cell: (r) => r.title },
                { label: "What it is for", cell: (r) => r.plain }, { label: "Who does it", cell: (r) => r.roles },
                { label: "Gate", class: "tech", cell: (r) => r.gate }, { label: "Method", class: "tech", cell: (r) => h("code", { text: r.method }) },
                { label: "Capability", class: "tech", cell: (r) => h("code", { text: r.capability }) }], steps)),
            C.views.section("Who does what", table([{ label: "Role", cell: (r) => r[0] }, { label: "What the role does", cell: (r) => r[1] }], roles),
                h("p", { class: "muted", text: "No one can approve their own work alone: the close needs a Supervisor and a Release owner." })),
            C.views.section("Words used on these screens", table([{ label: "Word", cell: (r) => r[0] }, { label: "What it means", cell: (r) => r[1] }], words)),
            C.views.section("Two ways of reading", h("p", { text: "Guided shows plain words and the next thing to do; the technical detail is folded under each screen and one click opens it. Technical shows every identifier, hash and raw document at once. Both show the same facts. Press t to switch." })));
    }

    // ---- Routing ---------------------------------------------------------

    const RUN_VIEWS = {
        "": ["overview", "Overview"], step: ["step", null], plan: ["plan", "Mapping plan"], steps: ["steps", "Plan steps"],
        decisions: ["decisions", "Decisions"], signoffs: ["signoffs", "Sign-offs and cutover"], outcome: ["outcome", "Outcome"],
        grid: ["grid", "Data grid"], loss: ["loss", "Loss register"], close: ["close", "Close act"],
        audit: ["audit", "Audit trail"], preflight: ["preflight", "Preconditions"], tools: ["tools", "Run tools"],
    };

    async function resolveRun(pid, rid) {
        if (rid) return rid;
        const runs = await C.api.get("run.list", { project_id: pid });
        const all = runs.ok ? runs.result.runs || [] : [];
        const current = all.filter((r) => r.state !== "SUPERSEDED" && r.state !== "ABANDONED").slice(-1)[0] || all.slice(-1)[0];
        return current ? current.run_id : null;
    }

    async function sidebar(ctx, view, arg) {
        const nav = $("side");
        const item = (href, text, current, extra) => h("li", {}, h("a", { href, "aria-current": current ? "page" : null }, text, extra || null));
        const here = location.hash.replace(/^#\/?/, "");
        const groups = [h("ul", {}, item("#/", "All studies", !ctx && here === ""),
            item("#/new", "New study", view === "setup" && !arg), item("#/help", "How it works", here === "help"))];
        if (!ctx && view === "setup" && arg) {
            groups.push(h("h2", { text: arg }), h("ul", {}, item("#/new/" + encodeURIComponent(arg), "Set-up", true)));
        }
        if (ctx) {
            const base = "#/p/" + ctx.pid + "/" + ctx.rid;
            const st = await C.api.get("run.state", { project_id: ctx.pid, run_id: ctx.rid });
            const pos = st.ok ? C.journey.position(st.result) : null;
            groups.push(h("h2", { text: ctx.pid }), h("ul", {}, item(base, "Overview", view === ""),
                item("#/new/" + encodeURIComponent(ctx.pid), "Set-up", false)));
            groups.push(h("h2", { text: "Steps" }), h("ol", { class: "side-steps" }, C.journey.STEPS.map((step, i) => {
                const status = pos ? (i <= pos.reached ? "done" : (pos.next === step ? "next" : "todo")) : "todo";
                return h("li", { dataset: { status } }, h("a", { href: base + "/step/" + i, "aria-current": view === "step" && Number(arg) === i ? "page" : null },
                    h("span", { class: "step-dot", "aria-hidden": "true", text: status === "done" ? "✓" : String(i + 1) }), step.title,
                    h("span", { class: "sr-only", text: " (" + status + ")" })));
            })));
            groups.push(h("h2", { text: "Evidence" }), h("ul", {}, ["plan", "steps", "decisions", "signoffs", "outcome", "grid", "loss", "close", "audit", "preflight"]
                .map((v) => item(base + "/" + v, RUN_VIEWS[v][1], view === v))));
            groups.push(h("h2", { text: "Acts" }), h("ul", {}, item(base + "/tools", RUN_VIEWS.tools[1], view === "tools")));
        }
        groups.push(h("h2", { class: "tech", text: "Technical" }), h("ul", { class: "tech" },
            item("#/connection", "Connection", location.hash === "#/connection"),
            item("#/console", "Method console", location.hash === "#/console"),
            item("#/criteria", "Acceptance criteria", location.hash === "#/criteria")));
        nav.replaceChildren(...groups);
    }

    async function footer(ctx) {
        const foot = $("foot-hashes");
        foot.replaceChildren();
        if (!ctx) return;
        const st = await C.api.get("run.state", { project_id: ctx.pid, run_id: ctx.rid });
        if (!st.ok) return;
        const plan = ((st.result.artifacts.PLANNED || {}).digests || {}).plan_hash;
        foot.append(h("span", {}, "extract ", hash(st.result.extract_hash)), plan ? h("span", {}, "plan ", hash(plan)) : "");
    }

    let serial = 0;
    async function route() {
        const mine = ++serial;
        C.app.dirty = false;
        const main = $("main");
        const parts = location.hash.replace(/^#\/?/, "").split("/").map(decodeURIComponent);
        let ctx = null, view = "", arg, render;
        if (parts[0] === "p" && parts[1]) {
            const rid = await resolveRun(parts[1], parts[2]);
            if (!rid) {
                // No run yet: the study is still being set up.
                view = "setup";
                arg = parts[1];
                render = () => C.setup.view(parts[1]);
            } else {
                ctx = { pid: parts[1], rid };
                C.app.lastCtx = ctx;
                view = parts[3] || "";
                arg = parts[4];
                const entry = RUN_VIEWS[view];
                render = entry ? () => C.views[entry[0]](ctx, arg) : async () => C.views.page("Not found", null, state("empty", "There is no such screen"));
            }
        } else if (parts[0] === "new") {
            view = "setup";
            arg = parts[1] || null;
            render = () => C.setup.view(parts[1]);
        } else if (parts[0] === "console") { view = "console"; ctx = C.app.lastCtx || null; render = consoleView; }
        else if (parts[0] === "criteria") { view = "criteria"; ctx = C.app.lastCtx || null; render = criteriaView; }
        else if (parts[0] === "connection") { view = "connection"; ctx = C.app.lastCtx || null; render = connectView; }
        else if (parts[0] === "help") { view = "help"; render = helpView; }
        else render = C.views.portfolio;

        main.setAttribute("aria-busy", "true");
        let node;
        try {
            [node] = await Promise.all([render(), sidebar(ctx, view, arg), footer(ctx)]);
        } catch (err) {
            node = C.views.page("Something went wrong", null, state("error", "This screen could not be drawn", String(err && err.message || err)));
        }
        if (mine !== serial) return;
        main.replaceChildren(node);
        main.removeAttribute("aria-busy");
        applyMode();
        syncBusy();
        const title = node.querySelector("h1");
        document.title = (title ? title.textContent + " — " : "") + "CRUCIBLE";
        if (route.focus) { main.focus(); window.scrollTo(0, 0); }
        route.focus = true;
    }

    // ---- The two ways of reading ----------------------------------------

    function applyMode() {
        document.body.dataset.mode = C.app.mode;
        for (const el of document.querySelectorAll("details.tech-detail")) {
            if (!el.dataset.touched) el.open = C.app.mode === "technical";
        }
        for (const button of document.querySelectorAll("#mode button")) {
            button.setAttribute("aria-pressed", String(button.dataset.mode === C.app.mode));
        }
    }

    function setMode(mode) {
        C.app.mode = mode;
        try { localStorage.setItem("crucible.mode", mode); } catch (_) { /* no storage: the choice lasts the session */ }
        applyMode();
    }

    // ---- Start -----------------------------------------------------------

    function showSession() {
        const sess = C.app.session || {};
        const name = sess.actor_name || (sess.actor && sess.actor.name) || "";
        $("actor").textContent = name ? name + " · " + ((sess.roles || []).join(", ") || "no role") : "";
        $("engine").textContent = "engine " + (sess.engine_version || "?");
        const src = $("source");
        src.textContent = C.app.source.kind === "recorded" ? "Recorded run · read-only" : "Live · engine host";
        src.dataset.tone = C.app.source.kind === "recorded" ? "warn" : "ok";
    }

    async function start() {
        try { C.app.mode = localStorage.getItem("crucible.mode") || "guided"; } catch (_) { /* default */ }
        for (const button of document.querySelectorAll("#mode button")) {
            button.addEventListener("click", () => setMode(button.dataset.mode));
        }
        document.addEventListener("toggle", (e) => { if (e.target.matches && e.target.matches("details.tech-detail")) e.target.dataset.touched = "1"; }, true);
        document.addEventListener("keydown", (e) => {
            if (e.target.matches("input, textarea, select") || e.ctrlKey || e.altKey || e.metaKey) return;
            if (e.key === "t") setMode(C.app.mode === "guided" ? "technical" : "guided");
            if (e.key === "/") { const s = document.querySelector("main input[type=search]"); if (s) { e.preventDefault(); s.focus(); } }
            if (e.key === "h") location.hash = "#/";
        });
        $("main").addEventListener("input", () => { C.app.dirty = true; });
        window.addEventListener("hashchange", route);

        const tauri = window.__TAURI__;
        const recording = window.CRUCIBLE_RECORDING;
        const useRecording = async (why) => {
            C.app.source = C.transport.recorded(recording);
            const hello = await C.app.source.call("session.hello", {});
            C.app.session = hello.ok ? hello.result : null;
            showSession();
            if (why) toast(why, "info");
            route();
        };
        if (tauri && tauri.core) {
            const liveSource = C.transport.live(tauri.core.invoke);
            const hello = await liveSource.connect();
            if (hello.ok) {
                C.app.source = liveSource;
                C.app.session = hello.result;
                showSession();
                route();
                // No refresh while an act is running: the host answers one call at a
                // time, and the refresh would only queue behind the act. And none
                // while a person is filling a form: a refresh must never erase
                // what was typed.
                setInterval(() => { if (!C.app.busy && !C.app.dirty && !document.querySelector("main details.decide-kind[open]") && !document.hidden && !$("confirm").open && !document.activeElement.matches("input, textarea, select")) { route.focus = false; route(); } }, 15000);
                return;
            }
            const notReachable = (extra) => C.views.page("The engine host is not available", null, failure(hello, "The engine host"),
                h("p", { text: "CRUCIBLE could not reach the engine host that runs beside it. Nothing was changed. Close CRUCIBLE and open it again: it starts the engine host itself. If this keeps happening, tell the person who installed CRUCIBLE." }),
                extra || null,
                h("div", { class: "actions" }, h("button", { type: "button", class: "primary", text: "Try again", onclick: () => location.reload() }),
                    recording ? h("button", { type: "button", text: "Open the recorded run", onclick: () => useRecording() }) : null));
            if (recording) {
                $("main").replaceChildren(notReachable(h("p", { class: "muted", text: "Meanwhile you can read a recorded run." })));
                return;
            }
            $("main").replaceChildren(notReachable());
            return;
        }
        if (recording) return useRecording();
        $("main").replaceChildren(C.views.page("Nothing to show", null, state("error", "No engine host and no recording", "Open this interface from the CRUCIBLE application.")));
    }

    document.addEventListener("DOMContentLoaded", start);
})(window.CRUCIBLE);
