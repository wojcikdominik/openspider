#!/usr/bin/env python3
"""Welche macOS-arm64-Jobs hat der Push-Lauf desselben Commits schon bestanden? (Nächtlicher Lauf, 25.12.2026)

Eingabe (stdin): je Zeile ein JSON-Objekt {"name", "conclusion", "run_attempt"} aus der Jobliste des Push-Laufs, alle Versuche.
Ausgabe: `ci=`, `haelften=` und `abdeckung=` mit true oder false. Es zählt der letzte Versuch mit Ergebnis; ein Abbruch ohne
Ergebnis („cancelled“, etwa ohne freien Runner) zählt nicht. Im Zweifel false: Der Job läuft dann wie bisher.
Prüfung: `scripts/ci/schon-geprueft.py --selftest`.
"""
import json
import sys

TEILE = {
    "ci": ["ci (macos-arm64)"],
    "haelften": ["ci-tests-b (macos-arm64, Hälfte A)", "ci-tests-b (macos-arm64, Hälfte B)"],
    "abdeckung": ["spec-coverage"],
}


def auswerten(zeilen):
    stand = {}
    for job in sorted((json.loads(z) for z in zeilen if z.strip()), key=lambda j: j["run_attempt"]):
        if job["conclusion"] not in (None, "cancelled", "skipped"):
            stand[job["name"]] = job["conclusion"]
    return {teil: all(stand.get(n) == "success" for n in namen) for teil, namen in TEILE.items()}


def selftest():
    def j(name, conclusion, versuch=1):
        return json.dumps({"name": name, "conclusion": conclusion, "run_attempt": versuch})

    a, b = TEILE["haelften"]
    nichts = {"ci": False, "haelften": False, "abdeckung": False}
    assert auswerten([]) == nichts
    assert auswerten([j("ci (macos-arm64)", "success"), j(a, "success"), j(b, "success"), j("spec-coverage", "success")]) == {
        "ci": True, "haelften": True, "abdeckung": True}
    # Eine Hälfte ohne Runner: beide laufen nachts.
    assert auswerten([j(a, "success"), j(b, "cancelled")]) == nichts
    # Erst rot, dann grün, und umgekehrt: der letzte Versuch zählt, auch bei anderer Reihenfolge der Eingabe.
    assert auswerten([j("ci (macos-arm64)", "success", 2), j("ci (macos-arm64)", "failure", 1)])["ci"]
    assert not auswerten([j("ci (macos-arm64)", "failure", 2), j("ci (macos-arm64)", "success", 1)])["ci"]
    # Noch laufend, abgebrochen und andere Plattformen zählen nicht.
    assert auswerten([j("ci (macos-arm64)", None), j("ci (windows-x64)", "success"), j("spec-coverage", "timed_out")]) == nichts
    print("schon-geprueft: Selbsttest in Ordnung")


if __name__ == "__main__":
    if sys.argv[1:] == ["--selftest"]:
        selftest()
    else:
        for teil, ok in auswerten(sys.stdin).items():
            print(f"{teil}={'true' if ok else 'false'}")
