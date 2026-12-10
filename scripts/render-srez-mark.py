"""Prepare Windows icon sizes from the approved native. Overview artwork."""
from pathlib import Path
from PIL import Image, ImageDraw

ROOT = Path(__file__).resolve().parents[1]
APP = ROOT / "srez" / "assets"
SETUP = ROOT / "srez-setup" / "assets"
SIZES = [(n, n) for n in (16, 20, 24, 32, 40, 48, 64, 128, 256)]


def tray(source, status=None):
    tile = source.crop((24, 24, 488, 488)).resize((456, 456), Image.Resampling.LANCZOS)
    mask = Image.new("L", tile.size)
    ImageDraw.Draw(mask).rounded_rectangle((0, 0, 455, 455), radius=88, fill=255)
    output = Image.new("RGBA", (512, 512))
    output.paste(tile, (28, 28), mask)
    draw = ImageDraw.Draw(output)
    if status:
        draw.ellipse((338, 338, 490, 490), fill="#FBFAF7")
        draw.ellipse((356, 356, 472, 472), fill="#A82D2A" if status == "record" else "#302A25")
        if status == "update":
            draw.line(((414, 442), (414, 385)), fill="#FFFFFF", width=11)
            draw.line(((393, 406), (414, 385), (435, 406)), fill="#FFFFFF", width=11, joint="curve")
    return output


if __name__ == "__main__":
    with Image.open(ROOT / "media" / "logo.png") as original:
        mark = original.convert("RGB")
    small = mark.resize((320, 320), Image.Resampling.LANCZOS)
    small.save(APP / "settings-cover.png", optimize=True)
    small.save(SETUP / "cover.png", optimize=True)
    for status in (None, "update", "record"):
        suffix = f"-{status}" if status else ""
        tray(mark, status).save(APP / f"srez{suffix}.ico", sizes=SIZES)
    tray(mark).save(SETUP / "setup.ico", sizes=SIZES)
