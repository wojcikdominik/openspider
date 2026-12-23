//! Wächter der Sammelprogramme (`crates/<crate>/tests/<crate>_buendel_<n>/main.rs`, scripts/ci/testbuendel.py): Eine
//! Testdatei, die im Manifest mit `test = false` steht, hat kein eigenes Testprogramm im Sammellauf; steht sie dann in
//! keinem Bündel, liefe sie still nicht mehr. Dieser Test wird rot, wenn beide Listen nicht genau übereinstimmen. Neue
//! Testdateien stehen in keiner der beiden Listen und laufen ohne weiteres Zutun als eigenes Programm.

use std::path::Path;

fn manifest_files(manifest: &str) -> Vec<String> {
    let mut files: Vec<String> = manifest
        .lines()
        .filter_map(|l| l.trim().strip_prefix("{ name = \""))
        .filter_map(|l| l.split_once("\", test = false }"))
        .map(|(name, _)| name.to_owned())
        .collect();
    files.sort();
    files
}

fn bundled_files(tests: &Path) -> Vec<String> {
    let mut files = Vec::new();
    for entry in std::fs::read_dir(tests).unwrap() {
        let main = entry.unwrap().path().join("main.rs");
        let Ok(source) = std::fs::read_to_string(&main) else {
            continue;
        };
        let mut lines = source.lines().peekable();
        while let Some(line) = lines.next() {
            let Some(name) = line
                .strip_prefix("#[path = \"../")
                .and_then(|l| l.strip_suffix(".rs\"]"))
                .filter(|name| !name.contains('/'))
            else {
                continue;
            };
            // Direkt darunter die Moduldeklaration ohne weiteres Attribut (`#[cfg(…)]` nähme die Datei still heraus).
            assert_eq!(
                lines.peek().copied(),
                Some(format!("pub mod {name};").as_str()),
                "{}: Modul zu {name}.rs",
                main.display()
            );
            // `--skip zeitbudget::` trifft Teilzeichenfolgen: `mod x_zeitbudget` nähme alle Tests der Datei heraus.
            assert!(
                !name.ends_with("zeitbudget"),
                "{name}.rs darf nicht in ein Bündel (Filter `zeitbudget::`)"
            );
            files.push(name.to_owned());
        }
    }
    files.sort();
    files
}

#[test]
fn jede_testdatei_ohne_eigenes_programm_steht_in_genau_einem_buendel() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let manifest = std::fs::read_to_string(root.join("Cargo.toml")).unwrap();
    let ohne_programm = manifest_files(&manifest);
    assert!(!ohne_programm.is_empty(), "Liste `test` im Manifest fehlt");
    assert_eq!(
        ohne_programm,
        bundled_files(&root.join("tests")),
        "links: `test = false` in Cargo.toml, rechts: Module der Bündel (scripts/ci/testbuendel.py --check)"
    );
}
