#!/usr/bin/env bash
# Zeitbudgets im Release-Profil (fix-ai037-zeitbudget, Entscheidung des Orchestrators vom 02.12.2026): Tests, deren Grenze die
# Spec im Release-Build auf der Referenzhardware festlegt (07, Vorbemerkung „Zeitbudgets dieser Spec … werden im Release-Build
# auf der Referenzhardware gemessen“; 08 AI-037 verweist auf 07 PERF-004). Im Dev-Profil sind diese Tests per
# `#[cfg_attr(debug_assertions, ignore = "Benchmark: …")]` als Benchmark ignoriert; die Dev-Spur `scripts/ci/zeitbudget.sh`
# zeigt sie dort als ignoriert, den Korrektheitsteil prüft ein eigener Test im Hauptlauf.
#
# Teil des Gates auf dem Mac mini (Referenzhardware, Gate vor jedem Release; Nutzerentscheidung vom 25.11.2026), nicht der
# GitHub-CI: deren Runner sind für Laufzeitbudgets zu ungleichmäßig und unter macOS knapp an Platz für einen zweiten
# Release-Bau. Ausführung seriell ohne parallele Last (`--test-threads=1`); der Exit-Code ist der des Testlaufs.
#
# Aufruf:  scripts/ci/zeitbudget-release.sh [--list] [-- <weitere libtest-Argumente>]
#   --list        statt auszuführen nur die cargo-Argumente ausgeben
#
# Heute drei Budgets: 08 AI-037 (Schwellwertänderung bei 100.000 Zeilen < 3 s, Weg der App) in
# crates/os-app/tests/ai037_zeitbudget.rs und 04 INTEG-186 (Cluster-Diagramm, 10.000 Punkte in höchstens 30 s) in
# crates/os-analyze/tests/semantic_cluster.rs, dazu 06 OUT-289 (5-MB-Seite als Markdown in höchstens 1 s) in
# crates/os-parse/tests/markdown.rs und crates/os-export/tests/acceptance_markdown_export.rs. Der Release-Bau legt `target/release` an (rund 3 GB); wer ihn nur für diese Messung
# braucht, entfernt ihn danach wieder.

set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
cd "$ROOT"

list=0
extra=()
while [ $# -gt 0 ]; do
  case "$1" in
    --list) list=1 ;;
    --) shift; extra=("$@"); break ;;
    *) printf '::error::zeitbudget-release.sh: unbekanntes Argument %s\n' "$1" >&2; exit 2 ;;
  esac
  shift
done

args=(test --release --locked -p os-app -p os-analyze -p os-parse -p os-export --test ai037_zeitbudget --test semantic_cluster --test markdown --test acceptance_markdown_export -- zeitbudget:: --test-threads=1 ${extra[@]+"${extra[@]}"})
echo "Zeitbudgets im Release-Profil: cargo ${args[*]}"
if [ "$list" -eq 1 ]; then exit 0; fi
exec cargo "${args[@]}"
