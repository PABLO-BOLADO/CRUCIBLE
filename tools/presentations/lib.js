// Shared design of the two CRUCIBLE decks: theme, layouts and the few
// components every slide is built from. The decks are written with
// pptxgenjs; animate.py adds the transitions and the entrance animations
// afterwards, from the shape names given here (A<step>_<effect>_<label>).

const path = require("path");
const fs = require("fs");
const pptxgen = require("pptxgenjs");
const React = require("react");
const ReactDOMServer = require("react-dom/server");
const sharp = require("sharp");
const icons = require("react-icons/lu");

const HEX = {
  ink: "16181D", // graphite: dark slides, titles
  ink2: "2A2E35", // raised surfaces on dark slides
  paper: "FFFFFF",
  mist: "F2F3F5", // light surfaces, tinted slides
  line: "D9DCE1",
  muted: "5F6670", // secondary text on light
  fog: "A9AFB8", // secondary text on dark
  amber: "E8801A", // the one accent: signatures, highlights
  amberDark: "B05F0A", // amber for small text on white
  green: "1E7A55", // verified, equal, zero defects
  blue: "2D3FB0", // the interface's own colour
  red: "B4232C", // refusals
};

// The same colours, by slot; finish.py writes them into the deck's theme.
const THEME = JSON.parse(fs.readFileSync(path.join(__dirname, "theme.json"), "utf8"));

const MONO = "Consolas";
const W = 13.333;
const H = 7.5;
const M = 0.6; // outer margin

let C; // scheme colours of the current deck

function deck(title, footer) {
  const pres = new pptxgen();
  pres.layout = "LAYOUT_WIDE";
  pres.theme = { headFontFace: THEME.headFontFace, bodyFontFace: THEME.bodyFontFace };
  pres.title = title;
  pres.author = "CRUCIBLE";
  pres.company = "CRUCIBLE";
  C = pres.SchemeColor;

  const foot = (dark) => [
    { text: { text: "CRUCIBLE  ·  " + footer, options: { x: M, y: 7.0, w: 6, h: 0.3, fontSize: 10, color: dark ? C.accent4 : C.accent4, margin: 0, charSpacing: 1 } } },
  ];
  const number = (dark) => ({ x: W - M - 0.8, y: 7.0, w: 0.8, h: 0.3, fontSize: 10, color: dark ? C.accent5 : C.accent4, align: "right" });

  pres.defineSlideMaster({ title: "DARK", background: { color: C.text1 }, objects: [] });
  pres.defineSlideMaster({
    title: "CONTENT",
    background: { color: C.background1 },
    margin: [0.5, 0.6, 0.6, 0.6],
    objects: [
      ...foot(false),
      { placeholder: { options: { name: "title", type: "title", x: M, y: 0.74, w: W - 2 * M, h: 0.8, fontSize: 32, bold: false, color: C.text1, fontFace: THEME.headFontFace, valign: "top", align: "left", margin: 0 }, text: "" } },
    ],
    slideNumber: number(false),
  });
  pres.defineSlideMaster({
    title: "CONTENT_TINT",
    background: { color: C.background2 },
    margin: [0.5, 0.6, 0.6, 0.6],
    objects: [
      ...foot(false),
      { placeholder: { options: { name: "title", type: "title", x: M, y: 0.74, w: W - 2 * M, h: 0.8, fontSize: 32, bold: false, color: C.text1, fontFace: THEME.headFontFace, valign: "top", align: "left", margin: 0 }, text: "" } },
    ],
    slideNumber: number(false),
  });
  pres.defineSlideMaster({
    title: "CONTENT_DARK",
    background: { color: C.text1 },
    margin: [0.5, 0.6, 0.6, 0.6],
    objects: [
      ...foot(true),
      { placeholder: { options: { name: "title", type: "title", x: M, y: 0.74, w: W - 2 * M, h: 0.8, fontSize: 32, bold: false, color: C.background1, fontFace: THEME.headFontFace, valign: "top", align: "left", margin: 0 }, text: "" } },
    ],
    slideNumber: number(true),
  });
  pres.defineSlideMaster({
    title: "SECTION",
    background: { color: C.text1 },
    objects: [
      ...foot(true),
      { placeholder: { options: { name: "title", type: "title", x: M, y: 2.9, w: 9.5, h: 1.1, fontSize: 48, color: C.background1, fontFace: THEME.headFontFace, valign: "top", align: "left", margin: 0 }, text: "" } },
      { placeholder: { options: { name: "body", type: "body", x: M, y: 4.05, w: 9.5, h: 0.9, fontSize: 20, color: C.accent5, valign: "top", align: "left", margin: 0 }, text: "" } },
    ],
    slideNumber: number(true),
  });
  return pres;
}

const tag = (step, effect, label) => (step ? `A${String(step).padStart(2, "0")}_${effect}_${label}` : `S_${label}`);

// ---- icons ---------------------------------------------------------------

const iconCache = new Map();
async function icon(name, hex, px = 256) {
  const key = `${name}:${hex}:${px}`;
  if (!iconCache.has(key)) {
    const Component = icons[name];
    if (!Component) throw new Error("no icon " + name);
    const svg = ReactDOMServer.renderToStaticMarkup(React.createElement(Component, { color: "#" + hex, size: px, strokeWidth: 1.75 }));
    const png = await sharp(Buffer.from(svg)).png().toBuffer();
    iconCache.set(key, "image/png;base64," + png.toString("base64"));
  }
  return iconCache.get(key);
}

// ---- text ----------------------------------------------------------------

function text(s, value, o) {
  const { step = 0, effect = "fade", label = "t", ...rest } = o;
  s.addText(value, { isTextBox: true, margin: 0, valign: "top", fontSize: 16, color: C.text1, objectName: tag(step, effect, label), ...rest });
}

function kicker(s, value, dark = false, step = 0) {
  text(s, value.toUpperCase(), { x: M, y: 0.42, w: 9, h: 0.28, fontSize: 12, bold: true, charSpacing: 3, color: dark ? C.accent1 : C.accent1, step, label: "kicker" });
}

function title(s, value) {
  s.addText(value, { placeholder: "title" });
}

// ---- shapes --------------------------------------------------------------

function shadow() {
  return { type: "outer", color: "000000", opacity: 0.12, blur: 10, offset: 2, angle: 90 };
}

function card(s, o) {
  const { x, y, w, h, fill = C.background1, line, step = 0, effect = "rise", label = "card", radius = 0.08, lift = true } = o;
  s.addShape("roundRect", {
    x, y, w, h, rectRadius: radius,
    fill: { color: fill },
    line: line ? { color: line, width: 0.75 } : { type: "none" },
    shadow: lift ? shadow() : undefined,
    objectName: tag(step, effect, label),
  });
}

async function iconDisc(s, o) {
  const { x, y, d = 0.62, name, fill = C.accent1, fg = HEX.paper, step = 0, effect = "zoom", label = "icon" } = o;
  s.addShape("ellipse", { x, y, w: d, h: d, fill: { color: fill }, line: { type: "none" }, objectName: tag(step, effect, label + "-disc") });
  const p = d * 0.25;
  s.addImage({ data: await icon(name, fg), x: x + p, y: y + p, w: d - 2 * p, h: d - 2 * p, objectName: tag(step, effect, label + "-glyph"), altText: name.replace(/^Lu/, "") });
}

// a monospace pill holding a hash or a code, the evidence motif of the decks
function chip(s, value, o) {
  const { x, y, w, h = 0.34, dark = false, step = 0, effect = "fade", label = "chip", size = 12 } = o;
  s.addShape("roundRect", { x, y, w, h, rectRadius: h / 2, fill: { color: dark ? C.text2 : C.background2 }, line: { color: dark ? C.text2 : C.accent5, width: 0.75 }, objectName: tag(step, effect, label + "-bg") });
  text(s, value, { x, y, w, h, fontFace: MONO, fontSize: size, color: dark ? C.accent5 : C.text1, align: "center", valign: "middle", step, effect, label });
}

// a numbered amber disc pointing at something on a screenshot
function marker(s, n, x, y, o = {}) {
  const { d = 0.36, step = 0, effect = "zoom" } = o;
  s.addShape("ellipse", { x: x - d / 2, y: y - d / 2, w: d, h: d, fill: { color: C.accent1 }, line: { color: C.background1, width: 2 }, shadow: shadow(), objectName: tag(step, effect, "marker" + n) });
  text(s, String(n), { x: x - d / 2, y: y - d / 2, w: d, h: d, fontSize: 14, bold: true, color: C.background1, align: "center", valign: "middle", step, effect, label: "marker" + n + "-n" });
}

function numberBadge(s, n, x, y, o = {}) {
  const { d = 0.42, fill = C.accent1, fg = C.background1, step = 0, effect = "zoom", size = 15 } = o;
  s.addShape("ellipse", { x, y, w: d, h: d, fill: { color: fill }, line: { type: "none" }, objectName: tag(step, effect, "badge" + n) });
  text(s, String(n), { x, y, w: d, h: d, fontSize: size, bold: true, color: fg, align: "center", valign: "middle", step, effect, label: "badge" + n + "-n" });
}

// ---- screenshots ---------------------------------------------------------

const ASSETS = path.join(__dirname, "assets");
const SIZES = {};
async function size(file) {
  if (!SIZES[file]) {
    const meta = await sharp(path.join(ASSETS, file)).metadata();
    SIZES[file] = { w: meta.width, h: meta.height };
  }
  return SIZES[file];
}

// A screenshot in a window frame. crop: the CSS box the picture was cut
// from (see prepare_assets.py), so markers can be placed in CSS pixels.
// Returns a function that turns CSS coordinates into slide inches.
async function screen(s, file, o) {
  const { x, y, w, step = 0, effect = "rise", label = "screen", caption, crop = [272, 56], bar = true } = o;
  const px = await size(file);
  const h = (w * px.h) / px.w;
  const barH = bar ? 0.3 : 0;
  s.addShape("roundRect", { x, y, w, h: h + barH, rectRadius: 0.06, fill: { color: C.background1 }, line: { color: C.accent5, width: 0.75 }, shadow: { type: "outer", color: "000000", opacity: 0.18, blur: 18, offset: 4, angle: 90 }, objectName: tag(step, effect, label + "-frame") });
  if (bar) {
    ["E5484D", "F5A524", "30A46C"].forEach((dot, i) => {
      s.addShape("ellipse", { x: x + 0.14 + i * 0.17, y: y + 0.1, w: 0.1, h: 0.1, fill: { color: dot }, line: { type: "none" }, objectName: tag(step, effect, label + "-dot" + i) });
    });
  }
  s.addImage({ path: path.join(ASSETS, file), x, y: y + barH, w, h, objectName: tag(step, effect, label + "-image"), altText: caption || "CRUCIBLE interface: " + file.replace(/\.jpg$/, "") });
  const scale = w / (px.w / 2); // inches per CSS pixel (pictures are at device scale 2)
  const at = (cx, cy) => [x + (cx - crop[0]) * scale, y + barH + (cy - crop[1]) * scale];
  return { h: h + barH, at };
}

// ---- the gate rail: the decks' motif -------------------------------------

const GATES = ["0", "1", "2", "3", "3.2", "4", "4.5", "5", "5.5"];
const SIGNOFF_AFTER = new Set(["2", "4.5"]);

function rail(s, o) {
  const { x, y, w, dark = true, step = 1, labels = true, d = 0.42 } = o;
  const gap = w / (GATES.length - 1);
  s.addShape("line", { x, y: y + d / 2, w, h: 0, line: { color: dark ? HEX.muted : HEX.line, width: 1.5 }, objectName: tag(step, "wipe", "rail-line") });
  GATES.forEach((g, i) => {
    const signed = SIGNOFF_AFTER.has(g);
    const cx = x + i * gap - d / 2;
    s.addShape("ellipse", {
      x: cx, y, w: d, h: d,
      fill: { color: signed ? C.accent1 : dark ? C.text1 : C.background1 },
      line: { color: signed ? C.accent1 : dark ? C.accent5 : C.accent4, width: 1.5 },
      objectName: tag(step + 1 + Math.floor(i / 2), "zoom", "gate" + g),
    });
    if (labels) {
      text(s, g, { x: cx - 0.2, y, w: d + 0.4, h: d, fontSize: g.length > 1 ? 10 : 12, bold: true, color: signed ? C.background1 : dark ? C.background1 : C.text1, align: "center", valign: "middle", step: step + 1 + Math.floor(i / 2), effect: "zoom", label: "gate" + g + "-n" });
    }
  });
}

async function write(pres, file) {
  await pres.writeFile({ fileName: file });
}

module.exports = { HEX, THEME, MONO, W, H, M, deck, tag, icon, text, kicker, title, card, iconDisc, chip, marker, numberBadge, screen, rail, write, shadow, get C() { return C; } };
