#!/usr/bin/env python3
"""Schneidet die App-Bilder zu und legt sie als WebP nach website/site/assets/app/; schreibt dazu website/demo/app-bilder.json.

Aufruf: python3 website/build-bilder.py <ordner>     (braucht cwebp)
Der Ordner enthält die Aufnahmen als PNG und liste.md mit den Alternativtexten (Spalten „Datei“, „Alternativtext Deutsch“ und „Alternativtext Englisch“).
Beschneiden und verkleinern ist erlaubt, retuschieren nicht. Nur Aufnahmen von openspider.de verwenden.
"""
import json
import struct
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent
OUT = ROOT / "site" / "assets" / "app"
# Seiten im Netz: detail-<name>-serp-de (quer), hoch-<name>-serp-de (Telefon), detail-<name>-url-de (zweite Ansicht).
KNOTEN = {"/": "start", "/handbuch/": "handbuch", "/download/": "download", "/en/": "en", "/funktionen/": "funktionen", "/faq/": "faq",
          "/neuigkeiten/": "neuigkeiten", "/beta/": "beta", "/impressum/": "impressum", "/datenschutz/": "datenschutz"}
# Bilder in den Seiten: Name -> (Aufnahme, Ausschnitt x y b h oder None, Breiten, Güte, sizes, Telefon-Aufnahme oder None)
BILDER = {"de": {
    "befund-tabelle": ("befund-description-de", (0, 342, 2086, 238), (1320, 2086), 70, "91vw", None),
    "befund-vorschau": ("detail-start-serp-de", (0, 0, 1392, 578), (760, 1392), 62, "(max-width: 899px) 91vw, 53vw", "handy-serp-de"),
    "uebersicht": ("uebersicht-de", (0, 0, 2720, 1105), (1320, 2620), 72, "91vw", "handy-uebersicht-de"),
    "erklaerung": ("befunde-erklaerung-de", (1978, 937, 1062, 820), (531, 1062), 74, "(max-width: 899px) 86vw, 38vw", None),
    "links": ("hoch-links-eingehend-de", (0, 0, 964, 511), (482, 964), 78, "(max-width: 899px) 86vw, 40vw", None),
    "vergleich-schmal": ("hoch-vergleich-seiten-de", (0, 0, 882, 623), (441, 882), 78, "(max-width: 899px) 86vw, 40vw", None),
    # Ohne Menü, Statusleiste und die Spalten rechts vom Statuscode. Für Teams und Enterprise.
    "vergleich": ("vergleich-seiten-de", (0, 412, 2080, 1072), (1040, 2080), 74, "91vw", "hoch-vergleich-seiten-de"),
}, "en": {
    # Die englische Seite zeigt die englische Startseite im selben Filter.
    "befund-tabelle": ("befund-description-seite-en-en", (0, 342, 2096, 238), (1320, 2096), 70, "91vw", None),
    "befund-vorschau": ("detail-en-serp-en", (0, 0, 1392, 578), (760, 1392), 62, "(max-width: 899px) 91vw, 53vw", "hoch-en-serp-en"),
    "uebersicht": ("uebersicht-en", (0, 0, 2720, 1105), (1320, 2620), 72, "91vw", "handy-uebersicht-en"),
    "erklaerung": ("befunde-erklaerung-en", (1981, 937, 1059, 790), (531, 1059), 74, "(max-width: 899px) 86vw, 38vw", None),
    "links": ("hoch-links-eingehend-en", (0, 0, 964, 511), (482, 964), 78, "(max-width: 899px) 86vw, 40vw", None),
    "vergleich-schmal": ("hoch-vergleich-seiten-en", (0, 0, 882, 623), (441, 882), 78, "(max-width: 899px) 86vw, 40vw", None),
    "vergleich": ("vergleich-seiten-en", (0, 412, 2080, 1072), (1040, 2080), 74, "91vw", "hoch-vergleich-seiten-en"),
}}

# Wo der Ausschnitt weniger zeigt als die Aufnahme, passt deren Alternativtext aus liste.md nicht.
ALT = {
    ("de", "befund-tabelle"): "Tabelle in OpenSpider: zwei Seiten mit einer Meta-Beschreibung über 155 Zeichen, / mit 177 und /en/ mit 165",
    ("en", "befund-tabelle"): "Table in OpenSpider: two pages with a meta description over 155 characters, / with 177 and /en/ with 165",
    ("de", "links"): "Die ersten acht von 13 eingehenden Links der Seite /funktionen/ in OpenSpider, mit Ankertext",
    ("en", "links"): "The first eight of 13 inlinks of the page /funktionen/ in OpenSpider, with anchor text",
    ("de", "vergleich-schmal"): "Vergleich zweier Crawls in OpenSpider, Ausschnitt mit zehn Adressen: /beta/, /handbuch/ und /neuigkeiten/ sind neu",
    ("en", "vergleich-schmal"): "Comparison of two crawls in OpenSpider, showing ten addresses: /beta/, /handbuch/ and /neuigkeiten/ are new",
}


def size(png):
    return struct.unpack(">II", png.read_bytes()[16:24])


def main():
    src = Path(sys.argv[1]).expanduser()
    alt, spalten = {"de": {}, "en": {}}, None
    for line in (src / "liste.md").read_text(encoding="utf-8").splitlines():
        c = [x.strip() for x in line.strip().strip("|").split("|")]
        if c[0] == "Datei":
            spalten = [c.index("Alternativtext Deutsch"), c.index("Alternativtext Englisch")]
        elif spalten and c[0].startswith("`"):
            shot = c[0].strip("`").removesuffix(".png")
            alt["de"][shot], alt["en"][shot] = (c[i] for i in spalten)
    OUT.mkdir(parents=True, exist_ok=True)
    kept = set()

    def convert(lang, shot, name, crop, widths, quality):
        png = src / f"{shot}.png"
        w, h = size(png)
        x, y, cw, ch = crop or (0, 0, w, h)
        for width in widths:
            target = OUT / f"{name}-{width}.webp"
            kept.add(target.name)
            subprocess.run(["cwebp", "-quiet", "-m", "6", "-q", str(quality), "-crop", *map(str, (x, y, cw, ch)), "-resize", str(width), "0", str(png), "-o", str(target)], check=True)
        return {"name": name, "breiten": list(widths), "hoehe": round(ch * widths[-1] / cw), "alt": alt[lang][shot]}

    result = {}
    for lang in ("de", "en"):
        nodes = {}
        for path, name in KNOTEN.items():
            views = {}
            for kind, shots, crop, widths in (
                ("serp", (f"detail-{name}-serp-{lang}",), None, (696, 1392)),
                ("hoch", (f"hoch-{name}-serp-{lang}", f"hoch-{name}-{lang}") + ((f"handy-serp-{lang}",) if name == "start" else ()), None, (780,)),
                ("url", (f"detail-{name}-url-{lang}",), (0, 0, 1440, 922), (720, 1440)),
            ):
                shot = next((s for s in shots if (src / f"{s}.png").exists()), None)
                if shot:
                    views[kind] = convert(lang, shot, shot, crop, [min(w, size(src / f"{shot}.png")[0]) for w in widths], 82)
            if "serp" in views:
                nodes[path] = views
        images = {}
        for name, (shot, crop, widths, quality, sizes, phone) in BILDER[lang].items():
            if not (src / f"{shot}.png").exists():
                print(f"fehlt noch: {shot}")
                continue
            images[name] = convert(lang, shot, name + ("" if lang == "de" else "-en"), crop, widths, quality) | {"sizes": sizes}
            images[name]["alt"] = ALT.get((lang, name), images[name]["alt"])
            if phone:
                w, h = size(src / f"{phone}.png")
                width = min(780, w)
                p = convert(lang, phone, phone, None, (width,), 75)
                images[name]["handy"] = {"name": f"{phone}-{width}", "breite": width, "hoehe": p["hoehe"]}
        result[lang] = {"bilder": images, "knoten": nodes}
    for old in OUT.glob("*.webp"):
        if old.name not in kept:
            print(f"nicht mehr verwendet: {old.name}")
    (ROOT / "demo" / "app-bilder.json").write_text(json.dumps(result, ensure_ascii=False, indent=1) + "\n", encoding="utf-8")


if __name__ == "__main__":
    main()
