// CRUCIBLE — user guide: how to run a migration, screen by screen. Written
// for two readers at once: the white parts say what you see and what you do;
// the dark "Under the hood" panels say what happens underneath, for the
// technical reader. The same split as the interface's Guided and Technical
// modes.
//
//   node guide.js <output.pptx>     then   python finish.py <output.pptx>

const L = require("./lib");
const { HEX, M, W } = L;

async function build(file) {
  const pres = L.deck("CRUCIBLE — user guide", "User guide");
  const C = L.C;
  const add = (master, section) => pres.addSlide({ masterName: master, sectionTitle: section });
  const begin = (title) => pres.addSection({ title });

  // Dark panel with the technical detail of a slide.
  function hood(s, lines, o) {
    const { x, y, w, h, step } = o;
    L.card(s, { x, y, w, h, fill: C.text1, lift: false, step, effect: "fade", label: "hood" });
    L.text(s, "UNDER THE HOOD", { x: x + 0.25, y: y + 0.18, w: w - 0.5, h: 0.25, fontSize: 10, bold: true, charSpacing: 3, color: C.accent1, step, label: "hoodk" });
    L.text(s, lines.map((t, i) => ({ text: t, options: { breakLine: i < lines.length - 1, paraSpaceAfter: 4 } })), { x: x + 0.25, y: y + 0.48, w: w - 0.5, h: h - 0.6, fontSize: 11, fontFace: L.MONO, color: C.accent5, step, label: "hoodt" });
  }
  const linesOf = (t, perLine) => Math.max(1, Math.ceil(t.length / perLine));

  // A screen slide: what you see (numbered like the markers), what you do,
  // who, the technical panel, and the screenshot with its markers.
  async function screenSlide(o) {
    const { section, kicker, title, image, see, todo, who, tech, markers = [], imageW = 6.8, notes } = o;
    const s = add("CONTENT_TINT", section);
    L.kicker(s, kicker);
    L.title(s, title);
    const x = M, w = 5.0;
    let y = 1.8;
    L.text(s, "WHAT YOU SEE", { x, y, w, h: 0.25, fontSize: 11, bold: true, charSpacing: 3, color: C.accent4, step: 1, label: "seek" });
    y += 0.38;
    see.forEach((t, i) => {
      const h = 0.25 * linesOf(t, 56) + 0.04;
      L.numberBadge(s, i + 1, x, y - 0.01, { d: 0.32, size: 12, step: 3 + i });
      L.text(s, t, { x: x + 0.47, y, w: w - 0.47, h, fontSize: 14, color: C.text1, step: 3 + i, label: "see" + i });
      y += h + 0.1;
    });
    y += 0.08;
    const after = 3 + see.length;
    L.text(s, "WHAT YOU DO", { x, y, w, h: 0.25, fontSize: 11, bold: true, charSpacing: 3, color: C.accent4, step: after, label: "dok" });
    y += 0.33;
    const dh = 0.25 * linesOf(todo, 58) + 0.04;
    L.text(s, todo, { x, y, w, h: dh, fontSize: 14, color: C.text1, step: after, label: "do" });
    y += dh + 0.16;
    s.addImage({ data: await L.icon("LuUsers", HEX.amberDark), x, y: y + 0.02, w: 0.26, h: 0.26, objectName: L.tag(after + 1, "fade", "whoi"), altText: "who" });
    L.text(s, who, { x: x + 0.38, y, w: w - 0.38, h: 0.3 * linesOf(who, 48), fontSize: 14, bold: true, color: C.text1, step: after + 1, label: "who" });
    y += 0.3 * linesOf(who, 48) + 0.22;
    const hoodH = 0.6 + tech.reduce((n, t) => n + 0.215 * linesOf(t, 47), 0);
    const hoodY = y;
    if (hoodY + hoodH > 6.85) console.warn(`overflow on "${title}": left column ends at ${(hoodY + hoodH).toFixed(2)}`);
    hood(s, tech, { x, y: hoodY, w, h: hoodH, step: after + 2 });
    const shot = await L.screen(s, image, { x: W - M - imageW, y: 1.8, w: imageW, step: 2, caption: title });
    markers.forEach(([cx, cy], i) => {
      const [mx, my] = shot.at(cx, cy);
      L.marker(s, i + 1, mx, my, { step: 3 + i });
    });
    s.addNotes(notes);
    return s;
  }

  // 1 — Title ----------------------------------------------------------------
  begin("Introduction");
  let s = add("DARK", "Introduction");
  L.text(s, "USER GUIDE  ·  FOR OPERATORS, REVIEWERS AND AUDITORS", { x: M, y: 1.45, w: 11, h: 0.3, fontSize: 13, bold: true, charSpacing: 3, color: C.accent1, step: 1, label: "kicker" });
  L.text(s, "How to run a migration", { x: M, y: 1.9, w: 11.5, h: 1.15, fontSize: 60, fontFace: L.THEME.headFontFace, color: C.background1, step: 2, effect: "rise", label: "name" });
  L.text(s, "CRUCIBLE screen by screen: what you see, what you do, who signs — and what happens underneath.", { x: M, y: 3.2, w: 9.0, h: 1.0, fontSize: 22, color: C.accent5, step: 3, label: "sub" });
  L.rail(s, { x: 0.85, y: 5.05, w: 11.6, dark: true, step: 4 });
  L.text(s, "Engine 0.1.0  ·  December 2026", { x: M, y: 6.75, w: 6, h: 0.3, fontSize: 12, color: C.accent4, step: 10, label: "date" });
  s.addNotes("This guide walks through a whole migration in the CRUCIBLE interface, from setting up a study to the close act. It is written for two readers at once, which the next slide explains.");

  // 2 — Two tracks -----------------------------------------------------------
  s = add("CONTENT", "Introduction");
  L.kicker(s, "How to read this guide");
  L.title(s, "Two readers, one guide");
  L.card(s, { x: M, y: 1.9, w: 5.9, h: 3.55, line: HEX.line, step: 1, label: "plain" });
  await L.iconDisc(s, { x: M + 0.35, y: 2.25, name: "LuBookOpen", step: 1, effect: "rise", label: "pi" });
  L.text(s, "IN PLAIN WORDS", { x: M + 1.15, y: 2.28, w: 4, h: 0.25, fontSize: 11, bold: true, charSpacing: 3, color: C.accent4, step: 1, effect: "rise", label: "pk" });
  L.text(s, "For everyone", { x: M + 1.15, y: 2.52, w: 4.5, h: 0.45, fontSize: 22, bold: true, step: 1, effect: "rise", label: "pt" });
  L.text(s, "The white parts say what you see on the screen, what you do, and who has to do it. They are enough to run and review a migration.", { x: M + 0.35, y: 3.25, w: 5.2, h: 1.2, fontSize: 16, color: C.accent4, step: 1, effect: "rise", label: "pb" });
  L.text(s, "“The supervisor reads the plan and signs it.”", { x: M + 0.35, y: 4.6, w: 5.2, h: 0.5, fontSize: 16, italic: true, color: C.text1, step: 1, effect: "rise", label: "pe" });
  L.card(s, { x: W - M - 5.9, y: 1.9, w: 5.9, h: 3.55, fill: C.text1, lift: false, step: 2, label: "tech" });
  await L.iconDisc(s, { x: W - M - 5.55, y: 2.25, name: "LuCode", step: 2, effect: "rise", label: "ti" });
  L.text(s, "UNDER THE HOOD", { x: W - M - 4.75, y: 2.28, w: 4, h: 0.25, fontSize: 11, bold: true, charSpacing: 3, color: C.accent1, step: 2, effect: "rise", label: "tk" });
  L.text(s, "For technical readers", { x: W - M - 4.75, y: 2.52, w: 4.5, h: 0.45, fontSize: 22, bold: true, color: C.background1, step: 2, effect: "rise", label: "tt" });
  L.text(s, "The dark panels name the gate, the engine method, the file and the hash behind each screen, so every statement can be checked.", { x: W - M - 5.55, y: 3.25, w: 5.2, h: 1.2, fontSize: 16, color: C.accent5, step: 2, effect: "rise", label: "tb" });
  L.text(s, "gate.signoff1 · signature over plan_hash", { x: W - M - 5.55, y: 4.6, w: 5.2, h: 0.5, fontSize: 14, fontFace: L.MONO, color: C.accent1, step: 2, effect: "rise", label: "te" });
  L.card(s, { x: M, y: 5.75, w: W - 2 * M, h: 0.8, fill: C.background2, lift: false, step: 3, effect: "fade", label: "keys" });
  s.addImage({ data: await L.icon("LuKeyboard", HEX.ink), x: M + 0.3, y: 5.97, w: 0.36, h: 0.36, objectName: L.tag(3, "fade", "kbd"), altText: "keyboard" });
  L.text(s, [{ text: "The interface has the same two ways of reading: " }, { text: "Guided", options: { bold: true } }, { text: " and " }, { text: "Technical", options: { bold: true } }, { text: ". Press t to switch; both show the same facts." }], { x: M + 0.85, y: 5.75, w: 11, h: 0.8, fontSize: 15, valign: "middle", step: 3, label: "keyst" });
  s.addNotes("Everyone can read the white parts: what is on the screen, what to do, and who does it. Technical readers also read the dark panels, which name the gate, the engine method and the evidence behind each screen. The interface makes the same split with its Guided and Technical modes.");

  // 3 — Before you start -----------------------------------------------------
  s = add("CONTENT_TINT", "Introduction");
  L.kicker(s, "Before you start");
  L.title(s, "Three things have to be in place");
  const ready = [
    ["LuServerCog", "The engine host", "One per machine. It keeps the data, checks every caller's role and writes the audit trail.", ["crucible-engine.exe --config crucible.toml", "pipe \\\\.\\pipe\\crucible"]],
    ["LuUserCheck", "Your role", "An administrator lists your Windows account and role. An account that is not listed can do nothing.", ["<data_root>\\config\\roles.toml", "refusal: CAPABILITY_DENIED (exit 7)"]],
    ["LuMonitor", "The interface or the command line", "Both talk to the same host and show the same facts. Use whichever suits the task.", ["crucible-cli.exe … --json", "install: install/INSTALL.md"]],
  ];
  const cw3 = (W - 2 * M - 2 * 0.3) / 3;
  for (const [i, [icon, t, body, tech]] of ready.entries()) {
    const x = M + i * (cw3 + 0.3);
    L.card(s, { x, y: 1.85, w: cw3, h: 4.75, step: i + 1, label: "r" + i });
    await L.iconDisc(s, { x: x + 0.3, y: 2.15, name: icon, step: i + 1, effect: "rise", label: "ri" + i });
    L.text(s, t, { x: x + 0.3, y: 2.95, w: cw3 - 0.6, h: 0.75, fontSize: 18, bold: true, step: i + 1, effect: "rise", label: "rt" + i });
    L.text(s, body, { x: x + 0.3, y: 3.7, w: cw3 - 0.6, h: 1.3, fontSize: 15, color: C.accent4, step: i + 1, effect: "rise", label: "rb" + i });
    hood(s, tech, { x: x + 0.2, y: 5.1, w: cw3 - 0.4, h: 1.3, step: i + 4 });
  }
  s.addNotes("Three things before the first study. The engine host runs once per machine and owns the data. An administrator lists your Windows account with a role in the roles file; without it, every call is refused. And you work through the interface or the command line — both are clients of the same host. Installation is described in INSTALL.md in the delivery.");

  // 4 — Roles ---------------------------------------------------------------
  s = add("CONTENT", "Introduction");
  L.kicker(s, "Who does what");
  L.title(s, "Four roles, and no one approves their own work alone");
  const roles = [
    ["LuPlay", "Operator", "Runs the steps that compute: read the study, propose the plan, transform, check, rehearse."],
    ["LuPenLine", "Supervisor", "Approves the mapping plan (sign-off 1), makes the decisions, and co-signs the close."],
    ["LuRocket", "Release", "Approves the load (sign-off 2), records the go / no-go, runs GATE 5 and GATE 5.5 against the simulated vault (vaultsim), and co-signs the close."],
    ["LuEye", "Auditor", "Reads everything and can verify it. Changes nothing."],
  ];
  const cw4 = (W - 2 * M - 3 * 0.3) / 4;
  for (const [i, [icon, t, body]] of roles.entries()) {
    const x = M + i * (cw4 + 0.3);
    L.card(s, { x, y: 1.9, w: cw4, h: 3.4, line: HEX.line, step: i + 1, label: "role" + i });
    await L.iconDisc(s, { x: x + 0.3, y: 2.2, name: icon, fill: i === 3 ? C.accent4 : C.accent1, step: i + 1, effect: "rise", label: "rolei" + i });
    L.text(s, t, { x: x + 0.3, y: 3.0, w: cw4 - 0.6, h: 0.45, fontSize: 20, bold: true, step: i + 1, effect: "rise", label: "rolet" + i });
    L.text(s, body, { x: x + 0.3, y: 3.5, w: cw4 - 0.6, h: 1.7, fontSize: 15, color: C.accent4, step: i + 1, effect: "rise", label: "roleb" + i });
  }
  hood(s, ["Every engine method checks the caller's role; the actor is the Windows account of the connection, never a typed name.", "The close act needs two signatures: a Supervisor and a Release owner."], { x: M, y: 5.6, w: W - 2 * M, h: 1.05, step: 5 });
  s.addNotes("Four roles. The Operator runs the steps that compute. The Supervisor approves the mapping plan and the decisions. Release approves the load and runs the cutover. The Auditor reads and verifies, and changes nothing. Separation of duties is enforced by the engine, not by the screen: the close needs both a Supervisor and a Release owner.");

  // 5 — Two ways of reading ----------------------------------------------------
  s = add("CONTENT_TINT", "Introduction");
  L.kicker(s, "The interface");
  L.title(s, "Guided for reading, Technical for proving");
  await L.screen(s, "overview_full.jpg", { x: M, y: 1.8, w: 5.9, step: 1, caption: "Guided mode", crop: [0, 0] });
  await L.screen(s, "loss_tech_full.jpg", { x: W - M - 5.9, y: 1.8, w: 5.9, step: 2, caption: "Technical mode", crop: [0, 0] });
  L.text(s, [{ text: "Guided  ", options: { bold: true } }, { text: "plain words, the next action and the figures that matter", options: { color: HEX.muted } }], { x: M, y: 5.95, w: 5.9, h: 0.35, fontSize: 14, step: 1, label: "c1" });
  L.text(s, [{ text: "Technical  ", options: { bold: true } }, { text: "every hash, reason code and raw document", options: { color: HEX.muted } }], { x: W - M - 5.9, y: 5.95, w: 5.9, h: 0.35, fontSize: 14, step: 2, label: "c2" });
  [["t", "switch Guided / Technical"], ["h", "back to all studies"], ["/", "filter the table on screen"]].forEach(([k, t], i) => {
    const x = M + i * 4.1;
    s.addShape("roundRect", { x, y: 6.4, w: 0.42, h: 0.42, rectRadius: 0.08, fill: { color: C.background1 }, line: { color: HEX.line, width: 1 }, objectName: L.tag(3 + i, "zoom", "key" + i) });
    L.text(s, k, { x, y: 6.4, w: 0.42, h: 0.42, fontSize: 15, bold: true, fontFace: L.MONO, align: "center", valign: "middle", step: 3 + i, effect: "zoom", label: "keyt" + i });
    L.text(s, t, { x: x + 0.55, y: 6.4, w: 3.4, h: 0.42, fontSize: 14, valign: "middle", step: 3 + i, label: "keyd" + i });
  });
  s.addNotes("Two ways of reading the same screens. Guided is the default: plain words, the next action and the figures that matter, with the technical detail folded away. Technical shows every hash and reason code at once. Press t to switch, h to go back to all studies, and / to filter the table on screen.");

  // 6 — The twelve steps ---------------------------------------------------------
  s = add("CONTENT_DARK", "Introduction");
  L.kicker(s, "The whole journey", true);
  L.title(s, "A study moves in twelve steps");
  const steps = [
    ["Read the legacy study", "Operator or Supervisor"], ["Propose the mapping", "Operator or Supervisor"], ["Approve the mapping", "Supervisor · SIGN-OFF 1"],
    ["Transform and audit twice", "Operator or Supervisor"], ["Check against the target design", "Operator or Supervisor"], ["Rehearse in the test environment", "Operator or Supervisor"],
    ["Approve the load", "Release · SIGN-OFF 2"], ["Record the go / no-go", "Release"], ["Write the load package", "Release"],
    ["Write to and read back the simulated vault (vaultsim)", "Release"], ["Sign the final report", "any role"], ["Close the run", "Supervisor or Release"],
  ];
  const tw = (W - 2 * M - 3 * 0.25) / 4;
  steps.forEach(([t, who], i) => {
    const x = M + (i % 4) * (tw + 0.25), y = 1.8 + Math.floor(i / 4) * 1.55;
    const signed = i === 2 || i === 6;
    s.addShape("roundRect", { x, y, w: tw, h: 1.4, rectRadius: 0.08, fill: { color: C.text2 }, line: signed ? { color: HEX.amber, width: 2 } : { type: "none" }, objectName: L.tag(1 + Math.floor(i / 2), "rise", "st" + i) });
    L.text(s, String(i + 1).padStart(2, "0"), { x: x + 0.25, y: y + 0.18, w: 0.6, h: 0.3, fontSize: 13, bold: true, color: C.accent1, step: 1 + Math.floor(i / 2), effect: "rise", label: "stn" + i });
    L.text(s, t, { x: x + 0.25, y: y + 0.42, w: tw - 0.5, h: 0.56, fontSize: 15, bold: true, color: C.background1, step: 1 + Math.floor(i / 2), effect: "rise", label: "stt" + i });
    L.text(s, who, { x: x + 0.25, y: y + 1.04, w: tw - 0.5, h: 0.28, fontSize: 12, color: signed ? C.accent1 : C.accent5, bold: signed, step: 1 + Math.floor(i / 2), effect: "rise", label: "stw" + i });
  });
  L.text(s, "Amber: a person signs over a hash. Change one character of what was signed and the signature no longer applies.", { x: M, y: 6.5, w: W - 2 * M, h: 0.35, fontSize: 14, color: C.accent5, step: 8, label: "cap" });
  s.addNotes("The twelve steps of a run, as the interface names them, and who does each. Two are signatures over a hash: approving the mapping, and approving the load. After the run is closed, the project's close act is signed by a Supervisor and a Release owner. Each step corresponds to one of the engine's gates; the dark panels in the following slides name them.");

  // Set up ------------------------------------------------------------------------
  const section = (title, body) => {
    begin(title);
    const d = add("SECTION", title);
    d.addText(title, { placeholder: "title" });
    d.addText(body, { placeholder: "body" });
    d.addShape("rect", { x: 0, y: 0, w: 0.01, h: 0.01, fill: { color: C.text1 }, line: { type: "none" }, objectName: "T_push" });
    L.rail(d, { x: 0.85, y: 5.6, w: 11.6, dark: true, step: 1, labels: false, d: 0.28 });
    d.addNotes(body);
  };

  section("Set up a study", "Register it, freeze a copy of the legacy study, and start a run");

  await screenSlide({
    section: "Set up a study", kicker: "Start here", title: "All your studies on one screen", image: "studies.jpg",
    see: ["The state of each study and of its current run", "What each study waits for, and from which role", "The way to set up a new study"],
    markers: [[533, 256], [1046, 254], [280, 468]],
    todo: "Open a study to see its run, or set up a new one.",
    who: "Everyone reads · Operators and Supervisors set up",
    tech: ["project.list · run.list · run.state", "A run belongs to one frozen copy."],
    notes: "The first screen lists every study with its state, its last act and what it is waiting for. With ten studies in flight, this is where you see which one needs you. Open a study to see its run, or set up a new one.",
  });

  await screenSlide({
    section: "Set up a study", kicker: "Steps before the first gate", title: "Register the study and freeze its copy", image: "setup.jpg",
    see: ["Four acts in order; each says what it needs", "The study id, chosen once", "The configuration file that describes the study", "The button that records the act"],
    markers: [[309, 320], [309, 440], [309, 543], [309, 735]],
    todo: "Register the study, take its frozen copy, and create the run. Nothing is ever written to the legacy system.",
    who: "Operator or Supervisor",
    tech: ["project.create → extract.start → run.create", "extract.start runs GATE 0 first.", "The copy is named by its own hash."],
    notes: "Setting up is four acts, in order. Register the study from its configuration file; take the frozen, hashed copy of the legacy study — the machine checks of gate 0 run first; then create the run. The legacy system is only ever read.",
  });

  await screenSlide({
    section: "Set up a study", kicker: "Inside a study", title: "The overview: where the run stands", image: "overview.jpg",
    see: ["What to do now: the one next action, and who must take it", "The twelve steps and the state of each", "The result at a glance, once the run is done"],
    markers: [[309, 276], [280, 466], [280, 654]],
    todo: "Follow the next action. A step that cannot run says why, and the message stays until you have read it.",
    who: "Everyone · the next action names the role it needs",
    tech: ["run.state · each step maps to a gate", "The footer shows the run's extract", "and plan hashes."],
    notes: "The overview answers two questions: where is this run, and what do I do now. The box at the top names the next action and the role that must take it. The rail shows the twelve steps. When the run is done, the figures that matter appear at the bottom.",
  });

  section("Map and transform", "Settle the plan, sign it, then transform and audit twice");

  await screenSlide({
    section: "Map and transform", kicker: "Steps 2 and 3 · sign-off 1", title: "Read the mapping plan, then sign it", image: "plan.jpg",
    see: ["How many mappings need a person", "The filter: show only those flagged for a person", "Each mapping's status, and what it may lose"],
    markers: [[716, 244], [322, 378], [684, 599]],
    todo: "Settle every flagged mapping. Then the Supervisor signs the plan; the signature is over the plan's hash.",
    who: "Operator prepares · Supervisor signs",
    tech: ["GATE 2 · gate.plan → gate.signoff1", "Proposed by context from a template,", "never by column name.", "A changed plan voids the signature (exit 6)."],
    notes: "The engine proposes where every legacy column goes in the target design, from a versioned template and by context, never by column name. The ones it is not sure of are flagged for a person. Settle those, then the Supervisor signs. Because the signature is over the plan's hash, any later change to the plan voids it.",
  });

  await screenSlide({
    section: "Map and transform", kicker: "Any time before the load", title: "Every human decision, on the record", image: "decisions.jpg",
    see: ["How many decisions of each kind", "Policies: rules for a whole column or site", "Patterns a person accepted as a group"],
    markers: [[280, 236], [280, 441], [280, 707]],
    todo: "Decide what the engine cannot: how to read an ambiguous date at one site, a column with no place in the target, a row with a missing required value.",
    who: "Operator proposes · Supervisor decides",
    tech: ["policy.decide · column.decide · row.decide", "amendment.apply · sponsor.signoff", "Each decision enters the signed hashes."],
    notes: "This is where people decide what the engine must not guess. The rule is policies, not rows: one decision for how site 002 writes dates covers every date of that site. Each decision is recorded with its author and enters the hashes that the sign-offs cover.",
  });

  await screenSlide({
    section: "Map and transform", kicker: "Step 4", title: "Transform, and audit twice", image: "step3.jpg",
    see: ["The gates this step runs, and its state", "The key figures of the step", "What was recorded, and by whom"],
    markers: [[280, 205], [280, 261], [280, 465]],
    todo: "Start the step and wait: a long step shows it is working. If the two auditors disagree, the run stops.",
    who: "Operator or Supervisor",
    tech: ["GATE 3 · gate.transform · sealed blocks", "GATE 3.2 · verifier-py recomputes blind", "No fallback to a single auditor."],
    notes: "The data is transformed following the signed plan, in sealed blocks with exact decimals. Then a second program, written separately in Python, recomputes the result without seeing the first answer. They must agree on every digest; if not, the run stops.",
  });

  section("Rehearse and load", "Prove the load in a test copy, sign it, then write to and read back the simulated vault (vaultsim)");

  await screenSlide({
    section: "Rehearse and load", kicker: "Steps 5 and 6", title: "Rehearse in the test environment", image: "step5.jpg",
    see: ["The rehearsal gate, done", "The zeros that matter: nothing read back different", "What was recorded, and by whom"],
    markers: [[280, 205], [716, 324], [280, 465]],
    todo: "Check the zeros: nothing read back different, nothing rejected. Then the release owner can approve the load.",
    who: "Operator or Supervisor runs it · Release reads it",
    tech: ["GATE 4 · gate.check", "GATE 4.5 · gate.rehearse", "Target today: vaultsim, a local double."],
    notes: "Before any write to the simulated vault (vaultsim), the package is written to a test copy of it and read back. What comes back must equal what was sent. In this build the target is the simulated vault (vaultsim), a local double of Vault EDC; the package is in vaultsim's own format, built from public documentation and never validated against the real EDC Migrator.",
  });

  await screenSlide({
    section: "Rehearse and load", kicker: "Steps 7 and 8 · sign-off 2", title: "Approve the load and record the go", image: "signoffs.jpg",
    see: ["Sign-off 1: who signed the plan, and its hash", "Sign-off 2: who approved the rehearsal evidence", "The cutover record and its go / no-go"],
    markers: [[280, 216], [280, 400], [593, 746]],
    todo: "The release owner approves the load, then records the go / no-go: who froze the source, the window and the rollback criteria.",
    who: "Release",
    tech: ["gate.signoff2 → gate.cutover", "Signs the work packages' root hash", "and the lineage root."],
    notes: "The release owner reads the rehearsal evidence and signs it. The signature covers the root hash of the work packages and the lineage root, so it covers exactly what was rehearsed. Then the go / no-go is recorded.",
  });

  await screenSlide({
    section: "Rehearse and load", kicker: "Steps 9 and 10", title: "Write to and read back the simulated vault (vaultsim)", image: "outcome.jpg",
    see: ["The simulated vault (vaultsim) read back and compared with the transformed data (B), cell by cell", "The figures that must be zero"],
    markers: [[280, 192], [295, 697]],
    todo: "Check the four figures that must be zero: read back different, missing, unexpected, with no explanation.",
    who: "Release writes and reads back · any role reads the proof",
    tech: ["GATE 5 · gate.load", "GATE 5.5 · gate.verify", "Target rule effects: RULE_EFFECT."],
    notes: "After the load, the simulated vault (vaultsim) is read back and compared with the transformed data (B), cell by cell. Every cell is equal, changed by a signed rule, derived by the target, or already there. The four figures at the bottom must be zero.",
  });

  section("Close and prove", "Account for every item, sign the close act, hand over the trail");

  await screenSlide({
    section: "Close and prove", kicker: "Nothing is lost silently", title: "The loss register", image: "loss_tech.jpg",
    see: ["What did not reach the target, by kind", "By reason, with its code (Technical mode)", "Every entry, one by one"],
    markers: [[280, 216], [280, 367], [280, 852]],
    todo: "Read it before you sign the final report. Press / to filter by subject or by reason.",
    who: "Everyone reads · the signers answer for it",
    tech: ["DEST_COLLISION · DUPLICATE_ROW", "ORPHAN_REFERENCE · INTENTIONAL_DROP", "Legacy trail: ODM 1.3.2 archive."],
    notes: "Everything from the legacy study that did not reach the target as data is here, with its reason and the decision behind it. This screenshot is in Technical mode, so the reason codes show. Nothing leaves the migration without an entry in this register.",
  });

  await screenSlide({
    section: "Close and prove", kicker: "Steps 11 and 12", title: "The close act", image: "close.jpg",
    see: ["Where every row ended", "The hashes a reviewer recomputes", "The runs the act names"],
    markers: [[280, 236], [280, 324], [280, 755]],
    todo: "Sign the final report and close the run. Then a Supervisor and a Release owner each sign the close act; the study becomes read-only.",
    who: "Supervisor and Release sign · Auditor verifies",
    tech: ["gate.report · gate.close · project.close", "CLI: project close, once per signer"],
    notes: "The close act is the single signed document that closes the migration. It names every run, every root hash a reviewer needs, the loss register and the archive, and what is retained for how long. It needs two signatures from two different roles.",
  });

  await screenSlide({
    section: "Close and prove", kicker: "For the inspector", title: "The audit trail", image: "audit.jpg",
    see: ["Every act on the study, in order, with its time", "The gate each act belongs to", "Who did it: the Windows account"],
    markers: [[280, 215], [870, 215], [1210, 215]],
    todo: "Hand it to an inspector as it is. The command line recomputes the whole chain outside the interface.",
    who: "Auditor",
    tech: ["Each event holds the previous one's hash.", "crucible-cli audit verify --project <id>"],
    notes: "Every act is an event that carries the hash of the event before it, so nothing can be changed or removed without breaking the chain. The auditor can recompute the whole chain with one command, without trusting this screen.",
  });

  // When a step says no ------------------------------------------------------------
  begin("Reference");
  s = add("CONTENT", "Reference");
  L.kicker(s, "When something stops");
  L.title(s, "A refusal always tells you three things");
  const refusal = [
    ["LuCircleX", "What stopped", "The check that failed, in a sentence. The message stays on screen until you have read it."],
    ["LuShieldAlert", "What it protects", "A signature that no longer covers the data, a role that may not approve its own work, a target that changed."],
    ["LuLightbulb", "What to do next", "The decision to record, the person to ask, or the step to go back to. Nothing is retried behind your back."],
  ];
  for (const [i, [icon, t, body]] of refusal.entries()) {
    const x = M + i * (cw3 + 0.3);
    L.card(s, { x, y: 1.9, w: cw3, h: 3.3, line: HEX.line, step: i + 1, label: "rf" + i });
    await L.iconDisc(s, { x: x + 0.3, y: 2.2, name: icon, fill: i === 0 ? C.accent6 : C.text1, step: i + 1, effect: "rise", label: "rfi" + i });
    L.text(s, t, { x: x + 0.3, y: 3.0, w: cw3 - 0.6, h: 0.45, fontSize: 20, bold: true, step: i + 1, effect: "rise", label: "rft" + i });
    L.text(s, body, { x: x + 0.3, y: 3.5, w: cw3 - 0.6, h: 1.6, fontSize: 15, color: C.accent4, step: i + 1, effect: "rise", label: "rfb" + i });
  }
  hood(s, ["Answer: a closed error code (PRECONDITION_FAILED, CAPABILITY_DENIED …), an exit code and a sentence naming the check.", "Never a cell value. The host logs it as METHOD_REFUSED."], { x: M, y: 5.5, w: W - 2 * M, h: 1.15, step: 4 });
  s.addNotes("A refusal is the product working. It always says what stopped, what the refusal protects, and what to do next. Underneath, the engine answers with a closed error code, an exit code and a sentence naming the check — never a cell value.");

  // Command line ------------------------------------------------------------------
  s = add("CONTENT_DARK", "Reference");
  L.kicker(s, "For technical readers", true);
  L.title(s, "The same migration from the command line");
  L.card(s, { x: M, y: 1.85, w: 7.35, h: 4.75, fill: C.text2, lift: false, step: 1, label: "code" });
  const cmds = [
    ["crucible-cli project create --project <id> --config <toml>", 1],
    ["crucible-cli preflight --project <id>", 1],
    ["crucible-cli extract --project <id> --config <toml>", 1],
    ["crucible-cli run new --project <id> --extract <hash>", 1],
    ["crucible-cli contract snapshot --project <id> --run <id>", 1],
    ["# the steps of a run: the interface, or host methods gate.*", 0],
    ["crucible-cli project close --project <id>   # once per signer", 1],
    ["crucible-cli audit verify --project <id>", 1],
  ];
  L.text(s, cmds.map(([t, real], i) => ({ text: t, options: { color: real ? HEX.paper : HEX.amber, breakLine: i < cmds.length - 1, paraSpaceAfter: 10 } })), { x: M + 0.35, y: 2.15, w: 6.75, h: 4.2, fontSize: 12.5, fontFace: L.MONO, step: 2, label: "cmds" });
  const codes = [["0", "Success"], ["1", "Configuration or argument"], ["2", "A gate stopped"], ["3", "An invariant is broken"], ["4", "A service level was missed"], ["5", "The destination does not match"], ["6", "The plan is stale"], ["7", "Capability denied"], ["8", "A GATE 0 precondition failed"], ["9", "Engine version incompatible"], ["10", "Internal"]];
  L.text(s, "EXIT CODES", { x: 8.35, y: 1.9, w: 4, h: 0.25, fontSize: 11, bold: true, charSpacing: 3, color: C.accent1, step: 3, label: "exk" });
  codes.forEach(([c, t], i) => {
    L.text(s, c, { x: 8.35, y: 2.25 + i * 0.39, w: 0.45, h: 0.35, fontSize: 14, fontFace: L.MONO, bold: true, color: C.accent1, step: 3, label: "exc" + i });
    L.text(s, t, { x: 8.85, y: 2.25 + i * 0.39, w: 3.9, h: 0.35, fontSize: 14, color: C.background1, step: 3, label: "ext" + i });
  });
  s.addNotes("Everything the interface does can be done from the command line, which is a client of the same host. Every command takes --json. The exit code says what kind of stop it was; the operator guide lists them with what to do for each.");

  // Glossary ----------------------------------------------------------------------
  s = add("CONTENT_TINT", "Reference");
  L.kicker(s, "Words used on the screens");
  L.title(s, "A short glossary");
  const words = [
    ["Legacy study · A", "The study in the old system. One frozen copy is taken; it is never changed."],
    ["Transformed data · B", "The legacy data after the signed mapping plan was applied to it."],
    ["Target · V", "The new study in Vault EDC. In this delivery the target is the simulated vault (vaultsim): a test copy first, and the simulated vault (vaultsim) after two signatures."],
    ["Hash", "A short fingerprint of a file. Change one character and it changes."],
    ["Run", "One attempt to migrate a study from one frozen copy."],
    ["Sign-off", "A person's approval under their Windows account: one for the plan, one for the load."],
    ["Readback", "After the load, the target (V) is read again and compared with the transformed data (B), cell by cell."],
    ["Loss register", "Everything that did not reach the target, with its reason and its decision."],
    ["Close act", "The signed document that closes the migration and names every hash."],
  ];
  words.forEach(([t, d], i) => {
    const x = M + (i % 3) * (cw3 + 0.3), y = 1.85 + Math.floor(i / 3) * 1.6;
    L.card(s, { x, y, w: cw3, h: 1.42, step: 1 + Math.floor(i / 3), label: "w" + i });
    L.text(s, t, { x: x + 0.3, y: y + 0.2, w: cw3 - 0.6, h: 0.35, fontSize: 16, bold: true, step: 1 + Math.floor(i / 3), effect: "rise", label: "wt" + i });
    L.text(s, d, { x: x + 0.3, y: y + 0.58, w: cw3 - 0.6, h: 0.75, fontSize: 14, color: C.accent4, step: 1 + Math.floor(i / 3), effect: "rise", label: "wd" + i });
  });
  s.addNotes("The words the screens use, in plain terms. The technical names A, B and V appear in the Technical mode and in the documents.");

  // What changed in this build ------------------------------------------------
  s = add("CONTENT", "Reference");
  L.kicker(s, "What changed in this delivery");
  L.title(s, "What this build adds, and what only Veeva or a purchase can supply");
  const changed = [
    ["LuFileStack", "H-265 · columns with no casebook item", "Carried RAW-exact in a supplemental form <FORM>SUPP through the reviewed design-change path; no column with information is archived only."],
    ["LuListTree", "H-266 · rows the casebook cannot take", "Loaded whole in <FORM>SUPP with SUPPREASON and SUPPSRCKEY; collisions with existing casebooks are added as new supplemental instances (a top-up), never overwriting the site's casebooks."],
    ["LuShieldCheck", "W0 · integrity of approvals and sealed files", "Design-change approval is over the change file's hash; external sign-offs are hashed from their document; the close act needs two identities; verdicts are computed, and sealed files are written atomically."],
    ["LuScanSearch", "W2 · random realistic defects", "A deterministic injector with twenty kinds and a scorer over the engine's own run artifacts; declared undetectable classes stay listed in KNOWN_LIMITATIONS §2c."],
    ["LuMicroscope", "Real public data", "N_nhanes (CDC NHANES 2017–2018) and R_ist (International Stroke Trial IST-1 v2, Edinburgh DataShare doi:10.7488/ds/104, ODC-By v1.0); the IST-1 export shell is synthetic and declared."],
    ["LuLock", "Only Veeva or a purchase can supply", "A real Vault connection, a real Casebook Design Export (CRUCIBLE reads only its own crucible-cde-like format), validation against the real EDC Migrator (only vaultsim's own format exists, never validated against it), real Rave/InForm exports, a commercial code-signing certificate and formal validation."],
  ];
  const cw6 = (W - 2 * M - 0.3) / 2;
  for (const [i, [icon, t, body]] of changed.entries()) {
    const x = M + (i % 2) * (cw6 + 0.3), y = 1.8 + Math.floor(i / 2) * 1.55;
    await L.iconDisc(s, { x, y, d: 0.5, name: icon, fill: C.accent4, step: i + 1, effect: "rise", label: "ch" + i });
    L.text(s, t, { x: x + 0.65, y: y - 0.04, w: cw6 - 0.65, h: 0.36, fontSize: 15, bold: true, step: i + 1, effect: "rise", label: "cht" + i });
    L.text(s, body, { x: x + 0.65, y: y + 0.34, w: cw6 - 0.65, h: 1.0, fontSize: 11.5, color: C.accent4, step: i + 1, effect: "rise", label: "chb" + i });
  }
  s.addNotes("This slide gathers the changes made since the first delivery. H-265 and H-266 make the vault a complete destination for every source column and row with information: supplemental forms, SUPPREASON and SUPPSRCKEY, and collisions added as a top-up without overwriting the site's casebooks. W0 hardens approvals and sealed files: approval over the document hash, external sign-offs hashed from their document, two identities at the close, calculated verdicts and atomic writes. W2 adds a deterministic random-defect injector and scorer, with the residual undetectable classes declared. The delivery now includes two real public sources, CDC NHANES and IST-1 version 2 under ODC-By. The last card is the honest boundary: a real Vault, a real design export, validation against the real EDC Migrator, real Rave and InForm exports, a code-signing certificate and formal validation need Veeva, the sponsor or a purchase.");

  // Where next --------------------------------------------------------------------
  s = add("DARK", "Reference");
  L.text(s, "Where to go next", { x: M, y: 1.0, w: 11, h: 0.9, fontSize: 44, fontFace: L.THEME.headFontFace, color: C.background1, step: 1, effect: "rise", label: "t" });
  const docs = [
    ["install/INSTALL.md", "Set up the engine, the interface and the Python runtime on a clean machine."],
    ["guides/USER_GUIDE.md", "This guide in full, with every screen and every field."],
    ["guides/OPERATOR_GUIDE.md", "The command line, the configuration, the data root and the exit codes."],
    ["validation/VALIDATION_PACKAGE.md", "What was tested, how, and what is not claimed."],
    ["statements/KNOWN_LIMITATIONS.md", "What the program does not do yet, with the file to check."],
  ];
  docs.forEach(([d, t], i) => {
    const y = 2.35 + i * 0.82;
    L.text(s, d, { x: M, y, w: 5.2, h: 0.4, fontSize: 16, fontFace: L.MONO, color: C.accent1, step: 2 + i, label: "dn" + i });
    L.text(s, t, { x: 6.0, y, w: 6.7, h: 0.6, fontSize: 16, color: C.accent5, step: 2 + i, label: "dt" + i });
  });
  L.text(s, "All of them are in the delivery package, next to the program.", { x: M, y: 6.6, w: 10, h: 0.35, fontSize: 13, color: C.accent4, step: 8, label: "cap" });
  s.addNotes("Every document named here is in the delivery package. The user guide is the full version of this deck; the operator guide covers the command line and the configuration; the validation package and the known-limitations statement say what was tested and what is not claimed.");

  await L.write(pres, file);
}

build(process.argv[2] || "guide.pptx").catch((e) => { console.error(e); process.exit(1); });
