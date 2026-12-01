# K4-19 – Schalter „KI“ standardmäßig an (05 UI-004, Nachtrag 01.12.2026)

- `settings-1.0.x.toml`: Einstellungsdatei einer 1.0.x-Installation ohne `[ai_app] preview_enabled` → Schalter an.
- `settings-stored-off.toml`: gespeichertes „aus“ → Schalter aus.

Benutzt von `crates/os-model/src/config/ai.rs`, den K4-19-Tests in `os-app`, `os-cli`, `os-mcp` und
`apps/desktop/e2e/acceptance/k4-19-ai-switch.spec.ts`.
