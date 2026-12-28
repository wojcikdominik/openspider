#!/usr/bin/env python3
"""Baut den Blog aus website/blog/{de,en}/*.md: Artikel, Übersicht, RSS-Feed je Sprache und die Einträge in der Sitemap.

Aufruf: python3 website/build-blog.py [--check], danach python3 website/build-seiten.py (setzt Kopf und Fuß ein).
Kopf jeder Datei: title, description (höchstens 155 Zeichen), date (JJJJ-MM-TT), slug;
in den englischen Dateien dazu de: der slug des deutschen Artikels. Der Text bleibt, wie er ist.
Unterstütztes Markdown: Absätze, ## und ###, Listen (- und 1.), Tabellen, Code-Blöcke, `Code`, **fett**, *kursiv*, [Links](…).
"""
import html
import re
import sys
from email.utils import format_datetime
from datetime import datetime, timezone
from pathlib import Path

ROOT = Path(__file__).resolve().parent
SITE = ROOT / "site"
URL = "https://openspider.de"
MONTHS = ["Januar", "Februar", "März", "April", "Mai", "Juni", "Juli", "August", "September", "Oktober", "November", "Dezember"]
MONTHS_EN = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"]
TEXT = {
    "de": {"pfad": "/blog/", "sprung": "Zum Inhalt", "mehr": "Weitere Artikel", "inhalt": "Inhalt", "og": "OpenSpider – Der Crawler für die Agentic Ära.", "locale": "de_DE",
           "feed": "OpenSpider Blog", "titel": "Blog | OpenSpider", "kurz": "Was wir beim Crawlen lernen",
           "description": "Was wir beim Crawlen lernen, meistens an unserer eigenen Website: Artikel über technische SEO, Crawl-Daten und KI.",
           "vorspann": 'Was wir beim Crawlen lernen, meistens an unserer eigenen Website. Auch als <a href="/blog/feed.xml">RSS-Feed</a>.'},
    "en": {"pfad": "/en/blog/", "sprung": "Skip to content", "mehr": "More articles", "inhalt": "Contents", "og": "OpenSpider – The crawler for the agentic era.", "locale": "en_GB",
           "feed": "OpenSpider Blog (English)", "titel": "Blog in English | OpenSpider", "kurz": "What we learn from crawling",
           "description": "What we learn from crawling, mostly on our own website: articles on technical SEO, crawl data and AI.",
           "vorspann": 'What we learn from crawling, mostly on our own website. Also as an <a href="/en/blog/feed.xml">RSS feed</a>.'},
}
esc = lambda s: html.escape(s, quote=False)
mark = lambda name: f"<!-- bau:{name} -->\n<!-- /bau:{name} -->\n"


def inline(text):
    codes = []
    text = re.sub(r"`([^`]+)`", lambda m: codes.append(esc(m[1])) or f"\0{len(codes) - 1}\0", text)
    text = esc(text)
    text = re.sub(r"\[([^\]]+)\]\(([^)\s]+)\)", lambda m: f'<a href="{html.escape(html.unescape(m[2]))}">{m[1]}</a>', text)
    text = re.sub(r"\*\*(.+?)\*\*", r"<strong>\1</strong>", text)
    text = re.sub(r"(?<![\w*])\*([^*\n]+)\*(?![\w*])", r"<em>\1</em>", text)
    return re.sub(r"\0(\d+)\0", lambda m: f"<code>{codes[int(m[1])]}</code>", text)


def cells(line):
    return [inline(c.strip().replace("\\|", "|")) for c in re.split(r"(?<!\\)\|", line.strip().strip("|"))]


def table(rows):
    head, data = cells(rows[0]), [cells(r) for r in rows[2:]]
    number = [all(re.fullmatch(r"[\d.,]+", r[i]) for r in data) for i in range(len(head))]
    cls = lambda i: ' class="zahl"' if number[i] else ""
    return ('<div class="tafel" tabindex="0"><table><thead><tr>' + "".join(f'<th scope="col"{cls(i)}>{c}</th>' for i, c in enumerate(head)) + "</tr></thead><tbody>"
            + "".join("<tr>" + "".join(f"<td{cls(i)}>{c}</td>" for i, c in enumerate(r)) + "</tr>" for r in data) + "</tbody></table></div>")


def anchor(text):
    for a, b in (("ä", "ae"), ("ö", "oe"), ("ü", "ue"), ("ß", "ss")):
        text = text.lower().replace(a, b)
    return re.sub(r"[^a-z0-9]+", "-", text).strip("-")


def markdown(text, name):
    out, lines, i = [], text.strip().splitlines(), 0
    while i < len(lines):
        line = lines[i]
        if line.startswith("```"):
            end = next((j for j in range(i + 1, len(lines)) if lines[j].startswith("```")), None)
            if end is None:
                sys.exit(f"{name}: Code-Block ohne Ende")
            out.append('<pre tabindex="0"><code>' + esc("\n".join(lines[i + 1:end])) + "</code></pre>")
            i = end + 1
        elif m := re.match(r"(#{2,3}) (.+)", line):
            n = len(m[1])
            out.append(f'<h{n} id="{anchor(m[2])}">{inline(m[2])}</h{n}>')
            i += 1
        elif line.startswith("|"):
            end = next((j for j in range(i, len(lines)) if not lines[j].startswith("|")), len(lines))
            out.append(table(lines[i:end]))
            i = end
        elif m := re.match(r"(- |\d+\. )", line):
            tag, items = ("ul" if m[1] == "- " else "ol"), []
            while i < len(lines) and (k := re.match(r"(?:- |\d+\. )(.+)", lines[i])):
                items.append(f"<li>{inline(k[1])}</li>")
                i += 1
            out.append(f"<{tag}>" + "".join(items) + f"</{tag}>")
        elif not line.strip():
            i += 1
        elif re.match(r"(# |#{4,}|>|!\[|<|---)", line):
            sys.exit(f"{name}: nicht unterstütztes Markdown in Zeile {i + 1}: {line[:60]}")
        else:
            end = next((j for j in range(i, len(lines)) if not lines[j].strip() or re.match(r"```|#{2,3} |\|", lines[j])), len(lines))
            out.append(f"<p>{inline(' '.join(lines[i:end]))}</p>")
            i = end
    return "\n".join(out)


def contents(text):
    return "\n".join(f'<li><a href="#{i}">{t}</a></li>' for i, t in re.findall(r'<h2 id="([^"]+)">(.*?)</h2>', text))


def article(path, lang):
    m = re.match(r"---\n(.*?)\n---\n(.*)", path.read_text(encoding="utf-8"), re.S)
    if not m:
        sys.exit(f"{path.name}: Kopf fehlt")
    a = {k.strip(): v.strip().strip('"') for k, v in (l.split(":", 1) for l in m[1].splitlines() if l.strip())}
    for key in ("title", "description", "date", "slug"):
        if not a.get(key):
            sys.exit(f"{path.name}: {key} fehlt")
    if len(a["description"]) > 155:
        sys.exit(f"{path.name}: description hat {len(a['description'])} Zeichen, höchstens 155")
    if not re.fullmatch(r"[a-z0-9-]+", a["slug"]):
        sys.exit(f"{path.name}: slug nur aus a-z, 0-9 und Bindestrichen")
    y, month, d = map(int, a["date"].split("-"))
    return a | {"text": markdown(m[2], path.name), "tag": f"{d}. {MONTHS[month - 1]} {y}" if lang == "de" else f"{d} {MONTHS_EN[month - 1]} {y}", "wann": datetime(y, month, d, 9, tzinfo=timezone.utc)}


def page(lang, path, pair, title, description, main, kind="article"):
    """pair: Pfad der Fassung in der anderen Sprache."""
    x, urls = TEXT[lang], {lang: path, "en" if lang == "de" else "de": pair}
    t, d, url = html.escape(title), html.escape(description), f"{URL}{path}"
    return f"""<!doctype html>
<html lang="{lang}">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>{t}</title>
<meta name="description" content="{d}">
<link rel="canonical" href="{url}">
<link rel="alternate" hreflang="de" href="{URL}{urls["de"]}">
<link rel="alternate" hreflang="en" href="{URL}{urls["en"]}">
<link rel="alternate" hreflang="x-default" href="{URL}{urls["de"]}">
<link rel="alternate" type="application/rss+xml" title="{x["feed"]}" href="{x["pfad"]}feed.xml">
<link rel="preload" href="/assets/schrift/inter-4.1.woff2" as="font" type="font/woff2" crossorigin>
<link rel="stylesheet" href="/assets/openspider.css?v=202612286">
<link rel="stylesheet" href="/assets/seiten.css?v=202612286">
<meta property="og:type" content="{kind}">
<meta property="og:site_name" content="OpenSpider">
<meta property="og:title" content="{t}">
<meta property="og:description" content="{d}">
<meta property="og:url" content="{url}">
<meta property="og:locale" content="{x["locale"]}">
<meta property="og:image" content="{URL}/assets/og.png">
<meta property="og:image:width" content="1200">
<meta property="og:image:height" content="630">
<meta property="og:image:alt" content="{x["og"]}">
<meta name="twitter:card" content="summary_large_image">
<meta name="twitter:title" content="{t}">
<meta name="twitter:description" content="{d}">
<meta name="twitter:image" content="{URL}/assets/og.png">
<meta name="twitter:image:alt" content="OpenSpider logo">
<link rel="icon" type="image/svg+xml" href="/assets/favicon.svg">
<link rel="icon" type="image/png" sizes="32x32" href="/assets/favicon-32.png">
<link rel="apple-touch-icon" sizes="180x180" href="/assets/apple-touch-icon.png">
<script src="/assets/inhalt.js?v=202612286" defer></script>
</head>
<body>
<a class="sprung" href="#main">{x["sprung"]}</a>
{mark("kopf")}<main id="main" tabindex="-1" class="lese">
{main}
</main>
{mark("fuss")}</body>
</html>
"""


def listing(lang, articles, level):
    return '<ul class="artikel-liste">\n' + "\n".join(
        f'<li><h{level}><a href="{TEXT[lang]["pfad"]}{a["slug"]}/">{esc(a["title"])}</a></h{level}><p>{esc(a["description"])}</p>'
        f'<time datetime="{a["date"]}">{a["tag"]}</time></li>' for a in articles) + "\n</ul>"


def keep_parts(text, target):
    """Was build-seiten.py zwischen die Marken gesetzt hat, bleibt stehen, damit --check beider Skripte zugleich grün ist."""
    if target.exists():
        for m in re.finditer(r"<!-- bau:([\w-]+) -->\n.*?<!-- /bau:\1 -->\n", target.read_text(encoding="utf-8"), re.S):
            text = text.replace(mark(m[1]), m[0])
    return text


def main():
    blog, out = {}, {}
    for lang in TEXT:
        blog[lang] = sorted((article(p, lang) for p in sorted((ROOT / "blog" / lang).glob("*.md"))), key=lambda a: (a["date"], a["slug"]), reverse=True)
    pairs = {a.get("de"): a["slug"] for a in blog["en"]}
    if set(pairs) != {a["slug"] for a in blog["de"]}:
        sys.exit("Zu jedem deutschen Artikel gehört genau ein englischer (de: <slug>)")
    # Beide Sprachen in derselben Reihenfolge.
    order = [a["slug"] for a in blog["de"]]
    blog["en"].sort(key=lambda a: order.index(a["de"]))
    urls = []
    for lang, x in TEXT.items():
        articles, home, other = blog[lang], x["pfad"], TEXT["en" if lang == "de" else "de"]["pfad"]
        for a in articles:
            path, pair = f"{home}{a['slug']}/", f"{other}{pairs[a['slug']] if lang == 'de' else a['de']}/"
            urls.append((path, *((path, pair) if lang == "de" else (pair, path))))
            others = [b for b in articles if b is not a][:2]
            more = f'\n<aside class="weiterlesen" aria-label="{x["mehr"]}">\n{listing(lang, others, 2)}\n</aside>' if others else ""
            out[SITE / path.strip("/") / "index.html"] = page(lang, path, pair, f"{a['title']} | OpenSpider", a["description"], (
                f'<article>\n<header class="lese-kopf">\n<p class="zurueck"><a href="{home}">Blog</a>, <time datetime="{a["date"]}">{a["tag"]}</time></p>\n<h1>{esc(a["title"])}</h1>\n</header>\n'
                f'<div class="nachschlagen">\n<nav class="inhalt" aria-label="{x["inhalt"]}"><ul>\n{contents(a["text"])}\n</ul></nav>\n<div class="prosa">\n{a["text"]}\n</div>\n</div>\n</article>{more}'))
        urls.append((home, "/blog/", "/en/blog/"))
        out[SITE / home.strip("/") / "index.html"] = page(lang, home, other, x["titel"], x["description"], (
            f'<div class="lese-kopf">\n<h1>Blog</h1>\n<p class="gross">{x["vorspann"]}</p>\n</div>\n' + listing(lang, articles, 2)), "website")
        items = "".join(
            f"<item><title>{esc(a['title'])}</title><link>{URL}{home}{a['slug']}/</link><guid>{URL}{home}{a['slug']}/</guid>"
            f"<pubDate>{format_datetime(a['wann'])}</pubDate><description>{esc(a['description'])}</description></item>\n" for a in articles)
        out[SITE / home.strip("/") / "feed.xml"] = (
            '<?xml version="1.0" encoding="UTF-8"?>\n<rss version="2.0" xmlns:atom="http://www.w3.org/2005/Atom"><channel>\n'
            f'<title>{x["feed"]}</title><link>{URL}{home}</link><description>{x["kurz"]}</description><language>{lang}</language>\n'
            f'<atom:link href="{URL}{home}feed.xml" rel="self" type="application/rss+xml"/>\n{items}</channel></rss>\n')
    sitemap = SITE / "sitemap.xml"
    text = re.sub(r"<url><loc>[^<]*/blog/[^<]*</loc>.*?</url>\n", "", sitemap.read_text(encoding="utf-8"))
    entries = "".join(f'<url><loc>{URL}{u}</loc><xhtml:link rel="alternate" hreflang="de" href="{URL}{de}"/><xhtml:link rel="alternate" hreflang="en" href="{URL}{en}"/></url>\n' for u, de, en in urls)
    out[sitemap] = text.replace("</urlset>", entries + "</urlset>")
    known = {p for p in out if p.name == "index.html"}
    stale = [f"überzählig: {p.relative_to(SITE)}" for home in TEXT.values() for p in (SITE / home["pfad"].strip("/")).rglob("index.html") if p not in known]
    for target, new in out.items():
        new = keep_parts(new, target)
        if target.exists() and target.read_text(encoding="utf-8") == new:
            continue
        if "--check" in sys.argv[1:]:
            stale.append(str(target.relative_to(SITE)))
            continue
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_text(new, encoding="utf-8")
        print(f"geschrieben: {target.relative_to(SITE)}")
    if stale:
        sys.exit("veraltet (python3 website/build-blog.py ausführen): " + ", ".join(stale))


if __name__ == "__main__":
    main()
