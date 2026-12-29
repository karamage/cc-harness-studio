#!/usr/bin/env python3
"""GitHub Pages のヒーローから README バナーと OGP 画像を生成する。

python3 scripts/gen_eyecatch.py [--only readme|og]
"""

import argparse
import os
import shutil
import subprocess
import tempfile
from pathlib import Path

DOCS = Path(__file__).resolve().parents[1] / "docs"
CHROME = (os.environ.get("CHROME") or shutil.which("google-chrome")
          or shutil.which("chromium") or "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome")

# サイトと共通の余白・配色・書体を使い、静止画には操作部とバージョンを含めない。
COMMON = """
  * { animation: none !important; transition: none !important }
  .hero { background: white }
  .hero-layout { min-height: 630px; width: 90%; padding: 0 }
  .actions, .meta, .version::after, .release .i, .compat { display: none }
  .pitch p { font-size: 23px }
  .release { gap: 22px; font-size: 17px; color: var(--blue) }
  .version { font-size: 0; gap: 0 }
  .version::before { width: 12px; height: 12px }
  h1 { font-size: 94px }
  .pin { font-size: 13px }
"""

BANNER = """
  .hero { border-radius: 24px; box-shadow: inset 0 0 0 1.5px var(--rule) }
  .hero-layout { min-height: 496px; grid-template-columns: 48% 52% }
  .machine { width: 100%; margin: 0 }
  .pitch p, .release .version { display: none }
  .release { gap: 15px; font-size: 18px; letter-spacing: .1em }
  .release::before { content: ""; width: 40px; height: 40px; background: url(assets/mark.svg) center/contain }
  h1 { font-size: 96px; margin: .28em 0 .28em -.05em }
  .compat { display: block; position: absolute; bottom: 79px; left: 5%; border: 0 }
  .compat .wrap { min-height: 0; gap: 25px; width: auto }
  .compat span.mono { display: none }
  .compat .wrap span { font-size: 0 }
  .compat .wrap span img { width: 35px; height: 35px }
  .pitch { padding-bottom: 73px }
  .pin { font-size: 12px; padding-inline: 2px }
"""


def render(name: str, dest: Path, height: int, scale: int) -> None:
    source = (DOCS / "index.html").read_text(encoding="utf-8")
    start = source.index('<section class="hero"')
    end = source.index('<section class="wrap section" id="studio">', start)
    html = f"""<!doctype html>
<html lang="en"><head><meta charset="utf-8">
<base href="{DOCS.as_uri()}/">
<link rel="stylesheet" href="style.css">
<style>{COMMON}{BANNER if name == "readme" else ""}</style></head>
<body>{source[start:end]}</body></html>"""
    with tempfile.TemporaryDirectory() as temp:
        page = Path(temp) / "card.html"
        page.write_text(html, encoding="utf-8")
        png = Path(temp) / "card.png"
        subprocess.run([
            CHROME, "--headless", "--disable-gpu", "--no-first-run", "--hide-scrollbars",
            "--disable-background-networking", "--default-background-color=00000000",
            f"--user-data-dir={temp}/profile", f"--window-size=1200,{height}",
            f"--force-device-scale-factor={scale}", "--virtual-time-budget=3000",
            f"--screenshot={png}", page.as_uri(),
        ], check=True, timeout=45)
        shutil.copyfile(png, dest)
        print(f"{dest.name} ({1200 * scale} × {height * scale})")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--only", choices=("readme", "og"))
    args = parser.parse_args()
    if args.only != "og":
        render("readme", DOCS / "images" / "eyecatch.png", 496, 2)
    if args.only != "readme":
        render("og", DOCS / "og.png", 630, 1)
