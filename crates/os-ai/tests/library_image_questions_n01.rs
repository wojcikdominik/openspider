//! M4-N01 C16 (a) (08 AI-030, Nachtrag 28.11.2026, N01 E17): In 1.1 weist die Benutzerbibliothek Bildfragen beim
//! Speichern und beim Import ab – Fehler mit Feldangabe `subject` und dem Hinweis „Bildfragen werden in dieser Version
//! nicht unterstützt“ (en „Image questions are not supported in this version“), nichts gespeichert. Fixture: gültige
//! Bildfrage (`subject = image`, Eingaben `image`, `alt`, `image_context`) und eine Seitenfrage.

use os_ai::decisions::format::{parse, parse_value, FieldError, QuestionDef};
use os_ai::decisions::library::{
    Import, Library, LibraryError, IMAGE_UNSUPPORTED_DE, IMAGE_UNSUPPORTED_EN,
    IMAGE_UNSUPPORTED_FIELD,
};
use serde_json::{json, Value};

fn image_json(id: &str) -> Value {
    json!({
        "id": id,
        "version": "1.0.0",
        "name": "Alt Fits",
        "type": "predicate",
        "instructions": "The alt text describes the image.",
        "subject": "image",
        "inputs": ["image", "alt", "image_context"]
    })
}

fn page_question() -> QuestionDef {
    parse_value(&json!({
        "id": "my-soft-404",
        "version": "1.0.0",
        "name": "My Soft 404",
        "type": "predicate",
        "instructions": "The page says the requested content does not exist.",
        "subject": "page",
        "inputs": ["title", "page_text"]
    }))
    .unwrap()
}

fn assert_image_rejected(err: LibraryError) {
    match err {
        LibraryError::Invalid { errors, .. } => assert_eq!(
            errors,
            [FieldError::new(
                IMAGE_UNSUPPORTED_FIELD,
                IMAGE_UNSUPPORTED_EN
            )]
        ),
        other => panic!("erwartet Feldfehler subject, erhalten {other:?}"),
    }
}

fn user_ids(lib: &Library) -> Vec<String> {
    lib.user().map(|q| q.id.clone()).collect()
}

// spec: AI-030 [M4]
// Hinweistexte und Feld wie in der Spec (de/en, Feld `subject`).
#[test]
fn hint_texts_and_field_follow_the_spec() {
    assert_eq!(
        IMAGE_UNSUPPORTED_DE,
        "Bildfragen werden in dieser Version nicht unterstützt"
    );
    assert_eq!(
        IMAGE_UNSUPPORTED_EN,
        "Image questions are not supported in this version"
    );
    assert_eq!(IMAGE_UNSUPPORTED_FIELD, "/subject");
}

// spec: AI-030 [M4]
// Die Bildfrage selbst ist gültig (Format und Prüfregeln bleiben gebaut); Speichern in der Benutzerbibliothek → Fehler mit
// Feldangabe `subject`, die Bibliothek bleibt unverändert. Eine Seitenfrage wird weiter gespeichert.
#[test]
fn saving_an_image_question_is_rejected_and_nothing_is_stored() {
    let image = parse_value(&image_json("alt-fits")).expect("gültige Bildfrage");
    let mut lib = Library::new(vec![], vec![page_question()]).unwrap();
    let before = user_ids(&lib);
    assert_image_rejected(lib.save_user(image).unwrap_err());
    assert_eq!(user_ids(&lib), before);
    assert!(lib.get("alt-fits").is_none());
    let mut changed = page_question();
    changed.instructions = "The page reports that nothing was found.".into();
    lib.save_user(changed)
        .expect("Seitenfrage weiter speicherbar");
}

// spec: AI-030 [M4]
// Kriterium (a): Import einer gültigen Bildfrage im Bibliotheksdialog → Fehler mit Feldangabe `subject` und dem
// Hinweis, die Benutzerbibliothek ist unverändert – auch wenn schon eine Benutzerfrage mit derselben `id` besteht (kein
// Konfliktdialog).
#[test]
fn importing_an_image_question_is_rejected_and_the_library_is_unchanged() {
    let text = image_json("alt-fits").to_string();
    assert!(parse(&text).is_ok(), "Datei ist eine gültige Bildfrage");
    let mut lib = Library::new(vec![], vec![page_question()]).unwrap();
    let before: Vec<QuestionDef> = lib.user().cloned().collect();
    assert_image_rejected(lib.import(&text).unwrap_err());
    let same_id = image_json("my-soft-404").to_string();
    assert_image_rejected(lib.import(&same_id).unwrap_err());
    let after: Vec<QuestionDef> = lib.user().cloned().collect();
    assert_eq!(after, before);

    // Gegenprobe: eine neue Seitenfrage wird importiert.
    let mut page = page_question();
    page.id = "my-other".into();
    let page_text = serde_json::to_string(&page).unwrap();
    assert!(matches!(lib.import(&page_text).unwrap(), Import::Added(_)));
}
