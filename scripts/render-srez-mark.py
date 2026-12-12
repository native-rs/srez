"""Build the Windows resources from the two Design SVGs. Needs PyMuPDF and Pillow."""
import io
from pathlib import Path

import fitz
from PIL import Image, ImageDraw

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


def tray(source, status=None):
    tile = source.copy()
    if status:
        draw = ImageDraw.Draw(tile)
        draw.ellipse((338, 338, 502, 502), fill="#F3F3F3")
        draw.ellipse((352, 352, 488, 488), fill="#B42318" if status == "record" else "#1A1A1A")
        if status == "update":
            draw.line(((420, 456), (420, 384)), fill="#FFFFFF", width=14)
            draw.line(((393, 411), (420, 384), (447, 411)), fill="#FFFFFF", width=14, joint="curve")
    return tile


if __name__ == "__main__":
    for mode in ("light", "dark"):
        mark = render(mode)
        suffix = "" if mode == "light" else "-dark"
        for root, name, size in [(APP, "settings-cover", 88), (SETUP, "cover", 68)]:
            art = mark.resize((size, size), Image.Resampling.LANCZOS)
            art.save(root / f"{name}{suffix}.png", optimize=True)
    mark = render("light")
    for status in (None, "update", "record"):
        suffix = f"-{status}" if status else ""
        tray(mark, status).save(APP / f"srez{suffix}.ico", sizes=SIZES)
    tray(mark).save(SETUP / "setup.ico", sizes=SIZES)
