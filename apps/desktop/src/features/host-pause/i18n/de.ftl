## Host-Pause bei Nichtantwort (CRAWL-149)
status-waiting-hosts = Pausiert – keine Antwort
host-pause-next = Host pausiert: { $host } antwortet nicht (seit { $since }, nächste Prüfung in { $next } s)
host-pause-checking = Host pausiert: { $host } antwortet nicht (seit { $since }, wird gerade geprüft)
host-pause-manual = Host pausiert: { $host } antwortet nicht (seit { $since }, keine automatische Prüfung)
host-pause-count = { $count } Hosts pausiert
host-pause-banner = { $host } antwortet nicht. { $count ->
    [one] 1 URL wartet.
   *[other] { $count } URLs warten.
}
host-pause-banner-many = { $count } Hosts antworten nicht. Ihre URLs warten.
host-pause-banner-all = Der Crawl ruht, bis wieder ein Host antwortet.
host-pause-menu = Pausierte Hosts
host-pause-check = Jetzt prüfen
host-pause-resume = Fortsetzen
host-pause-giveUp = Host aufgeben
host-pause-check-host = Jetzt prüfen: { $host }
host-pause-resume-host = Fortsetzen: { $host }
host-pause-giveUp-host = Host aufgeben: { $host }
err-crawl-not-running = Der Crawl läuft nicht mehr.
