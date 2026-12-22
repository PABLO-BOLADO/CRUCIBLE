# Interactive product guide generator

Builds the self-contained, offline product guide in `delivery/guide/` (`index.html`, `guide.css`,
`guide.js`, `assets/`). It opens with a double click (`file://`); no network, CDN or external fonts.

## Requirements

- Python 3.10+ with Pillow (`pip install pillow`).
- `tools/guide/content.json`: the guide texts (literal copy of the content source).

## Command

From the repository root, with the published (neutral-account) captures and the video:

```
python tools/guide/build_guide.py ^
  --shots "<e2e-work>/guide" ^
  --video "<e2e-work>/video/crucible-walkthrough.mp4" ^
  --chapters "<e2e-work>/video/chapters.json" ^
  --vtt "<e2e-work>/video/crucible-walkthrough.vtt"
```

In Git Bash use one line with `\` continuations. `--video` is optional; `--chapters` and `--vtt` are
added only with the video. Without `--video` the guide is built without the video slide.

### Rebuilding only the slides (`--reuse-assets`)

When the captures have not changed and only `content.json`, `build_guide.py` or `guide.css` changed,
there is no need for Pillow or the PNG shots folder: the existing WebP/JPEG files in
`delivery/guide/assets/` are reused. `--shots` is optional in this mode and its `shots.json` still
restores the focus rings on the step screenshots:

```
python tools/guide/build_guide.py --reuse-assets --shots "<e2e-work>/guide" \
  --video "<e2e-work>/video/crucible-walkthrough.mp4" \
  --chapters "<e2e-work>/video/chapters.json" \
  --vtt "<e2e-work>/video/crucible-walkthrough.vtt"
```

Screenshot stems the guide asks for: `setup`, the twelve run stages (`CREATED` … `CLOSED`),
`working-band`, `close-act`, `decisions`, `audit`, `technical`, `guided`, and the W10 screens
`welcome`, `portfolio-board`, `plan-steps`, `data-grid`. A stem with no capture yet stays `None` and
its slide shows the **Screenshot not available** placeholder — never an invented capture. The e2e
walk (`tools/e2e/walk.mjs`) captures the W10 screens in the same neutral-account run (1440x900
viewport, PNG at 2x: `plan-steps` and `data-grid` with the step editor and the grid live); the
placeholders disappear on the next build after that run.

## What it does

- Resizes every screenshot used to 1920 px wide and writes WebP (JPEG if Pillow lacks WebP) into
  `delivery/guide/assets/`.
- Draws an animated focus ring over the rectangle in `shots.json` for each step screenshot
  (coordinates in the 1440x900 interface viewport). The ring label and tone follow the step:
  `kind: "act"` -> "This is where you act"; `kind: "next"` -> "Next: <next step title>" (neutral);
  `kind: "result"` -> "The result". Without `kind`, an optional `text`/`label`/`button` is compared
  with each step's `ui_button`, or the rectangle size is compared with the expected button width;
  result cards and small status badges are labelled "The result".
- `guided.png` falls back to `VERIFIED.png` (or `outcome.png`) when absent; the generator prints a
  warning.
- Reads the Results figures from `testdata/*/EXPECTED.json` (`--testdata` to override) and stops if
  they do not match the figures the guide is specified to show.
- Copies the video to `assets/guide-video.mp4` and its WebVTT subtitles to `assets/guide-video.vtt`.
  The `<track kind="subtitles" srclang="en" default>` embeds the VTT inline as a `data:` URL because
  Chromium refuses to load a separate `.vtt` file from a `file://` page (unique origins).
- Copies `guide.css` and `guide.js` from this folder to the output folder.

## Output size

About 1.9 MB without video, about 9 MB with the 6.5 MB walkthrough video (under the 25 MB target).
