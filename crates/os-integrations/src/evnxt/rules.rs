//! Regeln vor dem Senden (CLOUD-010, CLOUD-015, CLOUD-018) als reine Funktionen über gelesenen Angaben.
use std::collections::BTreeSet;
use std::path::Path;

use os_fetch::guard::address::is_blocked;
use os_fetch::{redact, SecretStore};
use os_model::evnxt::Website;
use os_model::Clock;
use os_store::registry::evnxt::{upload_facts, UploadFacts};
use os_store::share::{assess, Assessment, Finding, FindingKind, KnownSecret, NotSendable};
use url::{Host, Url};

use super::SendError;

/// Bestätigung, die der Nutzer bei jedem Senden eigens geben muss.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Confirmation {
    /// Der Crawl lief mit Anmeldung; der Quelltext kann nicht öffentliche Inhalte enthalten.
    Login,
    /// Die Start-URL hat eine private oder lokale Adresse.
    PrivateAddress,
    /// Im Quelltext steht ein Cookie-Wert der Website (nur Crawls ohne Anmeldung; erst nach dem Bau bekannt).
    SiteCookies,
    /// Im Quelltext steht der Wert eines harmlosen eigenen Request-Headers (erst nach dem Bau bekannt).
    OwnHeaders,
}

/// Bestätigungen, die die Funde einer fertigen Kopie verlangen.
pub fn confirmations_for(findings: &[Finding]) -> BTreeSet<Confirmation> {
    findings.iter().filter_map(confirmation_for).collect()
}

/// Bestätigung für einen Fund. Funde, die das Senden verweigern, lassen sich nicht bestätigen.
pub fn confirmation_for(finding: &Finding) -> Option<Confirmation> {
    match finding.kind {
        FindingKind::SiteCookie => Some(Confirmation::SiteCookies),
        FindingKind::OwnHeader { .. } => Some(Confirmation::OwnHeaders),
        FindingKind::Userinfo { .. } | FindingKind::Secret { .. } => None,
    }
}

/// Ein Crawl vor dem Senden: Angaben und Ergebnis der Erkennung.
#[derive(Debug, Clone, PartialEq)]
pub struct Inspection {
    /// Angaben für den Dialog.
    pub facts: UploadFacts,
    /// Sendbar oder nicht, mit Grund.
    pub assessment: Assessment,
}

/// Prüft eine Crawl-Datei beliebiger Schemaversion, ohne sie zu verändern. Blockiert; auf einem Blocking-Thread aufrufen.
pub fn inspect(path: &Path, clock: &dyn Clock) -> Result<Inspection, SendError> {
    Ok(Inspection {
        assessment: assess(path, clock)?,
        facts: upload_facts(path, &has_sensitive_params)?,
    })
}

/// Ob die Meldung „nicht sendbar“ das Angebot „Als Cloud-Crawl neu starten…“ bekommt (CLOUD-018).
pub fn offers_restart(reason: NotSendable) -> bool {
    matches!(
        reason,
        NotSendable::SourceNotStored | NotSendable::HeadersNotStored
    )
}

/// Ob die Adresse einen Query-Parameter der Namensliste aus OUT-243 hat.
pub fn has_sensitive_params(url: &str) -> bool {
    url.find('?')
        .is_some_and(|i| redact::url(&url[i..]) != url[i..])
}

/// Bestätigungen, die schon vor dem Bau der Kopie feststehen.
pub fn required_confirmations(facts: &UploadFacts) -> Vec<Confirmation> {
    let private = facts.start_url.as_deref().is_some_and(is_private_address);
    [
        (facts.with_login, Confirmation::Login),
        (private, Confirmation::PrivateAddress),
    ]
    .into_iter()
    .filter_map(|(needed, c)| needed.then_some(c))
    .collect()
}

/// Private oder lokale Adresse: Loopback, private Netze, Hostname ohne Punkt, `.local`, `.internal`, `.test`.
pub fn is_private_address(url: &str) -> bool {
    let Ok(url) = Url::parse(url) else {
        return false;
    };
    match url.host() {
        Some(Host::Ipv4(ip)) => is_blocked(ip.into()),
        Some(Host::Ipv6(ip)) => is_blocked(ip.into()),
        Some(Host::Domain(name)) => {
            let name = name.trim_end_matches('.').to_ascii_lowercase();
            !name.contains('.')
                || [".local", ".internal", ".test", ".localhost"]
                    .iter()
                    .any(|suffix| name.ends_with(suffix))
        }
        None => false,
    }
}

/// Grobe Schätzung der gepackten Größe („ca.“): Quelltext liegt schon komprimiert in der Datei, dazu Erfahrungswerte je URL
/// und je Link. Maßgeblich ist die fertige Kopie.
pub fn estimated_bytes(facts: &UploadFacts) -> u64 {
    facts
        .source_bytes
        .saturating_add(facts.urls_total.saturating_mul(160))
        .saturating_add(facts.links.saturating_mul(24))
}

/// Vergleichsform eines Hosts: klein, Punycode, ohne Port, ohne führendes `www.`. `address` ist eine Domain oder eine URL.
fn host_key(address: &str) -> Option<String> {
    let address = address.trim();
    let url = if address.contains("://") {
        Url::parse(address)
    } else {
        Url::parse(&format!("http://{address}/"))
    }
    .ok()?;
    if !matches!(url.scheme(), "http" | "https") {
        return None;
    }
    let host = url.host_str()?.trim_end_matches('.').to_ascii_lowercase();
    // `www.de` ist selbst eine Domain; ohne `www.` bliebe nur die Endung.
    let bare = host.strip_prefix("www.").filter(|rest| rest.contains('.'));
    Some(bare.unwrap_or(&host).to_string()).filter(|h| !h.is_empty())
}

/// Ob der Host von `address` zur Domain der Website passt: gleich oder Subdomain, Vergleich an der Punktgrenze.
pub fn host_matches(address: &str, domain: &str) -> bool {
    let (Some(host), Some(domain)) = (host_key(address), host_key(domain)) else {
        return false;
    };
    host == domain
        || host
            .strip_suffix(domain.as_str())
            .is_some_and(|sub| sub.ends_with('.'))
}

/// Ob die Website zum Crawl passt: Host der Start-URL oder Host am Ende ihrer Weiterleitungskette.
pub fn website_matches(facts: &UploadFacts, website: &Website) -> bool {
    [&facts.start_url, &facts.final_url]
        .into_iter()
        .flatten()
        .any(|address| host_matches(address, &website.domain))
}

/// Die Websites für den Sendedialog.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Candidates {
    /// Passende Websites, längste Domain zuerst; auch nicht freigeschaltete (`uploads_allowed = false`: sichtbar, nicht
    /// wählbar).
    pub matching: Vec<Website>,
    /// Vorauswahl: die wählbare mit der längsten Domain.
    pub preselected: Option<usize>,
}

/// Passende Websites. Leer heißt: Der Dialog verweist zum Anlegen auf evnxt.
pub fn candidates(facts: &UploadFacts, websites: &[Website]) -> Candidates {
    let mut matching: Vec<Website> = websites
        .iter()
        .filter(|w| website_matches(facts, w))
        .cloned()
        .collect();
    matching.sort_by_key(|w| std::cmp::Reverse(host_key(&w.domain).map_or(0, |h| h.len())));
    Candidates {
        preselected: matching.iter().position(|w| w.uploads_allowed),
        matching,
    }
}

/// Website zu einer ID oder Domain (`--send-evnxt <website>`). Fehler: die Kandidaten, leer bei keiner.
pub fn find_website<'a>(wanted: &str, websites: &'a [Website]) -> Result<&'a Website, Vec<String>> {
    if let Some(site) = websites.iter().find(|w| w.id == wanted) {
        return Ok(site);
    }
    let key = host_key(wanted);
    let found: Vec<&Website> = websites
        .iter()
        .filter(|w| key.is_some() && host_key(&w.domain) == key)
        .collect();
    match found.as_slice() {
        [one] => Ok(one),
        [] => Err(websites.iter().map(|w| w.domain.clone()).collect()),
        many => Err(many
            .iter()
            .map(|w| format!("{} ({})", w.domain, w.id))
            .collect()),
    }
}

/// Ob die Vorprüfung wegen des Kontingents sperrt. Ein schon gezählter Crawl sperrt nie; es entscheidet die Anmeldung.
pub fn quota_blocks(website: &Website, already_counted: bool) -> bool {
    website.quota_exhausted() && !already_counted
}

/// Liest bekannte Geheimnisse, nach denen die Kopie durchsucht wird: Paare aus Bezeichnung (Integration) und Kennung im
/// Schlüsselbund. Ein fehlender Eintrag ist kein Fehler; ein nicht lesbarer verhindert das Senden (CLOUD-011).
pub fn read_secrets(
    store: &dyn SecretStore,
    entries: &[(&str, &str)],
) -> Result<Vec<KnownSecret>, SendError> {
    let mut secrets = Vec::new();
    for (label, id) in entries {
        let value = store
            .try_get(id)
            .map_err(|_| SendError::SecretUnreadable((*label).into()))?;
        secrets.extend(value.map(|v| KnownSecret::new(*label, v)));
    }
    Ok(secrets)
}

#[cfg(test)]
mod tests {
    use super::*;
    use os_model::evnxt::Quota;
    use os_model::{CrawlMode, IdSource, SeededIds, Timestamp};

    fn site(id: &str, domain: &str) -> Website {
        Website {
            id: id.into(),
            name: None,
            domain: domain.into(),
            uploads_allowed: true,
            quota: None,
        }
    }

    fn facts(start: &str, last: Option<&str>) -> UploadFacts {
        UploadFacts {
            crawl_id: SeededIds::new(1).new_crawl_id(Timestamp::now_utc()),
            name: "a".into(),
            mode: CrawlMode::Spider,
            start_url: Some(start.into()),
            final_url: last.map(Into::into),
            started_at: None,
            ended_at: None,
            urls_total: 10,
            urls_crawled: 10,
            incomplete: false,
            sensitive_urls: 0,
            with_login: false,
            file_bytes: 1000,
            source_bytes: 500,
            links: 10,
        }
    }

    // spec: CLOUD-010
    #[test]
    fn hosts_match_by_equality_or_subdomain() {
        for (start, domain, ok) in [
            ("https://example.org/", "example.org", true),
            ("https://www.example.org/", "example.org", true),
            ("https://example.org/", "www.example.org", true),
            ("https://WWW.Example.org:8443/a", "example.org", true),
            ("https://shop.example.org/", "example.org", true),
            ("https://example.org/", "shop.example.org", false),
            ("https://notexample.org/", "example.org", false),
            ("https://example.org.evil.test/", "example.org", false),
            ("https://example.org@evil.test/", "example.org", false),
            ("https://bücher.example/", "xn--bcher-kva.example", true),
            ("https://xn--bcher-kva.example/", "Bücher.example", true),
            ("https://example.org/", "https://example.org/", true),
            ("https://shop.de/", "www.de", false),
            ("http://127.0.0.1:8080/", "127.0.0.1", true),
            ("https://example.org/", "", false),
        ] {
            assert_eq!(host_matches(start, domain), ok, "{start} / {domain}");
        }
    }

    // spec: CLOUD-010
    #[test]
    fn the_redirect_target_counts_and_the_longest_domain_is_preselected() {
        let sites = [
            site("a", "example.org"),
            site("b", "shop.example.org"),
            site("c", "andere.example"),
        ];
        let c = candidates(
            &facts("http://alt.test/", Some("https://example.org/")),
            &sites,
        );
        assert_eq!(c.matching, [sites[0].clone()]);
        let c = candidates(&facts("https://shop.example.org/", None), &sites);
        assert_eq!(c.matching[c.preselected.unwrap()].id, "b");
        assert_eq!(c.matching.len(), 2);
        let none = candidates(&facts("https://fremd.example/", None), &sites);
        assert_eq!(none, Candidates::default());
    }

    // spec: CLOUD-003
    #[test]
    fn a_locked_website_is_visible_but_not_preselected() {
        let mut locked = site("b", "shop.example.org");
        locked.uploads_allowed = false;
        let sites = [site("a", "example.org"), locked];
        let c = candidates(&facts("https://shop.example.org/", None), &sites);
        assert_eq!(c.matching.len(), 2);
        assert_eq!(c.matching[c.preselected.unwrap()].id, "a");
    }

    // spec: CLOUD-010
    #[test]
    fn private_addresses_and_logins_need_a_confirmation() {
        for (url, private) in [
            ("http://127.0.0.1/", true),
            ("http://[::1]/", true),
            ("http://192.168.1.4/", true),
            ("http://10.0.0.1:81/", true),
            ("http://intranet/", true),
            ("http://localhost:3000/", true),
            ("http://drucker.local/", true),
            ("http://wiki.internal./", true),
            ("http://a.test/", true),
            ("https://example.org/", false),
            ("https://local.example.org/", false),
            ("https://93.184.216.34/", false),
        ] {
            assert_eq!(is_private_address(url), private, "{url}");
        }
        let mut f = facts("http://127.0.0.1/", None);
        f.with_login = true;
        assert_eq!(
            required_confirmations(&f),
            [Confirmation::Login, Confirmation::PrivateAddress]
        );
        assert!(required_confirmations(&facts("https://example.org/", None)).is_empty());
    }

    // spec: CLOUD-010
    #[test]
    fn sensitive_query_names_follow_the_log_list() {
        for (url, hit) in [
            ("https://a.example/?token=1", true),
            ("https://a.example/?a=1&API_KEY=2#x", true),
            ("https://a.example/?tokens=1", false),
            ("https://user:pw@a.example/?a=1", false),
            ("https://a.example/token=1", false),
        ] {
            assert_eq!(has_sensitive_params(url), hit, "{url}");
        }
    }

    // spec: CLOUD-010
    #[test]
    fn the_quota_blocks_unless_the_crawl_was_counted() {
        let mut w = site("a", "example.org");
        assert!(!quota_blocks(&w, false));
        w.quota = Some(Quota {
            used: Some(10),
            limit: Some(10),
            ..Quota::default()
        });
        assert!(quota_blocks(&w, false));
        assert!(!quota_blocks(&w, true));
    }

    // spec: CLOUD-015
    #[test]
    fn a_website_is_found_by_id_or_unique_domain() {
        let sites = [
            site("a", "example.org"),
            site("b", "shop.example.org"),
            site("c", "www.shop.example.org"),
        ];
        assert_eq!(find_website("b", &sites).unwrap().id, "b");
        assert_eq!(find_website("www.example.org", &sites).unwrap().id, "a");
        assert_eq!(
            find_website("shop.example.org", &sites).unwrap_err().len(),
            2
        );
        assert_eq!(find_website("fremd.example", &sites).unwrap_err().len(), 3);
    }

    // spec: CLOUD-018
    #[test]
    fn a_restart_is_offered_only_when_it_helps() {
        assert!(offers_restart(NotSendable::SourceNotStored));
        assert!(offers_restart(NotSendable::HeadersNotStored));
        assert!(!offers_restart(NotSendable::NoHtmlPages));
        assert!(!offers_restart(NotSendable::ListMode));
    }

    // spec: CLOUD-011
    #[test]
    fn an_unreadable_secret_names_the_integration_and_stops() {
        struct Locked;
        impl SecretStore for Locked {
            fn get(&self, _: &str) -> Option<String> {
                None
            }
            fn try_get(&self, _: &str) -> Result<Option<String>, os_fetch::SecretError> {
                Err(os_fetch::SecretError::new("gesperrt"))
            }
        }
        let e = read_secrets(&Locked, &[("Moz", "moz")]).unwrap_err();
        assert!(e.to_string().contains("Moz"), "{e}");
        let store = os_fetch::MemorySecretStore::new();
        store.set("moz", "geheimer-wert-123");
        let found = read_secrets(&store, &[("Moz", "moz"), ("Ahrefs", "ahrefs")]).unwrap();
        assert_eq!(found.len(), 1);
        assert!(!format!("{found:?}").contains("geheimer-wert"));
    }
}
