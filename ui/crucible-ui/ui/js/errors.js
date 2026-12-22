// One place that turns an answer of the engine host into plain words.
//
// The host answers a refusal with a closed code, an optional reason code and
// a JSON-RPC number. The shell may also pass structured fields in `data`
// (`reason`, `detail`, `failed`). This module never shows the raw string
// "CODE (REASON, code -32000)" to a person: it explains what happened, lists
// the checks that failed, says what to do next, and keeps the codes in a
// folded technical detail (open in Technical mode).

"use strict";

(function (C) {
    const { h, detail, kv } = C.dom;

    const CODE_LIKE = /^[A-Z][A-Z0-9_]*$/;

    const KNOWN = {
        PRECONDITION_FAILED: {
            title: "A condition for this step is not met",
            action: "Nothing was changed. Check what the step needs, then try again.",
        },
        INVARIANT_BROKEN: {
            title: "The engine host refused to continue",
            action: "Nothing was changed. You can try the step again; if it fails again, keep the code below for support.",
        },
        CAPABILITY_DENIED: {
            title: "Your account is not allowed to do this",
            action: "Nothing was changed. Use an account that holds the role this step needs, or ask a supervisor to grant it.",
        },
        STALE: {
            title: "The evidence is out of date",
            action: "Nothing was changed. Go back to the step that produces this evidence and run it again.",
        },
        NOT_FOUND: {
            title: "What this step refers to was not found",
            action: "Nothing was changed. Check that the study and the run still exist, then try again.",
        },
        HASH_MISMATCH: {
            title: "The file fingerprint does not match",
            action: "Nothing was changed. The file on disk is not the exact document that was approved: check the document and approve it again, or use the approved file.",
        },
        SAME_ACTOR_BOTH_APPROVALS: {
            title: "The same account gave both approvals",
            action: "Nothing was changed. The close act needs two different people: a Supervisor and a Release owner, each signing under their own Windows account.",
        },
        EVIDENCE_NOT_ACKNOWLEDGED: {
            title: "Some required evidence has not been acknowledged",
            action: "Nothing was changed. Review the required evidence and acknowledge every date column and required item before signing the plan.",
        },
        DESIGN_CHANGE_NOT_APPROVED: {
            title: "This design change has not been approved",
            action: "Nothing was changed. A Supervisor approves the change document before it is applied; approve it, then try again.",
        },
        DEFERRED_MAPPING: {
            title: "The plan still has mappings waiting for a decision",
            action: "Nothing was changed. Decide every deferred mapping before the plan is signed.",
        },
    };

    const GENERIC = {
        title: "The engine host refused",
        action: "Nothing was changed. You can try the step again.",
    };

    const RECORDED = {
        title: "This is a recorded run",
        action: "This is a recorded run: it can be read, not changed.",
    };

    // Splits "INVARIANT_BROKEN (PRECONDITION_FAILED, code -32000)" into its
    // parts. Text that is not in that shape is kept whole as prose.
    function splitMessage(message) {
        const raw = String(message === null || message === undefined ? "" : message).trim();
        if (!raw) return { raw: "", head: "", rpcCode: null, reason: null, meta: false };
        const m = raw.match(/^(.*?)\s*\(([^()]*)\)\s*$/);
        if (!m) return { raw, head: raw, rpcCode: null, reason: null, meta: false };
        const head = m[1].trim();
        const inside = m[2].trim();
        const tokens = inside.split(",").map((part) => part.trim()).filter(Boolean);
        const rpcMatch = inside.match(/\bcode\s*(-?\d+)/i);
        const rpcCode = rpcMatch ? Number(rpcMatch[1]) : null;
        let reason = null;
        for (const token of tokens) {
            if (/^code\s*-?\d+/i.test(token)) continue;
            if (CODE_LIKE.test(token)) { reason = token; break; }
        }
        if (rpcCode === null && !reason) {
            return { raw, head: raw, rpcCode: null, reason: null, meta: false };
        }
        return { raw, head, rpcCode, reason, meta: true };
    }

    function normFailed(value) {
        if (!value) return [];
        let items = value;
        if (!Array.isArray(items)) {
            if (items && typeof items === "object") {
                if (Array.isArray(items.failed)) items = items.failed;
                else if (Array.isArray(items.items)) items = items.items;
                else if (Array.isArray(items.assertions)) items = items.assertions;
                else items = Object.entries(items).map(([key, val]) =>
                    val && typeof val === "object" ? Object.assign({ id: key }, val) : { id: key, name: String(val) });
            } else {
                items = [items];
            }
        }
        return items.map((item) => {
            if (item === null || item === undefined) return null;
            if (typeof item === "string") return { id: "", name: item };
            if (typeof item === "number") return { id: String(item), name: "" };
            if (typeof item !== "object") return null;
            const id = item.id ?? item.code ?? item.assertion ?? item.number ?? item.num ?? item.key ?? "";
            const name = item.name ?? item.title ?? item.label ?? item.message ?? item.description ?? item.detail ?? "";
            return { id: String(id), name: String(name) };
        }).filter((item) => item && (item.id || item.name));
    }

    function titleKey(code) {
        if (!code) return null;
        const up = String(code).toUpperCase();
        if (up === "CAPABILITY_DENIED") return "CAPABILITY_DENIED";
        if (up === "PRECONDITION_FAILED") return "PRECONDITION_FAILED";
        if (up === "INVARIANT_BROKEN") return "INVARIANT_BROKEN";
        if (up === "NOT_FOUND") return "NOT_FOUND";
        if (up === "STALE" || up.startsWith("STALE_") || up === "PLAN_VERSION_STALE") return "STALE";
        if (up === "HASH_MISMATCH") return "HASH_MISMATCH";
        if (up === "SAME_ACTOR_BOTH_APPROVALS") return "SAME_ACTOR_BOTH_APPROVALS";
        return null;
    }

    function textOf(value) {
        if (value === null || value === undefined) return null;
        if (typeof value === "string") return value.trim() || null;
        if (typeof value === "object") return JSON.stringify(value);
        return String(value);
    }

    function explain(answer) {
        const a = answer || {};
        const nested = a.error && typeof a.error === "object" && a.error.data && typeof a.error.data === "object" ? a.error.data : {};
        const data = Object.assign({}, nested, a.data && typeof a.data === "object" ? a.data : {});
        const parsed = splitMessage(a.message !== undefined ? a.message : data.message);

        const pick = (...names) => {
            for (const name of names) {
                if (a[name] !== undefined && a[name] !== null && a[name] !== "") return a[name];
                if (data[name] !== undefined && data[name] !== null && data[name] !== "") return data[name];
            }
            return null;
        };

        const headCode = CODE_LIKE.test(parsed.head) ? parsed.head : null;
        let answerCode = null;
        if (typeof a.code === "string" && CODE_LIKE.test(a.code)) answerCode = a.code;
        else if (typeof data.code === "string" && CODE_LIKE.test(data.code)) answerCode = data.code;

        let rpcCode = parsed.rpcCode;
        if (rpcCode === null) {
            if (typeof a.code === "number") rpcCode = a.code;
            else if (typeof data.code === "number") rpcCode = data.code;
            else {
                const codeText = pick("code_number", "rpc_code", "error_number");
                if (codeText !== null && /^-?\d+$/.test(String(codeText))) rpcCode = Number(codeText);
            }
        }

        const reasonRaw = pick("reason", "reason_code", "reasonCode");
        let reasonCode = null;
        let reasonText = null;
        if (typeof reasonRaw === "string" && reasonRaw.trim()) {
            if (CODE_LIKE.test(reasonRaw.trim())) reasonCode = reasonRaw.trim();
            else reasonText = reasonRaw.trim();
        } else if (reasonRaw && typeof reasonRaw === "object") {
            reasonText = JSON.stringify(reasonRaw);
        }
        if (!reasonCode && parsed.reason) reasonCode = parsed.reason;

        const detailRaw = pick("detail", "cause", "address");
        const detailText = textOf(detailRaw);
        const exitRaw = pick("exit_code", "exitCode");
        const exitCode = exitRaw === null ? null : String(exitRaw);

        // Choose the plain title from the error code, then the reason code.
        let key = null;
        if (a.kind === "locked" && /recorded run/i.test(parsed.head)) {
            key = "RECORDED";
        } else {
            const hits = [headCode, answerCode, reasonCode].map(titleKey).filter(Boolean);
            key = hits.find((hit) => hit !== "PRECONDITION_FAILED") || hits[0] || null;
            if (!key && a.kind === "locked") key = "CAPABILITY_DENIED";
        }
        // A precondition the host explains in prose, which a person can act on.
        const context = [parsed.raw, a.message, data.message, detailText, textOf(data.address)]
            .filter(Boolean).join(" ");
        if (!key || key === "PRECONDITION_FAILED") {
            if (/not acknowledged|evidence\.ack|EVIDENCE_ACKNOWLEDGED/i.test(context)) key = "EVIDENCE_NOT_ACKNOWLEDGED";
            else if (/DEFERRED mappings/i.test(context)) key = "DEFERRED_MAPPING";
            else if (/DESIGN_CHANGE_APPROVED|design_change\.approve/i.test(context)) key = "DESIGN_CHANGE_NOT_APPROVED";
        }
        const words = key === "RECORDED" ? RECORDED : (KNOWN[key] || GENERIC);

        // The causes that came with the answer, in plain words.
        const causes = [];
        const addCause = (text) => {
            if (!text) return;
            const t = String(text).trim();
            if (!t) return;
            if (causes.some((existing) => existing.toLowerCase() === t.toLowerCase())) return;
            causes.push(t);
        };
        addCause(detailText);
        addCause(reasonText);
        if (parsed.head && !CODE_LIKE.test(parsed.head)) {
            const prose = parsed.meta ? parsed.head : parsed.raw;
            const sameAsAction = prose.toLowerCase() === words.action.toLowerCase();
            const sameAsTitle = prose.toLowerCase() === words.title.toLowerCase();
            if (!sameAsAction && !sameAsTitle && !/^the engine host refused/i.test(prose)) addCause(prose);
        }
        // The recorded-run message is already the explanation.
        if (key === "RECORDED") causes.length = 0;

        const failed = normFailed(pick("failed", "failed_assertions"));

        const technical = [];
        const shownCode = headCode || answerCode || reasonCode || null;
        if (shownCode) technical.push(["Error code", shownCode]);
        if (reasonCode && reasonCode !== shownCode) technical.push(["Reason code", reasonCode]);
        if (rpcCode !== null && rpcCode !== undefined) technical.push(["Code number", String(rpcCode)]);
        if (exitCode !== null) technical.push(["Exit code", exitCode]);
        if (detailText) technical.push(["Detail", detailText]);

        return {
            kind: a.kind === "locked" ? "locked" : (a.kind || "error"),
            title: words.title,
            action: words.action,
            causes,
            failed,
            code: shownCode,
            reasonCode,
            rpcCode,
            technical,
        };
    }

    function technicalDetail(rows) {
        if (!rows.length) return null;
        const el = detail("Technical detail: error code and number",
            kv(rows.map(([label, value]) => [label, h("code", { text: value })])));
        if (C.app && C.app.mode === "technical") el.open = true;
        return el;
    }

    // A persistent panel for a refusal: plain words first, the failed checks
    // listed, the next step, and the codes folded away (open in Technical).
    function panel(answer, opts) {
        const o = opts || {};
        const ex = explain(answer);
        const kind = ex.kind === "locked" ? "locked" : "error";
        const heading = o.title || ex.title;
        const titleNode = h("strong", { class: "error-title", text: heading });
        const head = h("div", { class: "error-head" },
            h("span", { class: "state-icon", "aria-hidden": "true", text: kind === "locked" ? "🔒" : "!" }),
            h("div", { class: "error-body" }, titleNode,
                ex.causes.map((cause) => h("p", { class: "error-cause", text: cause }))));
        const failed = ex.failed.length ? h("div", { class: "failed-list" },
            h("p", { class: "failed-title", text: "Checks that failed" }),
            h("ul", { class: "plain" }, ex.failed.map((item) =>
                h("li", {},
                    item.id ? h("code", { text: item.id }) : null,
                    item.id && item.name ? " " : null,
                    item.name ? h("span", { text: item.name }) : null)))) : null;
        const next = h("p", { class: "error-next", text: o.action || ex.action });
        const tech = technicalDetail(ex.technical);
        const el = h("div", {
            class: "error-panel", dataset: { kind, code: ex.code || "" },
            role: kind === "locked" ? "status" : "alert",
        }, head, failed, next, tech);
        if (o.dismiss) {
            const button = h("button", { type: "button", class: "error-close", text: o.dismissLabel || "Close" });
            button.addEventListener("click", () => {
                try { if (typeof o.dismiss === "function") o.dismiss(); } catch (_) { /* the panel still closes */ }
                el.remove();
            });
            el.append(h("div", { class: "actions" }, button));
        }
        return el;
    }

    C.errors = { explain, panel };
})(window.CRUCIBLE);
