//! Budget der externen Prüfungen (01 CRAWL-156): `limits.max_external_urls` und `limits.max_external_urls_per_host`.
//!
//! * **Was zählt:** jede eingereihte externe URL – Links, Ressourcen, Weiterleitungsziele, auch mit „immer folgen“
//!   (Klärung 4) – und jede externe Prüfung auf dem eigenen Host außerhalb des Startordners (Klärung 1). Interne Seiten und
//!   Ressourcen berührt das Budget nie.
//! * **Wann:** Der Platz ist mit dem Einreihen vergeben und bleibt es, auch wenn robots.txt oder der Zielschutz den Abruf
//!   danach verhindert (Klärung 3). Abrufe von robots.txt und Sitemaps laufen nicht über die Aufnahme und zählen nie.
//! * **Je Host:** maßgeblich ist der Hostname ohne Schema und Port (Klärung 5).
//! * **Fortsetzen und Absturz:** Der Stand ist kein eigener Zähler in der Datei, sondern ergibt sich aus den wartenden und
//!   abgerufenen URLs ([`ExternalBudget::restore`]); er passt damit immer zur Datei. Eine übersprungene URL bleibt
//!   übersprungen, auch wenn das Budget in der Pause erhöht oder ausgeschaltet wird (Grundsätze des Nachtrags); neu
//!   gefundene URLs folgen dem neuen Budget.

use std::collections::HashMap;

use os_model::{LimitsConfig, NotCrawledReason, UrlId};
use os_store::{CrawlFile, StoreError};
use url::Url;

use crate::frontier::{Cand, IntakeReject, Purpose};
use crate::queue::IdSet;
use crate::resource_limits::ResourceLimits;

/// Stand des Budgets (Teil von [`Core`](crate::frontier::Core)). Ohne Grenzen führt es keine Zähler.
#[derive(Default)]
pub(crate) struct ExternalBudget {
    max_total: u64,
    max_per_host: u64,
    total: u64,
    hosts: HashMap<Box<str>, u64>,
    /// Übersprungene URLs; ihre Abweisung ist geschrieben.
    skipped: IdSet,
}

/// Belegt die URL einen Platz? Der Zweck „extern“ schließt den eigenen Host außerhalb des Startordners ein; Ziele
/// weitergeleiteter Ressourcen des eigenen Hosts sind dort Ressourcen (CRAWL-157, Klärung 2).
fn counts(c: &Cand<'_>) -> bool {
    !c.internal || (c.purpose == Purpose::External && c.resource.is_none())
}

fn host_of(url: &Url) -> String {
    let host = url.host_str().unwrap_or_default();
    host.trim_end_matches('.').to_ascii_lowercase()
}

impl ExternalBudget {
    /// Übernimmt die Grenzen (`0` = unbegrenzt).
    pub fn configure(&mut self, limits: &LimitsConfig) {
        self.max_total = limits.max_external_urls;
        self.max_per_host = limits.max_external_urls_per_host;
    }

    fn active(&self) -> bool {
        self.max_total != 0 || self.max_per_host != 0
    }

    /// Prüft, ohne einen Platz zu vergeben: Abweisung, wenn eines der Budgets erschöpft ist.
    /// `known` ist die Kennung einer URL, die schon in der Datei steht.
    pub fn check(&self, c: &Cand<'_>, known: Option<UrlId>) -> Option<IntakeReject> {
        if !counts(c) {
            return None;
        }
        let exhausted = known.is_some_and(|id| self.skipped.get(id.0))
            || (self.max_total != 0 && self.total >= self.max_total)
            || (self.max_per_host != 0
                && self
                    .hosts
                    .get(host_of(&c.norm.url).as_str())
                    .is_some_and(|n| *n >= self.max_per_host));
        exhausted.then_some(IntakeReject {
            reason: NotCrawledReason::ExternalBudget,
            in_tables: true,
            evidence: None,
        })
    }

    /// Vergibt den Platz einer URL, die sicher eingereiht wird.
    pub fn take(&mut self, c: &Cand<'_>, known: Option<UrlId>) {
        // Etwa ein Bild auf dem eigenen Host, das zuerst als Link außerhalb des Startordners übersprungen wurde.
        if let Some(id) = known {
            self.skipped.clear(id.0);
        }
        if self.active() && counts(c) {
            self.add(&c.norm.url);
        }
    }

    fn add(&mut self, url: &Url) {
        self.total += 1;
        if self.max_per_host != 0 {
            *self.hosts.entry(host_of(url).into()).or_default() += 1;
        }
    }

    /// Merkt eine Abweisung; `true` beim ersten Mal. Eine übersprungene URL kommt bei jedem weiteren Verweis erneut an die
    /// Aufnahme, ihre Zeile bleibt dann unverändert.
    pub fn first_skip(&mut self, id: UrlId) -> bool {
        self.skipped.set(id.0)
    }

    /// Fortsetzen: die Grenzen der (womöglich geänderten) Konfiguration und die belegten Plätze aus der Datei.
    /// `own_checks` = externe Prüfungen auf dem eigenen Host; `resources` nennt die Ressourcen darunter.
    pub fn restore(
        file: &CrawlFile,
        limits: &LimitsConfig,
        own_checks: &IdSet,
        resources: &ResourceLimits,
    ) -> Result<Self, StoreError> {
        let mut budget = ExternalBudget::default();
        budget.configure(limits);
        let mut stmt = file.conn().prepare(
            "SELECT id FROM urls WHERE state = 'discovered' AND not_crawled_reason = 'external_budget'",
        )?;
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            budget.skipped.set(row.get(0)?);
        }
        if !budget.active() {
            return Ok(budget);
        }
        let mut stmt = file.conn().prepare(
            "SELECT id, url, is_internal FROM urls \
              WHERE state IN ('queued', 'done') AND discovered_via <> 'robots_txt' \
                AND NOT (discovered_via = 'sitemap' \
                         AND id IN (SELECT url_id FROM sitemaps WHERE url_id IS NOT NULL))",
        )?;
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            let (id, internal): (i64, bool) = (row.get(0)?, row.get(2)?);
            let own_check = own_checks.get(id) && resources.kind_of(UrlId(id)).is_none();
            if internal && !own_check {
                continue;
            }
            if let Ok(url) = Url::parse(&row.get::<_, String>(1)?) {
                budget.add(&url);
            }
        }
        Ok(budget)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frontier::{Core, FoundVia, Pop};
    use os_model::{DiscoveryKind, UrlState, WriteBatch};
    use os_url::{NormUrl, RuleSet};

    fn cand(n: &NormUrl, internal: bool) -> Cand<'_> {
        Cand {
            norm: n,
            internal,
            kind: DiscoveryKind::Link,
            via: FoundVia::Link,
            resource: None,
            store: true,
            crawl: true,
            reason: None,
            resource_like: false,
            apply_rules: true,
            purpose: if internal {
                Purpose::Page
            } else {
                Purpose::External
            },
            source: None,
        }
    }

    fn core(total: u64, per_host: u64) -> Core {
        let mut core = Core::new(0, None);
        core.external_budget.configure(&LimitsConfig {
            max_external_urls: total,
            max_external_urls_per_host: per_host,
            ..LimitsConfig::default()
        });
        core
    }

    fn find(core: &mut Core, url: &str, internal: bool, b: &mut WriteBatch) {
        let n = os_url::parse_start_url(url).unwrap();
        let rules = RuleSet::compile(&[], &[], false).unwrap();
        core.discover(&cand(&n, internal), Some(1), 0, 0, &rules, b);
    }

    fn queued(b: &WriteBatch) -> Vec<&str> {
        b.new_urls
            .iter()
            .filter(|u| u.state == UrlState::Queued)
            .map(|u| u.url.as_str())
            .collect()
    }

    // spec: CRAWL-156
    #[test]
    fn the_host_budget_ignores_scheme_and_port() {
        let mut core = core(0, 2);
        let mut b = WriteBatch::default();
        for url in [
            "http://fremd.test/1",
            "https://fremd.test:8443/2",
            "http://FREMD.test:8080/3",
            "https://fremd.test/4",
            "https://www.fremd.test/5",
        ] {
            find(&mut core, url, false, &mut b);
        }
        assert_eq!(
            queued(&b),
            [
                "http://fremd.test/1",
                "https://fremd.test:8443/2",
                "https://www.fremd.test/5",
            ]
        );
        assert!(b.new_urls.iter().all(|u| u.in_tables));
        let reason = Some(NotCrawledReason::ExternalBudget);
        assert_eq!(
            b.new_urls
                .iter()
                .filter(|u| u.not_crawled_reason == reason)
                .count(),
            2
        );
    }

    // spec: CRAWL-156
    #[test]
    fn internal_urls_never_touch_the_budget_and_checks_on_the_own_host_do() {
        let mut core = core(2, 0);
        core.folder_policy = Some(("/blog/".to_string(), true));
        let mut b = WriteBatch::default();
        for i in 0..5 {
            find(
                &mut core,
                &format!("https://site.test/blog/{i}"),
                true,
                &mut b,
            );
        }
        find(&mut core, "https://site.test/shop/1", true, &mut b);
        find(&mut core, "https://fremd.test/1", false, &mut b);
        find(&mut core, "https://site.test/shop/2", true, &mut b);
        find(&mut core, "https://site.test/blog/5", true, &mut b);
        // Ein Bild außerhalb des Ordners ist eine gewöhnliche interne Ressource (Klärung 2).
        let n = os_url::parse_start_url("https://site.test/bilder/a.png").unwrap();
        let mut image = cand(&n, true);
        image.resource_like = true;
        image.resource = Some(os_model::ResourceKind::Images);
        image.purpose = Purpose::Resource;
        let rules = RuleSet::compile(&[], &[], false).unwrap();
        core.discover(&image, Some(1), 0, 0, &rules, &mut b);
        let skipped: Vec<_> = b
            .new_urls
            .iter()
            .filter(|u| u.not_crawled_reason.is_some())
            .map(|u| u.url.as_str())
            .collect();
        assert_eq!(skipped, ["https://site.test/shop/2"]);
    }

    // spec: CRAWL-156
    #[test]
    fn a_skipped_url_found_again_is_written_once() {
        let mut core = core(1, 0);
        let mut b = WriteBatch::default();
        find(&mut core, "https://fremd.test/1", false, &mut b);
        for _ in 0..3 {
            find(&mut core, "https://fremd.test/2", false, &mut b);
            find(&mut core, "https://fremd.test/1", false, &mut b);
        }
        assert_eq!(b.new_urls.len(), 2);
        assert!(b.url_updates.is_empty(), "{:?}", b.url_updates);
        assert!(matches!(core.try_pop(), Pop::Item(_)));
        assert!(matches!(core.try_pop(), Pop::Empty));
    }

    // spec: CRAWL-156
    #[test]
    fn a_url_known_without_a_fetch_takes_the_budget_reason_once() {
        let mut core = core(1, 0);
        let mut b = WriteBatch::default();
        let n = os_url::parse_start_url("https://fremd.test/2").unwrap();
        let rules = RuleSet::compile(&[], &[], false).unwrap();
        let mut stored = cand(&n, false);
        stored.crawl = false;
        stored.reason = Some(NotCrawledReason::Nofollow);
        core.discover(&stored, Some(1), 0, 0, &rules, &mut b);
        find(&mut core, "https://fremd.test/1", false, &mut b);
        for _ in 0..3 {
            find(&mut core, "https://fremd.test/2", false, &mut b);
        }
        let states = b
            .url_updates
            .iter()
            .filter(|u| matches!(u, os_model::UrlUpdate::State { reason, .. } if *reason == Some(NotCrawledReason::ExternalBudget)))
            .count();
        assert_eq!((states, b.url_updates.len()), (1, 1));
    }
}
