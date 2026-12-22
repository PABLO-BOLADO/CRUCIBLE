# Presentations

The generators of the two decks shipped in `delivery/presentations/`:

| Deck | Generator | For |
|---|---|---|
| `CRUCIBLE_project_presentation.pptx` (27 slides) | `project.js` | presenting and defending the tool: problem, design, evidence, limits, value |
| `CRUCIBLE_user_guide.pptx` (27 slides) | `guide.js` | using the tool: every screen in plain words, with an "under the hood" panel for technical readers |

Both decks carry speaker notes, sections, a theme (`theme.json`) and native PowerPoint
entrance animations and transitions.

## Build

Requires Node 20+ and Python 3 with `lxml` (and `Pillow` only to recrop the screenshots).

```
cd tools/presentations
npm install
pip install lxml
npm run build
```

- `project.js` / `guide.js` write the slides with pptxgenjs. A shape whose name starts
  with `A<step>_<effect>_` (effect: `fade`, `rise`, `wipe`, `zoom`) is animated at that step;
  a shape named `T_push` gives its slide a push transition, every other slide fades.
- `finish.py` writes the theme colours, the transitions and the animation timeline into
  the built file.
- `prepare_assets.py` recrops the interface screenshots (recorded mode, 1440x900 at 2x)
  into `assets/`. The committed `assets/` are enough to build.
- `render.ps1` exports every slide to PNG through PowerPoint, for visual checks.
- `video.ps1` exports a deck to MP4 through PowerPoint (`CRUCIBLE_project_presentation.mp4`,
  about 7 minutes, silent; the speaker notes are the script for a narrated take).
