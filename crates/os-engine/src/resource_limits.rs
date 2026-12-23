//! Grenzen je Ressourcentyp (01 CRAWL-157): `limits.max_image_urls`, `max_css_urls`, `max_javascript_urls`,
//! `max_media_urls`.
//!
//! * **Klasse:** Jede aufgenommene Ressource behält den Typ des Verweises, über den sie aufgenommen wurde; Rahmen gehören zu
//!   keinem Typ. Ziele ihrer HTTP-Weiterleitungen (auch HSTS) erben ihn über die ganze Kette. Die Klassen führt
//!   [`ResourceLimits`] als Bitmengen über die Kennungen, unabhängig von der Warteschlange und ihrer Auslagerung.
//! * **Was zählt:** eingereihte interne Ressourcen. Externe belegen das Budget der externen Prüfungen (CRAWL-156). Eine
//!   Ressource, die eine schon bekannte robots.txt sperrt, belegt keinen Platz und wird nicht übersprungen; sie wird wie
//!   sonst als gesperrt geführt.
//! * **Übersprungen bleibt übersprungen,** auch wenn die Grenze in einer Pause erhöht wird – außer die URL wird später als
//!   Seite gefunden; dann ist sie Seitenkandidat und zählt hier nicht.
//! * **Fortsetzen und Absturz:** Klassen und Zählerstände ergeben sich aus der Datei ([`ResourceLimits::restore`]): aus dem
//!   ersten Fundweg und den Weiterleitungen; wo der nicht genügt, aus der URL-Flagge [`FLAG_RESOURCE_CLASS`].

use std::collections::HashMap;
use std::sync::Arc;

use os_fetch::robots::RobotsGate;
use os_model::ext::{FLAG_RESOURCE_CLASS, RESOURCE_CLASS_BLOCKED};
use os_model::{
    CrawlConfig, LimitsConfig, LinkType, NotCrawledReason, ResourceKind, UrlId, WriteBatch,
};
use os_store::{CrawlFile, StoreError};

use crate::frontier::{Cand, FoundVia, IntakeReject};
use crate::queue::IdSet;

/// Wert von [`FLAG_RESOURCE_CLASS`] für eine URL, die als Seite aufgenommen wurde.
const PAGE: &str = "page";
const KINDS: [ResourceKind; 4] = [
    ResourceKind::Images,
    ResourceKind::Css,
    ResourceKind::JavaScript,
    ResourceKind::Media,
];

/// Klasse und Stand eines Typs.
#[derive(Default)]
struct Class {
    /// Grenze; 0 = unbegrenzt.
    max: u64,
    /// Aufgenommene interne Ressourcen.
    used: u64,
    /// Aufgenommene Ressourcen, auch externe (ihre Weiterleitung kann nach innen führen).
    ids: IdSet,
}

/// Stand der Ressourcengrenzen (Teil von [`Core`](crate::frontier::Core)).
#[derive(Default)]
pub(crate) struct ResourceLimits {
    classes: [Class; 4],
    /// Übersprungene URLs; ihre Abweisung ist geschrieben.
    skipped: IdSet,
    /// robots.txt des Laufs, nur mit einer Grenze.
    robots: Option<Arc<RobotsGate>>,
}

fn slot(kind: ResourceKind) -> usize {
    match kind {
        ResourceKind::Images => 0,
        ResourceKind::Css => 1,
        ResourceKind::JavaScript => 2,
        ResourceKind::Media => 3,
    }
}

impl ResourceLimits {
    /// Übernimmt die Grenzen (`0` = unbegrenzt).
    pub fn configure(&mut self, l: &LimitsConfig) {
        let max = [
            l.max_image_urls,
            l.max_css_urls,
            l.max_javascript_urls,
            l.max_media_urls,
        ];
        for (class, max) in self.classes.iter_mut().zip(max) {
            class.max = max;
        }
    }

    pub fn active(&self) -> bool {
        self.classes.iter().any(|c| c.max != 0)
    }

    pub fn set_robots(&mut self, gate: &Arc<RobotsGate>) {
        self.robots = self.active().then(|| Arc::clone(gate));
    }

    /// Die Ressource ist durch eine schon bekannte robots.txt gesperrt und belegt deshalb keinen Platz.
    fn is_blocked(&self, c: &Cand<'_>) -> bool {
        let limited = c.internal && c.resource.is_some_and(|k| self.classes[slot(k)].max != 0);
        limited && (self.robots.as_ref()).is_some_and(|gate| gate.blocks_already(&c.norm.url))
    }

    /// Typ einer aufgenommenen Ressource; `None` für Seiten, Rahmen und externe Prüfungen von Links.
    pub fn kind_of(&self, id: UrlId) -> Option<ResourceKind> {
        KINDS
            .into_iter()
            .find(|k| self.classes[slot(*k)].ids.get(id.0))
    }

    /// Prüft, ohne einen Platz zu vergeben. `known` ist die Kennung einer URL, die schon in der Datei steht.
    pub fn check(&self, c: &Cand<'_>, known: Option<UrlId>) -> Option<IntakeReject> {
        let kind = c.resource.filter(|_| c.internal)?;
        let class = &self.classes[slot(kind)];
        let exhausted = known.is_some_and(|id| self.skipped.get(id.0))
            || (class.max != 0 && class.used >= class.max && !self.is_blocked(c));
        exhausted.then_some(IntakeReject {
            reason: NotCrawledReason::ResourceLimit,
            in_tables: true,
            evidence: None,
        })
    }

    /// Hält Klasse und Platz einer URL fest, die unter `id` sicher eingereiht wird; `known`: Sie stand schon in der Datei.
    pub fn take(&mut self, c: &Cand<'_>, id: UrlId, known: bool, batch: &mut WriteBatch) {
        if known {
            self.skipped.clear(id.0);
        }
        let blocked = self.is_blocked(c);
        if let Some(kind) = c.resource {
            self.add(kind, id.0, c.internal && !blocked);
        }
        // Der erste gespeicherte Fundweg nennt die Klasse nicht: Die URL war schon über einen anderen Weg bekannt, oder sie
        // ist ein Weiterleitungsziel (mehrere Quellen können darauf zeigen).
        let redirected = matches!(c.via, FoundVia::Redirect { .. });
        if self.active() && (known || redirected || blocked) {
            let class = c.resource.map_or(PAGE, |k| k.as_str());
            let value = match blocked {
                true => format!("{RESOURCE_CLASS_BLOCKED}{class}"),
                false => class.to_string(),
            };
            batch
                .url_flags
                .push((id, FLAG_RESOURCE_CLASS.to_string(), Some(value)));
        }
    }

    /// „Neu crawlen“ holt eine übersprungene Ressource nach: Sie behält ihren Typ, auch für die Ziele ihrer Weiterleitungen.
    pub fn adopt(&mut self, id: UrlId, kind: ResourceKind, internal: bool) {
        self.skipped.clear(id.0);
        self.add(kind, id.0, internal);
    }

    fn add(&mut self, kind: ResourceKind, id: i64, internal: bool) {
        let class = &mut self.classes[slot(kind)];
        if class.ids.set(id) && internal {
            class.used += 1;
        }
    }

    /// Merkt eine Abweisung; `true` beim ersten Mal.
    pub fn first_skip(&mut self, id: UrlId) -> bool {
        self.skipped.set(id.0)
    }

    /// Fortsetzen: Grenzen der (womöglich geänderten) Konfiguration, Klassen und belegte Plätze aus der Datei.
    ///
    /// Ohne Grenzen, Budget, Musterdeckel, Fallenwächter und Unterordner-Modus wertet niemand die Klassen aus; dann entfällt der Lauf über
    /// die Fundwege.
    pub fn restore(
        file: &CrawlFile,
        cfg: &CrawlConfig,
        own_host_checks: bool,
    ) -> Result<Self, StoreError> {
        let l = &cfg.limits;
        let mut out = ResourceLimits::default();
        out.configure(l);
        let conn = file.conn();
        let mut stmt = conn.prepare(
            "SELECT id FROM urls WHERE state = 'discovered' AND not_crawled_reason = 'resource_limit'",
        )?;
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            out.skipped.set(row.get(0)?);
        }
        if !(out.active()
            || own_host_checks
            || l.max_urls_per_pattern != 0
            || cfg.trap_guard.enabled
            || l.max_external_urls != 0
            || l.max_external_urls_per_host != 0)
        {
            return Ok(out);
        }

        // Aufgenommene URLs: Kennung → intern.
        let mut admitted: HashMap<i64, bool> = HashMap::new();
        let mut redirected = IdSet::default();
        let mut stmt = conn.prepare(
            "SELECT id, is_internal, discovered_via FROM urls WHERE state IN ('queued', 'done')",
        )?;
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            let id: i64 = row.get(0)?;
            admitted.insert(id, row.get(1)?);
            if row.get::<_, String>(2)? == "redirect" {
                redirected.set(id);
            }
        }

        // 1. Ausdrücklich festgehaltene Klassen.
        let mut decided = IdSet::default();
        let mut flagged = IdSet::default();
        let mut stmt = conn.prepare("SELECT url_id, value FROM url_flags WHERE flag = ?1")?;
        let mut rows = stmt.query([FLAG_RESOURCE_CLASS])?;
        while let Some(row) = rows.next()? {
            let (id, value): (i64, String) = (row.get(0)?, row.get(1)?);
            decided.set(id);
            flagged.set(id);
            let free = value.strip_prefix(RESOURCE_CLASS_BLOCKED);
            let class = free.unwrap_or(&value);
            if let (Some(internal), Ok(kind)) = (admitted.get(&id), class.parse()) {
                out.add(kind, id, *internal && free.is_none());
            }
        }
        // 2. Erster Fundweg. Vor Schema 4 gibt es keine Fundwege; dann der erste Verweis.
        let edges: bool =
            conn.query_row("SELECT EXISTS (SELECT 1 FROM discovery_edges)", [], |r| {
                r.get(0)
            })?;
        let mut stmt = conn.prepare(if edges {
            "SELECT target_id, link_type FROM discovery_edges ORDER BY seq"
        } else {
            "SELECT target_id, link_type FROM links WHERE target_id IS NOT NULL ORDER BY source_id, position"
        })?;
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            let id: i64 = row.get(0)?;
            if !decided.set(id) {
                continue;
            }
            let link_type: Option<String> = row.get(1)?;
            let kind = link_type
                .and_then(|t| t.parse::<LinkType>().ok())
                .and_then(ResourceKind::of_link);
            if let (Some(internal), Some(kind)) = (admitted.get(&id), kind) {
                out.add(kind, id, *internal);
            }
        }
        // 3. Weiterleitungsziele ohne Flagge erben die Klasse ihrer Quelle.
        let mut target_of: HashMap<i64, i64> = HashMap::new();
        let mut stmt = conn.prepare(
            "SELECT id, redirect_target_id FROM urls \
              WHERE redirect_target_id IS NOT NULL AND redirect_type IN ('http', 'hsts_policy') ORDER BY id",
        )?;
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            target_of.insert(row.get(0)?, row.get(1)?);
        }
        let mut sources: Vec<i64> = target_of.keys().copied().collect();
        sources.sort_unstable();
        for source in sources {
            let Some(kind) = out.kind_of(UrlId(source)) else {
                continue;
            };
            let mut current = source;
            while let Some(&target) = target_of.get(&current) {
                let Some(internal) = admitted.get(&target).copied() else {
                    break;
                };
                if !redirected.get(target)
                    || flagged.get(target)
                    || out.kind_of(UrlId(target)).is_some()
                {
                    break;
                }
                out.add(kind, target, internal);
                current = target;
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frontier::{Core, Purpose};
    use os_model::{DiscoveryKind, RedirectType, UrlState};
    use os_url::{NormUrl, RuleSet};

    fn cand<'a>(n: &'a NormUrl, link: LinkType) -> Cand<'a> {
        let resource = ResourceKind::of_link(link);
        Cand {
            norm: n,
            internal: true,
            kind: DiscoveryKind::Link,
            via: FoundVia::Link,
            resource,
            store: true,
            crawl: true,
            reason: None,
            resource_like: resource.is_some(),
            apply_rules: true,
            purpose: if resource.is_some() {
                Purpose::Resource
            } else {
                Purpose::Page
            },
            source: None,
        }
    }

    fn core(f: impl FnOnce(&mut LimitsConfig)) -> Core {
        let mut core = Core::new(0, None);
        let mut limits = LimitsConfig::default();
        f(&mut limits);
        core.resource_limits.configure(&limits);
        core.external_budget.configure(&limits);
        core
    }

    fn find(core: &mut Core, path: &str, link: LinkType, b: &mut WriteBatch) -> UrlId {
        let n = os_url::parse_start_url(&format!("https://site.test{path}")).unwrap();
        let rules = RuleSet::compile(&[], &[], false).unwrap();
        core.discover(&cand(&n, link), Some(1), 0, 0, &rules, b)
    }

    fn skipped(b: &WriteBatch) -> Vec<&str> {
        let reason = Some(NotCrawledReason::ResourceLimit);
        b.new_urls
            .iter()
            .filter(|u| u.not_crawled_reason == reason && u.state == UrlState::Discovered)
            .map(|u| u.url.trim_start_matches("https://site.test"))
            .collect()
    }

    // spec: CRAWL-157
    #[test]
    fn each_kind_has_its_own_limit_and_untyped_embeds_count_as_css() {
        let mut core = core(|l| {
            l.max_image_urls = 1;
            l.max_css_urls = 2;
        });
        let mut b = WriteBatch::default();
        for (path, link) in [
            ("/a.png", LinkType::Image),
            ("/b.png", LinkType::Image),
            ("/a.css", LinkType::Css),
            ("/schrift.woff2", LinkType::Other), // auch object, embed und preload ohne erkennbaren Typ
            ("/b.css", LinkType::Css),
            ("/a.js", LinkType::JavaScript),
            ("/b.js", LinkType::JavaScript),
            ("/a.mp4", LinkType::Media),
            ("/rahmen", LinkType::Iframe),
            ("/seite", LinkType::Hyperlink),
        ] {
            find(&mut core, path, link, &mut b);
        }
        assert_eq!(skipped(&b), ["/b.png", "/b.css"]);
        assert!(b.new_urls.iter().all(|u| u.in_tables));
    }

    // spec: CRAWL-157
    #[test]
    fn a_skipped_resource_is_written_once_and_fetched_when_linked() {
        let mut core = core(|l| l.max_image_urls = 1);
        let mut b = WriteBatch::default();
        find(&mut core, "/a.png", LinkType::Image, &mut b);
        let id = find(&mut core, "/b.png", LinkType::Image, &mut b);
        for _ in 0..3 {
            find(&mut core, "/b.png", LinkType::Image, &mut b);
        }
        assert!(b.url_updates.is_empty(), "{:?}", b.url_updates);
        find(&mut core, "/b.png", LinkType::Hyperlink, &mut b);
        assert!(core.frontier.contains(id));
        assert_eq!(core.resource_limits.kind_of(id), None);
        // Der Platz der Bilder ist unverändert vergeben.
        find(&mut core, "/c.png", LinkType::Image, &mut b);
        assert_eq!(skipped(&b), ["/b.png", "/c.png"]);
    }

    // spec: CRAWL-157, CRAWL-156, CRAWL-010
    #[test]
    fn the_redirect_target_of_a_resource_keeps_its_kind_and_uses_no_budget() {
        let mut core = core(|l| {
            l.max_image_urls = 2;
            l.max_external_urls = 1;
        });
        core.folder_policy = Some(("/blog/".to_string(), true));
        let mut b = WriteBatch::default();
        let image = find(&mut core, "/bilder/a.png", LinkType::Image, &mut b);
        let rules = RuleSet::compile(&[], &[], false).unwrap();
        let mut hop = |core: &mut Core, from: UrlId, path: &str| {
            let n = os_url::parse_start_url(&format!("https://site.test{path}")).unwrap();
            let mut c = cand(&n, LinkType::Hyperlink);
            c.kind = DiscoveryKind::Redirect;
            c.resource = core.resource_limits.kind_of(from);
            c.via = FoundVia::Redirect {
                kind: RedirectType::Http,
                from_resource: c.resource.is_some(),
            };
            core.discover(&c, Some(2), 1, 0, &rules, &mut b)
        };
        let second = hop(&mut core, image, "/bilder/b.png");
        assert_eq!(
            core.resource_limits.kind_of(second),
            Some(ResourceKind::Images)
        );
        let third = hop(&mut core, second, "/bilder/c.png");
        assert!(
            !core.frontier.contains(third),
            "die Grenze beendet die Kette"
        );
        // Das Budget ist noch frei.
        let check = find(&mut core, "/shop/1", LinkType::Hyperlink, &mut b);
        assert!(core.frontier.contains(check));
        let checks: Vec<_> = b
            .url_flags
            .iter()
            .filter(|f| f.1 == os_model::ext::FLAG_EXTERNAL_CHECK)
            .map(|f| (f.0, f.2.as_deref()))
            .collect();
        assert_eq!(
            checks,
            [
                (second, Some(os_model::ext::EXTERNAL_CHECK_RESOURCE)),
                (check, None)
            ]
        );
    }
}
