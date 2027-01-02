//! Frontier und Kernzustand der Engine: Seen-Set, Warteschlange (BFS), Kennungen, Limit-Reservierung.
//!
//! * **Reihenfolge:** `(Priorität, Tiefe, seq)` aufsteigend. Priorität 0 = über Links erreichbar, 1 = nur über
//!   eine Sitemap (ohne Tiefe, hinter allen Link-URLs, CRAWL-005). Es wird immer der kleinste Schlüssel
//!   gestartet, also beginnt keine URL der Tiefe n+1, solange eine bekannte URL der Tiefe n noch wartet.
//! * **Warteschlange:** `queue::Frontier`. Sie liegt im RAM, solange sie klein ist; wächst sie über das Doppelte des
//!   Fensters (`queue::QUEUE_WINDOW`), bleiben im RAM nur die Einträge mit den kleinsten Schlüsseln, der Rest steht
//!   nur in der Tabelle `queue` der Crawl-Datei und wird nachgeladen (K-78 b, Einzelheiten dort).
//! * **Seen-Set:** kompakte Menge im RAM (`seen::SeenSet`, K-78 a: 64-Bit-Schlüssel plus unabhängiger 32-Bit-
//!   Fingerabdruck, 16 Byte je Eintrag, echte Kollisionen in einer Überlaufmenge mit voller Adresse), SQLite-
//!   `UNIQUE` ist die Wahrheit in der Datei. Die Entdeckung ist atomar: Nachschlagen, Kennung vergeben und
//!   Einplanen geschehen unter derselben Sperre, damit eine URL auch bei 200 Threads nie zweimal eingeplant wird.
//! * **Mindesttiefe:** Wird eine bekannte URL über einen kürzeren Weg erneut gefunden, sinkt ihre Tiefe
//!   (`UrlUpdate::Depth`); wartet sie noch, wird sie neu einsortiert. Bereits abgerufene Seiten geben die
//!   neue Tiefe nicht an ihre Kinder weiter.
//! * **Limit:** `max_urls` wird beim Start eines Abrufs reserviert (`try_pop`), die Zahl der gestarteten
//!   Abrufe überschreitet das Limit nie. Abgerufene robots.txt-Dateien zählen nicht (sie reservieren nichts).

use std::collections::HashMap;
use std::hash::Hasher;
use std::sync::Arc;

use os_fetch::{CookieJar, FetchPurpose};
use os_model::{
    DiscoveryKind, NewUrl, NotCrawledReason, QueueOp, RedirectType, ResourceKind, TrapRejection,
    TrapSignal, UrlId, UrlState, UrlUpdate, WriteBatch,
};
use os_url::{NormUrl, RuleDecision, RuleSet, Scope, ScopeClass};

pub use crate::queue::{Frontier, ImproveHint, Popped};
use crate::redirect::RedirectGraph;
pub use crate::seen::url_key;
use crate::seen::SeenSet;

/// Tiefe „unbekannt“ im Seen-Set und im Schlüssel (sortiert hinter jeder echten Tiefe).
pub const NO_DEPTH: u32 = u32::MAX;

/// Ordnet URLs dem Crawl-Bereich zu (intern/extern). `Scope` und [`CrawlScope`] implementieren es.
pub trait Classify {
    /// Intern oder extern?
    fn classify(&self, url: &NormUrl) -> ScopeClass;
}

impl Classify for Scope {
    fn classify(&self, url: &NormUrl) -> ScopeClass {
        Scope::classify(self, url)
    }
}

/// Crawl-Bereich der Engine: der `Scope` aus Start-URL und Konfiguration, im Listenmodus zusätzlich alle
/// Hosts der Liste (CRAWL-028: jeder Host der Liste ist im Bereich).
#[derive(Debug, Clone)]
pub struct CrawlScope {
    base: Scope,
    extra_hosts: std::collections::HashSet<String>,
}

impl CrawlScope {
    /// Bereich ohne weitere Hosts (Spider-Modus).
    pub fn new(base: Scope) -> Self {
        CrawlScope {
            base,
            extra_hosts: std::collections::HashSet::new(),
        }
    }

    /// Bereich mit zusätzlichen internen Hosts (Kleinbuchstaben, ohne Port).
    pub fn with_hosts(base: Scope, hosts: impl IntoIterator<Item = String>) -> Self {
        CrawlScope {
            base,
            extra_hosts: hosts.into_iter().map(|h| h.to_ascii_lowercase()).collect(),
        }
    }

    /// Fügt einen internen Host hinzu.
    pub fn add_host(&mut self, host: &str) {
        self.extra_hosts.insert(host.to_ascii_lowercase());
    }

    /// Ordnet eine URL ein.
    pub fn classify(&self, url: &NormUrl) -> ScopeClass {
        if let Some(host) = url.url.host_str() {
            if !self.extra_hosts.is_empty()
                && self
                    .extra_hosts
                    .contains(host.trim_end_matches('.').to_ascii_lowercase().as_str())
            {
                return ScopeClass::Internal;
            }
        }
        if let Some(folder) = self.base.start_folder() {
            let mut host_probe = url.clone();
            host_probe.url.set_path(folder);
            self.base.classify(&host_probe)
        } else {
            self.base.classify(url)
        }
    }
}

impl Classify for CrawlScope {
    fn classify(&self, url: &NormUrl) -> ScopeClass {
        CrawlScope::classify(self, url)
    }
}

/// Wofür eine URL abgerufen wird.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Purpose {
    /// Seite oder Datei im Bereich.
    Page,
    /// Ressource einer Seite.
    Resource,
    /// Externe URL (nur Status, nie geparst).
    External,
}

impl Purpose {
    /// Zweck für den Abruf.
    pub fn fetch_purpose(self) -> FetchPurpose {
        match self {
            Purpose::Page => FetchPurpose::Page,
            Purpose::Resource => FetchPurpose::Resource,
            Purpose::External => FetchPurpose::External,
        }
    }
}

/// Eine wartende URL.
#[derive(Debug, Clone)]
pub struct QueueItem {
    pub attempt: u32,
    /// Kennung.
    pub id: UrlId,
    /// URL Encoded Address.
    pub url: Box<str>,
    /// Crawl-Tiefe (`None` = nur über Sitemap erreicht).
    pub depth: Option<u32>,
    /// 0 = Link, 1 = nur Sitemap.
    pub priority: u8,
    /// Reihenfolge innerhalb der Tiefe.
    pub seq: u64,
    /// Zweck.
    pub purpose: Purpose,
    /// Zahl der Weiterleitungen, die bis hierher gefolgt wurden (CRAWL-072).
    pub hops: u32,
    /// Cookie-Sitzung (Index in `Core::sessions`).
    pub session: u32,
    /// Die Daten der URL ersetzen (`PageWrite.replace`): „Neu crawlen“ (CRAWL-131).
    pub replace: bool,
}

impl QueueItem {
    /// Eintrag einer schon beantworteten URL für einen Prüfabruf (CRAWL-149); er steht nie in der Warteschlange.
    pub(crate) fn probe(id: UrlId, url: Box<str>, purpose: Purpose) -> Self {
        QueueItem {
            attempt: 0,
            id,
            url,
            depth: None,
            priority: 0,
            seq: 0,
            purpose,
            hops: 0,
            session: 0,
            replace: false,
        }
    }
}

/// Hasher für Schlüssel, die schon Hashwerte sind.
#[derive(Default)]
pub struct IdentityHasher(u64);

impl Hasher for IdentityHasher {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        for b in bytes {
            self.0 = (self.0 << 8) | u64::from(*b);
        }
    }

    fn write_u64(&mut self, n: u64) {
        self.0 = n;
    }
}

/// Die URL steht in der Warteschlange oder ist abgerufen.
pub const F_QUEUED: u8 = 1;
/// Die URL erscheint in den Tabellen.
pub const F_IN_TABLES: u8 = 2;
/// Include/Exclude haben die URL ausgeschlossen.
pub const F_RULE_BLOCKED: u8 = 4;
/// Include/Exclude lassen die URL zu (bereits geprüft).
pub const F_RULE_OK: u8 = 8;

/// Eintrag im Seen-Set.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Seen {
    /// Kennung.
    pub id: UrlId,
    /// Kleinste bekannte Tiefe.
    pub depth: u32,
    /// Bitmaske `F_*`.
    pub flags: u8,
}

/// Fundweg eines Kandidaten, feiner als [`DiscoveryKind`] (gespeichert wird weiterhin nur dieser). Die Grenzen aus
/// CRAWL-152/153 (Ausnahmen für Start-, Listen- und hinzugefügte URLs, HTTP-Weiterleitungen, Sitemap-Einträge) und
/// CRAWL-156/157 (Weiterleitungsziele) hängen daran. Der Linktyp eines Links steht in [`Cand::source`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FoundVia {
    /// Start-URL.
    Start,
    /// URL einer Liste (Listenmodus), auch als Eintrag einer Sitemap in der Liste.
    List,
    /// Von Hand hinzugefügt (CRAWL-131).
    Added,
    /// Verweis einer Seite: Links, Ressourcen, eingebettete Rahmen, Canonicals, hreflang, Paginierung.
    Link,
    /// Ziel einer Weiterleitung.
    Redirect {
        /// Art der Weiterleitung.
        kind: RedirectType,
        /// Die weiterleitende URL wurde als Ressource abgerufen.
        from_resource: bool,
    },
    /// Eintrag `<loc>` einer XML-Sitemap.
    SitemapEntry,
    /// hreflang-Alternative eines Sitemap-Eintrags.
    SitemapHreflang,
    /// URL einer API-Quelle.
    Api,
}

/// Was die Entdeckung einer URL wissen muss (vom Aufrufer ohne Sperre vorbereitet).
#[derive(Clone)]
pub struct Cand<'a> {
    pub source: Option<(UrlId, os_model::LinkType, Option<String>)>,
    /// Normalisierte Ziel-URL.
    pub norm: &'a NormUrl,
    /// Im Crawl-Bereich.
    pub internal: bool,
    /// Wie entdeckt.
    pub kind: DiscoveryKind,
    /// Fundweg für die Einhängestelle ([`Core::intake`]).
    pub via: FoundVia,
    /// Ressourcentyp (CRAWL-157) laut Linktyp, bei Zielen von HTTP-Weiterleitungen der Typ der Quelle; `None` für Seiten und
    /// Rahmen.
    pub resource: Option<ResourceKind>,
    /// Ziel speichern (erscheint in den Tabellen).
    pub store: bool,
    /// Ziel abrufen.
    pub crawl: bool,
    /// Grund, falls nicht abgerufen.
    pub reason: Option<NotCrawledReason>,
    /// Ressource (darf die Tiefengrenze um eins überschreiten).
    pub resource_like: bool,
    /// Include/Exclude anwenden (nicht für die Start-URL).
    pub apply_rules: bool,
    /// Zweck des Abrufs.
    pub purpose: Purpose,
}

impl Cand<'_> {
    /// Relations remain stored, but an unfollowed internal navigation/alternate edge does
    /// not discover a table row or a shorter crawl path (CRAWL-038/047/056). A link that a position rule does not
    /// follow (INTEG-085) behaves the same for internal and external targets.
    fn hidden_edge(&self) -> bool {
        if !self.crawl && self.reason == Some(NotCrawledReason::PositionRule) {
            return true;
        }
        self.internal
            && !self.crawl
            && (self.reason == Some(NotCrawledReason::Nofollow)
                || self.source.as_ref().is_some_and(|(_, kind, _)| {
                    matches!(
                        kind,
                        os_model::LinkType::RelNext
                            | os_model::LinkType::RelPrev
                            | os_model::LinkType::Hreflang
                            | os_model::LinkType::HttpHreflang
                    )
                }))
    }
}

/// Ergebnis der Zulassung einer URL.
struct Admission {
    enqueue: bool,
    in_tables: bool,
    reason: Option<NotCrawledReason>,
    rule_flag: u8,
}

/// Abweisung eines Kandidaten durch die Einhängestelle ([`Core::intake`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IntakeReject {
    /// Grund: `pattern_cap`, `trap_guard`, `external_budget` oder `resource_limit`.
    pub reason: NotCrawledReason,
    /// Die URL erscheint als nicht gecrawlte Zeile in den Tabellen (Budget und Ressourcengrenze ja, Musterdeckel und
    /// Fallenwächter nein; Klärung 13 zu S4/S5).
    pub in_tables: bool,
    /// Beleg (Signal, Muster), unter dem die URL abgewiesen wird. Er steht im selben oder in einem früheren Batch. Bei
    /// `pattern_cap` und `trap_guard` heißt `None`: Die URL steht schon als abgewiesen in der Datei.
    pub evidence: Option<(TrapSignal, String)>,
}

impl IntakeReject {
    /// Erneuter Fund einer URL, die Musterdeckel oder Fallenwächter schon abgewiesen haben: nichts zu schreiben.
    fn is_repeat(&self) -> bool {
        matches!(
            self.reason,
            NotCrawledReason::PatternCap | NotCrawledReason::TrapGuard
        ) && self.evidence.is_none()
    }
}

/// Zähler, die der Aufrufer in `WriteBatch.counters` übernimmt.
pub const COUNTER_EXCLUDED: &str = "excluded_skipped";
/// Zähler der durch Include nicht erfassten URLs.
pub const COUNTER_NOT_INCLUDED: &str = "not_included_skipped";
/// Zähler der durch das Tiefenlimit übersprungenen URLs.
pub const COUNTER_DEPTH_LIMIT: &str = "skipped_depth_limit";
/// Zähler der durch das Weiterleitungslimit nicht verfolgten Ziele.
pub const COUNTER_REDIRECT_LIMIT: &str = "skipped_redirect_limit";

/// Ergebnis von `try_pop`.
pub enum Pop {
    /// Nächste URL; Abruf reserviert, `active` erhöht.
    Item(QueueItem),
    /// Nichts wartet.
    Empty,
    /// Es wartet etwas, aber das URL-Limit ist erreicht.
    LimitBlocked,
    /// Der nächste Eintrag steht nur in der Crawl-Datei: Die Steuerschleife wartet auf das Nachladen (K-78 b).
    NeedRefill,
}

/// Gemeinsamer Zustand aller Worker (hinter einer Sperre).
pub struct Core {
    /// Active form login, absent for all other crawls (CRAWL-120).
    pub session_guard: Option<Arc<crate::session_guard::SessionGuard>>,
    /// JS hash routes require independent browser passes (CRAWL-004).
    pub render_fragments: bool,
    pub respect_hidden: std::collections::HashSet<UrlId>,
    pub folder_policy: Option<(String, bool)>,
    pub limits: os_model::LimitsConfig,
    pub deferred: Vec<(std::time::Duration, QueueItem)>,
    /// Seen-Set.
    pub seen: SeenSet,
    /// Warteschlange.
    pub frontier: Frontier,
    /// Nächste freie URL-Kennung.
    pub next_url_id: i64,
    /// Nächste freie Reihenfolgenummer.
    pub next_seq: u64,
    /// Nächste freie Sitemap-Kennung.
    pub next_sitemap_id: i64,
    /// Gestartete (reservierte) Abrufe.
    pub started: u64,
    /// Limit (`u64::MAX` = unbegrenzt).
    pub max_urls: u64,
    /// Laufende Worker.
    pub active: usize,
    /// Laufende Klasse-0-Worker, die vor Sitemap-URLs Vorrang haben (CRAWL-059).
    pub active_pages: usize,
    /// Der zuletzt fertige Worker endete ohne Pause- oder Stoppwunsch (CRAWL-130): Ein Wunsch danach kommt, wenn sonst nichts
    /// mehr wartet, nach dem letzten Abruf.
    pub(crate) finished_undisturbed: bool,
    /// Cookie-Sitzungen (Index 0 = Sitzung des Spiders).
    pub sessions: Vec<Option<Arc<CookieJar>>>,
    /// Weiterleitungsgraph und Flags.
    pub redirects: RedirectGraph,
    /// Tiefengrenze (`None` = unbegrenzt).
    pub max_depth: Option<u32>,
    pub always_follow_redirects: bool,
    pub always_follow_canonicals: bool,
    /// Schlüssel (URL Encoded Address) der Sitemap-Dateien, die in diesem Crawl schon abgerufen werden oder
    /// wurden – angefragte und End-URL (K-41a: genau ein Abruf je Sitemap-Datei, nur über `sitemaps::ingest`).
    pub sitemap_keys: std::collections::HashSet<String>,
    /// Nächste Reihenfolgenummer je URL für hreflang-Angaben aus Sitemaps (fortlaufend über alle Sitemaps).
    pub sitemap_hreflang_next: HashMap<UrlId, u32>,
    /// Listenmodus (CRAWL-028): Das Tiefenlimit gilt streng, auch für Ressourcen und externe Prüfungen der
    /// letzten Ebene, und die Einträge einer Sitemap sind Listen-URLs der Tiefe 0.
    pub list_mode: bool,
    /// Hilfsabrufe ohne Tabellen-Sichtbarkeit im Seen-Set (robots.txt-Zeilen, K-54; Sitemap-Dateien, K-40). Sie
    /// zählen nicht als gefundene URLs (UI-061, CRAWL-130; gleiche Definition wie
    /// `os_store::counters::encountered`). Eine Kennung je Host bzw. Sitemap-Datei.
    pub auxiliary: std::collections::HashSet<UrlId>,
    /// Budget der externen Prüfungen (CRAWL-156).
    pub(crate) external_budget: crate::budget::ExternalBudget,
    /// Beim Fortsetzen gespeicherte robots.txt-Dateien (Origin, Inhalt), bis das robots-Gate des Laufs sie übernimmt.
    pub(crate) known_robots: Vec<(String, String)>,
    /// Klassen und Grenzen der Ressourcen (CRAWL-157).
    pub(crate) resource_limits: crate::resource_limits::ResourceLimits,
    /// Musterdeckel und Fallenwächter (CRAWL-152/153); `None`, wenn beide aus sind und nie etwas abgewiesen haben.
    pub(crate) pattern_guard: Option<Box<crate::pattern_guard::PatternGuard>>,
    /// Nicht antwortende Hosts (CRAWL-149); `None`, wenn die Host-Pause aus ist.
    pub(crate) host_pauses: Option<Box<crate::host_pause::HostPauses>>,
    /// Ersatz für die Einhängestelle in Unit-Tests: Sie nimmt sonst immer an.
    #[cfg(test)]
    pub(crate) intake_stub: Option<fn(&Cand<'_>) -> Option<IntakeReject>>,
}

impl Core {
    /// Rückstellung bis zu einem absoluten monotonen Zeitpunkt; keine neue URL.
    pub fn defer(&mut self, item: QueueItem, due: std::time::Duration) {
        self.refund();
        self.deferred.push((due, item));
    }
    pub fn requeue(&mut self, item: QueueItem) {
        self.refund();
        self.frontier.push(item);
    }
    pub fn wake_deferred(&mut self, now: std::time::Duration) {
        let waiting = std::mem::take(&mut self.deferred);
        for (due, item) in waiting {
            if due <= now {
                self.frontier.push(item);
            } else {
                self.deferred.push((due, item));
            }
        }
    }
    pub fn next_due(&self) -> Option<std::time::Duration> {
        self.deferred.iter().map(|(due, _)| *due).min()
    }
    pub fn restore_deferred(&mut self) {
        self.restore_held();
        for (_, mut item) in self.deferred.drain(..) {
            item.attempt = 0;
            self.frontier.push(item);
        }
    }
    fn record_discovery(
        &mut self,
        c: &Cand<'_>,
        target: UrlId,
        depth: Option<u32>,
        batch: &mut WriteBatch,
    ) {
        batch.discoveries.push(os_model::DiscoveryWrite {
            seq: self.alloc_seq(),
            target,
            source: c.source.as_ref().map(|s| s.0),
            kind: c.kind,
            link_type: c.source.as_ref().map(|s| s.1),
            anchor: c.source.as_ref().and_then(|s| s.2.clone()),
            depth,
        });
    }

    /// Leerer Zustand.
    pub fn new(max_urls: u64, max_depth: Option<u32>) -> Self {
        Core {
            session_guard: None,
            render_fragments: false,
            respect_hidden: std::collections::HashSet::new(),
            folder_policy: None,
            limits: os_model::LimitsConfig::default(),
            deferred: Vec::new(),
            seen: SeenSet::default(),
            frontier: Frontier::default(),
            next_url_id: 1,
            next_seq: 1,
            next_sitemap_id: 1,
            started: 0,
            max_urls: if max_urls == 0 { u64::MAX } else { max_urls },
            active: 0,
            active_pages: 0,
            finished_undisturbed: false,
            sessions: vec![None],
            redirects: RedirectGraph::default(),
            max_depth,
            always_follow_redirects: false,
            always_follow_canonicals: false,
            sitemap_keys: std::collections::HashSet::new(),
            sitemap_hreflang_next: HashMap::new(),
            list_mode: false,
            auxiliary: std::collections::HashSet::new(),
            external_budget: Default::default(),
            known_robots: Vec::new(),
            resource_limits: Default::default(),
            pattern_guard: None,
            host_pauses: None,
            #[cfg(test)]
            intake_stub: None,
        }
    }

    /// Vergibt eine Kennung.
    pub fn alloc_id(&mut self) -> UrlId {
        let id = UrlId(self.next_url_id);
        self.next_url_id += 1;
        id
    }

    /// Vergibt eine Reihenfolgenummer.
    pub fn alloc_seq(&mut self) -> u64 {
        let seq = self.next_seq;
        self.next_seq += 1;
        seq
    }

    /// Schlägt eine URL nach.
    pub fn lookup(&self, encoded: &str) -> Option<Seen> {
        self.seen.get(encoded)
    }

    /// Weist schon Include/Exclude, der Sitzungsschutz oder eine URL-Grenze das Ziel ab? Dann nennt ein Link dorthin keine
    /// Positionsregel (INTEG-085). Nach [`discover`](Self::discover) fragen: Das Ergebnis der Include-/Exclude-Regeln steht
    /// dann am Ziel und wird nicht noch einmal berechnet.
    pub(crate) fn rejects_target(&self, norm: &NormUrl) -> bool {
        self.lookup(&norm.encoded)
            .is_some_and(|known| known.flags & F_RULE_BLOCKED != 0)
            || self
                .session_guard
                .as_ref()
                .is_some_and(|g| g.blocks(&norm.encoded))
            || url_limit_counter(&self.limits, norm).is_some()
    }

    /// Nimmt die nächste URL und reserviert den Abruf.
    pub fn try_pop(&mut self) -> Pop {
        if self.frontier.is_empty() {
            return Pop::Empty;
        }
        if self.started >= self.max_urls {
            return Pop::LimitBlocked;
        }
        loop {
            match self.frontier.pop_checked_while(self.active_pages != 0) {
                Popped::Item(item) => {
                    if let Some(host) = self.paused_host_of(&item).map(str::to_string) {
                        self.frontier.park(&host, item);
                        continue;
                    }
                    self.started += 1;
                    self.start_worker(item.priority == 0);
                    return Pop::Item(item);
                }
                Popped::Empty => return Pop::Empty,
                Popped::NeedRefill => return Pop::NeedRefill,
            }
        }
    }

    /// Gibt eine Reservierung zurück (der Abruf fand nicht statt, z. B. durch robots.txt gesperrt).
    pub fn refund(&mut self) {
        self.started = self.started.saturating_sub(1);
    }

    /// Reserviert einen Worker und zählt aktive Seiten für die Prioritätssteuerung.
    pub fn start_worker(&mut self, page: bool) {
        self.active += 1;
        self.active_pages += usize::from(page);
    }

    /// Ein Worker ist fertig.
    pub fn finish_worker(&mut self, page: bool) {
        self.active = self.active.saturating_sub(1);
        self.active_pages = self.active_pages.saturating_sub(usize::from(page));
    }

    /// Legt eine neue Cookie-Sitzung an.
    pub fn new_session(&mut self, jar: Option<Arc<CookieJar>>) -> u32 {
        self.sessions.push(jar);
        (self.sessions.len() - 1) as u32
    }

    /// Cookie-Speicher einer Sitzung.
    pub fn session_jar(&self, session: u32) -> Option<Arc<CookieJar>> {
        self.sessions.get(session as usize).cloned().flatten()
    }

    /// Nächster fälliger Hintergrundauftrag für das RAM-Fenster der Warteschlange (K-78 b).
    pub(crate) fn next_queue_job(&mut self) -> Option<crate::queue::JobPlan> {
        self.frontier
            .begin_job(self.next_seq, std::time::Instant::now())
    }

    /// Anzahl gefundener URLs (`Total URLs Encountered`, UI-061): bekannte URLs ohne verborgene Hilfsabrufe.
    pub fn discovered(&self) -> u64 {
        (self.seen.len() as u64).saturating_sub(self.auxiliary.len() as u64)
    }

    /// Geschätzte Größe der Kernstrukturen für die Speicherzähler (`diag`, M1-P33).
    pub fn memory(&self) -> crate::diag::CoreMemory {
        let (queue_items, queue_bytes, heap_entries, heap_bytes, queue_disk, queue_pinned) =
            self.frontier.memory();
        let (redirect_entries, redirect_bytes) = self.redirects.memory();
        let (seen_entries, seen_bytes, seen_overflow) = self.seen.memory();
        let sitemap_key_bytes: usize = self
            .sitemap_keys
            .iter()
            .map(|k| k.len().div_ceil(16) * 16 + 24)
            .sum();
        let sitemap_bytes = sitemap_key_bytes
            + self.sitemap_keys.capacity() * 8
            + self.sitemap_hreflang_next.capacity() * (std::mem::size_of::<(UrlId, u32)>() + 1);
        let (pattern_entries, pattern_bytes) =
            self.pattern_guard.as_ref().map_or((0, 0), |g| g.memory());
        crate::diag::CoreMemory {
            seen_entries,
            seen_bytes,
            seen_overflow,
            queue_items,
            queue_bytes,
            queue_disk,
            queue_pinned,
            heap_entries,
            heap_bytes,
            redirect_entries,
            redirect_bytes,
            sitemap_entries: (self.sitemap_keys.len() + self.sitemap_hreflang_next.len()) as u64,
            sitemap_bytes: sitemap_bytes as u64,
            pattern_entries,
            pattern_bytes,
        }
    }

    fn admit(
        &mut self,
        c: &Cand<'_>,
        depth: Option<u32>,
        known_flags: u8,
        rules: &RuleSet,
    ) -> Admission {
        // 1. Include/Exclude (nur einmal je URL ausgewertet)
        let rule_flag;
        let mut blocked: Option<NotCrawledReason> = None;
        if !c.apply_rules || known_flags & F_RULE_OK != 0 {
            rule_flag = F_RULE_OK;
        } else {
            match rules.decide(&c.norm.encoded) {
                RuleDecision::Allowed => rule_flag = F_RULE_OK,
                RuleDecision::Excluded(_) => {
                    rule_flag = F_RULE_BLOCKED;
                    blocked = Some(NotCrawledReason::Excluded);
                }
                RuleDecision::NotIncluded => {
                    rule_flag = F_RULE_BLOCKED;
                    blocked = Some(NotCrawledReason::NotIncluded);
                }
            }
        }
        if let Some(reason) = blocked {
            return Admission {
                enqueue: false,
                in_tables: false,
                reason: Some(reason),
                rule_flag,
            };
        }
        if self
            .session_guard
            .as_ref()
            .is_some_and(|g| g.blocks(&c.norm.encoded))
        {
            return Admission {
                enqueue: false,
                in_tables: false,
                reason: Some(NotCrawledReason::SessionGuard),
                rule_flag,
            };
        }
        if url_limit_counter(&self.limits, c.norm).is_some() {
            return Admission {
                enqueue: false,
                in_tables: false,
                reason: Some(NotCrawledReason::UrlLimit),
                rule_flag,
            };
        }
        // 2. Entscheidung der Speichern/Crawlen-Matrix
        if !c.crawl {
            return Admission {
                enqueue: false,
                in_tables: c.store && !c.hidden_edge(),
                reason: c.reason.or(Some(NotCrawledReason::CrawlDisabled)),
                rule_flag,
            };
        }
        // 3. Tiefengrenze (Ressourcen und externe Prüfungen der letzten Ebene bleiben erlaubt)
        let follow_chain = (self.always_follow_redirects && c.kind == DiscoveryKind::Redirect)
            || (self.always_follow_canonicals
                && c.source.as_ref().is_some_and(|(_, kind, _)| {
                    matches!(
                        kind,
                        os_model::LinkType::Canonical | os_model::LinkType::HttpCanonical
                    )
                }));
        if let (Some(max), Some(d)) = (self.max_depth.filter(|_| !follow_chain), depth) {
            // Im Listenmodus gibt es keine Zugabe für die letzte Ebene (CRAWL-028: Ressourcen und externe
            // Ziele der Listenseiten werden bei Tiefe 0 nicht angefragt).
            let allowance =
                u32::from(!self.list_mode && (c.resource_like || c.purpose == Purpose::External));
            if d > max.saturating_add(allowance) {
                return Admission {
                    enqueue: false,
                    in_tables: false,
                    reason: Some(if self.list_mode {
                        NotCrawledReason::ListModeDepth
                    } else {
                        NotCrawledReason::DepthLimit
                    }),
                    rule_flag,
                };
            }
        }
        Admission {
            enqueue: true,
            in_tables: c.store,
            reason: None,
            rule_flag,
        }
    }

    /// Gemeinsame Einhängestelle für Musterdeckel, Fallenwächter und getrennte Grenzen (CRAWL-152, 153, 156, 157).
    ///
    /// [`discover_plain`](Self::discover_plain) ruft sie für jeden Kandidaten, der **alle** bestehenden Prüfungen bestanden
    /// hat und unmittelbar danach eingereiht würde: höchstens einmal je [`discover`](Self::discover), auch für eine
    /// Fragment-URL, und nie für eine URL, die schon wartet oder abgerufen ist. `None` nimmt an – der Aufrufer reiht dann
    /// sicher ein, ein Zähler darf also hier steigen. Neue Belege gehören in `batch` (dieselbe Transaktion wie die URL);
    /// die Verknüpfung der abgewiesenen URL mit ihrem Beleg schreibt der Aufrufer.
    ///
    /// `known` ist die Kennung einer URL, die schon in der Datei steht.
    ///
    /// Reihenfolge: zuerst die Grenzen ohne eigenen Zählerschritt prüfen (Budget der externen Prüfungen, Ressourcengrenze),
    /// zuletzt Fallenwächter und Musterdeckel, die mit der Annahme auch zählen. Danach erst vergeben Budget und
    /// Ressourcengrenze ihren Platz. So belegt keine URL einen Platz, die eine andere Grenze abweist.
    fn intake(
        &mut self,
        c: &Cand<'_>,
        known: Option<UrlId>,
        _depth: Option<u32>,
        batch: &mut WriteBatch,
    ) -> Option<IntakeReject> {
        debug_assert!(c.crawl, "die Einhängestelle sieht nur abrufbare Kandidaten");
        #[cfg(test)]
        if let Some(stub) = self.intake_stub {
            return stub(c);
        }
        if let Some(reject) = self.external_budget.check(c, known) {
            return Some(reject);
        }
        if let Some(reject) = self.resource_limits.check(c, known) {
            return Some(reject);
        }
        // Eine neue URL bekommt unmittelbar nach der Aufnahmeprüfung die nächste freie Kennung.
        let id = known.unwrap_or(UrlId(self.next_url_id));
        if let Some(guard) = &mut self.pattern_guard {
            if let Some(reject) = guard.check(c, id, known.is_some(), batch) {
                return Some(reject);
            }
        }
        self.external_budget.take(c, known);
        self.resource_limits.take(c, id, known.is_some(), batch);
        None
    }

    /// Merkt eine Abweisung an Budget oder Ressourcengrenze; `false`, wenn sie schon geschrieben ist.
    fn first_skip(&mut self, reason: NotCrawledReason, id: UrlId) -> bool {
        match reason {
            NotCrawledReason::ExternalBudget => self.external_budget.first_skip(id),
            NotCrawledReason::ResourceLimit => self.resource_limits.first_skip(id),
            _ => true,
        }
    }

    /// Bestehende Prüfungen ([`admit`](Self::admit)), danach die Einhängestelle.
    fn admit_and_intake(
        &mut self,
        c: &Cand<'_>,
        depth: Option<u32>,
        known: Option<Seen>,
        rules: &RuleSet,
        batch: &mut WriteBatch,
    ) -> (Admission, Option<IntakeReject>) {
        let mut adm = self.admit(c, depth, known.map_or(0, |k| k.flags), rules);
        if !adm.enqueue {
            return (adm, None);
        }
        let reject = self.intake(c, known.map(|k| k.id), depth, batch);
        if let Some(r) = &reject {
            adm.enqueue = false;
            adm.in_tables &= r.in_tables;
            adm.reason = Some(r.reason);
        }
        (adm, reject)
    }

    /// Entdeckt eine URL: vergibt eine Kennung und plant sie ein, oder aktualisiert eine bekannte URL
    /// (kleinere Tiefe, jetzt abrufbar, jetzt in den Tabellen). Schreibt alles in `batch`.
    ///
    /// `depth` ist die Tiefe, die die URL über diesen Weg hat; `hops` und `session` gelten für einen neuen
    /// Eintrag in der Warteschlange.
    #[allow(clippy::too_many_arguments)]
    pub fn discover(
        &mut self,
        c: &Cand<'_>,
        depth: Option<u32>,
        hops: u32,
        session: u32,
        rules: &RuleSet,
        batch: &mut WriteBatch,
    ) -> UrlId {
        let adjusted;
        let c = if let Some((folder, check)) = &self.folder_policy {
            let follow_canonical = self.always_follow_canonicals
                && c.source.as_ref().is_some_and(|(_, kind, _)| {
                    matches!(
                        kind,
                        os_model::LinkType::Canonical | os_model::LinkType::HttpCanonical
                    )
                });
            // Rahmen haben keinen Ressourcentyp und gelten hier als Seiten (CRAWL-156, Nachtrag Punkt 4).
            if c.internal
                && (!c.resource_like || c.resource.is_none())
                && !follow_canonical
                && !c.norm.url.path().starts_with(folder)
            {
                adjusted = Cand {
                    store: c.store && *check,
                    crawl: c.crawl && *check,
                    purpose: Purpose::External,
                    reason: if *check {
                        c.reason
                    } else {
                        Some(NotCrawledReason::OutsideScope)
                    },
                    ..c.clone()
                };
                &adjusted
            } else {
                c
            }
        } else {
            c
        };
        if c.norm.url.fragment().is_some() && !self.render_fragments {
            let base = os_url::normalize(&c.norm.url);
            let admitted = self.admit(c, depth, 0, rules);
            let base_cand = Cand {
                norm: &base,
                store: c.store && admitted.in_tables,
                crawl: c.crawl && admitted.enqueue,
                ..c.clone()
            };
            // Nur die Basis kommt an die Einhängestelle; weist diese sie ab, gilt das auch für die Zeile mit Fragment.
            let (_, rejected) = self.discover_plain(&base_cand, depth, hops, session, rules, batch);
            let fragment = Cand {
                store: admitted.in_tables && rejected.as_ref().is_none_or(|r| r.in_tables),
                crawl: false,
                reason: rejected
                    .map(|r| r.reason)
                    .or(admitted.reason)
                    .or(Some(NotCrawledReason::StoreOnly)),
                ..c.clone()
            };
            let (id, _) = self.discover_plain(&fragment, depth, hops, session, rules, batch);
            batch.ext.push(os_model::ExtWrite {
                url: id,
                key: os_model::ExtKey::from_static("crawl.fragment_base"),
                value: os_model::Value::Text(base.encoded),
            });
            return id;
        }
        self.discover_plain(c, depth, hops, session, rules, batch).0
    }

    /// Entdeckt genau die URL des Kandidaten; der zweite Wert ist eine Abweisung durch die Einhängestelle.
    #[allow(clippy::too_many_arguments)]
    fn discover_plain(
        &mut self,
        c: &Cand<'_>,
        depth: Option<u32>,
        hops: u32,
        session: u32,
        rules: &RuleSet,
        batch: &mut WriteBatch,
    ) -> (UrlId, Option<IntakeReject>) {
        let depth = depth.filter(|_| !c.hidden_edge());
        let kf = self.seen.key_fp(&c.norm.encoded);
        // Ohne Tiefe (nur über eine Sitemap erreichbar) gilt Priorität 1: hinter allen Link-URLs.
        let priority = u8::from(depth.is_none());
        if let Some(known) = self.seen.get_hashed(kf, &c.norm.encoded) {
            let mut e = known;
            let id = e.id;
            let mut rejected = None;
            // kürzerer Weg → Mindesttiefe
            if let Some(d) = depth {
                if d < e.depth {
                    self.record_discovery(c, id, Some(d), batch);
                    e.depth = d;
                    batch.url_updates.push(UrlUpdate::Depth { id, depth: d });
                }
            }
            if e.flags & F_QUEUED != 0 {
                // Priorität/Tiefe der wartenden URL verbessern (z. B. Sitemap-URL, jetzt auch verlinkt)
                if depth.is_some() {
                    let seq = self.next_seq;
                    let hint = ImproveHint {
                        old_depth: known.depth,
                        url: &c.norm.encoded,
                        internal: c.internal,
                    };
                    if let Some(item) = self.frontier.improve_with(id, 0, depth, seq, &hint) {
                        self.next_seq += 1;
                        batch.queue.push(QueueOp::Push {
                            id,
                            seq: item.seq,
                            depth: item.depth,
                            priority: item.priority,
                        });
                    }
                }
                if c.store
                    && !c.hidden_edge()
                    && e.flags & F_IN_TABLES == 0
                    && e.flags & F_RULE_BLOCKED == 0
                    && !self.respect_hidden.contains(&id)
                {
                    e.flags |= F_IN_TABLES;
                    // Eine verlinkte robots.txt/Sitemap-Datei wird angezeigt und zählt damit als gefunden.
                    self.auxiliary.remove(&id);
                    batch
                        .url_updates
                        .push(UrlUpdate::InTables { id, value: true });
                }
            } else if e.flags & F_RULE_BLOCKED == 0 {
                let (adm, reject) = self.admit_and_intake(
                    c,
                    depth.or(Some(e.depth).filter(|d| *d != NO_DEPTH)),
                    Some(e),
                    rules,
                    batch,
                );
                // Eine schon abgewiesene URL behält ihre Zeile, so oft sie auch gefunden wird.
                let written = reject
                    .as_ref()
                    .filter(|r| !r.is_repeat() && self.first_skip(r.reason, id));
                if let Some(r) = written {
                    // Der neue Grund ersetzt einen früheren (Klärung 7 zu S4/S5).
                    batch.url_updates.push(UrlUpdate::State {
                        id,
                        state: UrlState::Discovered,
                        reason: Some(r.reason),
                    });
                    push_reject(c, id, r, batch);
                }
                rejected = reject;
                e.flags |= adm.rule_flag;
                if adm.enqueue {
                    let seq = self.alloc_seq();
                    let known_depth = Some(e.depth).filter(|d| *d != NO_DEPTH);
                    let prio = u8::from(known_depth.is_none());
                    self.frontier.push(QueueItem {
                        id,
                        url: c.norm.encoded.clone().into_boxed_str(),
                        depth: known_depth,
                        priority: prio,
                        seq,
                        purpose: c.purpose,
                        hops,
                        session,
                        replace: false,
                        attempt: 0,
                    });
                    batch.url_updates.push(UrlUpdate::State {
                        id,
                        state: UrlState::Queued,
                        reason: None,
                    });
                    batch.queue.push(QueueOp::Push {
                        id,
                        seq,
                        depth: known_depth,
                        priority: prio,
                    });
                    mark_own_host_check(c, id, batch);
                    e.flags |= F_QUEUED;
                }
                if adm.in_tables && e.flags & F_IN_TABLES == 0 && !self.respect_hidden.contains(&id)
                {
                    e.flags |= F_IN_TABLES;
                    self.auxiliary.remove(&id);
                    batch
                        .url_updates
                        .push(UrlUpdate::InTables { id, value: true });
                }
            }
            if e != known {
                self.seen.insert_hashed(kf, &c.norm.encoded, e);
            }
            return (id, rejected);
        }

        // neue URL
        let (adm, rejected) = self.admit_and_intake(c, depth, None, rules, batch);
        let id = self.alloc_id();
        self.record_discovery(c, id, depth, batch);
        let mut flags = adm.rule_flag;
        if adm.in_tables {
            flags |= F_IN_TABLES;
        }
        match adm.reason {
            Some(NotCrawledReason::SessionGuard) => {
                batch.counters.push(("session_guard_skipped".into(), 1));
            }
            Some(NotCrawledReason::Excluded) => {
                batch.counters.push((COUNTER_EXCLUDED.to_string(), 1));
            }
            Some(NotCrawledReason::NotIncluded) => {
                batch.counters.push((COUNTER_NOT_INCLUDED.to_string(), 1));
            }
            Some(NotCrawledReason::DepthLimit | NotCrawledReason::ListModeDepth) => {
                batch.counters.push((COUNTER_DEPTH_LIMIT.to_string(), 1));
            }
            Some(NotCrawledReason::UrlLimit) => {
                if let Some(counter) = url_limit_counter(&self.limits, c.norm) {
                    batch.counters.push((counter.into(), 1));
                    // CRAWL-154: Der Grund `url_limit` fasst drei Grenzen zusammen; welche es war, hält das Flag fest
                    // (die Manifest-Zähler lesen es, ohne die Regeln erneut anzuwenden).
                    batch.url_flags.push((
                        id,
                        os_model::ext::FLAG_URL_LIMIT.to_string(),
                        Some(url_limit_kind(counter).to_string()),
                    ));
                }
            }
            _ => {}
        }
        batch.new_urls.push(NewUrl {
            id,
            url: c.norm.encoded.clone(),
            address: c.norm.display.clone(),
            origin: c.norm.origin.clone(),
            is_internal: c.internal,
            in_tables: adm.in_tables,
            discovered_via: c.kind,
            crawl_depth: depth,
            folder_depth: os_url::folder_depth(&c.norm.url),
            url_length: os_url::url_length(&c.norm.display),
            state: if adm.enqueue {
                UrlState::Queued
            } else {
                UrlState::Discovered
            },
            not_crawled_reason: adm.reason,
        });
        if let Some(r) = &rejected {
            self.first_skip(r.reason, id);
            push_reject(c, id, r, batch);
        }
        if adm.enqueue {
            flags |= F_QUEUED;
            let seq = self.alloc_seq();
            self.frontier.push(QueueItem {
                id,
                url: c.norm.encoded.clone().into_boxed_str(),
                depth,
                priority,
                seq,
                purpose: c.purpose,
                hops,
                session,
                replace: false,
                attempt: 0,
            });
            batch.queue.push(QueueOp::Push {
                id,
                seq,
                depth,
                priority,
            });
            mark_own_host_check(c, id, batch);
        }
        self.seen.insert_hashed(
            kf,
            &c.norm.encoded,
            Seen {
                id,
                depth: depth.unwrap_or(NO_DEPTH),
                flags,
            },
        );
        (id, rejected)
    }

    /// Trägt eine URL ohne Prüfung ein (robots.txt-Zeile, Start-URL beim Fortsetzen).
    pub fn register(&mut self, encoded: &str, id: UrlId, depth: Option<u32>, flags: u8) {
        self.seen.insert(
            encoded,
            Seen {
                id,
                depth: depth.unwrap_or(NO_DEPTH),
                flags,
            },
        );
    }
}

/// Eine eingereihte URL des eigenen Hosts, die nur geprüft wird (CRAWL-010): Der Zweck steht mit in der Datei.
fn mark_own_host_check(c: &Cand<'_>, id: UrlId, batch: &mut WriteBatch) {
    if c.internal && c.purpose == Purpose::External {
        crate::external_checks::mark(batch, id, c.resource.is_some());
    }
}

/// Was eine Abweisung der Einhängestelle neben dem Grund festhält: den Beleg bzw. den Ressourcentyp.
fn push_reject(c: &Cand<'_>, id: UrlId, r: &IntakeReject, batch: &mut WriteBatch) {
    if let Some((signal, pattern)) = &r.evidence {
        batch.trap_rejections.push(TrapRejection {
            url: id,
            signal: *signal,
            pattern: pattern.clone(),
        });
    }
    if r.reason == NotCrawledReason::ResourceLimit {
        if let Some(kind) = c.resource {
            batch.url_flags.push((
                id,
                os_model::ext::FLAG_RESOURCE_LIMIT.to_string(),
                Some(kind.as_str().to_string()),
            ));
        }
    }
}

/// Restore chain work after a limit/pause without downgrading external canonical pages
/// to status-only checks. Chain items are pinned in the RAM queue by their hop count.
pub(crate) fn restore_follow_chains(
    file: &os_store::CrawlFile,
    cfg: &os_model::CrawlConfig,
    core: &mut Core,
    own_checks: &crate::queue::IdSet,
) -> Result<(), crate::error::EngineError> {
    if !cfg.advanced.always_follow_canonicals && !cfg.advanced.always_follow_redirects {
        return Ok(());
    }
    let db = |e| crate::error::EngineError::Store(os_store::StoreError::from(e));
    let conn = file.conn();
    let mut parents = HashMap::new();
    let mut roots = std::collections::HashSet::new();
    let mut stmt = conn
        .prepare(
            "SELECT id,redirect_target_id,canonical_target_id,discovered_via FROM urls
         WHERE redirect_target_id IS NOT NULL OR canonical_target_id IS NOT NULL ORDER BY id",
        )
        .map_err(db)?;
    let rows = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, Option<i64>>(1)?,
                r.get::<_, Option<i64>>(2)?,
                r.get::<_, String>(3)?,
            ))
        })
        .map_err(db)?;
    for row in rows {
        let (source, redirect, canonical, via) = row.map_err(db)?;
        if matches!(via.as_str(), "start" | "list_input") {
            roots.insert(source);
        }
        for target in [
            redirect.filter(|_| cfg.advanced.always_follow_redirects),
            canonical.filter(|_| cfg.advanced.always_follow_canonicals),
        ]
        .into_iter()
        .flatten()
        {
            if source != target {
                parents.entry(target).or_insert(source);
            }
        }
    }
    let mut stmt = conn.prepare(
        "SELECT q.url_id,u.url,q.depth,q.priority,q.seq FROM queue q JOIN urls u ON u.id=q.url_id
         WHERE u.discovered_via NOT IN ('start','list_input')"
    ).map_err(db)?;
    let rows = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Option<u32>>(2)?,
                r.get::<_, u8>(3)?,
                r.get::<_, u64>(4)?,
            ))
        })
        .map_err(db)?;
    for row in rows {
        let (id, url, depth, priority, seq) = row.map_err(db)?;
        if !parents.contains_key(&id) {
            continue;
        }
        let mut current = id;
        let mut visited = std::collections::HashSet::new();
        while let Some(&source) = parents.get(&current) {
            if roots.contains(&current) {
                break;
            }
            if !visited.insert(current) {
                break;
            }
            current = source;
        }
        core.frontier.push(QueueItem {
            id: UrlId(id),
            url: url.into_boxed_str(),
            depth,
            priority,
            seq,
            // Auf dem eigenen Host außerhalb des Startordners bleibt auch ein Weiterleitungsziel eine Prüfung (CRAWL-010).
            purpose: if own_checks.get(id) {
                Purpose::External
            } else {
                Purpose::Page
            },
            hops: visited.len() as u32,
            session: 0,
            replace: false,
            attempt: 0,
        });
    }
    Ok(())
}

/// Ein eindeutiger Überspringzähler je URL; Länge wird nach Umschreibung/Normalisierung geprüft.
pub(crate) fn url_limit_counter(
    limits: &os_model::LimitsConfig,
    norm: &NormUrl,
) -> Option<&'static str> {
    let query_count = norm
        .url
        .query()
        .map_or(0, |q| q.split('&').filter(|p| !p.is_empty()).count());
    if limits
        .max_folder_depth
        .is_some_and(|max| max != 0 && os_url::folder_depth(&norm.url) > max)
    {
        Some("skipped_folder_depth")
    } else if limits
        .max_query_params
        .is_some_and(|max| query_count > max as usize)
    {
        Some("skipped_query_params")
    } else if limits.max_url_length != 0 && norm.encoded.len() > limits.max_url_length as usize {
        Some("skipped_url_length")
    } else {
        None
    }
}

/// Wert des Flags [`os_model::ext::FLAG_URL_LIMIT`] zum Zähler aus [`url_limit_counter`] (CRAWL-154).
fn url_limit_kind(counter: &str) -> &'static str {
    match counter {
        "skipped_folder_depth" => os_model::ext::URL_LIMIT_FOLDER_DEPTH,
        "skipped_query_params" => os_model::ext::URL_LIMIT_QUERY_PARAMS,
        _ => os_model::ext::URL_LIMIT_URL_LENGTH,
    }
}

/// Eine spätere Entdeckung darf beim Fortsetzen ausgeblendete Seiten nicht wieder einblenden.
pub(crate) fn restore_hidden(
    path: &std::path::Path,
    cfg: &os_model::CrawlConfig,
    core: &mut Core,
) -> Result<(), crate::EngineError> {
    if !(cfg.advanced.respect_noindex
        || cfg.advanced.respect_canonical
        || cfg.advanced.respect_self_ref_meta_refresh)
    {
        return Ok(());
    }
    let file = os_store::CrawlFile::open(path, os_store::OpenMode::ReadOnly)?;
    let mut stmt = file
        .conn()
        .prepare("SELECT url_id,value FROM url_flags WHERE flag = 'respect_hidden'")
        .map_err(os_store::StoreError::from)?;
    let rows = stmt
        .query_map([], |r| Ok((UrlId(r.get(0)?), r.get::<_, String>(1)?)))
        .map_err(os_store::StoreError::from)?;
    for row in rows {
        let (id, reason) = row.map_err(os_store::StoreError::from)?;
        if match reason.as_str() {
            "noindex" => cfg.advanced.respect_noindex,
            "canonical" => cfg.advanced.respect_canonical,
            "self_refresh" => cfg.advanced.respect_self_ref_meta_refresh,
            _ => false,
        } {
            core.respect_hidden.insert(id);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use os_url::parse_start_url;

    fn norm(s: &str) -> NormUrl {
        parse_start_url(s).unwrap()
    }

    fn cand<'a>(n: &'a NormUrl) -> Cand<'a> {
        Cand {
            norm: n,
            internal: true,
            kind: DiscoveryKind::Link,
            via: FoundVia::Link,
            resource: None,
            store: true,
            crawl: true,
            reason: None,
            resource_like: false,
            apply_rules: true,
            purpose: Purpose::Page,
            source: None,
        }
    }

    fn rules(include: &[&str], exclude: &[&str]) -> RuleSet {
        let to = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        RuleSet::compile(&to(include), &to(exclude), false).unwrap()
    }

    fn pop_ids(core: &mut Core) -> Vec<i64> {
        let mut out = Vec::new();
        while let Pop::Item(i) = core.try_pop() {
            out.push(i.id.0);
            core.finish_worker(i.priority == 0);
        }
        out
    }

    // spec: CRAWL-131, CRAWL-005
    #[test]
    fn manually_started_workers_track_pages_and_resources_until_finished() {
        let mut core = Core::new(0, None);
        // Fixture: zwei Recrawl-Seiten und eine Ressource sind gleichzeitig aktiv.
        for page in [true, false, true] {
            core.start_worker(page);
        }
        assert_eq!((core.active, core.active_pages), (3, 2));
        core.finish_worker(false);
        assert_eq!((core.active, core.active_pages), (2, 2));
        core.finish_worker(true);
        assert_eq!((core.active, core.active_pages), (1, 1));
        core.finish_worker(true);
        assert_eq!((core.active, core.active_pages), (0, 0));
        assert_eq!(
            core.started, 0,
            "Recrawl verbraucht kein Frontier-URL-Limit"
        );
    }

    // spec: CRAWL-005
    #[test]
    fn queue_is_ordered_by_priority_then_depth_then_discovery() {
        let mut core = Core::new(0, None);
        let r = rules(&[], &[]);
        let mut b = WriteBatch::default();
        let a = norm("https://site.test/a");
        let bb = norm("https://site.test/b");
        let c = norm("https://site.test/c");
        let d = norm("https://site.test/d");
        // Tiefe 2, Tiefe 1, Tiefe 1, nur Sitemap
        let id_a = core.discover(&cand(&a), Some(2), 0, 0, &r, &mut b);
        let id_b = core.discover(&cand(&bb), Some(1), 0, 0, &r, &mut b);
        let id_c = core.discover(&cand(&c), Some(1), 0, 0, &r, &mut b);
        let mut sm = cand(&d);
        sm.kind = DiscoveryKind::Sitemap;
        let id_d = core.discover(&sm, None, 0, 0, &r, &mut b);
        assert_eq!(
            pop_ids(&mut core),
            vec![id_b.0, id_c.0, id_a.0, id_d.0],
            "erst Tiefe 1 in Entdeckungsreihenfolge, dann Tiefe 2, zuletzt nur-Sitemap"
        );
    }

    // spec: CRAWL-005
    #[test]
    fn a_shorter_path_lowers_the_depth_and_reorders_the_queue() {
        let mut core = Core::new(0, None);
        let r = rules(&[], &[]);
        let mut b = WriteBatch::default();
        let x = norm("https://site.test/x");
        let y = norm("https://site.test/y");
        let id_x = core.discover(&cand(&x), Some(3), 0, 0, &r, &mut b);
        let id_y = core.discover(&cand(&y), Some(2), 0, 0, &r, &mut b);
        b.url_updates.clear();
        b.queue.clear();
        // x wird zusätzlich direkt von der Startseite verlinkt: Tiefe 1
        let again = core.discover(&cand(&x), Some(1), 0, 0, &r, &mut b);
        assert_eq!(again, id_x, "dieselbe Kennung");
        assert_eq!(b.url_updates, vec![UrlUpdate::Depth { id: id_x, depth: 1 }]);
        assert_eq!(b.queue.len(), 1, "neu einsortiert: {:?}", b.queue);
        assert_eq!(core.seen.len(), 2);
        assert_eq!(pop_ids(&mut core), vec![id_x.0, id_y.0], "x vor y");
        // ein längerer Weg ändert nichts
        let mut b2 = WriteBatch::default();
        core.discover(&cand(&x), Some(5), 0, 0, &r, &mut b2);
        assert!(b2.url_updates.is_empty() && b2.queue.is_empty());
    }

    // spec: CRAWL-005
    #[test]
    fn a_sitemap_only_url_found_by_link_gets_depth_and_priority_zero() {
        let mut core = Core::new(0, None);
        let r = rules(&[], &[]);
        let mut b = WriteBatch::default();
        let n = norm("https://site.test/nur-sitemap");
        let other = norm("https://site.test/link");
        let mut sm = cand(&n);
        sm.kind = DiscoveryKind::Sitemap;
        let id = core.discover(&sm, None, 0, 0, &r, &mut b);
        assert_eq!(b.new_urls[0].crawl_depth, None);
        core.discover(&cand(&other), Some(4), 0, 0, &r, &mut b);
        // jetzt verlinkt: Tiefe 5, Priorität 0 → vor anderen Sitemap-URLs, aber nach Tiefe-4-Links
        core.discover(&cand(&n), Some(5), 0, 0, &r, &mut b);
        let order = pop_ids(&mut core);
        assert_eq!(order.last(), Some(&id.0));
        assert!(b.url_updates.contains(&UrlUpdate::Depth { id, depth: 5 }));
    }

    // Messzähler (M1-P33), kein Spec-Tag: die Schätzung zählt Einträge der Seen-Menge und der Warteschlange.
    #[test]
    fn memory_estimate_counts_seen_and_queued_entries() {
        let mut core = Core::new(0, None);
        let r = rules(&[], &[]);
        let mut b = WriteBatch::default();
        for i in 0..10 {
            let n = norm(&format!("https://site.test/{i}"));
            core.discover(&cand(&n), Some(1), 0, 0, &r, &mut b);
        }
        let m = core.memory();
        assert_eq!(m.seen_entries, 10);
        assert_eq!(m.queue_items, 10);
        assert!(m.seen_bytes >= 10 * 24 && m.queue_bytes > m.queue_items * 48);
        assert_eq!(m.queue_disk, 0);
        assert!(matches!(core.try_pop(), Pop::Item(_)));
        assert_eq!(core.memory().queue_items, 9);
        assert_eq!(
            m.total_bytes(),
            m.seen_bytes + m.queue_bytes + m.heap_bytes + m.redirect_bytes + m.sitemap_bytes
        );
    }

    // spec: PERF-001
    #[test]
    fn urls_with_a_forced_hash_collision_are_both_discovered_and_fetched() {
        use crate::seen::{default_key_fp, KeyFp, SeenSet};
        // gleicher 64-Bit-Schlüssel für alle URLs unter /c/, die Fingerabdrücke bleiben verschieden
        fn colliding(encoded: &str) -> KeyFp {
            let (key, fp) = default_key_fp(encoded);
            if encoded.contains("/c/") {
                (7, fp)
            } else {
                (key, fp)
            }
        }
        let mut core = Core::new(0, None);
        core.seen = SeenSet::with_key_fn(colliding);
        let r = rules(&[], &[]);
        let mut b = WriteBatch::default();
        let a = norm("https://site.test/c/a");
        let bb = norm("https://site.test/c/b");
        let cc = norm("https://site.test/c/c");
        let id_a = core.discover(&cand(&a), Some(1), 0, 0, &r, &mut b);
        let id_b = core.discover(&cand(&bb), Some(1), 0, 0, &r, &mut b);
        let id_c = core.discover(&cand(&cc), Some(2), 0, 0, &r, &mut b);
        assert!(
            id_a != id_b && id_b != id_c && id_a != id_c,
            "drei Kennungen"
        );
        assert_eq!(b.new_urls.len(), 3, "alle drei URLs sind neu");
        assert_eq!(
            core.seen.overflow_len(),
            2,
            "zwei Adressen in der Überlaufmenge"
        );
        // erneut gefunden: dieselbe Kennung, keine zweite Einplanung
        let again_b = core.discover(&cand(&bb), Some(1), 0, 0, &r, &mut b);
        let again_c = core.discover(&cand(&cc), Some(2), 0, 0, &r, &mut b);
        assert_eq!((again_b, again_c), (id_b, id_c));
        assert_eq!(b.new_urls.len(), 3);
        assert_eq!(core.lookup(&bb.encoded).map(|s| s.id), Some(id_b));
        assert_eq!(pop_ids(&mut core), vec![id_a.0, id_b.0, id_c.0]);
    }

    // spec: CRAWL-003
    #[test]
    fn the_same_url_is_never_scheduled_twice() {
        let mut core = Core::new(0, None);
        let r = rules(&[], &[]);
        let mut b = WriteBatch::default();
        let a = norm("https://site.test/a");
        let ids: Vec<_> = (0..50)
            .map(|_| core.discover(&cand(&a), Some(1), 0, 0, &r, &mut b))
            .collect();
        assert!(ids.windows(2).all(|w| w[0] == w[1]));
        assert_eq!(b.new_urls.len(), 1);
        assert_eq!(
            b.queue
                .iter()
                .filter(|q| matches!(q, QueueOp::Push { .. }))
                .count(),
            1
        );
        assert_eq!(pop_ids(&mut core).len(), 1);
    }

    // spec: CRAWL-066
    #[test]
    fn reservation_never_exceeds_the_limit_and_refunds_are_reusable() {
        let mut core = Core::new(3, None);
        let r = rules(&[], &[]);
        let mut b = WriteBatch::default();
        for i in 0..10 {
            let n = norm(&format!("https://site.test/{i}"));
            core.discover(&cand(&n), Some(1), 0, 0, &r, &mut b);
        }
        let mut taken = 0;
        while let Pop::Item(_) = core.try_pop() {
            taken += 1;
        }
        assert_eq!(taken, 3);
        assert!(matches!(core.try_pop(), Pop::LimitBlocked));
        assert_eq!(core.frontier.len(), 7, "Rest bleibt in der Warteschlange");
        core.refund();
        assert!(matches!(core.try_pop(), Pop::Item(_)));
        assert!(matches!(core.try_pop(), Pop::LimitBlocked));
        // Limit 0 = unbegrenzt
        let mut core = Core::new(0, None);
        let mut b = WriteBatch::default();
        for i in 0..10 {
            let n = norm(&format!("https://site.test/{i}"));
            core.discover(&cand(&n), Some(1), 0, 0, &r, &mut b);
        }
        assert_eq!(pop_ids(&mut core).len(), 10);
    }

    // spec: CRAWL-067
    #[test]
    fn depth_limit_blocks_pages_but_not_resources_of_the_last_level() {
        let mut core = Core::new(0, Some(2));
        let r = rules(&[], &[]);
        let mut b = WriteBatch::default();
        let page = norm("https://site.test/p3");
        let img = norm("https://site.test/i3.png");
        let img_in_css = norm("https://site.test/deep.png");
        let ext = norm("https://other.test/");
        let id_page = core.discover(&cand(&page), Some(3), 0, 0, &r, &mut b);
        let mut ic = cand(&img);
        ic.resource_like = true;
        ic.purpose = Purpose::Resource;
        core.discover(&ic, Some(3), 0, 0, &r, &mut b);
        let mut dc = cand(&img_in_css);
        dc.resource_like = true;
        dc.purpose = Purpose::Resource;
        core.discover(&dc, Some(4), 0, 0, &r, &mut b);
        let mut ec = cand(&ext);
        ec.internal = false;
        ec.purpose = Purpose::External;
        core.discover(&ec, Some(3), 0, 0, &r, &mut b);

        let page_row = b.new_urls.iter().find(|u| u.id == id_page).unwrap();
        assert_eq!(page_row.state, UrlState::Discovered);
        assert_eq!(
            page_row.not_crawled_reason,
            Some(NotCrawledReason::DepthLimit)
        );
        assert!(
            !page_row.in_tables,
            "Limit-URLs stehen nicht in den Tabellen"
        );
        let by_url = |u: &str| b.new_urls.iter().find(|n| n.url == u).unwrap();
        assert_eq!(by_url("https://site.test/i3.png").state, UrlState::Queued);
        assert_eq!(
            by_url("https://site.test/deep.png").not_crawled_reason,
            Some(NotCrawledReason::DepthLimit)
        );
        assert_eq!(by_url("https://other.test/").state, UrlState::Queued);
        assert!(b.counters.contains(&(COUNTER_DEPTH_LIMIT.to_string(), 1)));
    }

    // spec: CRAWL-067
    #[test]
    fn depth_zero_admits_no_hyperlink_target() {
        let mut core = Core::new(0, Some(0));
        let r = rules(&[], &[]);
        let mut b = WriteBatch::default();
        let n = norm("https://site.test/1");
        core.discover(&cand(&n), Some(1), 0, 0, &r, &mut b);
        assert_eq!(pop_ids(&mut core).len(), 0);
        // sitemap-only (ohne Tiefe) unterliegt der Tiefengrenze nicht
        let s = norm("https://site.test/s");
        let mut sm = cand(&s);
        sm.kind = DiscoveryKind::Sitemap;
        core.discover(&sm, None, 0, 0, &r, &mut b);
        assert_eq!(pop_ids(&mut core).len(), 1);
    }

    // spec: CRAWL-109, CRAWL-110
    #[test]
    fn exclude_and_include_keep_a_row_outside_the_tables() {
        let mut core = Core::new(0, None);
        let r = rules(&[".*/blog/.*"], &[".*\\.pdf"]);
        let mut b = WriteBatch::default();
        let blog = norm("https://site.test/blog/a");
        let shop = norm("https://site.test/shop/x");
        let pdf = norm("https://site.test/blog/handbuch.pdf");
        core.discover(&cand(&blog), Some(1), 0, 0, &r, &mut b);
        core.discover(&cand(&shop), Some(1), 0, 0, &r, &mut b);
        core.discover(&cand(&pdf), Some(1), 0, 0, &r, &mut b);
        fn reason_of(b: &WriteBatch, u: &str) -> (UrlState, Option<NotCrawledReason>, bool) {
            b.new_urls
                .iter()
                .find(|n| n.url == u)
                .map(|n| (n.state, n.not_crawled_reason, n.in_tables))
                .unwrap()
        }
        assert_eq!(
            reason_of(&b, "https://site.test/blog/a"),
            (UrlState::Queued, None, true)
        );
        assert_eq!(
            reason_of(&b, "https://site.test/shop/x"),
            (
                UrlState::Discovered,
                Some(NotCrawledReason::NotIncluded),
                false
            )
        );
        assert_eq!(
            reason_of(&b, "https://site.test/blog/handbuch.pdf"),
            (
                UrlState::Discovered,
                Some(NotCrawledReason::Excluded),
                false
            )
        );
        assert!(b.counters.contains(&(COUNTER_EXCLUDED.to_string(), 1)));
        // Start-URL: Regeln gelten nicht
        let start = norm("https://site.test/");
        let mut sc = cand(&start);
        sc.apply_rules = false;
        core.discover(&sc, Some(0), 0, 0, &r, &mut b);
        assert_eq!(
            reason_of(&b, "https://site.test/"),
            (UrlState::Queued, None, true)
        );
        // ausgeschlossene URL ein zweites Mal gefunden: keine erneute Auswertung, kein neuer Zähler
        let before = b.counters.len();
        core.discover(&cand(&pdf), Some(1), 0, 0, &r, &mut b);
        assert_eq!(b.counters.len(), before);
    }

    // spec: CRAWL-038
    #[test]
    fn a_stored_only_url_is_queued_when_a_later_link_type_may_crawl_it() {
        let mut core = Core::new(0, None);
        let r = rules(&[], &[]);
        let mut b = WriteBatch::default();
        let n = norm("https://site.test/doc");
        let mut first = cand(&n);
        first.crawl = false;
        first.reason = Some(NotCrawledReason::StoreOnly);
        let id = core.discover(&first, Some(1), 0, 0, &r, &mut b);
        assert_eq!(
            b.new_urls[0].not_crawled_reason,
            Some(NotCrawledReason::StoreOnly)
        );
        assert!(core.frontier.is_empty());
        core.discover(&cand(&n), Some(2), 0, 0, &r, &mut b);
        assert!(core.frontier.contains(id));
        assert!(b.url_updates.contains(&UrlUpdate::State {
            id,
            state: UrlState::Queued,
            reason: None
        }));
    }

    // spec: CRAWL-038
    #[test]
    fn hidden_target_becomes_visible_when_a_stored_link_finds_it() {
        let mut core = Core::new(0, None);
        let r = rules(&[], &[]);
        let mut b = WriteBatch::default();
        let n = norm("https://site.test/hidden");
        let mut hidden = cand(&n);
        hidden.store = false;
        let id = core.discover(&hidden, Some(1), 0, 0, &r, &mut b);
        assert!(!b.new_urls[0].in_tables);
        assert_eq!(b.new_urls[0].state, UrlState::Queued);
        core.discover(&cand(&n), Some(1), 0, 0, &r, &mut b);
        assert!(b
            .url_updates
            .contains(&UrlUpdate::InTables { id, value: true }));
    }
    // spec: CRAWL-145
    // Infrastruktur (M2-F05a) für CRAWL-145; Fachprüfung M2-E03.
    #[test]
    fn deferred_attempt_refunds_slot_and_restores_on_pause_without_new_discovery() {
        let mut core = Core::new(1, None);
        let n = norm("https://site.test/retry");
        let mut batch = WriteBatch::default();
        core.discover(&cand(&n), Some(0), 0, 0, &rules(&[], &[]), &mut batch);
        let Pop::Item(mut item) = core.try_pop() else {
            panic!("item")
        };
        item.attempt = 1;
        core.defer(item, std::time::Duration::from_secs(2));
        core.finish_worker(true); // ActiveGuard releases the worker on return from run_item.
        assert_eq!(core.active, 0);
        assert_eq!(core.started, 0);
        assert_eq!(core.discovered(), 1);
        core.wake_deferred(std::time::Duration::from_secs(1));
        assert!(matches!(core.try_pop(), Pop::Empty));
        core.restore_deferred();
        let Pop::Item(item) = core.try_pop() else {
            panic!("restored")
        };
        assert_eq!(item.attempt, 0);
        assert_eq!(batch.discoveries.len(), 1);
    }

    // spec: CRAWL-059
    // Infrastruktur (M2-F05a) für CRAWL-059; Fachprüfung M2-E02.
    #[test]
    fn sitemap_waits_for_active_page_and_discovery_records_shorter_paths() {
        let mut core = Core::new(0, None);
        let first = norm("https://site.test/page");
        let sitemap = norm("https://site.test/sitemap-page");
        let rules = rules(&[], &[]);
        let mut batch = WriteBatch::default();
        let source = core.discover(&cand(&first), Some(0), 0, 0, &rules, &mut batch);
        let mut target = cand(&sitemap);
        target.source = Some((source, os_model::LinkType::Hyperlink, Some("anchor".into())));
        core.discover(&target, None, 0, 0, &rules, &mut batch);
        assert!(matches!(core.try_pop(), Pop::Item(_)));
        assert!(matches!(core.try_pop(), Pop::Empty));
        core.finish_worker(true);
        assert!(matches!(core.try_pop(), Pop::Item(_)));
        core.discover(&target, Some(2), 1, 0, &rules, &mut batch);
        assert_eq!(batch.discoveries.len(), 3);
        assert_eq!(batch.discoveries.last().unwrap().depth, Some(2));
        assert!(batch.discoveries.windows(2).all(|w| w[0].seq < w[1].seq));
    }
    // spec: CRAWL-059
    #[test]
    fn sitemap_workers_run_in_parallel_and_waiting_does_not_grow_the_heap() {
        let mut core = Core::new(0, None);
        let rules = rules(&[], &[]);
        let mut batch = WriteBatch::default();
        core.discover(
            &cand(&norm("https://site.test/page")),
            Some(0),
            0,
            0,
            &rules,
            &mut batch,
        );
        for n in 0..4 {
            core.discover(
                &cand(&norm(&format!("https://site.test/map-{n}"))),
                None,
                0,
                0,
                &rules,
                &mut batch,
            );
        }
        assert!(matches!(core.try_pop(), Pop::Item(_)));
        let before = core.memory().heap_entries;
        for _ in 0..100 {
            assert!(matches!(core.try_pop(), Pop::Empty));
        }
        assert_eq!(core.memory().heap_entries, before);
        core.finish_worker(true);
        for _ in 0..4 {
            assert!(matches!(core.try_pop(), Pop::Item(_)));
        }
        assert_eq!(core.active, 4);
        assert_eq!(core.active_pages, 0);
    }

    // --- Einhängestelle (S45-0) ---

    thread_local! {
        static INTAKE_CALLS: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    }

    fn intake_calls() -> u32 {
        INTAKE_CALLS.with(|c| c.replace(0))
    }

    /// Weist alles außer HTTP-Weiterleitungen am Musterdeckel ab.
    fn cap_stub(c: &Cand<'_>) -> Option<IntakeReject> {
        INTAKE_CALLS.with(|n| n.set(n.get() + 1));
        (!matches!(c.via, FoundVia::Redirect { .. })).then(|| IntakeReject {
            reason: NotCrawledReason::PatternCap,
            in_tables: false,
            evidence: Some((TrapSignal::Cap, "site.test/{n}".into())),
        })
    }

    /// Weist alles an einer Ressourcengrenze ab.
    fn resource_stub(_: &Cand<'_>) -> Option<IntakeReject> {
        Some(IntakeReject {
            reason: NotCrawledReason::ResourceLimit,
            in_tables: true,
            evidence: None,
        })
    }

    // spec: CRAWL-152, CRAWL-153, CRAWL-156, CRAWL-157
    #[test]
    fn the_intake_accepts_everything_even_with_all_limits_configured() {
        let fixture = include_str!("../../../tests/fixtures/config/s45-grenzen.osconfig");
        let cfg = os_model::CrawlConfig::from_toml_str(fixture).unwrap();
        assert_eq!(cfg.limits.max_urls_per_pattern, 50);
        let r = rules(&[], &[]);
        let run = |limits: os_model::LimitsConfig| {
            let mut core = Core::new(0, None);
            core.limits = limits;
            let mut b = WriteBatch::default();
            for i in 0..200 {
                let n = norm(&format!("https://site.test/filter/{i}?monat={i}"));
                core.discover(&cand(&n), Some(1), 0, 0, &r, &mut b);
            }
            (pop_ids(&mut core), b)
        };
        let (ids, batch) = run(cfg.limits);
        assert_eq!(ids.len(), 200);
        assert!(batch.trap_evidence.is_empty() && batch.trap_rejections.is_empty());
        assert_eq!((ids, batch), run(os_model::LimitsConfig::default()));
    }

    // spec: CRAWL-152
    #[test]
    fn the_intake_sees_only_urls_that_passed_every_other_check() {
        let mut core = Core::new(0, Some(2));
        core.limits.max_folder_depth = Some(3);
        core.intake_stub = Some(cap_stub);
        let r = rules(&[], &[".*/aus/.*"]);
        let mut b = WriteBatch::default();
        let excluded = norm("https://site.test/aus/1");
        let deep_folder = norm("https://site.test/a/b/c/d/1");
        let deep = norm("https://site.test/tief");
        let stored = norm("https://site.test/nur-speichern");
        core.discover(&cand(&excluded), Some(1), 0, 0, &r, &mut b);
        core.discover(&cand(&deep_folder), Some(1), 0, 0, &r, &mut b);
        core.discover(&cand(&deep), Some(3), 0, 0, &r, &mut b);
        let mut sc = cand(&stored);
        sc.crawl = false;
        core.discover(&sc, Some(1), 0, 0, &r, &mut b);
        assert_eq!(intake_calls(), 0);
        let reasons: Vec<_> = b.new_urls.iter().map(|u| u.not_crawled_reason).collect();
        assert_eq!(
            reasons,
            [
                Some(NotCrawledReason::Excluded),
                Some(NotCrawledReason::UrlLimit),
                Some(NotCrawledReason::DepthLimit),
                Some(NotCrawledReason::CrawlDisabled),
            ]
        );

        // Wer alles bestanden hat, kommt an die Einhängestelle und wird mit Grund und Beleg abgewiesen.
        let n = norm("https://site.test/17");
        let id = core.discover(&cand(&n), Some(1), 0, 0, &r, &mut b);
        assert_eq!(intake_calls(), 1);
        let row = b.new_urls.last().unwrap();
        assert_eq!(
            (row.state, row.not_crawled_reason, row.in_tables),
            (
                UrlState::Discovered,
                Some(NotCrawledReason::PatternCap),
                false
            )
        );
        let link = TrapRejection {
            url: id,
            signal: TrapSignal::Cap,
            pattern: "site.test/{n}".into(),
        };
        assert_eq!(b.trap_rejections, [link]);
        assert!(core.frontier.is_empty() && b.queue.is_empty());
    }

    /// Eine Fragment-URL, wie `fragments` sie mit „Fragmente crawlen“ bildet (die Normalisierung entfernt Fragmente sonst).
    fn with_fragment(url: &str, fragment: &str) -> NormUrl {
        let mut n = norm(url);
        n.url.set_fragment(Some(fragment));
        n.encoded = n.url.to_string();
        n.display = n.encoded.clone();
        n
    }

    // spec: CRAWL-152, CRAWL-004
    #[test]
    fn a_fragment_url_reaches_the_intake_once() {
        let mut core = Core::new(0, None);
        core.intake_stub = Some(cap_stub);
        let r = rules(&[], &[]);
        let mut b = WriteBatch::default();
        let n = with_fragment("https://site.test/17", "teil");
        core.discover(&cand(&n), Some(1), 0, 0, &r, &mut b);
        assert_eq!(intake_calls(), 1);
        let rows: Vec<_> = b
            .new_urls
            .iter()
            .map(|u| (u.url.as_str(), u.not_crawled_reason, u.in_tables))
            .collect();
        let reason = Some(NotCrawledReason::PatternCap);
        assert_eq!(
            rows,
            [
                ("https://site.test/17", reason, false),
                ("https://site.test/17#teil", reason, false),
            ]
        );
        // Nur die Basis hängt am Beleg; die Zeile mit Fragment ist dieselbe Adresse.
        assert_eq!(b.trap_rejections.len(), 1);
        assert_eq!(b.trap_rejections[0].url, b.new_urls[0].id);
        // Mit angenommener Basis bleibt alles wie ohne Einhängestelle.
        core.intake_stub = None;
        let mut b = WriteBatch::default();
        let n = with_fragment("https://site.test/18", "teil");
        core.discover(&cand(&n), Some(1), 0, 0, &r, &mut b);
        let rows: Vec<_> = b
            .new_urls
            .iter()
            .map(|u| (u.not_crawled_reason, u.in_tables))
            .collect();
        assert_eq!(
            rows,
            [(None, true), (Some(NotCrawledReason::StoreOnly), true)]
        );
    }

    // spec: CRAWL-152, CRAWL-153
    #[test]
    fn a_known_url_takes_the_new_reason_and_is_queued_over_an_exempt_way() {
        let mut core = Core::new(0, None);
        core.intake_stub = Some(cap_stub);
        let r = rules(&[], &[]);
        let mut b = WriteBatch::default();
        let n = norm("https://site.test/17");
        let mut stored = cand(&n);
        stored.crawl = false;
        stored.reason = Some(NotCrawledReason::StoreOnly);
        let id = core.discover(&stored, Some(1), 0, 0, &r, &mut b);
        core.discover(&cand(&n), Some(1), 0, 0, &r, &mut b);
        let state = |state, reason| UrlUpdate::State { id, state, reason };
        assert_eq!(
            b.url_updates,
            [state(
                UrlState::Discovered,
                Some(NotCrawledReason::PatternCap)
            )]
        );
        assert_eq!(b.trap_rejections.len(), 1);

        let mut redirect = cand(&n);
        redirect.kind = DiscoveryKind::Redirect;
        redirect.via = FoundVia::Redirect {
            kind: RedirectType::Http,
            from_resource: false,
        };
        core.discover(&redirect, Some(2), 1, 0, &r, &mut b);
        assert!(b.url_updates.contains(&state(UrlState::Queued, None)));
        assert!(core.frontier.contains(id));
        // Eine wartende URL kommt nicht noch einmal an die Einhängestelle.
        assert_eq!(intake_calls(), 2);
        core.discover(&cand(&n), Some(1), 0, 0, &r, &mut b);
        assert_eq!(intake_calls(), 0);
    }

    // spec: CRAWL-157
    #[test]
    fn a_skipped_resource_keeps_its_row_and_names_its_kind() {
        let mut core = Core::new(0, None);
        core.intake_stub = Some(resource_stub);
        let r = rules(&[], &[]);
        let mut b = WriteBatch::default();
        let n = norm("https://site.test/schrift.woff2");
        let mut c = cand(&n);
        c.resource_like = true;
        c.purpose = Purpose::Resource;
        c.resource = ResourceKind::of_link(os_model::LinkType::Other);
        let id = core.discover(&c, Some(1), 0, 0, &r, &mut b);
        assert!(b.new_urls[0].in_tables);
        assert_eq!(
            b.new_urls[0].not_crawled_reason,
            Some(NotCrawledReason::ResourceLimit)
        );
        assert_eq!(
            b.url_flags,
            [(id, "resource_limit".to_string(), Some("css".to_string()))]
        );
    }
}
