"""Build the Windows resources from the two Design SVGs. Needs PyMuPDF and Pillow."""
import io
from pathlib import Path

import fitz
from PIL import Image

ROOT = Path(__file__).resolve().parents[1]
APP = ROOT / "srez" / "assets"
SETUP = ROOT / "srez-setup" / "assets"
SIZES = [(n, n) for n in (16, 20, 24, 32, 40, 48, 64, 128, 256)]


def render(mode):
    with fitz.open(ROOT / "media" / f"logo-{mode}.svg") as doc:
        page = doc[0]
        scale = 512 / page.rect.width
        px = page.get_pixmap(matrix=fitz.Matrix(scale, scale), alpha=True)
        return Image.open(io.BytesIO(px.tobytes())).convert("RGBA")


if __name__ == "__main__":
    for mode in ("light", "dark"):
        mark = render(mode)
        suffix = "" if mode == "light" else "-dark"
        for root, name, size in [(APP, "settings-cover", 88), (SETUP, "cover", 68)]:
            art = mark.resize((size, size), Image.Resampling.LANCZOS)
            art.save(root / f"{name}{suffix}.png", optimize=True)
    mark = render("light")
    mark.save(APP / "srez.ico", sizes=SIZES)
    mark.save(SETUP / "setup.ico", sizes=SIZES)
