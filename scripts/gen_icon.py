#!/usr/bin/env python3
"""CC Harness Studio アプリアイコン生成器（2x スーパーサンプリング高精度レンダリング）。

モチーフ:
- macOS 標準スーパー楕円（スクワークル）のダークスタジオ筐体（微細ドットグリッド＋ガラスリム光）
- 自律制御ループを象徴する滑らかなレムニスケート（∞）リボン軌道（Indigo→Sky と Emerald→Teal の立体交差）
- 両端の精密ノードピン（角丸グラスチップ）＋中央の4芒アストロイド・スパーク
"""
import math
import os
import subprocess
import tempfile
from PIL import Image, ImageDraw, ImageFilter

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), ".."))
ASSETS_OUT = os.path.join(ROOT, "crates", "hc-studio", "assets")
UI_PUBLIC = os.path.join(ROOT, "ui", "public")

OUT_SIZE = 1024
SCALE = 2
S = OUT_SIZE * SCALE


def lerp(a, b, t):
    return a + (b - a) * t


def lerp_rgb(c1, c2, t):
    t = max(0.0, min(1.0, t))
    return (
        int(lerp(c1[0], c2[0], t)),
        int(lerp(c1[1], c2[1], t)),
        int(lerp(c1[2], c2[2], t)),
    )


def squircle_mask(size: int, pad: int, power: float = 4.6) -> Image.Image:
    mask = Image.new("L", (size, size), 0)
    px = mask.load()
    half = (size - pad * 2) / 2.0
    cx = cy = size / 2.0
    for y in range(size):
        dy = abs((y + 0.5 - cy) / half)
        for x in range(size):
            dx = abs((x + 0.5 - cx) / half)
            if dx > 1.05 or dy > 1.05:
                continue
            val = (dx**power + dy**power) ** (1.0 / power)
            if val <= 0.996:
                px[x, y] = 255
            elif val < 1.004:
                px[x, y] = max(0, min(255, int(255 * (1.004 - val) / 0.008)))
    return mask


def build_background(size: int, pad: int) -> Image.Image:
    small = 256
    bg = Image.new("RGBA", (small, small), (0, 0, 0, 255))
    px = bg.load()
    for y in range(small):
        ny = y / (small - 1)
        for x in range(small):
            nx = x / (small - 1)
            base = lerp_rgb((18, 25, 42), (7, 10, 17), ny * 0.85 + nx * 0.15)
            d1 = math.hypot((nx - 0.25) * 1.15, (ny - 0.22) * 1.15)
            g1 = max(0.0, 1.0 - d1 * 1.45) ** 2.3
            d2 = math.hypot((nx - 0.78) * 1.15, (ny - 0.78) * 1.15)
            g2 = max(0.0, 1.0 - d2 * 1.45) ** 2.4
            r = min(255, int(base[0] + 62 * g1 + 12 * g2))
            g = min(255, int(base[1] + 58 * g1 + 88 * g2))
            b = min(255, int(base[2] + 142 * g1 + 76 * g2))
            px[x, y] = (r, g, b, 255)
    bg = bg.resize((size, size), Image.BICUBIC)

    # 微細ドットグリッド（ノードキャンバスの質感）
    grid = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    gd = ImageDraw.Draw(grid)
    step = int(size * 0.046)
    dot_r = max(2, int(size * 0.0020))
    center = size / 2.0
    max_r = (size - pad * 2) * 0.46
    for gy in range(pad + step, size - pad, step):
        for gx in range(pad + step, size - pad, step):
            dist = math.hypot(gx - center, gy - center) / max_r
            if dist < 1.0:
                a = int(34 * (1.0 - dist * 0.8))
                gd.ellipse((gx - dot_r, gy - dot_r, gx + dot_r, gy + dot_r), fill=(148, 163, 184, a))
    return Image.alpha_composite(bg, grid)


def sample_cubic_bezier(p0, p1, p2, p3, steps=200):
    pts = []
    for i in range(steps + 1):
        t = i / steps
        mt = 1.0 - t
        x = (mt**3) * p0[0] + 3 * (mt**2) * t * p1[0] + 3 * mt * (t**2) * p2[0] + (t**3) * p3[0]
        y = (mt**3) * p0[1] + 3 * (mt**2) * t * p1[1] + 3 * mt * (t**2) * p2[1] + (t**3) * p3[1]
        pts.append((x, y))
    return pts


def draw_ribbon(layer: Image.Image, pts, width: float, c_start, c_end, alpha=255):
    """艶のある二重ハイライト付きグラデーションリボンを描く。"""
    d = ImageDraw.Draw(layer)
    r = width / 2.0
    n = len(pts) - 1
    for i in range(n):
        t = i / max(1, n)
        col = (*lerp_rgb(c_start, c_end, t), alpha)
        x0, y0 = pts[i]
        d.ellipse((x0 - r, y0 - r, x0 + r, y0 + r), fill=col)
    x_end, y_end = pts[-1]
    d.ellipse((x_end - r, y_end - r, x_end + r, y_end + r), fill=(*c_end, alpha))

    # 中心を走る繊細なハイライト芯線（別レイヤーへ描いてアルファ合成し、艶のあるガラス光沢にする）
    if alpha >= 200:
        hi_layer = Image.new("RGBA", layer.size, (0, 0, 0, 0))
        hd = ImageDraw.Draw(hi_layer)
        hr = width * 0.16
        for i in range(0, n, 2):
            x0, y0 = pts[i]
            hd.ellipse(
                (x0 - hr, y0 - hr - width * 0.14, x0 + hr, y0 + hr - width * 0.14),
                fill=(255, 255, 255, 72),
            )
        hi_layer = hi_layer.filter(ImageFilter.GaussianBlur(width * 0.08))
        layer.alpha_composite(hi_layer)


def draw_precision_chip_node(canvas: Image.Image, cx: float, cy: float, half_s: float, accent, inner_glow):
    """角丸スクワークル型の精密ノードピン（スタジオノードの抽象表現）。"""
    glow = Image.new("RGBA", canvas.size, (0, 0, 0, 0))
    gd = ImageDraw.Draw(glow)
    gr = half_s * 1.9
    gd.ellipse((cx - gr, cy - gr, cx + gr, cy + gr), fill=(*accent, 95))
    glow = glow.filter(ImageFilter.GaussianBlur(half_s * 0.65))
    canvas.alpha_composite(glow)

    d = ImageDraw.Draw(canvas)
    # 背面ドロップシャドウ
    pad_sh = half_s * 1.18
    d.rounded_rectangle(
        (cx - pad_sh, cy - pad_sh + half_s * 0.08, cx + pad_sh, cy + pad_sh + half_s * 0.08),
        radius=half_s * 0.56,
        fill=(6, 9, 16, 235),
    )
    # 外側メタリックアクセント枠
    d.rounded_rectangle(
        (cx - half_s, cy - half_s, cx + half_s, cy + half_s),
        radius=half_s * 0.46,
        fill=(*accent, 255),
    )
    # 内側ダークガラス面
    in_s = half_s * 0.74
    d.rounded_rectangle(
        (cx - in_s, cy - in_s, cx + in_s, cy + in_s),
        radius=in_s * 0.42,
        fill=(13, 18, 31, 255),
    )
    # 中央の発光インジケータ（角丸ダイヤ型）
    cs = half_s * 0.34
    d.rounded_rectangle(
        (cx - cs, cy - cs, cx + cs, cy + cs),
        radius=cs * 0.45,
        fill=(*inner_glow, 255),
    )


def draw_astroid_spark(canvas: Image.Image, cx: float, cy: float, r: float):
    """滑らかな凹曲線を持つ4芒星（アストロイド曲線）の自律コアスパーク。"""
    glow = Image.new("RGBA", canvas.size, (0, 0, 0, 0))
    gd = ImageDraw.Draw(glow)
    gd.ellipse((cx - r * 1.7, cy - r * 1.7, cx + r * 1.7, cy + r * 1.7), fill=(251, 191, 36, 110))
    glow = glow.filter(ImageFilter.GaussianBlur(r * 0.55))
    canvas.alpha_composite(glow)

    pts = []
    steps = 120
    for i in range(steps):
        th = 2.0 * math.pi * i / steps
        ct = math.cos(th)
        st = math.sin(th)
        # スーパー楕円 p=0.62 による美しい4芒星カーブ
        x = cx + r * math.copysign(abs(ct) ** 2.6, ct)
        y = cy + r * math.copysign(abs(st) ** 2.6, st)
        pts.append((x, y))

    d = ImageDraw.Draw(canvas)
    d.polygon(pts, fill=(254, 240, 178, 250))

    # 内側ホワイトコア
    inner_pts = []
    ir = r * 0.55
    for i in range(steps):
        th = 2.0 * math.pi * i / steps
        ct, st = math.cos(th), math.sin(th)
        inner_pts.append((
            cx + ir * math.copysign(abs(ct) ** 2.5, ct),
            cy + ir * math.copysign(abs(st) ** 2.5, st),
        ))
    d.polygon(inner_pts, fill=(255, 255, 255, 255))


def generate_icon() -> Image.Image:
    pad = int(S * 0.096)
    mask = squircle_mask(S, pad, power=4.6)

    bg = build_background(S, pad)
    img = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    img.paste(bg, (0, 0), mask)

    # スクワークル内側リムハイライト
    inner_mask = squircle_mask(S, pad + int(S * 0.004), power=4.6)
    rim_grad = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    rg_px = rim_grad.load()
    for y in range(S):
        t = y / (S - 1)
        a = int(lerp(72, 16, t))
        for x in range(S):
            if mask.getpixel((x, y)) > 128 and inner_mask.getpixel((x, y)) < 128:
                rg_px[x, y] = (210, 228, 255, a)
    img = Image.alpha_composite(img, rim_grad)

    # 繊細な同心オービットガイド
    orbit = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    od = ImageDraw.Draw(orbit)
    cx, cy = S * 0.5, S * 0.5
    orad = S * 0.305
    od.ellipse(
        (cx - orad, cy - orad, cx + orad, cy + orad),
        outline=(148, 163, 184, 30),
        width=max(2, int(S * 0.0028)),
    )
    img = Image.alpha_composite(img, orbit)

    # レムニスケート制御ループ軌道（縦横比を洗練させて余白に品格を出す）
    lx, ly = S * 0.255, S * 0.50
    rx, ry = S * 0.745, S * 0.50
    stroke_w = S * 0.048

    path_forward = sample_cubic_bezier(
        (lx, ly),
        (S * 0.255, S * 0.275),
        (S * 0.435, S * 0.275),
        (cx, cy),
    ) + sample_cubic_bezier(
        (cx, cy),
        (S * 0.565, S * 0.725),
        (S * 0.745, S * 0.725),
        (rx, ry),
    )

    path_feedback = sample_cubic_bezier(
        (rx, ry),
        (S * 0.745, S * 0.275),
        (S * 0.565, S * 0.275),
        (cx, cy),
    ) + sample_cubic_bezier(
        (cx, cy),
        (S * 0.435, S * 0.725),
        (S * 0.255, S * 0.725),
        (lx, ly),
    )

    # 下層: Feedback ループ（Emerald -> Cyan-Teal）
    layer_fb = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    draw_ribbon(layer_fb, path_feedback, stroke_w, (16, 185, 129), (52, 211, 153))
    glow_fb = layer_fb.filter(ImageFilter.GaussianBlur(S * 0.024))
    img = Image.alpha_composite(img, Image.blend(Image.new("RGBA", (S, S), (0, 0, 0, 0)), glow_fb, 0.5))
    img = Image.alpha_composite(img, layer_fb)

    # 中央交差の立体シャドウ
    mid = len(path_forward) // 2
    cross_shadow = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    draw_ribbon(
        cross_shadow,
        path_forward[mid - 38 : mid + 38],
        stroke_w * 1.48,
        (8, 12, 21),
        (8, 12, 21),
        alpha=215,
    )
    img = Image.alpha_composite(img, cross_shadow)

    # 上層: Forward ループ（Indigo -> Sky）
    layer_fw = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    draw_ribbon(layer_fw, path_forward, stroke_w, (99, 102, 241), (56, 189, 248))
    glow_fw = layer_fw.filter(ImageFilter.GaussianBlur(S * 0.024))
    img = Image.alpha_composite(img, Image.blend(Image.new("RGBA", (S, S), (0, 0, 0, 0)), glow_fw, 0.5))
    img = Image.alpha_composite(img, layer_fw)

    # 左右の精密ノードピン（角丸グラスチップ）
    chip_half = S * 0.062
    draw_precision_chip_node(img, lx, ly, chip_half, (110, 118, 250), (125, 211, 252))
    draw_precision_chip_node(img, rx, ry, chip_half, (45, 212, 156), (251, 191, 36))

    # 中央 4 芒アストロイド・スパーク
    draw_astroid_spark(img, cx, cy, S * 0.072)

    final = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    final.paste(img, (0, 0), mask)
    return final.resize((OUT_SIZE, OUT_SIZE), Image.LANCZOS)


def write_icns(icon: Image.Image, icns_path: str):
    """macOS iconutil で .icns を生成し、失敗時は Pillow ICNS ライタへフォールバックする。"""
    with tempfile.TemporaryDirectory(dir="/tmp") as tmp:
        iconset = os.path.join(tmp, "AppIcon.iconset")
        os.makedirs(iconset)
        for s in (16, 32, 128, 256, 512):
            icon.resize((s, s), Image.LANCZOS).save(os.path.join(iconset, f"icon_{s}x{s}.png"))
            icon.resize((s * 2, s * 2), Image.LANCZOS).save(
                os.path.join(iconset, f"icon_{s}x{s}@2x.png")
            )
        res = subprocess.run(["iconutil", "-c", "icns", iconset, "-o", icns_path], capture_output=True)
        if res.returncode == 0:
            return
    # フォールバック: Pillow ネイティブ ICNS 出力（全 Retina サイズ含む）
    icon.save(
        icns_path,
        format="ICNS",
        sizes=[(16, 16), (32, 32), (64, 64), (128, 128), (256, 256), (512, 512), (1024, 1024)],
    )


def main():
    os.makedirs(ASSETS_OUT, exist_ok=True)
    os.makedirs(UI_PUBLIC, exist_ok=True)

    icon = generate_icon()
    png_path = os.path.join(ASSETS_OUT, "AppIcon.png")
    icns_path = os.path.join(ASSETS_OUT, "AppIcon.icns")
    icon.save(png_path)
    write_icns(icon, icns_path)

    icon.resize((256, 256), Image.LANCZOS).save(os.path.join(UI_PUBLIC, "app-icon.png"))
    icon.resize((64, 64), Image.LANCZOS).save(os.path.join(UI_PUBLIC, "favicon.png"))

    print("Generated:", png_path, icns_path, os.path.getsize(icns_path), "bytes")


if __name__ == "__main__":
    main()
