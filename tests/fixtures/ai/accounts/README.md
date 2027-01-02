# Fixtures M4-U03 (KI-Konten)

Eigene Testdaten in der Form der öffentlichen Modelllisten (Clean-Room, keine echten Kennungen, keine Schlüssel):

- `openrouter-models.json` – 8 Modelle für AI-005: `fx/priced` (`pricing.prompt = "0.000003"` → `Input $/1M 3.00`),
  `fx/fees-vision` (`pricing.request = "0.001"`, `pricing.image = "0.002"`), 2 Modelle mit Vision, 3 ohne
  `structured_outputs`/`response_format` (`fx/plain-*`), `fx/m-lc` in der Rolle `M-LC` (`overrides[].min_prompt_tokens = 1000`).
- `openrouter-key-periodic.json`, `openrouter-key-unlimited.json` – `GET /key` mit periodischem Limit bzw. ohne Limit
  (Werte aus dem Kriterium „Kontostand“ von AI-005, wie die Mock-Szenarien `key-periodic`/`key-unlimited` aus N01 B6).
- `gemini-models.json` – Text- und Embedding-Modell in der Form von `GET /v1beta/models` (AI-007).
- `anthropic-models.json`, `openai-models.json`, `ollama-tags.json` – kleine Listen für den Playwright-Stub.

Die Rust-Tests laufen gegen ai-mock (`os-testsite`), `openrouter-models.json` wird dort mit `AiMock::set_models` eingesetzt.
Der Playwright-Test startet einen lokalen Stub mit diesen Dateien (Loopback, kein externer Host).
