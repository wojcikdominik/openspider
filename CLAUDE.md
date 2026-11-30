# OpenSpider – Regeln für Agents

- **Clean-Room:** Nur `docs/spec/*` beschreibt, was gebaut wird. Implementierende Agents schauen sich das Referenzprodukt (App, Bytecode, Ressourcen) NICHT an und kopieren keine Texte daraus. Unklarheiten in der Spec → im Ergebnis melden, nicht raten.
- Architektur und Crate-Zuständigkeiten: `docs/ARCHITECTURE.md`. Neue Crates nur nach Absprache mit dem Orchestrator.
- Jede umgesetzte Funktion referenziert ihre Spec-ID im Test (`// spec: ONPAGE-012`) und hat mindestens einen Test gegen eine Fixture.
- Vor Abgabe muss grün sein: `cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace`. Für die App zusätzlich `npm run -w apps/desktop typecheck && npm run -w apps/desktop test && npm run -w apps/desktop test:zeitbudget`.
- **Zeitbudgets:** Ein Rust-Test, der eine gemessene Wanduhr-Dauer gegen eine feste Grenze prüft, steht im Modul `zeitbudget` seiner Datei (`mod zeitbudget { use super::*; … }`, Name und Spec-Tag unverändert) oder ist ein `#[ignore = "Benchmark …"]`; er läuft dann nicht im Hauptlauf (`-- --skip zeitbudget::`), sondern seriell ohne parallele Last (`scripts/ci/zeitbudget.sh --workspace`). Wartepunkte („wartet bis zu n, sonst Abbruch“) und Prüfungen in simulierter Zeit bleiben im Hauptlauf. Für die App gilt dasselbe: Playwright-Tests mit gemessener Dauer gegen eine feste Grenze oder einer Frist ≤ 3 s tragen `{ tag: "@zeitbudget" }` (Projekt `<engine>-perf`, ein Worker), Vitest-Wanduhr-Budgets stehen in `*.zeitbudget.test.ts` (`npm run -w apps/desktop test:zeitbudget`); der Wächter `src/ui/static/zeitbudget.test.ts` in `check:static` meldet Verstöße.
- Abhängigkeiten nur mit Apache-2.0/MIT/BSD/ISC/Zlib/MPL-2.0-kompatibler Lizenz.
- Plattformneutral bleiben: keine hartkodierten Pfadtrenner, `dirs`-Crate für Benutzerpfade, kein Shell-Aufruf.
- Commits: klein, Präfix mit Bereich (`fetch:`, `parse:`, `ui:` …).
- **Nur eigene Pfade committen:** `git add <pfade aus deinem Paket>`, niemals `git add -A`, `git add .` oder `git commit -a`. Fremde Änderungen im Arbeitsverzeichnis nicht anfassen, nicht zurücksetzen, nicht überschreiben (auch nicht per Skript, das Dateien zum Schreiben öffnet).
- Ab Welle 1 arbeitet jedes Paket in seinem eigenen git-Worktree (siehe docs/plan/M1.md, Ausführungsregeln).
