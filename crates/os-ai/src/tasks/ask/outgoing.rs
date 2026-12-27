//! Was von einer Fehlermeldung an den Anbieter geht (08 AI-100, AI-104, AI-018). SQLite schreibt bei Fehlern während der
//! Ausführung Werte in die Meldung (`bad JSON path: 'https://…'`); ohne „Beispielwerte mitsenden“ darf kein Inhalt des Crawls
//! hinaus. Deshalb gilt eine Positivliste: Im Wortlaut geht eine Meldung nur, wenn sie einem bekannten Muster folgt und ihr
//! veränderlicher Teil in der gescheiterten Abfrage selbst steht. Alles andere wird zu einem festen Text je Fehlerart. Die
//! Oberfläche zeigt weiter die echte Meldung.
use os_store::readonly_sql::AiQueryError;

/// Meldungen beim Vorbereiten: Text vor und nach dem Teil, der aus der Abfrage stammen muss.
const FROM_QUERY: &[(&str, &str)] = &[
    ("no such column: ", ""),
    ("no such table: ", ""),
    ("no such function: ", ""),
    ("ambiguous column name: ", ""),
    ("near \"", "\": syntax error"),
    ("unrecognized token: \"", "\""),
    ("misuse of aggregate: ", "()"),
    ("misuse of aggregate function ", "()"),
    ("misuse of window function ", "()"),
    ("wrong number of arguments to function ", "()"),
    ("not authorized to use function: ", ""),
    ("access to ", " is prohibited"),
    ("no access to the table ", ""),
    ("WITH must not define the name of the view ", ""),
];

/// Meldungen ohne veränderlichen Teil.
const FIXED: &[&str] = &[
    "incomplete input",
    "empty query",
    "not authorized",
    "only SELECT is allowed",
    "only one statement is allowed",
    "SELECT required",
    "invalid character",
    "parameters are not supported",
    "query text is too long",
    "a GROUP BY clause is required before HAVING",
    "HAVING clause on a non-aggregate query",
    "SELECTs to the left and right of UNION do not have the same number of result columns",
    "SELECTs to the left and right of UNION ALL do not have the same number of result columns",
    "SELECTs to the left and right of EXCEPT do not have the same number of result columns",
    "SELECTs to the left and right of INTERSECT do not have the same number of result columns",
    "integer overflow",
    "malformed JSON",
    "string or blob too big",
    "LIKE or GLOB pattern too complex",
    "ESCAPE expression must be a single character",
];

/// Fehler während der Ausführung, deren Meldung einen Wert nennt: Anfang der Meldung und fester Text.
const BY_KIND: &[(&str, &str)] = &[
    (
        "bad JSON path",
        "a JSON function received a value that is not a valid JSON path",
    ),
    (
        "JSON path error",
        "a JSON function received a value that is not a valid JSON path",
    ),
    (
        "malformed JSON",
        "a JSON function received a value that is not JSON",
    ),
];

const RUN_FAILED: &str = "the query failed while it was running";
const REJECTED: &str =
    "the query uses something that is not allowed; read only the described views with the usual functions";

/// Der veränderliche Teil steht in der Abfrage: ganz oder, bei `sicht.spalte`, in seinen Teilen.
fn in_query(part: &str, sql: &str) -> bool {
    let sql = sql.to_lowercase();
    let part = part.to_lowercase();
    let part = part.trim_matches('"');
    !part.is_empty()
        && (sql.contains(part) || part.split('.').all(|p| !p.is_empty() && sql.contains(p)))
}

fn verbatim(message: &str, sql: &str) -> Option<String> {
    // Zusatz von SQLite zu Namen in Anführungszeichen.
    let core = message
        .split_once(" - should this be a string literal")
        .map_or(message, |(core, _)| core);
    if FIXED.contains(&core) {
        return Some(core.to_owned());
    }
    FROM_QUERY
        .iter()
        .any(|(before, after)| {
            core.strip_prefix(before)
                .and_then(|rest| rest.strip_suffix(after))
                .is_some_and(|part| in_query(part, sql))
        })
        .then(|| core.to_owned())
}

/// Text der Meldung für das Modell. `sql` ist die Abfrage, wie sie gesendet wird.
pub(super) fn message(error: &AiQueryError, sql: &str) -> String {
    let (label, text, fallback) = match error {
        AiQueryError::Sql(text) => ("SQL error", text, RUN_FAILED),
        AiQueryError::Rejected(text) => ("Query rejected", text, REJECTED),
        AiQueryError::Failed(_) => return format!("Query failed: {RUN_FAILED}"),
        // Nur Zahlen aus den Einstellungen.
        AiQueryError::TimedOut(_) | AiQueryError::MemoryLimit(_) => return error.to_string(),
    };
    let text = verbatim(text, sql).unwrap_or_else(|| {
        BY_KIND
            .iter()
            .find(|(start, _)| text.starts_with(start))
            .map_or(fallback, |(_, fixed)| fixed)
            .to_owned()
    });
    format!("{label}: {text}")
}

#[cfg(test)]
mod tests {
    use super::*;

    const SQL: &str = "SELECT q_urls.titel, json_extract('{}', address) FROM q_urls";

    // spec: AI-100
    // spec: AI-104
    #[test]
    fn a_value_from_the_crawl_never_leaves_with_an_error() {
        let value = "https://shop.example/ASK-MARK";
        for text in [
            format!("bad JSON path: '{value}'"),
            format!("JSON path error near '{value}'"),
            format!("malformed JSON {value}"),
            format!("no such column: {value}"),
            format!("near \"{value}\": syntax error"),
            format!("access to {value} is prohibited"),
            format!("not authorized {value}"),
            format!("no such column: titel {value}"),
            format!("unknown message {value}"),
            format!("no such column: titel - should this be a string literal {value}"),
        ] {
            for error in [
                AiQueryError::Sql(text.clone()),
                AiQueryError::Rejected(text.clone()),
                AiQueryError::Failed(text.clone()),
            ] {
                let sent = message(&error, SQL);
                assert!(!sent.contains("ASK-MARK"), "{sent}");
                assert!(!sent.contains("shop.example"), "{sent}");
            }
        }
    }

    // spec: AI-104
    #[test]
    fn messages_about_the_query_itself_stay_useful() {
        for text in [
            "no such column: q_urls.titel",
            "no such column: titel",
            "near \"FROM\": syntax error",
            "incomplete input",
        ] {
            let sent = message(&AiQueryError::Sql(text.into()), SQL);
            assert_eq!(sent, format!("SQL error: {text}"));
        }
        let rejected = AiQueryError::Rejected("only SELECT is allowed".into());
        assert_eq!(message(&rejected, SQL), rejected.to_string());
        // Ein Name, der nicht in der Abfrage steht, kommt nicht von ihr.
        let sent = message(
            &AiQueryError::Rejected("access to urls.h1_1 is prohibited".into()),
            "SELECT 1",
        );
        assert_eq!(sent, format!("Query rejected: {REJECTED}"));
    }
}
