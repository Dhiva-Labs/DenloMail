#!/usr/bin/env python3
"""Makes the icons of the store packages from design/logo/shelter-1024.png."""
import pathlib
from PIL import Image

ROOT = pathlib.Path(__file__).resolve().parent.parent
BERRY = (0x2A, 0x20, 0x40)
logo = Image.open(ROOT / "design/logo/shelter-1024.png").convert("RGBA")


def icon(size, canvas=None):
    """The logo at a size, in the middle of an empty canvas if there is one."""
    small = logo.resize((size, size), Image.LANCZOS)
    if canvas is None:
        return small
    whole = Image.new("RGBA", canvas)
    whole.alpha_composite(small, ((canvas[0] - size) // 2, (canvas[1] - size) // 2))
    return whole


assets = ROOT / "packaging/windows/msix/Assets"
assets.mkdir(parents=True, exist_ok=True)
for scale in (100, 125, 150, 200, 400):
    px = lambda n: round(n * scale / 100)
    icon(px(50)).save(assets / f"StoreLogo.scale-{scale}.png", optimize=True)
    icon(px(44)).save(assets / f"Square44x44Logo.scale-{scale}.png", optimize=True)
    icon(px(88), (px(150), px(150))).save(assets / f"Square150x150Logo.scale-{scale}.png", optimize=True)
    icon(px(88), (px(310), px(150))).save(assets / f"Wide310x150Logo.scale-{scale}.png", optimize=True)
for size in (16, 20, 24, 30, 32, 36, 40, 48, 60, 64, 72, 80, 96, 256):
    for kind in ("", "_altform-unplated", "_altform-lightunplated"):
        icon(size).save(assets / f"Square44x44Logo.targetsize-{size}{kind}.png", optimize=True)

# Google Play rounds the corners itself and wants them filled.
play = Image.new("RGBA", logo.size, BERRY)
play.alpha_composite(logo)
store = ROOT / "store"
store.mkdir(exist_ok=True)
play.resize((512, 512), Image.LANCZOS).convert("RGB").save(store / "icon-512.png", optimize=True)
icon(300).save(store / "icon-300.png", optimize=True)
print(len(list(assets.iterdir())), "icons for Windows")
