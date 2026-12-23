//! Bildfragen in der Benutzerbibliothek (08 AI-030, Nachtrag 22.12.2026; hebt M4-N01 C16 (a) auf): Speichern und Import
//! sind zulässig; ungültige Bildfragen werden weiter mit Feldangabe abgelehnt. Fixture: gültige Bildfrage
//! (`subject = image`, Eingaben `image`, `alt`, `image_context`) und eine Seitenfrage.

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

/// Eine Bildfrage ohne das Feld `image` bzw. mit einem Seitenfeld: weiter abgelehnt, mit Feldangabe `inputs`.
fn broken_images() -> Vec<String> {
    [json!(["alt"]), json!(["image", "page_text"])]
        .into_iter()
        .map(|inputs| {
            let mut q = image_json("alt-broken");
            q["inputs"] = inputs;
            q.to_string()
        })
        .collect()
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
// Umgeschrieben auf das Verhalten ab 1.2 (08 AI-030, Nachtrag 22.12.2026): Ja des Nutzers vom 22.12.2026 (K2-63).
// Speichern einer gültigen Bildfrage → in der Bibliothek, eine Änderung erhöht die Version wie bei Seitenfragen.
#[test]
fn saving_an_image_question_stores_it_like_a_page_question() {
    let image = parse_value(&image_json("alt-fits")).expect("gültige Bildfrage");
    let mut lib = Library::new(vec![], vec![page_question()]).unwrap();
    lib.save_user(image.clone()).expect("speicherbar");
    assert_eq!(user_ids(&lib), ["alt-fits", "my-soft-404"]);
    assert_eq!(lib.get("alt-fits").unwrap().1, &image);
    let mut changed = image;
    changed.instructions = "The alt text names what the image shows.".into();
    assert!(lib.save_user(changed.clone()).unwrap().version > changed.version);
    let mut page = page_question();
    page.instructions = "The page reports that nothing was found.".into();
    lib.save_user(page).expect("Seitenfrage weiter speicherbar");
}

// spec: AI-030 [M4]
// Umgeschrieben auf das Verhalten ab 1.2 (08 AI-030, Nachtrag 22.12.2026): Ja des Nutzers vom 22.12.2026 (K2-63).
// Import einer gültigen Bildfrage → aufgenommen; dieselbe `id` mit anderer Definition → Konflikt, nichts überschrieben;
// eine ungültige Bildfrage → Fehler mit Feldangabe, die Bibliothek ist unverändert.
#[test]
fn importing_an_image_question_adds_it_and_broken_ones_are_rejected() {
    let text = image_json("alt-fits").to_string();
    let mut lib = Library::new(vec![], vec![page_question()]).unwrap();
    assert!(matches!(lib.import(&text).unwrap(), Import::Added(_)));
    assert_eq!(user_ids(&lib), ["alt-fits", "my-soft-404"]);
    let before: Vec<QuestionDef> = lib.user().cloned().collect();
    let same_id = image_json("my-soft-404").to_string();
    assert!(!matches!(lib.import(&same_id).unwrap(), Import::Added(_)));
    for broken in broken_images() {
        assert!(parse(&broken).is_err());
        match lib.import(&broken).unwrap_err() {
            LibraryError::Invalid { errors, .. } => assert!(
                errors
                    .iter()
                    .any(|e: &FieldError| e.field.starts_with("/inputs")),
                "{errors:?}"
            ),
            other => panic!("erwartet Feldfehler inputs, erhalten {other:?}"),
        }
    }
    let after: Vec<QuestionDef> = lib.user().cloned().collect();
    assert_eq!(after, before);
}
