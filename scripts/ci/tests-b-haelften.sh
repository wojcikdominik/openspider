#!/usr/bin/env bash
# Rust-Tests Teil 2 unter macOS (alle Crates außer os-app, Job `ci-tests-b-macos` in .github/workflows/ci.yml) in zwei
# Hälften (24.12.2026): Unter macos-arm64 lief der Testschritt auf int/1222 ohne hängenden Test in seine Grenze von 60 min.
# Nach den Entscheidungen des Nutzers vom 17.12. und 21.12.2026 wird in solchen Fällen der Job geteilt, nicht die Grenze
# angehoben. Für macOS Intel gilt dieselbe Hälfte A; Hälfte B ist dort seit 30.12.2026 noch einmal geteilt (B1 und B2): Im
# Nachtlauf 52711167386 lief ihr Testschritt ohne hängenden Test in seine 90 min. Diese Datei ist die einzige Quelle der Paketauswahl; Bau, Tests und
# Zeitbudget-Spur benutzen dieselbe.
#
# Aufruf:  scripts/ci/tests-b-haelften.sh --check                     prüft die Teilung (Fehler: Exit 1), nennt die Zahlen
#          scripts/ci/tests-b-haelften.sh --cargo-args A|B|B1|B2|alle cargo-Paketauswahl in einer Zeile
#                                                                     (`alle`: Vergleichswert für --check)
#
# Hälfte A nennt ihre Crates, Hälfte B ist der ganze Rest (`--workspace --exclude …`): Ein neues Crate läuft damit von selbst
# in Hälfte B und kann nicht herausfallen. B2 nennt ebenfalls ihre Crates, B1 ist der Rest von B. `alle` ist Teil 2 ungeteilt. `--check` liest die erzeugten Auswahlen wieder ein und
# vergleicht sie mit den Paketen des Workspace (`cargo metadata`) sowie mit den Zielen der Zeitbudget-Spur (zeitbudget.sh).

set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
cd "$ROOT"

# Gemessen im CI-Lauf 51451395120 (int/1222, 20505480e, macos-arm64, Ausführung je Crate): os-engine 1175 s und os-cli 810 s,
# zusammen rund 33 min; alle übrigen bis zum Abbruch 1578 s, dazu der abgeschnittene Rest (os-render, os-sched, os-store,
# os-testsite, os-url, Doctests; auf main rund 170 s), zusammen rund 30 min.
HAELFTE_A=(os-cli os-engine)

# Nur macOS Intel. Gemessen im Nachtlauf 52711167386 (30cbd6c8e, macos-x64) bis zum Abbruch: os-analyze 18, os-export 17,
# os-ai 14 min, zusammen rund 49 min; alle übrigen von Hälfte B rund 43 min, dazu der abgeschnittene Rest (os-store ab dem
# zweiten Sammelprogramm, os-testsite, os-url, Doctests).
HAELFTE_B2=(os-ai os-analyze os-export)

usage() {
  printf '::error::tests-b-haelften.sh: Aufruf --check | --cargo-args A|B|B1|B2|alle\n' >&2
  exit 2
}

cargo_args() {
  local p out
  case "$1" in
    A) out=""; for p in "${HAELFTE_A[@]}"; do out="$out -p $p"; done; printf '%s\n' "${out# }" ;;
    B) out="--workspace --exclude os-app"; for p in "${HAELFTE_A[@]}"; do out="$out --exclude $p"; done; printf '%s\n' "$out" ;;
    B1) out="$(cargo_args B)"; for p in "${HAELFTE_B2[@]}"; do out="$out --exclude $p"; done; printf '%s\n' "$out" ;;
    B2) out=""; for p in "${HAELFTE_B2[@]}"; do out="$out -p $p"; done; printf '%s\n' "${out# }" ;;
    alle) printf '%s\n' "--workspace --exclude os-app" ;;
    *) usage ;;
  esac
}

case "${1:-}" in
  --cargo-args) [ $# -eq 2 ] || usage; cargo_args "$2"; exit 0 ;;
  --check) [ $# -eq 1 ] || usage ;;
  *) usage ;;
esac

budget() {
  # shellcheck disable=SC2046 # Paketauswahl absichtlich in Wörter zerlegt
  scripts/ci/zeitbudget.sh $(cargo_args "$1") --list
}

meta="$(cargo metadata --locked --no-deps --format-version 1)"
printf '%s' "$meta" | python3 -c '
import json, re, sys

meta = json.load(sys.stdin)
members = set(meta["workspace_members"])
names = [p["name"] for p in meta["packages"] if p["id"] in members]
every = set(names)
problems = []
if len(names) != len(every):
    problems.append("doppelte Paketnamen im Workspace")

def packages(label, args):
    """Pakete, die cargo bei dieser Auswahl nimmt; unbekannte Namen sind ein Fehler (cargo warnt bei --exclude nur)."""
    words, chosen, excluded, whole = args.split(), set(), set(), False
    while words:
        word = words.pop(0)
        if word == "--workspace":
            whole = True
        elif word in ("-p", "--exclude") and words:
            (chosen if word == "-p" else excluded).add(words.pop(0))
        else:
            problems.append("%s: unbekanntes Argument %s" % (label, word))
    for name in sorted((chosen | excluded) - every):
        problems.append("%s: Paket %s gibt es im Workspace nicht" % (label, name))
    return (every if whole else chosen) - excluded

def budget(text):
    """(Pakete, Ziele) der Zeitbudget-Spur aus der Ausgabe von zeitbudget.sh --list."""
    m = re.match(r"Zeitbudget-Spur \(Pakete:([^)]*)\): cargo (.*)", text)
    if not m:
        return set(), set()
    return set(m[1].split()), set(re.findall(r"--test \S+|--lib", m[2]))

a, b, rest, b1, b2 = (packages(n, v) for n, v in zip(("Hälfte A", "Hälfte B", "alle", "B1", "B2"), sys.argv[1:6]))
if a & b:
    problems.append("in beiden Hälften: %s" % sorted(a & b))
if a | b != rest:
    problems.append("Hälften und ungeteilter Teil 2 weichen ab: %s" % sorted((a | b) ^ rest))
if rest | {"os-app"} != every or "os-app" in rest:
    problems.append("Teil 2 und os-app zusammen sind nicht genau der Workspace: %s" % sorted((rest | {"os-app"}) ^ every))
if not a or not b:
    problems.append("eine Hälfte ist leer (A %d, B %d)" % (len(a), len(b)))
if b1 & b2 or b1 | b2 != b or not b1 or not b2:
    problems.append("B1 und B2 ergeben zusammen nicht genau Hälfte B: doppelt %s, Abweichung %s" % (sorted(b1 & b2), sorted((b1 | b2) ^ b)))
(pa, ta), (pb, tb), (pr, tr), (p1, t1), (p2, t2) = map(budget, sys.argv[6:11])
if pa & pb or pa | pb != pr or not pa <= a or not pb <= b:
    problems.append("Zeitbudget-Spur, Pakete: A %s, B %s, alle %s" % (sorted(pa), sorted(pb), sorted(pr)))
if ta | tb != tr:
    problems.append("Zeitbudget-Spur, Ziele weichen ab: %s" % sorted((ta | tb) ^ tr))
if p1 & p2 or p1 | p2 != pb or t1 | t2 != tb:
    problems.append("Zeitbudget-Spur, B1 und B2 weichen von B ab: B1 %s, B2 %s" % (sorted(p1), sorted(p2)))

print("Workspace: %d Pakete = os-app + Teil 2 (%d)" % (len(every), len(rest)))
print("Hälfte A (%d): %s" % (len(a), " ".join(sorted(a))))
print("Hälfte B (%d): %s" % (len(b), " ".join(sorted(b))))
print("Nur Intel: B1 (%d) und B2 (%d): %s" % (len(b1), len(b2), " ".join(sorted(b2))))
print("Zeitbudget-Spur: %d Pakete, A %d, B %d" % (len(pr), len(pa), len(pb)))
if problems:
    for p in problems:
        print("::error::tests-b-haelften.sh: " + p, file=sys.stderr)
    sys.exit(1)
' "$(cargo_args A)" "$(cargo_args B)" "$(cargo_args alle)" "$(cargo_args B1)" "$(cargo_args B2)" \
  "$(budget A)" "$(budget B)" "$(budget alle)" "$(budget B1)" "$(budget B2)"
