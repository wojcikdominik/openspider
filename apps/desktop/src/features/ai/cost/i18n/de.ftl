ai-cost-title = Kosten und Budget
ai-cost-field-placeholder = Kosten: – / – USD
ai-cost-field-tooltip = Kostenstand wird geladen
ai-cost-field = Kosten: { $spent } / { $budget } USD
ai-cost-field-unlimited = Kosten: { $spent } USD (unbegrenzt)
ai-cost-tip-ai = KI: { $amount } USD
ai-cost-tip-reserved = Offene Reservierungen: { $amount } USD
ai-cost-tip-warning = Warnschwelle erreicht ({ $percent } % des Crawl-Budgets)

## Dialog „Kostenvoranschlag“ (AI-012)
ai-estimate-title = Kostenvoranschlag
ai-estimate-open = Kostenvoranschlag anzeigen
ai-estimate-section-ai = KI
ai-estimate-section-sum = Summe des Abschnitts
ai-estimate-no-tasks = Für diesen Lauf sind keine KI-Aufgaben geplant.
ai-estimate-yes = ja
ai-estimate-no = nein ({ $reason })
ai-estimate-endpoint-missing = Endpunkt { $endpoint } ist auf diesem Rechner nicht eingerichtet
ai-estimate-total = Summe (niedrig / erwartet / hoch)
ai-estimate-budget = Crawl-Budget
ai-estimate-consumed = Verbrauch
ai-estimate-remaining = Restbudget
ai-estimate-unlimited = unbegrenzt
ai-estimate-confirm-hint = Die erwarteten Kosten liegen über der Bestätigungsschwelle ({ $threshold } USD) oder über der Hälfte des Restbudgets. Ohne „Starten“ wird kein KI-Request gesendet.
ai-estimate-halted = Eine Antwort hat ihre Reservierung überschritten. Bezahlte Anfragen starten erst wieder, wenn ein Budget erhöht wird.
ai-estimate-start = Starten
ai-estimate-cancel = Abbrechen

## Bilder (AI-012, AI-026)
ai-estimate-images = Bilder werden neu geladen: { $images } von { $hosts } Hosts, etwa { $size } MB
ai-estimate-images-rough = Bild-Tokens grob geschätzt

## Requests ohne bekannten Preis (AI-013, Nachtrag 22.12.2026)
ai-cost-unknown-suffix = + unbekannt
ai-cost-plus-unknown = { $amount } + unbekannt
ai-estimate-requests = { $count ->
    [one] 1 Request
   *[other] { $count } Requests
}
ai-estimate-no-limit = Das Budget begrenzt diese Aufgabe nicht
ai-estimate-unpriced = Mindestens eine Aufgabe läuft ohne bekannten Preis. Bei eigenen Endpunkten gilt nur die Obergrenze der Requests je Lauf aus deren Einstellungen. Modelle in Ollamas Cloud laufen über dein Ollama-Konto, ohne Obergrenze. Ohne „Starten“ wird kein KI-Request gesendet.
