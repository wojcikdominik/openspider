//! Redaktion sensibler Werte in Protokollen und gespeicherten Headern (OUT-243).
//!
//! Alles, was in Logs, Fehlermeldungen oder die Crawl-Datei gelangen kann, läuft durch diese
//! Funktionen: Header-Werte ([`header_value`]), einzelne URLs ([`url`]) und Freitext mit
//! eingebetteten URLs ([`text`]). Der Platzhalter ist überall `<redacted>`.

pub use os_url::redact::{url, without_userinfo, REDACTED};

/// Header, deren Wert nie im Klartext gespeichert oder protokolliert wird (Namen klein).
const SENSITIVE_HEADERS: &[&str] = &[
    "authorization",
    "proxy-authorization",
    "cookie",
    "set-cookie",
    "set-cookie2",
    "x-api-key",
    "api-key",
    "x-auth-token",
    "x-access-token",
];

/// Ob der Header-Name einen geheimen Wert trägt.
pub fn is_sensitive_header(name: &str) -> bool {
    let n = name.trim().to_ascii_lowercase();
    SENSITIVE_HEADERS.contains(&n.as_str())
}

/// Wert eines Headers; sensible Header (`Authorization`, `Proxy-Authorization`, `Cookie`,
/// `Set-Cookie` …) werden durch `<redacted>` ersetzt.
pub fn header_value(name: &str, value: &str) -> String {
    if is_sensitive_header(name) {
        REDACTED.to_string()
    } else {
        value.to_string()
    }
}

/// Freitext (z. B. Fehlermeldung): jede eingebettete Adresse wird mit [`url`] bereinigt, auch mit anderem Schema
/// (`ftp://…`), ohne Schema (`//…`) oder mit Backslashes.
pub fn text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(start) = find_address(rest) {
        out.push_str(&rest[..start]);
        let tail = &rest[start..];
        let end = tail.find(ends_address).unwrap_or(tail.len());
        out.push_str(&url(&tail[..end]));
        rest = &tail[end..];
    }
    out.push_str(rest);
    out
}

fn ends_address(c: char) -> bool {
    c.is_whitespace() || matches!(c, ')' | '"' | '\'' | '<' | '>' | ',')
}

/// Anfang der nächsten Adresse: `schema://`, `http(s):` mit beliebig vielen Schrägstrichen oder zwei Schrägstriche am
/// Wortanfang.
fn find_address(s: &str) -> Option<usize> {
    let bytes = s.as_bytes();
    let slash = |i: usize| matches!(bytes.get(i), Some(b'/' | b'\\'));
    let in_scheme = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.');
    for (i, b) in bytes.iter().enumerate() {
        if *b == b':' {
            let len = bytes[..i]
                .iter()
                .rev()
                .take_while(|b| in_scheme(**b))
                .count();
            let name = &s[i - len..i];
            let http = name.eq_ignore_ascii_case("http") || name.eq_ignore_ascii_case("https");
            let follows = s[i + 1..].chars().next().is_some_and(|c| !ends_address(c));
            if len > 0 && (slash(i + 1) && slash(i + 2) || http && follows) {
                return Some(i - len);
            }
        } else if slash(i) && slash(i + 1) {
            let word_start = s[..i]
                .chars()
                .next_back()
                .is_none_or(|c| ends_address(c) || matches!(c, '(' | '=' | '`' | '„' | '['));
            if word_start {
                return Some(i);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    // spec: OUT-243
    #[test]
    fn sensitive_headers_are_masked() {
        for name in [
            "Authorization",
            "proxy-authorization",
            "COOKIE",
            "Set-Cookie",
        ] {
            assert_eq!(header_value(name, "geheim123"), "<redacted>", "{name}");
        }
        assert_eq!(header_value("Server", "nginx"), "nginx");
        assert_eq!(header_value("Content-Type", "text/html"), "text/html");
    }

    // spec: OUT-243
    #[test]
    fn userinfo_in_url_is_masked() {
        assert_eq!(
            url("https://user:pass@example.org/a/b"),
            "https://<redacted>@example.org/a/b"
        );
        assert_eq!(
            url("http://nur-name@example.org:8080/"),
            "http://<redacted>@example.org:8080/"
        );
        assert_eq!(url("https://example.org/a@b"), "https://example.org/a@b");
    }

    // spec: OUT-243
    #[test]
    fn secret_query_params_are_masked() {
        assert_eq!(
            url("https://x.test/p?key=AAA&a=1&API_KEY=BBB&token=CCC&access_token=DDD&password=EEE&secret=FFF&keys=ok"),
            "https://x.test/p?key=<redacted>&a=1&API_KEY=<redacted>&token=<redacted>&access_token=<redacted>&password=<redacted>&secret=<redacted>&keys=ok"
        );
        assert_eq!(
            url("https://x.test/p?%74oken=zzz#frag?token=1"),
            "https://x.test/p?%74oken=<redacted>#frag?token=1"
        );
    }

    // spec: OUT-243
    #[test]
    fn text_with_embedded_urls_is_cleaned() {
        let t = text(
            "error sending request for url (https://u:p@h.test/x?token=abc): connection refused",
        );
        assert!(!t.contains("u:p"));
        assert!(!t.contains("abc"));
        assert!(t.contains("https://<redacted>@h.test/x?token=<redacted>"));
        assert!(t.ends_with("): connection refused"));
        assert_eq!(text("nichts zu tun"), "nichts zu tun");
    }

    // spec: OUT-243
    // spec: CRAWL-148
    #[test]
    fn text_finds_addresses_without_scheme_and_with_other_schemes() {
        for (input, want) in [
            (
                "Eintrag: //u:p@h.test/k.xml, weiter",
                "Eintrag: //<redacted>@h.test/k.xml, weiter",
            ),
            (
                r"Eintrag: \\u:p@h.test\k.xml",
                r"Eintrag: \\<redacted>@h.test\k.xml",
            ),
            ("(ftp://u:p@h.test/k)", "(ftp://<redacted>@h.test/k)"),
            ("url=http:/u:p@h.test/k", "url=http:/<redacted>@h.test/k"),
            (
                "„//u:p@h.test“ und https://a:b@c.test/",
                "„//<redacted>@h.test“ und https://<redacted>@c.test/",
            ),
        ] {
            assert_eq!(text(input), want);
        }
        for same in [
            "http: Fehler bei a@b.test",
            "Verhältnis 3://, dann // Rest",
            "https://h.test/a@b und ä//ö",
            "2026-12-29T00:00:00Z WARN os_engine::crawl: fertig",
        ] {
            assert_eq!(text(same), same);
        }
    }

    // spec: OUT-243
    #[test]
    fn urls_without_secrets_are_unchanged() {
        for u in ["https://example.org/", "/relativ?a=b", "mailto:a@b.de", ""] {
            assert_eq!(url(u), u);
        }
    }
}
