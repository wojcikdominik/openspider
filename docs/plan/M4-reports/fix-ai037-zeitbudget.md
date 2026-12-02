# fix-ai037-zeitbudget – Zeitbudget 08 AI-037 / PERF-004 (Befund Q11-01)

Zweig `fix/ai037-zeitbudget` (Basis `main` `3e6547c7`), Worktree `openspider-wt/fix-ai037-zeitbudget`. Stand: **Test gebaut
und gemessen, noch nicht optimiert** – die Auslegung ist nicht eindeutig (Auftrag Schritt 2: erst Lesarten melden).

## Test (zuerst)

`crates/os-app/tests/ai037_zeitbudget.rs`, Modul `zeitbudget`, `// spec: AI-037 [M4]`, `// spec: PERF-004`, Grenze 3 s
unverändert (`BUDGET`), kein `#[ignore]`:

- Fixture `synthetic:n=100000` mit vorbefülltem Cache: 100.000 interne HTML-URLs, je URL drei gespeicherte Antworten
  (`predicate`, `choice`, `score`; `Success (cached)`), Wahrscheinlichkeiten 0,000 … 0,999 gleichverteilt.
- App mit Schalter an, ai-mock als OpenAI-Endpunkt eingetragen; Sitzung auf der Datei, Zustand `Completed`.
- Vor der Messung zeigt die Oberfläche den Tab bereits (Aufruf wie unten, kalt, nicht gemessen).
- **Gemessen** vom Absenden von `config.set` (`ai.thresholds.q-pred.true_at` 0,5 → 0,36, wie der Bereich „KI-Entscheidungen“)
  bis zum letzten Aufruf, den die Oberfläche danach macht: `catalog.columns` und `view.open` + `view.rows` (erste 100 Zeilen) des
  Tabs „AI Decisions“ sowie `catalog.filterCounts` (die App zählt dort alle Filter aller Tabs in einem Durchgang je Tab;
  dieselbe Zählung speist die rechte Übersicht).
- Geprüft: `Q Pred: True` 50.000 → 64.000, 100 Zeilen, ai-mock 0 Requests, Dauer < 3 s.
- Zusätzlich (nur Ausgabe, keine Grenze): Kernpfad „nur Tab AI Decisions“ – Filterzähler dieses Tabs und erste Seite über
  `os_analyze` (`configured_for_switch`, `filter_counts_in`, `query_view_in`).

## Auslegung – zwei offene Fragen

1. **Build-Profil.** 07, Vorbemerkung (OS-Festlegung, Entscheidung des Nutzers 02.11.2026): „Zeitbudgets dieser Spec und von
   UI-143/UI-145 werden im Release-Build auf der Referenzhardware gemessen; E2E-Läufe gegen den Entwicklungs-Server prüfen nur
   Regressionen mit eigenen Schwellen.“ AI-037 verweist auf PERF-004 (07) – nach dieser Regel also Release. Die
   Zeitbudget-Spur (`scripts/ci/zeitbudget.sh`, CI-Schritt „Rust Zeitbudgets“) baut dagegen im Dev-Profil (`cargo test` ohne
   `--release`). Lesarten: **(P-R)** Release-Build (Spec 07); **(P-D)** Dev-Profil der Zeitbudget-Spur.
2. **Umfang von „aktualisiert Spalten und Filterzähler“.** Lesarten: **(U-T)** Spalten und Zähler des Tabs „AI Decisions“
   (der Tab, dessen Filter sich ändern); **(U-A)** was die App tatsächlich neu abruft: `catalog.filterCounts` zählt alle Filter
   aller Tabs neu (eine geänderte Konfiguration verwirft die gemeinsame Zählung; das zweite Kriterium von AI-037 „Filterzähler
   erscheinen in der rechten Übersicht wie bei anderen Tabs“ hängt an derselben Zählung).

## Messwerte (Mac mini M1, 16 GB, seriell unter `heavy.lock`, ohne parallele Last; Zeiten aus der Testausgabe)

Lauf `ai037-m2` (02.12. 06:27–06:30), je Profil drei Läufe hintereinander:

| Lesart | Profil | Lauf 1 | Lauf 2 | Lauf 3 | Grenze |
|---|---|---|---|---|---|
| U-A (App: `config.set` + Spalten + erste Seite + alle Filterzähler) | Release | 4,776 s | 4,767 s | 4,824 s | 3 s – **rot** |
| U-A | Dev | 12,029 s | 12,290 s | 12,231 s | 3 s – **rot** |
| U-T (Kern: Zähler des Tabs + erste Seite) | Release | 1,584 s | 1,551 s | 1,585 s | 3 s – **grün** |
| U-T | Dev | 4,202 s | 4,349 s | 4,163 s | 3 s – **rot** |

**Zerlegung (Release, Lauf 1):** `config.set` 0,003 s (keine Neuberechnung, kein Request); `catalog.columns` + `view.open` +
erste Seite 0,067 s; `catalog.filterCounts` 4,706 s, davon die 16 Filter von „AI Decisions“ ≈ 1,50 s und die Filter aller übrigen
Tabs ≈ 3,2 s – diese hängen nicht von Schwellwerten ab und werden nur deshalb neu gezählt, weil die gemeinsame Zählung bei jeder
Konfigurationsänderung vollständig verworfen wird (`sidebar/counts.rs`, `exact`: Treffer nur bei `*l.config == *s.config`). Dev
entsprechend ≈ 2,9× langsamer (0,012 s / 0,19 s / 11,8 s; Tab allein 3,9–4,1 s).

**Kosten im Tab „AI Decisions“** (nach Code, noch nicht gemessen je Teil): je Zeile und Filter eine korrelierte Unterabfrage auf
`ai_answers` mit `ORDER BY CASE question_version … LIMIT 1` (Auswahl der maßgeblichen Version) und ein `json_extract` auf
`answer_json` – bei 16 Filtern 1,6 Mio. Unterabfragen mit JSON-Parsing je Zählung.

## Mögliche Optimierungen (ergebnisgleich, noch nicht gebaut – wartet auf die Auslegung)

1. **Nur betroffene Tabs neu zählen:** Ändert sich nur `ai.thresholds` (bzw. eine Konfiguration, die nur Filter eines Tabs
   berührt), die Zähler der übrigen Tabs aus der vorigen gemeinsamen Zählung übernehmen (gleicher Datenstand). Erwartet:
   U-A Release ≈ 1,6 s, Dev ≈ 4,3 s.
2. **Maßgebliche Version ohne Sortierung:** Liegt in `ai_questions` nur eine Version der Frage, direkt über den Primärschlüssel
   (`url_id, question_id, question_version, params_hash`) lesen statt `ORDER BY CASE … LIMIT 1` (Ergebnis gleich, weil jede
   Antwortzeile über den Fremdschlüssel an eine gespeicherte Version gebunden ist). Wirkung vor allem auf U-T.
3. Weitere nur nach Messung (z. B. Zähler mehrerer Filter derselben Frage aus einer Unterabfrage).

Einschätzung: Mit (1) und (2) erscheinen U-A und U-T im Release-Build unter 3 s erreichbar; im Dev-Profil ist das für U-A
(≈ 4,3 s nach (1)) und vermutlich auch für U-T fraglich, solange je Zeile JSON geparst wird.

**Bitte entscheiden:** Profil (P-R oder P-D) und Umfang (U-T oder U-A). Danach optimiere ich gezielt und messe erneut (vorher/
nachher je Lesart, drei Läufe), mit Gleichheitstests je Optimierung.

## Läufe

| Lauf | Zeit (Mini) | Schritte | Ergebnis |
|---|---|---|---|
| `ai037-m1` | 02.12. 06:11–06:21 | fmt, clippy `-p os-app --tests`, Dev ×3, Release ×3 | fmt rot (Umbrüche im neuen Test), clippy 0; alle sechs Läufe brachen an einer falsch gelesenen Zählerform im Test ab (vor der Messung) – Hilfsfunktion `count` berichtigt |
| `ai037-m2` | 02.12. 06:27–06:30 | fmt, clippy, Dev ×3, Release ×3 | fmt 0, clippy 0; Werte oben (Test rot an der 3-s-Grenze, alle übrigen Prüfungen grün) |

`df -g /Volumes/osbuild` vor dem Release-Bau 59 GB frei; `target/release` (≈ 3 GB) nach der Messung entfernt, danach 58 GB frei.

## K2-92 – Dateien

| Datei | Art |
|---|---|
| `crates/os-app/tests/ai037_zeitbudget.rs` | neu (Zeitbudget-Test) |
| `docs/plan/M4-reports/fix-ai037-zeitbudget.md` | neu (Bericht) |

**PAKET OFFEN** – Auslegung (Profil, Umfang) beim Orchestrator bzw. Nutzer; danach Optimierung.
