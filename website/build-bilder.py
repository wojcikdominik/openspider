#!/usr/bin/env python3
"""Schneidet die App-Bilder zu und legt sie als WebP nach website/site/assets/app/; schreibt dazu website/demo/app-bilder.json.

Aufruf: python3 website/build-bilder.py <ordner>     (braucht cwebp)
Der Ordner enthält die Aufnahmen als PNG und liste.md mit den Alternativtexten (Spalten: Datei, Inhalt, Größe, deutsch, englisch).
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
BILDER = {
    "befund-tabelle": ("befund-description-de", (0, 342, 2086, 238), (1320, 2086), 70, "91vw", None),
    "befund-vorschau": ("detail-start-serp-de", (0, 0, 1392, 578), (760, 1392), 62, "(max-width: 899px) 91vw, 53vw", "handy-serp-de"),
    "uebersicht": ("uebersicht-de", (0, 0, 2720, 1650), (1320, 2620), 72, "91vw", "handy-uebersicht-de"),
    "erklaerung": ("befunde-erklaerung-de", (1978, 188, 1062, 1569), (531, 1062), 74, "(max-width: 899px) 86vw, 38vw", None),
}


def size(png):
    return struct.unpack(">II", png.read_bytes()[16:24])


def main():
    src = Path(sys.argv[1]).expanduser()
    alt = {}
    for line in (src / "liste.md").read_text(encoding="utf-8").splitlines():
        c = [x.strip() for x in line.strip().strip("|").split("|")]
        if len(c) >= 4 and c[0].startswith("`"):
            alt[c[0].strip("`").removesuffix(".png")] = c[3]
    OUT.mkdir(parents=True, exist_ok=True)
    kept = set()

    def convert(shot, name, crop, widths, quality):
        png = src / f"{shot}.png"
        w, h = size(png)
        x, y, cw, ch = crop or (0, 0, w, h)
        for width in widths:
            target = OUT / f"{name}-{width}.webp"
            kept.add(target.name)
            subprocess.run(["cwebp", "-quiet", "-m", "6", "-q", str(quality), "-crop", *map(str, (x, y, cw, ch)), "-resize", str(width), "0", str(png), "-o", str(target)], check=True)
        return {"name": name, "breiten": list(widths), "hoehe": round(ch * widths[-1] / cw), "alt": alt[shot]}

    nodes = {}
    for path, name in KNOTEN.items():
        views = {}
        for kind, shots, crop, widths in (
            ("serp", (f"detail-{name}-serp-de",), None, (696, 1392)),
            ("hoch", (f"hoch-{name}-serp-de", f"hoch-{name}-de") + (("handy-serp-de",) if name == "start" else ()), None, (780,)),
            ("url", (f"detail-{name}-url-de",), (0, 0, 1440, 922), (720, 1440)),
        ):
            shot = next((s for s in shots if (src / f"{s}.png").exists()), None)
            if shot:
                views[kind] = convert(shot, shot, crop, widths, 82)
        if "serp" in views:
            nodes[path] = views
    images = {}
    for name, (shot, crop, widths, quality, sizes, phone) in BILDER.items():
        if not (src / f"{shot}.png").exists():
            print(f"fehlt noch: {shot}")
            continue
        images[name] = convert(shot, name, crop, widths, quality) | {"sizes": sizes}
        if phone:
            w, h = size(src / f"{phone}.png")
            p = convert(phone, phone, None, (780,), 75)
            images[name]["handy"] = {"name": f"{phone}-780", "breite": 780, "hoehe": p["hoehe"]}
    for old in OUT.glob("*.webp"):
        if old.name not in kept:
            print(f"nicht mehr verwendet: {old.name}")
    (ROOT / "demo" / "app-bilder.json").write_text(json.dumps({"bilder": images, "knoten": nodes}, ensure_ascii=False, indent=1) + "\n", encoding="utf-8")


if __name__ == "__main__":
    main()
