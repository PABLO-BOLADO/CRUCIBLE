// The two sources of the interface.
//
// live      every answer is a method of the engine host, through the shell.
// recorded  every answer was captured from the engine host for a finished
//           run and is replayed read-only. No method that writes is answered.
//
// Both give the same shape, so no screen knows which one it reads:
//   { ok: true,  result }
//   { ok: false, kind: "locked" | "absent" | "error", message }

"use strict";

window.CRUCIBLE = window.CRUCIBLE || {};

(function (C) {
    const READ_METHODS = new Set([
        "session.hello", "project.list", "project.get", "run.list", "run.state",
        "evidence.get", "audit.events",
    ]);

    function canonical(value) {
        if (Array.isArray(value)) {
            return "[" + value.map(canonical).join(",") + "]";
        }
        if (value && typeof value === "object") {
            return "{" + Object.keys(value).sort()
                .map((k) => JSON.stringify(k) + ":" + canonical(value[k])).join(",") + "}";
        }
        return JSON.stringify(value);
    }

    function recorded(recording) {
        return {
            kind: "recorded",
            note: recording.note || "",
            captured: recording.captured || null,
            async call(method, params) {
                if (!READ_METHODS.has(method)) {
                    return {
                        ok: false, kind: "locked",
                        message: "This is a recorded run. It can be read, not changed.",
                    };
                }
                const answer = recording.answers[method + "|" + canonical(params || {})];
                if (answer === undefined) {
                    return { ok: false, kind: "absent", missing: true, message: "The recording holds no answer for this." };
                }
                return { ok: true, result: answer };
            },
        };
    }

    // Keeps every structured field the shell sends with a refusal (`data`,
    // `code`, `reason`, `detail`, `failed`, ...), so the screen can explain
    // it without parsing the message away.
    function refusal(answer, kind, message) {
        const out = { ok: false, kind, message };
        for (const name of ["code", "data", "reason", "reason_code", "detail", "failed", "failed_assertions", "exit_code", "rpc_code", "error"]) {
            if (answer[name] !== undefined && answer[name] !== null) out[name] = answer[name];
        }
        return out;
    }

    function live(invoke) {
        return {
            kind: "live",
            async connect() {
                window.__lastHostMethod = "connect";
                const answer = await invoke("connect", { image: null });
                if (answer.kind !== "ready") {
                    return refusal(answer, answer.kind, answer.message);
                }
                return { ok: true, result: answer };
            },
            async call(method, params) {
                window.__lastHostMethod = method;
                const answer = await invoke("call", { method, params: params || {} });
                if (answer.kind === "ready") {
                    return { ok: true, result: answer.result };
                }
                const message = String(answer.message || "");
                if (message.includes("METHOD_NOT_FOUND")) {
                    return { ok: false, kind: "absent", message: "This engine host does not answer " + method + "." };
                }
                if (/\bNOT_FOUND\b/.test(message)) {
                    // The gate that writes it has not run: not a failure.
                    return { ok: false, kind: "absent", missing: true, message };
                }
                return refusal(answer, answer.kind === "locked" ? "locked" : "error", message);
            },
            criteria: () => {
                window.__lastHostMethod = "criteria";
                return invoke("criteria");
            },
        };
    }

    C.transport = { recorded, live, READ_METHODS };
})(window.CRUCIBLE);
