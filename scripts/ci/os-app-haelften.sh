#!/usr/bin/env bash
# os-app-Tests unter macOS in zwei Hälften (Entscheidung des Nutzers vom 21.12.2026, .github/workflows/ci.yml): Mit rund 250
# Integrationstest-Zielen zu je rund 285–300 MiB lag der Runner macos-15 an der Grenze von rund 88 GiB zusätzlich belegtem
# Platz. Die CI baut und führt erst Hälfte A aus, löscht die Testprogramme, dann Hälfte B. Seit dem 22.12.2026 laufen die
# meisten Dateien in Sammelprogrammen (scripts/ci/testbuendel.py): Aufgeteilt werden nur Ziele, die `cargo test` selbst baut;
# Dateien mit `test = false` stecken in einem Bündel und zählen nicht als eigenes Ziel.
#
# Aufruf:  scripts/ci/os-app-haelften.sh --check            prüft die Teilung (Fehler: Exit 1) und gibt die Zahlen aus
#          scripts/ci/os-app-haelften.sh --list A|B         Integrationstest-Ziele der Hälfte, eines je Zeile
#          scripts/ci/os-app-haelften.sh --cargo-args A|B   cargo-Zielauswahl der Hälfte in einer Zeile:
#                                                           A: --lib --bins --test <ziel> …   B: --test <ziel> …
# Doctests stehen in keiner Auswahl (`--doc` lässt sich nicht mit anderen Zielangaben mischen); die CI ruft sie in Hälfte B
# als eigenes `cargo test -p os-app --doc` auf.
#
# Quelle der Ziele ist `cargo metadata --locked --no-deps` (nicht die Dateien unter tests/). Teilung: Ziele nach Namen
# sortiert (Bytefolge), abwechselnd A, B, A, … – deterministisch, die Hälften unterscheiden sich höchstens um ein Ziel, und
# benachbarte Ziele gleicher Herkunft (acceptance_*, ai_run_*, cmd_* …), die oft ähnlich groß und langsam sind, verteilen
# sich auf beide Hälften. Vollständig und überschneidungsfrei ist das per Konstruktion; `--check` prüft es trotzdem und
# zusätzlich, dass os-app keine Zielart hat, die `cargo test -p os-app` bauen würde, die beiden Auswahlen aber nicht
# (Beispiele, Benchmarks mit `test = true`, lib/bin mit `test = false`).

set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
cd "$ROOT"

usage() {
  printf '::error::os-app-haelften.sh: Aufruf --check | --list A|B | --cargo-args A|B\n' >&2
  exit 2
}

mode="${1:-}"
half="${2:-}"
case "$mode" in
  --check) [ $# -eq 1 ] || usage ;;
  --list | --cargo-args) [ $# -eq 2 ] || usage; case "$half" in A | B) ;; *) usage ;; esac ;;
  *) usage ;;
esac

# python3 wie scripts/ci/read_api_smoke.py (auf den macOS- und Linux-Runnern vorhanden); kein jq.
cargo metadata --locked --no-deps --format-version 1 | python3 -c '
import json, sys

mode, half = sys.argv[1], sys.argv[2]
meta = json.load(sys.stdin)
pkgs = [p for p in meta["packages"] if p["name"] == "os-app"]
if len(pkgs) != 1:
    sys.exit("::error::os-app-haelften.sh: Paket os-app nicht eindeutig in cargo metadata")
targets = pkgs[0]["targets"]

# `test = false`: Die Datei läuft in einem Sammelprogramm; welches, prüft scripts/ci/testbuendel.py --check.
bundled = [t["name"] for t in targets if t["kind"] == ["test"] and not t.get("test", True)]
tests = sorted((t["name"] for t in targets if t["kind"] == ["test"] and t.get("test", True)), key=lambda n: n.encode())
halves = {"A": tests[0::2], "B": tests[1::2]}

if mode == "--list":
    for name in halves[half]:
        print(name)
elif mode == "--cargo-args":
    args = ["--lib", "--bins"] if half == "A" else []
    for name in halves[half]:
        args += ["--test", name]
    print(" ".join(args))
else:
    problems = []
    a, b = set(halves["A"]), set(halves["B"])
    if len(set(tests)) != len(tests):
        problems.append("doppelte Zielnamen")
    if a | b != set(tests):
        problems.append("A und B zusammen sind nicht alle Ziele: %s" % sorted(set(tests) - (a | b)))
    if a & b:
        problems.append("A und B überschneiden sich: %s" % sorted(a & b))
    if bundled and not any("_buendel_" in n for n in tests):
        problems.append("%d Dateien mit test = false, aber kein Sammelprogramm" % len(bundled))
    if not a or not b:
        problems.append("eine Hälfte ist leer (A %d, B %d)" % (len(a), len(b)))
    counts = {}
    for t in targets:
        kind = "/".join(t["kind"])
        counts[kind] = counts.get(kind, 0) + 1
        if kind == "test":
            continue
        if kind == "lib":
            if not t.get("test", True):
                problems.append("lib mit test = false: --lib in Hälfte A würde mehr bauen als heute")
            if not t.get("doctest", True):
                problems.append("lib mit doctest = false: der Aufruf --doc in Hälfte B passt nicht mehr")
        elif kind == "bin":
            if not t.get("test", True):
                problems.append("bin %s mit test = false: --bins in Hälfte A würde mehr bauen als heute" % t["name"])
        elif kind == "bench":
            if t.get("test", False):
                problems.append("bench %s mit test = true: cargo test baut es, die Hälften nicht" % t["name"])
        else:
            problems.append("Zielart %s (%s) ist in den Hälften nicht berücksichtigt" % (kind, t["name"]))
    if counts.get("lib", 0) != 1:
        problems.append("os-app hat nicht genau ein lib-Ziel")
    print("os-app: %d Integrationstest-Ziele (dazu %d Dateien in Sammelprogrammen), Hälfte A %d (+ lib, bins), Hälfte B %d (+ Doctests); Zielarten: %s"
          % (len(tests), len(bundled), len(a), len(b), ", ".join("%s %d" % kv for kv in sorted(counts.items()))))
    if problems:
        for p in problems:
            print("::error::os-app-haelften.sh: " + p, file=sys.stderr)
        sys.exit(1)
' "$mode" "${half:--}"
