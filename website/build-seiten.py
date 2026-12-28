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
from urllib.parse import quote

ROOT = Path(__file__).resolve().parent
SITE = ROOT / "site"
DATA = json.loads((ROOT / "demo" / "openspider-de.json").read_text(encoding="utf-8"))
MARK = re.compile(r"<!-- bau:([\w-]+) -->\n?.*?<!-- /bau:\1 -->", re.S)
esc = lambda s: html.escape(str(s))
number = lambda n, lang="de": f"{n:,}" if lang == "en" else f"{n:,}".replace(",", ".")

BILDER = json.loads((ROOT / "demo" / "app-bilder.json").read_text(encoding="utf-8"))
# Einzige Quelle der Kontaktadresse auf /teams/ und /enterprise/; check-site.mjs liest dieselbe Datei.
KONTAKT = (ROOT / "teile" / "kontakt.txt").read_text(encoding="utf-8").strip()
MAILS = {
    "/teams/": ("OpenSpider Teams", ""),
    "/enterprise/": ("OpenSpider Enterprise", "Wie viele Websites betreut ihr, und wie viele Seiten hat die größte?\n\n\nWer soll welche Website sehen?\n\n\nWie weit wollt ihr zurückschauen, und wofür?\n\n\n"),
    "/en/teams/": ("OpenSpider Teams", ""),
    "/en/enterprise/": ("OpenSpider Enterprise", "How many websites do you look after, and how many pages does the largest one have?\n\n\nWho should see which website?\n\n\nHow far back do you want to look, and what for?\n\n\n"),
}

# Was die Bausteine selbst sagen, je Sprache.
TEXT = {
    "de": {
        "zu_lang": "Description hat {} Zeichen, Grenze 155", "zu_kurz": "Title hat {} Zeichen, Minimum 30", "doppelt": "Title kommt zweimal vor",
        "liste": "Die {} Adressen dieser Website, wie der Crawl sie gefunden hat", "rest": "und {} Dateien: Bilder, Stylesheet, Skript",
        "waehlen": "Abfrage wählen", "abfrage": "SQL-Abfrage", "vorher": "Zeichen im Crawl vom 28. Dezember", "jetzt": "Zeichen auf dieser Seite",
        "fragen": {},
    },
    "en": {
        "zu_lang": "Its description has {} characters, the limit is 155", "zu_kurz": "Its title has {} characters, the minimum is 30", "doppelt": "Two pages share this title",
        "liste": "The {} addresses of this website, as the crawl found them", "rest": "and {} files: images, stylesheet, script",
        "waehlen": "Choose a query", "abfrage": "SQL query", "vorher": "characters in the crawl on 28 December", "jetzt": "characters on this page",
        "fragen": {"Was ist unsere längste Seite?": "What is our longest page?", "Welcher Title ist am kürzesten?": "Which title is the shortest?", "Worauf haben wir gewartet?": "What kept us waiting?"},
    },
}
# Die Description der alten englischen Startseite, wie sie im Crawl vom 28. Dezember steht (165 Zeichen).
ALTE_DESCRIPTION = {"de": DATA["description_startseite"],
                    "en": "Understand websites. Find technical SEO issues. Work with people and AI agents. OpenSpider brings crawling and analysis together with open data on your own computer."}

# Anordnung des Netzes: Ring = Klicktiefe. Je Pfad Winkel in Grad (0 = rechts, im Uhrzeigersinn) und Seite der
# waagerechten Beschriftung (r, l, o = darüber, u = darunter, q = darüber und rechtsbündig). 90 Grad bleibt frei, dort läuft der Faden in die Seite.
EXTERN = 396  # Fäden nach draußen enden lose, noch innerhalb der Szene.
RINGS = {0: 0, 1: 158, 2: 268, 3: 350}
LAGE = {
    "/en/": (-88, "r"), "/en/manual/": (-122, "l"), "/en/changelog/": (-109, "o"), "/en/privacy/": (-96, "o"),
    "/en/legal/": (-83, "o"), "/assets/screenshots/dashboard-en-light.webp": (-70, "o"), "/assets/screenshots/urls-en-light.webp": (-58, "r"),
    "/funktionen/": (-20, "r"), "/handbuch/ki/": (-45, "r"), "/en/features/": (-32, "r"), "/en/manual/ki/": (-30, "q"),
    "/assets/screenshots/dashboard-de-light.webp": (-52, "r"), "/assets/screenshots/urls-de-light.webp": (-4, "r"),
    "/download/": (17, "r"), "/en/download/": (24, "u"), "/assets/brand/openspider-mark.svg": (32, "r"),
    "/faq/": (47, "r"), "/en/faq/": (53, "r"), "/beta/": (70, "r"), "/en/beta/": (68, "r"), "/assets/beta-feedback.js": (79, "u"),
    "/assets/site.css?v=20261104": (109, "u"), "/neuigkeiten/": (134, "l"), "/handbuch/": (163, "l"),
    "/datenschutz/": (-170, "l"), "/impressum/": (-144, "l"),
}
ANGLES = {k: v[0] for k, v in LAGE.items()}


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


def netz(lang="de"):
    text, bilder = TEXT[lang], BILDER[lang]["knoten"]
    entries = tree()
    by_path = {e["pfad"]: e for e in entries}
    lines, rings, nodes, rules = [], [], [], []
    # Lage und Zeiten stehen in assets/netz.css statt in style-Attributen, damit eine strenge Content-Security-Policy genügt.
    rule = lambda selector, group, values: rules.append(f"{selector}:nth-child({len(group) + 1}){{{values}}}")

    def line(d, start, length, cls="", group=lines, selector=".wege path"):
        rule(selector, group, f"--t:{start};--m:{length}")
        return f'<path{cls} pathLength="1" d="{d}"/>'

    for e in entries:
        if e["von"]:
            (x1, y1), (x2, y2) = point(by_path[e["von"]]), point(e)
            lines.append(line(f"M{x1:.1f} {y1:.1f}L{x2:.1f} {y2:.1f}", e["ab"], e["dauer"]))
    # Externe Adressen: Fäden, die lose enden. Ihr Name steht bewusst nirgends.
    groups = {}
    for x in DATA["extern"]:
        groups.setdefault(x["von"], []).append(x)
    for source, group in groups.items():
        x1, y1 = point(by_path[source])
        spread = {"/neuigkeiten/": (112, 164), "/": (-129, -121), "/download/": (12, 12), "/beta/": (58, 58)}[source]
        for i, x in enumerate(group):
            a = math.radians(spread[0] + (spread[1] - spread[0]) * (i / (len(group) - 1) if len(group) > 1 else 0))
            lines.append(line(f"M{x1:.1f} {y1:.1f}L{EXTERN * math.cos(a):.1f} {EXTERN * math.sin(a):.1f}", x["ab"], x["dauer"], ' class="fort"'))
    # Ringe: Ein Bogen zwischen zwei Nachbarn erscheint, sobald beide geantwortet haben. Links schließt sich das Netz ohne Seiten.
    done = lambda e: e["ab"] + e["dauer"]
    for depth in (1, 2, 3):
        ring = sorted((ANGLES[e["pfad"]], done(e)) for e in entries if e["tiefe"] == depth)
        last = max(t for _, t in ring)
        free = [a for a in range(-180, 180, 15) if all(abs((a - b + 180) % 360 - 180) > 9 for b, _ in ring)]
        points = sorted(ring + [(a, last) for a in free])
        r = RINGS[depth]
        for (a, ta), (b, tb) in zip(points, points[1:] + [(points[0][0] + 360, points[0][1])]):
            pa, pb, pm = math.radians(a), math.radians(b), math.radians((a + b) / 2)
            sag = r * math.cos((pb - pa) / 2) - min(16, r * (pb - pa) * 0.16)
            rings.append(line(
                f"M{r * math.cos(pa):.1f} {r * math.sin(pa):.1f}Q{sag * math.cos(pm):.1f} {sag * math.sin(pm):.1f} {r * math.cos(pb):.1f} {r * math.sin(pb):.1f}",
                max(ta, tb), 60, group=rings, selector=".ringe path"))
    rows, row_of = 0, {}
    for e in entries:
        page = "title" in e
        x, y = point(e)
        side = LAGE.get(e["pfad"], (0, "o"))[1]
        cls = ("seite" if page else "datei") + f" s-{side}" + (" nah" if page and e["tiefe"] == 1 else "") + ("" if e["von"] else " wurzel")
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
            facts += f' data-title="{esc(e["title"])}" data-woerter="{number(e["woerter"], lang)}"'
            hint = []
            if e["pfad"] in DATA["befunde"]["description_zu_lang"]:
                hint.append(text["zu_lang"].format(e["description_laenge"]))
            if e["pfad"] in DATA["befunde"]["title_zu_kurz"]:
                hint.append(text["zu_kurz"].format(e["title_laenge"]))
            if any(e["pfad"] in p for p in DATA["befunde"]["title_doppelt"]):
                hint.append(text["doppelt"])
            if hint:
                facts += f' data-befund="{esc(". ".join(hint))}."'
        if e["pfad"] in bilder:
            facts += f' data-app="{esc(json.dumps(app_views(bilder[e["pfad"]]), ensure_ascii=False))}"'
        rule(".knoten li", nodes, f'--x:{x:.1f};--y:{y:.1f};--d:{e["tiefe"]};--hoch:{up};--t:{e["ab"]};--m:{e["dauer"]}')
        # Dateien, die es seit dem Crawl nicht mehr gibt, führen zur Seite, auf der sie gefunden wurden.
        gone = "title" not in e and not (SITE / e["pfad"].split("?")[0].lstrip("/")).exists()
        nodes.append(
            f'<li class="{cls}">'
            f'<a href="{esc(e["von"] if gone else e["pfad"])}" data-pfad="{esc(e["pfad"])}"{facts}><span class="pfad">{esc(name)}</span> <span class="ms">{e["dauer"]} ms</span></a></li>')
    files = sum("title" not in e for e in entries)
    return "/* Aus website/demo/openspider-de.json erzeugt (build-seiten.py), nicht von Hand ändern. */\n" + "\n".join(rules) + "\n", (
        '<svg class="faeden" viewBox="-600 -460 1200 920" aria-hidden="true" focusable="false">\n'
        f'<g class="ringe">{"".join(rings)}</g>\n<g class="wege">{"".join(lines)}</g></svg>\n'
        f'<ul class="knoten" id="knoten" aria-label="{text["liste"].format(len(entries))}">\n' + "\n".join(nodes)
        + f'\n<li class="rest">{text["rest"].format(files)}</li>\n</ul>\n')


def spinne():
    """Die Marke als Inline-SVG, mit eigenen Gruppen für Beine und Pupillen, damit sie laufen und schauen kann."""
    svg = (SITE / "assets" / "brand" / "openspider-mark.svg").read_text(encoding="utf-8")
    inner = re.search(r"<svg[^>]*>(.*)</svg>", svg, re.S)[1]
    left, right = re.findall(r'<path d="M(?:30|66) 37[^>]*/>', inner)
    inner = inner.replace(left, left.replace("<path", '<path class="bein-l"')).replace(right, right.replace("<path", '<path class="bein-r"'))
    pupils = re.search(r'<ellipse cx="38" cy="54".*?<circle cx="60"[^>]*/>', inner, re.S)[0]
    inner = inner.replace(pupils, f'<g class="pupillen">{pupils}</g>')
    return f'<svg viewBox="0 0 96 96" aria-hidden="true" focusable="false">{inner.strip()}</svg>\n'


def abfrage(lang="de"):
    """Drei Abfragen zur Wahl, umgeschaltet mit Radioknöpfen und CSS, also auch ohne JavaScript."""
    keywords = r"\b(SELECT|FROM|WHERE|ORDER BY|DESC|LIMIT|IS NOT NULL)\b"
    choice, views, text = [], [], TEXT[lang]
    for i, q in enumerate(DATA["abfragen"], 1):
        first, second = re.search(r"SELECT (.+)", q["sql"])[1].split(", ")
        value = lambda n: (f"{n:.3f}" if lang == "en" else f"{n:.3f}".replace(".", ",")) if isinstance(n, float) else number(n, lang)
        # Lange Pfade brechen nur nach einem Schrägstrich um.
        path = lambda p: "<wbr>".join(f"<span>{esc(t)}</span>" for t in re.findall(r"[^/]*/|[^/]+$", p)) if p.startswith("/") else esc(p)
        rows = "".join(f"<tr><td>{path(p)}</td><td>{value(n)}</td></tr>" for p, n in q["zeilen"])
        choice.append(f'<label><input type="radio" name="abfrage"{" checked" if i == 1 else ""}><span>{esc(text["fragen"].get(q["frage"], q["frage"]))}</span></label>')
        views.append(
            f'<div class="ansicht"><pre class="sql" tabindex="0" aria-label="{text["abfrage"]}"><code>{re.sub(keywords, r"<b>\1</b>", esc(q["sql"]))}</code></pre>'
            f'<table class="ergebnis"><thead><tr><th scope="col">{first}</th><th scope="col">{second}</th></tr></thead><tbody>{rows}</tbody></table></div>')
    return f'<fieldset class="wahl"><legend class="nur-vorlesen">{text["waehlen"]}</legend>{"".join(choice)}</fieldset>\n<div class="ansichten">{"".join(views)}</div>\n'


def description(lang, cut=False):
    text = ALTE_DESCRIPTION[lang]
    return f"{esc(text[:155])}<del>{esc(text[155:])}</del>" if cut else esc(text)


def srcset(name, widths):
    return ", ".join(f"/assets/app/{name}-{w}.webp {w}w" for w in widths)


def app_views(entry):
    """Die App-Ansichten einer Adresse (serp, hoch fürs Telefon, wo vorhanden url); netz.js setzt sie erst beim Aufklappen ein."""
    return {kind: {"srcset": srcset(v["name"], v["breiten"]), "width": v["breiten"][-1], "height": v["hoehe"], "alt": v["alt"]} for kind, v in entry.items()}


# Stellen, an denen der Faden zwischen zwei Abschnitten ankommt, in Prozent der Bildschirmbreite: (breit, schmal).
# Schmal läuft er immer links. l/r = Rand, n = Netz, z = Zelle „177“, e = Spinne am Ende, d = Säule Dezember 2026 (t: darunter), s = Dateistapel.
ANKER = {"l": (2.3, 3.6), "r": (97.7, 3.6), "n": (72, 11), "z": (94.3, 3.6), "e": (86, 86), "d": (91.9, 92), "s": (14, 3.6), "t": (91.9, 3.6)}


def bogen(von, nach):
    path = lambda a, b: f"M{a} 0V100" if a == b else f"M{a} 0C{a} 45 {b} 30 {b} 75V100"
    (a, c), (b, d) = ANKER[von], ANKER[nach]
    return ('<svg class="bogen" viewBox="0 0 100 100" preserveAspectRatio="none" aria-hidden="true" focusable="false">'
            f'<path class="breit" d="{path(a, b)}"/><path class="schmal" d="{path(c, d)}"/></svg>\n')


def picture(lang, name):
    """Ein App-Bild aus app-bilder.json, auf Wunsch mit eigenem Hochkant-Ausschnitt fürs Telefon."""
    b = BILDER[lang]["bilder"][name]
    # src ist nur die Rückfallebene, die Auswahl trifft srcset. Deshalb steht dort die kleinste Fassung.
    img = (f'<img src="/assets/app/{b["name"]}-{b["breiten"][0]}.webp" srcset="{srcset(b["name"], b["breiten"])}" sizes="{b["sizes"]}" '
           f'width="{b["breiten"][-1]}" height="{b["hoehe"]}" alt="{esc(b["alt"])}" loading="lazy" decoding="async">')
    if "handy" not in b:
        return img
    h = b["handy"]
    return (f'<picture><source media="(max-width: 599px)" srcset="/assets/app/{h["name"]}.webp" width="{h["breite"]}" height="{h["hoehe"]}">{img}</picture>')


def contact(url):
    subject, body = MAILS[url]
    href = f"mailto:{KONTAKT}?subject={quote(subject)}" + (f"&amp;body={quote(body)}" if body else "")
    return f'<a class="adresse" href="{href}">{KONTAKT}</a>\n'


def own_description(page):
    return re.search(r'<meta name="description" content="([^"]*)"', page)[1]


def fill(page, path):
    lang = re.search(r'<html lang="(de|en)"', page)[1]
    url = "/" + path.relative_to(SITE).as_posix().removesuffix("index.html")
    other = re.search(rf'<link rel="alternate" hreflang="{"en" if lang == "de" else "de"}" href="https://openspider\.de([^"]*)"', page)

    def part(name):
        text = (ROOT / "teile" / f"{name}.{lang}.html").read_text(encoding="utf-8")
        text = text.replace("{{andere}}", other[1])
        text = re.sub(rf'(<a (?:class="kopf-laden" )?href="{re.escape(url)}")', r'\1 aria-current="page"', text)
        # Unterseiten (Artikel, KI-Handbuch) markieren in der Hauptnavigation ihren Bereich.
        for area in ("/blog/", "/handbuch/", "/en/blog/", "/en/manual/"):
            if name == "kopf" and url != area and url.startswith(area):
                text = text.replace(f'<a href="{area}"', f'<a href="{area}" aria-current="true"')
        return text

    new = html.unescape(own_description(page))
    parts = {
        "kopf": lambda: part("kopf"), "fuss": lambda: part("fuss"), "netz": lambda: netz(lang)[1], "spinne": spinne, "abfrage": lambda: abfrage(lang),
        "kommandozeile": lambda: part("kommandozeile"), "kontakt": lambda: contact(url),
        "description": lambda: f'<p class="fundstueck">{description(lang, cut=True)}</p>\n',
        "vergleich": lambda: (
            f'<dl class="vergleich"><div><dt><b>{len(ALTE_DESCRIPTION[lang])}</b> {TEXT[lang]["vorher"]}</dt><dd>{description(lang, cut=True)}</dd></div>'
            f'<div><dt><b>{len(new)}</b> {TEXT[lang]["jetzt"]}</dt><dd>{esc(new)}</dd></div></dl>\n'),
    }

    def build(name):
        # bogen-<von>-<nach> zeichnet den Faden zwischen zwei Abschnitten, bild-<name> setzt ein App-Bild ein.
        if name.startswith("bogen-"):
            return bogen(*name.split("-")[1:])
        if name.startswith("bild-"):
            return picture(lang, name[5:]) + "\n"
        return parts[name]()

    return MARK.sub(lambda m: f"<!-- bau:{m[1]} -->\n{build(m[1])}<!-- /bau:{m[1]} -->", page)


def main():
    stale = []
    for path in [SITE / "assets" / "netz.css", *sorted(SITE.rglob("*.html"))]:
        old = path.read_text(encoding="utf-8") if path.exists() else ""
        new = netz()[0] if path.suffix == ".css" else fill(old, path)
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
