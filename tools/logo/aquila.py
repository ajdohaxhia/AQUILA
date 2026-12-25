# Copyright (C) 2026 Michael Lane
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

"""Draw the AQUILA app icon from the bare eagle mark, crates/os-app/assets/logo/aquila-mark.png.

    python tools/logo/aquila.py [output folder]     (needs Pillow and numpy; run from the repository root)

Writes the 1124 px bitmaps the other tools start from (aquila.png, ml-emblem.png, icon-lemon.png, icon-mle.png and the
one inside macOS.icon; icon-lemon-nightly.png for nightly builds), the same on Apple's icon grid (macos-icon.png,
macos-icon-nightly.png), the startup splash's artwork and the README's logo. Then run `tools/logo/gen.py` (.ico, .png)
and `tools/logo/macos-icon.sh` (.icns).
"""
import os
import sys

import numpy as np
from PIL import Image, ImageFilter

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
LOGO = os.path.join(ROOT, "crates", "os-app", "assets", "logo")
SIZE = 1124
OVER = 2  # drawn at twice the size, then reduced

# The tile, top to bottom, and the light behind the mark. Nightly builds are indigo.
STABLE = ((0x3F, 0xA2, 0xFF), (0x0A, 0x3F, 0xC4), (0x8F, 0xD0, 0xFF))
NIGHTLY = ((0x6B, 0x62, 0xF5), (0x22, 0x12, 0x7A), (0xB0, 0xA6, 0xFF))
# The letter A inside the mark, as fractions of the icon: its tip, and how far its sides run out per unit down.
APEX, SLOPE = (0.5009, 0.1935), 0.4858


def tile_mask(n, inset):
    """A continuous-corner rounded square (a superellipse), antialiased by the reduction."""
    a = n / 2 - inset
    v = (np.arange(n) + 0.5 - n / 2) / a
    x, y = np.meshgrid(np.abs(v), np.abs(v))
    d = (x ** 5 + y ** 5) ** (1 / 5)
    return np.clip((1 - d) * a + 0.5, 0, 1)


def ramp(n, top, bottom):
    k = np.linspace(0, 1, n)[:, None, None]
    return np.array(top, float) * (1 - k) + np.array(bottom, float) * k


def blur(mask, radius):
    im = Image.fromarray((mask * 255).astype(np.uint8), "L").filter(ImageFilter.GaussianBlur(radius))
    return np.asarray(im, float) / 255


def shift(mask, dy):
    out = np.zeros_like(mask)
    if dy >= 0:
        out[dy:] = mask[: mask.shape[0] - dy]
    else:
        out[:dy] = mask[-dy:]
    return out


def over(base, colour, alpha):
    a = alpha[..., None]
    return base * (1 - a) + np.asarray(colour, float) * a


def icon(colours):
    top, bottom, light = colours
    n = SIZE * OVER
    tile = tile_mask(n, 0)
    face = np.broadcast_to(ramp(n, top, bottom), (n, n, 3)).copy()
    yy, xx = np.mgrid[0:n, 0:n] / n
    glow = np.exp(-(((xx - 0.5) / 0.36) ** 2 + ((yy - 0.36) / 0.34) ** 2))
    face = over(face, light, glow * 0.42)

    # A rim of light at the top edge, a shade at the bottom one.
    edge = np.clip(tile - shift(tile, 7 * OVER), 0, 1)
    face = over(face, (255, 255, 255), blur(edge, 1.5 * OVER) * 0.5)
    edge = np.clip(tile - shift(tile, -7 * OVER), 0, 1)
    face = over(face, (0, 16, 80), blur(edge, 2 * OVER) * 0.35)

    mark = Image.open(os.path.join(LOGO, "aquila-mark.png")).convert("L")
    w = round(n * 0.70)
    mark = mark.resize((w, round(w * mark.height / mark.width)), Image.LANCZOS)
    cell = np.zeros((n, n))
    x0, y0 = (n - mark.width) // 2, round(n * 0.497 - mark.height / 2)
    cell[y0:y0 + mark.height, x0:x0 + mark.width] = np.asarray(mark, float) / 255

    face = over(face, (0, 22, 96), shift(blur(cell, 16 * OVER), 12 * OVER) * 0.42)
    face = over(face, (0, 22, 96), shift(blur(cell, 3 * OVER), 3 * OVER) * 0.30)
    lit = np.broadcast_to(ramp(n, (255, 255, 255), (206, 226, 252)), (n, n, 3))
    # The letter stands in front of the wings: they are a shade darker and take its shadow.
    left, right = APEX[0] - (yy - APEX[1]) * SLOPE, APEX[0] + (yy - APEX[1]) * SLOPE
    letter = np.clip(np.minimum(xx - left, right - xx) * n / OVER + 0.5, 0, 1) * (yy > APEX[1])
    behind = 1 - letter
    lit = over(lit, (120, 170, 240), behind * 0.20)
    lit = over(lit, (10, 50, 150), blur(letter, 9 * OVER) * behind * 0.62)
    face = face * (1 - cell[..., None]) + lit * cell[..., None]

    rgba = np.dstack([np.clip(face, 0, 255), tile * 255]).astype(np.uint8)
    return Image.fromarray(rgba, "RGBA").resize((SIZE, SIZE), Image.LANCZOS)


def on_grid(art):
    """The icon as macOS lays them out: an 824 px tile with its shadow on a 1024 px canvas."""
    tile = art.resize((824, 824), Image.LANCZOS)
    shadow = Image.new("RGBA", (1024, 1024), (0, 0, 0, 0))
    shadow.paste((0, 0, 0, 77), (100, 112), tile.getchannel("A"))
    shadow = shadow.filter(ImageFilter.GaussianBlur(14))
    shadow.alpha_composite(tile, (100, 100))
    return shadow


def main():
    out = sys.argv[1] if len(sys.argv) > 1 else None
    art, nightly = icon(STABLE), icon(NIGHTLY)
    if out:
        art.save(os.path.join(out, "aquila.png"))
        nightly.save(os.path.join(out, "nightly.png"))
        return
    nightly.save(os.path.join(LOGO, "icon-lemon-nightly.png"))
    on_grid(art).save(os.path.join(LOGO, "macos-icon.png"))
    on_grid(nightly).save(os.path.join(LOGO, "macos-icon-nightly.png"))
    for name in ("aquila.png", "ml-emblem.png", "icon-lemon.png", "icon-mle.png", os.path.join("macOS.icon", "Assets", "icon-mle.png")):
        art.save(os.path.join(LOGO, name))
    splash_path = os.path.join(ROOT, "crates", "os-app", "assets", "ml-splash.png")
    old = Image.open(splash_path).convert("RGBA")
    box = old.getchannel("A").getbbox()
    side = box[2] - box[0]
    splash = Image.new("RGBA", old.size, (0, 0, 0, 0))
    splash.paste(art.resize((side, side), Image.LANCZOS), (box[0], box[1]))
    splash.save(splash_path)
    art.resize((256, 256), Image.LANCZOS).save(os.path.join(ROOT, "docs", "assets", "aquila", "logo.png"))


if __name__ == "__main__":
    main()
