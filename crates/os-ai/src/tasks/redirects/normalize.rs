//! Host-Umschreibung und Vergleichsformen (AI-080, AI-081).
use reqwest::Url;

use super::HostRewrite;

/// Liest eine Webadresse; ohne Schema gilt `https`. Der Anker entfällt.
pub fn parse(address: &str) -> Option<Url> {
    let address = address.trim();
    let mut url = match Url::parse(address) {
        Ok(u) if matches!(u.scheme(), "http" | "https") => u,
        // `www.alt.example:8080/x` liest der Parser als Schema `www.alt.example`.
        _ if !address.contains("://") && address.split(['/', '?']).next()?.contains('.') => {
            Url::parse(&format!("https://{address}")).ok()?
        }
        _ => return None,
    };
    url.host_str()?;
    url.set_fragment(None);
    Some(url)
}

/// Vergleichsform einer Adresse.
pub fn key(address: &str) -> String {
    parse(address).map_or_else(|| address.trim().to_string(), |u| u.to_string())
}

struct Authority {
    scheme: Option<String>,
    host: String,
    port: Option<u16>,
}

fn authority(text: &str) -> Option<Authority> {
    let text = text.trim();
    let with_scheme = text.contains("://");
    let url = if with_scheme {
        Url::parse(text).ok()?
    } else {
        Url::parse(&format!("https://{text}")).ok()?
    };
    if !matches!(url.scheme(), "http" | "https") || url.path() != "/" || url.query().is_some() {
        return None;
    }
    Some(Authority {
        scheme: with_scheme.then(|| url.scheme().to_string()),
        host: url.host_str()?.to_string(),
        port: url.port(),
    })
}

pub(super) fn rewrite_is_valid(r: &HostRewrite) -> bool {
    authority(&r.from).is_some() && authority(&r.to).is_some()
}

/// Adresse nach der ersten passenden Host-Umschreibung; ohne passende unverändert.
pub fn rewrite(address: &str, rewrites: &[HostRewrite]) -> Option<Url> {
    let mut url = parse(address)?;
    for r in rewrites {
        let (Some(from), Some(to)) = (authority(&r.from), authority(&r.to)) else {
            continue;
        };
        let matches = url.host_str() == Some(&from.host)
            && from.port == url.port()
            && from.scheme.as_deref().is_none_or(|s| s == url.scheme());
        if matches {
            if let Some(scheme) = &to.scheme {
                let _ = url.set_scheme(scheme);
            }
            let _ = url.set_host(Some(&to.host));
            let _ = url.set_port(to.port);
            break;
        }
    }
    Some(url)
}

/// Löst `%XX` auf; ungültiges UTF-8 bleibt kodiert stehen.
pub fn percent_decode(text: &str) -> String {
    let mut bytes = Vec::with_capacity(text.len());
    let raw = text.as_bytes();
    let hex = |b: u8| char::from(b).to_digit(16);
    let mut i = 0;
    while i < raw.len() {
        let decoded = (raw[i] == b'%' && i + 2 < raw.len())
            .then(|| Some((hex(raw[i + 1])? * 16 + hex(raw[i + 2])?) as u8))
            .flatten();
        match decoded {
            Some(b) => {
                bytes.push(b);
                i += 3;
            }
            None => {
                bytes.push(raw[i]);
                i += 1;
            }
        }
    }
    String::from_utf8(bytes).unwrap_or_else(|_| text.to_string())
}

fn transliterate(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            'ä' => out.push_str("ae"),
            'ö' => out.push_str("oe"),
            'ü' => out.push_str("ue"),
            'ß' => out.push_str("ss"),
            // Zerlegte Schreibweise: Buchstabe und Trema als zwei Zeichen.
            '\u{308}' if out.ends_with(['a', 'o', 'u']) => out.push('e'),
            _ => out.push(c),
        }
    }
    out
}

/// Entfernt eine Dateiendung (`.html`, `.php`, `.aspx` …); `v1.2` hat keine.
fn without_extension(segment: &str) -> &str {
    match segment.rsplit_once('.') {
        Some((stem, ext))
            if !stem.is_empty()
                && (2..=5).contains(&ext.len())
                && ext.starts_with(|c: char| c.is_ascii_alphabetic())
                && ext.bytes().all(|b| b.is_ascii_alphanumeric()) =>
        {
            stem
        }
        _ => segment,
    }
}

/// Letzter Pfadabschnitt in Vergleichsform; `None` bei der Startseite.
pub fn slug(url: &Url) -> Option<String> {
    let last = url.path().trim_end_matches('/').rsplit('/').next()?;
    let decoded = percent_decode(last).to_lowercase();
    let text = transliterate(without_extension(&decoded));
    let slug = words(&text).join("-");
    (!slug.is_empty()).then_some(slug)
}

/// Dateinamen der Verzeichnisseite sagen nichts über den Inhalt und gelten nie als eindeutiger Treffer.
pub fn is_generic_slug(slug: &str) -> bool {
    matches!(slug, "index" | "default" | "home")
}

fn words(text: &str) -> Vec<&str> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect()
}

/// Wörter des Pfads, durch Leerzeichen getrennt (Embeddings reiner URL-Listen).
pub fn path_words(url: &Url) -> String {
    let segments: Vec<String> = url
        .path()
        .split('/')
        .map(|s| words(without_extension(&percent_decode(s))).join(" "))
        .filter(|s| !s.is_empty())
        .collect();
    segments.join(" ")
}

/// Title bzw. H1 in Vergleichsform: Kleinschreibung, zusammengefasste Leerzeichen.
pub fn title(text: Option<&str>) -> Option<String> {
    let t = text?
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase();
    (!t.is_empty()).then_some(t)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slug_of(address: &str) -> Option<String> {
        slug(&parse(address).unwrap())
    }

    // spec: AI-081
    #[test]
    fn slug_ignores_case_extension_slash_umlauts_and_separators() {
        for address in [
            "https://alt.example/shop/Gr%C3%BCne_Schuhe.html",
            "https://neu.example/schuhe/gruene-schuhe/",
            "https://neu.example/gr%C3%BCne+schuhe",
            "https://neu.example/gru%CC%88ne--schuhe.php",
        ] {
            assert_eq!(
                slug_of(address).as_deref(),
                Some("gruene-schuhe"),
                "{address}"
            );
        }
        assert_eq!(slug_of("https://alt.example/"), None);
        assert_eq!(slug_of("https://alt.example/v1.2").as_deref(), Some("v1-2"));
    }

    // spec: AI-080
    #[test]
    fn rewrites_host_scheme_and_port() {
        let r = |from: &str, to: &str| HostRewrite {
            from: from.into(),
            to: to.into(),
        };
        let go = |a: &str, r: &[HostRewrite]| rewrite(a, r).unwrap().to_string();
        let plain = [r("www.alt.example", "www.neu.example")];
        assert_eq!(
            go("http://www.alt.example/a?b=1#c", &plain),
            "http://www.neu.example/a?b=1"
        );
        assert_eq!(
            go("https://blog.alt.example/a", &plain),
            "https://blog.alt.example/a"
        );
        let full = [r("http://www.alt.example", "https://staging.example:8443")];
        assert_eq!(
            go("http://www.alt.example/a", &full),
            "https://staging.example:8443/a"
        );
        assert_eq!(
            go("https://www.alt.example/a", &full),
            "https://www.alt.example/a"
        );
        assert!(!rewrite_is_valid(&r("www.alt.example/pfad", "neu.example")));
        assert!(!rewrite_is_valid(&r("", "neu.example")));
    }

    #[test]
    fn decodes_percent_sequences() {
        assert_eq!(percent_decode("a%20b%C3%A4%"), "a bä%");
        assert_eq!(percent_decode("%FF"), "%FF");
        assert_eq!(percent_decode("%4"), "%4");
    }

    // spec: AI-081
    #[test]
    fn words_of_a_path() {
        let url = parse("https://alt.example/shop/Rote_Schuhe/modell-7.html").unwrap();
        assert_eq!(path_words(&url), "shop Rote Schuhe modell 7");
    }
}
