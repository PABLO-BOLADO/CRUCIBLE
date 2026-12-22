// Setting up a study: the five acts that come before the twelve steps of a
// run. Each one is a method of the engine host; this screen invents none and
// keeps no state of its own. What is done is read back from the host
// (project.get, audit.events, run.list), so the screen can be closed and
// reopened at any point.
//
//   1  project.create   the study is registered from its configuration file,
//                       written by the wizard (wizard.js, project.draft) or by hand
//   2  extract.start    GATE 0, then the frozen copy of the legacy study
//   3  run.create       a run is started from that copy
//   4  contract.snapshot the target's design is frozen for the run (GATE 0 #6)
//   5  site.register    the sites of the study are made known to the target

"use strict";

(function (C) {
    const { h, fmt, hash, badge, kv, detail, raw, state, actor } = C.dom;

    const ACTS = [
        {
            key: "register", title: "Register the study", gate: "Project",
            plain: "Answer where the legacy study is, which mapping applies and which target it goes to; every file is picked from this computer. The engine checks each answer, writes the study\u2019s configuration file and registers the study. Nothing is read from the legacy study yet.",
            method: "project.create", capability: "RUN", roles: "Operator or Supervisor", verb: "Register the study",
        },
        {
            key: "freeze", title: "Take the frozen copy of the legacy study", gate: "GATE 0 · GATE 1",
            plain: "The workstation is checked first; if a blocking precondition fails, nothing is read. Then the legacy study is read once, fingerprinted and indexed cell by cell. The legacy system is only read, never written.",
            method: "extract.start", capability: "EXTRACT", roles: "Operator or Supervisor", verb: "Take the frozen copy",
        },
        {
            key: "run", title: "Start a run", gate: "Run",
            plain: "A run is one attempt to migrate the study from one frozen copy. Every later step, signature and figure belongs to this run.",
            method: "run.create", capability: "RUN", roles: "Operator or Supervisor", verb: "Start a run",
        },
        {
            key: "contract", title: "Freeze the target\u2019s design for this run", gate: "GATE 0 #6",
            plain: "The design of the target (its forms, items, codelists and casebook version) is read and frozen for this run, for production and for test. If the target's design changes afterwards, the run stops before it loads instead of writing into a design it was not planned against.",
            method: "contract.snapshot", capability: "EXTRACT", roles: "Operator or Supervisor", verb: "Freeze the design",
        },
        {
            key: "sites", title: "Register the sites in the target", gate: "Target",
            plain: "The sites named by the study's configuration are made known to the target. Sites that are already there are left as they are, so this act can be repeated safely.",
            method: "site.register", capability: "CONFIG_CHANGE", roles: "Operator or Supervisor", verb: "Register the sites",
        },
    ];

    // The answer of the last act of each kind, per study, so that a refresh
    // of the screen does not hide what the host just said.
    const last = new Map();
    const remember = (pid, key, answer) => last.set(pid + "|" + key, answer);
    const recall = (pid, key) => last.get(pid + "|" + key);

    function blockedReason(act, previousDone) {
        if (C.app.source.kind === "recorded") return "This is a recorded run: it can be read, not changed.";
        const sess = C.app.session || {};
        if (!new Set(sess.capabilities || []).has(act.capability)) {
            return "This act needs the role " + act.roles + " (permission: " + C.labels.plain(act.capability) + "). You hold: " + ((sess.roles || []).join(", ") || "no role") + ".";
        }
        if (!previousDone) return "The act before this one must be done first.";
        return null;
    }

    function card(act, n, status, blocked, body) {
        const tone = status === "done" ? "ok" : (status === "next" ? (blocked ? "wait" : "act") : "info");
        return h("section", { class: "advice setup-act", dataset: { tone, status }, "aria-label": act.title },
            h("p", { class: "eyebrow" }, "Act " + n + " of " + ACTS.length + " · ",
                status === "done" ? badge("Done", "ok") : (status === "next" ? badge("Next", "info") : badge("Not yet", "neutral"))),
            h("h2", { text: act.title }),
            h("p", { text: act.plain }),
            h("p", { class: "tech muted", text: "Method " + act.method + " · capability " + act.capability + " · " + act.gate }),
            body);
    }

    function refused(answer, onDismiss) {
        if (!answer || answer.ok) return null;
        return C.errors.panel(answer, onDismiss ? { dismiss: onDismiss } : {});
    }

    function forgetFailure(pid, key) {
        const answer = recall(pid, key);
        if (answer && !answer.ok) last.delete(pid + "|" + key);
    }

    // Site identifiers are names, not figures: "003" stays "003".
    const siteList = (ids) => h("span", { text: (ids || []).length ? ids.join(", ") : "none" });

    const PROJECT_ID = /^prj_[a-z0-9-]{1,32}$/;

    async function view(pidArg) {
        const pid = pidArg || null;
        let project = null, projectAnswer = null, extracts = [], runs = [], contracts = [];
        if (pid) {
            projectAnswer = await C.api.get("project.get", { project_id: pid });
            if (projectAnswer.ok) {
                project = projectAnswer.result.project;
                const [events, runList] = await Promise.all([
                    C.api.get("audit.events", { project_id: pid }),
                    C.api.get("run.list", { project_id: pid }),
                ]);
                const all = events.ok ? events.result.events || [] : [];
                extracts = all.filter((e) => e.kind === "EXTRACT_WRITTEN");
                contracts = all.filter((e) => e.kind === "PRECONDITION_CHECKED" && e.data && e.data.scope === "contract");
                runs = runList.ok ? runList.result.runs || [] : [];
            }
        }
        const extract = extracts.length ? extracts[extracts.length - 1] : null;
        const run = runs.filter((r) => r.state !== "SUPERSEDED" && r.state !== "ABANDONED").slice(-1)[0] || runs.slice(-1)[0] || null;
        const runContracts = run ? contracts.filter((e) => !e.subject || !e.subject.run || e.subject.run === run.run_id) : [];
        const done = { register: !!project, freeze: !!extract, run: !!run, contract: runContracts.length > 0, sites: !!(pid && recall(pid, "sites") && recall(pid, "sites").ok) };
        const firstOpen = ACTS.findIndex((a) => !done[a.key]);
        const statusOf = (i) => done[ACTS[i].key] ? "done" : (i === firstOpen ? "next" : "todo");
        const prior = (i) => i === 0 || ACTS.slice(0, i).every((a) => a.key === "sites" || done[a.key]);

        const again = () => { location.hash = "#/new/" + encodeURIComponent(pid); window.dispatchEvent(new HashChangeEvent("hashchange")); };

        // ---- 1 Register ------------------------------------------------
        let registerBody;
        if (project) {
            registerBody = [
                kv([["Study", project.project_id], ["From", project.source_profile && project.source_profile.name],
                    ["To", project.target_application], ["Mapping template", project.mapping_template],
                    ["Configuration file", h("code", { text: project.config_path })]]),
                detail("Technical detail: the project document",
                    kv([["Project hash", projectAnswer.result.project_hash], ["Sink", project.sink],
                        ["Idempotency domain", project.idempotency_domain], ["Idempotency key id", project.idem_key_id],
                        ["Engine version", project.engine_version]])),
            ];
        } else {
            const blocked = blockedReason(ACTS[0], true);
            const idInput = h("input", { type: "text", id: "s-pid", name: "project_id", required: true, autocomplete: "off", spellcheck: "false",
                placeholder: "prj_my-study", pattern: "prj_[a-z0-9\\-]{1,32}", value: pid || "", "aria-describedby": "s-pid-help" });
            const pathInput = h("input", { type: "text", id: "s-config", name: "config_path", required: true, autocomplete: "off", spellcheck: "false",
                placeholder: "D:\\crucible-data\\prj_my-study.toml", "aria-describedby": "s-config-help" });
            const problem = h("div", { "aria-live": "polite" });
            const submit = async (e) => {
                e.preventDefault();
                const id = idInput.value.trim();
                const path = pathInput.value.trim();
                if (!PROJECT_ID.test(id)) {
                    problem.replaceChildren(state("error", "The study id is not valid", "It starts with prj_ and continues with 1 to 32 lowercase letters, digits or hyphens. Example: prj_xp-301."));
                    idInput.focus();
                    return;
                }
                problem.replaceChildren();
                const answer = await C.actions.act({
                    title: ACTS[0].verb + "?", working: "Registering the study…", done: "The study is registered.",
                    button: e.submitter || e.target.querySelector('button[type="submit"]'),
                    lines: ["The study " + id + " will be registered from the configuration file below. The file's [runtime].project must be this id and its data_root must be the data root of this installation.",
                        h("p", {}, h("code", { text: path })),
                        h("p", { class: "tech muted", text: "Method project.create · capability RUN" })],
                    method: "project.create", params: { project_id: id, config_path: path },
                });
                if (answer === null) return;
                if (answer.ok) { location.hash = "#/new/" + encodeURIComponent(id); return; }
                problem.replaceChildren(refused(answer, () => problem.replaceChildren()));
            };
            registerBody = [
                pid && projectAnswer && !projectAnswer.ok ? h("p", { class: "why", text: "The engine host knows no study with the id " + pid + ". Register it here." }) : null,
                C.wizard.form({
                    blocked, values: { project_id: pid || "" },
                    onRegistered: (id) => { location.hash = "#/new/" + encodeURIComponent(id); },
                }),
                detail("I already have a configuration file", h("form", { class: "setup-form", onsubmit: submit, novalidate: true },
                    h("div", { class: "field" }, h("label", { for: "s-pid", text: "Study id" }), idInput,
                        h("small", { id: "s-pid-help", class: "muted", text: "prj_ followed by lowercase letters, digits or hyphens. It cannot be changed later." })),
                    h("div", { class: "field" }, h("label", { for: "s-config", text: "Configuration file (full path on this computer)" }),
                        C.files.withPicker(pathInput, { title: "Choose the study configuration file", directory: false, label: "configuration file" }),
                        h("small", { id: "s-config-help", class: "muted", text: "The .toml file that describes the study. The operator guide lists every key; config/ in the delivery holds an example." })),
                    blocked ? h("p", { class: "why", id: "s-why-0", text: blocked }) : null,
                    h("div", { class: "actions" }, h("button", { type: "submit", class: "primary", disabled: !!blocked, "data-act-button": "", text: ACTS[0].verb }))),
                problem),
            ];
        }

        // ---- 2 Freeze --------------------------------------------------
        let freezeBody;
        if (extract) {
            const d = extract.data || {};
            freezeBody = [
                h("div", { class: "tiles" },
                    [["Datasets read", d.objects], ["Rows", d.rows], ["Cells indexed", d.cells], ["Blocks", d.blocks]].map(([label, v]) =>
                        h("div", { class: "tile", dataset: { tone: "neutral" } }, h("div", { class: "tile-value", text: v === undefined ? "—" : fmt(v) }), h("div", { class: "tile-label", text: label })))),
                h("p", {}, "Fingerprint of the frozen copy: ", hash(d.extract_hash)),
                d.unencrypted ? h("p", { class: "why", text: "This frozen copy is stored unencrypted on this computer (the engine says so in its own record). Keep the data root on an encrypted disk." }) : null,
                extracts.length > 1 ? h("p", { class: "muted", text: extracts.length + " frozen copies exist for this study; the latest is shown and is the one a new run starts from." }) : null,
                detail("Technical detail: the extract event",
                    kv([["Event", extract.event_id], ["Source fingerprint", d.fingerprint], ["Manifest", d.manifest], ["Source profile", d.profile], ["Job", d.job_id],
                        ["By", actor(extract.actor)]])),
            ];
        } else {
            const blocked = blockedReason(ACTS[1], done.register);
            const problem = refused(pid ? recall(pid, "freeze") : null, () => forgetFailure(pid, "freeze"));
            freezeBody = [
                blocked && statusOf(1) === "next" ? h("p", { class: "why", text: blocked }) : null,
                h("div", { class: "actions" }, h("button", {
                    type: "button", class: "primary", disabled: !!blocked, "data-act-button": "", text: ACTS[1].verb,
                    onclick: async (e) => {
                        if (problem && problem.remove) problem.remove();
                        forgetFailure(pid, "freeze");
                        const answer = await C.actions.act({
                            title: ACTS[1].verb + "?", working: "Checking the workstation and reading the legacy study… This can take minutes for a large study. You can close this window; the engine host keeps going.",
                            done: "The frozen copy is taken.",
                            button: e.currentTarget,
                            lines: ["The legacy study named by the configuration file is read once and fingerprinted. Nothing is written to the legacy system or to the target.",
                                h("p", { class: "tech muted", text: "Method extract.start · capability EXTRACT · GATE 0 runs first" })],
                            method: "extract.start", params: { project_id: pid, config_path: project.config_path },
                        });
                        if (answer === null) return;
                        remember(pid, "freeze", answer);
                        again();
                    },
                })),
                problem,
            ];
        }

        // ---- 3 Run -----------------------------------------------------
        let runBody;
        if (run) {
            runBody = [
                kv([["Run", run.run_id], ["State", h("span", {}, C.labels.plain(run.state), " ",
                    h("code", { class: "tech", text: String(run.state) }))], ["From the frozen copy", run.extract_hash],
                    ["Scope", run.scope], run.parent_run ? ["Corrects the run", run.parent_run] : null]),
                runs.length > 1 ? h("p", { class: "muted", text: runs.length + " runs exist for this study; the current one is shown." }) : null,
            ];
        } else {
            const blocked = blockedReason(ACTS[2], done.register && done.freeze);
            const problem = refused(pid ? recall(pid, "run") : null, () => forgetFailure(pid, "run"));
            runBody = [
                blocked && statusOf(2) === "next" ? h("p", { class: "why", text: blocked }) : null,
                h("div", { class: "actions" }, h("button", {
                    type: "button", class: "primary", disabled: !!blocked, "data-act-button": "", text: ACTS[2].verb,
                    onclick: async (e) => {
                        if (problem && problem.remove) problem.remove();
                        forgetFailure(pid, "run");
                        const answer = await C.actions.act({
                            title: ACTS[2].verb + "?", working: "Starting the run…", done: "The run is started.",
                            button: e.currentTarget,
                            lines: [h("p", {}, "A full run is started from the frozen copy ", hash(extract.data.extract_hash), "."),
                                h("p", { class: "tech muted", text: "Method run.create · capability RUN · scope full" })],
                            method: "run.create", params: { project_id: pid, extract: extract.data.extract_hash },
                        });
                        if (answer === null) return;
                        remember(pid, "run", answer);
                        again();
                    },
                })),
                problem,
            ];
        }

        // ---- 4 Contract ------------------------------------------------
        let contractBody;
        if (runContracts.length) {
            contractBody = [
                kv(runContracts.map((e) => [
                    (e.subject && e.subject.identity === "test" ? "Test" : "Production") + " target",
                    h("span", {}, "casebook version " + String((e.data || {}).casebook_version ?? "—") + " · API " + String((e.data || {}).api_version ?? "—")),
                ])),
                detail("Technical detail: the frozen contracts",
                    kv(runContracts.flatMap((e) => [
                        [((e.subject || {}).identity || "prod") + " · contract hash", (e.data || {}).contract_hash],
                        [((e.subject || {}).identity || "prod") + " · contract document", (e.data || {}).contract],
                    ]))),
            ];
        } else {
            const blocked = blockedReason(ACTS[3], done.register && done.freeze && done.run);
            const problem = refused(pid ? recall(pid, "contract") : null, () => forgetFailure(pid, "contract"));
            contractBody = [
                blocked && statusOf(3) === "next" ? h("p", { class: "why", text: blocked }) : null,
                h("div", { class: "actions" }, h("button", {
                    type: "button", class: "primary", disabled: !!blocked, "data-act-button": "", text: ACTS[3].verb,
                    onclick: async (e) => {
                        if (problem && problem.remove) problem.remove();
                        forgetFailure(pid, "contract");
                        const answer = await C.actions.act({
                            title: ACTS[3].verb + "?", working: "Reading the target\u2019s design…", done: "The target\u2019s design is frozen for this run.",
                            button: e.currentTarget,
                            lines: ["The design of the target is read and frozen for run " + run.run_id + ". Nothing is written to the target.",
                                h("p", { class: "tech muted", text: "Method contract.snapshot · capability EXTRACT · GATE 0 #6" })],
                            method: "contract.snapshot", params: { project_id: pid, run_id: run.run_id },
                        });
                        if (answer === null) return;
                        remember(pid, "contract", answer);
                        again();
                    },
                })),
                problem,
            ];
        }

        // ---- 5 Sites ---------------------------------------------------
        const sitesAnswer = pid ? recall(pid, "sites") : null;
        const sitesBlocked = blockedReason(ACTS[4], done.register && done.freeze && done.run && done.contract);
        const sitesProblemSlot = h("div");
        const sitesBody = [
            sitesAnswer && sitesAnswer.ok ? kv([
                ["Sites added now", siteList(sitesAnswer.result.added)],
                ["Sites already in the target", siteList(sitesAnswer.result.already_present)]]) : null,
            !sitesAnswer && run && run.state !== "ACTIVE" ? h("p", { class: "muted", text: "This run is " + C.labels.plain(run.state).toLowerCase() + ". Its sites were registered when it ran; the engine keeps no separate record of this act." }) : null,
            sitesBlocked && (statusOf(4) === "next" || done.contract) ? h("p", { class: "why", text: sitesBlocked }) : null,
            h("div", { class: "actions" }, h("button", {
                type: "button", class: done.sites ? null : "primary", disabled: !!sitesBlocked, "data-act-button": "", text: done.sites ? "Register the sites again" : ACTS[4].verb,
                onclick: async (e) => {
                    sitesProblemSlot.replaceChildren();
                    forgetFailure(pid, "sites");
                    const answer = await C.actions.act({
                        title: ACTS[4].verb + "?", working: "Registering the sites…", done: "The sites are registered.",
                        button: e.currentTarget,
                        lines: ["The sites listed by the study's configuration are added to the target. Sites already there are not changed.",
                            h("p", { class: "tech muted", text: "Method site.register · capability CONFIG_CHANGE" })],
                        method: "site.register", params: { project_id: pid, run_id: run.run_id },
                    });
                    if (answer === null) return;
                    remember(pid, "sites", answer);
                    again();
                },
            })),
            sitesProblemSlot,
            refused(sitesAnswer, () => forgetFailure(pid, "sites")),
            sitesAnswer && sitesAnswer.ok ? raw("Raw answer: site.register", sitesAnswer.result) : null,
        ];

        const bodies = [registerBody, freezeBody, runBody, contractBody, sitesBody];
        const cards = ACTS.map((act, i) => {
            const status = statusOf(i);
            const blocked = status === "next" ? blockedReason(act, prior(i)) : null;
            return card(act, i + 1, status, blocked, bodies[i]);
        });
        const onward = run ? h("section", { class: "block" },
            h("h2", { text: "Then: the twelve steps of the run" }),
            h("p", { text: "The study is set up. The run's own screen shows where it stands and what to do next, starting with the mapping plan." }),
            h("div", { class: "actions" }, h("a", { class: "button primary", href: "#/p/" + encodeURIComponent(pid) + "/" + run.run_id, text: "Open the run" }))) : null;

        return C.views.page(pid ? "Set up " + pid : "New study",
            "Five acts make a study ready to migrate. Each one is recorded in the audit trail under your Windows account; none of them writes to the legacy system.",
            C.app.source.kind === "recorded" ? state("locked", "You are reading a recorded run", "A new study is set up from the application connected to an engine host. The acts are described below; their buttons are off here.") : null,
            cards, onward);
    }

    C.setup = { view, ACTS };
})(window.CRUCIBLE);
