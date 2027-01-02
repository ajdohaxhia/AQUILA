# Copyright (C) 2026 Michael Lane
# Copyright (C) 2027 AQUILA contributors
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA

"""Draw the AQUILA icon from the bare eagle mark, crates/os-app/assets/logo/aquila-mark.png: a platinum record with the
mark on its black label.

    python tools/logo/aquila.py [output folder]     (needs Pillow and numpy; run from the repository root)

Writes the 1124 px bitmaps the other tools start from (aquila.png, ml-emblem.png, icon-lemon.png, icon-mle.png and the
one inside macOS.icon; icon-lemon-nightly.png for nightly builds, whose label is graphite), the record on a black tile
on Apple's icon grid (macos-icon.png, macos-icon-nightly.png), the startup splash's artwork and the README's logo. The
ones that end in -small have a thinner rim and a larger mark: they are for 48 px and less. Then run `tools/logo/gen.py`
(.ico, .png) and `tools/logo/macos-icon.sh` (.icns).
"""
import os
import sys

import numpy as np
from PIL import Image, ImageFilter

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
LOGO = os.path.join(ROOT, "crates", "os-app", "assets", "logo")
SIZE = 1124
OVER = 2  # drawn at twice the size, then reduced
N = SIZE * OVER

# The letter A inside the mark, for a mark 0.70 wide with its middle at 0.497: its tip, and how far its sides run out
# per unit down.
APEX, SLOPE = (0.5009, 0.1935), 0.4858
METAL = np.array((255.0, 254.0, 252.0))
RIM = 0.492

Y, X = (np.mgrid[0:N, 0:N] + 0.5) / N
R, TURN = np.hypot(X - 0.5, Y - 0.5), np.arctan2(Y - 0.5, X - 0.5)


def blur(mask, radius):
    im = Image.fromarray((np.clip(mask, 0, 1) * 255).astype(np.uint8), "L").filter(ImageFilter.GaussianBlur(radius * OVER))
    return np.asarray(im, float) / 255


def shift(mask, down):
    return np.roll(mask, round(down * OVER), 0)


def over(base, colour, alpha):
    a = alpha[..., None]
    return base * (1 - a) + np.asarray(colour, float) * a


def circle(r):
    return np.clip((r - R) * SIZE + 0.5, 0, 1)


def line(r, width):
    return np.exp(-(((R - r) / width) ** 2))


def lobe(at, width):
    """A reflection in turned metal: bright towards `at` degrees, gone `width` degrees beside it."""
    return np.exp(-((np.angle(np.exp(1j * (TURN - np.radians(at)))) / np.radians(width)) ** 2))


def turned(low):
    """Metal off the lathe: two wide reflections that face each other, and narrow ones between them."""
    v = low + 0.44 * (lobe(-52, 34) + lobe(128, 34)) + 0.20 * (lobe(18, 13) + lobe(198, 13)) + 0.12 * (lobe(-112, 10) + lobe(68, 10))
    return np.minimum(v, 0.985)


def record(nightly=False, small=False):
    label, wide = (0.436, 0.685) if small else (0.392, 0.60)
    v = turned(0.52)
    if not small:
        v = v * (1 + 0.055 * np.sin(2 * np.pi * R / 0.0052))  # the grooves, and the gaps between the songs
        for at in (0.425, 0.455):
            v = v * (1 - 0.20 * line(at, 0.0016))
    face = v[..., None] * METAL

    # The edge, cut at an angle: light from the top left.
    cut = np.clip((R - (RIM - 0.012)) / 0.004, 0, 1)[..., None]
    face = face * (1 - cut) + (0.42 + 0.56 * (0.5 - 0.5 * np.cos(TURN - np.radians(45))))[..., None] * METAL * cut
    face = over(face, (20, 20, 22), 0.55 * line(RIM - 0.0125, 0.0016))

    # The label.
    k = np.clip(R / label, 0, 1)[..., None]
    if nightly:
        paper = (turned(0.26) * 0.52)[..., None] * METAL
    else:
        paper = over(np.array((46, 48, 52)) * (1 - k) + np.array((13, 14, 16)) * k, (255, 255, 255), 0.07 * lobe(-52, 40) + 0.05 * lobe(128, 40))
    on = circle(label)[..., None]
    face = face * (1 - on) + paper * on
    face = over(face, (250, 249, 246), line(label + 0.0035, 0.0028) * 0.85)

    mark = Image.open(os.path.join(LOGO, "aquila-mark.png")).convert("L")
    w, middle = round(N * wide), 0.487
    mark = mark.resize((w, round(w * mark.height / mark.width)), Image.LANCZOS)
    cell = np.zeros((N, N))
    x0, y0 = (N - mark.width) // 2, round(N * middle - mark.height / 2)
    cell[y0:y0 + mark.height, x0:x0 + mark.width] = np.asarray(mark, float) / 255
    k = wide / 0.70
    tip, down = 0.5 + (APEX[0] - 0.5) * k, Y - (middle + (APEX[1] - 0.497) * k)
    letter = np.clip(np.minimum(X - tip + down * SLOPE, tip + down * SLOPE - X) * SIZE + 0.5, 0, 1) * (down > 0)

    face = over(face, (0, 0, 0), shift(blur(cell, 12), 10) * 0.55)
    k = 1 - np.clip((Y - 0.2) / 0.6, 0, 1)[..., None]
    lit = np.array((255, 254, 251)) * k + np.array((196, 197, 199)) * (1 - k)
    # The letter stands in front of the wings: they are a shade darker and take its shadow.
    lit = over(lit, (120, 122, 126), (1 - letter) * (0.18 if small else 0.34))
    lit = over(lit, (10, 10, 12), blur(letter, 8) * (1 - letter) * 0.62)
    face = face * (1 - cell[..., None]) + lit * cell[..., None]
    return picture(face, circle(RIM))


def picture(face, alpha):
    rgba = np.dstack([np.clip(face, 0, 255), alpha * 255]).astype(np.uint8)
    return Image.fromarray(rgba, "RGBA").resize((SIZE, SIZE), Image.LANCZOS)


def tile(disc, wide):
    """The record on a black square with continuous corners (a superellipse), as the Mac wants its icons."""
    v = np.abs((np.arange(N) + 0.5 - N / 2) / (N / 2))
    x, y = np.meshgrid(v, v)
    alpha = np.clip((1 - (x ** 5 + y ** 5) ** 0.2) * N / 2 + 0.5, 0, 1)
    face = np.array((44, 46, 50)) * (1 - Y[..., None]) + np.array((12, 13, 15)) * Y[..., None]
    face = over(face, (255, 255, 255), blur(np.clip(alpha - shift(alpha, 5), 0, 1), 1.2) * 0.30)
    out = picture(face, alpha)
    side = round(SIZE * wide)
    at, disc = (SIZE - side) // 2, disc.resize((side, side), Image.LANCZOS)
    shadow = Image.new("RGBA", out.size, (0, 0, 0, 0))
    shadow.paste((0, 0, 0, 150), (at, at + 14), disc.getchannel("A"))
    out.paste((0, 0, 0), (0, 0), Image.fromarray((np.asarray(shadow.filter(ImageFilter.GaussianBlur(16)).getchannel("A"), float) * np.asarray(out.getchannel("A"), float) / 255).astype(np.uint8)))
    out.putalpha(Image.fromarray((alpha * 255).astype(np.uint8)).resize(out.size, Image.LANCZOS))
    out.alpha_composite(disc, (at, at))
    return out


def on_grid(art):
    """The icon as macOS lays them out: an 824 px tile with its shadow on a 1024 px canvas."""
    art = art.resize((824, 824), Image.LANCZOS)
    shadow = Image.new("RGBA", (1024, 1024), (0, 0, 0, 0))
    shadow.paste((0, 0, 0, 77), (100, 112), art.getchannel("A"))
    shadow = shadow.filter(ImageFilter.GaussianBlur(14))
    shadow.alpha_composite(art, (100, 100))
    return shadow


def main():
    out = sys.argv[1] if len(sys.argv) > 1 else None
    art = record()
    if out:
        art.save(os.path.join(out, "aquila.png"))
        return
    small, nightly, nightly_small = record(small=True), record(nightly=True), record(nightly=True, small=True)
    for name in ("aquila.png", "ml-emblem.png", "icon-lemon.png", "icon-mle.png", os.path.join("macOS.icon", "Assets", "icon-mle.png")):
        art.save(os.path.join(LOGO, name))
    small.save(os.path.join(LOGO, "ml-emblem-small.png"))
    nightly.save(os.path.join(LOGO, "icon-lemon-nightly.png"))
    nightly_small.save(os.path.join(LOGO, "icon-lemon-nightly-small.png"))
    for name, disc, wide in (("macos-icon", art, 0.845), ("macos-icon-small", small, 0.94), ("macos-icon-nightly", nightly, 0.845), ("macos-icon-nightly-small", nightly_small, 0.94)):
        on_grid(tile(disc, wide)).save(os.path.join(LOGO, name + ".png"))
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
