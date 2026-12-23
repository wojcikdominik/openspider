ai-suggestions-title = KI-Vorschläge
ai-suggestions-review-region = KI-Vorschläge prüfen
ai-suggestions-review-title = Vorschläge prüfen
ai-suggestions-collapse = Einklappen
ai-suggestions-expand = Ausklappen
ai-suggestions-select-row = Wählen Sie eine URL in der Tabelle, um ihre Vorschläge zu prüfen.
ai-suggestions-loading = Vorschläge werden geladen …
ai-suggestions-none = Für dieses Element gibt es noch keine Vorschläge.
ai-suggestions-element = Seitenelement
ai-suggestions-element-title = Seitentitel
ai-suggestions-element-meta_description = Meta-Beschreibung
ai-suggestions-status = Status
ai-suggestions-provisional = vorläufig
ai-suggestions-review = Prüfstatus
ai-suggestions-review-open = Offen
ai-suggestions-review-accepted = Übernommen
ai-suggestions-review-edited = Bearbeitet
ai-suggestions-review-rejected = Abgelehnt
ai-suggestions-current = Aktueller Wert
ai-suggestions-empty = (leer)
ai-suggestions-accepted-value = Übernommener Wert
ai-suggestions-edited-violations = Gespeichert mit Verstößen
ai-suggestions-candidates = Kandidaten
ai-suggestions-candidate-n = Kandidat { $n }
ai-suggestions-metrics = { $length } Zeichen · { $px } px
ai-suggestions-valid = gültig
ai-suggestions-invalid = ungültig
ai-suggestions-edit-field = Bearbeiteter Text
ai-suggestions-accept = Übernehmen
ai-suggestions-edit = Bearbeiten
ai-suggestions-save-edit = Bearbeitet übernehmen
ai-suggestions-cancel-edit = Bearbeitung verwerfen
ai-suggestions-reject = Ablehnen
ai-suggestions-reset = Zurücksetzen
ai-suggestions-not-accepted = Kein gültiger Kandidat – bearbeitet übernehmen ist möglich.
ai-suggestions-bulk = Kandidat 1 für { $count } markierte URLs übernehmen
ai-suggestions-bulk-result = { $accepted } übernommen, { $skipped } ohne gültigen Vorschlag (bleiben offen).
ai-suggestions-serp = SERP-Vorschau des gewählten Kandidaten
ai-suggestions-serp-metrics = { $px } von { $max } px · gekürzt: { $truncated }
ai-suggestions-yes = ja
ai-suggestions-no = nein
ai-suggestions-tooltip-output-limit = Ausgabegrenze erreicht – max_tokens erhöhen oder Reasoning-Stufe senken (KI › Modellwahl)
ai-suggestions-violation-length-max = mehr als { $limit } Zeichen
ai-suggestions-violation-length-min = weniger als { $limit } Zeichen
ai-suggestions-violation-pixel_width-max = breiter als { $limit } px
ai-suggestions-violation-pixel_width-min = schmaler als { $limit } px
ai-suggestions-violation-empty = leer
ai-suggestions-violation-placeholder = unaufgelöster Platzhalter
ai-suggestions-violation-line_break = Zeilenumbruch
ai-suggestions-violation-quotes = in Anführungszeichen
ai-suggestions-violation-duplicate_of = gleicht dem Wert von { $arg }
ai-suggestions-violation-duplicate_candidate = gleicht dem Vorschlag für { $arg }
ai-suggestions-violation-language = Sprache { $arg } statt der Seitensprache
## M4-V01c (08 AI-070, Nachtrag 01.12.2026, K4-105): Start eines Vorschlagslaufs
ai-suggestions-start = Vorschläge erzeugen…
ai-suggestions-ctx-start = KI → Vorschläge für markierte URLs erzeugen…
ai-suggestions-start-title = Vorschläge erzeugen
ai-suggestions-start-elements = Elemente
ai-suggestions-start-scope = Geltungsbereich
ai-suggestions-scope-default = Standard (Problemfilter)
ai-suggestions-scope-selected = Markierte URLs ({ $count })
ai-suggestions-scope-segment = Segment
ai-suggestions-scope-all = Alle indexierbaren
ai-suggestions-start-segment = Segment
ai-suggestions-start-count = { $urls } URLs · { $entries } Einträge
ai-suggestions-start-counting = Einträge werden gezählt …
ai-suggestions-start-no-element = Mindestens ein Element wählen.
ai-suggestions-start-focus = Fokus-Begriffe (CSV-Datei, optional)
ai-suggestions-start-focus-done = { $imported } Fokus-Begriffe übernommen
ai-suggestions-start-focus-unknown = { $count } Adressen nicht im Crawl
ai-suggestions-start-focus-failed = Fokus-Datei nicht übernommen: { $detail }
ai-suggestions-start-next = Weiter
ai-suggestions-start-cancel = Abbrechen
ai-suggestions-blocked-running = Vorschläge lassen sich nach dem Crawl oder in der Pause erzeugen.
ai-suggestions-start-focus-invalid = Die Datei enthält keine gültige Zeile „Address,Keyword“ mit einer Adresse dieses Crawls; die bisherigen Fokus-Begriffe bleiben.

# M4-V02: H1 (AI-074), Alt-Text (AI-073), Bildvorschau (AI-026), Umsetzungskontrolle (AI-078)
ai-suggestions-element-h1 = Hauptüberschrift (H1)
ai-suggestions-element-alt = Alt-Text
ai-suggestions-ctx-start-images = KI → Alt-Texte für markierte Bilder vorschlagen…
ai-suggestions-start-count-images = { $images } Bilder · { $entries } Einträge
ai-suggestions-start-count-mixed = { $pages } Seiten, { $images } Bilder · { $entries } Einträge
ai-suggestions-start-images-hint = Alt-Texte gelten je Bild. Die KI sieht das Bild selbst; es wird dafür kurz von der Website geladen und nicht gespeichert.
ai-suggestions-start-excluded = { $count ->
    [one] 1 Bild wird ausgelassen (SVG oder größer als 20 MB).
   *[other] { $count } Bilder werden ausgelassen (SVG oder größer als 20 MB).
}
ai-suggestions-length = { $length } Zeichen
ai-suggestions-leave-empty = leer lassen (alt="")
ai-suggestions-alt-missing = (kein Alt-Attribut)
ai-suggestions-alt-empty = (leer, alt="")
ai-suggestions-pages = Gilt für
ai-suggestions-pages-count = { $count ->
    [one] 1 Seite
   *[other] { $count } Seiten
}
ai-suggestions-context-page = Kontext von
ai-suggestions-status-detail = Grund
ai-suggestions-decorative = Dekorativ
ai-suggestions-decorative-hint = Die KI hält das Bild für reinen Schmuck. Es wird nur einzeln übernommen, nicht in der Massenaktion.
ai-suggestions-bulk-images = Kandidat 1 für { $count } markierte Bilder übernehmen
ai-suggestions-bulk-decorative = { $count ->
    [one] 1 dekoratives Bild bleibt offen, bitte einzeln prüfen.
   *[other] { $count } dekorative Bilder bleiben offen, bitte einzeln prüfen.
}
ai-suggestions-violation-prefix = beginnt mit „{ $arg }“
ai-suggestions-violation-filename = ist nur der Dateiname
ai-suggestions-violation-same_as_title = gleicht dem Seitentitel
ai-suggestions-image-show = Bild anzeigen
ai-suggestions-image-hide = Bild ausblenden
ai-suggestions-image-alt = Das gewählte Bild
ai-suggestions-image-loading = Bild wird geladen …
ai-suggestions-image-crawl-running = Während des Crawls werden keine Bilder geladen.
ai-suggestions-image-robots = Die robots.txt sperrt das Bild.
ai-suggestions-image-private-target = Das Bild liegt auf einer privaten Adresse und wird nicht geladen.
ai-suggestions-image-auth = Das Bild verlangt eine Anmeldung, die nicht verfügbar ist.
ai-suggestions-image-redirects = Die Weiterleitung des Bildes wird nicht verfolgt.
ai-suggestions-image-timeout = Die Website hat nicht rechtzeitig geantwortet.
ai-suggestions-image-connection = Keine Verbindung zum Bild.
ai-suggestions-image-external = Das Bild liegt auf einem fremden Host. Externe Bilder sind in den KI-Einstellungen ausgeschaltet.
ai-suggestions-image-external-consent = Das Bild liegt auf einem fremden Host. Dafür fehlt die Bestätigung unter „Datenfluss bestätigen“.
ai-suggestions-image-http = Die Website antwortet mit HTTP { $code }.
ai-suggestions-image-too-large = Das Bild ist zu groß.
ai-suggestions-image-too-small = Das Bild ist kleiner als 10 Pixel.
ai-suggestions-image-format = Das Bildformat wird nicht unterstützt.
ai-suggestions-impl-open = Umsetzung prüfen…
ai-suggestions-impl-title = Umsetzung prüfen gegen einen früheren Crawl
ai-suggestions-impl-previous = Früherer Crawl mit übernommenen Vorschlägen
ai-suggestions-impl-no-crawl = Es gibt keinen anderen gespeicherten Crawl.
ai-suggestions-impl-run = Prüfen
ai-suggestions-impl-close = Schließen
ai-suggestions-impl-busy = Werte werden verglichen …
ai-suggestions-impl-count = { $count ->
    [0] Der frühere Crawl enthält keine übernommenen Vorschläge.
    [one] 1 übernommener Vorschlag geprüft
   *[other] { $count } übernommene Vorschläge geprüft
}
ai-suggestions-impl-filter = Nach Umsetzung filtern
ai-suggestions-impl-all = Alle
ai-suggestions-impl-implemented = Umgesetzt
ai-suggestions-impl-not-implemented = Nicht umgesetzt
ai-suggestions-impl-changed-differently = Anders geändert
ai-suggestions-impl-url-not-found = URL nicht gefunden
ai-suggestions-impl-url-not-available = URL nicht verfügbar
ai-suggestions-impl-col-address = Adresse
ai-suggestions-impl-col-element = Seitenelement
ai-suggestions-impl-col-accepted = Übernommener Wert
ai-suggestions-impl-col-current = Aktueller Wert
ai-suggestions-impl-col-status = Umsetzung
