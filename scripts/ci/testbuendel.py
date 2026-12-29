#!/usr/bin/env python3
"""Sammelprogramme für Integrationstests (22.12.2026).

Jede Datei `crates/<crate>/tests/<datei>.rs` ist für cargo ein eigenes Testprogramm (je rund 300 MB, unter macOS rund 3 s für
den ersten Start). Ein Bündel `tests/<crate>_buendel_<n>/main.rs` bindet viele dieser Dateien unverändert als Module ein;
im Manifest stehen sie dafür in der Liste `test` mit `test = false`. Folgen:

- `cargo test`, `--tests` und `--all-targets` bauen nur die Bündel und die übrigen Dateien.
- `cargo test -p <crate> --test <datei>` baut und startet weiter genau diese eine Datei.
- Eine neue Datei steht in keiner Liste und läuft von selbst als eigenes Programm.

Einzeln bleiben Dateien mit prozessweitem Zustand: automatisch erkannt (MARKER, auch in eingebundenen Hilfsdateien) oder mit
Grund in scripts/ci/testbuendel-einzeln.txt.

Aufruf:  scripts/ci/testbuendel.py --check      prüft Manifest, Bündel und Marker (Fehler: Exit 1), nennt die Zahlen
         scripts/ci/testbuendel.py --einzeln    listet die einzeln bleibenden Dateien der gebündelten Crates mit Grund
         scripts/ci/testbuendel.py --write      nimmt noch nicht gebündelte Dateien auf und schreibt Manifeste und Bündel;
                                                die vorhandene Aufteilung bleibt, entfernte Dateien fallen heraus
"""
import os
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SINGLES = ROOT / "scripts/ci/testbuendel-einzeln.txt"

# Gebündelte Crates und Zahl ihrer Bündel (rund 10.000 Zeilen je Bündel: mehrere rustc-Läufe nebeneinander statt eines großen).
CRATES = {
    "os-app": 4,
    "os-store": 2,
    "os-analyze": 4,
    "os-engine": 2,
    "os-ai": 5,
    "os-cli": 3,
    "os-export": 2,
    "os-parse": 1,
    "os-mcp": 1,
    "os-model": 1,
    "os-fetch": 1,
    "os-integrations": 1,
    "os-testsite": 1,
}

# Prozessweiter Zustand oder Bezug auf das eigene Programm. Geprüft wird die Datei mit allen eingebundenen Hilfsdateien.
MARKERS = [
    (r"env::(set_var|remove_var)\b", "ändert Umgebungsvariablen"),
    (r"\b(set|take)_hook\(", "ersetzt den Panic-Hook"),
    (r"\btracing(_core|_subscriber)?::(?!(info|warn|error|debug|trace)\b)|\blogging::", "globales Logging (tracing)"),
    (r"\bcurrent_exe\(", "startet sich selbst als Kindprozess"),
    (r"\bset_current_dir\(", "ändert das aktuelle Verzeichnis"),
    (r"\bcrate::", "Pfade mit crate:: setzen die Datei als Wurzel voraus"),
    (r"\b(macro_use|macro_export|no_mangle|global_allocator)\b|\bextern crate\b", "crateweite Deklaration"),
    (r"\blibc::", "Signale oder Systemaufrufe für den ganzen Prozess"),
    (r"thread::current\(\)\s*\.name", "liest den Namen des Testthreads"),
    (r"auto_extension|\bsqlite3_config\b|_heap_limit64", "prozessweite SQLite-Einstellung"),
    (r"\bset_(probe|limit_for_test|window_override|key_fn_override|cache_limit|external_backend|segment_gate|system_probe)\(",
     "setzt eine prozessweite Messung oder Grenze"),
    (r"\bset_\w+_for_tests\(", "setzt einen prozessweiten Testhaken"),
    (r"\bdictionary::configure\(|\bregister_bundle_type\(|\b(release_unused|start_maintenance)\(", "setzt prozessweiten Zustand"),
    (r"\bcrash::", "Absturzbehandlung mit prozessweitem Zustand"),
    (r"\bdiag::\{?[^;]*\b(reset|snapshot)\b", "liest oder leert prozessweite Zähler"),
    (r"\bsecret_store_from_env\(|\bAppConfig::from_env\(", "prozessweiter Geheimnisspeicher"),
    (r"\bquit::confirm\([^;]*?\btrue\s*,?\s*\)|\bconfirmQuit\b[^;]*?\btrue\b|\babort_all\(",
     "beendet eine App und bricht damit alle KI-Läufe des Prozesses ab"),
    (r"\bstatic \w+: *((tokio::sync|std::sync)::)?Mutex<\(\)>", "Tests laufen absichtlich nacheinander (Sperre je Programm)"),
]

# Nur für einzelne Crates: Die erste App eines Prozesses richtet das Logging ein, alle weiteren schreiben in deren Datei
# (os_app::logging::init_for_app). Wer die Logdatei liest, braucht deshalb ein eigenes Programm.
CRATE_MARKERS = {"os-app": [(r"openspider\.log", "liest die Logdatei der ersten App im Prozess")]}

MOD = re.compile(
    r'(?:#\[path\s*=\s*"([^"]+)"\]\s*(?:#\[[^\]]*\]\s*)*)?(?:pub(?:\([^)]*\))?\s+)?\bmod\s+(\w+)\s*;')
ENTRY = re.compile(r'^\s*\{ name = "([^"]+)", test = false \},$', re.M)
BUNDLED = re.compile(r'^#\[path = "\.\./([^"/]+)\.rs"\]\npub mod (\w+);$', re.M)
LIST = re.compile(r'\A(?:#[^\n]*\n)*test = \[\n.*?^\]\n\n', re.M | re.S)


def closure(path):
    """Quelltexte (ohne Kommentarzeilen) der Datei und aller von ihr eingebundenen Module."""
    seen, stack = {}, [(path, True)]
    while stack:
        p, dir_root = stack.pop()
        p = Path(os.path.normpath(p))
        if p in seen or not p.is_file():
            continue
        text = re.sub(r"(?m)^\s*//.*$", "", p.read_text(encoding="utf-8"))
        seen[p] = text
        base = p.parent if dir_root or p.name in ("mod.rs", "lib.rs", "main.rs") else p.parent / p.stem
        for attr, name in MOD.findall(text):
            if attr:
                stack.append((p.parent / attr, True))
            else:
                stack += [(base / f"{name}.rs", False), (base / name / "mod.rs", True)]
    return seen


def marker(crate, path):
    for source, text in sorted(closure(path).items(), key=lambda kv: kv[0] != path):
        for pattern, reason in MARKERS + CRATE_MARKERS.get(crate, []):
            if re.search(pattern, text):
                return reason if source == path else f"{reason} (in {os.path.relpath(source, ROOT)})"
    if path.stem.endswith("zeitbudget"):
        return "Modulname endete auf zeitbudget (Filter --skip zeitbudget::)"
    return None


def singles():
    out = {}
    for line in SINGLES.read_text(encoding="utf-8").splitlines():
        if not line.strip() or line.startswith("#"):
            continue
        name, sep, reason = line.partition("|")
        if not sep or not reason.strip():
            sys.exit(f"::error::{SINGLES.name}: Eintrag ohne Grund: {line}")
        crate, _, stem = name.strip().partition("/")
        out[(crate, stem)] = reason.strip()
    return out


class Crate:
    def __init__(self, name, count):
        self.name, self.count = name, count
        self.dir = ROOT / "crates" / name
        self.manifest = self.dir / "Cargo.toml"
        self.prefix = name.replace("-", "_") + "_buendel_"
        self.files = {p.stem: p for p in sorted((self.dir / "tests").glob("*.rs"))}
        self.excluded = ENTRY.findall(self.manifest.read_text(encoding="utf-8"))
        self.bundles = {}
        for main in sorted((self.dir / "tests").glob("*/main.rs")):
            if main.parent.name.startswith(self.prefix):
                pairs = BUNDLED.findall(main.read_text(encoding="utf-8"))
                self.bundles[main.parent.name] = [stem for stem, _ in pairs]

    def reason(self, stem, listed):
        return listed.get((self.name, stem)) or marker(self.name, self.files[stem])


def check(crates, listed):
    problems, open_files = [], 0
    for c in crates:
        inside = [s for stems in c.bundles.values() for s in stems]
        for stem in sorted(set(inside) | set(c.excluded)):
            where = f"crates/{c.name}/tests/{stem}.rs"
            if stem not in c.files:
                problems.append(f"{where} fehlt, steht aber in Manifest oder Bündel")
                continue
            if c.excluded.count(stem) != 1 or inside.count(stem) != 1:
                problems.append(f"{where}: {c.excluded.count(stem)}-mal mit test = false im Manifest, "
                                f"{inside.count(stem)}-mal in einem Bündel (beides muss genau 1 sein)")
            reason = c.reason(stem, listed)
            if reason:
                problems.append(f"{where} muss einzeln bleiben: {reason}")
        rest = [s for s in c.files if s not in inside]
        loose = [s for s in rest if not c.reason(s, listed)]
        open_files += len(loose)
        print(f"{c.name}: {len(c.files)} Testdateien, {len(inside)} in {len(c.bundles)} Bündeln, {len(rest)} einzeln"
              + (f", davon {len(loose)} noch nicht aufgenommen" if loose else ""))
    names = {c.name for c in crates}
    for manifest in sorted((ROOT / "crates").glob("*/Cargo.toml")):
        if manifest.parent.name not in names and re.search(r"(?m)^\s*test\s*=\s*false|\btest = false \}", manifest.read_text("utf-8")):
            problems.append(f"{manifest.relative_to(ROOT)}: test = false in einem Crate ohne Bündel")
    for crate, stem in listed:
        if not (ROOT / "crates" / crate / "tests" / f"{stem}.rs").is_file():
            problems.append(f"{SINGLES.name}: {crate}/{stem} gibt es nicht")
    if open_files:
        print(f"Hinweis: {open_files} Dateien laufen als eigenes Programm; aufnehmen mit scripts/ci/testbuendel.py --write")
    for p in problems:
        print(f"::error::testbuendel.py: {p}", file=sys.stderr)
    return 1 if problems else 0


def write(crates, listed):
    for c in crates:
        ok = [s for s in c.files if not c.reason(s, listed)]
        size = {s: len(c.files[s].read_text(encoding="utf-8")) for s in ok}
        bundles = {f"{c.prefix}{i}": [] for i in range(1, c.count + 1)}
        for name, stems in c.bundles.items():
            if name in bundles:
                bundles[name] = [s for s in stems if s in size]
        placed = {s for stems in bundles.values() for s in stems}
        for stem in sorted(set(ok) - placed, key=lambda s: (-size[s], s)):
            min(bundles.values(), key=lambda stems: sum(size[s] for s in stems)).append(stem)
        for name, stems in bundles.items():
            stems.sort()
            main = c.dir / "tests" / name / "main.rs"
            main.parent.mkdir(exist_ok=True)
            text = ("//! Sammelprogramm der Integrationstests, geschrieben von scripts/ci/testbuendel.py --write.\n"
                    "//! `pub mod`: Wie als eigenes Programm gelten öffentliche Hilfen einer Datei nicht als ungenutzt.\n"
                    "#![allow(clippy::duplicate_mod)] // Hilfsdateien gehören zu mehreren Testdateien\n\n"
                    '#[path = "../../../../tests/buendel/waechter.rs"]\nmod buendel_waechter;\n')
            text += "".join(f'\n#[path = "../{s}.rs"]\npub mod {s};\n' for s in stems)
            main.write_text(text, encoding="utf-8")
        entries = "".join(f'  {{ name = "{s}", test = false }},\n' for s in sorted(ok))
        head = ("# Testdateien, die in einem Sammelprogramm (tests/*_buendel_*/main.rs) laufen statt als eigenes Programm; geschrieben\n"
                "# von scripts/ci/testbuendel.py --write. Neue Testdateien brauchen hier keinen Eintrag und laufen von selbst.\n"
                f"test = [\n{entries}]\n\n")
        text = c.manifest.read_text(encoding="utf-8")
        old = LIST.match(text)
        # Andere Einträge der Liste (Ziel mit eigenem Pfad) bleiben stehen.
        kept = [line for line in (old.group(0).split("test = [\n", 1)[1].splitlines() if old else [])
                if line.startswith("  ") and not ENTRY.match(line)]
        head = head.replace("test = [\n", "test = [\n" + "".join(f"{line}\n" for line in kept), 1)
        c.manifest.write_text(head + LIST.sub("", text), encoding="utf-8")


def main():
    listed = singles()
    crates = [Crate(n, k) for n, k in CRATES.items()]
    mode = sys.argv[1:]
    if mode == ["--check"]:
        return check(crates, listed)
    if mode == ["--write"]:
        write(crates, listed)
        return check([Crate(n, k) for n, k in CRATES.items()], listed)
    if mode == ["--einzeln"]:
        for c in crates:
            inside = {s for stems in c.bundles.values() for s in stems}
            for stem in c.files:
                if stem not in inside:
                    print(f"{c.name}/{stem} | {c.reason(stem, listed) or 'noch nicht aufgenommen'}")
        return 0
    print(__doc__, file=sys.stderr)
    return 2


if __name__ == "__main__":
    sys.exit(main())
