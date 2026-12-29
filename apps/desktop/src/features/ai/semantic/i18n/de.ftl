ai-semantic-title = Semantische Analysen

## Leerzustand und Leiste (INTEG-180, INTEG-188)
semantic-guide-connect = Verbinde unter Einstellungen → KI einen Anbieter, der Embeddings anbietet, zum Beispiel OpenAI, Gemini oder Ollama.
semantic-guide-model = Wähle in der Crawl-Konfiguration unter KI ein Modell für die Aufgabe „embedding“. Voreingestellt ist ein Modell von OpenAI.
semantic-guide-start = Starte „Embeddings berechnen“. Vorher siehst du, welche Daten übertragen werden und was es ungefähr kostet.
semantic-guide-text = OpenSpider braucht die Texte der Seiten. Schalte „KI-Eingaben speichern“ oder „HTML speichern“ ein und crawle erneut.
semantic-guide-text-rendered = OpenSpider braucht die Texte der Seiten. Schalte „KI-Eingaben speichern“ ein oder speichere HTML und gerendertes HTML. Crawle danach erneut.
semantic-guide-disabled = Die Funktion ist in der Crawl-Konfiguration unter KI → Embeddings ausgeschaltet.
semantic-open-accounts = KI-Anbieter öffnen
semantic-open-model = Modell wählen
semantic-start = Embeddings berechnen
semantic-running = Embeddings werden berechnet …
semantic-retry = Fehlgeschlagene neu anfordern ({ $count })
semantic-failed = { $count ->
    [one] Eine Seite hat keinen Vektor: { $reason }
   *[other] { $count } Seiten haben keinen Vektor. Häufigster Grund: { $reason }
}
semantic-open = { $count ->
    [one] Eine Seite wartet auf „Embeddings berechnen“.
   *[other] { $count } Seiten warten auf „Embeddings berechnen“.
}
semantic-run-incomplete = Einige Seiten haben noch keine Embeddings: { $detail }. Starte „Embeddings berechnen“ erneut.
semantic-open-cluster = Content-Cluster zeigen
semantic-stale = Die Ergebnisse sind veraltet. Starte die Crawl-Analyse neu.
semantic-address-changed = Die Adresse des Endpunkts hat sich geändert, die Embeddings sind veraltet. Berechne sie neu.
semantic-approximate = Näherung über { $limit } Seiten
semantic-set = Embedding-Satz
semantic-set-none = Kein Satz gewählt
semantic-set-option = { $provider } · { $model } · { NUMBER($dimensions, useGrouping: "false") } Dimensionen · { $vectors ->
    [one] 1 Seite
   *[other] { $vectors } Seiten
}

## Einstellungen (INTEG-180 bis INTEG-184)
semantic-settings-title = Embeddings und semantische Analyse
semantic-enabled = Embedding-Funktionalität aktivieren
semantic-enabled-hint = Findet Seiten mit gleichem Thema und Seiten, die nicht zur Website passen. Dafür geht der Text der Seiten an den Anbieter, den du oben für „embedding“ gewählt hast.
semantic-needs-html = Embeddings benötigt: HTML speichern oder KI-Eingaben speichern
semantic-needs-rendered = Embeddings benötigt: Gerendertes HTML speichern oder KI-Eingaben speichern
semantic-needs-both = Embeddings benötigt: HTML speichern und Gerendertes HTML speichern oder KI-Eingaben speichern
semantic-store-html = HTML speichern einschalten
semantic-store-inputs = KI-Eingaben speichern einschalten
semantic-source = Embedding-Quelle
semantic-source-default = Standard (Seitentext)
semantic-source-own-hint = Eingabe, Anbieter, Modell und Dimensionen kommen aus diesem Prompt.
semantic-source-unknown = Nicht gefunden: { $prompt }
semantic-similarity = Semantisch ähnliche Seiten finden
semantic-similarity-threshold = Schwelle für semantische Ähnlichkeit
semantic-relevance = Themenfremde Seiten finden
semantic-relevance-threshold = Schwelle für geringe Relevanz
semantic-threshold-range = { $min } bis { $max }
semantic-threshold-invalid = Bitte eine Zahl von { $min } bis { $max } eingeben.
semantic-only-indexable = Nur indexierbare Seiten vergleichen und übertragen
semantic-rules = Ein- und Ausschlussregeln
semantic-rules-hint = Reguläre Ausdrücke auf die Adresse. Ein Ausschluss hat Vorrang. Ohne Einschlussregel gehören alle Seiten dazu.
semantic-rule-mode = Art
semantic-rule-include = Einschließen
semantic-rule-exclude = Ausschließen
semantic-rule-regex = Regulärer Ausdruck
semantic-rule-add = Regel hinzufügen
semantic-within-rule = Nur innerhalb derselben Einschlussregel vergleichen
semantic-pairs = Quell- und Zielmuster
semantic-pairs-hint = Mit mindestens einem Paar vergleicht OpenSpider nur Seiten des Quellmusters mit Seiten des Zielmusters, zum Beispiel die alte mit der neuen Struktur.
semantic-pair-source = Quellmuster
semantic-pair-target = Zielmuster
semantic-pair-add = Paar hinzufügen

## Semantische Suche (INTEG-185, UI-072)
semantic-view = Ansicht
semantic-view-query = Suchanfrage
semantic-view-nearest = Zentroid: zentralste Seiten zuerst
semantic-view-farthest = Zentroid: fernste Seiten zuerst
semantic-query = Suchanfrage
semantic-min-score = Mindestscore
semantic-search = Suchen
semantic-confirm = Diese Suche kostet voraussichtlich { $cost } USD und liegt über deiner Bestätigungsschwelle.
semantic-confirm-unpriced = Der Preis dieser Suche ist unbekannt. Das Budget begrenzt sie nicht.
semantic-export-xlsx = Als Excel exportieren (XLSX)
semantic-search-confirm = Trotzdem suchen
semantic-results = { $total ->
    [0] Keine Seite erreicht den Mindestscore.
   *[other] { $shown } von { $total } Seiten
}

## Meldungen
semantic-err-disabled = Embeddings sind in der Konfiguration dieses Crawls ausgeschaltet.
semantic-err-prompt = Die eingestellte Embedding-Quelle „{ $prompt }“ gibt es nicht. Wähle eine andere.
semantic-err-prompt-unusable = Der Prompt „{ $prompt }“ kann nicht laufen: { $reason }
semantic-err-text = Die Crawl-Datei enthält keine Seitentexte. Schalte { $settings } ein und crawle erneut.
semantic-err-rule = Ungültiger regulärer Ausdruck in { $key }.
semantic-err-no-vectors = Dieser Crawl hat noch keine Embeddings. Starte zuerst „Embeddings berechnen“.
semantic-err-no-current = Keine Seite der Vergleichsmenge hat aktuelle Embeddings. Berechne die Embeddings neu oder prüfe die Ein- und Ausschlussregeln.
semantic-err-no-provider = Der Anbieter dieses Embedding-Satzes ist nicht verbunden. Verbinde ihn unter Einstellungen → KI.
semantic-err-no-relevance = Die Ansicht „Zentroid“ braucht die Funktion „Themenfremde Seiten finden“ und eine aktuelle Crawl-Analyse.
semantic-err-consent = Ohne deine Zustimmung zur Datenübertragung geht keine Suchanfrage an den Anbieter.
semantic-err-status = Die Suchanfrage ist gescheitert: { $status }
err-embeddings-no-search = Starte zuerst eine semantische Suche.
