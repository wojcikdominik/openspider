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
#
# Dieselbe Paketauswahl wie im Hauptlauf hält die Feature-Auflösung gleich: cargo baut nichts neu, die Testprogramme aus dem
# vorangehenden `--no-run` werden wiederverwendet. Ausgewählt werden die Ziele per `--test <datei>` bzw. `--lib`; Doctests laufen
# dabei nicht (sie laufen im Hauptlauf). Fehlt in der Auswahl jedes Budget-Ziel, endet das Skript ohne Lauf mit 0.

set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
cd "$ROOT"

workspace=0
list=0
includes=()
excludes=()
extra=()
while [ $# -gt 0 ]; do
  case "$1" in
    --workspace) workspace=1 ;;
    --exclude) shift; excludes+=("$1") ;;
    -p | --package) shift; includes+=("$1") ;;
    --list) list=1 ;;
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
    tests/*.rs) t="${rel#tests/}"; t="${t%.rs}"
                case " ${targets[*]+"${targets[*]}"} " in *" --test $t "*) ;; *) targets+=(--test "$t") ;; esac ;;
    src/*) lib=1 ;;
    *) printf '::error::zeitbudget.sh: Modul zeitbudget in %s – Ort nicht unterstützt\n' "$file" >&2; exit 2 ;;
  esac
  case " $packages " in *" $pkg "*) ;; *) packages="$packages $pkg" ;; esac
done < <(grep -rlE '^[[:space:]]*mod zeitbudget[[:space:]]*\{' crates apps/desktop/src-tauri --include='*.rs' | LC_ALL=C sort)

if [ "$lib" -eq 1 ]; then targets+=(--lib); fi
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

args=(test --locked --no-fail-fast "${selection[@]}" "${targets[@]}" -- zeitbudget:: --test-threads=1 ${extra[@]+"${extra[@]}"})
echo "Zeitbudget-Spur (Pakete:$packages): cargo ${args[*]}"
if [ "$list" -eq 1 ]; then exit 0; fi
exec cargo "${args[@]}"
