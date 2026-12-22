// Choosing a path on this computer.
//
// The interface only reads files the engine host is told about; the native
// file chooser (Tauri's dialog plugin) is used when the shell provides it.
// When the shell does not provide window.__TAURI__.dialog.open, the field
// stays exactly as it was: a plain text box typed by hand.

"use strict";

(function (C) {
    function dialog() {
        const tauri = window.__TAURI__;
        return tauri && tauri.dialog && typeof tauri.dialog.open === "function" ? tauri.dialog : null;
    }

    async function open(options) {
        const d = dialog();
        if (!d) return { ok: false, kind: "unavailable" };
        const opts = options || {};
        try {
            const picked = await d.open({
                multiple: false,
                directory: !!opts.directory,
                title: opts.title || "Choose a file",
            });
            const path = Array.isArray(picked) ? picked[0] : picked;
            if (!path) return { ok: false, kind: "cancelled" };
            return { ok: true, path: String(path) };
        } catch (err) {
            return { ok: false, kind: "error", message: String((err && err.message) || err) };
        }
    }

    // Wraps an existing text input with a Browse… button only when the shell
    // provides dialog.open. Without it the input is returned unchanged.
    function withPicker(input, options) {
        const d = dialog();
        if (!d) return input;
        const opts = options || {};
        const label = opts.label || "path";
        const button = C.dom.h("button", {
            type: "button",
            class: "path-browse",
            text: "Browse…",
            "aria-label": "Browse for the " + label,
        });
        button.addEventListener("click", async () => {
            const picked = await open(opts);
            if (picked.ok) {
                input.value = picked.path;
                input.dispatchEvent(new Event("input", { bubbles: true }));
                input.focus();
            } else if (picked.kind === "error") {
                button.title = "The file chooser could not open: " + picked.message;
            }
        });
        return C.dom.h("div", { class: "path-row" }, input, button);
    }

    C.files = { available: () => !!dialog(), open, withPicker };
})(window.CRUCIBLE);
