//! Ergebnisse eigener Prompts (04 INTEG-174) gehen über den Tab-Export hinaus (`AI:All`, `AI:Errors`, `AI:<Prompt>`); die Spec nennt
//! keinen eigenen Bulk-Namen (K4-16 a).
use super::TableEntry;
pub fn entries() -> &'static [TableEntry] {
    &[]
}
