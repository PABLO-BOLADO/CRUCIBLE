// The journey of one run, as the engine's state machine has it
// (crates/crucible-engine/src/machine.rs). Each step says, in plain words,
// what it is for, and, in the engine's words, which method performs it and
// which capability the caller must hold. The interface invents no step.

"use strict";

(function (C) {
    const STEPS = [
        {
            stage: "CREATED", gate: "GATE 1", title: "Read the legacy study",
            plain: "A frozen, hashed copy of the legacy study is taken. Everything after this step is checked against that copy, cell by cell.",
            done: "The legacy study is frozen and fingerprinted.",
            method: "run.create", capability: "RUN", roles: "Operator or Supervisor",
            verb: "Start a run",
        },
        {
            stage: "PLANNED", gate: "GATE 2", title: "Propose the mapping",
            plain: "The engine proposes where every legacy column goes in the target study design, and which ones need a person to look at them.",
            done: "A mapping plan exists and has a hash.",
            method: "gate.plan", capability: "RUN", roles: "Operator or Supervisor",
            verb: "Propose the plan", view: "plan",
        },
        {
            stage: "SIGNED_OFF_1", gate: "Sign-off 1", title: "Approve the mapping",
            plain: "A supervisor reviews and acknowledges the required evidence (the date columns and the required items), reads the plan and signs it. The signature is over the plan's hash: if the plan changes by one character, the signature and its acknowledgements no longer apply.",
            done: "The plan is signed.",
            method: "gate.signoff1", capability: "APPROVE_GATE2", roles: "Supervisor",
            verb: "Sign the plan", signs: "plan_hash", view: "signoffs",
        },
        {
            stage: "TRANSFORMED", gate: "GATE 3 · 3.2", title: "Transform and audit twice",
            plain: "The data is transformed following the signed plan. Two auditors, written independently and in different languages, each recompute the result. They must agree.",
            done: "The transformed data is written and both auditors agree.",
            method: "gate.transform", capability: "RUN", roles: "Operator or Supervisor",
            verb: "Transform", view: "decisions",
        },
        {
            stage: "CHECKED", gate: "GATE 4", title: "Check against the target design",
            plain: "Every transformed value is checked against the rules of the target study design, and the load package is built for the simulated vault (vaultsim).",
            done: "The design checks pass and the package is built.",
            method: "gate.check", capability: "RUN", roles: "Operator or Supervisor",
            verb: "Run the checks",
        },
        {
            stage: "REHEARSED", gate: "GATE 4.5", title: "Rehearse in the test environment",
            plain: "The package is written to a test copy of the simulated vault (vaultsim) and read back. What comes back must equal what was sent.",
            done: "The rehearsal read back clean.",
            method: "gate.rehearse", capability: "RUN", roles: "Operator or Supervisor",
            verb: "Rehearse", view: "outcome",
        },
        {
            stage: "SIGNED_OFF_2", gate: "Sign-off 2", title: "Approve the load",
            plain: "The release owner reads the evidence of the rehearsal and signs it. Nothing is written to the simulated vault (vaultsim) without this signature.",
            done: "The load is approved.",
            method: "gate.signoff2", capability: "APPROVE_GATE4", roles: "Release",
            verb: "Sign the evidence", view: "signoffs",
        },
        {
            stage: "CUTOVER", gate: "Cutover", title: "Record the go / no-go",
            plain: "The cutover record is written: who froze the source, the load window, the rollback criteria and the go decision.",
            done: "The go decision is recorded.",
            method: "gate.cutover", capability: "APPROVE_CUTOVER", roles: "Release",
            verb: "Record the decision", form: "cutover", view: "signoffs",
        },
        {
            stage: "LOADED", gate: "GATE 5", title: "Write the load package",
            plain: "The load package is written for the simulated vault (vaultsim). It is the same content that was rehearsed.",
            done: "The load package is written.",
            method: "gate.load", capability: "LOAD", roles: "Release",
            verb: "Write the package", view: "outcome",
        },
        {
            stage: "VERIFIED", gate: "GATE 5.5", title: "Write to and read back the simulated vault (vaultsim)",
            plain: "The load package is written to the simulated vault (vaultsim) and read back. What comes back (V) is compared with the transformed data (B). Every cell is either equal, changed by a signed rule, or listed in the loss register with its reason.",
            done: "The readback closes with no unexplained cell.",
            method: "gate.verify", capability: "AUDIT_VERIFY + LOAD",
            capabilities: ["AUDIT_VERIFY", "LOAD"], roles: "Release",
            verb: "Verify", view: "outcome",
        },
        {
            stage: "REPORTED", gate: "Report", title: "Sign the final report",
            plain: "The report gathers the figures and hashes of every step, so a reviewer can recompute them.",
            done: "The final report is signed.",
            method: "gate.report", capability: "REPORT", roles: "any role",
            verb: "Write the report",
        },
        {
            stage: "CLOSED", gate: "Close", title: "Close the run",
            plain: "The run is closed. The project's close act then names every run, the loss register and the archive, and needs two signatures.",
            done: "The run is closed.",
            method: "gate.close", capability: "APPROVE_CLOSE", roles: "Supervisor or Release",
            verb: "Close the run", view: "close",
        },
    ];

    const INDEX = new Map(STEPS.map((s, i) => [s.stage, i]));
    // The history writes two stages without the second underscore.
    const norm = (stage) => ({ SIGNED_OFF1: "SIGNED_OFF_1", SIGNED_OFF2: "SIGNED_OFF_2" }[stage] || stage);

    // Where a run stands: how many steps are done and which one is next.
    function position(state) {
        const stage = norm(state.stage);
        const terminal = stage === "ABANDONED" || stage === "SUPERSEDED";
        let reached = INDEX.has(stage) ? INDEX.get(stage) : -1;
        if (terminal) {
            reached = -1;
            for (const entry of state.history || []) {
                const i = INDEX.get(norm(entry.to));
                if (i !== undefined && i > reached) reached = i;
            }
        }
        const next = !terminal && reached + 1 < STEPS.length ? STEPS[reached + 1] : null;
        return { stage, terminal, reached, next, total: STEPS.length };
    }

    function entryFor(state, step) {
        let found = null;
        for (const entry of state.history || []) {
            if (norm(entry.to) === step.stage) found = entry;
        }
        return found;
    }

    // What the person in front of the screen should do now.
    function advice(state, session, source) {
        const pos = position(state);
        if (pos.stage === "SUPERSEDED") {
            const last = (state.history || []).slice(-1)[0];
            return { tone: "info", title: "This run was replaced", text: "A corrective run covers it (" + (last ? (C.labels ? C.labels.prose(last.note) : last.note) : "see the run list") + "). Open the newer run to continue." };
        }
        if (pos.stage === "ABANDONED") {
            return { tone: "info", title: "This run was abandoned", text: "Nothing more can be done on it. Start a new run from the same frozen copy." };
        }
        if (!pos.next) {
            return { tone: "ok", title: "This run is complete", text: "Every step is done and signed. Review the outcome, the loss register and the close act; a reviewer can recompute every hash shown here.", view: "outcome" };
        }
        const step = pos.next;
        if (source === "recorded") {
            return { tone: "info", step, title: "Next: " + step.title, text: step.plain, blocked: "This is a recorded run: it can be read, not changed." };
        }
        const caps = new Set((session && session.capabilities) || []);
        const needed = capabilitiesOf(step);
        const missing = needed.filter((name) => !caps.has(name));
        if (missing.length) {
            return {
                tone: "wait", step, title: "Waiting for: " + step.title,
                text: step.plain,
                blocked: "This step needs the role " + step.roles + " (" +
                    (needed.length > 1 ? "permissions: " : "permission: ") +
                    needed.map((name) => C.labels.plain(name)).join(" and ") + "). You hold: " +
                    (((session && session.roles) || []).join(", ") || "no role") + ". You lack: " +
                    missing.map((name) => C.labels.plain(name)).join(" and ") + ".",
            };
        }
        return { tone: "act", step, title: "Your turn: " + step.title, text: step.plain };
    }

    // Every capability a step needs. A step that needs two (gate.verify needs
    // AUDIT_VERIFY and LOAD) lists both; most need one.
    function capabilitiesOf(step) {
        return step.capabilities && step.capabilities.length ? step.capabilities : [step.capability];
    }

    C.journey = { STEPS, position, entryFor, advice, norm, capabilitiesOf };
})(window.CRUCIBLE);
