# M4-V01c „Vorschläge starten“ – unabhängige Abnahme (Testagent)

Stand: Zweig `ai/v01c-tests` auf `ai/v01c` (Kopf 2bac0941). Grundlage nur die Spec: 08 AI-070 (Nachtrag 01.12.2026, K4-105, und
Eingaben eines Laufs), AI-071, AI-012 (Nachträge K4-50 und 01.12.2026), AI-018, AI-020, 05 UI-004. Bericht und Tests des Bauers
nicht gelesen. Gelesen wurde Produktcode, um Schnittstellen zu finden (`ai_suggest.rs`, `ai_cost.rs`, `ai_consent.rs`,
`features/ai/suggestions/*` ohne Tests, `features/ai/run/index.ts`).

## Urteil

**Nicht abgenommen.** Im Standardprofil (Title- und Meta-Vorschläge im Profil nicht aktiv, Standard einer neuen Installation)
fragt „Weiter“ keine Einwilligung an. Der Weg „Einwilligung → Kostenvoranschlag → Start“ aus K4-105 fehlt dann. Der gestartete
Lauf kann nichts senden, weil die Einwilligung für die gewählte Aufgabe nirgends erteilt werden kann (B1). Dazu ein falscher
Sperrgrund (B2) und ein rotes `cargo fmt --all --check` am Kopf des Zweigs (B3). Alles andere aus K4-105 ist grün: Geltungsbereich
im Voranschlag, Zählung im Dialog, Kontextmenü, Sperren, Schalter aus, Tastatur und axe.

## Kriterien → Tests → Ergebnis

Rust: `crates/os-app/tests/acceptance_v01c.rs` (R), Vitest: `apps/desktop/src/features/ai/suggestions/acceptance-v01c.test.tsx` (V),
Playwright: `apps/desktop/e2e/acceptance/v01c-start.spec.ts` (P, Chromium und WebKit).

| Kriterium (Spec) | Test | Ergebnis |
|---|---|---|
| Voranschlag rechnet mit dem gewählten Geltungsbereich; je Bereich (Standard, markierte, Segment, alle indexierbaren) und je Elementwahl (Title, Meta, beide) gilt: Einträge der Planung = `Items` = Requests des Voranschlags = Requests des Laufs (Mock-Zähler) (AI-070 K4-105, AI-012 K4-50/01.12.) | R `estimate_items_equal_requests_of_the_run_for_every_scope_and_element_choice` | grün (12 Fälle) |
| 7 markierte URLs `/a/` … `/g/`: 7 URLs, Title 7 Einträge, `Items = 7`, Title+Meta 14; Requests nur für diese sieben | R `seven_selected_urls_give_seven_items_and_requests_only_for_them` | grün |
| `Items = 7`, Tokens und Kosten mit Reparaturrunden 0 und 3 identisch (AI-012 K4-50) | R `items_seven_and_estimate_identical_with_zero_and_three_repair_rounds` | grün |
| „alle indexierbaren“ (12, ohne `/noindex/`) ≠ Standard (Title 7), Voranschlag folgt | R `all_indexable_differs_from_the_default_scope` | grün |
| Voranschlag folgt der letzten Planung desselben Fensters, nicht der eines anderen | R `estimate_follows_the_last_planning_of_the_same_window` | grün |
| Voranschlag schreibt nichts (KI-Tabellen und ganze Datei vorher = nachher, mit fertigen und wartenden Einträgen) | R `planning_and_estimate_write_nothing` | grün |
| Einwilligung fehlt → kein Request | R `without_consent_no_request` | grün |
| Einwilligung wird für die im Dialog gewählte Aufgabe angefragt (AI-018, K4-105 „Weiter führt über Einwilligung“) | R `consent_is_requested_for_the_elements_chosen_in_the_dialog`; Kontrolle R `consent_is_requested_for_the_profile_elements` | **rot (B1)**; Kontrolle grün |
| Voranschlag abgelehnt → kein Request | R `declined_estimate_sends_nothing`; V „Abbrechen“/„Escape“ | grün |
| Laufender Crawl → Lauf abgelehnt (AI-071, AI-020) | R `run_is_rejected_while_the_crawl_is_running` | grün |
| Unterbrochener Crawl → abgelehnt, Datei byte-gleich | R `run_is_rejected_on_an_interrupted_crawl` | grün |
| Fremd geführter Crawl → abgelehnt | R `run_is_rejected_on_a_foreign_led_crawl` | grün |
| Laufende KI-Operation → zweiter Lauf abgelehnt | R `second_run_is_rejected_while_a_suggestion_run_is_in_progress` | grün |
| Schalter aus → `ai.suggestPlan`, `ai.suggestRun` (mit/ohne Bestätigung), `ai.suggestFocusImport` mit Fehler; Voranschlag ohne Vorschlagszeile; 0 Requests; nichts geschrieben (UI-004) | R `switch_off_rejects_the_start_commands_and_sends_nothing` | grün |
| Gültige Fokus-Begriff-Datei übernommen; Begriff nur im Request seiner URL (AI-070) | R `valid_focus_file_is_imported_and_sent_only_for_its_url` | grün |
| Fehlerhafte Fokus-Datei: nichts übernommen, nichts gesendet | R `malformed_focus_file_imports_nothing` | grün (siehe U1) |
| Schaltfläche sichtbar ohne Zeilen (de/en) | V „ist sichtbar und bedienbar …“; P Klickweg | grün |
| Dialoginhalt: Elemente aus Profil, vier Geltungsbereiche, Zahl, Fokus-Datei (CSV) | V „öffnet den Dialog …“, „übernimmt die Elemente des Profils“ | grün |
| „n URLs · m Einträge“ de/en, ein/zwei Elemente, Wechsel mit Element und Bereich | V „Zahl der betroffenen URLs und Einträge“ (2 Tests); P Kontextmenü | grün |
| Kontextmenü in Page Titles, Meta Description, AI Suggestions (de/en), nicht in anderen Tabs | V „steht in …“ | grün |
| Kontextmenü wechselt in AI Suggestions, Dialog mit „markierte URLs“, 7 URLs | V „wechselt aus Page Titles …“; P „Kontextmenü in Page Titles …“ | grün |
| Ausgegraut mit Grund: laufend, unterbrochen, fremd, KI-Operation (Schaltfläche und Eintrag) | V „ausgegraut mit Grund“ (4 Fälle) | grün |
| Grund bei laufendem Crawl passt zu den Vorschlägen (AI-071 K4-32) | V „laufender Crawl: der Grund behauptet keine automatische Mitarbeit …“ | **rot (B2)** |
| Schalter aus → weder Schaltfläche noch Eintrag | V „weder Schaltfläche noch Kontextmenüeintrag“ | grün |
| Klickweg Schaltfläche → Dialog „alle indexierbaren“ → Einwilligung → Voranschlag (`Items` = URLs im Dialog) → Start → Zeilen im Tab | P „Klickweg (Profil mit Title-Vorschlägen)“ | grün |
| Derselbe Klickweg mit dem Standardprofil | P „Klickweg (Standardprofil)“ | **rot (B1)** |
| Tastatur: Fokus bleibt im Dialog, Reihenfolge Elemente → Geltungsbereich → Datei, Abbrechen/Weiter erreichbar, Escape schließt, Fokus zurück, Enter öffnet erneut | P „Tastatur: …“ | grün |
| axe ohne critical/serious (Dialog und Kopf des Bereichs), en und de | P „axe: …“ | grün |

## Befunde

**B1 (hoch) – Einwilligung fehlt für Elemente, die im Profil nicht aktiv sind.** Der Dialog belegt die Elemente aus dem Profil vor.
Ist dort keines aktiv, wählt er Title (`profileElements` in `features/ai/suggestions/start.ts`). Das Standardprofil hat
`ai.suggestions.title = false` und `meta = false`, also trifft das jede neue Installation. Die Einwilligungsanfragen kommen aus
`flow_fields(cfg)` (`crates/os-app/src/commands/ai_suggest.rs`), und die nimmt nur die im Profil aktiven Elemente. Ein Element,
das nur im Dialog gewählt wird, erscheint deshalb nicht in `ai.consentStatus.requests`, und `startAiRun` zeigt keinen Dialog
„Datenfluss bestätigen“. `grant_keys` (`ai_consent.rs`) lehnt Schlüssel ohne Zeile in der Übersicht ab. Die Einwilligung lässt
sich also auch auf anderem Weg nicht erteilen. Folge: Nach „Weiter“ kommt direkt der Kostenvoranschlag, der Lauf startet und kann
nichts senden. Es geht kein Request ohne Einwilligung hinaus (R `without_consent_no_request` grün), aber der Klickweg aus K4-105
endet ohne Ergebnis. Dasselbe gilt für ein Profil mit nur Title und dem Element Meta Description im Dialog.
- Rote Tests: R `consent_is_requested_for_the_elements_chosen_in_the_dialog`
  (Meldung: `Profil ohne Vorschläge + Title → []; Profil nur Title + Meta Description → ["suggest-title"]`), P „Klickweg
  (Standardprofil)“ in Chromium und WebKit (`Confirm data flow` erscheint nicht, Zeile 139).

**B2 (niedrig) – falscher Sperrgrund bei laufendem Crawl.** Schaltfläche und Kontextmenüeintrag zeigen den Grund „While the crawl
is running, AI works along automatically.“ (de „Während der Crawl läuft, arbeitet die KI automatisch mit.“). Der Text stammt aus
der Sperre der Decision-Läufe: `startBlocked` → `availability` in `features/ai/decisions/run/model.ts`, Schlüssel
`ai-run-crawl-running`. Für Vorschläge stimmt er nicht. AI-071 (Nachtrag K4-32, „Nicht anwendbar in 1.1“): Vorschläge laufen in
1.1 nicht während eines Crawls, die automatische Ausführung gilt nur für Decision-Fragen.
- Roter Test: V „laufender Crawl: der Grund behauptet keine automatische Mitarbeit der KI an den Vorschlägen“.

**B3 (Gate) – `cargo fmt --all --check` rot am Kopf 2bac0941.** Das Log nennt `crates/os-app/src/commands/ai_suggest.rs:1304` und
`crates/os-app/tests/ai_suggest_estimate_scope.rs` (Zeilen 28, 73, 80, 85, 98). Beide Dateien gehören dem Bauer und wurden nicht
angefasst. Meine eigenen Dateien sind formatiert (`rustfmt --check` grün). Kein Test, Beleg ist `v01c-tests-fmt.log` (Lauf 2).

## Gegenprobe

Lauf 2, auf dem Mini, nicht committet: In `estimate_entries` (`ai_suggest.rs`) wurde
`scope: last.map(|p| p.scope).unwrap_or_default()` ersetzt durch `scope: { let _ = last; Scope::default() }`. Der Schätzer
ignorierte damit den Geltungsbereich der Planung. Ergebnis: 5 rot, 10 grün. Rot waren `estimate_items_equal_requests_…`
(Abweichungen z. B. „alle indexierbaren ["title"]: Planung 12, Voranschlag Items 7, Lauf 12“), `seven_selected_urls_…`,
`all_indexable_differs_…`, `estimate_follows_the_last_planning_…` und `declined_estimate_sends_nothing`. Danach wurde die Datei
zurückkopiert (`grep -c "let _ = last"` = 0), und der Nachlauf war 15/15 grün.

## Unklarheiten der Spec

- **U1 Fehlerhafte Fokus-Begriff-Datei:** Die Spec legt nicht fest, ob eine Datei ohne gültige Zeile `Address,Keyword` abgelehnt
  wird. Das Produkt antwortet ohne Fehler mit `imported = 0`. Aus dem Code (nicht getestet): `replace_focus` löscht dabei alle
  vorher importierten Fokus-Begriffe. Der Test prüft nur, dass nichts übernommen und nichts gesendet wird.
- **U2 Angebotene Geltungsbereiche:** K4-105 nennt vier Bereiche. Das Produkt blendet „markierte URLs“ ohne Auswahl und „Segment“
  ohne Segmente aus. Ob sie dann fehlen oder ausgegraut stehen sollen, sagt die Spec nicht. Geprüft wurde mit Auswahl und Segment.
- **U3 Kontextmenüeintrag ohne markierte URLs:** Der Eintrag ist aktiv und öffnet den Dialog mit „markierte URLs“ und leerer Liste
  (0 Einträge, „Weiter“ gesperrt). Die Spec schweigt dazu.
- **U4 „unmittelbar vorangehende Planung desselben Fensters“:** Das Produkt übernimmt die Planung nur bei gleichen `tasks`, sonst
  rechnet es mit dem Standard-Geltungsbereich. Für eine abweichende Aufgabenliste legt die Spec nichts fest.
- **U5 Auswahl nach dem Kontextmenü:** Nach dem Wechsel in „AI Suggestions“ ist die Tabellenauswahl leer (Lauf 3 beobachtet). Der
  Dialog behält die 7 URLs. Die Spec verlangt nichts dazu.
- **U6 `ai.costEstimate` bei Schalter aus:** Der Aufruf liefert einen leeren Abschnitt ohne Vorschlagszeile, keinen Fehler. Die
  Spec verlangt „nichts von der KI, keine Requests“, keinen Fehler. Geprüft ist deshalb nur „keine Vorschlagszeile, 0 Requests“.

## Nicht geprüft

- „Stoppen“ eines Vorschlagslaufs über die Leiste „KI-Lauf“. Im Klickweg wird nur aufgeräumt, das Ende wird nicht abgewartet.
- Ergebnisse eines Laufs gegen den ai-mock aus der Oberfläche (der Mock läuft nur im Rust-Prozess, bekannt). Im Browser endet der
  Weg beim gestarteten Lauf mit Zeilen im Tab.
- Geltungsbereich „Segment“ und Import der Fokus-Datei über die Oberfläche (nur im Kern geprüft).
- Neuzuordnung einer veralteten Segmentzuordnung vor Voranschlag und Lauf (AI-020 Nachtrag (b)).
- „kein Vorschlagslauf über CLI/MCP in 1.1“.
- Workspace-Gesamtlauf (nach den Regeln nur gezielte Ziele).

## Läufe (Mac mini, Baum `wt/ai-d03`, unter `heavy.lock`)

| Lauf | Zeit (`date`) | Schritte → Exit-Codes |
|---|---|---|
| 1 `v01c-tests-run1.log` | 17:02:28 – 17:03:43 | `cargo test -p os-app --test acceptance_v01c` 0 (15/15); `npm ci` 0; typecheck 0; Vitest 1 (2 rot: Testaufbau Tabwechsel – danach korrigiert – und B2) |
| 2 `v01c-tests-run2.log` | 17:04:46 – 17:17:49 | `cargo fmt --all --check` 1 (B3); Vitest 1 (nur B2); `check:static` 0; `cargo clippy -p os-app --all-targets -D warnings` 0; Bridge 0; Werkzeuge 0; `--list` 0 (8 Tests); Playwright 1 (Testaufbau: verdecktes Optionsfeld, danach korrigiert); Gegenprobe 5 rot; Nachlauf nach Zurücksetzen 15/15 grün |
| 3 `v01c-tests-run3.log` | 17:18:26 – 17:20:12 | typecheck 0; Bridge 0; Playwright 1 (Testaufbau; Befund B1 erstmals sichtbar) |
| 4 `v01c-tests-run4.log` | 17:22:01 – 17:30:15 | Rust 101 (16 grün, 1 rot = B1); clippy 0; rustfmt eigene Datei 0; typecheck 0; Vitest 1 (14 grün, 1 rot = B2); `check:static` 0; Bridge 0; Playwright 1 (Testaufbau Tastatur/Aufräumen, danach korrigiert; B1) |
| 5 `v01c-tests-run5.log` | 17:31:07 – 17:32:25 | typecheck 0; `check:static` 0; Playwright 1: 8 grün, 2 rot = „Klickweg (Standardprofil)“ Chromium und WebKit (B1) |

Endstand: Rust 16/17 (rot: B1), Vitest 14/15 (rot: B2), Playwright 8/10 (rot: B1 in beiden Engines). Rote Tests belegen Befunde
und bleiben stehen.
