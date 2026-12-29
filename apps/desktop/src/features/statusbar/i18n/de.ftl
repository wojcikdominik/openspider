status-mode = Modus: { $mode }
status-idle = Bereit
status-running = Läuft
status-finishing = Crawl wird abgeschlossen
status-finishing-locked = Alle Abrufe sind beendet, OpenSpider schreibt nur noch den Abschluss in die Crawl-Datei. Es gibt nichts mehr anzuhalten.
status-paused = Pausiert
status-paused-merging = Pausiert – Datei wird zusammengeführt
status-stopped-merging = Gestoppt – Datei wird zusammengeführt
status-completed = Fertig
status-incomplete = Unterbrochen
status-failed = Fehlgeschlagen
status-analysis = Analyse läuft
status-limit = Grenze erreicht
status-throttled = Gedrosselt
status-throttled-tooltip = { $count ->
    [one] Der Server hat Anfragen abgewiesen oder um Wartezeit gebeten (Statuscode 429 oder 503); OpenSpider wartet deshalb zwischen den Anfragen an diesen Host und wird von selbst wieder schneller, sobald der Host normal antwortet. Betroffener Host: { $hosts }
   *[other] Die Server haben Anfragen abgewiesen oder um Wartezeit gebeten (Statuscode 429 oder 503); OpenSpider wartet deshalb zwischen den Anfragen an diese Hosts und wird von selbst wieder schneller, sobald die Hosts normal antworten. Betroffene Hosts: { $hosts }
}
status-rate = Aktuell: { $value } URL/s
status-average = Durchschnitt: { $value } URL/s
status-count = Erledigt { $done } von { $total } ({ $percent } %)
status-queued = Verbleibend: { $value }
status-eta = Restzeit: { $value }
status-threads = Arbeits-Threads: { $value }
status-memory = Speicher: { $used } / { $limit }
status-memory-warning = Arbeitsspeicher knapp
status-memory-paused = Wegen Arbeitsspeicher pausiert
status-file = Crawl-Datei: { $value }
status-mcp-off = MCP: aus
status-mcp-ready = MCP: bereit (Port { $port })
status-mcp-client = MCP: verbunden ({ $count } Client)
status-mcp-clients = MCP: verbunden ({ $count } Clients)
status-details = Statistik
status-elapsed = Verstrichen: { $value }
status-response = Mittlere Antwortzeit: { $value } s
status-end-reason = Abschlussgrund: { $value }
status-step-link_score = Link-Score
status-step-canonicals = Kanonisierungen
status-mcp-settings = MCP-Einstellungen

u35-card-count = { $done } / { $total } URLs
u35-card-rate = { $value } URLs/s
u35-card-elapsed = Laufzeit: { $value }
u35-card-eta = Restzeit: { $value }
status-sitemap-relative = relative Sitemap-Angabe ohne Start-URL: { $entry }
status-sitemap-invalid = ungültige Sitemap-Angabe: { $entry }
