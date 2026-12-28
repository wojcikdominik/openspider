#!/usr/bin/env python3
"""Setzt Kopf, Fuß und die Crawl-Daten in die fertigen Seiten unter website/site/ ein.

Aufruf: python3 website/build-seiten.py [--check]
Quellen: website/teile/kopf.<sprache>.html und fuss.<sprache>.html, website/demo/openspider-de.json (aus build-demo.py).
Ersetzt wird nur, was zwischen <!-- bau:<name> --> und <!-- /bau:<name> --> steht; Seiten ohne solche Marken bleiben unberührt.
--check schreibt nichts und endet mit 1, wenn eine Seite nicht zum Stand der Quellen passt.
"""
import html
import json
import math
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent
SITE = ROOT / "site"
DATA = json.loads((ROOT / "demo" / "openspider-de.json").read_text(encoding="utf-8"))
MARK = re.compile(r"<!-- bau:([\w-]+) -->\n?.*?<!-- /bau:\1 -->", re.S)
esc = lambda s: html.escape(str(s))
number = lambda n: f"{n:,}".replace(",", ".")

# Anordnung des Netzes: Ring = Klicktiefe, Winkel in Grad (0 = rechts, im Uhrzeigersinn). Maße in Pixeln bei 1440 px Breite.
RINGS = {0: 0, 1: 188, 2: 350, 3: 500}
ANGLES = {
    "/impressum/": -80, "/datenschutz/": -71, "/faq/": -58, "/en/faq/": -58,
    "/download/": -48, "/en/download/": -48,
    "/funktionen/": -38, "/handbuch/ki/": -41, "/en/features/": -34.5, "/en/manual/ki/": -31.5,
    "/assets/screenshots/dashboard-de-light.webp": -25,
    "/en/": -3, "/en/manual/": -18, "/en/changelog/": -12, "/en/privacy/": -6, "/en/legal/": 0,
    "/assets/screenshots/dashboard-en-light.webp": 6, "/assets/screenshots/urls-en-light.webp": 12,
    "/assets/screenshots/urls-de-light.webp": 20, "/assets/brand/openspider-mark.svg": 29,
    "/beta/": 40, "/en/beta/": 37, "/assets/beta-feedback.js": 43,
    "/assets/site.css?v=20261104": 53, "/handbuch/": 63,
    "/neuigkeiten/": 118,
}


def point(entry):
    r = RINGS[entry["tiefe"]]
    a = math.radians(ANGLES.get(entry["pfad"], 0))
    return r * math.cos(a), r * math.sin(a)


def tree():
    """Adressen in Baumreihenfolge: jede Seite direkt nach der Seite, auf der sie gefunden wurde."""
    out = []

    def visit(source):
        for e in DATA["adressen"]:
            if e["von"] == source:
                out.append(e)
                visit(e["pfad"])

    visit(None)
    return out


def netz():
    entries = tree()
    by_path = {e["pfad"]: e for e in entries}
    lines, rings, nodes = [], [], []
    line = lambda d, start, length, cls="": f'<path{cls} pathLength="1" style="--t:{start};--m:{length}" d="{d}"/>'
    for e in entries:
        if e["von"]:
            (x1, y1), (x2, y2) = point(by_path[e["von"]]), point(e)
            lines.append(line(f"M{x1:.1f} {y1:.1f}L{x2:.1f} {y2:.1f}", e["ab"], e["dauer"]))
    # Externe Adressen: Fäden, die das Bild verlassen. Ihr Name steht bewusst nirgends.
    groups = {}
    for x in DATA["extern"]:
        groups.setdefault(x["von"], []).append(x)
    for source, group in groups.items():
        x1, y1 = point(by_path[source])
        spread = {"/neuigkeiten/": (92, 176), "/": (188, 206), "/download/": (-52, -52), "/beta/": (45, 45)}[source]
        for i, x in enumerate(group):
            a = math.radians(spread[0] + (spread[1] - spread[0]) * (i / (len(group) - 1) if len(group) > 1 else 0))
            lines.append(line(f"M{x1:.1f} {y1:.1f}l{1300 * math.cos(a):.1f} {1300 * math.sin(a):.1f}", x["ab"], x["dauer"], ' class="fort"'))
    # Ringe: Ein Bogen zwischen zwei Nachbarn erscheint, sobald beide geantwortet haben. Links schließt sich das Netz ohne Seiten.
    done = lambda e: e["ab"] + e["dauer"]
    for depth in (1, 2, 3):
        ring = sorted((ANGLES[e["pfad"]], done(e)) for e in entries if e["tiefe"] == depth)
        last = max(t for _, t in ring)
        free = [a for a in range(-180, 180, 15) if all(abs((a - b + 180) % 360 - 180) > 9 for b, _ in ring)]
        if depth > 1:
            # Im Fächer nur dort Stützpunkte, wo der Bogen keine Beschriftung kreuzt.
            free = [a for a in free if not -84 < a < 70] + list((-80, -71, -25, 20, 29, 53, 63) if depth == 2 else (-80, -69, -58, -45, -20, -9, 2, 13, 24, 35, 46, 57, 68))
        points = sorted(ring + [(a, last) for a in free])
        r = RINGS[depth]
        for (a, ta), (b, tb) in zip(points, points[1:] + [(points[0][0] + 360, points[0][1])]):
            pa, pb, pm = math.radians(a), math.radians(b), math.radians((a + b) / 2)
            sag = r * math.cos((pb - pa) / 2) - min(16, r * (pb - pa) * 0.16)
            rings.append(line(
                f"M{r * math.cos(pa):.1f} {r * math.sin(pa):.1f}Q{sag * math.cos(pm):.1f} {sag * math.sin(pm):.1f} {r * math.cos(pb):.1f} {r * math.sin(pb):.1f}",
                max(ta, tb), 60))
    rows, row_of = 0, {}
    for e in entries:
        page = "title" in e
        x, y = point(e)
        angle = ANGLES.get(e["pfad"], 0)
        turn, side = (angle, "") if -90 <= angle <= 90 else (angle - 180, " links")
        children = any(k["von"] == e["pfad"] for k in entries) or e["pfad"] == "/neuigkeiten/"
        cls = ("seite" if page else "datei") + side + (" weiter" if children else "") + ("" if e["von"] else " wurzel")
        up = 0
        if page:
            row_of[e["pfad"]] = rows
            up = rows - row_of[e["von"]] if e["von"] else 0
            rows += 1
        name = e["pfad"].split("?")[0]
        name = name if page else name.rsplit("/", 1)[1]
        if not e["von"]:
            name = "openspider.de"
        facts = f' data-von="{esc(e["von"] or "")}" data-status="{e["status"]}"'
        if page:
            facts += f' data-title="{esc(e["title"])}" data-woerter="{number(e["woerter"])}"'
            hint = []
            if e["pfad"] in DATA["befunde"]["description_zu_lang"]:
                hint.append(f'Description hat {e["description_laenge"]} Zeichen, Grenze 155')
            if e["pfad"] in DATA["befunde"]["title_zu_kurz"]:
                hint.append(f'Title hat {e["title_laenge"]} Zeichen, Minimum 30')
            if any(e["pfad"] in p for p in DATA["befunde"]["title_doppelt"]):
                hint.append("Title kommt zweimal vor")
            if hint:
                facts += f' data-befund="{esc(". ".join(hint))}."'
        nodes.append(
            f'<li class="{cls}" style="--x:{x:.1f};--y:{y:.1f};--a:{turn}deg;--d:{e["tiefe"]};--hoch:{up};--t:{e["ab"]};--m:{e["dauer"]}">'
            f'<a href="{esc(e["pfad"])}" data-pfad="{esc(e["pfad"])}"{facts}><span class="pfad">{esc(name)}</span> <span class="ms">{e["dauer"]} ms</span></a></li>')
    files = sum("title" not in e for e in entries)
    return (
        '<svg class="faeden" viewBox="-600 -460 1200 920" aria-hidden="true" focusable="false">\n'
        f'<g class="ringe">{"".join(rings)}</g>\n<g class="wege">{"".join(lines)}</g></svg>\n'
        f'<ul class="knoten" aria-label="Die {len(entries)} Adressen dieser Website, wie der Crawl sie gefunden hat">\n' + "\n".join(nodes)
        + f'\n<li class="rest">und {files} Dateien: Bilder, Stylesheet, Skript</li>\n</ul>\n')


def spinne():
    """Die Marke als Inline-SVG, mit eigenen Gruppen für Beine und Pupillen, damit sie laufen und schauen kann."""
    svg = (SITE / "assets" / "brand" / "openspider-mark.svg").read_text(encoding="utf-8")
    inner = re.search(r"<svg[^>]*>(.*)</svg>", svg, re.S)[1]
    left, right = re.findall(r'<path d="M(?:30|66) 37[^>]*/>', inner)
    inner = inner.replace(left, left.replace("<path", '<path class="bein-l"')).replace(right, right.replace("<path", '<path class="bein-r"'))
    pupils = re.search(r'<ellipse cx="38" cy="54".*?<circle cx="60"[^>]*/>', inner, re.S)[0]
    inner = inner.replace(pupils, f'<g class="pupillen">{pupils}</g>')
    return f'<svg viewBox="0 0 96 96" aria-hidden="true" focusable="false">{inner.strip()}</svg>\n'


def abfrage():
    """Drei Abfragen zur Wahl, umgeschaltet mit Radioknöpfen und CSS, also auch ohne JavaScript."""
    keywords = r"\b(SELECT|FROM|WHERE|ORDER BY|DESC|LIMIT|IS NOT NULL)\b"
    choice, views = [], []
    for i, q in enumerate(DATA["abfragen"], 1):
        first, second = re.search(r"SELECT (.+)", q["sql"])[1].split(", ")
        value = lambda n: f"{n:.3f}".replace(".", ",") if isinstance(n, float) else number(n)
        rows = "".join(f"<tr><td>{esc(p)}</td><td>{value(n)}</td></tr>" for p, n in q["zeilen"])
        choice.append(f'<label><input type="radio" name="abfrage"{" checked" if i == 1 else ""}><span>{esc(q["frage"])}</span></label>')
        views.append(
            f'<div class="ansicht"><pre class="sql" tabindex="0" aria-label="SQL-Abfrage"><code>{re.sub(keywords, r"<b>\1</b>", esc(q["sql"]))}</code></pre>'
            f'<table class="ergebnis"><thead><tr><th scope="col">{first}</th><th scope="col">{second}</th></tr></thead><tbody>{rows}</tbody></table></div>')
    return f'<fieldset class="wahl"><legend class="nur-vorlesen">Abfrage wählen</legend>{"".join(choice)}</fieldset>\n<div class="ansichten">{"".join(views)}</div>\n'


def description(cut=False):
    text = DATA["description_startseite"]
    return f"{esc(text[:155])}<del>{esc(text[155:])}</del>" if cut else esc(text)


def own_description(page):
    return re.search(r'<meta name="description" content="([^"]*)"', page)[1]


def fill(page, path):
    lang = re.search(r'<html lang="(de|en)"', page)[1]
    url = "/" + path.relative_to(SITE).as_posix().removesuffix("index.html")
    other = re.search(r'<link rel="alternate" hreflang="en" href="https://openspider\.de([^"]*)"', page)

    def part(name):
        text = (ROOT / "teile" / f"{name}.{lang}.html").read_text(encoding="utf-8")
        # Solange es keine englische Fassung gibt, führt EN auf die englische Startseite und sagt das auch.
        text = text.replace("{{en}}", other[1] if other else "/en/").replace("{{en_label}}", "Read in English" if other else "English home page")
        return text.replace(f'<a href="{url}"', f'<a href="{url}" aria-current="page"')

    new = html.unescape(own_description(page))
    parts = {
        "kopf": lambda: part("kopf"), "fuss": lambda: part("fuss"), "netz": netz, "spinne": spinne, "abfrage": abfrage,
        "description": lambda: f'<p class="fundstueck">{description(cut=True)}</p>\n',
        "vergleich": lambda: (
            f'<dl class="vergleich"><div><dt>Crawl vom 28. Dezember</dt><dd>{description()} <span>{len(DATA["description_startseite"])} Zeichen</span></dd></div>'
            f'<div><dt>Diese Seite jetzt</dt><dd>{esc(new)} <span>{len(new)} Zeichen</span></dd></div></dl>\n'),
    }
    return MARK.sub(lambda m: f"<!-- bau:{m[1]} -->\n{parts[m[1]]()}<!-- /bau:{m[1]} -->", page)


def main():
    stale = []
    for path in sorted(SITE.rglob("*.html")):
        old = path.read_text(encoding="utf-8")
        new = fill(old, path)
        if new == old:
            continue
        if "--check" in sys.argv[1:]:
            stale.append(path.relative_to(SITE).as_posix())
        else:
            path.write_text(new, encoding="utf-8")
            print(f"geschrieben: {path.relative_to(SITE)}")
    if stale:
        sys.exit("veraltet (python3 website/build-seiten.py ausführen): " + ", ".join(stale))


if __name__ == "__main__":
    main()
