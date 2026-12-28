#!/usr/bin/env python3
"""Erzeugt die Changelog-Seiten der Website aus docs/release/notes/<Version>.md und trägt die aktuelle Version ein.

Aufruf: python3 website/build-changelog.py [--check]
Quellen: docs/release/notes/ (eine Quelle für App, GitHub-Release und Website),
website/changelog/releases.json (veröffentlichte Versionen mit Datum, neueste zuerst) und
website/changelog/en/<Version>.md für Versionen, deren Notes nur deutsch vorliegen und
website/changelog/anrede.json: Die Website sagt du, die Notes sagen Sie; die Liste nennt je Version die Stellen, die sich dafür ändern.
Alle übrigen Seiten nennen die aktuelle stabile Version nur in <span data-release="version">…</span> und ihr Datum nur in
<time data-release="date" datetime="…">…</time>; das Skript füllt beide mit der höchsten stabilen Version aus releases.json.
--check schreibt nichts und endet mit 1, wenn die Seiten nicht zum Stand der Notes passen.
"""
import html
import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
NOTES = ROOT / "docs" / "release" / "notes"
EXTRA = ROOT / "website" / "changelog"
SITE = ROOT / "website" / "site"
REPO = "https://github.com/wojcikdominik/openspider"
MONTHS = {
    "de": ["Januar", "Februar", "März", "April", "Mai", "Juni", "Juli", "August", "September", "Oktober", "November", "Dezember"],
    "en": ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"],
}
PAGES = {
    "de": {
        "path": "neuigkeiten", "other": "en/changelog", "title": "Neuigkeiten und Changelog | OpenSpider",
        "description": "Was sich in OpenSpider geändert hat: alle veröffentlichten Versionen mit neuen Funktionen und Korrekturen, die neueste zuerst.",
        "h1": "Neuigkeiten", "lead": "Alle veröffentlichten Versionen, die neueste zuerst. Wer OpenSpider installiert hat, bekommt neue Versionen in der App angeboten.",
        "release": "Dateien auf GitHub", "locale": "de_DE", "alt_locale": "en_GB",
        "og_alt": "OpenSpider – Der Crawler für die Agentic Ära.",
        "skip": "Zum Inhalt", "end": "Welche hast du?",
        "end_text": 'Das steht in der App unter Hilfe → „Über OpenSpider“. Die neueste gibt es immer auf der <a href="/download/">Download-Seite</a>.',
    },
    "en": {
        "path": "en/changelog", "other": "neuigkeiten", "title": "What's new and changelog | OpenSpider",
        "description": "What has changed in OpenSpider: every published version with new features and fixes, newest first.",
        "h1": "What's new", "lead": "Every published version, newest first. If you have OpenSpider installed, the app offers new versions to you.",
        "release": "Files on GitHub", "locale": "en_GB", "alt_locale": "de_DE",
        "og_alt": "OpenSpider – The crawler for the agentic era.",
        "skip": "Skip to content", "end": "Which one do you have?",
        "end_text": 'The app tells you under Help → “About OpenSpider”. The latest one is always on the <a href="/en/download/">download page</a>.',
    },
}


def informal(version, text):
    """Ändert nur die Anrede, nach der Liste in anrede.json. Passt eine Stelle nicht mehr zu den Notes, bricht der Bau ab."""
    for formal, casual in json.loads((EXTRA / "anrede.json").read_text(encoding="utf-8")).get(version, []):
        if formal not in text:
            sys.exit(f"{version}: „{formal}“ aus website/changelog/anrede.json steht nicht in den Notes")
        text = text.replace(formal, casual)
    # Am Satzanfang kann „Sie“ ein Ding meinen, mitten im Satz und als „Ihr…“ ist es eine Anrede.
    for hit in re.findall(r"[^\s.:;–(]+ (?:Sie|Ihnen|Ihre?[mnrs]?)\b[^.;]{0,30}", text):
        print(f"{version}: Anrede „{hit}“ fehlt in website/changelog/anrede.json", file=sys.stderr)
    return text


def split_languages(version):
    """Liefert {'de': text, 'en': text}. Der Kurzblock für den Update-Dialog entfällt."""
    text = (NOTES / f"{version}.md").read_text(encoding="utf-8")
    text = re.sub(r"<!-- update -->.*?<!-- /update -->", "", text, flags=re.S)
    parts = re.split(r"^### Deutsch\s*$", text, maxsplit=1, flags=re.M)
    if len(parts) == 2:
        return {"en": parts[0], "de": informal(version, parts[1])}
    extra = EXTRA / "en" / f"{version}.md"
    if not extra.exists():
        sys.exit(f"{version}: Notes nur deutsch und {extra.relative_to(ROOT)} fehlt")
    return {"de": informal(version, text), "en": extra.read_text(encoding="utf-8")}


def inline(text):
    out = html.escape(text, quote=False)
    out = re.sub(r"`([^`]+)`", r"<code>\1</code>", out)
    return re.sub(r"https://openspider\.de(/[^\s<]*?)(?=[.,;)]?(\s|$))", r'<a href="\1">openspider.de\1</a>', out)


def item(text):
    # Kurzes Stichwort vor dem ersten Doppelpunkt hervorheben, damit sich die Liste überfliegen lässt.
    head, sep, rest = text.partition(": ")
    if sep and len(head) <= 48 and "`" not in head:
        return f"<li><strong>{inline(head)}:</strong> {inline(rest)}</li>"
    return f"<li>{inline(text)}</li>"


def body(text):
    out, items = [], []
    for line in [l.strip() for l in text.splitlines()] + [""]:
        if line.startswith("- "):
            items.append(item(line[2:]))
            continue
        if items:
            out.append("<ul>" + "".join(items) + "</ul>")
            items = []
        if line:
            out.append(f"<p>{inline(line)}</p>")
    return "".join(out)


def date_text(iso, lang):
    y, m, d = (int(p) for p in iso.split("-"))
    return f"{d}. {MONTHS['de'][m - 1]} {y}" if lang == "de" else f"{d} {MONTHS['en'][m - 1]} {y}"


def latest_stable(releases):
    stable = [r for r in releases if re.fullmatch(r"\d+\.\d+\.\d+", r["version"])]
    return max(stable, key=lambda r: tuple(int(p) for p in r["version"].split(".")))


def fill_release(text, release):
    """Setzt Version und Datum in alle Elemente mit data-release."""
    lang = re.search(r'<html lang="(de|en)"', text).group(1)
    text = re.sub(r'(<span data-release="version">)[^<]*(</span>)', lambda m: m[1] + release["version"] + m[2], text)
    return re.sub(
        r'<time data-release="date"[^>]*>[^<]*</time>',
        f'<time data-release="date" datetime="{release["date"]}">{date_text(release["date"], lang)}</time>',
        text,
    )


OPEN = 3  # so viele Versionen stehen offen, ältere klappen mit <details> auf (inhalt.js öffnet sie bei Sprungmarken)


def section(release, lang, closed):
    p, v = PAGES[lang], release["version"]
    time = f'<time datetime="{release["date"]}">{date_text(release["date"], lang)}</time>'
    files = f'<p><a href="{REPO}/releases/tag/v{v}">{p["release"]}</a></p>'
    text = f'<div class="prosa">{body(release[lang])}</div>'
    if closed:
        inner = f"<details><summary><h2>{v}</h2>{time}</summary>\n<div class=\"alt\">{files}\n{text}</div></details>"
    else:
        inner = f"<div><h2>{v}</h2><p>{time}</p>{files}</div>\n{text}"
    return f'<section id="v{v.replace(".", "-")}">{inner}</section>'


def page(lang, releases):
    """Jede Version ist ein Knoten am Faden. Kopf, Fuß und Faden setzt build-seiten.py ein."""
    p = PAGES[lang]
    url = f"https://openspider.de/{p['path']}/"
    alt = {"de": "https://openspider.de/neuigkeiten/", "en": "https://openspider.de/en/changelog/"}
    mark = lambda name: f"<!-- bau:{name} -->\n<!-- /bau:{name} -->\n"
    recent = "\n".join(section(r, lang, False) for r in releases[:OPEN])
    older = "\n".join(section(r, lang, True) for r in releases[OPEN:])
    meta, title = html.escape(p["description"]), html.escape(p["title"])
    text = f"""<!doctype html>
<html lang="{lang}">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>{title}</title>
<meta name="description" content="{meta}">
<link rel="canonical" href="{url}">
<link rel="alternate" hreflang="de" href="{alt['de']}">
<link rel="alternate" hreflang="en" href="{alt['en']}">
<link rel="alternate" hreflang="x-default" href="{alt['de']}">
<link rel="preload" href="/assets/schrift/inter-4.1.woff2" as="font" type="font/woff2" crossorigin>
<link rel="stylesheet" href="/assets/openspider.css?v=202612287">
<link rel="stylesheet" href="/assets/seiten.css?v=202612287">
<meta property="og:type" content="website">
<meta property="og:site_name" content="OpenSpider">
<meta property="og:title" content="{title}">
<meta property="og:description" content="{meta}">
<meta property="og:url" content="{url}">
<meta property="og:locale" content="{p['locale']}">
<meta property="og:locale:alternate" content="{p['alt_locale']}">
<meta property="og:image" content="https://openspider.de/assets/og.png">
<meta property="og:image:width" content="1200">
<meta property="og:image:height" content="630">
<meta property="og:image:alt" content="{p['og_alt']}">
<meta name="twitter:card" content="summary_large_image">
<meta name="twitter:title" content="{title}">
<meta name="twitter:description" content="{meta}">
<meta name="twitter:image" content="https://openspider.de/assets/og.png">
<meta name="twitter:image:alt" content="OpenSpider logo">
<link rel="icon" type="image/svg+xml" href="/assets/favicon.svg">
<link rel="icon" type="image/png" sizes="32x32" href="/assets/favicon-32.png">
<link rel="apple-touch-icon" sizes="180x180" href="/assets/apple-touch-icon.png">
<script src="/assets/faden.js?v=202612287" defer></script>
<script src="/assets/inhalt.js?v=202612287" defer></script>
</head>
<body>
<a class="sprung" href="#main">{p['skip']}</a>
{mark("kopf")}<main id="main" tabindex="-1" class="lese">
<div class="lese-kopf">
<h1>{p['h1']}</h1>
<p class="gross">{p['lead']}</p>
</div>
<div class="teil versionen"><div class="am-faden">
{recent}
<div class="aeltere">
{older}
</div>
</div></div>
<section class="teil schluss" aria-labelledby="version-titel">
{mark("bogen-l-e")}<div class="abseilen" aria-hidden="true">
{mark("spinne")}</div>
<h2 id="version-titel">{p['end']}</h2>
<p class="gross">{p['end_text']}</p>
</section>
</main>
{mark("fuss")}</body>
</html>
"""
    # Was build-seiten.py zwischen die Marken gesetzt hat, bleibt stehen, damit --check beider Skripte zugleich grün ist.
    target = SITE.joinpath(*p["path"].split("/"), "index.html")
    if target.exists():
        for m in re.finditer(r"<!-- bau:([\w-]+) -->\n.*?<!-- /bau:\1 -->\n", target.read_text(encoding="utf-8"), re.S):
            text = text.replace(mark(m[1]), m[0])
    return text


def main():
    check = "--check" in sys.argv[1:]
    releases = json.loads((EXTRA / "releases.json").read_text(encoding="utf-8"))["releases"]
    for r in releases:
        r.update(split_languages(r["version"]))
    targets = {SITE.joinpath(*p["path"].split("/"), "index.html"): page(lang, releases) for lang, p in PAGES.items()}
    current = latest_stable(releases)
    for target in sorted(SITE.rglob("*.html")):
        if target not in targets:
            targets[target] = fill_release(target.read_text(encoding="utf-8"), current)
    stale = []
    for target, text in targets.items():
        if target.exists() and target.read_text(encoding="utf-8") == text:
            continue
        if check:
            stale.append(str(target.relative_to(ROOT)))
            continue
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_text(text, encoding="utf-8")
        print(f"geschrieben: {target.relative_to(ROOT)}")
    if stale:
        sys.exit("veraltet (python3 website/build-changelog.py ausführen): " + ", ".join(stale))


if __name__ == "__main__":
    main()
