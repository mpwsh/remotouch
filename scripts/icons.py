#!/usr/bin/env python3
"""Draw remotouch's icons: a touchpad with one touch on it.

Writes, under assets/icons/:
  icon.png       1024 px app icon (iOS, macOS, the desktop window)
  tray.png       64 px menu-bar / tray icon, light strokes on clear

Run from the repository root: python3 scripts/icons.py
Needs Pillow. The output is committed; run again only to change it.
"""

from pathlib import Path

from PIL import Image, ImageDraw, ImageFilter

OUT = Path("assets/icons")
GROUND = (13, 15, 19, 255)
SURFACE = (31, 35, 42, 255)
HAIRLINE = (58, 63, 72, 255)  # opaque: an app icon has no transparency
AMBER = (255, 181, 71, 255)


def app_icon(size: int = 1024) -> Image.Image:
    # Drawn at 2x, then reduced: smooth edges without a vector library.
    s = size * 2
    img = Image.new("RGBA", (s, s), GROUND)
    d = ImageDraw.Draw(img)
    # The pad: a rounded rectangle, slightly above centre.
    pad = (s * 0.20, s * 0.18, s * 0.80, s * 0.74)
    d.rounded_rectangle(pad, radius=s * 0.09, fill=SURFACE, outline=HAIRLINE, width=int(s * 0.008))
    # Its two buttons, under it.
    gap = s * 0.02
    mid = s * 0.5
    top, bottom = s * 0.765, s * 0.84
    d.rounded_rectangle((s * 0.20, top, mid - gap / 2, bottom), radius=s * 0.03, fill=SURFACE)
    d.rounded_rectangle((mid + gap / 2, top, s * 0.80, bottom), radius=s * 0.03, fill=SURFACE)
    # The touch: an amber point with a soft ring.
    cx, cy, r = s * 0.56, s * 0.43, s * 0.07
    glow = Image.new("RGBA", (s, s), (0, 0, 0, 0))
    g = ImageDraw.Draw(glow)
    g.ellipse((cx - r * 2.2, cy - r * 2.2, cx + r * 2.2, cy + r * 2.2), fill=(255, 181, 71, 70))
    glow = glow.filter(ImageFilter.GaussianBlur(s * 0.03))
    img.alpha_composite(glow)
    d = ImageDraw.Draw(img)
    d.ellipse((cx - r, cy - r, cx + r, cy + r), fill=AMBER)
    return img.resize((size, size), Image.LANCZOS)


def tray_icon(size: int = 64) -> Image.Image:
    s = size * 4
    img = Image.new("RGBA", (s, s), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)
    stroke = int(s * 0.07)
    d.rounded_rectangle((s * 0.12, s * 0.16, s * 0.88, s * 0.72), radius=s * 0.12,
                        outline=(236, 238, 242, 255), width=stroke)
    d.rounded_rectangle((s * 0.12, s * 0.78, s * 0.47, s * 0.88), radius=s * 0.04,
                        fill=(236, 238, 242, 255))
    d.rounded_rectangle((s * 0.53, s * 0.78, s * 0.88, s * 0.88), radius=s * 0.04,
                        fill=(236, 238, 242, 255))
    r = s * 0.09
    cx, cy = s * 0.58, s * 0.44
    d.ellipse((cx - r, cy - r, cx + r, cy + r), fill=AMBER)
    return img.resize((size, size), Image.LANCZOS)


def main() -> None:
    OUT.mkdir(parents=True, exist_ok=True)
    app_icon().save(OUT / "icon.png")
    tray_icon().save(OUT / "tray.png")
    print("wrote", OUT / "icon.png", OUT / "tray.png")


if __name__ == "__main__":
    main()
