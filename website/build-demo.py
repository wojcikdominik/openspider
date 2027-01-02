#!/usr/bin/env python3
"""Erzeugt website/demo/openspider-de.json aus einer Crawl-Datei von openspider.de.

Aufruf: python3 website/build-demo.py <crawl.ospider>
Danach: python3 website/build-seiten.py (setzt die Daten in die Seiten ein).

Die Datei wird nur gelesen. Voraussetzung ist gespeicherter Quelltext (page_html, zstd) und das Programm `zstd` im PATH.
Die JSON-Datei nennt nur Adressen von openspider.de; externe Adressen stehen dort ohne Namen, nur mit Fundstelle und Zeit.

Woher eine Adresse bekannt ist, steht in `discovery_edges`. Fehlt der Inhalt dort (bereinigte Kopien), wird der Weg aus dem
gespeicherten Quelltext hergeleitet: Quelle ist die zuerst beantwortete Seite, die auf die Adresse verweist. Das Skript bricht
ab, wenn die so gefundene Klicktiefe von der gespeicherten abweicht.
"""
import html
import json
import re
import sqlite3
import subprocess
import sys
from datetime import datetime
from pathlib import Path
from urllib.parse import urldefrag, urljoin

ORIGIN = "https://openspider.de"
TARGET = Path(__file__).resolve().parent / "demo" / "openspider-de.json"
QUERIES = {
    "Was ist unsere längste Seite?": "SELECT address, word_count\nFROM q_urls\nWHERE is_internal = 1\nORDER BY word_count DESC\nLIMIT 5;",
    "Welcher Title ist am kürzesten?": "SELECT title_1, length(title_1)\nFROM q_urls\nWHERE title_1 IS NOT NULL\nORDER BY length(title_1)\nLIMIT 5;",
    "Worauf haben wir gewartet?": "SELECT address, response_time\nFROM q_urls\nWHERE is_internal = 1\nORDER BY response_time DESC\nLIMIT 5;",
}
TITLE_MIN, DESCRIPTION_MAX = 30, 155  # Standardgrenzen von OpenSpider


def ms(iso):
    return round(datetime.fromisoformat(iso.replace("Z", "+00:00")).timestamp() * 1000)


def sources(db, urls):
    """Adresse -> Adresse der Seite, auf der sie gefunden wurde."""
    by_id = {r["id"]: r["url"] for r in urls.values()}
    edges = db.execute("SELECT target_id, source_id FROM discovery_edges ORDER BY seq").fetchall()
    if edges:
        found = {}
        for e in edges:
            if e["source_id"]:
                found.setdefault(by_id[e["target_id"]], by_id[e["source_id"]])
        return found
    found = {}
    pages = [r for r in urls.values() if r["is_internal"] and r["content_class"] == "HTML"]
    for page in sorted(pages, key=lambda r: ms(r["crawl_timestamp"]) + r["response_time_ms"]):
        row = db.execute("SELECT body, compression FROM page_html WHERE url_id = ?", (page["id"],)).fetchone()
        body = row["body"]
        if row["compression"] == "zstd" or body[:4] == b"\x28\xb5\x2f\xfd":
            body = subprocess.run(["zstd", "-dc"], input=body, capture_output=True, check=True).stdout
        for tag in re.finditer(r"<(?:a|link|img|script|source)\b([^>]*)>", body.decode("utf-8")):
            for ref in re.finditer(r'(?:href|src|srcset)="([^"]*)"', tag[1]):
                target = urldefrag(urljoin(page["url"], html.unescape(ref[1])))[0]
                if target in urls and target != page["url"] and urls[target]["crawl_depth"]:
                    found.setdefault(target, page["url"])
    return found


def main():
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    db = sqlite3.connect(Path(sys.argv[1]).resolve().as_uri() + "?immutable=1", uri=True)
    db.row_factory = sqlite3.Row
    meta = dict(db.execute("SELECT key, value FROM crawl_meta"))
    if meta["start_url"] != ORIGIN + "/":
        sys.exit(f"Start-Adresse ist {meta['start_url']}, erwartet {ORIGIN}/")
    urls = {r["url"]: r for r in db.execute("SELECT * FROM urls")}
    start = ms(meta["started_at"])
    found = sources(db, urls)
    path = lambda url: url[len(ORIGIN):]
    own, external = [], []
    for r in sorted((r for r in urls.values() if r["in_tables"]), key=lambda r: r["id"]):
        source = found.get(r["url"])
        if r["crawl_depth"] and (not source or urls[source]["crawl_depth"] + 1 != r["crawl_depth"]):
            sys.exit(f"Entdeckungsweg passt nicht zur Klicktiefe: {r['address']}")
        entry = {"von": path(source) if source else None, "ab": ms(r["crawl_timestamp"]) - start, "dauer": r["response_time_ms"]}
        if not r["is_internal"]:
            external.append(entry)
            continue
        entry = {"pfad": path(r["address"]), "tiefe": r["crawl_depth"], "status": r["status_code"], **entry}
        if r["content_class"] == "HTML":
            entry.update(title=r["title_1"], woerter=r["word_count"], title_laenge=r["title_1_len"], description_laenge=r["meta_desc_1_len"])
        own.append(entry)
    header = lambda name: {r[0] for r in db.execute("SELECT url_id FROM http_headers WHERE lower(name) = ? AND direction = 'response'", (name,))}
    csp = header("content-security-policy")
    pages = [e for e in own if "title" in e]
    titles = {}
    for e in pages:
        titles.setdefault(e["title"].casefold(), []).append(e["pfad"])
    data = {
        "gecrawlt": meta["started_at"],
        "dauer": ms(meta["ended_at"]) - start,
        "adressen": own,
        "extern": external,
        "befunde": {
            "description_zu_lang": [e["pfad"] for e in pages if e["description_laenge"] > DESCRIPTION_MAX],
            "title_zu_kurz": [e["pfad"] for e in pages if e["title_laenge"] < TITLE_MIN],
            "title_doppelt": [p for p in titles.values() if len(p) > 1],
            "ohne_csp": sum(1 for r in urls.values() if r["in_tables"] and r["is_internal"] and r["id"] not in csp),
        },
        "description_startseite": urls[ORIGIN + "/"]["meta_desc_1"],
        "abfragen": [
            {"frage": q, "sql": sql, "zeilen": [[r[0].removeprefix(ORIGIN), r[1]] for r in db.execute(sql)]} for q, sql in QUERIES.items()
        ],
    }
    TARGET.parent.mkdir(exist_ok=True)
    TARGET.write_text(json.dumps(data, ensure_ascii=False, indent=1) + "\n", encoding="utf-8")
    print(f"geschrieben: {TARGET.name}: {len(own)} eigene und {len(external)} externe Adressen, {data['dauer']} ms")


if __name__ == "__main__":
    main()
