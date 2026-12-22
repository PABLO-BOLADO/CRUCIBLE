"""Finish a deck pptxgenjs wrote: theme colours, transitions, animations.

The deck's colours (theme.json) are written into its theme. pptxgenjs writes
no animation. The deck scripts name every shape that should
animate as  A<step>_<effect>_<anything>  (for example A03_rise_card2). This
script reads those names and writes, per slide:

* a transition (a fade, or a push for the section dividers, named on the
  slide by a shape whose name starts with T_push);
* one timing tree that starts by itself when the slide appears: the shapes of
  step 1 enter first, then step 2 a short delay later, and so on. Shapes of
  the same step enter together. Nothing waits for a click, so a presenter
  never shows a half-built slide by mistake.

Effects: fade, rise (fade while moving up a little), wipe (from the left),
zoom (fade while growing from the centre).

    python finish.py deck.pptx [deck2.pptx ...]

Needs lxml. The deck is rewritten in place.
"""

import json
import re
import shutil
import sys
import tempfile
import zipfile
from pathlib import Path

from lxml import etree

P = "http://schemas.openxmlformats.org/presentationml/2006/main"
A = "http://schemas.openxmlformats.org/drawingml/2006/main"
NS = {"p": P, "a": A}
NAME = re.compile(r"^A(\d+)_(fade|rise|wipe|zoom)_")
STEP_MS = 260
DUR_MS = {"fade": 500, "rise": 650, "wipe": 600, "zoom": 450}


class Ids:
    def __init__(self) -> None:
        self.n = 0

    def __call__(self) -> int:
        self.n += 1
        return self.n


def target(spid: str) -> str:
    return f'<p:tgtEl><p:spTgt spid="{spid}"/></p:tgtEl>'


def visible(ids: Ids, spid: str) -> str:
    return (
        f'<p:set><p:cBhvr><p:cTn id="{ids()}" dur="1" fill="hold"><p:stCondLst><p:cond delay="0"/>'
        f"</p:stCondLst></p:cTn>{target(spid)}<p:attrNameLst><p:attrName>style.visibility</p:attrName>"
        f'</p:attrNameLst></p:cBhvr><p:to><p:strVal val="visible"/></p:to></p:set>'
    )


def fade(ids: Ids, spid: str, dur: int) -> str:
    return (
        f'<p:animEffect transition="in" filter="fade"><p:cBhvr><p:cTn id="{ids()}" dur="{dur}"/>'
        f"{target(spid)}</p:cBhvr></p:animEffect>"
    )


def move(ids: Ids, spid: str, attr: str, start: str, end: str, dur: int) -> str:
    return (
        f'<p:anim calcmode="lin" valueType="num"><p:cBhvr><p:cTn id="{ids()}" dur="{dur}" decel="100000" '
        f'fill="hold"/>{target(spid)}<p:attrNameLst><p:attrName>{attr}</p:attrName></p:attrNameLst></p:cBhvr>'
        f'<p:tavLst><p:tav tm="0"><p:val><p:strVal val="{start}"/></p:val></p:tav>'
        f'<p:tav tm="100000"><p:val><p:strVal val="{end}"/></p:val></p:tav></p:tavLst></p:anim>'
    )


def effect(ids: Ids, kind: str, spid: str, delay: int, first: bool) -> str:
    dur = DUR_MS[kind]
    preset = {"fade": ("10", "0"), "rise": ("42", "0"), "wipe": ("22", "8"), "zoom": ("53", "16")}[kind]
    body = visible(ids, spid)
    if kind == "fade":
        body += fade(ids, spid, dur)
    elif kind == "rise":
        body += fade(ids, spid, dur)
        body += move(ids, spid, "ppt_x", "#ppt_x", "#ppt_x", dur)
        body += move(ids, spid, "ppt_y", "#ppt_y+.04", "#ppt_y", dur)
    elif kind == "wipe":
        body += (
            f'<p:animEffect transition="in" filter="wipe(left)"><p:cBhvr><p:cTn id="{ids()}" dur="{dur}"/>'
            f"{target(spid)}</p:cBhvr></p:animEffect>"
        )
    elif kind == "zoom":
        body += move(ids, spid, "ppt_w", "0", "#ppt_w", dur)
        body += move(ids, spid, "ppt_h", "0", "#ppt_h", dur)
        body += fade(ids, spid, dur)
    node = "afterEffect" if first else "withEffect"
    return (
        f'<p:par><p:cTn id="{ids()}" presetID="{preset[0]}" presetClass="entr" presetSubtype="{preset[1]}" '
        f'fill="hold" grpId="0" nodeType="{node}"><p:stCondLst><p:cond delay="{delay}"/></p:stCondLst>'
        f"<p:childTnLst>{body}</p:childTnLst></p:cTn></p:par>"
    )


def timing(items: list[tuple[int, str, str, str]]) -> str:
    """items: (step, effect, spid, element tag) sorted by step."""
    ids = Ids()
    root, seq, outer, inner = ids(), ids(), ids(), ids()
    first_step = items[0][0]
    effects = "".join(
        effect(ids, kind, spid, (step - first_step) * STEP_MS, i == 0)
        for i, (step, kind, spid, _) in enumerate(items)
    )
    builds = "".join(
        f'<p:bldP spid="{spid}" grpId="0" animBg="1"/>' for _, _, spid, tag in items if tag == "sp"
    )
    return (
        f'<p:timing xmlns:p="{P}"><p:tnLst><p:par><p:cTn id="{root}" dur="indefinite" restart="never" '
        f'nodeType="tmRoot"><p:childTnLst><p:seq concurrent="1" nextAc="seek"><p:cTn id="{seq}" '
        f'dur="indefinite" nodeType="mainSeq"><p:childTnLst><p:par><p:cTn id="{outer}" fill="hold">'
        f'<p:stCondLst><p:cond delay="indefinite"/><p:cond evt="onBegin" delay="0"><p:tn val="{seq}"/>'
        f'</p:cond></p:stCondLst><p:childTnLst><p:par><p:cTn id="{inner}" fill="hold"><p:stCondLst>'
        f'<p:cond delay="0"/></p:stCondLst><p:childTnLst>{effects}</p:childTnLst></p:cTn></p:par>'
        f"</p:childTnLst></p:cTn></p:par></p:childTnLst></p:cTn><p:prevCondLst><p:cond evt=\"onPrev\" "
        f'delay="0"><p:tgtEl><p:sldTgt/></p:tgtEl></p:cond></p:prevCondLst><p:nextCondLst>'
        f'<p:cond evt="onNext" delay="0"><p:tgtEl><p:sldTgt/></p:tgtEl></p:cond></p:nextCondLst>'
        f"</p:seq></p:childTnLst></p:cTn></p:par></p:tnLst>"
        + (f"<p:bldLst>{builds}</p:bldLst>" if builds else "")
        + "</p:timing>"
    )


def transition(push: bool) -> str:
    inner = '<p:push dir="u"/>' if push else "<p:fade/>"
    return f'<p:transition xmlns:p="{P}" spd="med">{inner}</p:transition>'


def process_slide(xml: bytes) -> tuple[bytes, int]:
    tree = etree.fromstring(xml)
    for old in tree.findall("p:transition", NS) + tree.findall("p:timing", NS):
        tree.remove(old)
    items, push = [], False
    for c_nv_pr in tree.iter(f"{{{P}}}cNvPr"):
        name = c_nv_pr.get("name", "")
        if name.startswith("T_push"):
            push = True
        match = NAME.match(name)
        if match:
            element = c_nv_pr.getparent().getparent()
            tag = etree.QName(element).localname
            items.append((int(match.group(1)), match.group(2), c_nv_pr.get("id"), tag))
    items.sort(key=lambda item: item[0])
    anchor = tree.find("p:clrMapOvr", NS)
    if anchor is None:
        anchor = tree.find("p:cSld", NS)
    position = list(tree).index(anchor) + 1
    tree.insert(position, etree.fromstring(transition(push)))
    if items:
        tree.insert(position + 1, etree.fromstring(timing(items)))
    return etree.tostring(tree, xml_declaration=True, encoding="UTF-8", standalone=True), len(items)


SLOTS = ["dk1", "lt1", "dk2", "lt2", "accent1", "accent2", "accent3", "accent4", "accent5", "accent6", "hlink", "folHlink"]
HEX6 = re.compile(rb'srgbClr val="([^"]*)"')


def apply_theme(xml: bytes, theme: dict) -> bytes:
    """Write the deck's own colours and name into the theme part.

    pptxgenjs writes the theme's two fonts but Office's stock palette, so a
    scheme colour would otherwise resolve to Office blue and orange.
    """
    tree = etree.fromstring(xml)
    tree.set("name", theme["name"])
    scheme = tree.find(".//a:clrScheme", NS)
    scheme.set("name", theme["name"])
    for slot in SLOTS:
        holder = scheme.find(f"a:{slot}", NS)
        for child in list(holder):
            holder.remove(child)
        etree.SubElement(holder, f"{{{A}}}srgbClr", val=theme["colors"][slot])
    return etree.tostring(tree, xml_declaration=True, encoding="UTF-8", standalone=True)


def check_colours(name: str, data: bytes) -> None:
    for value in HEX6.findall(data):
        if not re.fullmatch(rb"[0-9A-Fa-f]{6}", value):
            raise SystemExit(f"{name}: colour {value!r} is not six hex digits (a scheme colour in a hex-only option)")


def process(deck: Path) -> None:
    theme = json.loads((Path(__file__).parent / "theme.json").read_text(encoding="utf-8"))
    temp = Path(tempfile.mkdtemp()) / deck.name
    with zipfile.ZipFile(deck) as source, zipfile.ZipFile(temp, "w", zipfile.ZIP_DEFLATED) as out:
        total = 0
        for info in source.infolist():
            if info.filename.endswith("/"):
                continue  # folder entries upset some cloud services
            data = source.read(info.filename)
            if info.filename.endswith(".xml"):
                check_colours(info.filename, data)
            if re.fullmatch(r"ppt/slides/slide\d+\.xml", info.filename):
                data, count = process_slide(data)
                total += count
            elif re.fullmatch(r"ppt/theme/theme\d+\.xml", info.filename):
                data = apply_theme(data, theme)
            elif re.fullmatch(r"ppt/charts/chart\d+\.xml", info.filename):
                # pptxgenjs writes a value PowerPoint repairs; this is the form it accepts
                data = data.replace(b'<c:crossesAt val="autoZero"/>', b'<c:crosses val="autoZero"/>')
            out.writestr(info, data)
    shutil.move(str(temp), deck)
    print(f"{deck.name}: {total} animated shapes")


if __name__ == "__main__":
    for path in sys.argv[1:]:
        process(Path(path))
