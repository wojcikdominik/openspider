## „Fehler erneut prüfen“ (CRAWL-131, UI-114)
recheck-action = Fehler erneut prüfen…
recheck-title = Fehler erneut prüfen
recheck-intro = Ruft die Fehlerseiten dieses Crawls noch einmal ab und auf Wunsch auch die Seiten, die auf sie verlinken.
recheck-none = Dieser Crawl hat keine Fehlerseiten. Es gibt nichts zu prüfen.
recheck-groups = Fehlerseiten
recheck-group-clientErrors = 4xx-Fehler ({ $count })
recheck-group-serverErrors = 5xx-Fehler ({ $count })
recheck-group-noResponse = Keine Antwort ({ $count })
recheck-linking = Verlinkende Seiten je Fehler
recheck-linking-none = Keine
recheck-linking-ten = 10
recheck-linking-fifty = 50
recheck-linking-all = Alle
recheck-linking-hint = Nur auf neu abgerufenen Seiten fällt auf, dass ein Link inzwischen berichtigt ist.
recheck-counting = URLs werden gezählt…
recheck-urls = { $count ->
    [one] { $shown } URL wird abgerufen.
   *[other] { $shown } URLs werden abgerufen.
}
recheck-start = Prüfung starten

recheck-blocked-no-crawl = Es ist kein Crawl geöffnet.
recheck-blocked-running = Der Crawl läuft noch. Pausieren oder beenden, dann prüfen.
recheck-blocked-read-only = Die Crawl-Datei ist nur lesend geöffnet.
recheck-blocked-serp = Im SERP-Modus werden keine URLs abgerufen.
recheck-blocked-busy = Es läuft bereits ein Vorgang, der URLs dieses Crawls ändert.
recheck-blocked-other-crawl = Der Crawl, für den dieser Dialog geöffnet wurde, ist nicht mehr geöffnet.

recheck-running = Fehler werden erneut geprüft
recheck-cancelling = Wird abgebrochen…

recheck-summary-title = Fehler erneut geprüft
recheck-summary-checked = { $count ->
    [one] { $shown } Fehlerseite geprüft.
   *[other] { $shown } Fehlerseiten geprüft.
}
recheck-result-fixed = Behoben
recheck-result-unlinked = Nicht mehr verlinkt
recheck-result-failing = Weiterhin Fehler
recheck-linking-unchecked = Verlinkende Seiten wurden nicht geprüft. Ob ein Fehler nicht mehr verlinkt ist, steht deshalb nicht fest.
recheck-incomplete = { $count ->
    [one] Bei { $shown } Fehlerseite wurden wegen der eingestellten Höchstzahl nicht alle verlinkenden Seiten geprüft.
   *[other] Bei { $shown } Fehlerseiten wurden wegen der eingestellten Höchstzahl nicht alle verlinkenden Seiten geprüft.
}
recheck-cancelled = { $count ->
    [0] Abgebrochen. Alle Fehlerseiten sind geprüft, aber nicht alle verlinkenden Seiten.
    [one] Abgebrochen. { $shown } Fehlerseite ist nicht geprüft und behält ihre alten Daten.
   *[other] Abgebrochen. { $shown } Fehlerseiten sind nicht geprüft und behalten ihre alten Daten.
}
recheck-cancelled-early = Abgebrochen, bevor eine Seite abgerufen wurde. Es wurde nichts geändert.
recheck-failed = Die Prüfung ist fehlgeschlagen. Bereits ersetzte Daten bleiben gültig.
