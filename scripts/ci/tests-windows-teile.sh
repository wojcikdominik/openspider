#!/usr/bin/env bash
# Rust-Tests unter Windows in vier Teilen auf vier Jobs (.github/workflows/ci.yml, 25.12.2026, vierter Teil 28.12.2026). Im CI-Lauf 51668211615
# lief der Testschritt des Jobs `ci` ohne hängenden Test in seine Grenze von 50 min (im Lauf davor 49 min). Nach den
# Entscheidungen des Nutzers vom 17.12. und 21.12.2026 wird in solchen Fällen der Job geteilt, nicht die Grenze angehoben.
# Diese Datei ist die einzige Quelle der Paketauswahl; Bau, Tests und Zeitbudget-Spur benutzen dieselbe.
#
# Aufruf:  scripts/ci/tests-windows-teile.sh --check               prüft die Teilung (Fehler: Exit 1), nennt die Zahlen
#          scripts/ci/tests-windows-teile.sh --cargo-args A|B|C|D  cargo-Paketauswahl in einer Zeile
#
# Teil A (Job `ci`) ist der ganze Rest (`--workspace --exclude …`): Ein neues Crate läuft damit von selbst dort und kann nicht
# herausfallen. Teil B, C und D (Job `ci-tests-b`) nennen ihre Crates.
#
# Gemessene Ausführung unter Windows (24.12.2026, Läufe 51641804622 und 51668211615): A rund 25 min (os-engine 880 s mit
# Rendering, os-mcp 212 s, os-integrations 184 s, übrige zusammen rund 200 s), B 34 min (os-app 1183 s, os-analyze 458 s,
# os-ai 348 s, os-export 104 s), C rund 25 min (os-cli 1020 s, os-store 442 s).
#
# 28.12.2026: Im Lauf 52194349464 lief Teil B ohne hängenden Test in die 50 min (os-app 34 min, os-analyze und os-export
# 11 min, os-ai 8 min). os-app ist seither allein in Teil B, die drei anderen sind Teil D.

set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
cd "$ROOT"

TEIL_B=(os-app)
TEIL_C=(os-cli os-store)
TEIL_D=(os-ai os-analyze os-export)

usage() {
  printf '::error::tests-windows-teile.sh: Aufruf --check | --cargo-args A|B|C|D\n' >&2
  exit 2
}

cargo_args() {
  local p out=""
  case "$1" in
    A) out="--workspace"; for p in "${TEIL_B[@]}" "${TEIL_C[@]}" "${TEIL_D[@]}"; do out="$out --exclude $p"; done ;;
    B) for p in "${TEIL_B[@]}"; do out="$out -p $p"; done ;;
    C) for p in "${TEIL_C[@]}"; do out="$out -p $p"; done ;;
    D) for p in "${TEIL_D[@]}"; do out="$out -p $p"; done ;;
    *) usage ;;
  esac
  printf '%s\n' "${out# }"
}

case "${1:-}" in
  --cargo-args) [ $# -eq 2 ] || usage; cargo_args "$2"; exit 0 ;;
  --check) [ $# -eq 1 ] || usage ;;
  *) usage ;;
esac

# Unbekannte Namen meldet cargo bei --exclude nur als Warnung, ein doppelt genanntes Crate liefe zweimal.
cargo metadata --locked --no-deps --format-version 1 | python3 -c '
import json, sys

meta = json.load(sys.stdin)
members = set(meta["workspace_members"])
every = {p["name"] for p in meta["packages"] if p["id"] in members}
b, c, d = (a.split() for a in sys.argv[1:4])
named = b + c + d
problems = ["Paket %s gibt es im Workspace nicht" % n for n in sorted(set(named) - every)]
problems += ["Paket %s ist mehrfach genannt" % n for n in sorted({n for n in named if named.count(n) > 1})]
rest = every - set(named)
if not (b and c and d and rest):
    problems.append("ein Teil ist leer (A %d, B %d, C %d, D %d)" % (len(rest), len(b), len(c), len(d)))
print("Workspace: %d Pakete = A %d + B %d + C %d + D %d" % (len(every), len(rest), len(b), len(c), len(d)))
print("Teil A: %s" % " ".join(sorted(rest)))
print("Teil B: %s" % " ".join(b))
print("Teil C: %s" % " ".join(c))
print("Teil D: %s" % " ".join(d))
for p in problems:
    print("::error::tests-windows-teile.sh: " + p, file=sys.stderr)
sys.exit(1 if problems else 0)
' "${TEIL_B[*]}" "${TEIL_C[*]}" "${TEIL_D[*]}"
