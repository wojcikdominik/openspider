#!/usr/bin/env python3
"""Beispielleser der stabilen Leseschnittstelle einer OpenSpider-Crawl-Datei (OUT-233, OUT-234, OUT-276, OUT-277) und der Belege
von Musterdeckel und Fallenwächter (CRAWL-153).

Der Leser benutzt die Python-Standardbibliothek (sqlite3, hashlib) und keinen OpenSpider-Code: Er öffnet die Datei
mit `mode=ro` (bei schreibgeschütztem Verzeichnis mit `immutable=1`), prüft `format` und `read_api_version` im Manifest,
liest alle `q_`-Sichten, filtert und sortiert auf jeder Spalte und gleicht `config_sha256` mit einer eigenen SHA-256-
Berechnung über `q_config.osconfig` ab.

Lesesichten für Quelltext und Antwort-Header (OUT-276): Enthält `q_manifest` den Schlüssel `html_stored`, gibt es
`q_page_html` und `q_response_headers`; fehlt er (ältere, nicht migrierte Datei), meldet der Leser das und liest den
Rest. Für jeden `body` prüft er ohne zstd-Bibliothek den Frame-Kopf (Kennzahl, keine Wörterbuch-Kennung, Inhaltsgröße
gleich `body_bytes`). Dekomprimiert wird mit `compression.zstd` (Python ab 3.14) oder dem Paket `zstandard`, je Zeile
einzeln, ohne Wörterbuch, im Strom mit Obergrenze (`--max-body-bytes`); ohne zstd-Bibliothek entfällt nur dieser
Schritt (mit `OPENSPIDER_REQUIRE_ZSTD` ist das ein Fehler).

Lesesichten für robots.txt und Sitemap-Dateien (OUT-277): `q_robots_files` und `q_sitemaps` haben keinen eigenen
Manifest-Schlüssel; der Leser erkennt sie an ihren Zeilen in `q_columns`. Fehlen sie (ältere, nicht migrierte Datei),
meldet er das und liest den Rest. Ebenso `q_trap_evidence` (CRAWL-153): `detail` ist ein JSON-Objekt, `examples` eine
JSON-Liste mit höchstens fünf Adressen, und `trap_patterns` im Manifest passt zur Sicht.

Aufruf:  read_api_smoke.py <datei.ospider> [--immutable] [--repeat N] [--json] [--expect-body ADRESSE=DATEI ...]

Ausgang:  0 = alles gelesen, 1 = Prüfung fehlgeschlagen, 2 = Aufruf falsch, 3 = unbekannte Version der Leseschnittstelle.
Mit `--repeat N` liest der Leser die Datei N-mal hintereinander (für den Lauf neben einem Crawl: kein Sperrfehler, der
Leser blockiert den Schreiber nicht).
"""

import argparse
import hashlib
import json
import os
import sqlite3
import sys
import time
from pathlib import Path
from urllib.parse import quote

SUPPORTED_READ_API_VERSION = "1"
VIEWS = ["q_manifest", "q_config", "q_urls", "q_links", "q_sitemap_urls", "q_columns"]
# OUT-276: vorhanden, wenn das Manifest den Schlüssel `html_stored` nennt.
RAW_VIEWS = ["q_page_html", "q_response_headers"]
# OUT-277: vorhanden, wenn `q_columns` sie beschreibt.
SITE_FILE_VIEWS = ["q_robots_files", "q_sitemaps"]
# CRAWL-153: vorhanden, wenn `q_columns` sie beschreibt.
TRAP_VIEW = "q_trap_evidence"
TRAP_SIGNALS = ["cap", "repeat", "depth", "params", "content", "level"]
SITEMAP_URL_COLUMNS = ["sitemap_id", "loc_raw", "changefreq", "priority"]
MAX_ROBOTS_BYTES = 500 * 1024
# Typregel: INTEGER, REAL, TEXT; BLOB genau für diese eine Spalte.
BLOB_COLUMN = ("q_page_html", "body")
ZSTD_MAGIC = 0xFD2FB528
DEFAULT_MAX_BODY_BYTES = 64 * 1024 * 1024
MANIFEST_KEYS = [
    "format", "manifest_version", "read_api_version", "schema_version", "openspider_version", "last_writer_version",
    "writer_kind", "crawl_id", "name", "project", "mode", "start_url", "list_source", "started_at", "ended_at", "state",
    "end_reason", "completeness", "user_agent", "config_sha256", "urls_total", "urls_crawled", "analysis_state",
]


class UnknownReadApiVersion(Exception):
    """Die Datei nennt eine Hauptversion der Leseschnittstelle, die dieser Leser nicht kennt."""


class CheckFailed(Exception):
    """Eine Prüfung ist fehlgeschlagen."""


def open_readonly(path: Path, immutable: bool) -> sqlite3.Connection:
    """Öffnet die Datei nur lesend, ohne OpenSpider-Kollationen oder -Funktionen."""
    uri = "file:" + quote(str(path.resolve())) + ("?mode=ro&immutable=1" if immutable else "?mode=ro")
    conn = sqlite3.connect(uri, uri=True, timeout=5.0)
    conn.row_factory = sqlite3.Row
    return conn


def read_manifest(conn: sqlite3.Connection) -> dict:
    """Liest das Manifest und prüft Format und Hauptversion der Leseschnittstelle."""
    try:
        rows = conn.execute("SELECT key, value FROM q_manifest").fetchall()
    except sqlite3.Error as e:
        raise CheckFailed(f"q_manifest nicht lesbar (keine OpenSpider-Crawl-Datei mit Leseschnittstelle?): {e}")
    manifest = {r["key"]: r["value"] for r in rows}
    if manifest.get("format") != "ospider":
        raise CheckFailed(f"keine OpenSpider-Crawl-Datei (format = {manifest.get('format')!r})")
    version = manifest.get("read_api_version")
    if version != SUPPORTED_READ_API_VERSION:
        raise UnknownReadApiVersion(f"unbekannte Version der Leseschnittstelle: {version}")
    missing = [k for k in MANIFEST_KEYS if k not in manifest]
    if missing:
        raise CheckFailed(f"Manifest ohne Schlüssel: {missing}")
    return manifest


def columns_of(conn: sqlite3.Connection, view: str) -> list:
    return [r["name"] for r in conn.execute(f"PRAGMA table_info({view})").fetchall()]


def type_allowed(view: str, col: str, sql_type: str) -> bool:
    if (view, col) == BLOB_COLUMN:
        return sql_type == "BLOB"
    return sql_type in ("INTEGER", "REAL", "TEXT")


def check_views(conn: sqlite3.Connection, views: list) -> dict:
    """Liest jede Sicht, filtert und sortiert auf jeder Spalte; prüft die Selbstbeschreibung `q_columns`."""
    described = {(r["view"], r["column"]): (r["type"], r["description"])
                 for r in conn.execute('SELECT "view", "column", type, description FROM q_columns').fetchall()}
    counts = {}
    for view in views:
        cols = columns_of(conn, view)
        if not cols:
            raise CheckFailed(f"Sicht {view} fehlt")
        counts[view] = conn.execute(f"SELECT COUNT(*) FROM {view}").fetchone()[0]
        for col in cols:
            info = described.get((view, col))
            if info is None:
                raise CheckFailed(f"q_columns beschreibt {view}.{col} nicht")
            sql_type, description = info
            if not type_allowed(view, col, sql_type) or not (description or "").strip():
                raise CheckFailed(f"q_columns: {view}.{col} ohne Typ oder Beschreibung")
            q = f'"{col}"'
            # Sortieren (auf- und absteigend) und Filtern: reines Standard-SQLite, keine eigene Kollation nötig.
            conn.execute(f"SELECT {q} FROM {view} ORDER BY {q} LIMIT 200").fetchall()
            conn.execute(f"SELECT {q} FROM {view} ORDER BY {q} DESC LIMIT 200").fetchall()
            conn.execute(f"SELECT COUNT(*) FROM {view} WHERE {q} IS NOT NULL").fetchone()
            if sql_type == "TEXT":
                conn.execute(f"SELECT COUNT(*) FROM {view} WHERE {q} LIKE ?", ("%a%",)).fetchone()
    for (view, col) in described:
        if view in views and col not in columns_of(conn, view):
            raise CheckFailed(f"q_columns beschreibt eine Spalte, die es nicht gibt: {view}.{col}")
    return counts


def check_config_hash(conn: sqlite3.Connection, manifest: dict) -> None:
    """`config_sha256` ist der SHA-256 (hex) der eingebetteten .osconfig – mit eigener Berechnung geprüft."""
    row = conn.execute("SELECT osconfig FROM q_config").fetchone()
    if row is None:
        raise CheckFailed("q_config ist leer")
    own = hashlib.sha256(row["osconfig"].encode("utf-8")).hexdigest()
    if own != manifest["config_sha256"]:
        raise CheckFailed(f"config_sha256 stimmt nicht: Datei {manifest['config_sha256']}, berechnet {own}")


def check_no_secrets(conn: sqlite3.Connection, views: list) -> None:
    """Keine Zugangsdaten in den Sichtausgaben (Volltextsuche wie OUT-230).

    Nur über die Sichten mit OpenSpider-eigenen Werten: Quelltext und Header-Werte (OUT-276) und die robots.txt (OUT-277)
    fremder Websites dürfen beliebigen Text enthalten."""
    needles = ["refresh_token", "access_token", "client_secret", "bearer ", "password =", "api_key =", "-----begin"]
    for view in views:
        for row in conn.execute(f"SELECT * FROM {view}"):
            text = " ".join(str(v) for v in tuple(row) if isinstance(v, (str, int, float))).lower()
            for n in needles:
                if n in text:
                    raise CheckFailed(f"{view}: enthält {n!r}")


def zstd_library():
    """`(Name, Funktion(frame, obergrenze) -> bytes)` der verfügbaren zstd-Bibliothek oder `None`."""
    try:
        from compression import zstd  # Python ab 3.14

        def decode(frame: bytes, limit: int) -> bytes:
            out = zstd.ZstdDecompressor().decompress(frame, max_length=limit + 1)
            if len(out) > limit:
                raise CheckFailed(f"Body größer als die Obergrenze {limit}")
            return out
        return "compression.zstd", decode
    except ImportError:
        pass
    try:
        import io
        import zstandard

        def decode(frame: bytes, limit: int) -> bytes:
            with zstandard.ZstdDecompressor().stream_reader(io.BytesIO(frame)) as reader:
                out = reader.read(limit + 1)
            if len(out) > limit:
                raise CheckFailed(f"Body größer als die Obergrenze {limit}")
            return out
        return "zstandard", decode
    except ImportError:
        return None


def frame_header(frame: bytes):
    """Prüft den Kopf eines zstd-Frames ohne Bibliothek (RFC 8878, 3.1.1); gibt die Inhaltsgröße oder `None` zurück."""
    if len(frame) < 6 or int.from_bytes(frame[:4], "little") != ZSTD_MAGIC:
        raise CheckFailed("body ist kein zstd-Frame")
    fhd = frame[4]
    if fhd & 0x03:
        raise CheckFailed("zstd-Frame mit Wörterbuch-Kennung")
    single_segment = bool(fhd & 0x20)
    at = 5 + (0 if single_segment else 1)
    size_len = {0: 1 if single_segment else 0, 1: 2, 2: 4, 3: 8}[fhd >> 6]
    if size_len == 0:
        return None
    value = int.from_bytes(frame[at:at + size_len], "little")
    return value + 256 if size_len == 2 else value


def check_page_html(conn: sqlite3.Connection, max_body_bytes: int, expect: dict) -> dict:
    """Prüft jede Zeile von `q_page_html`; dekomprimiert, wenn eine zstd-Bibliothek da ist."""
    lib = zstd_library()
    if lib is None and (expect or os.environ.get("OPENSPIDER_REQUIRE_ZSTD")):
        raise CheckFailed("keine zstd-Bibliothek (compression.zstd ab Python 3.14 oder Paket zstandard)")
    frames = decoded = 0
    found = set()
    for row in conn.execute(
            "SELECT address, compression, body_bytes, truncated, body FROM q_page_html ORDER BY url_id"):
        address, compression, body_bytes, body = row["address"], row["compression"], row["body_bytes"], row["body"]
        if not isinstance(body, bytes):
            raise CheckFailed(f"{address}: body ist kein BLOB")
        if row["truncated"] not in (None, 0, 1):
            raise CheckFailed(f"{address}: truncated = {row['truncated']!r}")
        if body_bytes is not None and body_bytes > max_body_bytes:
            continue  # Obergrenze schon vor dem Dekomprimieren geprüft
        if compression == "none":
            data = body
        elif compression == "zstd":
            size = frame_header(body)
            frames += 1
            if body_bytes is not None and size != body_bytes:
                raise CheckFailed(f"{address}: Inhaltsgröße im Frame-Kopf {size}, body_bytes {body_bytes}")
            if lib is None:
                continue
            data = lib[1](body, max_body_bytes)
            decoded += 1
        else:
            raise CheckFailed(f"{address}: unbekannte Kompression {compression!r}")
        if body_bytes is not None and len(data) != body_bytes:
            raise CheckFailed(f"{address}: {len(data)} Byte dekomprimiert, body_bytes {body_bytes}")
        if address in expect:
            if data != expect[address]:
                raise CheckFailed(f"{address}: Body weicht von der erwarteten Datei ab")
            found.add(address)
    missing = sorted(set(expect) - found)
    if missing:
        raise CheckFailed(f"kein Body für {missing}")
    return {"zstd": lib[0] if lib else None, "frames": frames, "decoded": decoded}


def check_response_headers(conn: sqlite3.Connection) -> None:
    for row in conn.execute("SELECT address, name FROM q_response_headers"):
        if row["name"] != row["name"].lower() or row["name"] in ("set-cookie", "set-cookie2"):
            raise CheckFailed(f"{row['address']}: Header-Name {row['name']!r}")


def has_site_file_views(conn: sqlite3.Connection) -> bool:
    """Ob die Datei `q_robots_files` und `q_sitemaps` hat (OUT-277), erkannt an der Selbstbeschreibung."""
    described = {r["view"] for r in conn.execute('SELECT DISTINCT "view" FROM q_columns')}
    return all(v in described for v in SITE_FILE_VIEWS)


def check_site_files(conn: sqlite3.Connection) -> dict:
    """Prüft `q_robots_files`, `q_sitemaps` und die neuen Spalten von `q_sitemap_urls`; zählt je Ergebnis bzw. Art."""
    missing = [c for c in SITEMAP_URL_COLUMNS if c not in columns_of(conn, "q_sitemap_urls")]
    if missing:
        raise CheckFailed(f"q_sitemap_urls ohne Spalten: {missing}")
    robots, kinds, redirected = {}, {}, 0
    for row in conn.execute("SELECT origin, fetch_status, status_code, body FROM q_robots_files ORDER BY origin"):
        status, body = row["fetch_status"], row["body"]
        if row["status_code"] == 0:
            raise CheckFailed(f"{row['origin']}: status_code 0 statt NULL")
        if status == "ok" and body is None:
            raise CheckFailed(f"{row['origin']}: robots.txt ok, aber ohne body")
        # Ungültige Bytes sind durch U+FFFD (3 Byte) ersetzt, deshalb zählt die Grenze hier Zeichen.
        if body is not None and len(body) > MAX_ROBOTS_BYTES:
            raise CheckFailed(f"{row['origin']}: body größer als 500 KiB")
        robots[status] = robots.get(status, 0) + 1
    for row in conn.execute("SELECT sitemap_url, final_url, kind FROM q_sitemaps ORDER BY sitemap_id"):
        kinds[row["kind"]] = kinds.get(row["kind"], 0) + 1
        redirected += row["final_url"] is not None and row["final_url"] != row["sitemap_url"]
    orphans = conn.execute("SELECT COUNT(*) FROM q_sitemap_urls WHERE sitemap_id NOT IN "
                           "(SELECT sitemap_id FROM q_sitemaps)").fetchone()[0]
    if orphans:
        raise CheckFailed(f"q_sitemap_urls: {orphans} Einträge ohne Sitemap in q_sitemaps")
    return {"robots": robots, "sitemaps": kinds, "redirected": redirected}


def has_trap_evidence(conn: sqlite3.Connection) -> bool:
    """Ob die Datei `q_trap_evidence` hat (CRAWL-153), erkannt an der Selbstbeschreibung."""
    return conn.execute('SELECT COUNT(*) FROM q_columns WHERE "view" = ?', (TRAP_VIEW,)).fetchone()[0] > 0


def check_trap_evidence(conn: sqlite3.Connection, manifest: dict) -> dict:
    """Prüft `q_trap_evidence` und zählt die Belege je Signal."""
    signals, braked = {}, set()
    for row in conn.execute(f"SELECT * FROM {TRAP_VIEW} ORDER BY signal, pattern"):
        name = f"{row['signal']} {row['pattern']}"
        if row["signal"] not in TRAP_SIGNALS or row["braked"] != int(row["signal"] != "level"):
            raise CheckFailed(f"{name}: signal oder braked unbekannt")
        examples = json.loads(row["examples"])
        if not isinstance(json.loads(row["detail"]), dict) or not isinstance(examples, list) or len(examples) > 5:
            raise CheckFailed(f"{name}: detail oder examples nicht in der beschriebenen Form")
        signals[row["signal"]] = signals.get(row["signal"], 0) + 1
        if row["braked"]:
            braked.add(row["pattern"])
    if manifest.get("trap_patterns") not in (None, str(len(braked))):
        raise CheckFailed(f"trap_patterns = {manifest['trap_patterns']}, in der Sicht {len(braked)}")
    return signals


def read_once(path: Path, immutable: bool, max_body_bytes: int = DEFAULT_MAX_BODY_BYTES,
              expect: dict = None) -> dict:
    conn = open_readonly(path, immutable)
    try:
        manifest = read_manifest(conn)
        raw_views = "html_stored" in manifest
        site_files = has_site_file_views(conn)
        trap = has_trap_evidence(conn)
        counts = check_views(conn, VIEWS + (RAW_VIEWS if raw_views else []) + (SITE_FILE_VIEWS if site_files else [])
                             + ([TRAP_VIEW] if trap else []))
        check_config_hash(conn, manifest)
        check_no_secrets(conn, VIEWS + (["q_sitemaps"] if site_files else []))
        result = {"manifest": manifest, "rows": counts, "raw_views": raw_views, "site_file_views": site_files}
        if site_files:
            result["site_files"] = check_site_files(conn)
        if trap:
            result["trap_evidence"] = check_trap_evidence(conn, manifest)
        if raw_views:
            result["page_html"] = check_page_html(conn, max_body_bytes, expect or {})
            check_response_headers(conn)
        elif expect:
            raise CheckFailed("q_page_html fehlt (Datei einer älteren Version, Manifest ohne html_stored)")
        return result
    finally:
        conn.close()


def main(argv: list) -> int:
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("file", type=Path)
    ap.add_argument("--immutable", action="store_true", help="mit immutable=1 öffnen (schreibgeschütztes Verzeichnis)")
    ap.add_argument("--repeat", type=int, default=1, help="so oft hintereinander lesen (Lauf neben einem Crawl)")
    ap.add_argument("--pause-ms", type=int, default=50, help="Pause zwischen zwei Durchläufen")
    ap.add_argument("--json", action="store_true", help="Ergebnis als JSON ausgeben")
    ap.add_argument("--max-body-bytes", type=int, default=DEFAULT_MAX_BODY_BYTES,
                    help="Obergrenze für einen dekomprimierten Quelltext")
    ap.add_argument("--expect-body", action="append", default=[], metavar="ADRESSE=DATEI",
                    help="dekomprimierten Quelltext der Adresse mit der Datei vergleichen")
    try:
        args = ap.parse_args(argv)
    except SystemExit:
        return 2
    if not args.file.is_file():
        print(f"Datei nicht gefunden: {args.file}", file=sys.stderr)
        return 2
    expect = {}
    for item in args.expect_body:
        address, sep, name = item.partition("=")
        if not sep or not Path(name).is_file():
            print(f"--expect-body ADRESSE=DATEI erwartet: {item}", file=sys.stderr)
            return 2
        expect[address] = Path(name).read_bytes()
    result = None
    try:
        for i in range(max(1, args.repeat)):
            result = read_once(args.file, args.immutable, args.max_body_bytes, expect)
            if i + 1 < args.repeat:
                time.sleep(args.pause_ms / 1000.0)
    except UnknownReadApiVersion as e:
        print(str(e), file=sys.stderr)
        return 3
    except (CheckFailed, sqlite3.Error) as e:
        print(f"Prüfung fehlgeschlagen: {e}", file=sys.stderr)
        return 1
    m = result["manifest"]
    if args.json:
        print(json.dumps(result, sort_keys=True))
    else:
        rows = ", ".join(f"{v}={n}" for v, n in result["rows"].items())
        print(f"ok: {args.file.name} (schema {m['schema_version']}, read_api {m['read_api_version']}, "
              f"{m['completeness']}, urls {m['urls_total']}); {rows}")
        if not result["raw_views"]:
            print("hinweis: q_page_html und q_response_headers fehlen (Manifest ohne html_stored, ältere Datei)")
        else:
            p = result["page_html"]
            print(f"page_html: {p['frames']} Frames geprüft, {p['decoded']} dekomprimiert (zstd: {p['zstd'] or 'keine'})")
        if not result["site_file_views"]:
            print("hinweis: q_robots_files und q_sitemaps fehlen (nicht in q_columns, ältere Datei)")
        else:
            s = result["site_files"]
            print(f"site_files: robots.txt {s['robots']}, Sitemaps {s['sitemaps']}, {s['redirected']} weitergeleitet")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
