"""Turn the interface screenshots into the pictures the two decks use.

The screenshots are taken from the interface in recorded mode at 1440 x 900 CSS
pixels and a device scale of 2 (so 2880 x 1800 PNG files). Each picture of a
deck is either the whole window or the main panel of a screen, cropped so
that its text stays readable on a slide.

    python prepare_assets.py <folder with the PNG screenshots>

Needs Pillow. Writes JPEG files to ./assets next to this script.
"""

import sys
from pathlib import Path

from PIL import Image

HERE = Path(__file__).resolve().parent
OUT = HERE / "assets"
SCALE = 2  # device pixels per CSS pixel

# name of the output: (screenshot, crop box in CSS pixels or None for the whole window)
MAIN = (272, 56, 1440, 860)  # the main panel: no sidebar, no top bar, no footer
PICTURES = {
    "studies": ("studies", (272, 56, 1440, 520)),
    "setup": ("setup", (272, 56, 1440, 860)),
    "overview": ("overview", MAIN),
    "overview_full": ("overview", None),
    "step3": ("step3", (272, 56, 1440, 760)),
    "step5": ("step5", (272, 56, 1440, 760)),
    "plan": ("plan", MAIN),
    "decisions": ("decisions", MAIN),
    "signoffs": ("signoffs", MAIN),
    "outcome": ("outcome", MAIN),
    "loss_tech": ("loss-tech", MAIN),
    "loss_tech_full": ("loss-tech", None),
    "close": ("close", MAIN),
    "audit": ("audit", MAIN),
    "preflight": ("preflight", MAIN),
    "console": ("console", (272, 56, 1440, 700)),
}


def main(src: Path) -> None:
    OUT.mkdir(exist_ok=True)
    for name, (shot, box) in PICTURES.items():
        image = Image.open(src / f"{shot}.png").convert("RGB")
        if box:
            image = image.crop(tuple(v * SCALE for v in box))
        image.save(OUT / f"{name}.jpg", "JPEG", quality=88, optimize=True, progressive=True)
        print(f"{name}.jpg {image.width}x{image.height}")


if __name__ == "__main__":
    main(Path(sys.argv[1]))
