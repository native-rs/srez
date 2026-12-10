"""Render the Srez symbol and its Windows resources from the same geometry."""
from math import cos, sin, tau
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw, ImageFont

ROOT = Path(__file__).resolve().parents[1]
ASSETS = ROOT / "srez" / "assets"
SETUP = ROOT / "srez-setup" / "assets"
SIZES = [(n, n) for n in (16, 20, 24, 32, 40, 48, 64, 128, 256)]


def box(x, y, left, top, right, bottom, radius):
    qx = abs(x - (left + right) / 2) - (right - left) / 2 + radius
    qy = abs(y - (top + bottom) / 2) - (bottom - top) / 2 + radius
    return np.hypot(np.maximum(qx, 0), np.maximum(qy, 0)) + np.minimum(np.maximum(qx, qy), 0) - radius


def render(size):
    # Orthographic projection. The lower right square is displaced from the frame.
    y, x = np.indices((size, size), dtype=np.float32) / size
    u = 1.15 * (x - .5) + .21 * (y - .5) + .52
    v = -.12 * (x - .5) + 1.33 * (y - .5) + .50

    def frame(dx=0., dy=0.):
        a, b = u - dx, v - dy
        outer = box(a, b, .14, .15, .75, .77, .12)
        opening = box(a, b, .25, .26, .63, .66, .037)
        cut = box(a, b, .50, .51, .90, .92, .043)
        return np.maximum(np.maximum(outer, -opening), -cut)

    def tile(dx=0., dy=0.):
        return box(u - dx, v - dy, .57, .58, .85, .86, .061)

    pixels = np.zeros((size, size, 4), dtype=np.float32)

    def layer(alpha, red, green, blue):
        alpha = np.broadcast_to(np.clip(alpha, 0, 1), x.shape)
        to = alpha[:, :, None]
        rgb = np.broadcast_arrays(red, green, blue, x)[:3]
        pixels[:, :, :3] *= 1 - to
        pixels[:, :, :3] += np.stack(rgb, axis=-1) * to
        pixels[:, :, 3] = alpha + pixels[:, :, 3] * (1 - alpha)

    aa = size * .72
    for shape in (frame, tile):
        shadow = np.maximum(shape(.004, .078), 0)
        layer(.17 * np.exp(-((shadow / .062) ** 2)), 37, 45, 99)

    for shape, edge, top, bottom in (
        (frame, (117, 129, 199), (255, 255, 255), (194, 204, 247)),
        (tile, (44, 49, 156), (154, 171, 255), (77, 89, 222)),
    ):
        for k in range(10, -1, -1):
            t = k / 10
            alpha = .5 - shape(-.018 * t, .055 * t) * aa
            d = 13 * (1 - t)
            layer(alpha, *(c + d for c in edge))
        distance = shape()
        t = np.clip((v - .13) / .76, 0, 1)
        highlight = 21 * np.exp(-(np.maximum(-distance, 0) / .024) ** 2)
        layer(.5 - distance * aa, *(a + (b - a) * t + highlight for a, b in zip(top, bottom)))

    rgb = pixels[:, :, :3] / np.maximum(pixels[:, :, 3:], .0001)
    output = np.concatenate((rgb, pixels[:, :, 3:] * 255), axis=-1)
    return Image.fromarray(np.uint8(np.clip(output, 0, 255)), "RGBA")


def tray(status):
    image = Image.new("RGBA", (256, 256))
    draw = ImageDraw.Draw(image)
    draw.rounded_rectangle((13, 13, 243, 243), radius=54, fill="#293781")
    draw.line([(119, 68), (69, 68), (69, 182), (118, 182)], fill="#FFFFFF", width=20, joint="curve")
    draw.line([(118, 68), (176, 68), (176, 112)], fill="#FFFFFF", width=20, joint="curve")
    draw.rounded_rectangle((128, 127, 190, 189), radius=13, fill="#BAC8FF")
    if status:
        color = "#EF436D" if status == "record" else "#8ADCF6"
        draw.ellipse((154, 153, 249, 248), fill="#293781")
        draw.ellipse((173, 172, 233, 232), fill=color)
    return image


def showcase(mark):
    docs = ROOT / "docs"
    fonts = ROOT / "srez-ui" / "assets" / "fonts"
    base = Image.new("RGBA", (1120, 330), "#F3F6FE")
    draw = ImageDraw.Draw(base)
    draw.rounded_rectangle((1, 1, 1118, 328), 21, fill="#F3F6FE", outline="#D5DFF3", width=2)
    draw.rounded_rectangle((741, 31, 1086, 299), 28, fill="#EBF0FF")
    draw.line((714, 37, 714, 293), fill="#D9E1F7", width=2)
    wordmark = ImageFont.truetype(fonts / "Inter-700Bold.ttf", 22)
    headline = ImageFont.truetype(fonts / "Inter-700Bold.ttf", 80)
    description = ImageFont.truetype(fonts / "Inter-400Regular.ttf", 24)
    draw.text((53, 56), "native.", font=wordmark, fill="#3946A0")
    draw.text((50, 96), "Срез", font=headline, fill="#161D31")
    draw.text((55, 203), "Снимки и запись экрана для Windows.", font=description, fill="#4B5875")
    mark = mark.resize((244, 244), Image.Resampling.LANCZOS)
    frames = []
    for index in range(72):
        phase = tau * index / 72
        art = mark.rotate(2.5 * sin(phase), resample=Image.Resampling.BICUBIC)
        frame = base.copy()
        frame.alpha_composite(art, (790, round(45 + 5. * cos(phase))))
        frames.append(frame.convert("RGB"))
    frames[0].save(docs / "native-srez.png", optimize=True)
    frames[0].save(docs / "native-srez.webp", save_all=True, append_images=frames[1:],
                   duration=85, loop=0, quality=86, method=5, minimize_size=True)


if __name__ == "__main__":
    mark = render(640)
    icon = mark.resize((320, 320), Image.Resampling.LANCZOS)
    icon.save(ASSETS / "settings-cover.png", optimize=True)
    icon.save(SETUP / "cover.png", optimize=True)
    for status in ("", "update", "record"):
        suffix = f"-{status}" if status else ""
        tray(status).save(ASSETS / f"srez{suffix}.ico", sizes=SIZES)
    tray("").save(SETUP / "setup.ico", sizes=SIZES)
    showcase(mark)
