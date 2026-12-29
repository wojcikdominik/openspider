# Echte Antworten von evnxt

`antworten.json` enthält 20 Antworten der Schnittstelle aus `docs/spec/12-evnxt.md`, Abschnitt F. Aufgenommen am
22.12.2026 von der evnxt-Sitzung an einer lokalen Instanz mit Testdaten; keine Kundendaten, keine Schlüssel.

Je Eintrag: `name`, `method`, `path` (unter `/api/v1`, `{id}` steht für die Upload-Kennung), `status` und `raw`, der
unveränderte Text der Antwort. `raw` nie von Hand ändern: Ändert sich der Dienst, wird die Datei neu aufgenommen.

Geprüft in `crates/os-integrations/tests/evnxt_responses.rs`: Der Client versteht jede Antwort, und der evnxt-Mock
liefert für dieselben Fälle dieselben Felder und JSON-Typen.
