#!/usr/bin/env python3
"""Verkleinert die Schrift Inter auf die Zeichen der Website und legt sie als WOFF2 nach website/site/assets/schrift/.

Aufruf: <venv>/bin/python website/build-schrift.py <InterVariable.ttf>     (braucht fonttools und brotli)
Quelle: https://github.com/rsms/inter/releases (v4.1), Lizenz SIL OFL 1.1, liegt als LICENSE.txt daneben.
Gibt die Maße der Ersatzschrift aus, die in openspider.css stehen. Bricht ab, wenn eine Seite ein Zeichen braucht, das fehlt.
"""
import re
import sys
from html import unescape
from pathlib import Path

from fontTools.subset import Options, Subsetter
from fontTools.ttLib import TTFont
from fontTools.varLib.instancer import instantiateVariableFont

SITE = Path(__file__).resolve().parent / "site"
TARGET = SITE / "assets" / "schrift" / "inter-4.1.woff2"
ZEICHEN = {*range(0x20, 0x7F), *range(0xA0, 0x100), *map(ord, "–—‘’‚“”„•…‹›€−→↗")}
OHNE = set("▾")  # bringt Inter nicht mit, kommt aus der Systemschrift


def width(font, text):
    glyphs, hmtx = font.getBestCmap(), font["hmtx"]
    return sum(hmtx[glyphs[ord(c)]][0] for c in text if ord(c) in glyphs) / font["head"].unitsPerEm


def main():
    source = sys.argv[1]
    text = "".join(unescape(re.sub(r"<(script|style)\b.*?</\1>|<[^>]+>", " ", p.read_text(encoding="utf-8"), flags=re.S)) for p in sorted(SITE.rglob("*.html")))
    text += "".join(p.read_text(encoding="utf-8") for p in sorted((SITE / "assets").glob("*.js")))
    missing = {c for c in text if ord(c) > 0x20} - {chr(z) for z in ZEICHEN} - OHNE
    if missing:
        sys.exit(f"Zeichen fehlen in ZEICHEN: {sorted(missing)}")
    font = TTFont(source)
    options = Options()
    options.flavor, options.layout_features, options.notdef_outline = "woff2", ["kern", "ccmp", "mark", "tnum"], True
    options.name_IDs, options.hinting = [0, 1, 2, 5, 13, 14], False
    subset = Subsetter(options)
    subset.populate(unicodes=ZEICHEN)
    subset.subset(font)
    font = instantiateVariableFont(font, {"wght": (400, 700)})
    font.flavor = "woff2"
    TARGET.parent.mkdir(parents=True, exist_ok=True)
    font.save(TARGET)
    print(f"{TARGET.relative_to(SITE)}: {TARGET.stat().st_size:,} Bytes, {len(font.getBestCmap())} Zeichen")
    # Ersatzschrift: gleiche Laufweite und Zeilenhöhe wie Inter, damit beim Laden nichts springt.
    letters = re.sub(r"\s+", " ", text)
    for name, arial, place in (("normal", "Arial.ttf", {"wght": 400, "opsz": 17}), ("fett", "Arial Bold.ttf", {"wght": 700, "opsz": 32})):
        path = Path("/System/Library/Fonts/Supplemental") / arial
        if path.exists():
            inter = instantiateVariableFont(TTFont(source), place)
            scale = width(inter, letters) / width(TTFont(path), letters)
            print(f"{name}: size-adjust {scale:.2%}, ascent-override {inter['hhea'].ascent / 2048 / scale:.2%}, descent-override {-inter['hhea'].descent / 2048 / scale:.2%}")


if __name__ == "__main__":
    main()
