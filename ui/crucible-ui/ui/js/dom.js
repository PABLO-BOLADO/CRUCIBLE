// Small helpers to build the screens without a framework and without ever
// writing markup from data: every text goes through textContent.

"use strict";

(function (C) {
    function h(tag, attrs, ...children) {
        const el = document.createElement(tag);
        for (const [name, value] of Object.entries(attrs || {})) {
            if (value === null || value === undefined || value === false) continue;
            if (name === "class") el.className = value;
            else if (name === "text") el.textContent = value;
            else if (name.startsWith("on")) el.addEventListener(name.slice(2), value);
            else if (name === "dataset") Object.assign(el.dataset, value);
            else el.setAttribute(name, value === true ? "" : value);
        }
        for (const child of children.flat(Infinity)) {
            if (child === null || child === undefined || child === false) continue;
            el.append(child instanceof Node ? child : document.createTextNode(String(child)));
        }
        return el;
    }

    const number = new Intl.NumberFormat("en-US");
    // Only real numbers are formatted: a number, or a numeric string that does
    // not start with a zero (except "0" and "0.x"). Text such as "007", a site
    // code, an identifier or a hash stays exactly as it is.
    const NUMERIC = /^-?(?:0(?:\.\d+)?|[1-9]\d*(?:\.\d+)?)$/;
    const fmt = (v) => {
        if (typeof v === "number") return Number.isFinite(v) ? number.format(v) : String(v);
        if (typeof v === "string" && NUMERIC.test(v)) {
            const n = Number(v);
            if (Number.isFinite(n)) return number.format(n);
        }
        return String(v);
    };

    const isHash = (v) => typeof v === "string" && (/^b3:[A-Za-z0-9_-]{20,}$/.test(v) || /^[0-9a-f]{64}$/.test(v));

    // A digest: shortened for reading, whole on hover, whole in technical mode,
    // and one click copies it. A digest is never a value of the study.
    function hash(value) {
        if (!value) return h("span", { class: "muted", text: "—" });
        const text = String(value);
        const short = text.length > 22 ? text.slice(0, 10) + "…" + text.slice(-6) : text;
        const el = h("button", {
            type: "button", class: "hash", title: text + "\nClick to copy",
            "aria-label": "Digest " + text + ". Click to copy.",
            onclick: async () => {
                try {
                    await navigator.clipboard.writeText(text);
                    el.dataset.copied = "1";
                    setTimeout(() => delete el.dataset.copied, 1200);
                } catch (_) { /* the clipboard may be closed by policy */ }
            },
        }, h("span", { class: "hash-short", text: short }), h("span", { class: "hash-full", text }));
        return el;
    }

    const value = (v) => (isHash(v) ? hash(v) : v === null || v === undefined || v === ""
        ? h("span", { class: "muted", text: "—" }) : typeof v === "object"
            ? h("code", { text: JSON.stringify(v) }) : fmt(v));

    function badge(text, tone) {
        return h("span", { class: "badge", dataset: { tone: tone || "neutral" }, text });
    }

    function table(columns, rows, options) {
        const opts = options || {};
        const thead = h("thead", {}, h("tr", {}, columns.map((c) =>
            h("th", { scope: "col", class: [c.num ? "num" : "", c.class || ""].join(" ").trim() || null, text: c.label }))));
        const tbody = h("tbody", {}, rows.map((row) => h("tr", { class: opts.rowClass ? opts.rowClass(row) : null },
            columns.map((c) => h("td", { class: (c.num ? "num " : "") + (c.class || "") }, c.cell(row))))));
        const el = h("table", { class: "grid" }, opts.caption ? h("caption", { text: opts.caption }) : null, thead, tbody);
        return h("div", { class: "table-wrap" }, el);
    }

    function kv(pairs) {
        return h("dl", { class: "kv" }, pairs.filter(Boolean).map(([k, v, cls]) =>
            h("div", { class: cls || null }, h("dt", { text: k }), h("dd", {}, v instanceof Node ? v : value(v)))));
    }

    // Technical detail that the guided mode folds away and never removes.
    function detail(summary, ...children) {
        return h("details", { class: "tech-detail" }, h("summary", { text: summary }), children);
    }

    function raw(title, document_) {
        return detail(title, h("pre", { class: "raw", text: JSON.stringify(document_, null, 2) }));
    }

    // The states of docs/10 §20.1.
    function state(kind, title, message) {
        const icon = { loading: "…", empty: "∅", error: "!", locked: "🔒", absent: "?", ok: "✓" }[kind] || "";
        return h("div", { class: "state-box", dataset: { state: kind }, role: kind === "error" ? "alert" : "status" },
            h("span", { class: "state-icon", "aria-hidden": "true", text: icon }),
            h("div", {}, h("strong", { text: title }), message ? h("p", { text: message }) : null));
    }

    function failure(answer, what) {
        if (answer.kind === "absent" && answer.missing) {
            return state("empty", what + " is not written yet", "The step that writes it has not run.");
        }
        if (answer.kind === "absent") {
            return state("absent", what + " is not available from this source", answer.message);
        }
        if (C.errors) return C.errors.panel(answer);
        if (answer.kind === "locked") {
            return state("locked", "You cannot see " + what.toLowerCase(), answer.message);
        }
        return state("error", "The engine host refused", answer.message);
    }

    // Who did it: a SID that matches this session becomes the account name;
    // any other SID is shortened, with the full SID in the title. A name stays
    // a name. Never shows a raw long SID as the visible text.
    const SID_RE = /^S-\d+-\d+(?:-\d+)*$/i;
    const isSid = (value) => typeof value === "string" && SID_RE.test(value);

    function sidShort(sid) {
        const parts = String(sid).split("-");
        if (parts.length <= 5) return String(sid);
        return parts.slice(0, 4).join("-") + "…" + parts[parts.length - 1];
    }

    function actor(value) {
        if (value === null || value === undefined || value === "") return h("span", { class: "muted", text: "—" });
        const sess = (C.app && C.app.session) || {};
        const mySid = sess.actor_sid || (sess.actor && sess.actor.sid) || "";
        const myName = sess.actor_name || (sess.actor && sess.actor.name) || "";
        let sid = null;
        let name = null;
        if (typeof value === "object") {
            sid = typeof value.sid === "string" ? value.sid : (isSid(value.identity) ? value.identity : null);
            name = typeof value.name === "string" ? value.name : (typeof value.identity === "string" && !sid ? value.identity : null);
        } else if (isSid(value)) {
            sid = String(value);
        } else {
            name = String(value);
        }
        if (sid) {
            const mine = mySid && sid.toUpperCase() === String(mySid).toUpperCase();
            const title = "Windows SID " + sid;
            if (mine) {
                const show = myName || (name && !isSid(name) ? name : "") || sidShort(sid);
                return h("code", { class: "actor", title, text: show });
            }
            return h("code", { class: "actor", title, text: sidShort(sid) });
        }
        return h("code", { class: "actor", title: name, text: name });
    }

    function bar(parts, legend) {
        const sum = parts.reduce((a, p) => a + p.n, 0) || 1;
        const el = h("div", { class: "bar", role: "img", "aria-label": parts.map((p) => p.label + " " + fmt(p.n)).join(", ") });
        for (const part of parts) {
            if (!part.n) continue;
            const seg = h("span", { class: "bar-seg", dataset: { tone: part.tone }, title: part.label + ": " + fmt(part.n) });
            seg.style.setProperty("flex-grow", String(Math.max(part.n / sum, 0.004)));
            el.append(seg);
        }
        if (!legend) return el;
        return h("div", { class: "bar-block" }, el, h("ul", { class: "legend" }, parts.filter((p) => p.n).map((p) =>
            h("li", {}, h("span", { class: "swatch", dataset: { tone: p.tone }, "aria-hidden": "true" }), p.label + " ", h("strong", { text: fmt(p.n) })))));
    }

    C.dom = { h, fmt, hash, value, badge, table, kv, detail, raw, state, failure, bar, isHash, actor, sidShort };
})(window.CRUCIBLE);
