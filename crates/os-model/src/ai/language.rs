//! Deklarierte Seitensprache (08 AI-057): eine Regel für den KI-Lauf, die Spalten und den Export.

const MAX_LANGUAGE: usize = 35;

/// Sprachcode nach dem Muster `[A-Za-z]{2,3}(-[A-Za-z0-9]{1,8})*`, höchstens 35 Zeichen, unverändert; sonst `None`.
pub fn language_code(value: &str) -> Option<&str> {
    let value = value.trim();
    let mut parts = value.split('-');
    let primary = parts.next()?;
    let ok = value.len() <= MAX_LANGUAGE
        && (2..=3).contains(&primary.len())
        && primary.bytes().all(|b| b.is_ascii_alphabetic())
        && parts
            .all(|p| (1..=8).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_alphanumeric()));
    ok.then_some(value)
}

/// Primärsprache einer Angabe aus `<html lang>` bzw. hreflang in Kleinbuchstaben (`de-AT` → `de`). Ungültige Codes (auch
/// `de_DE`, `x-default`) und `und` (unbestimmt) deklarieren keine Sprache.
pub fn declared_language(value: &str) -> Option<String> {
    let primary = language_code(value)?.split('-').next()?;
    let primary = primary.to_ascii_lowercase();
    (primary != "und").then_some(primary)
}

#[cfg(test)]
mod tests {
    use super::*;

    // spec: AI-057
    #[test]
    fn invalid_and_undetermined_codes_declare_no_language() {
        for (value, want) in [
            ("de", Some("de")),
            (" de-AT ", Some("de")),
            ("EN-us", Some("en")),
            ("de_DE", None),
            ("und", None),
            ("und-Latn", None),
            ("x-default", None),
            ("deutsch", None),
            ("", None),
        ] {
            assert_eq!(declared_language(value).as_deref(), want, "{value:?}");
        }
    }
}
