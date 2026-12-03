# Fixtures der unabhängigen Abnahme M4-K08 (AI-025)

Eigene Daten der Abnahmetests `tests/acceptance/k08-data-age.test.mjs` und `tests/acceptance/k08-catalog-check.test.mjs`
(nur aus der Spec, ohne die Fixtures der Bauer). Alle Modellnamen und Preise sind erfunden.

- `release-defaults.json`: Standardmodelle mit Prüfdatum 2026-09-07 (am Prüftag 2027-01-05 genau 120 Tage alt).
- `release-pricing.json`: verwendete Preiseinträge mit verschiedenen Prüfdaten (2026-09-07, 2026-10-01, 2026-12-30),
  dazu nicht verwendete Einträge mit sehr altem Datum (2020-01-01) bzw. 121 Tage alt.
- `release-defaults-leap.json` / `release-pricing-leap.json`: Prüfdatum 2028-02-29 (Schalttag).
- `release-defaults-feb.json` / `release-pricing-feb.json`: Prüfdatum 2027-02-28 (Februarende ohne Schalttag).
- `catalog-defaults.json`, `catalog-pricing.json`: Standardmodelle je Anbieter und ein OpenRouter-Preiseintrag für den
  Katalog-Check; `models-*.json`: Modelllisten in der Form der Anbieter (wie `crates/os-testsite/src/mocks/ai`).
