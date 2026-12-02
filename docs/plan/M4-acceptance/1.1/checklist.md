# Checkliste Gate 1.1 (M4-G11) – Messung M4-Q11

Stand `int/w6j-1202` = `f64a408d`, gemessen am 02.12.2026. Bericht: `docs/plan/M4-reports/q11.md` (Befunde Q11-nn).
Kriterien nach `docs/plan/M4.md` Abschnitt 6, eingeschränkt auf den Umfang aus 1.5; Kürzungen aus 1.5 sind kein needs_work.

| Kriterium | Beleg | Status |
|---|---|---|
| B1 Build/Qualität | CI `linux-core` 46798869608 success (fmt, clippy, Tests 7 188/0, Release-Build, Golden); CI `CI` 46798869887: alle Jobs success (fmt, cargo-deny, clippy, Rust macOS 7 225/0, Windows 7 205/0, Vitest 1 660, Tauri-Build, Lasttest small, crawlfile load); Netzwerk-Wächter nur als Mock-Zähler in Tests | erfüllt, Befund Q11-05 (nicht blockierend) |
| B3 Anbieter | q11-run1: `adapter_*`, `acceptance_k01_*`, `acceptance_k02_*`, `acceptance_k03_ollama`, `acceptance_k09_*`, `adapter_q00`, `contract_q00`, `limits_retry`, `acceptance_k06_limits`, `decisions_fallback`, os-testsite `ai_mock_contract` – alle grün; Matrix q11.md 2 | erfüllt; Befunde Q11-02 (Retry-After 5xx im Vorschlagslauf), Q11-10 (Vorschläge über OpenRouter/Ollama ungetestet), beide nicht blockierend |
| B4 Kosten und Budget | `acceptance_k05_*`/`acceptance_k10_cost` (Linux-CI grün), `budget_free_entries_n01`, `pending_m4_k05`, `acceptance_n01_budget`, `acceptance_u01_*` (q11-run1 grün); Playwright `ai-cost/*` de/en 4 Plattformen grün | erfüllt |
| B5 Datenschutz | q11-run1: `acceptance_k07_consent`, `acceptance_k07_redaction`, `policy_mock`, `acceptance_d01_exec::ai018_…`, `acceptance_k4_19_no_request`, Schlüssel-Volltextsuche `acceptance_key_echo_*` – grün, Mock-Log 0 | erfüllt (EU-Richtlinie ist 1.2) |
| B8 AI Search | AI-120, AI-121, AI-123 `implemented` (coverage/README.md); `acceptance_s02*`, `acceptance_s02b_*` (inkl. K4-91) Linux-CI grün; Playwright `ai-search/search.spec.ts` 4 Plattformen grün | offen: Q11-04 (`docs_url`-Nachtlauf, 180-Tage-Warnung nicht eingehängt), Q11-11 (K4-80 Nutzerentscheidung) – beide nicht blockierend |
| B10 Oberfläche, CLI, MCP | `e2e/README.md`: 69 KI-Tests × 4 Plattform-Engines = 276 grün, axe critical/serious = 0, de/en; CLI/MCP Schalter- und Platzhaltertests grün (q11-run1); Zeitbudget AI-037 unbelegt | **Befund Q11-01 (blockierend, Entscheidung nötig)**; Q11-08 nicht blockierend |
| B11 Kompatibilität | q11-run1: `compat_archive` (os-store, os-cli, os-app, os-model), `acceptance_f01_ai_schema`, `schema_migrate` grün; Suite auf Linux grün; macOS/Windows grün (7 225/0 bzw. 7 205/0, `crawlfile load` macOS/Windows success) | erfüllt; Q11-09 (Archiv ohne 1.0.x-Endstände) nicht blockierend |
| B12 Nutzer-Abnahme und Bericht | A11 am 06.12.2026 (`M4-acceptance/1.1/user/`); dieser Bericht | offen (A11 steht aus) |
| Spec-Abdeckung 1.1 (Teil von B2, für G11 eingeschränkt) | `coverage/README.md`: 43/43 `implemented`, 0 rot; 12 ungültige Ignores | **Befund Q11-03 (AI-025/K08 nicht gebaut, blockierend, Entscheidung nötig)**; Q11-06, Q11-07 nicht blockierend |
| Schalter „KI“ (Standard an, aus = keine KI-Oberfläche/-Daten/-Requests, keine Platzhalter, Vorschläge über die Oberfläche) | q11-run1: `ki_schalter_k4_19` (os-app/cli/mcp), `acceptance_k4_19_*`, `acceptance_f02*`, `acceptance_k4_106_*`, `k4_106_platzhalter`, `acceptance_v01c` – grün; Playwright `acceptance/f02-ai-switch.spec.ts`, `acceptance/k4-19-ai-switch.spec.ts`, `acceptance/v01c-start.spec.ts` 4 Plattformen grün | erfüllt |
| Ersatz für B6: frühe Live-Probe Q00 | `docs/plan/M4-reports/q00.md` (nicht Teil von Q11) | nicht gemessen (außerhalb Q11) |
