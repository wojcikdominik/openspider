//! M4-D01b: eingebettete Systembibliothek (08 AI-031, Nachtrag 29.11.2026, Klärung K4-63): `library::BUNDLED` /
//! `library::bundled()` liefern dieselben Fragen wie `load_dir` über `resources/ai/questions/library/`.
#[path = "decisions_support.rs"]
mod support;

use os_ai::decisions::format;
use os_ai::decisions::library::{bundled, load_dir, Library, LibraryError, BUNDLED, FILE_SUFFIX};
use support::repo_root;

fn library_dir() -> std::path::PathBuf {
    repo_root().join("resources/ai/questions/library")
}

// spec: AI-031 [M4]
// Nachtrag 29.11.2026 (K4-63): „Die Systemfragen werden mit der App ausgeliefert (eingebettet)“ – `bundled()` liefert
// dieselben Fragen wie `load_dir` über das Verzeichnis, in derselben Reihenfolge, mit identischer Definition.
#[test]
fn bundled_equals_load_dir_of_the_library_directory() {
    let embedded = bundled().expect("eingebettete Bibliothek gültig");
    let on_disk = load_dir(&library_dir()).expect("Bibliotheksverzeichnis gültig");
    assert!(!embedded.is_empty());
    assert_eq!(
        embedded.iter().map(|q| q.id.as_str()).collect::<Vec<_>>(),
        on_disk.iter().map(|q| q.id.as_str()).collect::<Vec<_>>()
    );
    assert_eq!(embedded, on_disk);
    for (a, b) in embedded.iter().zip(&on_disk) {
        assert_eq!(a.canonical_json(), b.canonical_json(), "{}", a.id);
    }
}

// spec: AI-031 [M4]
// Jede eingebettete Datei ist die Datei `<id>.question.json` des Verzeichnisses, Byte für Byte; keine Datei des
// Verzeichnisses fehlt in `BUNDLED`.
#[test]
fn bundled_entries_are_the_files_of_the_directory() {
    let mut files: Vec<String> = std::fs::read_dir(library_dir())
        .unwrap()
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter(|n| n.ends_with(FILE_SUFFIX))
        .collect();
    files.sort();
    let names: Vec<String> = BUNDLED.iter().map(|(f, _)| (*f).to_string()).collect();
    assert_eq!(names, files);
    for (file, text) in BUNDLED {
        let disk = std::fs::read_to_string(library_dir().join(file)).unwrap();
        assert_eq!(text, disk, "{file}");
        let q = format::parse(text).unwrap();
        assert_eq!(format!("{}{FILE_SUFFIX}", q.id), file);
    }
}

// spec: AI-031 [M4]
// Die eingebetteten Fragen sind Systemfragen der Bibliothek und schreibgeschützt („Bibliotheksfragen sind
// schreibgeschützt“).
#[test]
fn bundled_questions_are_read_only_system_questions() {
    let system = bundled().unwrap();
    let mut lib = Library::new(system.clone(), Vec::new()).unwrap();
    assert_eq!(lib.system().count(), system.len());
    let first = system[0].clone();
    assert_eq!(
        lib.save_user(first.clone()).unwrap_err(),
        LibraryError::ReadOnly(first.id.clone())
    );
}
