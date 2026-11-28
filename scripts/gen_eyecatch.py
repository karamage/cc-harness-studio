#!/usr/bin/env python3
"""Generate Product Hunt-style eyecatch (2540x1520) and OGP (1200x630) images
for CC Harness Studio using real UI screenshots and headless Google Chrome.

Usage:
    python3 scripts/gen_eyecatch.py
"""

import base64
import io
import os
import subprocess
import tempfile
from pathlib import Path
from PIL import Image

ROOT = Path(__file__).resolve().parent.parent
IMAGES_DIR = ROOT / "docs" / "images"
APP_ICON = ROOT / "crates" / "hc-studio" / "assets" / "AppIcon.png"
CHROME = "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"


def crop_to_data_uri(img_path: Path, box: tuple[int, int, int, int]) -> str:
    with Image.open(img_path) as im:
        cropped = im.crop(box)
        buf = io.BytesIO()
        cropped.save(buf, format="PNG")
        b64 = base64.b64encode(buf.getvalue()).decode("ascii")
        return f"data:image/png;base64,{b64}"


def file_to_data_uri(img_path: Path) -> str:
    b64 = base64.b64encode(img_path.read_bytes()).decode("ascii")
    return f"data:image/png;base64,{b64}"


def build_html(
    width: int,
    height: int,
    icon_uri: str,
    topology_uri: str,
    context_uri: str,
    guardrails_uri: str,
    loops_uri: str,
    is_og: bool = False,
) -> str:
    # Scale layout subtly between 1270x760 (promo) and 1200x630 (og)
    h1_size = "84px" if not is_og else "76px"
    sub_size = "21.5px" if not is_og else "19.5px"
    brand_size = "18px" if not is_og else "16.5px"
    note_size = "28px" if not is_og else "25px"
    badge_size = "136px" if not is_og else "120px"

    card_tl_top = "42px" if not is_og else "28px"
    card_ml_top = "236px" if not is_og else "200px"
    card_bl_bottom = "-38px" if not is_og else "-46px"
    card_tr_top = "-24px" if not is_og else "-30px"
    card_br_bottom = "-22px" if not is_og else "-36px"
    badge_top = "218px" if not is_og else "182px"
    pill_top = "382px" if not is_og else "324px"

    return f"""<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<link rel="preconnect" href="https://fonts.googleapis.com">
<link rel="preconnect" href="https://fonts.gstatic.com" crossorigin>
<link href="https://fonts.googleapis.com/css2?family=Caveat:wght@600;700&family=Plus+Jakarta+Sans:wght@500;600;700;800&display=swap" rel="stylesheet">
<style>
  * {{
    box-sizing: border-box;
    margin: 0;
    padding: 0;
  }}
  html, body {{
    width: {width}px;
    height: {height}px;
    overflow: hidden;
    font-family: "Plus Jakarta Sans", -apple-system, BlinkMacSystemFont, "Helvetica Neue", sans-serif;
    -webkit-font-smoothing: antialiased;
    background:
      radial-gradient(62% 60% at 50% 48%, #ffffff 0%, #f4f7fb 58%, #e5ecf5 100%);
    position: relative;
  }}

  /* Subtle ambient glow accents matching AppIcon */
  .bg-glow-1 {{
    position: absolute;
    width: 560px;
    height: 560px;
    left: -120px;
    top: -120px;
    background: radial-gradient(circle, rgba(99, 102, 241, 0.10) 0%, transparent 70%);
    pointer-events: none;
  }}
  .bg-glow-2 {{
    position: absolute;
    width: 600px;
    height: 600px;
    right: -120px;
    bottom: -140px;
    background: radial-gradient(circle, rgba(45, 212, 191, 0.12) 0%, transparent 70%);
    pointer-events: none;
  }}

  /* Centerpiece typography */
  .center {{
    position: absolute;
    inset: 0;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    text-align: center;
    z-index: 10;
    padding-bottom: {14 if not is_og else 8}px;
  }}

  .headline {{
    font-size: {h1_size};
    font-weight: 800;
    line-height: 1.03;
    letter-spacing: -0.042em;
    color: #090e1a;
  }}

  .headline .line2 {{
    display: inline-block;
    position: relative;
    z-index: 1;
    padding: 0 6px;
  }}

  .headline .line2::after {{
    content: "";
    position: absolute;
    left: -4px;
    right: -4px;
    bottom: 6px;
    height: 22px;
    background: linear-gradient(90deg, rgba(56, 189, 248, 0.55) 0%, rgba(52, 211, 153, 0.62) 100%);
    border-radius: 6px;
    z-index: -1;
    transform: rotate(-0.6deg);
  }}

  .subtitle {{
    margin-top: {22 if not is_og else 18}px;
    font-size: {sub_size};
    font-weight: 600;
    letter-spacing: -0.015em;
    color: #334155;
    max-width: 720px;
  }}

  .brand-row {{
    margin-top: {22 if not is_og else 16}px;
    display: inline-flex;
    align-items: center;
    gap: 10px;
    font-size: {brand_size};
    color: #475569;
  }}

  .brand-row img {{
    width: 28px;
    height: 28px;
    border-radius: 7px;
    box-shadow: 0 2px 6px rgba(15, 23, 42, 0.16);
  }}

  .brand-row strong {{
    color: #0f172a;
    font-weight: 800;
    letter-spacing: -0.02em;
  }}

  .brand-row .sep {{
    color: #94a3b8;
    margin: 0 2px;
  }}

  /* Floating app icon tile (top-left) */
  .icon-tile {{
    position: absolute;
    left: {58 if not is_og else 50}px;
    top: {card_tl_top};
    width: {110 if not is_og else 98}px;
    height: {110 if not is_og else 98}px;
    background: #ffffff;
    border-radius: 26px;
    padding: 10px;
    box-shadow:
      0 18px 40px -10px rgba(15, 23, 42, 0.18),
      0 4px 12px -2px rgba(15, 23, 42, 0.08);
    transform: rotate(-6deg);
    z-index: 6;
    display: flex;
    align-items: center;
    justify-content: center;
  }}
  .icon-tile img {{
    width: 100%;
    height: 100%;
    border-radius: 18px;
    display: block;
  }}

  /* Handwritten blue ink annotations */
  .hand {{
    position: absolute;
    font-family: "Caveat", "Bradley Hand", "Segoe Script", cursive;
    font-size: {note_size};
    font-weight: 700;
    color: #2563eb;
    z-index: 8;
    white-space: nowrap;
    letter-spacing: 0.01em;
  }}

  .hand-tl {{
    left: {186 if not is_og else 166}px;
    top: {98 if not is_og else 80}px;
    transform: rotate(-4deg);
  }}

  .hand-tr {{
    right: {398 if not is_og else 374}px;
    top: {60 if not is_og else 44}px;
    transform: rotate(-2deg);
    display: flex;
    align-items: center;
    gap: 8px;
  }}

  .hand-br {{
    right: {386 if not is_og else 356}px;
    bottom: {80 if not is_og else 56}px;
    transform: rotate(-3deg);
    display: flex;
    align-items: center;
    gap: 8px;
  }}

  .arrow-svg {{
    width: 58px;
    height: 36px;
    overflow: visible;
    flex-shrink: 0;
  }}

  /* Floating dark UI cards */
  .ui-card {{
    position: absolute;
    background: #0b101d;
    border: 5px solid #ffffff;
    border-radius: 18px;
    overflow: hidden;
    box-shadow:
      0 26px 56px -14px rgba(15, 23, 42, 0.28),
      0 8px 20px -6px rgba(15, 23, 42, 0.14);
    z-index: 5;
  }}
  .ui-card img {{
    display: block;
    width: 100%;
    height: auto;
  }}

  /* Mid-left: Topology Canvas */
  .card-ml {{
    left: {-76 if not is_og else -84}px;
    top: {card_ml_top};
    width: {330 if not is_og else 304}px;
    transform: rotate(-3.2deg);
  }}

  /* Bottom-left: Context Stack Simulator */
  .card-bl {{
    left: {-14 if not is_og else -16}px;
    bottom: {card_bl_bottom};
    width: {416 if not is_og else 380}px;
    transform: rotate(2.4deg);
  }}

  /* Top-right: Soft-to-Hard Rule Compiler / Guardrails */
  .card-tr {{
    right: {-14 if not is_og else -14}px;
    top: {card_tr_top};
    width: {390 if not is_og else 362}px;
    transform: rotate(3.2deg);
  }}

  /* Bottom-right: Autonomous Loop Studio (landscape crop so it stays cleanly below pill & text) */
  .card-br {{
    right: {-18 if not is_og else -18}px;
    bottom: {card_br_bottom};
    width: {374 if not is_og else 340}px;
    transform: rotate(-2.6deg);
  }}

  /* Yellow circular FREE & OPEN SOURCE badge */
  .badge {{
    position: absolute;
    right: {26 if not is_og else 24}px;
    top: {badge_top};
    width: {badge_size};
    height: {badge_size};
    border-radius: 999px;
    background: #fde047;
    color: #0b111e;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    text-align: center;
    transform: rotate(8deg);
    box-shadow:
      0 18px 34px -8px rgba(15, 23, 42, 0.22),
      0 4px 10px -2px rgba(15, 23, 42, 0.10);
    z-index: 9;
    line-height: 1.05;
  }}
  .badge .big {{
    font-size: {33 if not is_og else 29}px;
    font-weight: 900;
    letter-spacing: -0.03em;
  }}
  .badge .small {{
    margin-top: 3px;
    font-size: {14 if not is_og else 12.5}px;
    font-weight: 800;
    letter-spacing: 0.02em;
  }}

  /* Floating pill CTA button */
  .pill-btn {{
    position: absolute;
    right: {-20 if not is_og else -18}px;
    top: {pill_top};
    background: linear-gradient(90deg, #38bdf8 0%, #34d399 100%);
    color: #07131e;
    border: 4px solid #ffffff;
    border-radius: 14px;
    padding: {13 if not is_og else 11}px {34 if not is_og else 28}px {13 if not is_og else 11}px {24 if not is_og else 20}px;
    font-size: {17 if not is_og else 15.5}px;
    font-weight: 800;
    letter-spacing: -0.015em;
    display: inline-flex;
    align-items: center;
    gap: 10px;
    transform: rotate(-2.4deg);
    box-shadow:
      0 18px 36px -10px rgba(15, 23, 42, 0.24),
      0 4px 12px -2px rgba(15, 23, 42, 0.10);
    z-index: 8;
  }}
  .pill-btn .kbd {{
    font-size: {13.5 if not is_og else 12}px;
    font-weight: 700;
    opacity: 0.72;
    margin-left: 4px;
  }}
</style>
</head>
<body>
  <div class="bg-glow-1"></div>
  <div class="bg-glow-2"></div>

  <!-- Top-left AppIcon tile + annotation -->
  <div class="icon-tile">
    <img src="{icon_uri}" alt="CC Harness Studio icon">
  </div>
  <div class="hand hand-tl">Git-native .md &amp; hooks</div>

  <!-- Mid-left UI card: Topology Canvas -->
  <div class="ui-card card-ml">
    <img src="{topology_uri}" alt="System Topology Canvas">
  </div>

  <!-- Bottom-left UI card: Context Stack Simulator -->
  <div class="ui-card card-bl">
    <img src="{context_uri}" alt="Context Stack Simulator">
  </div>

  <!-- Top-right UI card: Guardrails & Rule Compiler + annotation -->
  <div class="hand hand-tr">
    <span>compile rules to hooks</span>
    <svg class="arrow-svg" viewBox="0 0 64 36" fill="none">
      <path d="M4 26 C 22 28, 42 20, 56 8" stroke="#2563eb" stroke-width="3" stroke-linecap="round"/>
      <path d="M44 6 L 57 7 L 52 20" stroke="#2563eb" stroke-width="3" stroke-linecap="round" stroke-linejoin="round"/>
    </svg>
  </div>
  <div class="ui-card card-tr">
    <img src="{guardrails_uri}" alt="Guardrails and Soft-to-Hard Rule Compiler">
  </div>

  <!-- Yellow circular badge -->
  <div class="badge">
    <span class="big">FREE</span>
    <span class="small">&amp; OPEN<br>SOURCE</span>
  </div>

  <!-- Floating Compile Harness pill -->
  <div class="pill-btn">
    <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round">
      <path d="M12 2v4M12 18v4M4.93 4.93l2.83 2.83M16.24 16.24l2.83 2.83M2 12h4M18 12h4M4.93 19.07l2.83-2.83M16.24 7.76l2.83-2.83"/>
    </svg>
    <span>Compile Harness</span>
    <span class="kbd">⌘S</span>
  </div>

  <!-- Bottom-right UI card: Autonomous Loop Studio + annotation -->
  <div class="hand hand-br">
    <span>bounded loops &amp; gates</span>
    <svg class="arrow-svg" viewBox="0 0 64 36" fill="none">
      <path d="M4 28 C 22 28, 42 18, 56 6" stroke="#2563eb" stroke-width="3" stroke-linecap="round"/>
      <path d="M44 5 L 57 5 L 52 18" stroke="#2563eb" stroke-width="3" stroke-linecap="round" stroke-linejoin="round"/>
    </svg>
  </div>
  <div class="ui-card card-br">
    <img src="{loops_uri}" alt="Autonomous Loop Studio">
  </div>

  <!-- Centerpiece copy -->
  <main class="center">
    <h1 class="headline">
      Sharpen Your<br>
      <span class="line2">Harness Design.</span>
    </h1>
    <p class="subtitle">Visual topology, bounded loops, context budgets &amp; deterministic hooks.</p>
    <div class="brand-row">
      <img src="{icon_uri}" alt="">
      <strong>CC Harness Studio</strong>
      <span>karamage.github.io/cc-harness-studio</span>
      <span class="sep">·</span>
      <span>for Mac</span>
    </div>
  </main>
</body>
</html>
"""


def render_html_to_png(html: str, width: int, height: int, scale: int, out_path: Path) -> None:
    with tempfile.TemporaryDirectory() as tmpdir:
        html_path = Path(tmpdir) / "card.html"
        html_path.write_text(html, encoding="utf-8")
        raw_png = Path(tmpdir) / "raw.png"

        cmd = [
            CHROME,
            "--headless=new",
            "--no-sandbox",
            "--no-first-run",
            "--disable-gpu",
            "--disable-crash-reporter",
            f"--user-data-dir={tmpdir}/chrome-profile",
            "--hide-scrollbars",
            f"--window-size={width},{height}",
            f"--force-device-scale-factor={scale}",
            "--virtual-time-budget=4000",
            f"--screenshot={raw_png}",
            html_path.as_uri(),
        ]
        res = subprocess.run(cmd, capture_output=True, text=True)
        if res.returncode != 0:
            raise RuntimeError(f"Chrome failed ({res.returncode}): {res.stderr[:500]}")

        with Image.open(raw_png) as im:
            im = im.convert("RGB")
            target_size = (width * scale, height * scale)
            if im.size != target_size:
                im = im.crop((0, 0, target_size[0], target_size[1]))
            out_path.parent.mkdir(parents=True, exist_ok=True)
            im.save(out_path, format="PNG", optimize=True)


def main() -> None:
    icon_uri = file_to_data_uri(APP_ICON)

    # Crisp UI crops from 2880x1800 screenshots:
    # 1. Topology Canvas (lanes 1-3: Context, Entrypoints, Agents & Loops)
    topology_uri = crop_to_data_uri(IMAGES_DIR / "topology.png", (230, 355, 1360, 1075))
    # 2. Context Stack Simulator (Token Budget Waterfall + top context layers)
    context_uri = crop_to_data_uri(IMAGES_DIR / "context.png", (175, 595, 1520, 1175))
    # 3. Guardrails (Soft-to-Hard Rule Compiler with Hard Enforced badges cleanly visible)
    guardrails_uri = crop_to_data_uri(IMAGES_DIR / "guardrails.png", (1770, 770, 2845, 1280))
    # 4. Loops (Landscape crop of ScriptGate -> CriticGate -> HumanGate nodes)
    loops_uri = crop_to_data_uri(IMAGES_DIR / "loops.png", (1055, 965, 1835, 1415))

    # 1. High-res Eyecatch / Product Hunt Promo (1270x760 @ 2x = 2540x1520)
    promo_html = build_html(
        1270, 760, icon_uri, topology_uri, context_uri, guardrails_uri, loops_uri, is_og=False
    )
    eyecatch_out = IMAGES_DIR / "eyecatch.png"
    render_html_to_png(promo_html, 1270, 760, 2, eyecatch_out)
    print(f"Generated {eyecatch_out} ({eyecatch_out.stat().st_size // 1024} KB)")

    # 2. OGP / Social Preview (1200x630 rendered at 2x then Lanczos downsampled for razor-sharp text)
    og_html = build_html(
        1200, 630, icon_uri, topology_uri, context_uri, guardrails_uri, loops_uri, is_og=True
    )
    og_out = ROOT / "docs" / "og.png"
    with tempfile.TemporaryDirectory() as tmpdir:
        og_2x = Path(tmpdir) / "og_2x.png"
        render_html_to_png(og_html, 1200, 630, 2, og_2x)
        with Image.open(og_2x) as im:
            im_1x = im.resize((1200, 630), Image.Resampling.LANCZOS)
            im_1x.save(og_out, format="PNG", optimize=True)
    print(f"Generated {og_out} ({og_out.stat().st_size // 1024} KB)")


if __name__ == "__main__":
    main()
