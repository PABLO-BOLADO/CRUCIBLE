// CRUCIBLE — project presentation: what the program is, how it works, what
// it has proved, and why it is worth having. For a technical audience in a
// clinical data migration team. Speaker notes carry the talk.
//
//   node project.js <output.pptx>     then   python finish.py <output.pptx>

const L = require("./lib");
const { HEX, M, W } = L;

async function build(file) {
  const pres = L.deck("CRUCIBLE — project presentation", "Project presentation");
  const C = L.C;
  const add = (master, section) => pres.addSlide({ masterName: master, sectionTitle: section });
  const sections = ["Opening", "How it works", "Evidence", "Value and next steps"];
  let section = 0;
  const begin = () => pres.addSection({ title: sections[section++] });

  // 1 — Title --------------------------------------------------------------
  begin();
  let s = add("DARK", "Opening");
  L.text(s, "MIGRATION FACTORY  ·  LEGACY EDC → VAULT EDC", { x: M, y: 1.45, w: 9, h: 0.3, fontSize: 13, bold: true, charSpacing: 3, color: C.accent1, step: 1, label: "kicker" });
  L.text(s, "CRUCIBLE", { x: M, y: 1.85, w: 10, h: 1.25, fontSize: 80, fontFace: L.THEME.headFontFace, charSpacing: 10, color: C.background1, step: 2, effect: "rise", label: "name" });
  L.text(s, "A deterministic, auditable program that moves a clinical study cell by cell — and proves it.", { x: M, y: 3.25, w: 8.4, h: 1.0, fontSize: 22, color: C.accent5, step: 3, label: "sub" });
  L.rail(s, { x: 0.85, y: 5.05, w: 11.6, dark: true, step: 4 });
  L.text(s, "SIGN-OFF 1", { x: 0.85 + 2 * 1.45 - 0.8, y: 5.6, w: 1.6, h: 0.3, fontSize: 11, bold: true, charSpacing: 2, color: C.accent1, align: "center", step: 9, label: "so1" });
  L.text(s, "SIGN-OFF 2", { x: 0.85 + 6 * 1.45 - 0.8, y: 5.6, w: 1.6, h: 0.3, fontSize: 11, bold: true, charSpacing: 2, color: C.accent1, align: "center", step: 9, label: "so2" });
  L.text(s, "Project presentation  ·  December 2026", { x: M, y: 6.75, w: 6, h: 0.3, fontSize: 12, color: C.accent4, step: 10, label: "date" });
  s.addNotes("CRUCIBLE is a migration factory for clinical studies that live in legacy EDC systems and must move into Vault EDC. The rail at the bottom is the whole idea in one line: nine gates, and two of them — in amber — are human signatures. Nothing is written to the simulated vault (vaultsim) without both. In the next twenty minutes: the problem, how the program works, what it has proved on test data, what it is not yet, and why it is worth having.");

  // 2 — The problem --------------------------------------------------------
  s = add("CONTENT", "Opening");
  L.kicker(s, "The problem");
  L.title(s, "About 170 studies wait in legacy EDC systems");
  const problem = [
    ["LuFiles", "~170", "studies in the backlog, many of them live, moved today with bespoke tooling per study"],
    ["LuMicroscope", "1 cell", "is the unit of value: one line can be a clinical finding a table-level check never sees"],
    ["LuCalculator", "0", "tolerance for lost precision: one dropped decimal in a lab value can invalidate a result"],
  ];
  const pw = (W - 2 * M - 2 * 0.35) / 3;
  for (const [i, [icon, big, label]] of problem.entries()) {
    const x = M + i * (pw + 0.35);
    L.card(s, { x, y: 1.95, w: pw, h: 2.75, line: HEX.line, step: i + 1, label: "card" + i });
    await L.iconDisc(s, { x: x + 0.35, y: 2.3, name: icon, step: i + 1, effect: "rise", label: "icon" + i });
    L.text(s, big, { x: x + 0.35, y: 3.05, w: pw - 0.7, h: 0.8, fontSize: 46, bold: true, color: C.text1, step: i + 1, effect: "rise", label: "big" + i });
    L.text(s, label, { x: x + 0.35, y: 3.85, w: pw - 0.7, h: 0.75, fontSize: 15, color: C.accent4, step: i + 1, effect: "rise", label: "label" + i });
  }
  L.card(s, { x: M, y: 5.0, w: W - 2 * M, h: 1.45, fill: C.background2, lift: false, step: 4, effect: "fade", label: "band" });
  await L.iconDisc(s, { x: M + 0.3, y: 5.38, d: 0.6, name: "LuTriangleAlert", fill: C.accent6, step: 4, effect: "fade", label: "warn" });
  L.text(s, "A bad load into a GxP system is hard to undo — and it stays in the audit trail.", { x: M + 1.15, y: 5.2, w: 10.7, h: 0.42, fontSize: 18, bold: true, color: C.text1, step: 4, label: "warn-t" });
  L.text(s, "Regulators expect the legacy audit trail, queries and signatures to be handled, not dropped: EMA guideline on computerised systems (2023, §6.10, §6.12); FDA Q&A on electronic systems (2024, Q5, Q8).", { x: M + 1.15, y: 5.68, w: 10.7, h: 0.6, fontSize: 13, color: C.accent4, step: 4, label: "warn-s" });
  s.addNotes("The team that does this work faces a backlog of about 170 studies, today moved with tooling written per study. Three facts make it hard. The unit of value is the cell, not the table: a count that matches can still hide a wrong value. Precision is not negotiable: a lab value that loses a decimal is a different result. And the target is a GxP system: a bad load is hard to undo and leaves its trace in the audit trail. Regulators also expect the legacy audit trail, queries and signatures to be handled, not silently dropped.");

  // 3 — Scripts vs a process ------------------------------------------------
  s = add("CONTENT_TINT", "Opening");
  L.kicker(s, "Why a new approach");
  L.title(s, "Migration is a verifiable process, not a script");
  await L.iconDisc(s, { x: M, y: 1.82, d: 0.5, name: "LuFileText", fill: C.accent4, step: 1, effect: "fade", label: "h1" });
  L.text(s, "Per-study scripts", { x: M + 0.65, y: 1.9, w: 4.5, h: 0.4, fontSize: 18, bold: true, color: C.accent4, step: 1, label: "h1t" });
  await L.iconDisc(s, { x: 7.05, y: 1.82, d: 0.5, name: "LuShieldCheck", fill: C.accent1, step: 1, effect: "fade", label: "h2" });
  L.text(s, "CRUCIBLE", { x: 7.7, y: 1.9, w: 4.5, h: 0.4, fontSize: 18, bold: true, color: C.text1, step: 1, label: "h2t" });
  const rows = [
    ["Bespoke code for every study", "One engine, configured by source profile and mapping template"],
    ["Counts that match at table level", "Every cell read back from the target and compared, item by item"],
    ["Decisions buried in the code", "Every decision recorded and signed over a hash"],
    ["“It looks right”", "Two independent auditors must agree, digest for digest"],
    ["A dropped column goes unnoticed", "Every source column ends in exactly one proven outcome"],
  ];
  for (const [i, [before, after]] of rows.entries()) {
    const y = 2.55 + i * 0.82;
    L.card(s, { x: M, y, w: W - 2 * M, h: 0.68, line: HEX.line, lift: false, step: i + 2, label: "row" + i });
    L.text(s, before, { x: M + 0.3, y, w: 5.6, h: 0.68, fontSize: 16, color: C.accent4, valign: "middle", step: i + 2, effect: "rise", label: "b" + i });
    s.addImage({ data: await L.icon("LuArrowRight", HEX.amber), x: 6.4, y: y + 0.19, w: 0.3, h: 0.3, objectName: L.tag(i + 2, "rise", "arrow" + i), altText: "becomes" });
    L.text(s, after, { x: 7.05, y, w: 5.4, h: 0.68, fontSize: 16, bold: true, color: C.text1, valign: "middle", step: i + 2, effect: "rise", label: "a" + i });
  }
  s.addNotes("Earlier attempts — study-specific Python scripts, dbt as a global layer — do not attack the root of the problem. Migrating is not writing a script: it is a process with states, evidence and human control. And with a backlog, it must be repeatable: the same quality for every study, run by few people. Each row here is a failure mode of the script approach and the mechanism CRUCIBLE uses instead.");

  // 4 — The central commitment ----------------------------------------------
  s = add("CONTENT_DARK", "Opening");
  L.kicker(s, "The central commitment", true);
  L.title(s, "Every cell of A ends up in exactly one place");
  L.card(s, { x: M, y: 2.25, w: 2.75, h: 2.7, fill: C.text2, lift: false, step: 1, label: "A" });
  await L.iconDisc(s, { x: M + 0.3, y: 2.55, name: "LuDatabase", step: 1, effect: "fade", label: "Ai" });
  L.text(s, "Legacy study · A", { x: M + 0.3, y: 3.35, w: 2.3, h: 0.4, fontSize: 18, bold: true, color: C.background1, step: 1, label: "At" });
  L.text(s, "Every cell has an address and a keyed digest", { x: M + 0.3, y: 3.8, w: 2.25, h: 0.9, fontSize: 14, color: C.accent5, step: 1, label: "Ab" });
  const outcomes = [
    ["Consumed into B", C.accent2],
    ["Dropped — with a reason", C.text2],
    ["Rejected — with a reason", C.text2],
    ["Quarantined — with a reason", C.text2],
  ];
  for (const [i, [label, fill]] of outcomes.entries()) {
    const y = 2.1 + i * 0.78;
    s.addShape("line", { x: 3.35, y: Math.min(3.6, y + 0.3), w: 0.75, h: Math.abs(y + 0.3 - 3.6) || 0.001, flipV: y + 0.3 < 3.6, line: { color: HEX.muted, width: 1.25 }, objectName: L.tag(2, "fade", "link" + i) });
    s.addShape("roundRect", { x: 4.1, y, w: 4.2, h: 0.6, rectRadius: 0.3, fill: { color: fill }, line: { type: "none" }, objectName: L.tag(3 + i, "rise", "out" + i) });
    L.text(s, label, { x: 4.4, y, w: 3.7, h: 0.6, fontSize: 16, bold: i === 0, color: C.background1, valign: "middle", step: 3 + i, effect: "rise", label: "outt" + i });
  }
  s.addShape("line", { x: 8.3, y: 2.4, w: 0.85, h: 1.2, line: { color: HEX.green, width: 1.5, endArrowType: "triangle" }, objectName: L.tag(7, "fade", "toB") });
  L.card(s, { x: 9.15, y: 2.25, w: W - M - 9.15, h: 2.7, fill: C.text2, lift: false, step: 7, label: "B" });
  await L.iconDisc(s, { x: 9.45, y: 2.55, name: "LuFileCheck", fill: C.accent2, step: 7, effect: "fade", label: "Bi" });
  L.text(s, "Transformed · B", { x: 9.45, y: 3.35, w: 3.1, h: 0.4, fontSize: 18, bold: true, color: C.background1, step: 7, label: "Bt" });
  L.text(s, "Every cell has a declared origin in A", { x: 9.45, y: 3.8, w: 3.0, h: 0.9, fontSize: 14, color: C.accent5, step: 7, label: "Bb" });
  L.text(s, "Every reason is kept in the loss register, signed item by item at sign-off 2.", { x: 4.1, y: 5.25, w: 8.6, h: 0.4, fontSize: 15, color: C.accent1, step: 8, label: "reg" });
  L.text(s, "Not a promise: an invariant checked at every gate, with a hard failure — the bidirectional coverage matrix.", { x: M, y: 6.05, w: W - 2 * M, h: 0.4, fontSize: 15, color: C.accent5, step: 9, label: "inv" });
  s.addNotes("This is the sentence the whole design serves. Every cell of the legacy study, A, ends in exactly one of four places: consumed into the transformed data, B, or dropped, rejected or quarantined — each with a recorded reason. And the other direction: every cell of B has a declared origin in A, so nothing appears from nowhere. It is checked at every gate as the bidirectional coverage matrix, and a break is a hard failure, not a warning. What does not reach the target is listed in the loss register, which is signed item by item.");

  // 5 — Section: how it works -----------------------------------------------
  begin();
  s = add("SECTION", "How it works");
  s.addText("How it works", { placeholder: "title" });
  s.addText("Nine gates, two signatures, two auditors", { placeholder: "body" });
  s.addShape("rect", { x: 0, y: 0, w: 0.01, h: 0.01, fill: { color: C.text1 }, line: { type: "none" }, objectName: "T_push" });
  L.rail(s, { x: 0.85, y: 5.6, w: 11.6, dark: true, step: 1, labels: false, d: 0.28 });
  s.addNotes("Now the mechanism: the gates a study goes through, the two places where a person signs, and the two programs that must agree before anything is loaded.");

  // 6 — The nine gates -------------------------------------------------------
  s = add("CONTENT", "How it works");
  L.kicker(s, "The journey");
  L.title(s, "Nine gates from the first read to the close act");
  const gx = 0.95, gw = 11.43, gap = gw / 8;
  L.rail(s, { x: gx, y: 3.25, w: gw, dark: false, step: 1, d: 0.56 });
  const names = ["Preconditions", "Extract and index", "Evaluate and map", "Transform · Auditor 1", "Blind Auditor 2", "Final reconciliation", "Rehearse in test", "Load", "Read back and reconcile"];
  names.forEach((n, i) => {
    L.text(s, n, { x: gx + i * gap - 0.68, y: 3.95, w: 1.36, h: 0.75, fontSize: 13, color: C.text1, align: "center", step: 2 + Math.floor(i / 2), label: "gname" + i });
  });
  for (const [i, gate, head, body] of [[2, "2", "SIGN-OFF 1", "The Supervisor signs the plan's hash"], [6, "4.5", "SIGN-OFF 2", "Release signs the rehearsal evidence"]]) {
    const cx = gx + i * gap;
    L.card(s, { x: cx - 1.35, y: 1.8, w: 2.7, h: 1.0, fill: C.background1, line: HEX.amber, lift: false, step: 7, label: "so" + gate });
    L.text(s, head, { x: cx - 1.2, y: 1.9, w: 2.4, h: 0.3, fontSize: 12, bold: true, charSpacing: 2, color: C.accent1, step: 7, label: "soh" + gate });
    L.text(s, body, { x: cx - 1.2, y: 2.2, w: 2.4, h: 0.55, fontSize: 14, color: C.text1, step: 7, label: "sob" + gate });
    s.addShape("line", { x: cx, y: 2.8, w: 0, h: 0.45, line: { color: HEX.amber, width: 1.5 }, objectName: L.tag(7, "fade", "sol" + gate) });
  }
  L.card(s, { x: M, y: 5.2, w: W - 2 * M, h: 1.3, fill: C.background2, lift: false, step: 8, effect: "fade", label: "facts" });
  const facts = [["LuFingerprint", "Every gate leaves sealed, hashed evidence"], ["LuBan", "A failed gate stops the run, with an exit code and a reason"], ["LuRefreshCw", "Nothing is retried or worked around behind the user's back"]];
  for (const [i, [icon, t]] of facts.entries()) {
    const x = M + 0.3 + i * 4.0;
    await L.iconDisc(s, { x, y: 5.55, d: 0.55, name: icon, fill: C.text1, step: 8, effect: "fade", label: "f" + i });
    L.text(s, t, { x: x + 0.75, y: 5.45, w: 3.0, h: 0.8, fontSize: 15, color: C.text1, valign: "middle", step: 8, label: "ft" + i });
  }
  s.addNotes("Gate 0 checks the machine: the data root is not synchronised, the volume is encrypted, the executables' signature profile, free disk. Gate 1 reads the legacy export once, read-only, and gives every cell an address. Gate 2 proposes the mapping by context from a versioned template — never by column name — and ends in sign-off 1. Gate 3 transforms in sealed blocks; gate 3.2 runs the second auditor blind. Gate 4 reconciles; 4.5 rehearses the load in the test environment and ends in sign-off 2. Gate 5 writes the load package; gate 5.5 writes it to the simulated vault (vaultsim) and reads it back, reconciling value by value. Each gate seals its evidence; a failure stops the run with an exit code and a reason.");

  // 7 — Architecture ---------------------------------------------------------
  s = add("CONTENT_TINT", "How it works");
  L.kicker(s, "Architecture");
  L.title(s, "One engine host, thin clients, one door to the target");
  // source
  L.card(s, { x: M, y: 2.95, w: 3.1, h: 2.2, step: 1, label: "src" });
  await L.iconDisc(s, { x: M + 0.25, y: 3.2, d: 0.55, name: "LuDatabase", fill: C.accent4, step: 1, effect: "rise", label: "srci" });
  L.text(s, "Legacy export", { x: M + 0.95, y: 3.27, w: 2.0, h: 0.4, fontSize: 17, bold: true, step: 1, effect: "rise", label: "srct" });
  L.text(s, "CDISC ODM 1.3.2 and SAS XPT, profile generic_odm. Read once, read-only.", { x: M + 0.25, y: 3.95, w: 2.65, h: 1.05, fontSize: 14, color: C.accent4, step: 1, effect: "rise", label: "srcb" });
  s.addShape("line", { x: 3.7, y: 4.05, w: 0.65, h: 0, line: { color: HEX.muted, width: 1.5, endArrowType: "triangle" }, objectName: L.tag(2, "wipe", "a1") });
  // engine
  L.card(s, { x: 4.35, y: 2.95, w: 4.65, h: 2.2, line: HEX.amber, step: 3, label: "eng" });
  await L.iconDisc(s, { x: 4.6, y: 3.15, d: 0.55, name: "LuServerCog", step: 3, effect: "rise", label: "engi" });
  L.text(s, "Engine host", { x: 5.3, y: 3.12, w: 3.5, h: 0.38, fontSize: 18, bold: true, step: 3, effect: "rise", label: "engt" });
  L.text(s, "Rust · 7 crates · one per machine", { x: 5.3, y: 3.48, w: 3.5, h: 0.3, fontSize: 13, color: C.accent4, step: 3, effect: "rise", label: "engs" });
  ["Gates 0 → 5.5", "Hash-chained ledger", "Sealed, hashed artifacts", "Keys wrapped with DPAPI"].forEach((t, i) => {
    const x = 4.6 + (i % 2) * 2.12, y = 4.0 + Math.floor(i / 2) * 0.52;
    s.addShape("roundRect", { x, y, w: 2.02, h: 0.4, rectRadius: 0.2, fill: { color: C.background2 }, line: { type: "none" }, objectName: L.tag(3, "rise", "engc" + i) });
    L.text(s, t, { x, y, w: 2.02, h: 0.4, fontSize: 12, color: C.text1, align: "center", valign: "middle", step: 3, effect: "rise", label: "engct" + i });
  });
  s.addShape("line", { x: 9.0, y: 4.05, w: 0.65, h: 0, line: { color: HEX.muted, width: 1.5, endArrowType: "triangle" }, objectName: L.tag(4, "wipe", "a2") });
  // target
  L.card(s, { x: 9.65, y: 2.95, w: W - M - 9.65, h: 2.2, step: 5, label: "tgt" });
  await L.iconDisc(s, { x: 9.9, y: 3.2, d: 0.55, name: "LuServer", fill: C.accent3, step: 5, effect: "rise", label: "tgti" });
  L.text(s, "Vault EDC", { x: 10.6, y: 3.27, w: 2.0, h: 0.4, fontSize: 17, bold: true, step: 5, effect: "rise", label: "tgtt" });
  L.text(s, "Through a sink: a package in vaultsim's own format, built from public documentation and never validated against the real EDC Migrator, or the public API shapes. Today: the simulated vault (vaultsim), a local test double.", { x: 9.9, y: 3.9, w: 2.65, h: 1.2, fontSize: 12, color: C.accent4, step: 5, effect: "rise", label: "tgtb" });
  // clients
  L.card(s, { x: 4.35, y: 1.7, w: 4.65, h: 0.78, step: 6, label: "cli" });
  s.addImage({ data: await L.icon("LuMonitor", HEX.ink), x: 4.6, y: 1.92, w: 0.34, h: 0.34, objectName: L.tag(6, "rise", "clii1"), altText: "interface" });
  L.text(s, "Interface · Tauri 2", { x: 5.02, y: 1.7, w: 1.9, h: 0.78, fontSize: 14, bold: true, valign: "middle", step: 6, effect: "rise", label: "clit1" });
  s.addImage({ data: await L.icon("LuTerminal", HEX.ink), x: 7.0, y: 1.92, w: 0.34, h: 0.34, objectName: L.tag(6, "rise", "clii2"), altText: "command line" });
  L.text(s, "crucible-cli", { x: 7.42, y: 1.7, w: 1.5, h: 0.78, fontSize: 14, bold: true, valign: "middle", step: 6, effect: "rise", label: "clit2" });
  s.addShape("line", { x: 6.675, y: 2.48, w: 0, h: 0.47, line: { color: HEX.muted, width: 1.5, endArrowType: "triangle", beginArrowType: "triangle" }, objectName: L.tag(6, "fade", "a3") });
  L.text(s, "JSON-RPC over a local named pipe; the caller's role is checked on all 63 methods", { x: 9.2, y: 1.72, w: 3.5, h: 0.8, fontSize: 13, color: C.accent4, step: 6, label: "pipe" });
  // verifier
  s.addShape("line", { x: 6.675, y: 5.15, w: 0, h: 0.45, line: { color: HEX.muted, width: 1.5, endArrowType: "triangle", beginArrowType: "triangle" }, objectName: L.tag(7, "fade", "a4") });
  L.card(s, { x: 4.35, y: 5.6, w: 4.65, h: 0.85, step: 7, label: "ver" });
  await L.iconDisc(s, { x: 4.6, y: 5.75, d: 0.55, name: "LuScale", fill: C.accent2, step: 7, effect: "rise", label: "veri" });
  L.text(s, "verifier-py · Auditor 2, Python standard library only", { x: 5.3, y: 5.6, w: 3.6, h: 0.85, fontSize: 14, bold: true, valign: "middle", step: 7, effect: "rise", label: "vert" });
  // notes
  const notes = [[M, "LuLink", "Every act is an event in a chain of hashes"], [9.65, "LuScanSearch", "The target is read back and compared item by item"]];
  for (const [i, [x, icon, t]] of notes.entries()) {
    s.addImage({ data: await L.icon(icon, HEX.amber), x, y: 5.78, w: 0.4, h: 0.4, objectName: L.tag(8, "fade", "ni" + i), altText: icon.replace(/^Lu/, "") });
    L.text(s, t, { x: x + 0.55, y: 5.62, w: 2.5, h: 0.75, fontSize: 13, color: C.text1, valign: "middle", step: 8, label: "nt" + i });
  }
  s.addNotes("One engine host per machine owns the data root. The interface and the command line are thin clients: they talk to the host over a local named pipe, and the host checks the caller's Windows account and role on every one of its 63 methods. The source is read once, read-only, through a source profile — today generic_odm, CDISC ODM with SAS transport files. The target is reached only through a sink. In this build the target is the simulated vault (vaultsim), a local test double of Vault EDC; its package format is written from public documentation and never validated against the real EDC Migrator, and no real Vault connection exists yet. The second auditor is a separate Python program that shares no code with the engine.");

  // 8 — Two auditors -------------------------------------------------------
  s = add("CONTENT", "How it works");
  L.kicker(s, "Verification");
  L.title(s, "Two programs, written apart, must agree digest for digest");
  const auditors = [
    [M, "AUDITOR 1", "The engine", "Rust. Transforms the study in sealed blocks and commits to its digests before it sees the other answer.", "LuServerCog", C.accent1],
    [7.43, "AUDITOR 2", "verifier-py", "Python, standard library only. Its own hashing and its own operations: it recomputes from the source and shares no code with the engine.", "LuScale", C.accent2],
  ];
  for (const [i, [x, k, n, body, icon, fill]] of auditors.entries()) {
    const step = i === 0 ? 1 : 3;
    L.card(s, { x, y: 1.95, w: 5.3, h: 3.3, line: HEX.line, step, label: "aud" + i });
    await L.iconDisc(s, { x: x + 0.35, y: 2.3, name: icon, fill, step, effect: "rise", label: "audi" + i });
    L.text(s, k, { x: x + 1.15, y: 2.3, w: 3, h: 0.28, fontSize: 12, bold: true, charSpacing: 2, color: C.accent4, step, effect: "rise", label: "audk" + i });
    L.text(s, n, { x: x + 1.15, y: 2.55, w: 3.8, h: 0.5, fontSize: 24, bold: true, step, effect: "rise", label: "audn" + i });
    L.text(s, body, { x: x + 0.35, y: 3.3, w: 4.6, h: 1.1, fontSize: 15, color: C.accent4, step, effect: "rise", label: "audb" + i });
    L.chip(s, "b3:GMtSXm5…6kyf3o", { x: x + 0.35, y: 4.55, w: 2.6, step: step + 1, label: "audc" + i });
  }
  s.addShape("ellipse", { x: 6.165, y: 3.1, w: 1.0, h: 1.0, fill: { color: C.accent1 }, line: { type: "none" }, objectName: L.tag(5, "zoom", "eq") });
  L.text(s, "=", { x: 6.165, y: 3.08, w: 1.0, h: 1.0, fontSize: 40, bold: true, color: C.background1, align: "center", valign: "middle", step: 5, effect: "zoom", label: "eqt" });
  L.card(s, { x: M, y: 5.55, w: W - 2 * M, h: 1.0, fill: C.background2, lift: false, step: 6, effect: "fade", label: "stop" });
  await L.iconDisc(s, { x: M + 0.3, y: 5.75, d: 0.6, name: "LuBan", fill: C.accent6, step: 6, effect: "fade", label: "stopi" });
  L.text(s, "One differing digest stops the run. There is no fallback to a single auditor.", { x: M + 1.15, y: 5.62, w: 10.8, h: 0.4, fontSize: 17, bold: true, step: 6, label: "stopt" });
  L.text(s, "Auditor 2 recomputes the transformation and the lineage closure; a root written by the engine alone stays null until verifier-py recomputes it.", { x: M + 1.15, y: 6.02, w: 10.8, h: 0.4, fontSize: 14, color: C.accent4, step: 6, label: "stops" });
  s.addNotes("Two programs, written independently and in two languages, compute the same result. The engine commits to its digests before it sees the verifier's answer, so it cannot adjust to it. If one digest differs, the run stops; if the verifier cannot start, the step fails — there is no quiet fallback to a single auditor. Honest scope: the lineage root is written null until verifier-py recomputes the closure; the engine alone never fills it.");

  // 9 — Principles ----------------------------------------------------------
  s = add("CONTENT_TINT", "How it works");
  L.kicker(s, "Design principles");
  L.title(s, "Six rules the engine will not break");
  const rules = [
    ["LuCalculator", "No floats", "D13", "Exact decimals: a laboratory value keeps every digit."],
    ["LuDices", "No clock, no dice", "D2", "Same input, same hashes: no clock, no unseeded randomness."],
    ["LuCircleHelp", "No guessing", "D10", "Ambiguity becomes a defect a person decides, never a default."],
    ["LuSigma", "Three kinds of empty", "D11", "NULL, the empty string and a sentinel code are never collapsed."],
    ["LuArchive", "No silent loss", "D16", "Every source column ends in exactly one proven outcome."],
    ["LuUsers", "Policies, not rows", "D9", "People decide rules for a column or a site; review lists stay in the tens."],
  ];
  const rw = (W - 2 * M - 2 * 0.3) / 3;
  for (const [i, [icon, t, code, body]] of rules.entries()) {
    const x = M + (i % 3) * (rw + 0.3), y = 1.9 + Math.floor(i / 3) * 2.3;
    L.card(s, { x, y, w: rw, h: 2.05, step: i + 1, label: "rule" + i });
    await L.iconDisc(s, { x: x + 0.3, y: y + 0.3, d: 0.55, name: icon, step: i + 1, effect: "rise", label: "rulei" + i });
    L.chip(s, code, { x: x + rw - 0.95, y: y + 0.35, w: 0.65, h: 0.32, size: 11, step: i + 1, effect: "rise", label: "rulec" + i });
    L.text(s, t, { x: x + 0.3, y: y + 1.0, w: rw - 0.6, h: 0.4, fontSize: 18, bold: true, step: i + 1, effect: "rise", label: "rulet" + i });
    L.text(s, body, { x: x + 0.3, y: y + 1.4, w: rw - 0.6, h: 0.6, fontSize: 14, color: C.accent4, step: i + 1, effect: "rise", label: "ruleb" + i });
  }
  L.text(s, "Sixteen principles in docs/00-vision.md, each with the failure it prevents.", { x: M, y: 6.55, w: 9, h: 0.3, fontSize: 12, color: C.accent4, step: 7, label: "cap" });
  s.addNotes("Six of the sixteen design principles, the ones a clinical reviewer cares about most. No binary floating point anywhere a business value passes. No clock and no unseeded randomness, so the same input always gives the same hashes — that is what makes the evidence recomputable. No guessing: an ambiguous date becomes a defect a person decides. NULL, empty and a sentinel code like 99 are three different things. Nothing is lost silently. And people decide policies — how to read dates at site 002 — not ten thousand rows one by one.");

  // 10 — Human control -----------------------------------------------------
  s = add("CONTENT", "How it works");
  L.kicker(s, "Human control");
  L.title(s, "The person decides. The program proves.");
  const control = [
    ["LuPenLine", "Two sign-offs, each over a hash", "One over the mapping plan, one over the rehearsal. Change one character and it no longer applies."],
    ["LuUserCheck", "Four roles, checked on every method", "Operator, Supervisor, Release, Auditor. No one approves their own work alone."],
    ["LuKeyRound", "Identity from the Windows account", "Taken from the connection itself, never from a typed name."],
    ["LuLink", "A chained audit trail", "Every act links to the one before it by hash; crucible-cli audit verify recomputes it."],
  ];
  for (const [i, [icon, t, body]] of control.entries()) {
    const y = 1.9 + i * 1.18;
    await L.iconDisc(s, { x: M, y, d: 0.55, name: icon, step: i + 1, effect: "rise", label: "ci" + i });
    L.text(s, t, { x: M + 0.75, y: y - 0.04, w: 5.0, h: 0.38, fontSize: 17, bold: true, step: i + 1, effect: "rise", label: "ct" + i });
    L.text(s, body, { x: M + 0.75, y: y + 0.36, w: 5.0, h: 0.7, fontSize: 14, color: C.accent4, step: i + 1, effect: "rise", label: "cb" + i });
  }
  await L.screen(s, "signoffs.jpg", { x: 6.55, y: 1.9, w: 6.18, step: 5, caption: "The sign-offs screen: who signed which hash" });
  s.addNotes("Automation never takes control away from people. There are two sign-offs and each is over a hash, so a signature covers exactly one version of the evidence. Four roles are checked by the host on every call, and separation of duties is enforced: the close needs a Supervisor and a Release owner. The identity is the Windows account of the connection, not something a user types. And every act is chained by hash into the audit trail, which any auditor can recompute with one command. On the right, the real sign-offs screen of a closed run.");

  // 11 — Built for Vault EDC -------------------------------------------------
  s = add("CONTENT_TINT", "How it works");
  L.kicker(s, "Built for the target");
  L.title(s, "Designed around how Vault EDC behaves");
  const vault = [
    ["The study design is the contract", "Never adds a form or an item; proposes a design change with evidence."],
    ["Codelists take codes, in fixed formats", "Sends codes, not labels; dates as yyyy-MM-dd, with UN for unknown parts."],
    ["Edit checks and derivations run after the load", "Their effects are classified as RULE_EFFECT, not as differences."],
    ["The legacy audit trail is not migrated", "Kept as a certified ODM 1.3.2 archive with join keys."],
    ["Migration reports give counts", "The target is read back and reconciled item by item."],
    ["The loader drops partial hierarchies silently", "HIERARCHY_INCOMPLETE stops them before the load."],
  ];
  for (const [i, [fact, answer]] of vault.entries()) {
    const x = M + (i % 3) * (rw + 0.3), y = 1.85 + Math.floor(i / 3) * 2.4;
    L.card(s, { x, y, w: rw, h: 2.2, step: i + 1, label: "v" + i });
    L.text(s, "IN VAULT EDC", { x: x + 0.3, y: y + 0.22, w: 2.5, h: 0.25, fontSize: 11, bold: true, charSpacing: 2, color: C.accent4, step: i + 1, effect: "rise", label: "vk" + i });
    L.text(s, fact, { x: x + 0.3, y: y + 0.5, w: rw - 0.6, h: 0.65, fontSize: 16, bold: true, step: i + 1, effect: "rise", label: "vf" + i });
    L.text(s, "CRUCIBLE", { x: x + 0.3, y: y + 1.2, w: 2.5, h: 0.25, fontSize: 11, bold: true, charSpacing: 2, color: C.accent2, step: i + 1, effect: "rise", label: "vc" + i });
    L.text(s, answer, { x: x + 0.3, y: y + 1.45, w: rw - 0.6, h: 0.65, fontSize: 14, color: C.text1, step: i + 1, effect: "rise", label: "va" + i });
  }
  L.text(s, "From public documentation only. Behaviour not yet confirmed against a real Vault is marked unverified in the design documents.", { x: M, y: 6.62, w: W - 2 * M, h: 0.3, fontSize: 12, color: C.accent4, step: 7, label: "cap" });
  s.addNotes("The design follows how Vault EDC behaves according to its public documentation. The study design is the contract: CRUCIBLE never adds forms or items by itself; when clinical source data has no target item, it proposes a design change with evidence, for the sponsor to approve. Codelists take codes, dates take a fixed format. Vault rules fire after the load, so their effects are classified separately instead of being reported as migration differences. The pre-migration audit trail is not migrated into Vault, so it is archived as certified ODM with join keys. The vendor's reports give counts, so CRUCIBLE reads the target back item by item. Anything not confirmed by a real spike is marked unverified in the documents.");

  // 12 — Section: evidence -------------------------------------------------
  begin();
  s = add("SECTION", "Evidence");
  s.addText("Evidence", { placeholder: "title" });
  s.addText("What runs today, and what it proved", { placeholder: "body" });
  s.addShape("rect", { x: 0, y: 0, w: 0.01, h: 0.01, fill: { color: C.text1 }, line: { type: "none" }, objectName: "T_push" });
  L.rail(s, { x: 0.85, y: 5.6, w: 11.6, dark: true, step: 1, labels: false, d: 0.28 });
  s.addNotes("What exists today, measured from the repository and from the runs — not promised.");

  // 13 — What runs today -----------------------------------------------------
  s = add("CONTENT_DARK", "Evidence");
  L.kicker(s, "What runs today", true);
  L.title(s, "Measured, not promised");
  const stats = [
    ["1,160", "cargo tests in the static inventory (status: to be executed)"],
    ["199", "pytest tests in the static inventory (status: to be executed)"],
    ["83", "requirements traced to tests (INVENTORY_SUMMARY.json)"],
    ["63", "engine methods, each behind a role check"],
    ["1,279,000", "source rows in the largest study"],
    ["9", "test sets: 7 sources and 2 target designs, 2 built from real public data"],
  ];
  for (const [i, [big, label]] of stats.entries()) {
    const x = M + (i % 3) * (rw + 0.3), y = 1.9 + Math.floor(i / 3) * 2.2;
    L.card(s, { x, y, w: rw, h: 1.95, fill: C.text2, lift: false, step: i + 1, effect: "rise", label: "stat" + i });
    L.text(s, big, { x: x + 0.35, y: y + 0.3, w: rw - 0.7, h: 0.85, fontSize: 44, bold: true, color: i === 4 ? C.accent1 : C.background1, step: i + 1, effect: "rise", label: "sb" + i });
    L.text(s, label, { x: x + 0.35, y: y + 1.18, w: rw - 0.7, h: 0.6, fontSize: 15, color: C.accent5, step: i + 1, effect: "rise", label: "sl" + i });
  }
  L.text(s, "End to end against the simulated vault (vaultsim). Static inventory counts (INVENTORY_SUMMARY.json); the executed OQ record of 22 December 2026 has 1,294 tests passed.", { x: M, y: 6.45, w: W - 2 * M, h: 0.3, fontSize: 12, color: C.accent4, step: 7, label: "cap" });
  s.addNotes("These are static-inventory counts: 1,160 cargo tests, 199 pytest tests and 83 requirements traced; the executed OQ record of 22 December 2026 has 1,294 tests passed, 0 failed, 65 ignored and 0 deviations. The engine host has 63 methods, each behind a capability check. The largest study has 1,279,000 source rows. There are nine test sets: seven sources and two target designs, two of them built from real public data. All of it runs against the simulated vault (vaultsim).");

  // 14 — B_poor results -------------------------------------------------------
  s = add("CONTENT", "Evidence");
  L.kicker(s, "Result · the defect-laden study (B_poor)");
  L.title(s, "The simulated vault (vaultsim) reads back clean, cell by cell");
  L.card(s, { x: M, y: 1.85, w: 6.7, h: 3.75, line: HEX.line, lift: false, step: 1, effect: "fade", label: "chartbg" });
  s.addChart(pres.charts.BAR, [{ name: "Cells", labels: ["Read back equal", "Already in the target", "Changed by a signed rule"], values: [99335, 7740, 515] }], {
    x: M + 0.15, y: 1.95, w: 6.4, h: 3.55, barDir: "bar",
    showTitle: true, title: "Cells of the simulated vault (vaultsim), read back after the load", titleFontSize: 14, titleColor: HEX.ink, titleFontFace: "+mn-lt",
    chartColors: [HEX.green], showValue: true, dataLabelPosition: "outEnd", dataLabelFontSize: 13, dataLabelColor: HEX.ink, dataLabelFormatCode: "#,##0", dataLabelFontFace: "+mn-lt",
    catAxisLabelColor: HEX.ink, catAxisLabelFontSize: 13, catAxisLabelFontFace: "+mn-lt", catAxisOrientation: "maxMin",
    valAxisHidden: true, valGridLine: { style: "none" }, catGridLine: { style: "none" }, valAxisMaxVal: 115000,
    barGapWidthPct: 60, showLegend: false, objectName: L.tag(2, "wipe", "chart"), altText: "Bar chart: 99,335 cells read back equal, 7,740 already in the target, 515 changed by a signed rule",
  });
  const zeros = ["cells that read back different", "cells missing in the target", "unexpected cells in the target", "cells with no explanation"];
  const zw = (W - M - 7.6 - 0.3) / 2;
  for (const [i, label] of zeros.entries()) {
    const x = 7.6 + (i % 2) * (zw + 0.3), y = 1.85 + Math.floor(i / 2) * 1.95;
    L.card(s, { x, y, w: zw, h: 1.75, line: HEX.line, step: 3 + i, label: "zero" + i });
    L.text(s, "0", { x: x + 0.3, y: y + 0.2, w: 1.0, h: 0.8, fontSize: 44, bold: true, color: C.accent2, step: 3 + i, effect: "rise", label: "zn" + i });
    s.addImage({ data: await L.icon("LuCircleCheck", HEX.green), x: x + zw - 0.65, y: y + 0.32, w: 0.38, h: 0.38, objectName: L.tag(3 + i, "rise", "zc" + i), altText: "verified" });
    L.text(s, label, { x: x + 0.3, y: y + 1.0, w: zw - 0.5, h: 0.6, fontSize: 14, color: C.accent4, step: 3 + i, effect: "rise", label: "zl" + i });
  }
  L.card(s, { x: M, y: 5.85, w: W - 2 * M, h: 0.7, fill: C.background2, lift: false, step: 7, effect: "fade", label: "strip" });
  L.text(s, [
    { text: "11,258", options: { bold: true } }, { text: " rows loaded   ·   " },
    { text: "2", options: { bold: true } }, { text: " not loaded, each in the register   ·   " },
    { text: "31", options: { bold: true } }, { text: " register entries   ·   " },
    { text: "5", options: { bold: true } }, { text: " design changes" },
  ], { x: M + 0.3, y: 5.85, w: W - 2 * M - 0.6, h: 0.7, fontSize: 14, align: "center", valign: "middle", step: 7, label: "stript" });
  s.addNotes("B_poor is the study built to be difficult: partial dates, sentinel codes, unit drift, wrong hyphens, duplicates and orphans. After the load, the simulated vault (vaultsim) was read back and every cell is accounted for: 99,335 read back equal, 7,740 were already in the target, 515 were changed by a signed rule (R01 3, R02 512). The four figures that must be zero are zero. 11,258 rows were loaded; 2 rows were not loaded and each is in the 31-entry loss register with its reason. 462 rows decided LOAD_SUPPLEMENTAL were loaded whole into supplemental forms, and the two collision subjects were topped up without overwriting their casebooks: 50 of 50 casebooks written (48 new, 2 topped up), casebook version 6, five design changes.");

  // 15 — C_massive -------------------------------------------------------------
  s = add("CONTENT_TINT", "Evidence");
  L.kicker(s, "Result · phase III scale (C_massive)");
  L.title(s, "At 1,279,000 rows, every expected figure matched");
  L.card(s, { x: M, y: 1.85, w: 3.9, h: 4.55, fill: C.text1, lift: false, step: 1, label: "prof" });
  L.text(s, "XP-301 · SYNTHETIC PHASE III", { x: M + 0.35, y: 2.1, w: 3.3, h: 0.3, fontSize: 11, bold: true, charSpacing: 2, color: C.accent1, step: 1, effect: "rise", label: "profk" });
  [["48", "sites"], ["6,000", "subjects"], ["1,279,000", "source rows"], ["7", "source datasets"]].forEach(([n, l], i) => {
    L.text(s, n, { x: M + 0.35, y: 2.55 + i * 0.93, w: 3.3, h: 0.55, fontSize: 30, bold: true, color: C.background1, step: 2 + i, effect: "rise", label: "pn" + i });
    L.text(s, l, { x: M + 0.35, y: 3.07 + i * 0.93, w: 3.3, h: 0.3, fontSize: 13, color: C.accent5, step: 2 + i, effect: "rise", label: "pl" + i });
  });
  const head = (t, align = "left") => ({ text: t, options: { bold: true, color: HEX.paper, fill: { color: HEX.ink2 }, align } });
  const ok = { text: "✓", options: { color: HEX.green, bold: true, align: "center" } };
  const tableRows = [
    [head("Check"), head("Expected", "right"), head("OK", "center")],
    ...[
      ["Casebooks written", "6,000"], ["Casebooks already in the target", "20"], ["Casebook version after the design change", "2"],
      ["Queries carried", "9,558"], ["Queries not transferable", "312"], ["Changed by a signed rule (run_3)", "67,212"],
      ["Rows rejected / held at run_2", "6 / 23"], ["Rows rejected / held at close (run_3)", "0 / 0"],
    ].map(([c, v]) => [{ text: c }, { text: v, options: { align: "right", bold: true } }, ok]),
  ];
  s.addTable(tableRows, { x: 4.8, y: 1.85, w: W - M - 4.8, colW: [5.1, 1.5, 0.7], rowH: 0.42, fontSize: 13, fontFace: L.THEME.bodyFontFace, color: HEX.ink, fill: { color: HEX.paper }, border: { type: "solid", pt: 0.75, color: HEX.line }, valign: "middle", margin: [0, 0.12, 0, 0.12], objectName: L.tag(6, "fade", "table") });
  L.text(s, "Values read back equal: 10,818,150 after run_3 (10,817,901 after run_2). Row status after run_3: 1,279,000 LOADED_CREATED, 0 held, 0 rejected.", { x: 4.8, y: 5.82, w: 7.9, h: 0.45, fontSize: 12.5, color: C.text1, step: 7, label: "vals" });
  s.addImage({ data: await L.icon("LuTriangleAlert", HEX.amber), x: 4.8, y: 6.38, w: 0.34, h: 0.34, objectName: L.tag(7, "fade", "memi"), altText: "warning" });
  L.text(s, "GATE 3 peak memory on C_massive misses the 6 GB target: 11,243.1 MiB working set, 14,046.0 MB private commit (2026-12-21/22).", { x: 5.25, y: 6.3, w: 7.5, h: 0.55, fontSize: 12.5, color: C.text1, valign: "middle", step: 7, label: "mem" });
  s.addNotes("C_massive is the reference case: a synthetic phase III study with 48 sites, 6,000 subjects and 1,279,000 source rows, including a design change mid-study. The run went from the host through every gate, and each expected figure matched: 6,000 casebooks written, 20 already in the target, 9,558 queries carried, 312 not transferable and archived, 67,212 changes by signed rules after run_3 (67,206 after run_2), and 10,818,150 values read back equal after run_3. The first pass left 6 rows rejected and 23 held; the corrective child run run_3 loaded them, leaving 1,279,000 rows LOADED_CREATED, 0 held and 0 rejected. The honest part: GATE 3 peak memory on this machine is above the 6 GB target — 11,243.1 MiB peak working set and 14,046.0 MB peak private commit, measured in the resident run of 21-22 December 2026.");

  // 16 — Test sets -------------------------------------------------------------
  s = add("CONTENT", "Evidence");
  L.kicker(s, "Test data");
  L.title(s, "Nine test sets; every figure is reproducible");
  const setsHead = (t) => ({ text: t, options: { bold: true, color: HEX.paper, fill: { color: HEX.ink2 } } });
  const setRows = [
    [setsHead("Set"), setsHead("Role"), setsHead("Figures (EXPECTED.json; measured where noted)")],
    ...[
      ["V_vault", "Target design (XP-301)", "8 forms, 75 items, 20 pre-existing casebooks"],
      ["A_control", "Clean control (CDISC pilot)", "306 subjects; 226,543 input rows; 1,079,604 values read back equal"],
      ["B_poor", "Seeded defects", "50 subjects; 99,335 equal; 515 rule effects; 5 design changes"],
      ["C_massive", "Scale (XP-301)", "6,000 subjects; 1,279,000 rows; 10,818,150 equal"],
      ["N_nhanes", "Real CDC NHANES 2017–18", "300 subjects; 69,969 input rows; 160,620 equal (2026-12-14)"],
      ["R_rave", "Synthetic Rave shape (rwslib)", "12 subjects; 232 ItemData; 12 signatures"],
      ["I_inform", "Synthetic InForm shape", "10 subjects; 40 forms; 240 ItemData"],
      ["R_ist", "Real IST-1 v2 (ODC-By) in Rave shape", "759 patients of 25 hospitals; 72,177 ItemData"],
      ["V_ist", "Target design for IST-1", "25 sites; 4 events; 9 forms; empty vault"],
    ].map((r) => r.map((v, j) => ({ text: v, options: j === 0 ? { fontFace: L.MONO, bold: true } : {} }))),
  ];
  s.addTable(setRows, { x: M, y: 1.78, w: W - 2 * M, colW: [1.35, 3.05, 7.73], rowH: 0.45, fontSize: 11.5, fontFace: L.THEME.bodyFontFace, color: HEX.ink, fill: { color: HEX.paper }, border: { type: "solid", pt: 0.75, color: HEX.line }, valign: "middle", margin: [0, 0.08, 0, 0.08], objectName: L.tag(6, "fade", "table") });
  L.text(s, "Each set carries the figures it must match at close; a run that differs in one number fails. Synthetic or public data only, no PHI; attribution in testdata/README.txt and docs/25 §9. Every host run was executed on 2026-12-18 and 2026-12-21 (RESULTS.md §14).", { x: M, y: 6.42, w: W - 2 * M, h: 0.45, fontSize: 11.5, color: C.accent4, step: 6, label: "cap" });
  s.addNotes("Every figure in this presentation is reproducible: each test set is generated by script from a fixed seed (or built from public data) and carries the figures a run must match at close. V_vault is the target design for XP-301; A_control comes from the public CDISC pilot study and shows a clean migration; B_poor carries a catalogue of seeded, realistic defects; C_massive brings volume. N_nhanes and R_ist are built from real public data: CDC NHANES 2017–2018 survey data, and the International Stroke Trial IST-1 version 2, which adds a real audit trail of published corrections under the ODC-By licence. R_rave and I_inform are synthetic source sets in the shapes of Medidata Rave and Oracle InForm exports, every element cited and marked unverified against real exports; V_ist is the target design for IST-1. Data are synthetic or public, with no PHI, and the measured values are unchanged.");

  // 17 — Interface -------------------------------------------------------------
  s = add("CONTENT_TINT", "Evidence");
  L.kicker(s, "The interface");
  L.title(s, "One interface, two ways of reading it");
  await L.screen(s, "overview_full.jpg", { x: M, y: 1.85, w: 5.9, step: 1, caption: "Guided mode: the overview of a closed study", crop: [0, 0] });
  await L.screen(s, "loss_tech_full.jpg", { x: W - M - 5.9, y: 1.85, w: 5.9, step: 3, caption: "Technical mode: the loss register with reason codes", crop: [0, 0] });
  L.text(s, [{ text: "Guided  ", options: { bold: true } }, { text: "plain words and the next action", options: { color: HEX.muted } }], { x: M, y: 6.0, w: 5.9, h: 0.35, fontSize: 15, step: 2, label: "c1" });
  L.text(s, [{ text: "Technical  ", options: { bold: true } }, { text: "every hash and reason code", options: { color: HEX.muted } }], { x: W - M - 5.9, y: 6.0, w: 5.9, h: 0.35, fontSize: 15, step: 4, label: "c2" });
  L.text(s, "Same screens, same facts: the switch (key t) changes the detail, never the data.", { x: M, y: 6.45, w: W - 2 * M, h: 0.3, fontSize: 12, color: C.accent4, step: 5, label: "cap" });
  s.addNotes("One interface for two audiences. Guided mode, on the left, speaks plain English and always shows the next action and the role that must take it — for a study manager or a reviewer. Technical mode, on the right, shows every hash and reason code — for the person who has to prove it. It is the same screen and the same data; one key switches between them. The separate user guide walks through every screen.");

  // New — H-265 and H-266 -----------------------------------------------------
  s = add("CONTENT", "Evidence");
  L.kicker(s, "What reaches the vault · H-265 and H-266");
  L.title(s, "Every row and column with information reaches the vault");
  const h265Cards = [
    ["LuFileStack", "H-265 · a column with no casebook item", "Goes RAW-exact into its dataset's supplemental form <FORM>SUPP, through the reviewed design-change path."],
    ["LuListTree", "H-266 · a row the casebook cannot take", "Loaded whole into <FORM>SUPP: every source column as exact text, plus SUPPREASON (decision and reference) and SUPPSRCKEY (the row's source key)."],
    ["LuLayers", "H-266 · a subject already in the target", "The site's casebooks are never overwritten; the legacy rows are added as new supplemental instances (a top-up)."],
  ];
  const hcw = (W - 2 * M - 2 * 0.25) / 3;
  for (const [i, [icon, t, body]] of h265Cards.entries()) {
    const x = M + i * (hcw + 0.25);
    L.card(s, { x, y: 1.8, w: hcw, h: 2.1, line: HEX.line, step: i + 1, label: "hcard" + i });
    await L.iconDisc(s, { x: x + 0.25, y: 2.05, d: 0.5, name: icon, fill: C.accent1, step: i + 1, effect: "rise", label: "hicon" + i });
    L.text(s, t, { x: x + 0.85, y: 1.98, w: hcw - 1.05, h: 0.65, fontSize: 12.5, bold: true, step: i + 1, effect: "rise", label: "ht" + i });
    L.text(s, body, { x: x + 0.25, y: 2.78, w: hcw - 0.5, h: 1.0, fontSize: 12.5, color: C.accent4, step: i + 1, effect: "rise", label: "hb" + i });
  }
  const h265Stats = [
    ["0", "ARCHIVED_ONLY rows in B_poor and C_massive"],
    ["5", "design changes in B_poor (DC-B_poor-01..05), casebook version 6"],
    ["50 of 50", "casebooks written: 48 new + 2 topped up (never overwritten)"],
    ["462", "rows decided LOAD_SUPPLEMENTAL, loaded whole in supplemental forms"],
  ];
  const hsw2 = (W - 2 * M - 3 * 0.25) / 4;
  for (const [i, [big, label]] of h265Stats.entries()) {
    const x = M + i * (hsw2 + 0.25), y = 4.12;
    L.card(s, { x, y, w: hsw2, h: 1.55, fill: C.background2, lift: false, step: 4 + i, effect: "fade", label: "hstat" + i });
    L.text(s, big, { x: x + 0.25, y: y + 0.15, w: hsw2 - 0.5, h: 0.58, fontSize: 28, bold: true, color: C.text1, step: 4 + i, effect: "rise", label: "hsb" + i });
    L.text(s, label, { x: x + 0.25, y: y + 0.76, w: hsw2 - 0.5, h: 0.68, fontSize: 11.5, color: C.accent4, step: 4 + i, effect: "rise", label: "hsl" + i });
  }
  L.text(s, "B_poor (EXPECTED.json): 11,258 rows loaded, 2 rows NO_INFORMATION, 31 register entries, 0 ARCHIVED_ONLY. N_nhanes (measured 2026-12-14): 157 source columns (1 a, 119 b, 37 supplemental), 37 supplemental items in DC-N_nhanes-04, 160,620 cells read back equal, 0 held. A design change creates the supplemental form when the design lacks one: the design is expanded rather than a datum lost.", { x: M, y: 5.98, w: W - 2 * M, h: 0.8, fontSize: 11.5, color: C.accent4, step: 8, label: "hcap" });
  s.addNotes("H-265 and H-266 answer the question where a datum goes when the casebook has no place for it. Under H-265 a source column with data and no casebook item is carried RAW-exact in its dataset's supplemental form, a form whose name ends in SUPP, through the normal design-change path reviewed item by item. Under H-266 the same is true for a row the casebook cannot take: every source column is loaded whole as exact text plus SUPPREASON, the decision and its reference, and SUPPSRCKEY, the row's source key. When the subject already has site-entered casebooks in the target, those casebooks are never overwritten: the legacy rows are added beside them as new supplemental instances, a top-up. In B_poor that gives 5 design changes, casebook version 6, 50 of 50 casebooks written with 2 topped up, 462 rows decided LOAD_SUPPLEMENTAL, 11,258 rows loaded and 0 ARCHIVED_ONLY. In C_massive zero rows and zero columns are archived only. In N_nhanes 157 source columns are accounted for: 1 in the casebook, 119 mapped, 37 in five supplemental forms, with 160,620 cells read back equal in the measured run of 2026-12-14.");

  // New — W0 -----------------------------------------------------------------
  s = add("CONTENT_TINT", "Evidence");
  L.kicker(s, "Integrity of approvals and sealed files · W0");
  L.title(s, "Approvals over hashes, two identities at the close");
  const w0Cards = [
    ["LuStamp", "Approval is over the document's hash", "design_change.approve records DESIGN_CHANGE_APPROVED over the BLAKE3 of the change file; apply checks that hash again. Review fields in the file are no longer the authority."],
    ["LuFileInput", "External sign-offs from their documents", "signoff.attach reads the document, hashes it with BLAKE3, refuses a different declared hash and archives it under signoffs/<hash>.bin. Sign-off 1 requires EVIDENCE_ACKNOWLEDGED for every date column and required item."],
    ["LuUsers", "Two identities close the project", "The close act needs two different accounts; the single-identity test mode is declared and off by default. Gate 3.2 commits to the auditors' real computed verdicts."],
    ["LuShieldCheck", "Atomic sealed writes", "B, the close act, design copies and packages are written temp file, fsync, rename, with directory flush on Windows; a design, plan or side stream that cannot be read is an error, never a silent fallback."],
  ];
  const w0w = (W - 2 * M - 0.3) / 2;
  for (const [i, [icon, t, body]] of w0Cards.entries()) {
    const x = M + (i % 2) * (w0w + 0.3);
    const y = 1.8 + Math.floor(i / 2) * 2.22;
    L.card(s, { x, y, w: w0w, h: 2.02, line: HEX.line, step: i + 1, label: "w0c" + i });
    await L.iconDisc(s, { x: x + 0.25, y: y + 0.22, d: 0.5, name: icon, fill: C.accent1, step: i + 1, effect: "rise", label: "w0i" + i });
    L.text(s, t, { x: x + 0.88, y: y + 0.18, w: w0w - 1.1, h: 0.42, fontSize: 15.5, bold: true, step: i + 1, effect: "rise", label: "w0t" + i });
    L.text(s, body, { x: x + 0.88, y: y + 0.64, w: w0w - 1.1, h: 1.25, fontSize: 12.5, color: C.accent4, step: i + 1, effect: "rise", label: "w0b" + i });
  }
  L.text(s, "Negative tests: approval absent, hash mismatch, same actor, missing acknowledgement, deleted chain or act, and a rule that does not explain the readback. The second blind audit engine items 1–14 are closed (roadmap W0).", { x: M, y: 6.38, w: W - 2 * M, h: 0.4, fontSize: 11.5, color: C.accent4, step: 6, label: "w0cap" });
  s.addNotes("W0 closed the integrity findings of the blind audit. A design change is approved over the hash of its document, not over review fields the file carries; an external sign-off is attached from the document itself, which the host hashes and archives; sign-off 1 requires explicit acknowledgement of every date column and required item; and the close act needs two different identities, with a single-identity mode only in the declared test harness. Auditor 1 and verifier-py compute their verdicts rather than trusting a field, and Gate 3.2 commits to those real verdicts. Sealed files are written atomically with fsync and a directory flush where the platform allows, and an unreadable design, plan or side stream is an error. The negative tests prove each refusal, and items 1 to 14 of the second blind audit engine are closed.");

  // New — W2 -----------------------------------------------------------------
  s = add("CONTENT", "Evidence");
  L.kicker(s, "Random realistic defects · W2");
  L.title(s, "Twenty injector kinds: what is caught, what cannot be");
  const w2Head = (t, align = "left") => ({ text: t, options: { bold: true, color: HEX.paper, fill: { color: HEX.ink2 }, align } });
  const w2Rows = [
    [w2Head("Set / seed"), w2Head("Injected"), w2Head("Expected", "right"), w2Head("Other", "right"), w2Head("Not found", "right"), w2Head("Silent", "right")],
    ...[
      ["A_control, seed 7, before", "2,384", "122", "490", "788", "984"],
      ["A_control, seed 7, after", "2,384", "1,243", "883", "1", "257"],
      ["A_control, seed 11, after", "2,384", "1,245", "878", "2", "259"],
      ["N_nhanes, seed 7, before", "157", "21", "17", "22", "97"],
      ["N_nhanes, seed 7, after", "157", "108", "24", "4", "21"],
      ["N_nhanes, seed 11, after", "157", "105", "24", "3", "25"],
    ].map((r) => r.map((v, j) => ({ text: v, options: j === 0 ? {} : { align: "right" } }))),
  ];
  s.addTable(w2Rows, { x: M, y: 1.8, w: 7.35, colW: [2.55, 1.0, 1.0, 0.85, 1.0, 0.95], rowH: 0.45, fontSize: 11.5, fontFace: L.THEME.bodyFontFace, color: HEX.ink, fill: { color: HEX.paper }, border: { type: "solid", pt: 0.75, color: HEX.line }, valign: "middle", margin: [0, 0.08, 0, 0.08], objectName: L.tag(1, "fade", "w2table") });
  L.text(s, "Expected = reason code expected; Other = a different reason code; Silent = loaded silently with the altered value. 20 kinds, weights configurable; determinism by named seed streams.", { x: M, y: 5.05, w: 7.35, h: 0.8, fontSize: 11.5, color: C.accent4, step: 2, label: "w2tcap" });
  L.card(s, { x: 8.15, y: 1.8, w: W - M - 8.15, h: 4.4, fill: C.background2, lift: false, step: 2, effect: "fade", label: "w2side" });
  L.text(s, "CAUGHT FROM THE SOURCE AND THE RULES", { x: 8.4, y: 1.98, w: 4.1, h: 0.3, fontSize: 10.5, bold: true, charSpacing: 2, color: C.accent2, step: 2, label: "w2ck" });
  L.text(s, "Dates (partial, impossible, future, site format), ranges, decimal shifts and commas, unit swaps, codelist typos, whitespace, mojibake, duplicates, key conflicts, orphan subjects, subject-key shape, visit mislabel, missing required values; mirrored in verifier-py.", { x: 8.4, y: 2.3, w: 4.1, h: 1.25, fontSize: 12, color: C.text1, step: 2, label: "w2ct" });
  L.text(s, "DECLARED UNDETECTABLE WITHOUT EXTERNAL KNOWLEDGE", { x: 8.4, y: 3.62, w: 4.1, h: 0.3, fontSize: 10.5, bold: true, charSpacing: 2, color: C.accent1, step: 3, label: "w2uk" });
  L.text(s, "Timezone shifts (±1 h is valid); truncated free text (no dictionary); censor markers in text results; missing values on optional columns; unit swaps where both units are allowed; unambiguous site date formats; mixed subject-id shapes without a declared pattern.", { x: 8.4, y: 3.94, w: 4.1, h: 2.1, fontSize: 12, color: C.text1, step: 3, label: "w2ut" });
  L.text(s, "Results from delivery/RESULTS.md §9 (injected_variant_runs_from_the_host, release build); per-kind table in docs/25 §11.3; residual classes in KNOWN_LIMITATIONS §2c.", { x: M, y: 6.35, w: W - 2 * M, h: 0.5, fontSize: 11, color: C.accent4, step: 4, label: "w2cap" });
  s.addNotes("W2 added a deterministic injector with twenty realistic defect kinds and a scorer that reads the engine's own run artifacts. The table compares where the engine stood at the start of W2 with the final engine on two seeds, the second being a hold-out. On A_control, expected detections rose from 122 to 1,243 of 2,384 cells on seed 7; on N_nhanes from 21 to 108 of 157. The cells that remain loaded silently are the declared classes that cannot be told from valid data without external knowledge: a one-hour timezone shift, truncated free text, censor markers in text results, missing values on optional columns, unit swaps where both units are allowed, unambiguous site date formats, and mixed subject-id shapes without a declared pattern. Both the Rust engine and verifier-py implement the checks and agreed on every run.");

  // New — W2 per-kind table ----------------------------------------------------
  s = add("CONTENT_TINT", "Evidence");
  L.kicker(s, "Random realistic defects · W2 per kind");
  L.title(s, "Detection by injector kind, after the final engine");
  const w2kHead = (t, align = "left") => ({ text: t, options: { bold: true, color: HEX.paper, fill: { color: HEX.ink2 }, align } });
  const w2Kinds = [
    ["subject_id_format", "0/57/0/0", "0/57/0/0", "—", "—"],
    ["date_format_site", "0/447/0/0", "0/447/0/0", "6/0/3/0", "6/0/3/0"],
    ["partial_date", "113/0/0/0", "113/0/0/0", "9/0/0/0", "9/0/0/0"],
    ["impossible_date", "113/0/0/0", "113/0/0/0", "9/0/0/0", "9/0/0/0"],
    ["future_date", "113/0/0/0", "113/0/0/0", "9/0/0/0", "9/0/0/0"],
    ["unit_swap", "0/82/1/30", "0/79/1/33", "0/9/0/0", "0/9/0/0"],
    ["decimal_shift", "113/0/0/0", "113/0/0/0", "9/0/0/0", "8/0/0/1"],
    ["decimal_comma", "113/0/0/0", "113/0/0/0", "9/0/0/0", "9/0/0/0"],
    ["out_of_range", "113/0/0/0", "113/0/0/0", "9/0/0/0", "9/0/0/0"],
    ["codelist_typo", "87/26/0/0", "86/27/0/0", "8/1/0/0", "8/1/0/0"],
    ["whitespace", "0/91/0/0", "0/91/0/0", "0/7/0/0", "0/7/0/0"],
    ["mojibake", "0/91/0/0", "0/91/0/0", "0/7/0/0", "0/7/0/0"],
    ["truncated_text", "0/89/0/2", "0/86/0/5", "0/0/0/7", "0/0/0/7"],
    ["missing_required", "70/0/0/43", "73/0/1/39", "8/0/0/1", "6/0/0/3"],
    ["visit_mislabel", "91/0/0/0", "91/0/0/0", "7/0/0/0", "7/0/0/0"],
    ["censored_lab", "0/0/0/91", "0/0/0/91", "0/0/1/6", "0/0/0/7"],
    ["timezone_shift", "0/0/0/91", "0/0/0/91", "0/0/0/7", "0/0/0/7"],
    ["exact_duplicate", "113/0/0/0", "113/0/0/0", "9/0/0/0", "9/0/0/0"],
    ["key_conflict", "91/0/0/0", "91/0/0/0", "7/0/0/0", "7/0/0/0"],
    ["orphan_record", "113/0/0/0", "113/0/0/0", "9/0/0/0", "9/0/0/0"],
  ];
  const w2kRows = [
    [w2kHead("Injector kind"), w2kHead("A_control seed 7", "right"), w2kHead("A_control seed 11", "right"), w2kHead("N_nhanes seed 7", "right"), w2kHead("N_nhanes seed 11", "right")],
    ...w2Kinds.map((r) => r.map((v, j) => ({ text: v, options: j === 0 ? { fontFace: L.MONO, fontSize: 9.5 } : { align: "right" } }))),
  ];
  s.addTable(w2kRows, { x: M, y: 1.66, w: 8.55, colW: [2.35, 1.55, 1.55, 1.55, 1.55], rowH: 0.235, fontSize: 9.5, fontFace: L.THEME.bodyFontFace, color: HEX.ink, fill: { color: HEX.paper }, border: { type: "solid", pt: 0.5, color: HEX.line }, valign: "middle", margin: [0, 0.05, 0, 0.05], objectName: L.tag(1, "fade", "w2ktable") });
  L.card(s, { x: 9.42, y: 1.72, w: W - M - 9.42, h: 4.72, fill: C.background2, lift: false, step: 2, effect: "fade", label: "w2kside" });
  L.text(s, "HOW TO READ", { x: 9.66, y: 1.92, w: 3.1, h: 0.28, fontSize: 10, bold: true, charSpacing: 2, color: C.accent2, step: 2, label: "w2kk" });
  L.text(s, "Each cell is detected_expected / detected_other / not_detected / loaded_silently_with_altered_value.", { x: 9.66, y: 2.22, w: 3.1, h: 1.05, fontSize: 11, color: C.text1, step: 2, label: "w2kd" });
  L.text(s, "—  kind not injected into that set (N_nhanes has no subject-id defect).", { x: 9.66, y: 3.35, w: 3.1, h: 0.6, fontSize: 10.5, color: C.text1, step: 2, label: "w2km" });
  L.text(s, "Residual silent cells are the declared undetectable classes: timezone shift, truncated free text, censor markers in text results, optional-column missings, allowed-unit swaps, unambiguous site dates, mixed subject-id shapes.", { x: 9.66, y: 4.05, w: 3.1, h: 1.45, fontSize: 10.5, color: C.accent4, step: 3, label: "w2kr" });
  L.text(s, "Before-W2 baseline and the full per-kind table (seed 7 and 11) are in docs/25 §11.3; totals in delivery/RESULTS.md §9.", { x: 9.66, y: 5.55, w: 3.1, h: 0.75, fontSize: 10, color: C.accent4, step: 4, label: "w2ks" });
  L.text(s, "The same twenty kinds are scored from the engine's own run artifacts (outcomes.json, events.json, report.json, loss_register.json); seed 11 was the hold-out; both auditors agree on every run.", { x: M, y: 6.52, w: W - 2 * M, h: 0.38, fontSize: 10.5, color: C.accent4, step: 5, label: "w2kcap" });
  s.addNotes("This table is the per-kind view behind the summary: each cell is expected detections, other reason codes, not detected, and loaded silently with the altered value after the final engine, for both seeds. Timezone shifts, truncated free text, censor markers in text results, optional-column missings, allowed-unit swaps, unambiguous site dates and mixed subject-id shapes remain the declared undetectable classes; their cells account for the residual silent column. The before-W2 baseline is in docs/25 §11.3 and the totals in RESULTS.md §9. Two injector kinds are never expected to raise a code: subject-id format is a valid key shape and date-format-site is unambiguous once the site order is declared.");

  // New — Real data ------------------------------------------------------------
  s = add("CONTENT_DARK", "Evidence");
  L.kicker(s, "Real public data", true);
  L.title(s, "Two real sources: NHANES and the International Stroke Trial");
  const rdW = (W - 2 * M - 0.3) / 2;
  L.card(s, { x: M, y: 1.8, w: rdW, h: 4.25, fill: C.text2, lift: false, step: 1, label: "rd1" });
  await L.iconDisc(s, { x: M + 0.3, y: 2.05, d: 0.55, name: "LuMicroscope", step: 1, effect: "fade", label: "rd1i" });
  L.text(s, "N_nhanes", { x: M + 1.0, y: 2.06, w: 3, h: 0.5, fontSize: 22, bold: true, color: C.background1, step: 1, label: "rd1t" });
  L.text(s, "CDC NHANES 2017–2018 public-use data · 300 participants · 30 pseudo-sites", { x: M + 0.3, y: 2.7, w: rdW - 0.6, h: 0.35, fontSize: 13, color: C.accent1, step: 1, label: "rd1s" });
  L.text(s, "69,969 input rows in 7 source files become 16,577 rows in 6 datasets. Closed through the host on 2026-12-14: 10 pairs, 32,092 rows and 160,620 cells read back equal, 0 held, 0 mismatches; 300 casebooks written (20 before, 320 after); 4 design changes DC-N_nhanes-01..04; loss register 58 entries; 5 supplemental forms. Seeded-defect variant: 32,100 rows and 160,654 cells equal; 4 duplicate rows skipped with DUPLICATE_ROW.", { x: M + 0.3, y: 3.15, w: rdW - 0.6, h: 2.75, fontSize: 12.5, color: C.accent5, step: 2, label: "rd1b" });
  L.card(s, { x: M + rdW + 0.3, y: 1.8, w: rdW, h: 4.25, fill: C.text2, lift: false, step: 3, label: "rd2" });
  await L.iconDisc(s, { x: M + rdW + 0.6, y: 2.05, d: 0.55, name: "LuFileText", fill: C.accent1, step: 3, effect: "fade", label: "rd2i" });
  L.text(s, "R_ist · IST-1 version 2", { x: M + rdW + 1.3, y: 2.06, w: 5, h: 0.5, fontSize: 22, bold: true, color: C.background1, step: 3, label: "rd2t" });
  L.text(s, "Edinburgh DataShare doi:10.7488/ds/104 · ODC-By v1.0 · Medidata Rave ODM shape (rwslib)", { x: M + rdW + 0.6, y: 2.7, w: rdW - 0.6, h: 0.35, fontSize: 12.5, color: C.accent1, step: 3, label: "rd2s" });
  L.text(s, "Committed subset: 759 patients of 25 whole hospitals (one per country), 19.9 MB ODM, 72,177 ItemData (70,703 Insert + 1,474 Update), 1,508 queries (1,474 Closed v2 corrections + 34 extra), 1,656 signatures. Real audit trail: cells that differ between IST original and v2 are an Insert of the original and an Update of the corrected value with ReasonForChange and a Closed query (subset 1,474: 1,454 value-to-value, 20 blank-to-null); full dataset 19,435 patients, 466 hospitals, 36,195 corrected cells. Calendar, users, timestamps, flags, signatures and extra queries are synthetic and declared; the mdsol: shapes are unverified against a real Rave export. Closed through the host on 2026-12-21 (R_ist): 759 casebooks, 6,831 source rows, 9 pairs, 70,656 cells read back equal, 3,036 events.", { x: M + rdW + 0.6, y: 3.15, w: rdW - 0.6, h: 2.75, fontSize: 11.5, color: C.accent5, step: 4, label: "rd2b" });
  L.text(s, "Attribution: Contains the International Stroke Trial database (IST-1), version 2: Sandercock PAG, Niewada M, Czlonkowska A, et al. (International Stroke Trial Collaborative Group), University of Edinburgh, Edinburgh DataShare, doi:10.7488/ds/104, made available under the Open Data Commons Attribution License (ODC-By) v1.0. Participant values are the published ones; the export shell around them is synthetic.", { x: M, y: 6.18, w: W - 2 * M, h: 0.65, fontSize: 9.5, color: C.accent4, step: 5, label: "rdcap" });
  s.addNotes("Two of the test sets are built from real public data, not invented to be clean. N_nhanes comes from the CDC National Health and Nutrition Examination Survey, 2017 to 2018: 300 participants in 30 pseudo-sites, 69,969 input rows in seven source files packaged as 16,577 rows in six datasets. Through the host on 2026-12-14 it closed with 32,092 rows and 160,620 cells read back equal, no row held and no column left in the archive alone. R_ist is the International Stroke Trial database, version 2, from Edinburgh DataShare under the ODC-By licence: real published participant values, with a real audit trail because the two releases differ in 1,474 cells of the committed subset, each an Insert of the original and an Update of the corrected value with a closed query. The calendar, users, flags, signatures and extra queries are synthetic and declared, and the Rave shapes remain unverified against a real export. The attribution required by the licence is shown on the slide.");

  // 18 — Limits ---------------------------------------------------------------
  begin();
  s = add("CONTENT", "Value and next steps");
  L.kicker(s, "Declared honestly");
  L.title(s, "What it is not, yet");
  const limits = [
    ["LuServer", "A local double, not a real Vault", "Load, rehearsal and readback run against the simulated vault (vaultsim). No real connection has been made; its package format is never validated against the real EDC Migrator."],
    ["LuFileSearch", "Generic ODM and Rave to close; InForm and CSV to extract", "The host dispatches all four profiles. A_control, B_poor, C_massive, N_nhanes and R_ist closed through the host; I_inform and a CSV set were extracted at GATE 1 from the host only. sas7bdat is not implemented; the Excel, SQLite, Parquet and ODBC readers are library only."],
    ["LuClipboardCheck", "Validation executed here, no clean-room run", "IQ, OQ and PQ were executed on the build machine on 2026-12-22: OQ 13 suites (1,294 passed, 0 failed, 65 ignored), portable and MSI IQ checks passed, MSI uninstall clean. Windows Sandbox is not available on this machine, so the clean-room run is prepared, not executed."],
    ["LuKeyRound", "Identity and a test certificate", "The actor is the Windows account, with an optional personal ECDSA P-256 key in the Windows software key store and SSPI re-authentication. The release is signed with a self-signed test certificate only, untrusted on this machine; there is no commercial certificate."],
    ["LuCpu", "Memory above the target at scale", "GATE 3 peak memory on C_massive misses the 6 GB target: 11,243.1 MiB peak working set and 14,046.0 MB peak private commit in the resident run of 2026-12-21/22."],
    ["LuBoxes", "Declared residual limits", "No real Vault or egress to it; the verifier is the independent second check; seven W2 defect classes are undetectable without external knowledge (docs/25 §11.3)."],
  ];
  for (const [i, [icon, t, body]] of limits.entries()) {
    const x = M + (i % 2) * 6.2, y = 1.9 + Math.floor(i / 2) * 1.45;
    await L.iconDisc(s, { x, y, d: 0.55, name: icon, fill: C.accent4, step: i + 1, effect: "rise", label: "li" + i });
    L.text(s, t, { x: x + 0.75, y: y - 0.04, w: 5.1, h: 0.38, fontSize: 17, bold: true, step: i + 1, effect: "rise", label: "lt" + i });
    L.text(s, body, { x: x + 0.75, y: y + 0.36, w: 5.1, h: 0.75, fontSize: 13, color: C.accent4, step: i + 1, effect: "rise", label: "lb" + i });
  }
  L.text(s, "Every limit is written down with the file to check: statements/KNOWN_LIMITATIONS.md in the delivery.", { x: M, y: 6.35, w: W - 2 * M, h: 0.3, fontSize: 12, color: C.accent4, step: 7, label: "cap" });
  s.addNotes("What it is not, yet — stated before anyone has to ask. There is no real Vault connection: everything runs against the simulated vault (vaultsim), and the package written is in vaultsim's own format, never validated against the real EDC Migrator. The host dispatches all four source profiles; the generic ODM shape and the Rave shape ran to close through the host, while the InForm and CSV shapes were extracted from the host only. Validation was executed on the build machine on 22 December 2026 — OQ with 1,294 tests passed, IQ checks on the portable folder and the MSI, and PQ — but no clean-room run in Windows Sandbox, because Sandbox is not available there. Identity is the Windows account and the release is signed with a self-signed test certificate, untrusted on this machine. GATE 3 peak memory at the largest scale is 11,243.1 MiB working set and 14,046.0 MB private commit, above the 6 GB target.");

  // 19 — Value ----------------------------------------------------------------
  s = add("CONTENT_DARK", "Value and next steps");
  L.kicker(s, "Why it matters", true);
  L.title(s, "What it gives a migration team");
  const value = [
    ["LuRefreshCw", "Repeatable quality", "The same nine gates for every study in the backlog, run by few people."],
    ["LuScanSearch", "Recomputable evidence", "An inspector recomputes the hashes, the close act and the chained audit trail."],
    ["LuListChecks", "Review in the tens", "People set policies; the engine predicts the review volume before it transforms."],
    ["LuShieldCheck", "Nothing lost silently", "Every item that did not reach the target is listed, with its reason and its decision."],
  ];
  const vw = (W - 2 * M - 3 * 0.3) / 4;
  for (const [i, [icon, t, body]] of value.entries()) {
    const x = M + i * (vw + 0.3);
    L.card(s, { x, y: 1.9, w: vw, h: 3.45, fill: C.text2, lift: false, step: i + 1, label: "val" + i });
    await L.iconDisc(s, { x: x + 0.3, y: 2.2, d: 0.62, name: icon, step: i + 1, effect: "rise", label: "vi" + i });
    L.text(s, t, { x: x + 0.3, y: 3.05, w: vw - 0.6, h: 0.8, fontSize: 18, bold: true, color: C.background1, step: i + 1, effect: "rise", label: "vt" + i });
    L.text(s, body, { x: x + 0.3, y: 3.9, w: vw - 0.6, h: 1.3, fontSize: 14, color: C.accent5, step: i + 1, effect: "rise", label: "vb" + i });
  }
  L.text(s, "“If the list of records that need manual review is not in the tens, the problem is not the data: the mapping step was not done well.”", { x: M, y: 5.7, w: W - 2 * M, h: 0.75, fontSize: 18, italic: true, color: C.accent5, step: 5, label: "quote" });
  s.addNotes("Why this is worth having. Repeatability: every study goes through the same gates, so quality no longer depends on who wrote the script. Evidence an inspector can recompute rather than trust. A review volume in the tens, because people decide policies and the engine predicts the volume before it transforms anything. And nothing lost silently. The quote is the rule of thumb from the original brief: a review list in the thousands means the mapping step failed, not that the data is bad.");

  // 20 — Roadmap --------------------------------------------------------------
  s = add("CONTENT", "Value and next steps");
  L.kicker(s, "What comes next");
  L.title(s, "From one study to the backlog");
  const steps = [
    ["The final runs are measured", "On 2026-12-18 and 2026-12-21 all nine test sets ran through the host; the release was built and signed with a test certificate on 2026-12-22, with its IQ, OQ and PQ records."],
    ["Reach the 6 GB target", "GATE 3 peak memory on C_massive is 11,243.1 MiB working set and 14,046.0 MB private commit: the streaming path still needs trimming."],
    ["Scale the operation", "A commercial certificate, the Windows Sandbox clean-room run, the real Vault path (W4) and validation against the real EDC Migrator."],
    ["Reach the real target", "A real Vault, a real CDE export and validation against the real EDC Migrator: what only Veeva or a purchase can supply."],
  ];
  const cw = 2.75, span = (W - 2 * M - cw) / 3;
  s.addShape("line", { x: M + cw / 2, y: 2.75, w: 3 * span, h: 0, line: { color: HEX.line, width: 2 }, objectName: L.tag(1, "wipe", "line") });
  for (const [i, [t, body]] of steps.entries()) {
    const cx = M + cw / 2 + i * span;
    L.numberBadge(s, i + 1, cx - 0.3, 2.45, { d: 0.6, step: 2 + i * 2, size: 18 });
    L.card(s, { x: cx - cw / 2, y: 3.4, w: cw, h: 2.8, line: HEX.line, step: 3 + i * 2, label: "rm" + i });
    L.text(s, t, { x: cx - cw / 2 + 0.3, y: 3.7, w: cw - 0.6, h: 0.75, fontSize: 17, bold: true, step: 3 + i * 2, effect: "rise", label: "rmt" + i });
    L.text(s, body, { x: cx - cw / 2 + 0.3, y: 4.55, w: cw - 0.6, h: 1.5, fontSize: 13, color: C.accent4, step: 3 + i * 2, effect: "rise", label: "rmb" + i });
  }
  s.addNotes("Four steps, in order. First, the final measured runs are done: on 18 and 21 December 2026 all nine test sets ran through the host, and on 22 December 2026 the release was built and signed with a test certificate with its IQ, OQ and PQ records. Second, the GATE 3 peak memory on C_massive is above the 6 GB target and the streaming path has to be trimmed. Third, scale the operation: a commercial certificate, the Windows Sandbox clean-room run, the real Vault path and validation against the real EDC Migrator. Fourth, reach the real target: a real Vault connection, a real Casebook Design Export and validation against the real EDC Migrator — the items on the next slide that only Veeva, the sponsor or a purchase can supply.");

  // New — What only Veeva or a purchase can supply ----------------------------
  s = add("CONTENT", "Value and next steps");
  L.kicker(s, "Outside this machine");
  L.title(s, "What only Veeva, the sponsor or a purchase can supply");
  const onlyHead = (t) => ({ text: t, options: { bold: true, color: HEX.paper, fill: { color: HEX.ink2 } } });
  const onlyRows = [
    [onlyHead("Item"), onlyHead("Why it cannot be done here"), onlyHead("What the delivery provides instead")],
    ...[
      ["Connection to a real Vault", "Needs a vault, credentials and Veeva's consent", "W4: the same code path proven against the public API shapes on localhost"],
      ["Real Vault Casebook Design Export (CDE)", "A vendor artifact, not public; a real CDE is refused", "A design fixture in CRUCIBLE's own crucible-cde-like format (cde.rs:44); a real CDE needs a vendor export and an adapter"],
      ["Validation against the real EDC Migrator", "Requires the Migrator product and a study load", "A package in vaultsim's own format (crucible-vaultsim-template/1), built from public documentation, never validated against the real EDC Migrator"],
      ["Real Rave and InForm exports", "Proprietary exports of real studies", "Synthetic Rave (rwslib shape) and InForm sets, plus real IST-1 in the Rave shape and closed through the host on 2026-12-21, all marked unverified against real exports"],
      ["A commercial code-signing certificate", "A purchase tied to a legal entity", "The release built on 2026-12-22 is signed with a self-signed test certificate; the per-user MSI installs and uninstalls cleanly in the IQ checks"],
      ["Formal validation", "The vendor's and sponsor's procedures, on their systems and data", "IQ, OQ and PQ records of 2026-12-22: OQ 13 suites, 1,294 tests passed, 0 failed, 65 ignored, 0 deviations; no clean-room run (Windows Sandbox absent)"],
    ].map((r) => r.map((v) => ({ text: v, options: { fontSize: 11 } }))),
  ];
  s.addTable(onlyRows, { x: M, y: 1.8, w: W - 2 * M, colW: [2.55, 3.3, 6.28], rowH: [0.42, 0.68, 0.68, 0.78, 0.88, 0.72, 0.72], fontSize: 11, fontFace: L.THEME.bodyFontFace, color: HEX.ink, fill: { color: HEX.paper }, border: { type: "solid", pt: 0.75, color: HEX.line }, valign: "middle", margin: [0, 0.08, 0, 0.08], objectName: L.tag(2, "fade", "onlytable") });
  L.text(s, "Everything inside this delivery is exercised only against the simulated vault (vaultsim) and local test data. No real vault, vendor product or real study export has been touched.", { x: M, y: 6.68, w: W - 2 * M, h: 0.3, fontSize: 10.5, color: C.accent4, step: 3, label: "onlycap" });
  s.addNotes("This slide is the honest boundary of the delivery, from the roadmap's second table. Six things cannot be built on this single development machine: a connection to a real Vault, a real Vault Casebook Design Export, validation against the real EDC Migrator, real Rave and InForm exports, a commercial code-signing certificate, and a formal validation run on the sponsor's systems. Each needs Veeva, the sponsor, a real study or a purchase. What the delivery provides instead is a code path proven against the public API shapes on localhost, a design fixture in CRUCIBLE's own CDE-like format, a package in vaultsim's own format never validated against the real Migrator, synthetic and public-data sets marked unverified against real exports, a release signed with a test certificate, and the IQ, OQ and PQ records executed on the build machine on 22 December 2026: OQ 13 suites, 1,294 tests passed, 0 failed, 65 ignored, 0 deviations, with no clean-room run because Windows Sandbox is not available there.");

  // 21 — Close ----------------------------------------------------------------
  s = add("DARK", "Value and next steps");
  L.text(s, "Open the code.", { x: M, y: 1.45, w: 11, h: 0.95, fontSize: 54, fontFace: L.THEME.headFontFace, color: C.background1, step: 1, effect: "rise", label: "l1" });
  L.text(s, "Understand it.", { x: M, y: 2.4, w: 11, h: 0.95, fontSize: 54, fontFace: L.THEME.headFontFace, color: C.background1, step: 2, effect: "rise", label: "l2" });
  L.text(s, "Audit it.", { x: M, y: 3.35, w: 11, h: 0.95, fontSize: 54, fontFace: L.THEME.headFontFace, color: C.accent1, step: 3, effect: "rise", label: "l3" });
  L.text(s, "At any point it must be possible to do all three. That is the product.", { x: M, y: 4.55, w: 10, h: 0.5, fontSize: 20, color: C.accent5, step: 4, label: "sub" });
  L.rail(s, { x: 0.85, y: 5.9, w: 11.6, dark: true, step: 5, labels: false, d: 0.28 });
  L.text(s, "Thank you  ·  Questions", { x: M, y: 6.7, w: 6, h: 0.35, fontSize: 14, color: C.accent4, step: 10, label: "q" });
  s.addNotes("The last line of the vision document, and the test for everything in it: at any point, someone must be able to open the code, understand it and audit it. Thank you — questions welcome.");

  await L.write(pres, file);
}

build(process.argv[2] || "project.pptx").catch((e) => { console.error(e); process.exit(1); });
