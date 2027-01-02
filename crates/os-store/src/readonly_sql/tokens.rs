//! Reading the words of an SQL statement for the allowlist rules of [`super`] (AI-102).
//!
//! SQLite reports a table read inside a view or a common table expression (CTE) with the *name* of that view or CTE
//! as `source`, and does not report every table (see [`Text::foreign_table`]). Two rules therefore need the statement
//! text: a CTE must not carry the name of an allowed view, and the text names no table outside the allowlist.
//! Word boundaries follow the SQLite tokenizer; string literals count as names because SQLite accepts them as table names.
use std::collections::HashSet;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Token {
    /// Identifier, keyword or number, unquoted, lowercase.
    Word(String),
    /// Quoted identifier or string literal, unescaped, lowercase.
    Quoted(String),
    Symbol(u8),
}

fn is_word_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'_' | b'$') || b >= 0x80
}

fn lower(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).to_ascii_lowercase()
}

pub(super) fn tokenize(sql: &str) -> Vec<Token> {
    let b = sql.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c.is_ascii_whitespace() || c == 0x0b {
            i += 1;
        } else if b[i..].starts_with(b"\xEF\xBB\xBF") {
            // SQLite skips a byte order mark between words like a space.
            i += 3;
        } else if b[i..].starts_with(b"--") {
            while i < b.len() && b[i] != b'\n' {
                i += 1;
            }
        } else if b[i..].starts_with(b"/*") {
            i += 2;
            while i < b.len() && !b[i..].starts_with(b"*/") {
                i += 1;
            }
            i = (i + 2).min(b.len());
        } else if c == b'[' {
            let start = i + 1;
            i = start;
            while i < b.len() && b[i] != b']' {
                i += 1;
            }
            out.push(Token::Quoted(lower(&b[start..i])));
            i += 1;
        } else if matches!(c, b'\'' | b'"' | b'`') {
            let mut text = Vec::new();
            i += 1;
            while i < b.len() {
                if b[i] == c {
                    if b.get(i + 1) == Some(&c) {
                        i += 1;
                    } else {
                        break;
                    }
                }
                text.push(b[i]);
                i += 1;
            }
            i += 1;
            out.push(Token::Quoted(lower(&text)));
        } else if is_word_byte(c) {
            let start = i;
            while i < b.len() && is_word_byte(b[i]) {
                i += 1;
            }
            out.push(Token::Word(lower(&b[start..i])));
        } else {
            out.push(Token::Symbol(c));
            i += 1;
        }
    }
    out
}

pub(super) struct Text(Vec<Token>);

impl Text {
    pub(super) fn new(sql: &str) -> Self {
        Self(tokenize(sql))
    }

    /// First keyword, after opening parentheses and empty statements.
    pub(super) fn first_word(&self) -> Option<&str> {
        self.0
            .iter()
            .find(|t| !matches!(t, Token::Symbol(b'(' | b';')))
            .and_then(|t| match t {
                Token::Word(w) => Some(w.as_str()),
                _ => None,
            })
    }

    /// Is there anything but `;` after the end of the first statement?
    pub(super) fn has_second_statement(&self) -> bool {
        self.0
            .iter()
            .skip_while(|t| **t == Token::Symbol(b';'))
            .skip_while(|t| **t != Token::Symbol(b';'))
            .any(|t| *t != Token::Symbol(b';'))
    }

    fn word_at(&self, i: usize, word: &str) -> bool {
        matches!(self.0.get(i), Some(Token::Word(w)) if w == word)
    }

    /// Index after the closing parenthesis of the group that opens at `i`.
    fn after_group(&self, i: usize) -> Option<usize> {
        let mut depth = 0usize;
        for (j, t) in self.0.iter().enumerate().skip(i) {
            match t {
                Token::Symbol(b'(') => depth += 1,
                Token::Symbol(b')') => {
                    depth = depth.checked_sub(1)?;
                    if depth == 0 {
                        return Some(j + 1);
                    }
                }
                _ => {}
            }
        }
        None
    }

    /// The name at `i`, if a CTE definition starts there: `name [(columns)] AS [[NOT] MATERIALIZED] (`.
    fn cte_at(&self, i: usize) -> Option<&str> {
        let (Token::Word(name) | Token::Quoted(name)) = self.0.get(i)? else {
            return None;
        };
        let mut j = i + 1;
        if self.0.get(j) == Some(&Token::Symbol(b'(')) {
            j = self.after_group(j)?;
        }
        if !self.word_at(j, "as") {
            return None;
        }
        j += 1;
        if self.word_at(j, "not") {
            j += 1;
        }
        if self.word_at(j, "materialized") {
            j += 1;
        }
        (self.0.get(j) == Some(&Token::Symbol(b'('))).then_some(name.as_str())
    }

    fn cte_names(&self) -> HashSet<&str> {
        (0..self.0.len()).filter_map(|i| self.cte_at(i)).collect()
    }

    /// Allowed view whose name a CTE of the statement takes (lowercase).
    pub(super) fn shadowed(&self, views: &HashSet<String>) -> Option<String> {
        self.cte_names()
            .into_iter()
            .find(|name| views.contains(*name))
            .map(str::to_owned)
    }

    /// Names of the common table expressions, for the bodies of the allowed views and for the statement itself.
    pub(super) fn ctes(&self) -> HashSet<String> {
        self.cte_names().into_iter().map(str::to_owned).collect()
    }

    /// Names of the CTEs of a `WITH` at the start of the statement: Their scope is the whole statement.
    fn outer_ctes(&self) -> HashSet<&str> {
        if !self.word_at(0, "with") {
            return HashSet::new();
        }
        let mut depth = 0usize;
        let mut top = Vec::new();
        for (i, token) in self.0.iter().enumerate() {
            match token {
                Token::Symbol(b'(') => depth += 1,
                Token::Symbol(b')') => depth = depth.saturating_sub(1),
                Token::Word(w) if depth == 0 && w == "select" => break,
                _ if depth == 0 => top.extend(self.cte_at(i)),
                _ => {}
            }
        }
        top.into_iter().collect()
    }

    /// Bind parameters (`?`, `:a`, `@a`, `#a`, `$a`) have no value here, and their names would blur the word rules.
    pub(super) fn has_parameter(&self) -> bool {
        self.0.iter().any(|t| match t {
            Token::Symbol(s) => matches!(s, b'?' | b':' | b'@' | b'#'),
            Token::Word(w) => w.starts_with('$'),
            Token::Quoted(_) => false,
        })
    }

    /// Every name where the grammar allows a table, and whether a schema precedes it: after `FROM`, `JOIN` and `IN`, and
    /// after `,`, `(` and `.` inside a `FROM` clause (also with its `ON` conditions). Aliases such as `count(*) AS links`
    /// do not count, nor does a name before a `.` (schema or alias).
    fn table_names(&self) -> Vec<(&str, bool)> {
        let mut names = Vec::new();
        // One entry per open parenthesis: are we inside a `FROM` clause? A new group starts like its surroundings.
        let mut from = vec![false];
        for (i, token) in self.0.iter().enumerate() {
            let inside = from.last().copied().unwrap_or(true);
            let previous = i.checked_sub(1).and_then(|j| self.0.get(j));
            let after_in = |j: Option<usize>| j.is_some_and(|j| self.word_at(j, "in"));
            let position = match previous {
                Some(Token::Word(w)) => matches!(w.as_str(), "from" | "join" | "in"),
                Some(Token::Symbol(b',' | b'(')) => inside,
                Some(Token::Symbol(b'.')) => inside || after_in(i.checked_sub(3)),
                _ => false,
            };
            match token {
                Token::Word(w) | Token::Quoted(w)
                    if position && self.0.get(i + 1) != Some(&Token::Symbol(b'.')) =>
                {
                    names.push((w.as_str(), previous == Some(&Token::Symbol(b'.'))));
                }
                _ => {}
            }
            match token {
                Token::Symbol(b'(') => from.push(inside),
                Token::Symbol(b')') if from.len() > 1 => {
                    from.pop();
                }
                // Reserved words only; words SQLite also takes as names (`window`) must not end the clause.
                Token::Word(w) => {
                    if let Some(state) = from.last_mut() {
                        match w.as_str() {
                            "from" | "join" => *state = true,
                            "select" | "where" | "group" | "order" | "having" | "limit"
                            | "union" | "except" | "intersect" => *state = false,
                            _ => {}
                        }
                    }
                }
                _ => {}
            }
        }
        names
    }

    /// First table of the statement that is neither an allowed view nor a CTE. The authorizer alone is not enough: SQLite
    /// does not ask it about the columns that `NATURAL JOIN` and `USING` compare, and reports a table without any read
    /// column (`count(*)`) without telling who reads it. `closed` are all objects and modules of the connection.
    pub(super) fn foreign_table(
        &self,
        views: &HashSet<String>,
        closed: &HashSet<String>,
    ) -> Option<String> {
        let ctes = self.outer_ctes();
        self.table_names()
            .into_iter()
            .find(|(name, qualified)| {
                !views.contains(*name)
                    && (*qualified || !ctes.contains(name))
                    && (closed.contains(*name)
                        || name.starts_with("sqlite_")
                        || name.starts_with("pragma_"))
            })
            .map(|(name, _)| name.to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(names: &[&str]) -> HashSet<String> {
        names.iter().map(|n| (*n).to_owned()).collect()
    }

    // spec: AI-102
    #[test]
    fn every_spelling_of_a_shadowing_cte_is_found() {
        let views = set(&["q_urls"]);
        for sql in [
            "WITH q_urls AS (SELECT 1) SELECT 1",
            "with a as (select 1), Q_URLS(x, y) as not materialized (select 1) select 1",
            "WITH \"q_urls\" AS MATERIALIZED (SELECT 1) SELECT 1",
            "WITH [q_urls]/**/AS--\n(SELECT 1) SELECT 1",
            "WITH `q_urls` AS (SELECT 1) SELECT 1",
            "WITH 'q_urls' AS (SELECT 1) SELECT 1",
            "SELECT (WITH RECURSIVE q_urls(n) AS (SELECT 1) SELECT n FROM q_urls)",
        ] {
            assert_eq!(
                Text::new(sql).shadowed(&views).as_deref(),
                Some("q_urls"),
                "{sql}"
            );
        }
        for sql in [
            "SELECT 'WITH q_urls AS (SELECT 1)'",
            "WITH a AS (SELECT * FROM q_urls) SELECT * FROM a",
            "SELECT q_urls.address AS a FROM q_urls -- q_urls AS (",
        ] {
            assert_eq!(Text::new(sql).shadowed(&views), None, "{sql}");
        }
    }

    // spec: AI-102
    #[test]
    fn a_table_outside_the_allowlist_is_found_in_every_position() {
        let views = set(&["q_urls"]);
        let closed = set(&["q_urls", "urls", "q_page_html", "links", "dbstat"]);
        for sql in [
            "SELECT count(*) FROM URLS",
            "SELECT count(*) FROM 'urls'",
            "SELECT count(*) FROM main.[urls], q_urls",
            "SELECT count(*) FROM q_page_html",
            "SELECT count(*) FROM sqlite_schema",
            "SELECT count(*) FROM dbstat",
            "SELECT count(*) FROM (urls)",
            "SELECT count(*) FROM (q_urls, urls)",
            "SELECT count(*) FROM q_urls a JOIN q_urls b ON a.x = b.x, urls",
            "SELECT (SELECT count(*) FROM urls), 1 FROM q_urls",
            "SELECT 1 IN urls FROM q_urls",
            "SELECT 1 IN main.urls FROM q_urls",
            "SELECT count(*) FROM q_urls window, urls",
            "SELECT count(*) FROM q_urls WHERE 1 UNION SELECT count(*) FROM/**/urls",
            "SELECT q.address FROM q_urls AS q NATURAL JOIN urls",
            "SELECT 1 FROM q_urls JOIN urls USING (address)",
            "SELECT 1 FROM q_urls WHERE EXISTS (SELECT 1 FROM urls)",
            "SELECT count(*) FROM \u{feff}urls",
            "SELECT count(*) FROM \u{feff} \u{feff}urls",
            "WITH links AS (SELECT 1) SELECT 1 FROM main.links",
            "WITH a AS (WITH links AS (SELECT 1) SELECT 1) SELECT 1 FROM q_urls NATURAL JOIN links",
            "SELECT (WITH links AS (SELECT 1) SELECT 1) FROM q_urls NATURAL JOIN links",
            "WITH a AS (SELECT 1) SELECT 1 FROM links, (SELECT 1 AS links)",
        ] {
            assert!(
                Text::new(sql).foreign_table(&views, &closed).is_some(),
                "{sql}"
            );
        }
        for sql in [
            "SELECT a, count(*) AS urls FROM q_urls GROUP BY a ORDER BY a, urls",
            "WITH t AS (SELECT count(*) AS urls FROM q_urls) SELECT 1, t.urls, urls FROM t",
            "WITH links AS (SELECT 1 AS id), urls(id) AS (SELECT 2) SELECT 1 FROM urls JOIN links ON (links.id = 1)",
            "SELECT 1 FROM main.q_urls links JOIN q_urls b ON (links.x = b.x)",
        ] {
            assert_eq!(Text::new(sql).foreign_table(&views, &closed), None, "{sql}");
        }
    }

    // spec: AI-102
    #[test]
    fn bind_parameters_are_found() {
        for sql in [
            "SELECT ?",
            "SELECT ?1",
            "SELECT :select",
            "SELECT @a",
            "SELECT $a",
            "SELECT #1",
        ] {
            assert!(Text::new(sql).has_parameter(), "{sql}");
        }
        for sql in [
            "SELECT ':a' || \"$b\"",
            "SELECT a$b FROM q_urls",
            "SELECT a ->> '$.x'",
        ] {
            assert!(!Text::new(sql).has_parameter(), "{sql}");
        }
    }

    // spec: AI-102
    #[test]
    fn statements_and_first_words() {
        assert_eq!(
            Text::new(" /* x */ (Select 1)").first_word(),
            Some("select")
        );
        assert!(!Text::new("SELECT ';' ; -- end").has_second_statement());
        assert!(Text::new("SELECT 1; DELETE FROM q_urls").has_second_statement());
    }
}
