//! STUB(M4-E02): AI export entries, replaced by M4-E02.
use super::{stub_run, TableEntry};
/// Angebotene Einträge: in Release 1.1 keine (05 UI-004, Nachtrag K4-106 – keine Platzhalter). Die Definition bleibt in
/// [`placeholders`]; mit dem Bau (M4-E02) kehrt sie hierher zurück.
pub fn entries() -> &'static [TableEntry] {
    &[]
}

/// Platzhalter (nur Kopfzeile), die Release 1.1 nicht anbietet (K4-106); für den Wächter in `catalog::placeholder_tables`.
pub fn placeholders() -> &'static [TableEntry] {
    ENTRIES
}
const ENTRIES: &[TableEntry] = &[TableEntry {
    name: "AI:Embeddings",
    aliases: &[],
    file_stem: "AI:Embeddings",
    header: &[
        "Address",
        "Prompt",
        "Embedding Model",
        "Dimensions",
        "Embedding",
    ],
    header_fn: None,
    requires: &[],
    owner: "M4-E02",
    run: stub_run,
}];
