#!/usr/bin/env python3
"""アプリのアイコンを描く。縦糸と横糸を交互に重ねた織物のモチーフ。"""
import math, os, subprocess, tempfile
from PIL import Image, ImageDraw, ImageFilter

S = 1024
PAD = int(S * 0.098)
BODY = S - PAD * 2
R = int(BODY * 0.225)
OUT = os.path.join(os.path.dirname(__file__), "..", "crates", "app", "assets")

def rounded_mask(size, r):
    m = Image.new("L", (size, size), 0)
    d = ImageDraw.Draw(m)
    d.rectangle((r, 0, size - r, size), fill=255)
    d.rectangle((0, r, size, size - r), fill=255)
    for cx, cy in ((r, r), (size - r, r), (r, size - r), (size - r, size - r)):
        d.ellipse((cx - r, cy - r, cx + r, cy + r), fill=255)
    return m

img = Image.new("RGBA", (S, S), (0, 0, 0, 0))
body = Image.new("RGBA", (BODY, BODY))
px = body.load()
for y in range(BODY):
    for x in range(BODY):
        d = math.hypot(x - BODY * 0.7, y - BODY * 0.25) / BODY
        t = min(1.0, d * 1.2)
        px[x, y] = (int(28 - 18 * t), int(30 - 20 * t), int(24 - 14 * t), 255)
img.paste(body, (PAD, PAD), rounded_mask(BODY, R))

layer = Image.new("RGBA", (S, S), (0, 0, 0, 0))
d = ImageDraw.Draw(layer)
w = int(S * 0.066)
lime = (212, 255, 79, 255)
bone = (237, 233, 224, 255)
pos = [0.31, 0.5, 0.69]
gap = 0.058
lo, hi = 0.2, 0.8
def P(v): return int(S * v)
# 横糸
for ri, y in enumerate(pos):
    segs, x0 = [], lo
    for ci, x in enumerate(pos):
        if (ri + ci) % 2 == 1:
            segs.append((x0, x - gap)); x0 = x + gap
    segs.append((x0, hi))
    for a, b in segs:
        d.line((P(a), P(y), P(b), P(y)), fill=lime, width=w)
        for e in (a, b):
            d.ellipse((P(e) - w // 2, P(y) - w // 2, P(e) + w // 2, P(y) + w // 2), fill=lime)
# 縦糸
for ci, x in enumerate(pos):
    segs, y0 = [], lo
    for ri, y in enumerate(pos):
        if (ri + ci) % 2 == 0:
            segs.append((y0, y - gap)); y0 = y + gap
    segs.append((y0, hi))
    for a, b in segs:
        d.line((P(x), P(a), P(x), P(b)), fill=bone, width=w)
        for e in (a, b):
            d.ellipse((P(x) - w // 2, P(e) - w // 2, P(x) + w // 2, P(e) + w // 2), fill=bone)
glow = layer.filter(ImageFilter.GaussianBlur(S * 0.03))
img = Image.alpha_composite(img, Image.blend(Image.new("RGBA", (S, S), (0, 0, 0, 0)), glow, 0.45))
img = Image.alpha_composite(img, layer)
img.save(os.path.join(OUT, "AppIcon.png"))
with tempfile.TemporaryDirectory() as tmp:
    iconset = os.path.join(tmp, "AppIcon.iconset")
    os.makedirs(iconset)
    for s in (16, 32, 128, 256, 512):
        img.resize((s, s), Image.LANCZOS).save(os.path.join(iconset, f"icon_{s}x{s}.png"))
        img.resize((s * 2, s * 2), Image.LANCZOS).save(os.path.join(iconset, f"icon_{s}x{s}@2x.png"))
    subprocess.run(["iconutil", "-c", "icns", iconset, "-o", os.path.join(OUT, "AppIcon.icns")], check=True)
print("ok")
