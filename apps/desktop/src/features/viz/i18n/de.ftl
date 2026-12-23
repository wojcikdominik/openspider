## Visualisierungen (M2-U24)
viz-kind-crawlTree = Crawl-Baum
viz-kind-crawlGraph = Kraftgerichteter Crawl-Graph
viz-kind-directoryTree = Verzeichnisbaum
viz-kind-anchorWords = Wortwolke eingehender Ankertexte
viz-pick-kind = Art der Visualisierung
viz-data-changed = Daten geändert
viz-refresh = Aktualisieren
viz-provenance-missing = Diese Crawl-Datei enthält nicht, wo jede URL zuerst gefunden wurde. Die Struktur wird stattdessen aus den Links abgeleitet.
viz-sidebar-label = Einstellungen der Visualisierung
viz-trail-start = Start-URL
viz-trail-label = Wurzelpfad
viz-loading = Wird geladen …
viz-truncated = Knotenbudget erreicht: { $count } Knoten angezeigt
viz-node-count = { $count } Knoten
viz-canvas-label = { $kind } mit { $count } Knoten. Mit dem Suchfeld eine URL finden; Plus und Minus zoomen, Pfeiltasten verschieben.
viz-hidden-children = { $count } Unterseiten ausgeblendet (gesamt { $total } Nachfahren)

viz-menu-label = Knotenaktionen
viz-menu-show-in-table = In Tabelle zeigen
viz-menu-explore = Teilbaum öffnen
viz-menu-focus = Als Wurzel setzen
viz-menu-release = Fixierung lösen
viz-menu-reset-view = Ansicht zurücksetzen
viz-reason-path-node = Dieser Knoten ist ein Verzeichnis ohne gecrawlte URL.
viz-reason-nothing-hidden = Keine ausgeblendeten Unterseiten.
viz-confirm-title = Zu viele Unterseiten
viz-confirm-body = Dieser Knoten würde { $count } Unterseiten hinzufügen und das Knotenbudget um mehr als 1.000 Knoten überschreiten. Stattdessen als Wurzel setzen?

viz-section-search = Suche
viz-search-label = URL suchen
viz-search-placeholder = Teil der Adresse
viz-search-clear = Suche leeren
viz-search-prev = Vorheriger Treffer
viz-search-next = Nächster Treffer
viz-search-count = { $index } von { $total }
viz-search-none = Keine Treffer

viz-section-nodes = Knoten und Linien
viz-orientation = Ausrichtung
viz-orientation-lr = Links nach rechts
viz-orientation-tb = Oben nach unten
viz-expand-depth = Aufklappen bis Tiefe
viz-expand-apply = Anwenden
viz-level-gap = Abstand der Ebenen (px)
viz-node-gap = Abstand der Knoten (px)
viz-label-mode = Beschriftung
viz-label-path = Pfad
viz-label-url = Volle URL
viz-r0 = Basisradius (px)
viz-falloff = Abnahme je Ebene
viz-allow-overlap = Überlappung erlauben
viz-repulsion = Abstoßungsstärke
viz-spring = Federlänge (px)
viz-label-zoom = Beschriftung ab Zoomstufe
viz-seed = Zufallsstartwert
viz-pause = Simulation pausieren
viz-resume = Simulation fortsetzen
viz-layout-idle = Layout nicht gestartet
viz-layout-running = Layout läuft ({ $steps } Schritte)
viz-layout-paused = Layout pausiert ({ $steps } Schritte)
viz-layout-done = Layout fertig ({ $steps } Schritte)
viz-line-width = Linienbreite (px)
viz-include-non-html = Nicht-HTML-URLs einbeziehen
viz-include-non-indexable = Nicht indexierbare Seiten einbeziehen

viz-section-colors = Farbe und Größe
viz-color-mode = Färben nach
viz-color-indexability = Indexierbarkeit
viz-color-statusClass = Klasse des Antwortcodes
viz-color-segment = Segment
viz-color-metric = Metrik-Verlauf
viz-palette = Farbschema
viz-palette-standard = Standard
viz-palette-colorblind = Farbfehlsichtigkeitstauglich
viz-metric = Skalierungsmetrik
viz-metric-unavailable = Keine Daten für diese Metrik (API nicht verbunden)
viz-size-by-metric = Knotengröße nach Metrik skalieren
viz-min-radius = Min. Radius (px)
viz-max-radius = Max. Radius (px)

viz-section-budget = Knotenbudget
viz-budget = Höchstzahl Knoten
viz-budget-warning = Mehr als 10.000 Knoten können Zeichnen und Bedienung der Ansicht verlangsamen.

viz-section-legend = Legende
viz-legend-indexable = Indexierbar
viz-legend-non-indexable = Nicht indexierbar
viz-legend-status-2xx = 2xx Erfolg
viz-legend-status-3xx = 3xx Weiterleitung
viz-legend-status-4xx = 4xx Clientfehler
viz-legend-status-5xx = 5xx Serverfehler
viz-legend-status-none = Keine Antwort
viz-legend-no-segment = Kein Segment
viz-legend-capped = Unterseiten ausgeblendet (Badge = Anzahl)
viz-legend-path = Verzeichnis ohne gecrawlte URL
viz-legend-missing = Kein Wert für die Metrik
viz-legend-min = Min. { $value }
viz-legend-max = Max. { $value }
viz-legend-size = Größe: { $metric } (Fläche wächst mit dem Wert; { $max } = { $rmax } px, kleinste { $rmin } px)
viz-legend-depth = Größe und Helligkeit nehmen mit der Klicktiefe ab.

viz-section-export = Export
viz-export-svg = SVG
viz-export-png = PNG { $factor }×
viz-export-csv = Knoten und Kanten exportieren (CSV)
viz-export-csv-dir = Zielordner
viz-export-csv-choose = Ordner für nodes.csv und edges.csv auswählen
viz-export-csv-collapsed = Zuerst alle Knoten aufklappen: Der CSV-Export enthält genau die für diese Ansicht gelieferten Knoten.
viz-export-running = Wird exportiert …
viz-export-done = nodes.csv und edges.csv in { $path } gespeichert
viz-export-failed = Der Export ist fehlgeschlagen.

viz-section-words = Wortwolke
viz-words-unit = Einheit
viz-words-phrase = Ganze Phrase
viz-words-word = Einzelnes Wort
viz-words-stopwords = Stoppwörter entfernen
viz-words-nofollow = Nofollow-Links einbeziehen
viz-words-max = Höchstzahl Begriffe
viz-section-terms = Begriffe
viz-word-label = { $term }: { $count } Links. Diese eingehenden Links in der Tabelle zeigen.

notice-viz-data-changed = Die Crawl-Daten einer Visualisierung haben sich geändert.
notice-viz-provenance-missing = Diese Crawl-Datei enthält nicht, wo jede URL zuerst gefunden wurde.
notice-viz-stopwords-unavailable = Für „{ $language }“ gibt es keine Stoppwortliste.
err-viz-snapshot-closed = Diese Visualisierung ist nicht mehr verfügbar. Bitte aus dem Hauptfenster neu öffnen.
err-viz-kind = Diese Art der Visualisierung ist nicht verfügbar.
err-viz-main-crawl-changed = Das Hauptfenster zeigt inzwischen einen anderen Crawl.

## Visualisierungen (M3-V02)
viz-kind-directoryGraph = Kraftgerichteter Verzeichnisgraph
viz-kind-crawlGraph3d = 3D-Crawl-Graph
viz-kind-directoryGraph3d = 3D-Verzeichnisgraph
viz-kind-bodyWords = Wortwolke des Body-Texts
viz-menu-links-inlinks = Inlinks zeigen
viz-menu-links-childInlinks = Inlinks auf Kinder zeigen
viz-menu-links-outlinks = Outlinks zeigen
viz-menu-links-childOutlinks = Outlinks von Kindern zeigen
viz-menu-links-reset = Zurücksetzen
viz-reason-no-children = Dieser Knoten hat keine Kindknoten.
viz-reason-no-links = Es sind keine Links eingeblendet.
viz-section-links = Links eines Knotens
viz-links-nofollow = nofollow-Links einbeziehen
viz-links-nav-footer = Navigations- und Footer-Links ausschließen
viz-links-none = Rechtsklick auf einen Knoten blendet seine Inlinks oder Outlinks ein.
viz-links-shown = { $mode }: { $shown } Links
viz-links-partial = { $mode }: { $shown } von { $total } Links (die übrigen Seiten sind in dieser Ansicht nicht dargestellt)
viz-legend-inlink = Eingehender Link (Inlink)
viz-legend-outlink = Ausgehender Link (Outlink)
viz-budget-3d = Knotengrenze
viz-3d-no-webgl = Diese Ansicht braucht WebGL 2, das hier nicht verfügbar ist. Bitte den 2D-Graphen verwenden oder den Grafiktreiber aktualisieren.
viz-canvas-3d-label = { $kind } mit { $count } Knoten. Ziehen dreht, Mausrad zoomt, Ziehen mit rechter Maustaste verschiebt; Pfeiltasten drehen, Plus und Minus zoomen.
viz-words-min-length = Mindestlänge eines Worts
viz-body-word-label = { $term }: { $count }-mal
err-viz-html-not-stored = Für diese URL ist kein HTML gespeichert.

## Visualisierungen – Optik (M3-V02)
viz-auto-rotate = Im Leerlauf langsam drehen
viz-legend-compact = Farblegende
viz-legend-segment-n = Segment { $n }
viz-legend-low = Niedrig
viz-legend-high = Hoch
viz-legend-path-short = Verzeichnis
viz-word-tip = { $term }: { $count }
viz-3d-context-lost = Der Grafikkontext ging verloren und wird wiederhergestellt …

## Content-Cluster (INTEG-186, INTEG-188, INTEG-189, UI-101)
viz-kind-contentCluster = Content-Cluster
cluster-canvas = Content-Cluster mit { $count } Seiten. Bild ab und Bild auf wechseln den Punkt, Umschalt+F10 öffnet das Menü dazu. Plus und Minus zoomen, Pfeiltasten verschieben.
cluster-section-data = Daten
cluster-segment = Segment
cluster-segment-all = Alle Seiten
cluster-settings-open = Einstellungen …
cluster-settings = Einstellungen des Cluster-Diagramms
cluster-apply = Neu berechnen
cluster-sample = Größe der Stichprobe ({ $min } bis { $max } Seiten)
cluster-projection = Projektion
cluster-preset = Voreinstellung
cluster-preset-local = Lokal: kleine, dichte Gruppen
cluster-preset-balanced = Ausgewogen
cluster-preset-global = Global: Überblick über die ganze Website
cluster-preset-custom = Benutzerdefiniert
cluster-n-neighbors = Nachbarn je Seite (n_neighbors)
cluster-min-dist = Mindestabstand (min_dist)
cluster-perplexity = Perplexität (perplexity)
cluster-clustering = Clusterverfahren
cluster-clustering-kmeans = k-means (auf den Vektoren)
cluster-clustering-hdbscan = Dichtebasiert, HDBSCAN (auf der Projektion)
cluster-hdbscan-hint = Andere Projektion, andere Cluster
cluster-k-automatic = Zahl der Cluster automatisch wählen
cluster-k = Zahl der Cluster (k)
cluster-min-size = Mindestgröße eines Clusters
cluster-seed = Zufallsstartwert (gleicher Wert, gleiches Bild)
cluster-name = Cluster { $id }
cluster-noise = Ausreißer
cluster-legend-hint = Klick blendet einen Cluster aus oder ein. Mit gedrückter Alt- oder Optionstaste bleibt nur dieser sichtbar.
cluster-color-cluster = Cluster
cluster-menu = Aktionen zur Seite
cluster-links-inlinks = Inlinks zeigen
cluster-links-outlinks = Outlinks zeigen
cluster-links-inlinksWithinCluster = Inlinks aus demselben Cluster zeigen
cluster-section-links = Links einer Seite
cluster-links-reset = Links ausblenden
cluster-links-none = Rechtsklick auf einen Punkt zeigt die internen Links der Seite.
cluster-links-none-within = Keine Inlinks aus demselben Cluster
cluster-links-shown = { $mode }: { $shown }
cluster-links-outside = { $count ->
    [one] Eine weitere Seite ist nicht im Diagramm.
   *[other] { $count } weitere Seiten sind nicht im Diagramm.
}
cluster-export-hint = SVG und PNG zeigen den Ausschnitt ohne ausgeblendete Cluster. Die CSV enthält immer alle Punkte.
cluster-running = Diagramm wird berechnet
cluster-progress = Diagramm wird berechnet: { $percent } %
cluster-cancel = Abbrechen
cluster-cancelled = Berechnung abgebrochen.
cluster-again = Erneut berechnen
cluster-count = { $count ->
    [one] 1 Seite
   *[other] { $count } Seiten
}
cluster-point = { $address } · { $cluster }
cluster-empty = Für diese Auswahl gibt es keine Seiten mit aktuellem Vektor. Starte im Hauptfenster „Embeddings berechnen“ oder wähle ein anderes Segment.
cluster-missing-vectors = Berechne zuerst im Hauptfenster die Embeddings: Tab „Content“, Schaltfläche „Embeddings berechnen“.
cluster-missing-setting = Schalte die Funktion im Hauptfenster in der Crawl-Konfiguration unter KI ein.
cluster-notice-sampled = Das Diagramm zeigt eine zufällige Stichprobe: { $shown } von { $total } Seiten. Die Größe steht in den Einstellungen.
cluster-notice-perplexityLimited = Perplexität von { $from } auf { $to } begrenzt, weil es nur wenige Seiten gibt.
cluster-notice-neighborsLimited = Nachbarn je Seite von { $from } auf { $to } begrenzt, weil es nur wenige Seiten gibt.
cluster-notice-clustersLimited = Zahl der Cluster von { $from } auf { $to } begrenzt: So viele verschiedene Vektoren gibt es.
cluster-notice-noClusters = Keine Gruppe ist dicht genug. Wähle eine kleinere Mindestgröße oder k-means.
err-viz-cluster-range = Der Wert von { $field } muss zwischen { $min } und { $max } liegen.
