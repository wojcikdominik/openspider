//! Positivliste des Zielschutzes (OUT-275 „Eingaben/Konfiguration“, Klärung 4).
//!
//! Ein Eintrag ist ein vollständiger Hostname, wahlweise mit Port (`host` oder `host:port`):
//!
//! * ohne Platzhalter, ohne IP-Adresse (auch keine Zahlenform wie `2130706433`), nicht `localhost` und nicht
//!   unter `.localhost`;
//! * verglichen wird exakt (keine Subdomains), ohne Groß-/Kleinschreibung und in der Punycode-Form; ein
//!   Eintrag in Unicode-Schreibweise wird dafür umgewandelt, ein Punkt am Ende entfernt;
//! * ein Eintrag ohne Port erlaubt die Ports 80 und 443 (unabhängig vom Schema), jeder andere Port braucht
//!   einen eigenen Eintrag `host:port` mit einem Port von 1 bis 65535.
//!
//! Hier liegen nur Datenstruktur und Prüfung; das Einlesen aus Schalter und Umgebung gehört zum CLI.

use std::fmt;

/// Ungültiger Eintrag der Positivliste; die Meldung nennt den Eintrag.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AllowListError {
    /// Der Eintrag, wie er angegeben wurde.
    pub entry: String,
    /// Grund (deutsch).
    pub reason: String,
}

impl fmt::Display for AllowListError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "ungültiger Eintrag der Positivliste \"{}\": {}",
            self.entry, self.reason
        )
    }
}

impl std::error::Error for AllowListError {}

/// Ein geprüfter Eintrag der Positivliste.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct AllowEntry {
    host: String,
    port: Option<u16>,
}

impl AllowEntry {
    /// Liest und prüft einen Eintrag `host` oder `host:port`.
    ///
    /// # Errors
    /// [`AllowListError`] mit dem Eintrag bei leerem Eintrag, Platzhalter, IP-Adresse, `localhost`,
    /// ungültigem Hostnamen oder Port außerhalb 1–65535.
    pub fn parse(entry: &str) -> Result<Self, AllowListError> {
        let fail = |reason: &str| AllowListError {
            entry: entry.to_string(),
            reason: reason.to_string(),
        };
        let text = entry.trim();
        if text.is_empty() {
            return Err(fail("leerer Eintrag"));
        }
        if text.contains('*') {
            return Err(fail("Platzhalter sind nicht erlaubt"));
        }
        if text.contains('[') || text.contains(']') || text.matches(':').count() > 1 {
            return Err(fail("IP-Adressen sind nicht erlaubt, nur Hostnamen"));
        }
        let (host, port) = match text.split_once(':') {
            Some((host, port)) => {
                let valid = !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit());
                let port = valid
                    .then(|| port.parse::<u16>().ok())
                    .flatten()
                    .filter(|p| *p != 0)
                    .ok_or_else(|| fail("Port außerhalb 1–65535"))?;
                (host, Some(port))
            }
            None => (text, None),
        };
        let host = host.strip_suffix('.').unwrap_or(host);
        if host.is_empty() {
            return Err(fail("Hostname fehlt"));
        }
        if host.contains('%') || host.contains(char::is_whitespace) {
            return Err(fail("ungültiger Hostname"));
        }
        if host.parse::<std::net::IpAddr>().is_ok() {
            return Err(fail("IP-Adressen sind nicht erlaubt, nur Hostnamen"));
        }
        let host = match url::Host::parse(host) {
            Ok(url::Host::Domain(domain)) => domain,
            Ok(url::Host::Ipv4(_) | url::Host::Ipv6(_)) => {
                return Err(fail("IP-Adressen sind nicht erlaubt, nur Hostnamen"))
            }
            Err(_) => return Err(fail("ungültiger Hostname")),
        };
        let host = host.trim_end_matches('.').to_ascii_lowercase();
        if host.is_empty() || host.starts_with('.') || host.contains("..") {
            return Err(fail("ungültiger Hostname"));
        }
        if host == "localhost" || host.ends_with(".localhost") {
            return Err(fail(
                "localhost lässt sich nicht listen; geben Sie dem Dienst einen Hostnamen",
            ));
        }
        Ok(AllowEntry { host, port })
    }

    /// Hostname in Vergleichsform (Punycode, klein, ohne Punkt am Ende).
    pub fn host(&self) -> &str {
        &self.host
    }

    /// Port des Eintrags; `None` = 80 und 443.
    pub fn port(&self) -> Option<u16> {
        self.port
    }

    /// Ob der Eintrag `host` (Vergleichsform der URL) auf `port` erlaubt.
    pub fn allows(&self, host: &str, port: u16) -> bool {
        let host = host.strip_suffix('.').unwrap_or(host);
        host.eq_ignore_ascii_case(&self.host)
            && match self.port {
                Some(p) => p == port,
                None => port == 80 || port == 443,
            }
    }
}

/// Positivliste: Hostnamen, die auf private Adressen auflösen dürfen (OUT-275, Klärung 1).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AllowList {
    entries: Vec<AllowEntry>,
}

impl AllowList {
    /// Leere Liste.
    pub fn new() -> Self {
        Self::default()
    }

    /// Liest alle Einträge; der erste ungültige bricht ab.
    ///
    /// # Errors
    /// [`AllowListError`] mit dem fehlerhaften Eintrag.
    pub fn parse<I, S>(entries: I) -> Result<Self, AllowListError>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let mut list = AllowList::new();
        for entry in entries {
            list.push(AllowEntry::parse(entry.as_ref())?);
        }
        Ok(list)
    }

    /// Fügt einen geprüften Eintrag hinzu (doppelte Einträge zählen einmal).
    pub fn push(&mut self, entry: AllowEntry) {
        if !self.entries.contains(&entry) {
            self.entries.push(entry);
        }
    }

    /// Vereinigt zwei Listen (Schalter und Umgebung, OUT-275).
    pub fn extend(&mut self, other: AllowList) {
        for entry in other.entries {
            self.push(entry);
        }
    }

    /// Einträge in Eingabereihenfolge.
    pub fn entries(&self) -> &[AllowEntry] {
        &self.entries
    }

    /// Keine Einträge?
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Ob `host` auf `port` gelistet ist. `host` ist der Host der Anfrage-URL (bei `http`/`https` bereits in
    /// Punycode und klein); Subdomains treffen nicht.
    pub fn allows(&self, host: &str, port: u16) -> bool {
        self.entries.iter().any(|e| e.allows(host, port))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(entries: &[&str]) -> AllowList {
        AllowList::parse(entries).unwrap()
    }

    // spec: OUT-275
    #[test]
    fn entry_without_port_allows_80_and_443_only() {
        let l = list(&["eigen.test"]);
        assert!(l.allows("eigen.test", 80));
        assert!(l.allows("eigen.test", 443));
        assert!(!l.allows("eigen.test", 8080));
        assert!(!l.allows("eigen.test", 1));
        let l = list(&["eigen.test:8080"]);
        assert!(l.allows("eigen.test", 8080));
        assert!(!l.allows("eigen.test", 8081));
        assert!(
            !l.allows("eigen.test", 80),
            "ein Port-Eintrag öffnet 80 nicht"
        );
        assert!(!l.allows("eigen.test", 443));
    }

    // spec: OUT-275
    #[test]
    fn comparison_is_exact_case_insensitive_and_ignores_a_trailing_dot() {
        let l = list(&["EIGEN.test:8080", "zweit.test."]);
        assert!(l.allows("eigen.test", 8080));
        assert!(l.allows("EIGEN.TEST", 8080));
        assert!(l.allows("eigen.test.", 8080));
        assert!(l.allows("zweit.test", 443));
        assert!(!l.allows("sub.eigen.test", 8080), "Subdomain trifft nicht");
        assert!(!l.allows("xeigen.test", 8080));
        assert!(!l.allows("eigen.test.evil.test", 8080));
        assert_eq!(l.entries()[0].host(), "eigen.test");
        assert_eq!(l.entries()[0].port(), Some(8080));
        assert_eq!(l.entries()[1].host(), "zweit.test");
        assert_eq!(l.entries()[1].port(), None);
    }

    // spec: OUT-275
    #[test]
    fn idn_entries_match_in_unicode_and_punycode_spelling() {
        let url: url::Url = "http://bücher.test:8080/".parse().unwrap();
        let host = url.host_str().unwrap();
        assert_eq!(host, "xn--bcher-kva.test");
        for entry in [
            "bücher.test:8080",
            "BÜCHER.test:8080",
            "xn--bcher-kva.test:8080",
        ] {
            let l = list(&[entry]);
            assert!(l.allows(host, 8080), "{entry}");
            assert!(!l.allows(host, 8081), "{entry}");
            assert_eq!(l.entries()[0].host(), "xn--bcher-kva.test", "{entry}");
        }
    }

    // spec: OUT-275
    #[test]
    fn invalid_entries_are_rejected_with_the_entry_in_the_message() {
        for bad in [
            "",
            "   ",
            "127.0.0.1",
            "127.0.0.1:8080",
            "10.0.0.5",
            "::1",
            "[::1]",
            "[::1]:8080",
            "2130706433",
            "0x7f.0.0.1",
            "*.eigen.test",
            "eigen.*",
            "*",
            "eigen.test:0",
            "eigen.test:65536",
            "eigen.test:-1",
            "eigen.test:",
            "eigen.test:80x",
            "localhost",
            "LOCALHOST",
            "localhost:8080",
            "x.localhost",
            "a.b.localhost.",
            "eigen test",
            "ei%67en.test",
            "eigen/test",
            "user@eigen.test",
            ":8080",
            ".",
        ] {
            let err = AllowEntry::parse(bad).expect_err(bad);
            assert_eq!(err.entry, bad);
            assert!(err.to_string().contains(&format!("\"{bad}\"")), "{err}");
            let err = AllowList::parse(["gut.test", bad]).expect_err(bad);
            assert_eq!(err.entry, bad);
        }
        assert!(AllowEntry::parse("eigen.test:1").is_ok());
        assert!(AllowEntry::parse("eigen.test:65535").is_ok());
        assert!(AllowEntry::parse("localhost.test").is_ok());
    }

    // spec: OUT-275
    #[test]
    fn lists_are_merged_without_duplicates() {
        let mut a = list(&["a.test", "b.test:8080"]);
        a.extend(list(&["A.test", "c.test"]));
        assert_eq!(a.entries().len(), 3);
        assert!(a.allows("c.test", 80));
        assert!(AllowList::new().is_empty());
        assert!(!AllowList::new().allows("a.test", 80));
    }
}
