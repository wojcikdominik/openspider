# G01 Gemini: unabhängige Abnahmetests

Grundlage: 08 AI-007 bis AI-009 mit Nachträgen, die für alle Anbieter geltenden Einträge in 08, 04 INTEG-001/002/005/160 ff.
Gegenstelle: eigener Testserver nach der Gemini-Dokumentation (Quellen und Datum 22.12.2026 in
`crates/os-ai/tests/acceptance_g01_support/mod.rs`). Lauf auf dem Mac mini am 22.12.2026: 56 Tests, 50 grün, 6 rot.

| Kriterium | Testdatei | Ergebnis |
|---|---|---|
| Contract, Anfragefelder, Stufen, Bilder inline, `usage`, mehrere Teile (AI-001, AI-007, AI-011) | `os-ai/…/acceptance_g01_adapter.rs` | grün |
| Verweigert, leer, abgeschnitten, Schema, Reparatur (AI-020, AI-021) | `…_adapter.rs`, `…_run.rs` | grün |
| 400/401/402/403/404, 429 ohne und mit `Retry-After`, 5xx (INTEG-005, AI-020) | `…_adapter.rs` | grün |
| 429 mit Wartezeit im Fehlerkörper (`RetryInfo`) | `…_adapter.rs` | **rot** (B5) |
| Schlüssel gespiegelt, in Adresse, `Debug` (AI-009, K4-102) | `…_adapter.rs` | grün |
| Weiterleitung auf anderen Host (INTEG-161 (1)) | `…_adapter.rs` | **rot** (B1) |
| Bündel, Dimensionen, Teilmenge, Cache, unvollständige Antwort (AI-008, AI-015) | `…_embeddings.rs` | grün |
| Abgelehnter Schlüssel bei Embeddings (K4-54) | `…_embeddings.rs` | **rot** (B4) |
| Preise mit Cache und Batch, elf Einträge (AI-007, AI-010) | `…_embeddings.rs` | grün |
| Kosten ohne `usage` (AI-014), Embeddings und KI-Lauf | `…_embeddings.rs`, `…_run.rs` | **rot**, 2 Tests (B2) |
| Lauf: Kosten, 400/401 beendet den Lauf, 402, Budget, Einwilligung, „Nur lokal“, Schalter aus | `…_run.rs` | grün |
| Bildformate (AI-007, AI-020, AI-026) | `…_run.rs` | **rot** bei GIF (B3), sonst grün |
| Schlüsselkonto `ai.gemini`, Umgebung, Sitzung (AI-009, INTEG-002) | `…_run.rs` | grün |
| Konto in der App | `os-app/tests/acceptance_g01_gemini_account.rs` | grün |
| CLI und MCP, auch mit Schalter aus | `os-cli/tests/acceptance_g01_gemini_cli.rs` | grün |

## Befunde

- **B1** Der HTTP-Client folgt 302, 307 und 308 und sendet `x-goog-api-key` an den fremden Host.
- **B2** Antwort ohne `usage`: Kosten 0 µUSD, `Price Source = table` statt `estimate`; das Budget zählt solche Requests nicht.
- **B3** GIF geht als `image/gif` hinaus; `accepts_image` wird im Produkt nirgends aufgerufen.
- **B4** HTTP 400 mit `API_KEY_INVALID` bei einem Embedding-Bündel: 5 Texte ergeben 6 Requests statt 1.
- **B5** `RetryInfo.retryDelay = 7s` wird nicht gelesen, die Wiederholung folgt nach 1 s (zugleich Spec-Lücke).

## Lücken der Spec

- K4-54 nennt nur 401, nicht Googles 400 mit `API_KEY_INVALID`, und Embeddings nicht ausdrücklich.
- INTEG-005 nennt nur `Retry-After`, keine Wartezeit im Körper; Tageskontingent bei 429 ist für Gemini nicht geregelt.
- Kein Eintrag legt fest, was bei einem vom Anbieter nicht angenommenen, sonst zulässigen Bildformat (GIF) geschieht.
- AI-001 nennt keine Anbieter-Request-ID für Gemini, AI-020 keine Zuordnung der `finishReason`-Werte.
- AI-010 (Nachtrag 22.12.2026) beschreibt `image_tokens` als Objekt, `pricing.json` führt für Gemini die Zahl 1120.
