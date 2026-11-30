# Fixture der unabhängigen Abnahme M4-F02b

Nur aus der Spec abgeleitet (05 UI-004, Nachtrag 29.11.2026, K4-89; 08 AI-121, AI-123).

* `site/` – virtueller Host `f-ai.test` (os-testsite, `hosts/<host>/`): Startseite, `seite.html`,
  `intern/geheim.html` (Grundmenge des Tabs „AI Search“: drei interne HTML-URLs), `robots.txt` mit
  `GPTBot` gesperrt für `/intern/` (Auswertung AI-121), `llms.txt` ohne H1 (`missing_h1` → `Invalid llms.txt`)
  mit einem Link auf eine fehlende Seite (`llms.txt With Broken Links`).
* `crawls/previous.ospider`, `crawls/current.ospider` – zwei Crawls dieser Site, in der App bei eingeschaltetem
  Schalter „KI (Vorschau)“ mit Crawl-Analyse und `ai.searchRun` (Zugriff auswerten, llms.txt prüfen) erzeugt;
  Profil mit `ai.enabled = true` und dem Segment `Alle`. `current` hat eine Seite mehr (`neu.html`). Erzeugt mit
  `cargo test -p os-app --test acceptance_f02b_app -- --ignored regenerate_fixture_crawls`. Tests arbeiten nur
  auf Kopien.
