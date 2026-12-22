// The new-study wizard: the first act of a study's set-up without a
// hand-written configuration file.
//
// The person answers three groups of questions (the legacy study, its
// mapping, the target), picking every file with the in-app file browser
// (host method fs.list, read-only). "Check the answers" sends them to the
// host (project.draft), which checks each one and, when all hold, writes the
// study's configuration file from the installation's own configuration. The
// checks are shown next to their fields; nothing is registered until the
// person confirms "Register the study" (project.create, the same act as with
// a hand-written file).

"use strict";

(function (C) {
    const { h, state, detail } = C.dom;

    const PROFILES = [
        ["generic_odm", "CDISC ODM 1.3 export (any EDC: InForm, OpenClinica, REDCap…)"],
        ["rave", "Medidata Rave ODM export (with the mdsol: extensions)"],
    ];
    const ENCODINGS = ["utf-8", "windows-1252", "iso-8859-1", "ascii"];
    const ZONES = ["Europe/London", "Europe/Madrid", "Europe/Paris", "Europe/Berlin", "America/New_York",
        "America/Chicago", "America/Los_Angeles", "Asia/Tokyo", "Australia/Sydney", "UTC"];

    // Every question of the wizard: [name, label, kind, required, help, picker]
    // picker: { pick: "file" | "dir" | "any", ext: [...] }
    const GROUPS = [
        {
            title: "1 · The legacy study",
            plain: "Where the study comes from. CRUCIBLE only reads it; the legacy system is never written.",
            fields: [
                ["project_id", "Study id", "id", true, "prj_ followed by lowercase letters, digits or hyphens. It cannot be changed later."],
                ["source_profile", "Legacy system", "profile", true, "The kind of export. The mapping template must be written for the same kind."],
                ["source_path", "Legacy study export", "path", true, "The export file or the folder that holds it.", { pick: "any", ext: ["xml", "zip"] }],
                ["timezone", "Time zone the legacy dates were entered in", "zone", true, "Dates without a zone are read in this one. Use the zone of the sites when they share one."],
                ["encoding", "Text encoding of the export", "encoding", true, "UTF-8 unless the legacy system says otherwise."],
            ],
        },
        {
            title: "2 · The mapping",
            plain: "How each legacy column becomes a target item. These are study inputs prepared by the migration team.",
            fields: [
                ["template", "Mapping template", "path", true, "A crucible.mapping_template.v1 file (.json).", { pick: "file", ext: ["json"] }],
                ["rulepack", "Rulepack folder", "path", false, "The folder of date, unit and text rules. Leave it empty when the template names a rulepack seed.", { pick: "dir" }],
                ["rulepack_seed", "Rulepack seed", "path", false, "Only when there is no rulepack folder.", { pick: "file", ext: ["json"] }],
                ["bindings", "Study bindings", "path", false, "Visit-to-event bindings, when the study has them.", { pick: "file", ext: ["json"] }],
            ],
        },
        {
            title: "3 · The target",
            plain: "Where the study goes. In this build the target is the simulated Vault EDC on this computer.",
            fields: [
                ["design", "Target study design", "path", true, "The Vault EDC design export (cde.json).", { pick: "file", ext: ["json"] }],
                ["sites", "Site table", "path", false, "sites.csv: one line per site with its time zone.", { pick: "file", ext: ["csv"] }],
                ["design_changes", "Approved design changes", "path", false, "The folder of design changes the sponsor approved, if any.", { pick: "dir" }],
                ["target_db", "Target database", "path", true, "The database file of the simulated Vault.", { pick: "file", ext: ["db", "sqlite"] }],
            ],
        },
    ];
    const ADVANCED = [
        ["idempotency_domain", "Idempotency domain", "text", false, "Study × target vault. Two studies loading the same records into the same vault share it. Default: the study id and the target file name."],
        ["target_python", "Interpreter of the simulated target", "path", false, "Only when the installation names none.", { pick: "file", ext: ["exe"] }],
        ["target_pythonpath", "Package folder of the simulated target", "path", false, "Only when the installation names none.", { pick: "dir" }],
    ];

    // ---- The file browser ------------------------------------------------
    function pickerDialog() {
        let dialog = document.getElementById("picker");
        if (!dialog) {
            dialog = h("dialog", { id: "picker", class: "picker", "aria-label": "Choose a file or folder" });
            document.body.append(dialog);
        }
        return dialog;
    }

    function browse(spec, start) {
        return new Promise((resolve) => {
            const dialog = pickerDialog();
            const what = spec.pick === "dir" ? "a folder" : (spec.pick === "file" ? "a file" : "a file or a folder");
            const list = h("ul", { class: "picker-list", role: "listbox", "aria-label": "Contents" });
            const where = h("p", { class: "picker-where" });
            const problem = h("div", { "aria-live": "polite" });
            const useFolder = h("button", { type: "button", text: "Use this folder" });
            let current = null;
            const close = (value) => { dialog.close(); resolve(value); };

            async function open(path) {
                problem.replaceChildren();
                const answer = await C.api.call("fs.list", { path: path || null, extensions: spec.pick === "dir" ? [] : (spec.ext || []) });
                if (!answer.ok) {
                    problem.replaceChildren(state("error", "This folder cannot be read", answer.message || "The engine host refused to list it."));
                    if (path) return;
                }
                const result = answer.ok ? answer.result : { path: null, parent: null, entries: [] };
                current = result.path;
                where.replaceChildren(h("strong", { text: current || "This computer" }));
                useFolder.style.display = current && spec.pick !== "file" ? "" : "none";
                const rows = [];
                if (current) {
                    rows.push(h("li", {}, h("button", { type: "button", class: "picker-entry", dataset: { kind: "up" },
                        onclick: () => open(result.parent && result.parent !== current ? result.parent : null), text: "↑ Up" })));
                }
                for (const entry of result.entries) {
                    const isDir = entry.kind === "dir";
                    rows.push(h("li", {}, h("button", {
                        type: "button", class: "picker-entry", dataset: { kind: entry.kind },
                        title: entry.path,
                        onclick: () => (isDir ? open(entry.path) : close(entry.path)),
                    }, h("span", { class: "picker-icon", "aria-hidden": "true", text: isDir ? "📁" : "📄" }),
                    h("span", { text: entry.name }),
                    !isDir && entry.bytes !== undefined ? h("span", { class: "muted", text: " " + C.dom.fmt(entry.bytes) + " bytes" }) : null)));
                }
                if (!result.entries.length) rows.push(h("li", { class: "muted", text: spec.ext && spec.pick !== "dir" ? "No folder and no " + spec.ext.map((e) => "." + e).join(" or ") + " file here." : "Empty." }));
                if (result.truncated) rows.push(h("li", { class: "muted", text: "Only the first 2,000 entries are shown." }));
                list.replaceChildren(...rows);
                const first = list.querySelector("button");
                if (first) first.focus();
            }

            const form = h("form", { method: "dialog", onsubmit: (e) => e.preventDefault() },
                h("h2", { text: "Choose " + what }),
                spec.ext && spec.pick !== "dir" ? h("p", { class: "muted", text: "Files shown: " + spec.ext.map((e) => "." + e).join(", ") + ". Click a folder to open it." }) : h("p", { class: "muted", text: "Open the folder, then choose “Use this folder”." }),
                where, problem, list,
                h("div", { class: "actions" },
                    h("button", { type: "button", text: "Cancel", onclick: () => close(null) }),
                    useFolder));
            useFolder.addEventListener("click", () => close(current));
            dialog.addEventListener("cancel", () => resolve(null), { once: true });
            dialog.replaceChildren(form);
            dialog.showModal();
            const folderOf = (value) => (value ? value.replace(/[\\/][^\\/]*$/, "") : null);
            open(start ? folderOf(start) : null);
        });
    }

    // ---- The form --------------------------------------------------------
    function control(field, values, lastFolder) {
        const [name, label, kind, required, help, picker] = field;
        const id = "w-" + name;
        let input;
        if (kind === "profile") {
            input = h("select", { id, name, required },
                h("option", { value: "", text: "Choose…" }),
                PROFILES.map(([value, text]) => h("option", { value, text, selected: values[name] === value })));
        } else if (kind === "encoding") {
            input = h("select", { id, name }, ENCODINGS.map((value) => h("option", { value, text: value, selected: (values[name] || "utf-8") === value })));
        } else {
            input = h("input", {
                type: "text", id, name, required, autocomplete: "off", spellcheck: "false",
                value: values[name] || "", "aria-describedby": id + "-help " + id + "-check",
                placeholder: kind === "id" ? "prj_my-study" : (kind === "zone" ? "for example Europe/London" : ""),
                list: kind === "zone" ? "w-zones" : null,
            });
        }
        const check = h("div", { id: id + "-check", class: "field-check", "aria-live": "polite" });
        const browseButton = picker ? h("button", {
            type: "button", class: "browse", text: "Browse…", "aria-label": "Browse for " + label.toLowerCase(),
            onclick: async () => {
                const chosen = await browse(picker, input.value.trim() || lastFolder.value);
                if (chosen) {
                    input.value = chosen;
                    lastFolder.value = chosen;
                    check.replaceChildren();
                    input.removeAttribute("aria-invalid");
                    input.dispatchEvent(new Event("change", { bubbles: true }));
                }
            },
        }) : null;
        return {
            name, input, check,
            node: h("div", { class: "field" + (picker ? " with-browse" : ""), dataset: { field: name } },
                h("label", { for: id, text: label + (required ? "" : " (optional)") }),
                picker ? h("div", { class: "browse-row" }, input, browseButton) : input,
                h("small", { id: id + "-help", class: "muted", text: help }),
                check),
        };
    }

    function form(opts) {
        const values = Object.assign({}, opts.values || {});
        const lastFolder = { value: "" };
        const controls = new Map();
        const groupNodes = GROUPS.map((group) => h("fieldset", { class: "wizard-group" },
            h("legend", { text: group.title }),
            h("p", { class: "muted", text: group.plain }),
            group.fields.map((field) => {
                const c = control(field, values, lastFolder);
                controls.set(c.name, c);
                return c.node;
            })));
        const advanced = ADVANCED.map((field) => {
            const c = control(field, values, lastFolder);
            controls.set(c.name, c);
            return c.node;
        });
        const outcome = h("div", { class: "wizard-outcome", "aria-live": "polite" });
        const checkButton = h("button", { type: "submit", class: "primary", disabled: !!opts.blocked, "data-act-button": "", text: "Check the answers" });

        function answers() {
            const out = {};
            for (const [name, c] of controls) {
                const v = c.input.value.trim();
                if (v) out[name] = v;
            }
            return out;
        }

        function showChecks(checks) {
            for (const c of controls.values()) { c.check.replaceChildren(); c.input.removeAttribute("aria-invalid"); }
            const general = [];
            let firstBad = null;
            for (const check of checks) {
                const c = controls.get(check.field);
                const line = h("p", { class: check.ok ? "check-ok" : "check-bad" },
                    h("span", { "aria-hidden": "true", text: check.ok ? "✓ " : "✗ " }), check.detail);
                if (c) {
                    c.check.replaceChildren(line);
                    if (!check.ok) { c.input.setAttribute("aria-invalid", "true"); if (!firstBad) firstBad = c.input; }
                } else {
                    general.push(line);
                }
            }
            return { general, firstBad };
        }

        async function submit(e) {
            e.preventDefault();
            if (C.app.busy) return;
            outcome.replaceChildren(h("p", { class: "muted", text: "Checking the answers…" }));
            checkButton.disabled = true;
            const answer = await C.api.call("project.draft", answers());
            checkButton.disabled = !!opts.blocked;
            if (!answer.ok) {
                outcome.replaceChildren(C.errors.panel(answer, { dismiss: () => outcome.replaceChildren() }));
                return;
            }
            const result = answer.result;
            const { general, firstBad } = showChecks(result.checks || []);
            if (!result.ready) {
                const bad = (result.checks || []).filter((c) => !c.ok).length;
                outcome.replaceChildren(state("error", bad === 1 ? "One answer needs attention" : bad + " answers need attention",
                    "Each one is marked next to its field. Nothing was written."), ...general);
                if (firstBad) firstBad.focus();
                return;
            }
            const id = answers().project_id;
            const register = h("button", {
                type: "button", class: "primary", "data-act-button": "", text: "Register the study",
                onclick: async (ev) => {
                    const done = await C.actions.act({
                        title: "Register the study?", working: "Registering the study…", done: "The study is registered.",
                        button: ev.currentTarget,
                        lines: ["The study " + id + " is registered from the configuration file the wizard wrote. Every later act of the study reads this file.",
                            h("p", {}, h("code", { text: result.config_path })),
                            h("p", { class: "tech muted", text: "Method project.create · capability RUN" })],
                        method: "project.create", params: { project_id: id, config_path: result.config_path },
                    });
                    if (done === null) return;
                    if (done.ok) { opts.onRegistered(id); return; }
                    outcome.append(C.errors.panel(done, {}));
                },
            });
            outcome.replaceChildren(
                state("ok", "Every answer holds", "The configuration file of the study is written. Read it if you wish, then register the study."),
                ...general,
                h("p", {}, "Configuration file: ", h("code", { text: result.config_path })),
                detail("The configuration file the wizard wrote", h("pre", { class: "raw", text: result.config_text })),
                h("div", { class: "actions" }, register));
            register.focus();
        }

        return h("form", { class: "setup-form wizard", onsubmit: submit, novalidate: true },
            h("datalist", { id: "w-zones" }, ZONES.map((z) => h("option", { value: z }))),
            groupNodes,
            detail("Advanced: only when the installation does not name them", advanced),
            opts.blocked ? h("p", { class: "why", text: opts.blocked }) : null,
            h("div", { class: "actions" }, checkButton),
            outcome);
    }

    C.wizard = { form, browse, GROUPS };
})(window.CRUCIBLE);
