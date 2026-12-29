# Seite Geschwindigkeit (M2-U13)
config-speed-desc = Die Thread-Anzahl wirkt sofort, auch während der Crawl läuft. Alle übrigen Geschwindigkeitseinstellungen brauchen eine Pause.
config-sec-speed-parallel = Parallele Abrufe
config-sec-speed-rate = Abrufrate
config-f-speed-threads = Max. Threads
config-f-speed-max-per-host = Max. gleichzeitige Verbindungen pro Host
config-f-speed-connections-per-host = Verbindungen pro Host
config-e-speed-connections-per-host-auto = Automatisch (so viele wie Threads, höchstens 6)
config-hint-connections-per-host = Getrennte TCP-Verbindungen je Host. Unter HTTP/1.1 trägt eine Verbindung eine Anfrage zur Zeit.
config-f-speed-auto = Thread-Anzahl automatisch anpassen
config-f-speed-max-urls-per-sec = Max. URLs pro Sekunde
config-f-speed-adaptive-throttle = Bei Überlastung des Servers automatisch drosseln
config-hint-rate = Dezimalzahlen sind erlaubt, z. B. 0,5 für eine Anfrage alle 2 Sekunden.
config-unlimited-rate = Nicht begrenzt
config-threads-high = { $threads } Threads belasten den Server stark. Bitte sicherstellen, dass die Website das verträgt.
config-sec-speed-unresponsive = Nicht antwortende Hosts
config-f-speed-unresponsive-enabled = Host pausieren, wenn er nicht mehr antwortet
config-hint-unresponsive-enabled = Die URLs des Hosts warten dann, statt als „keine Antwort“ gespeichert zu werden. Andere Hosts laufen weiter.
config-f-speed-unresponsive-after-s = Zeit ohne Antwort (Sekunden)
config-f-speed-unresponsive-min-failures = Mindestzahl Fehlschläge in Folge
config-f-speed-unresponsive-auto-resume = Automatisch prüfen und fortsetzen
config-f-speed-unresponsive-probe-interval-s = Erste Prüfung nach (Sekunden)
config-hint-unresponsive-probe-interval = Der Abstand verdoppelt sich nach jeder erfolglosen Prüfung, höchstens auf 600 Sekunden.
config-f-speed-unresponsive-max-pause-min = Höchstdauer der Pause (Minuten)
config-hint-unresponsive-max-pause = Danach gibt der Crawl den Host auf und speichert seine wartenden URLs als „keine Antwort“. 0 = unbegrenzt.
