#!/usr/bin/env bash
# Zeitbudget-Spur (fix-budget-lane, Entscheidung des Nutzers vom 30.11.2026): Tests, die eine gemessene Wanduhr-Dauer gegen
# eine feste Grenze prüfen, stehen je Datei im Modul `zeitbudget`. Der Hauptlauf überspringt sie (`-- --skip zeitbudget::`);
# dieses Skript führt sie ohne parallele Last aus: nur die Testziele, die ein Modul `zeitbudget` enthalten, und darin ein Test
# nach dem anderen (`--test-threads=1`; cargo startet die Testprogramme ohnehin nacheinander). Die Grenzen bleiben unverändert.
#
# Aufruf:  scripts/ci/zeitbudget.sh <Paketauswahl wie beim Hauptlauf> [-- <weitere libtest-Argumente>]
#   Paketauswahl: --workspace [--exclude <paket> ...] | -p <paket> [-p <paket> ...]
#   Beispiele:    scripts/ci/zeitbudget.sh -p os-app
#                 scripts/ci/zeitbudget.sh --workspace --exclude os-app
#                 scripts/ci/zeitbudget.sh --workspace --exclude openspider-desktop -- --skip <name>
#   --list        statt auszuführen nur die cargo-Argumente ausgeben
#   --bauen       dieselben Testziele nur bauen, nicht ausführen: eigener Schritt vor der Spur, wenn der Hauptlauf dazwischen
#                 selbst cargo gestartet hat (Tests bauen `crawl_child`). `ring` hängt an CARGO_*-Variablen, die cargo seinen
#                 Kindprozessen setzt; danach baut der nächste Aufruf `ring` und alles darüber neu (27.12.2026: 6 von 10 min).
#   --nur-ziele "<cargo-Zielauswahl>"
#                 nur Budget-Ziele, die auch in dieser Zielauswahl stehen (`--test <ziel>` bzw. `--lib`; andere Angaben wie
#                 `--bins` werden ignoriert). Für die os-app-Hälften unter macOS (21.12.2026): nach dem Löschen der
#                 Testprogramme der einen Hälfte darf die Spur der anderen nichts neu bauen, z. B.
#                 scripts/ci/zeitbudget.sh -p os-app --nur-ziele "$(scripts/ci/os-app-haelften.sh --cargo-args A)"
#                 Die Namen gelten für alle ausgewählten Pakete. Ohne die Option ist die Auswahl unverändert.
#
# Dieselbe Paketauswahl wie im Hauptlauf hält die Feature-Auflösung gleich: cargo baut nichts neu, die Testprogramme aus dem
# vorangehenden `--no-run` werden wiederverwendet. Ausgewählt werden die Ziele per `--test <datei>` bzw. `--lib`; Doctests laufen
# dabei nicht (sie laufen im Hauptlauf). Läuft eine Datei in einem Sammelprogramm (scripts/ci/testbuendel.py), wird dieses
# ausgewählt, nicht die Datei als eigenes Programm. Fehlt in der Auswahl jedes Budget-Ziel, endet das Skript ohne Lauf mit 0.

set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
cd "$ROOT"

workspace=0
list=0
build=0
only=""
only_set=0
includes=()
excludes=()
extra=()
while [ $# -gt 0 ]; do
  case "$1" in
    --workspace) workspace=1 ;;
    --exclude) shift; excludes+=("$1") ;;
    -p | --package) shift; includes+=("$1") ;;
    --list) list=1 ;;
    --bauen) build=1 ;;
    --nur-ziele) shift; [ $# -gt 0 ] || { printf '::error::zeitbudget.sh: --nur-ziele ohne Zielauswahl\n' >&2; exit 2; }
                 only=" $(printf '%s' "$1" | tr -s '[:space:]' ' ') "; only_set=1 ;;
    --) shift; extra=("$@"); break ;;
    *) printf '::error::zeitbudget.sh: unbekanntes Argument %s\n' "$1" >&2; exit 2 ;;
  esac
  shift
done
if [ "$workspace" -eq 0 ] && [ ${#includes[@]} -eq 0 ]; then
  printf '::error::zeitbudget.sh: --workspace oder -p <paket> angeben\n' >&2
  exit 2
fi

# Paketname aus dem Manifest des nächsten Paketordners oberhalb der Datei.
package_of() {
  local dir
  dir="$(dirname "$1")"
  while [ ! -f "$dir/Cargo.toml" ] || ! grep -q '^\[package\]' "$dir/Cargo.toml"; do
    dir="$(dirname "$dir")"
    [ "$dir" != "." ] && [ "$dir" != "/" ] || return 1
  done
  sed -n '/^\[package\]/,/^\[/{s/^name *= *"\([^"]*\)".*/\1/p;}' "$dir/Cargo.toml" | head -n 1
  printf '%s\n' "$dir"
}

# Testziel einer Datei tests/<ziel>.rs: das Sammelprogramm, das sie einbindet, sonst sie selbst.
target_of() {
  local dir="$1" stem="$2" main
  for main in "$dir"/tests/*/main.rs; do
    [ -f "$main" ] || continue
    if grep -qxF "#[path = \"../$stem.rs\"]" "$main"; then
      basename "$(dirname "$main")"
      return 0
    fi
  done
  printf '%s\n' "$stem"
}

selected() {
  local pkg="$1" p
  if [ "$workspace" -eq 1 ]; then
    for p in ${excludes[@]+"${excludes[@]}"}; do [ "$p" = "$pkg" ] && return 1; done
    return 0
  fi
  for p in "${includes[@]}"; do [ "$p" = "$pkg" ] && return 0; done
  return 1
}

targets=()
lib=0
packages=""
while IFS= read -r file; do
  info="$(package_of "$file")" || continue
  pkg="$(printf '%s\n' "$info" | sed -n 1p)"
  dir="$(printf '%s\n' "$info" | sed -n 2p)"
  selected "$pkg" || continue
  rel="${file#"$dir"/}"
  case "$rel" in
    tests/*/*) printf '::error::zeitbudget.sh: Modul zeitbudget in %s – nur in tests/<ziel>.rs oder src/ unterstützt\n' "$file" >&2; exit 2 ;;
    tests/*.rs) t="${rel#tests/}"; t="$(target_of "$dir" "${t%.rs}")"
                case " ${targets[*]+"${targets[*]}"} " in *" --test $t "*) ;; *) targets+=(--test "$t") ;; esac ;;
    src/*) lib=1 ;;
    *) printf '::error::zeitbudget.sh: Modul zeitbudget in %s – Ort nicht unterstützt\n' "$file" >&2; exit 2 ;;
  esac
  case " $packages " in *" $pkg "*) ;; *) packages="$packages $pkg" ;; esac
done < <(grep -rlE '^[[:space:]]*mod zeitbudget[[:space:]]*\{' crates apps/desktop/src-tauri --include='*.rs' | LC_ALL=C sort)

if [ "$lib" -eq 1 ]; then targets+=(--lib); fi
if [ "$only_set" -eq 1 ]; then
  kept=()
  i=0
  while [ "$i" -lt ${#targets[@]} ]; do
    case "${targets[$i]}" in
      --test) t="${targets[$((i + 1))]}"
              case "$only" in *" --test $t "*) kept+=(--test "$t") ;; esac
              i=$((i + 2)) ;;
      *) case "$only" in *" ${targets[$i]} "*) kept+=("${targets[$i]}") ;; esac
         i=$((i + 1)) ;;
    esac
  done
  targets=(${kept[@]+"${kept[@]}"})
fi
if [ ${#targets[@]} -eq 0 ]; then
  echo "Zeitbudget-Spur: keine Budget-Tests in dieser Paketauswahl"
  exit 0
fi

selection=()
if [ "$workspace" -eq 1 ]; then
  selection+=(--workspace)
  for p in ${excludes[@]+"${excludes[@]}"}; do selection+=(--exclude "$p"); done
else
  for p in "${includes[@]}"; do selection+=(-p "$p"); done
fi

if [ "$build" -eq 1 ]; then
  args=(test --locked --no-run "${selection[@]}" "${targets[@]}")
  echo "Zeitbudget-Spur, nur bauen (Pakete:$packages): cargo ${args[*]}"
  if [ "$list" -eq 1 ]; then exit 0; fi
  exec cargo "${args[@]}"
fi

args=(test --locked --no-fail-fast "${selection[@]}" "${targets[@]}" -- zeitbudget:: --test-threads=1 ${extra[@]+"${extra[@]}"})
echo "Zeitbudget-Spur (Pakete:$packages): cargo ${args[*]}"
if [ "$list" -eq 1 ]; then exit 0; fi
exec cargo "${args[@]}"
