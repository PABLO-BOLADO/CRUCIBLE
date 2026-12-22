#!/usr/bin/env python3
"""Build the self-contained CRUCIBLE interactive product guide.

Reads:
  - tools/guide/content.json (copy of the guide content source)
  - screenshots from --shots (PNG 2880x1800 + optional shots.json with focus rectangles)
  - testdata/*/EXPECTED.json from --testdata (figures for the Results slide, verified)
  - optional --video <mp4> and --chapters <json> (adds the video slide)

Writes (under --out, default delivery/guide):
  index.html, guide.css, guide.js, assets/*.webp (or .jpg) and, when given, assets/guide-video.mp4

Standard library + Pillow only.
"""

from __future__ import annotations

import argparse
import base64
import html
import json
import shutil
import sys
from pathlib import Path

SCRIPT_DIR = Path(__file__).resolve().parent
REPO_ROOT = SCRIPT_DIR.parents[1]
BUILDING_STEPS = [
    "CREATED",
    "PLANNED",
    "SIGNED_OFF_1",
    "TRANSFORMED",
    "CHECKED",
    "REHEARSED",
    "SIGNED_OFF_2",
    "CUTOVER",
    "LOADED",
    "VERIFIED",
    "REPORTED",
    "CLOSED",
]
FRAME_W, FRAME_H = 1064, 665
SHOT_CSS_W, SHOT_CSS_H = 1440, 900  # viewport of the captured interface (2880x1800 @2x)

TEST_CARDS = {
    "SIGNED_OFF_1": "1 · signature over the plan hash",
    "TRANSFORMED": "2 · independent auditors that must agree",
    "CHECKED": "201,552 · item groups in the package",
    "REHEARSED": "1,079,604 · values read back equal · 0 differ",
    "SIGNED_OFF_2": "1 · signature over the rehearsal evidence",
    "LOADED": "306 · casebooks written",
    "VERIFIED": "1,079,604 · values equal · 0 differ · 0 unexplained",
    "CLOSED": "2 · signatures from two different roles",
}

# Plain-language names for the run states shown on screen (no internal enum names in visible text).
STAGE_PLAIN = {
    "CREATED": "Created",
    "PLANNED": "Plan proposed",
    "SIGNED_OFF_1": "Mapping signed",
    "TRANSFORMED": "Transformed",
    "CHECKED": "Checked",
    "REHEARSED": "Rehearsed",
    "SIGNED_OFF_2": "Load approved",
    "CUTOVER": "Go / no-go recorded",
    "LOADED": "Loaded",
    "VERIFIED": "Verified",
    "REPORTED": "Reported",
    "CLOSED": "Closed",
}


def esc(value) -> str:
    return html.escape(str(value), quote=True)


def who_acts(roles) -> str:
    roles = list(roles or [])
    if (
        set(roles) >= {"Operator", "Supervisor", "Auditor", "Release"}
        or "Auditor" in roles
    ):
        return "Any role"
    if set(roles) == {"Supervisor", "Release"}:
        return "Supervisor and Release"
    if set(roles) == {"Operator", "Supervisor"}:
        return "Operator or Supervisor"
    return " and ".join(roles) if roles else "Any role"


# --------------------------------------------------------------------------- figures


def load_figures(testdata: Path):
    files = {
        "A_control": testdata / "A_control" / "EXPECTED.json",
        "B_poor": testdata / "B_poor" / "EXPECTED.json",
        "C_massive": testdata / "C_massive" / "EXPECTED.json",
    }
    data = {}
    for name, path in files.items():
        if not path.is_file():
            raise SystemExit(f"Missing expected file: {path}")
        with open(path, encoding="utf-8") as fh:
            data[name] = json.load(fh)
    A, B, C = data["A_control"], data["B_poor"], data["C_massive"]

    fig = {
        "A": {
            "equal": A["readback"]["equal"],
            "mismatch": A["readback"]["READBACK_MISMATCH"],
            "rule_effect": A["readback"]["RULE_EFFECT"],
            "subjects": A["source"]["odm"]["subjects"],
            "item_groups": A["package"]["per_level"]["item_groups"],
            "casebooks": A["modes"]["standalone"]["casebooks_written"],
            "audit_gaps": A["audit_archive"]["gaps"],
            "unexplained": A.get("lineage", {}).get("unexplained_ab", 0),
            "held_rejected": A["readback"]["HELD"] + A["readback"]["DEST_REJECTED"],
        },
        "B": {
            "equal": B["modes"]["standalone"]["readback"]["equal"],
            "mismatch": B["modes"]["standalone"]["readback"]["READBACK_MISMATCH"],
            "rule_effect": B["modes"]["standalone"]["readback"]["RULE_EFFECT"],
            "held_rejected": B["modes"]["standalone"]["readback"]["HELD"]
            + B["modes"]["standalone"]["readback"]["DEST_REJECTED"],
            "loaded_subjects": B["modes"]["standalone"]["casebooks_written"],
            "subjects": B["source"]["subjects"],
            "defects": len(B.get("defects", [])),
        },
        "C": {
            "equal": C["readback_after_run_3"]["equal"],
            "mismatch": C["readback_after_run_3"]["READBACK_MISMATCH"],
            "rule_effect": C["readback_after_run_3"]["RULE_EFFECT"],
            "held_rejected": C["readback_after_run_3"]["HELD"]
            + C["readback_after_run_3"]["DEST_REJECTED"],
            "subjects": C["source"]["odm"]["subjects"],
            "sites": len(C.get("sites", [])),
        },
    }
    # Cross-check against the figures the guide is specified to show.
    expected = {
        ("A", "equal"): 1079604,
        ("A", "mismatch"): 0,
        ("A", "rule_effect"): 0,
        ("A", "subjects"): 306,
        ("A", "casebooks"): 306,
        ("A", "item_groups"): 201552,
        ("A", "unexplained"): 0,
        ("A", "audit_gaps"): 0,
        ("A", "held_rejected"): 0,
        ("B", "equal"): 99335,
        ("B", "mismatch"): 0,
        ("B", "rule_effect"): 515,
        ("B", "held_rejected"): 0,
        ("B", "loaded_subjects"): 50,
        ("B", "subjects"): 50,
        ("B", "defects"): 35,
        ("C", "equal"): 10818150,
        ("C", "mismatch"): 0,
        ("C", "rule_effect"): 67212,
        ("C", "held_rejected"): 0,
        ("C", "subjects"): 6000,
        ("C", "sites"): 48,
    }
    mismatches = []
    for (study, key), want in expected.items():
        got = fig[study][key]
        if got != want:
            mismatches.append(
                f"{study}.{key}: EXPECTED.json says {got}, guide expects {want}"
            )
    if mismatches:
        raise SystemExit(
            "Figures in EXPECTED.json do not match the guide:\n  "
            + "\n  ".join(mismatches)
        )
    return fig, data


# --------------------------------------------------------------------------- screenshots


def convert_shots(shots_dir: Path, assets_dir: Path, quality: int):
    try:
        from PIL import Image, features
    except Exception as exc:  # pragma: no cover
        raise SystemExit(
            "Pillow is required to build the guide (pip install pillow): " + str(exc)
        )
    use_webp = bool(features.check("webp"))
    ext = ".webp" if use_webp else ".jpg"

    warnings = []
    wanted = (
        ["setup"]
        + BUILDING_STEPS
        + [
            "working-band",
            "close-act",
            "decisions",
            "audit",
            "technical",
            "welcome",
            "portfolio-board",
            "plan-steps",
            "data-grid",
        ]
    )
    assets = {}
    for stem in wanted:
        src = shots_dir / f"{stem}.png"
        if not src.is_file():
            warnings.append(f"missing screenshot: {src}")
            assets[stem] = None
            continue
        assets[stem] = _convert_one(
            Image, src, assets_dir, stem, ext, quality, use_webp
        )

    guided_src = shots_dir / "guided.png"
    guided_note = None
    if not guided_src.is_file():
        fallback = shots_dir / "VERIFIED.png"
        if not fallback.is_file():
            fallback = shots_dir / "outcome.png"
        if fallback.is_file():
            guided_src = fallback
            guided_note = (
                f"guided.png not found; used {fallback.name} for the Guided capture"
            )
            warnings.append(guided_note)
    if guided_src.is_file():
        assets["guided"] = _convert_one(
            Image, guided_src, assets_dir, "guided", ext, quality, use_webp
        )
    else:
        assets["guided"] = None
        warnings.append("no Guided screenshot available")
    return assets, warnings, guided_note


def reuse_assets(assets_dir: Path):
    """Reuse the WebP/JPEG already in the output assets folder (no Pillow, no screenshots folder).

    Used to rebuild index.html after a content or slide change when the captures have not changed.
    A screenshot that does not exist yet stays None and the slide shows the 'Screenshot not
    available' placeholder (never an invented capture).
    """
    wanted = (
        ["setup"]
        + BUILDING_STEPS
        + [
            "working-band",
            "close-act",
            "decisions",
            "audit",
            "technical",
            "guided",
            "welcome",
            "portfolio-board",
            "plan-steps",
            "data-grid",
        ]
    )
    stem_for_guided = None
    assets = {}
    warnings = []
    exts = (".webp", ".jpg", ".jpeg", ".png")
    for stem in wanted:
        found = None
        for ext in exts:
            p = assets_dir / f"{stem}{ext}"
            if p.is_file():
                found = f"assets/{p.name}"
                break
        assets[stem] = found
        if not found and stem != "guided":
            warnings.append(f"missing screenshot asset: {stem}")
    guided_src = assets_dir / "guided.webp"
    guided_note = None
    if guided_src.is_file():
        assets["guided"] = "assets/guided.webp"
    else:
        for fallback in (
            "VERIFIED.webp",
            "outcome.webp",
            "VERIFIED.jpg",
            "outcome.jpg",
        ):
            fb = assets_dir / fallback
            if fb.is_file():
                assets["guided"] = f"assets/{fb.name}"
                guided_note = (
                    f"guided capture not found; used {fb.name} for the Guided capture"
                )
                warnings.append(guided_note)
                break
    return assets, warnings, guided_note


def _convert_one(
    Image,
    src: Path,
    assets_dir: Path,
    stem: str,
    ext: str,
    quality: int,
    use_webp: bool,
):
    im = Image.open(src)
    if im.mode in ("RGBA", "LA", "P"):
        im = im.convert("RGBA")
        bg = Image.new("RGB", im.size, (255, 255, 255))
        bg.paste(im, mask=im.split()[-1])
        im = bg
    else:
        im = im.convert("RGB")
    if im.size != (1920, 1200):
        im = im.resize((1920, 1200), Image.LANCZOS)
    out = assets_dir / f"{stem}{ext}"
    if use_webp:
        im.save(out, "WEBP", quality=quality, method=6)
    else:
        im.save(out, "JPEG", quality=quality, optimize=True, progressive=True)
    return f"assets/{stem}{ext}"


def load_shots_json(shots_dir: Path):
    p = shots_dir / "shots.json"
    if not p.is_file():
        return {}
    try:
        with open(p, encoding="utf-8") as fh:
            data = json.load(fh)
        return data if isinstance(data, dict) else {}
    except Exception as exc:
        print(f"WARNING: could not read {p}: {exc}", file=sys.stderr)
        return {}


def lookup_rect(shots, filename: str):
    if filename in shots:
        return shots[filename]
    low = {str(k).lower(): v for k, v in shots.items()}
    return low.get(filename.lower())


_BTN_FONT = None
_BTN_FONT_TRIED = False


def est_button_width(text):
    """Approximate width (CSS px) of a product action button: 14px Segoe UI Semibold + 22px padding each side + border."""
    global _BTN_FONT, _BTN_FONT_TRIED
    if not _BTN_FONT_TRIED:
        _BTN_FONT_TRIED = True
        try:
            from PIL import ImageFont

            for name in ("seguisb.ttf", "segoeui.ttf"):
                for folder in ("C:/Windows/Fonts", "/usr/share/fonts/truetype/dejavu"):
                    try:
                        _BTN_FONT = ImageFont.truetype(f"{folder}/{name}", 14)
                        break
                    except Exception:
                        pass
                if _BTN_FONT is not None:
                    break
        except Exception:
            _BTN_FONT = None
    if _BTN_FONT is not None:
        try:
            return float(_BTN_FONT.getlength(str(text))) + 48.0
        except Exception:
            pass
    return len(str(text)) * 7.2 + 48.0


def classify_ring(rect, step_idx, steps):
    """Return (label, kind) for the focus ring of a step slide, or None.

    kind: "act" (the action button of this step), "next" (the action button of the following step)
    or "result" (a result card). An explicit `kind` in shots.json wins; otherwise an explicit
    `text`/`label`/`button` is compared with each step's ui_button; otherwise the rectangle is
    classified by its size against the expected widths of this step's and the next step's button.
    """
    if not isinstance(rect, dict):
        return None
    cur = steps[step_idx - 1]
    nxt = steps[step_idx] if step_idx < len(steps) else None
    kind = rect.get("kind")
    if kind not in ("act", "next", "result"):
        kind = None
    text = rect.get("text") or rect.get("label") or rect.get("button")
    if kind is None and isinstance(text, str) and text.strip():
        norm = lambda s: " ".join(str(s).lower().split())
        if norm(text) == norm(cur["ui_button"]):
            kind = "act"
        elif nxt is not None and norm(text) == norm(nxt["ui_button"]):
            kind = "next"
        else:
            kind = "result"
    if kind is None:
        try:
            w = float(rect["width"])
            h = float(rect["height"])
        except (KeyError, TypeError, ValueError):
            w = h = 0.0
        if w > 260.0 or h > 70.0 or h < 36.0:
            kind = "result"
        else:
            wc = est_button_width(cur["ui_button"])
            if nxt is not None:
                wn = est_button_width(nxt["ui_button"])
                kind = "act" if abs(w - wc) <= abs(w - wn) else "next"
                if min(abs(w - wc), abs(w - wn)) > max(wc, wn) * 0.35:
                    kind = "result"
            else:
                kind = "act" if abs(w - wc) <= max(30.0, wc * 0.35) else "result"
    if kind == "next" and nxt is None:
        kind = "result"
    if kind == "act":
        return ("This is where you act", "act")
    if kind == "next":
        return (f"Next: {nxt['ui_title']}", "next")
    return ("The result", "result")


def ring_html(rect, label, kind):
    if not isinstance(rect, dict):
        return ""
    try:
        x = float(rect["x"])
        y = float(rect["y"])
        w = float(rect["width"])
        h = float(rect["height"])
    except (KeyError, TypeError, ValueError):
        return ""
    sx = FRAME_W / float(SHOT_CSS_W)
    sy = FRAME_H / float(SHOT_CSS_H)
    left = x * sx - 6.0
    top = y * sy - 6.0
    width = w * sx + 12.0
    height = h * sy + 12.0
    width = min(width, FRAME_W)
    height = min(height, FRAME_H)
    left = max(0.0, min(left, FRAME_W - width))
    top = max(0.0, min(top, FRAME_H - height))
    frame_style = (
        f"left:{left:.2f}px;top:{top:.2f}px;width:{width:.2f}px;height:{height:.2f}px;"
    )
    # Short label near the ring, clamped inside the frame.
    lw = min(FRAME_W - 16.0, max(140.0, len(label) * 8.1 + 28.0))
    lh = 36.0
    lx = min(max(left + width / 2.0 - lw / 2.0, 8.0), FRAME_W - lw - 8.0)
    if top - lh - 8.0 >= 4.0:
        ly = top - lh - 4.0
    else:
        ly = top + height + 6.0
        if ly + lh > FRAME_H - 4.0:
            ly = min(max(4.0, top + 6.0), FRAME_H - lh - 4.0)
    label_style = (
        f"left:{lx:.1f}px;top:{ly:.1f}px;max-width:{FRAME_W - lx - 8.0:.0f}px;"
    )
    return (
        f'<div class="focus-ring ring-{kind}" style="{frame_style}" aria-hidden="true"></div>'
        f'<div class="ring-label ring-label-{kind}" style="{label_style}" aria-hidden="true">{esc(label)}</div>'
    )


def shot_frame(asset, alt, title=None, ring=None, frame_class=""):
    cls = "shot-frame" + (f" {frame_class}" if frame_class else "")
    if not asset:
        return (
            f'<div class="{cls}" role="img" aria-label="{esc(alt)}">'
            f'<div style="display:flex;align-items:center;justify-content:center;width:100%;height:100%;'
            f'color:#55617a;font-size:18px;background:#eef1f7;">Screenshot not available</div></div>'
        )
    title_attr = title or alt
    overlay = ""
    if ring is not None and len(ring) == 3:
        overlay = ring_html(ring[0], ring[1], ring[2])
    return (
        f'<div class="{cls}">'
        f'<button class="shot-btn" type="button" data-shot-title="{esc(title_attr)}" '
        f'aria-label="Open screenshot full screen: {esc(alt)}">'
        f'<img src="{esc(asset)}" alt="{esc(alt)}" width="1064" height="665">'
        f"</button>{overlay}</div>"
    )


# --------------------------------------------------------------------------- video


def parse_time(value) -> float:
    if isinstance(value, (int, float)):
        return float(value)
    s = str(value).strip()
    if not s:
        return 0.0
    if ":" in s:
        total = 0.0
        for part in s.split(":"):
            total = total * 60.0 + float(part)
        return total
    return float(s.replace(",", "."))


def load_chapters(path: Path):
    if not path:
        return []
    with open(path, encoding="utf-8") as fh:
        data = json.load(fh)
    if isinstance(data, dict):
        items = data.get("chapters") or data.get("items") or data.get("marks") or []
    elif isinstance(data, list):
        items = data
    else:
        items = []
    out = []
    for it in items:
        if not isinstance(it, dict):
            continue
        raw_start = None
        for key in ("start", "time", "t", "at", "seconds", "from"):
            if key in it and it[key] is not None:
                raw_start = it[key]
                break
        try:
            start = parse_time(raw_start if raw_start is not None else 0)
        except (TypeError, ValueError):
            start = 0.0
        title = (
            it.get("title")
            or it.get("label")
            or it.get("name")
            or it.get("text")
            or it.get("caption")
            or f"Chapter {len(out) + 1}"
        )
        out.append({"start": start, "title": str(title)})
    out.sort(key=lambda c: c["start"])
    return out


def fmt_time(sec: float) -> str:
    sec = max(0, int(round(float(sec))))
    return f"{sec // 60}:{sec % 60:02d}"


# --------------------------------------------------------------------------- slide builders


def make_slide(slug, theme, label, title, body, notes, attrs=""):
    return {
        "slug": slug,
        "theme": theme,
        "label": label,
        "title": title,
        "body": body,
        "notes": notes,
        "attrs": attrs,
    }


def build_slides(
    content, assets, shots, fig, guided_note, video_asset, chapters, vtt_asset=None
):
    steps = content["steps"]
    screens = content["screens"]
    modes = content["modes"]
    slides = []
    n_steps = len(steps)

    # 1 — Cover ------------------------------------------------------------
    A = fig["A"]
    cover_body = f"""
<div class="cover-deco" aria-hidden="true"></div>
<div class="cover-body">
  <div class="cover-left">
    <h1 class="title cover-title">Every value,
accounted for.</h1>
    <p class="lead cover-lead">CRUCIBLE migrates a clinical study out of a legacy EDC and proves, value by value, that nothing was lost, changed or invented on the way.</p>
    <div class="cover-cta">
      <a class="btn primary" href="#/setup">Start the walkthrough →</a>
      <a class="btn" href="#/route">See the whole route</a>
    </div>
  </div>
  <div class="cover-right">
    <div class="card proof-card">
      <h2 class="proof-title">Proof of one migration</h2>
      <ul class="proof-rows">
        <li><span class="k">Values read back equal</span><span class="v">{A["equal"]:,}</span></li>
        <li><span class="k">Values that differ</span><span class="v ok">{A["mismatch"]:,}</span></li>
        <li><span class="k">Unexplained between source and target</span><span class="v ok">{A["unexplained"]:,}</span></li>
        <li><span class="k">Casebooks written</span><span class="v">{A["casebooks"]:,}</span></li>
        <li><span class="k">Audit chain</span><span class="v ok">{"OK" if A["audit_gaps"] == 0 else "CHECK"}</span></li>
      </ul>
    </div>
    <div class="cover-foot">
      <p class="proof-foot">Study A_control · synthetic data · figures from the end-to-end run</p>
      <p class="proof-foot">Non-commercial demonstration · synthetic and public survey data only · the target is a simulated vault</p>
    </div>
  </div>
</div>"""
    slides.append(
        make_slide(
            "cover",
            "dark",
            "CRUCIBLE · Interactive product guide",
            "Every value, accounted for.",
            cover_body,
            "This guide walks through the migration of the synthetic study A_control, end to end. "
            "Start with the proof card on the right: values read back equal, values that differ, unexplained difference, casebooks written and the audit chain. "
            "Use Start the walkthrough, or the arrow keys, to move through the slides.",
        )
    )

    # 2 — Promise ----------------------------------------------------------
    promise_cards = [
        (
            f"{A['equal']:,}",
            "Nothing is lost",
            "The simulated vault (vaultsim) is read back and compared with the transformed data (B), value by value. In this run, every one came back equal.",
        ),
        (
            f"{A['mismatch']:,}",
            "Nothing is unexplained",
            "Every cell is either equal, changed by a signed rule, or listed in the loss register with its reason. No fourth outcome exists.",
        ),
        (
            "2",
            "Nobody acts alone",
            "Two auditors written independently in different languages must agree, and the plan, the load and the close are signed by people in different roles.",
        ),
    ]
    cards_html = "\n".join(
        f'<article class="card promise-card"><div class="figure-72 num">{esc(num)}</div>'
        f"<h2>{esc(head)}</h2><p>{esc(text)}</p></article>"
        for num, head, text in promise_cards
    )
    slides.append(
        make_slide(
            "promise",
            "light",
            "THE PROMISE",
            "What a migration has to be able to prove",
            f'<h1 class="title">What a migration has to be able to prove</h1>\n<div class="promise-grid">\n{cards_html}\n</div>',
            "These three figures are the promise of the whole product. "
            "The simulated vault (vaultsim) is read back value by value against the transformed data (B), every cell has exactly one of three outcomes, and no role acts alone. "
            "Keep these numbers in mind: every later slide supports them.",
        )
    )

    # 3 — Route ------------------------------------------------------------
    route_cards = []
    for idx, st in enumerate(steps, 1):
        gates = " · ".join(st["gates"])
        route_cards.append(
            f'<a class="route-card" href="#/step/{idx}">'
            f'<div class="rc-top">{idx:02d} · {esc(gates)}</div>'
            f"<h3>{esc(st['ui_title'])}</h3>"
            f'<div class="rc-who">{esc(who_acts(st["roles"]))}</div></a>'
        )
    route_body = f"""
<h1 class="title">Twelve steps. Each one leaves evidence.</h1>
<p class="lead route-lead">Select a step to open it. The source copy is frozen at step 1 and never changes; the simulated vault (vaultsim) is written only at step 9.</p>
<div class="route-grid">
{"".join(route_cards)}
</div>"""
    slides.append(
        make_slide(
            "route",
            "dark",
            "THE ROUTE",
            "Twelve steps. Each one leaves evidence.",
            route_body,
            "There are twelve steps, and each one leaves evidence on disk. "
            "Use the grid to open any step, or walk them in order with the arrow keys. "
            "The source copy is frozen at step 1 and never changes; the simulated vault (vaultsim) is written only at step 9.",
        )
    )

    # Install and first start ------------------------------------------------
    install = content["install"]
    install_steps_html = "".join(
        f'<li><span class="pt-num" aria-hidden="true">{i}</span><p>{esc(text)}</p></li>'
        for i, text in enumerate(install["steps"], 1)
    )
    install_pending_html = "".join(f"<li>{esc(x)}</li>" for x in install["pending"])
    install_body = f"""
<h1 class="title">{esc(install["title"])}</h1>
<p class="lead" style="margin-top:10px;">{esc(install["lead"])}</p>
<div class="split" style="margin-top:14px;">
  <div class="split-left">
    <ol class="point-list install-list">{install_steps_html}</ol>
    <p class="body-text install-alt">{esc(install["alternative"])}</p>
    <div class="pending-box"><strong>{esc(install.get("pending_title", "Pending in the engine"))}</strong><ul>{install_pending_html}</ul></div>
  </div>
  <div class="split-right">
    {shot_frame(assets.get("welcome"), install["shot_alt"], "Welcome screen")}
  </div>
</div>"""
    slides.append(
        make_slide(
            "install",
            "light",
            "INSTALL & FIRST START",
            install["title"],
            install_body,
            install["notes"],
        )
    )

    # 4 — Set-up -----------------------------------------------------------
    setup_acts = content["setup_acts"]
    acts_html = []
    for act in setup_acts:
        acts_html.append(
            f'<article class="act-card">'
            f'<div class="act-head"><h3>{esc(act["ui_title"])}</h3>'
            f'<span class="act-gate">{esc(act["gate"])}</span></div>'
            f"<p>{esc(act['ui_text'])}</p>"
            f'<div class="act-meta">{esc(act["method"])} · {esc(who_acts(act["roles"]))}</div>'
            f"</article>"
        )
    setup_lead = screens[1]["description"] if len(screens) > 1 else ""
    setup_body = f"""
<h1 class="title">Four acts make a study ready</h1>
<p class="lead setup-lead">{esc(setup_lead)}</p>
<div class="split" style="margin-top:16px;">
  <div class="split-left">
    <div class="act-list">{"".join(acts_html)}</div>
  </div>
  <div class="split-right">
    {shot_frame(assets.get("setup"), "CRUCIBLE interface, Set-up screen: the four set-up acts that make a study ready to migrate.", "Set-up screen")}
  </div>
</div>"""
    slides.append(
        make_slide(
            "setup",
            "light",
            "SET-UP",
            "Four acts make a study ready",
            setup_body,
            "Before the twelve steps, four set-up acts make the study ready to migrate. "
            "Point out that the study is registered from its configuration file before anything is read from it, then frozen and indexed once. "
            "The legacy system is only read, never written.",
        )
    )

    # 5-16 — The twelve steps ---------------------------------------------
    for idx, st in enumerate(steps, 1):
        stage = st["stage"]
        gates = " · ".join(st["gates"])
        is_last = idx == n_steps
        test = TEST_CARDS.get(stage)
        proof_html = ""
        if test:
            if " · " in test:
                fig_part, cap_part = test.split(" · ", 1)
            else:
                fig_part, cap_part = "", test
            proof_html = (
                f'<div class="proof-card-small">'
                f'<div class="pc-label">THE TEST</div>'
                f'<div class="pc-value"><span class="pc-fig">{esc(fig_part)}</span>'
                f'<span class="pc-cap">{esc(cap_part)}</span></div></div>'
            )
        dots = []
        for k, other in enumerate(steps, 1):
            cur = k == idx
            aria_cur = ' aria-current="step"' if cur else ""
            dots.append(
                f'<a class="step-dot{" current" if cur else ""}" href="#/step/{k}" '
                f'aria-label="Step {k}: {esc(other["ui_title"])}" title="Step {k}: {esc(other["ui_title"])}"{aria_cur}>{k}</a>'
            )
        plain_stage = STAGE_PLAIN.get(stage, stage.replace("_", " ").title())
        alt = f"CRUCIBLE interface, step {idx} of {n_steps}: {st['ui_title']} ({plain_stage})."
        raw_rect = lookup_rect(shots, f"{stage}.png")
        ring_cls = classify_ring(raw_rect, idx, steps)
        ring_spec = (raw_rect, ring_cls[0], ring_cls[1]) if ring_cls else None
        step_body = f"""
<div class="split">
  <div class="split-left">
    <div class="kicker">{esc(plain_stage)} · {esc(gates)}</div>
    <h1 class="title">{esc(st["ui_title"])}</h1>
    <p class="body-text" style="margin-top:14px;">{esc(st["ui_guided_text"])}</p>
    <dl class="fact-table">
      <div class="fact-row"><dt>Who acts</dt><dd>{esc(who_acts(st["roles"]))}</dd></div>
      <div class="fact-row"><dt>Engine method</dt><dd><span class="mono">{esc(st["method"])}</span></dd></div>
      <div class="fact-row"><dt>Run state after</dt><dd><span class="mono">{esc(plain_stage)}</span> <span class="gate-chip">· {esc(gates)}</span></dd></div>
    </dl>
    {proof_html}
  </div>
  <div class="split-right">
    {shot_frame(assets.get(stage), alt, f"Step {idx}: {st['ui_title']}", ring_spec)}
  </div>
</div>
<nav class="step-dots" aria-label="Steps of the run">
{"".join(dots)}
</nav>"""
        # Speaker notes for the twelve steps
        step_notes = {
            "CREATED": "Step 1 reads the legacy study once and takes a frozen, hashed copy. Every later check is made against this copy, cell by cell. The operator or a supervisor starts the run.",
            "PLANNED": "The engine proposes where every legacy column goes in the target study design and flags the mappings that need a person to look at them. No data is changed yet: the step produces the mapping plan and its hash. The operator or a supervisor runs it.",
            "SIGNED_OFF_1": "A supervisor reads the plan and signs it. The signature is over the plan's hash, so a change of one character invalidates it. Nothing moves forward without this approval.",
            "TRANSFORMED": "The transformation follows the signed plan. Two auditors, written independently in different languages, each recompute the result and must agree. If they disagree, the run stops.",
            "CHECKED": "Every transformed value is checked against the rules of the target study design. The load package is built for the simulated vault (vaultsim), with final reconciliation against the contract. For A_control the package holds 201,552 item groups.",
            "REHEARSED": "The package is written to a test copy of the simulated vault (vaultsim) and read back. What comes back must equal what was sent: 1,079,604 values equal and 0 differ. This rehearsal is the evidence the release owner will sign.",
            "SIGNED_OFF_2": "The release owner reviews the evidence of the rehearsal and signs it. Nothing is written to the simulated vault (vaultsim) without this signature. The signature covers the rehearsal evidence.",
            "CUTOVER": "The release owner records the go or no-go decision. The cutover record names who froze the source, the load window, the rollback criteria and the decision. A load into the simulated vault (vaultsim) does not start without a GO decision for this run.",
            "LOADED": "The load package is written and handed to the loader; it is the same content that was rehearsed. GATE 5 writes the package; GATE 5.5 writes it to the simulated vault (vaultsim) and reads it back. For A_control, 306 casebooks are written.",
            "VERIFIED": "The load package is written to the simulated vault (vaultsim) and read back. What comes back (V) is compared with the transformed data (B), value by value. Every cell is equal, changed by a signed rule, or listed in the loss register with its reason. The figures are 1,079,604 equal, 0 differ and 0 unexplained. Only the Release role holds both permissions this step needs: reading the simulated vault (vaultsim) back (AUDIT_VERIFY) and loading (LOAD).",
            "REPORTED": "The final report gathers the figures and hashes of every step, so a reviewer can recompute them. It is signed and belongs to the run. Any role can write and sign it.",
            "CLOSED": "The run is closed; the project's close act then names every run, the loss register and the archive. Closing needs two signatures from two different roles, a Supervisor and a Release.",
        }
        slides.append(
            make_slide(
                f"step/{idx}",
                "light",
                f"STEP {idx} OF {n_steps}",
                st["ui_title"],
                step_body,
                step_notes.get(stage, st.get("what_it_proves", "")),
            )
        )

    # 17 — Working ---------------------------------------------------------
    working_points = [
        "A band at the top shows the step in progress and its elapsed time.",
        "The action buttons are disabled while the engine works.",
        "You can close this window; the engine host keeps going.",
    ]
    slides.append(
        make_slide(
            "working",
            "light",
            "WORKING",
            "A long step shows that it is working",
            f"""
<h1 class="title">A long step shows that it is working</h1>
<div class="split" style="margin-top:24px;">
  <div class="split-left">
    <ol class="point-list">
      {"".join(f'<li><span class="pt-num" aria-hidden="true">{i}</span><p>{esc(p)}</p></li>' for i, p in enumerate(working_points, 1))}
    </ol>
  </div>
  <div class="split-right">
    {shot_frame(assets.get("working-band"), "CRUCIBLE interface during a long step: a working band names the step and the elapsed time, and the action buttons are disabled.", "Working band")}
  </div>
</div>""",
            "Long steps show a working band with the step name and the time elapsed. "
            "The action buttons are disabled while the engine works. "
            "The window can be closed safely: the engine host keeps going.",
        )
    )

    # 18 — Project close ---------------------------------------------------
    close_points = [
        "The act is built by the first signature and sealed by the second.",
        "An externally signed document is attached by its digest, never by its content.",
        "If one account holds both roles, the act records it in plain sight.",
    ]
    slides.append(
        make_slide(
            "close",
            "light",
            "PROJECT CLOSE",
            "Two signatures close a project",
            f"""
<h1 class="title">Two signatures close a project</h1>
<div class="split" style="margin-top:24px;">
  <div class="split-left">
    <ol class="point-list">
      {"".join(f'<li><span class="pt-num" aria-hidden="true">{i}</span><p>{esc(p)}</p></li>' for i, p in enumerate(close_points, 1))}
    </ol>
  </div>
  <div class="split-right">
    {shot_frame(assets.get("close-act"), "CRUCIBLE interface, Close act screen: the signed document that closes the migration and its two-signature panel.", "Close act screen")}
  </div>
</div>""",
            "The first signature builds the close act and the second, from the other role, seals it. "
            "An external sign-off is attached by its digest, never by its content. "
            "If one account holds both roles, the act records that in plain sight.",
        )
    )

    # 19 — Decisions -------------------------------------------------------
    decision_points = [
        "Six kinds: a row, a visit that did not occur, a column, a policy, a pattern, the sponsor’s word.",
        "The role is checked before anything is written.",
        "Every decision is an event in the audit trail.",
    ]
    slides.append(
        make_slide(
            "decisions",
            "light",
            "DECISIONS",
            "A decision is the act of a person",
            f"""
<h1 class="title">A decision is the act of a person</h1>
<div class="split" style="margin-top:24px;">
  <div class="split-left">
    <ol class="point-list">
      {"".join(f'<li><span class="pt-num" aria-hidden="true">{i}</span><p>{esc(p)}</p></li>' for i, p in enumerate(decision_points, 1))}
    </ol>
  </div>
  <div class="split-right">
    {shot_frame(assets.get("decisions"), "CRUCIBLE interface, Decisions screen: everything a person decided on the run and the panel to record a decision.", "Decisions screen")}
  </div>
</div>""",
            "A decision is the act of a person, in six kinds: a row, a visit that did not occur, a column, a policy, a pattern, or the sponsor’s word. "
            "The role is checked before anything is written, and every decision is an event in the audit trail.",
        )
    )

    # 20 — Audit trail -----------------------------------------------------
    audit_points = [
        "Who, when, which capability, which artefact.",
        "Verification can be run by any role at any time.",
        "No clinical value is ever written to a log.",
    ]
    slides.append(
        make_slide(
            "audit",
            "light",
            "AUDIT TRAIL",
            "A chain anyone can recompute",
            f"""
<h1 class="title">A chain anyone can recompute</h1>
<div class="split" style="margin-top:24px;">
  <div class="split-left">
    <ol class="point-list">
      {"".join(f'<li><span class="pt-num" aria-hidden="true">{i}</span><p>{esc(p)}</p></li>' for i, p in enumerate(audit_points, 1))}
    </ol>
  </div>
  <div class="split-right">
    {shot_frame(assets.get("audit"), "CRUCIBLE interface, Audit trail screen: every act on the study in order, each entry chained to the one before.", "Audit trail screen")}
  </div>
</div>""",
            "The audit trail records who, when, which capability and which artefact for every act. "
            "Each entry is chained to the one before, so anyone can recompute the chain. "
            "Any role can verify it at any time, and no clinical value is ever written to a log.",
        )
    )

    # 21 — Two modes -------------------------------------------------------
    guided_alt = "CRUCIBLE interface in Guided mode: the same screens in plain words with technical detail folded."
    technical_alt = "CRUCIBLE interface in Technical mode: the same screens with ids, hashes and raw documents open."
    if guided_note:
        guided_alt = "CRUCIBLE interface in Guided mode (capture from the VERIFIED screen: guided.png was not available)."
    guided_cap = (
        "Guided: plain words, the next thing to do, the technical detail folded."
    )
    technical_cap = (
        "Technical: the same screens with every id, hash and raw document open."
    )
    big_shot = (
        (
            f'<div class="shot-frame">'
            f'<button class="shot-btn" type="button" data-shot-title="{esc(guided_alt)}" '
            f'aria-label="Open screenshot full screen: {esc(guided_alt)}">'
            f'<img id="modeBigImg" src="{esc(assets.get("guided") or "")}" alt="{esc(guided_alt)}" width="1064" height="665">'
            f"</button></div>"
        )
        if assets.get("guided")
        else shot_frame(None, guided_alt)
    )
    thumb_guided = shot_frame(assets.get("guided"), guided_alt, "Guided mode")
    thumb_tech = shot_frame(assets.get("technical"), technical_alt, "Technical mode")
    modes_attrs = (
        f' data-current-mode="guided"'
        f' data-mode-guided="{esc(assets.get("guided") or "")}"'
        f' data-mode-technical="{esc(assets.get("technical") or "")}"'
        f' data-mode-guided-alt="{esc(guided_alt)}"'
        f' data-mode-technical-alt="{esc(technical_alt)}"'
        f' data-mode-guided-caption="{esc(guided_cap)}"'
        f' data-mode-technical-caption="{esc(technical_cap)}"'
    )
    modes_body = f"""
<h1 class="title">The same facts, folded or open</h1>
<div class="modes-body">
  <div class="modes-left">
    <div class="card mode-card"><h3>Guided</h3><p>{esc(modes["guided"])}</p></div>
    <div class="card mode-card"><h3>Technical</h3><p>{esc(modes["technical"])}</p></div>
    <div class="mode-thumbs">
      <div class="mode-thumb"><div class="thumb-cap">Guided</div>{thumb_guided}</div>
      <div class="mode-thumb"><div class="thumb-cap">Technical</div>{thumb_tech}</div>
    </div>
  </div>
  <div class="modes-right">
    <div class="mode-switch" role="group" aria-label="Reading mode">
      <button type="button" data-mode-btn="guided" aria-pressed="true">Guided</button>
      <button type="button" data-mode-btn="technical" aria-pressed="false">Technical</button>
    </div>
    <div class="mode-big">{big_shot}</div>
    <p class="mode-caption" id="modeCaption">{esc(guided_cap)}</p>
  </div>
</div>"""
    slides.append(
        make_slide(
            "modes",
            "light",
            "TWO MODES",
            "The same facts, folded or open",
            modes_body,
            "Guided and Technical are two ways of reading the same facts, never two sets of facts. "
            "Guided uses plain words and folds the technical detail away; Technical opens every identifier, hash and raw document. "
            "Use the Guided and Technical switch to compare them on the same screen.",
        )
    )
    slides[-1]["attrs"] = modes_attrs

    # New interface views (W10) ----------------------------------------------
    new_ui = content["new_ui"]
    new_ui_cards = []
    for card in new_ui["cards"]:
        pending_html = (
            f'<div class="new-ui-pending"><span class="pending-chip">pending in the engine</span> {esc(card["pending"])}</div>'
            if card.get("pending")
            else ""
        )
        new_ui_cards.append(
            f'<article class="card new-ui-card">'
            f"<h3>{esc(card['title'])}</h3>"
            f"<p>{esc(card['text'])}</p>"
            f"{pending_html}"
            f'<div class="new-ui-shot">{shot_frame(assets.get(card["shot"]), card["alt"], card["title"])}</div>'
            f"</article>"
        )
    new_ui_pending = (
        "".join(f"<li>{esc(x)}</li>" for x in new_ui["pending"].split("; "))
        if isinstance(new_ui.get("pending"), str)
        else "".join(f"<li>{esc(x)}</li>" for x in new_ui.get("pending", []))
    )
    new_ui_body = f"""
<h1 class="title">{esc(new_ui["title"])}</h1>
<p class="lead" style="margin-top:10px;">{esc(new_ui["lead"])}</p>
<div class="new-ui-grid">
{"".join(new_ui_cards)}
</div>
<div class="pending-box new-ui-note"><strong>{esc(new_ui.get("pending_title", "Pending in the engine"))}</strong><ul>{new_ui_pending}</ul></div>"""
    slides.append(
        make_slide(
            "new-ui",
            "light",
            "THE INTERFACE, W10",
            new_ui["title"],
            new_ui_body,
            new_ui["notes"],
        )
    )

    # 22 — Results ---------------------------------------------------------
    B, C = fig["B"], fig["C"]
    result_cols = [
        (
            "A_control",
            "Clean",
            "An open CDISC pilot study (CDISCPILOT01) in a legacy shape. Nothing may be lost.",
            A["equal"],
            [
                ("Values that differ", f"{A['mismatch']:,}", A["mismatch"] == 0),
                ("Changed by a signed rule", f"{A['rule_effect']:,}", False),
                (
                    "Held or rejected at close",
                    f"{A['held_rejected']:,}",
                    A["held_rejected"] == 0,
                ),
                ("Subjects", f"{A['subjects']:,}", False),
            ],
        ),
        (
            "B_poor",
            "Poor",
            f"A small study seeded with {B['defects']} catalogued defects. Every one must be caught with its reason.",
            B["equal"],
            [
                ("Values that differ", f"{B['mismatch']:,}", B["mismatch"] == 0),
                ("Changed by a signed rule", f"{B['rule_effect']:,}", False),
                (
                    "Held or rejected at close",
                    f"{B['held_rejected']:,}",
                    B["held_rejected"] == 0,
                ),
                (
                    "Subjects",
                    f"{B['loaded_subjects']:,} of {B['subjects']:,} loaded",
                    False,
                ),
            ],
        ),
        (
            "C_massive",
            "Massive",
            f"A {C['subjects']:,}-subject, {C['sites']}-site study with a 1–3 % defect rate, for capacity and time.",
            C["equal"],
            [
                ("Values that differ", f"{C['mismatch']:,}", C["mismatch"] == 0),
                ("Changed by a signed rule", f"{C['rule_effect']:,}", False),
                (
                    "Held or rejected at close",
                    f"{C['held_rejected']:,}",
                    C["held_rejected"] == 0,
                ),
                ("Subjects", f"{C['subjects']:,}", False),
            ],
        ),
    ]
    cols_html = []
    for name, kind, desc, equal, rows in result_cols:
        rows_html = "".join(
            f'<li><span class="rk">{esc(label)}</span><span class="rv{" ok" if ok else ""}">{esc(val)}</span></li>'
            for label, val, ok in rows
        )
        cols_html.append(
            f'<article class="card result-col">'
            f'<div class="result-head"><span class="result-name">{esc(name)}</span>'
            f'<span class="result-kind">{esc(kind)}</span></div>'
            f'<p class="result-desc">{esc(desc)}</p>'
            f'<div class="result-main"><div class="rm-label">Values read back equal</div>'
            f'<div class="rm-fig">{esc(f"{equal:,}")}</div></div>'
            f'<ul class="result-rows">{rows_html}</ul></article>'
        )
    results_body = f"""
<h1 class="title">Clean, poor and massive: the same proof</h1>
<div class="results-grid">
{"".join(cols_html)}
</div>
<p class="results-band">Every value that differs from the transformed data (B) is explained by a signed rule; every row not loaded is in the loss register with its reason.</p>
<p class="results-foot">Expected figures each study must match at close (testdata/*/EXPECTED.json). A_control: measured through the interface end to end. Synthetic data.</p>"""
    slides.append(
        make_slide(
            "results",
            "light",
            "RESULTS",
            "Clean, poor and massive: the same proof",
            results_body,
            "Three studies exercise the same proof at three scales: clean control, poor with injected defects, and massive. "
            "Each column shows the figures that study must match at close, read from its EXPECTED.json. "
            "A_control was measured through the interface end to end, and all data is synthetic.",
        )
    )

    # 23 — Video (only when --video is passed) ----------------------------
    if video_asset:
        if chapters:
            chapter_btns = "".join(
                f'<button type="button" class="chapter-btn" data-start="{ch["start"]:.2f}">'
                f'<span class="ch-t">{esc(fmt_time(ch["start"]))}</span>'
                f'<span class="ch-title">{esc(ch["title"])}</span></button>'
                for ch in chapters
            )
            chapters_html = f'<div class="chapters" aria-label="Video chapters">{chapter_btns}</div>'
        else:
            chapters_html = '<p class="video-note">Play the video to watch the walkthrough from set-up to close.</p>'
        track_html = (
            f'<track kind="subtitles" src="{esc(vtt_asset)}" srclang="en" label="English" default>'
            if vtt_asset
            else ""
        )
        video_body = f"""
<h1 class="title">Watch the walkthrough</h1>
<p class="lead" style="margin-top:12px;">The walk from set-up to close, chapter by chapter.</p>
<div class="video-body">
  <div class="video-left">
    <div class="video-frame">
      <video id="guideVideo" controls preload="metadata" playsinline src="{esc(video_asset)}">
        {track_html}
        Your browser does not support the video element.
      </video>
    </div>
  </div>
  <div class="video-right">
    {chapters_html}
  </div>
</div>"""
        slides.append(
            make_slide(
                "video",
                "light",
                "VIDEO",
                "Watch the walkthrough",
                video_body,
                "The video shows the walkthrough from set-up to close in one take. "
                "Use the chapters to jump to the part you want to discuss. "
                "Each chapter matches a section of this guide.",
            )
        )

    # 24 — Limits ----------------------------------------------------------
    limits = [
        (
            "The simulated vault (vaultsim) is a test double",
            "Every load, rehearsal and readback runs against the simulated vault (vaultsim), a local Python double built from public documentation. CRUCIBLE has never connected to a real Vault, by design (non-interference); the package written is in vaultsim's own format, built from public documentation and never validated against the real EDC Migrator.",
        ),
        (
            "Four source profiles, from public documentation",
            "The engine host reads generic ODM (ODM 1.3.2 metadata plus SAS XPT datasets), Rave, InForm and generic CSV, never checked against a customer export. sas7bdat is not implemented; the Excel, SQLite, Parquet and ODBC readers are library only.",
        ),
        (
            "Synthetic and public data only",
            "Three synthetic studies, a public survey set (CDC NHANES 2017–2018) and a real stroke-trial set (IST-1 v2, ODC-By) in the Rave shape; the IST-1 set ran through the host to the close act (R_ist, 759 casebooks, 70,656 cells equal). No run on production-like clinical data has been made.",
        ),
        (
            "Identity is the Windows account",
            "The actor is the caller’s Windows account. A person can enrol a personal ECDSA P-256 key in the Windows software key store (not the TPM) and the acts of the reauth list need a Windows re-authentication through SSPI; signatures without an enrolled key still use the installation key.",
        ),
        (
            "Test certificate, no clean-room run yet",
            "The binaries and the MSI are signed with a self-signed test certificate only (untrusted on this machine); the portable folder and the per-user MSI install, first start and uninstall passed the IQ checks here, but Windows Sandbox is not available on this machine and the clean-room test is prepared, not run.",
        ),
        (
            "Pending in the engine",
            "The Tauri file dialog plugin (paths are still typed in text fields) and the exception-first portfolio dashboard (drawn from portfolio.status) are not in this build. The portfolio methods, the step editor (plan.preview_column, plan.edit_steps), the data grid (grid.page) and the decisions list (decisions.list) are answered by the host.",
        ),
        (
            "Memory at the largest scale",
            "On the largest test set (C_massive) the GATE 3 peak memory misses the 6 GB target of the plan: 11,243.1 MiB peak working set and 14,046.0 MB peak private commit in the resident run of 2026-12-21/22. delivery/RESULTS.md §7 and §14.2.",
        ),
    ]
    limit_cards = "".join(
        f'<article class="card limit-card"><div class="lc-num">{i:02d}</div>'
        f"<h3>{esc(title)}</h3><p>{esc(text)}</p></article>"
        for i, (title, text) in enumerate(limits, 1)
    )
    slides.append(
        make_slide(
            "limits",
            "dark",
            "LIMITS",
            "What this is not",
            f'<h1 class="title">What this is not</h1>\n<div class="limits-grid">{limit_cards}</div>',
            "Be straight about what this is not: the target is a local test double, never a real Vault. "
            "There are four source profiles from public documentation, synthetic and public survey data only, and identity is the Windows account. "
            "The release is signed with a test certificate and its installer passed the IQ checks here, but no clean-room run was made; "
            "and the GATE 3 peak memory at the largest scale misses the plan’s 6 GB target.",
        )
    )

    # 25 — Package ---------------------------------------------------------
    package_cards = [
        (
            "CRUCIBLE-portable-<version>.zip",
            "Portable package",
            "bin\\crucible-ui.exe, crucible-engine.exe, crucible-cli.exe; runtime\\python\\ (embedded CPython 3.12); share\\verifier-py\\; share\\vaultsim\\; demo\\ (generated A_control, target design and vault.db); config\\crucible.toml with data_root '%LOCALAPPDATA%\\CRUCIBLE\\data'; config\\roles.example.toml; README-FIRST.txt; SHA256SUMS.txt.",
        ),
        (
            "CRUCIBLE-<version>-x64.msi",
            "Per-user MSI (optional)",
            "Built from the same portable folder by delivery\\install\\wix\\: installs under %LOCALAPPDATA%\\Programs\\CRUCIBLE without administrator rights, Start Menu shortcut to bin\\crucible-ui.exe, clean uninstall; no firewall rule, service, ACL change or HKLM value.",
        ),
        (
            "delivery\\release\\verify-release.ps1",
            "Offline release check",
            "Verifies the outer and inner SHA256SUMS.txt, the complete portable layout, the data_root marker and scans every text file for user-profile paths, the current account name, SIDs, e-mail addresses and .env/.pfx/.key files. Used by the user and by sandbox-test.ps1.",
        ),
        (
            "delivery\\release\\sandbox",
            "Clean-room test",
            "CRUCIBLE-test.wsb and sandbox-test.ps1 for a disposable Windows Sandbox with networking disabled. Enabling Windows Sandbox is a step the user decides; nothing here enables it or installs anything.",
        ),
        (
            "delivery\\release\\RELEASE_NOTES.md",
            "Release notes and limitations",
            "Version, highlights H-265, H-266, W0, W2, W6/W7 and W10, hashes to be filled by the build, and the known limitations (KNOWN_LIMITATIONS.md, TRANSPARENCY.md).",
        ),
        (
            "delivery\\guides",
            "Guides",
            "Operator, user and security guides written from the implemented system, including this install flow. delivery\\validation and delivery\\REBUILD.md document validation and rebuilding.",
        ),
    ]
    pkg_cards = "".join(
        f'<article class="card pkg-card"><div class="pkg-path">{esc(path)}</div>'
        f'<p>{esc(desc)}</p><div class="pkg-kind">{esc(kind)}</div></article>'
        for path, kind, desc in package_cards
    )
    slides.append(
        make_slide(
            "package",
            "light",
            "PACKAGE",
            "Everything needed to check it yourself",
            f"""
<h1 class="title">Everything needed to check it yourself</h1>
<div class="package-grid">{pkg_cards}</div>
<div class="package-cta"><a class="btn primary" href="#/cover">Back to the start</a></div>""",
            "The package carries everything needed to check the work yourself. "
            "The engine host, the CLI and the interface are in bin; Auditor 2, the guides, validation and statements sit beside them. "
            "REBUILD.md gives the order to reproduce the delivery on a Windows machine, and Back to the start returns to the cover.",
        )
    )

    return slides


# --------------------------------------------------------------------------- assembly


def render_html(slides):
    total = len(slides)
    chunks = []
    for i, s in enumerate(slides, 1):
        prev_dis = " disabled" if i == 1 else ""
        next_dis = " disabled" if i == total else ""
        slug = s["slug"]
        anchor = slug.replace("/", "-")
        head = (
            '<header class="slide-head">'
            f'<div class="slide-label">{esc(s["label"])}</div>'
            '<nav class="slide-nav" aria-label="Guide navigation">'
            '<button class="btn" type="button" data-nav="route">Route</button>'
            f'<button class="btn" type="button" data-nav="prev"{prev_dis}>← Back</button>'
            f'<button class="btn primary" type="button" data-nav="next"{next_dis}>Next →</button>'
            "</nav></header>"
        )
        aria_label = f"{i} of {total}: {s['title']}"
        chunks.append(
            f'<section class="slide {s["theme"]}" id="slide-{anchor}" data-slug="{esc(slug)}" '
            f'role="group" aria-roledescription="slide" aria-label="{esc(aria_label)}" tabindex="-1"{s["attrs"]}>\n'
            f"{head}\n{s['body']}\n"
            f'<div class="slide-notes" hidden>{esc(s["notes"])}</div>\n'
            f"</section>"
        )

    slides_html = "\n".join(chunks)
    return f"""<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta name="color-scheme" content="light dark">
<meta name="description" content="CRUCIBLE interactive product guide: twelve steps of a clinical study migration, with the evidence each one leaves.">
<title>CRUCIBLE · Interactive product guide</title>
<link rel="stylesheet" href="guide.css">
</head>
<body>
<div class="progress-top" id="progressTop" aria-hidden="true"></div>
<main id="guide" aria-label="CRUCIBLE interactive product guide">
<div class="stage" id="stage">
{slides_html}
</div>
</main>
<div class="utility" aria-label="Guide tools">
  <button type="button" id="btnNotes" aria-pressed="false" aria-label="Toggle speaker notes (key P)">Notes (P)</button>
  <button type="button" id="btnPrint" aria-label="Print or export to PDF">Print / PDF</button>
</div>
<div class="notes-panel" id="notesPanel" role="region" aria-label="Speaker notes" hidden>
  <div class="notes-head">
    <span class="nh-label" id="notesLabel">Speaker notes</span>
    <button type="button" class="notes-close" id="notesClose">Close (Esc)</button>
  </div>
  <p class="notes-text" id="notesText"></p>
</div>
<div class="lightbox" id="lightbox" role="dialog" aria-modal="true" aria-label="Screenshot preview" hidden>
  <div class="lightbox-bar">
    <div class="lightbox-title" id="lightboxTitle">Screenshot</div>
    <div class="lightbox-tools">
      <button type="button" id="btnZoomOut" aria-label="Zoom out (minus)">−</button>
      <span class="lightbox-zoom" id="lightboxZoom" aria-live="polite">100%</span>
      <button type="button" id="btnZoomIn" aria-label="Zoom in (plus)">+</button>
      <button type="button" id="btnZoomReset" aria-label="Reset zoom (0)">Reset</button>
      <button type="button" id="btnLightboxClose" aria-label="Close screenshot preview (Escape)">Close (Esc)</button>
    </div>
  </div>
  <div class="lightbox-stage" id="lightboxStage"><img id="lightboxImg" alt=""></div>
</div>
<div id="live" class="sr-only" aria-live="polite"></div>
<script src="guide.js"></script>
</body>
</html>
"""


def main(argv=None):
    ap = argparse.ArgumentParser(
        description="Build the CRUCIBLE interactive product guide."
    )
    ap.add_argument(
        "--shots",
        default=None,
        help="folder with the PNG screenshots (and optional shots.json); required unless --reuse-assets",
    )
    ap.add_argument(
        "--reuse-assets",
        action="store_true",
        help="reuse the WebP/JPEG already in <out>/assets and rebuild only index.html, guide.css and guide.js (no Pillow, no shots)",
    )
    ap.add_argument(
        "--out",
        default=str(REPO_ROOT / "delivery" / "guide"),
        help="output folder (default: delivery/guide)",
    )
    ap.add_argument(
        "--content", default=str(SCRIPT_DIR / "content.json"), help="guide content JSON"
    )
    ap.add_argument(
        "--testdata",
        default=str(REPO_ROOT / "testdata"),
        help="folder holding A_control, B_poor, C_massive EXPECTED.json",
    )
    ap.add_argument("--video", default=None, help="optional walkthrough MP4")
    ap.add_argument(
        "--chapters", default=None, help="optional chapters JSON for the video"
    )
    ap.add_argument(
        "--vtt", default=None, help="optional WebVTT subtitles track for the video"
    )
    ap.add_argument(
        "--quality",
        type=int,
        default=86,
        help="image quality for WebP/JPEG (default 86)",
    )
    args = ap.parse_args(argv)

    out_dir = Path(args.out)
    assets_dir = out_dir / "assets"
    out_dir.mkdir(parents=True, exist_ok=True)
    if not args.reuse_assets:
        if not args.shots:
            raise SystemExit("--shots is required unless --reuse-assets is used")
        shots_dir = Path(args.shots)
        if not shots_dir.is_dir():
            raise SystemExit(f"Shots folder not found: {shots_dir}")
        if assets_dir.exists():
            for old in assets_dir.iterdir():
                if old.is_file():
                    old.unlink()
    assets_dir.mkdir(parents=True, exist_ok=True)

    with open(args.content, encoding="utf-8") as fh:
        content = json.load(fh)

    fig, _raw = load_figures(Path(args.testdata))
    print("Figures checked against testdata/*/EXPECTED.json:")
    print(
        f"  A_control: equal={fig['A']['equal']:,} mismatch={fig['A']['mismatch']} RULE_EFFECT={fig['A']['rule_effect']} subjects={fig['A']['subjects']:,} casebooks={fig['A']['casebooks']} item_groups={fig['A']['item_groups']:,}"
    )
    print(
        f"  B_poor:    equal={fig['B']['equal']:,} mismatch={fig['B']['mismatch']} RULE_EFFECT={fig['B']['rule_effect']} subjects={fig['B']['loaded_subjects']} of {fig['B']['subjects']}"
    )
    print(
        f"  C_massive: equal={fig['C']['equal']:,} mismatch={fig['C']['mismatch']} RULE_EFFECT={fig['C']['rule_effect']} subjects={fig['C']['subjects']:,}"
    )

    if args.reuse_assets:
        assets, warnings, guided_note = reuse_assets(assets_dir)
        shots = load_shots_json(Path(args.shots)) if args.shots else {}
    else:
        assets, warnings, guided_note = convert_shots(
            shots_dir, assets_dir, args.quality
        )
        shots = load_shots_json(shots_dir)

    video_asset = None
    vtt_asset = None
    chapters = []
    if args.video:
        vpath = Path(args.video)
        if not vpath.is_file():
            raise SystemExit(f"Video not found: {vpath}")
        suffix = vpath.suffix.lower() or ".mp4"
        dest = assets_dir / f"guide-video{suffix}"
        shutil.copyfile(vpath, dest)
        video_asset = f"assets/{dest.name}"
        if args.chapters:
            cpath = Path(args.chapters)
            if not cpath.is_file():
                raise SystemExit(f"Chapters file not found: {cpath}")
            chapters = load_chapters(cpath)
        if args.vtt:
            vpath_vtt = Path(args.vtt)
            if not vpath_vtt.is_file():
                raise SystemExit(f"VTT file not found: {vpath_vtt}")
            vdest = assets_dir / "guide-video.vtt"
            shutil.copyfile(vpath_vtt, vdest)
            # Inline the WebVTT as a data URL on the <track>: file:// pages treat each file as a
            # unique origin and Chromium refuses to load a separate .vtt from file://.
            vtt_data = base64.b64encode(vdest.read_bytes()).decode("ascii")
            vtt_asset = "data:text/vtt;base64," + vtt_data
            print(
                f"Subtitles: assets/{vdest.name} (embedded inline on the track for file:// use)"
            )
        print(
            f"Video: {video_asset} ({dest.stat().st_size / (1024 * 1024):.1f} MB), {len(chapters)} chapters"
        )

    slides = build_slides(
        content, assets, shots, fig, guided_note, video_asset, chapters, vtt_asset
    )
    html_text = render_html(slides)

    (out_dir / "index.html").write_text(html_text, encoding="utf-8")
    shutil.copyfile(SCRIPT_DIR / "guide.css", out_dir / "guide.css")
    shutil.copyfile(SCRIPT_DIR / "guide.js", out_dir / "guide.js")

    for w in warnings:
        print("WARNING: " + w, file=sys.stderr)
    total_bytes = sum(p.stat().st_size for p in out_dir.rglob("*") if p.is_file())
    print(f"Built {len(slides)} slides -> {out_dir / 'index.html'}")
    print(f"Total size: {total_bytes / (1024 * 1024):.2f} MB")
    return 0


if __name__ == "__main__":
    sys.exit(main())
