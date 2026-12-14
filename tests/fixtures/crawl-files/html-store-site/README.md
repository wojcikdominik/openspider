# Crawl-Dateien älterer Versionen mit gespeichertem Quelltext (06 OUT-276)

Kleine Testsite für die Fixtures `../schema-v5-html.ospider` und `../schema-v6-html.ospider`. Beide Dateien sind echte
Crawls veröffentlichter Versionen (keine synthetischen Datenbanken) mit „HTML speichern“ und „HTTP-Header“; sie belegen,
dass Quelltexte und Header älterer Versionen nach der Migration auf Schema 7 über `q_page_html` und
`q_response_headers` lesbar sind. Ihre zstd-Frames nennen die Inhaltsgröße nicht im Frame-Kopf (so schrieben die
Versionen bis 1.1.x), `body_bytes` und `truncated` sind nach der Migration `NULL`.

| Datei | Programm | Schema |
| --- | --- | --- |
| `schema-v5-html.ospider` | `openspider 1.0.0-beta.1 (952f314c0b, macos-aarch64)` | 5 |
| `schema-v6-html.ospider` | `openspider 1.1.1 (Build 4292, 8fa23db86e, macos-aarch64)` | 6 |

Erzeugung (14.12.2026, je mit eigenem leeren `OPENSPIDER_HOME` und `OPENSPIDER_SECRET_STORE=memory`):

```sh
python3 -m http.server 18765 --bind 127.0.0.1        # in diesem Verzeichnis
openspider --crawl http://html.test/ --resolve "*.test=127.0.0.1:18765" \
  --set extraction.store_html=true --set extraction.http_headers=true --set threads=1 --set robots.retries=0
```

Herkunft der Programme: Keines wurde für diese Fixture gebaut oder heruntergeladen. Verwendet wurden zwei schon
vorhandene Stände auf dem Entwickler-Mac (macOS, arm64): 1.1.1 aus der installierten App (`OpenSpider.app`, Binary
`Contents/MacOS/openspider`), 1.0.0-beta.1 aus dem bereits vorliegenden Installationsabbild
`OpenSpider_1.0.0-beta.1_aarch64.dmg`, schreibgeschützt eingehängt (Binary `OpenSpider.app/Contents/MacOS/openspider` im
Abbild) und danach wieder ausgehängt. Beide Crawls und der `http.server` liefen auf demselben Mac, nur auf
`127.0.0.1`; der Server wurde danach beendet.

Danach `PRAGMA wal_checkpoint(TRUNCATE)` mit Python-`sqlite3`, damit die Datei ohne `-wal` vollständig ist; sonst
unverändert. Inhalt: drei HTML-Seiten (`/`, `/about.html` in UTF-8, `/latin1.html` mit `<meta charset="iso-8859-1">`,
gelesen als `windows-1252`) und die 404-Antwort für `/robots.txt`. Die gespeicherten Bodys sind byte-gleich mit den
Dateien hier (`/` = `index.html`). Keine Geheimnisse, keine Anmeldung.
