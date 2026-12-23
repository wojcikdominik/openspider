//! Musterdeckel (CRAWL-152): nimmt je Musterschlüssel höchstens `limits.max_urls_per_pattern` URLs auf. Vor ihm entscheidet
//! der Fallenwächter ([`crate::trap_guard`], CRAWL-153), der hier eingehängt ist.
//!
//! [`PatternGuard`] hängt an der Einhängestelle der Aufnahme ([`crate::frontier::Core`], `intake`), arbeitet also unter der
//! Sperre des Kernzustands und sieht nur URLs, die alle anderen Prüfungen bestanden haben.
//!
//! * **Zählerstände:** je verfolgtem Muster 16 Byte (96-Bit-Hash des Schlüssels, Zahl der aufgenommenen URLs); der Text des
//!   Schlüssels bleibt nicht im RAM. Nur gedeckelte Muster halten dazu bis zu fünf Beispieladressen.
//! * **Abgewiesene URLs:** eine Bitmenge über die Kennungen. Ein erneuter Fund schreibt nichts, und eine einmal abgewiesene
//!   URL wird auch nach einem höheren Deckel nur über einen ausgenommenen Fundweg nachgeholt.
//! * **Beleg `cap`:** entsteht mit der ersten Abweisung im selben Batch wie die URL; der Batch, der das Muster danach noch
//!   verändert (weitere Beispiele, ausgenommene Fundwege), schreibt ihn mit dem neuen Stand noch einmal.
//! * **Fortsetzen:** [`restore`] bildet alles aus der Crawl-Datei, auch nach einem Absturz. Ob eine aufgenommene URL einen Platz
//!   belegt, ergibt sich aus ihrem ersten Fundweg (`discovery_edges`); wo der nicht genügt, steht das URL-Flag
//!   [`FLAG_PATTERN_SLOT`].

use std::collections::{HashMap, HashSet};
use std::hash::{BuildHasherDefault, Hash, Hasher};
use std::sync::Arc;

use os_fetch::robots::RobotsGate;
use os_model::ext::{FLAG_CONTENT_HASH, FLAG_PATTERN_SLOT};
use os_model::{
    Clock, CrawlConfig, CrawlMode, LinkType, NotCrawledReason, RedirectType, RenderingMode,
    ResourceKind, TrapEvidenceWrite, TrapSignal, UrlId, WriteBatch,
};
use os_store::{CrawlFile, StoreError};
use os_url::{NormUrl, PatternKey, PatternKeyer, RuleWarning};

use crate::error::EngineError;
use crate::frontier::{Cand, Core, FoundVia, IdentityHasher, IntakeReject, Purpose};
use crate::queue::IdSet;
use crate::trap_guard::{PageHash, Tracked, TrapGuard};

/// Hash eines Musterschlüssels (Schlüssel und unabhängiger Fingerabdruck wie im Seen-Set, 96 Bit).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct PatternId([u32; 3]);

impl PatternId {
    pub(crate) fn of(text: &str) -> Self {
        let (key, fp) = crate::seen::default_key_fp(text);
        PatternId([(key >> 32) as u32, key as u32, fp])
    }
}

impl Hash for PatternId {
    fn hash<H: Hasher>(&self, state: &mut H) {
        state.write_u64((u64::from(self.0[0]) << 32) | u64::from(self.0[1]));
    }
}

pub(crate) type PatternMap<V> = HashMap<PatternId, V, BuildHasherDefault<IdentityHasher>>;

/// Belegte Bytes einer Hashtabelle samt Steuerbyte je Platz; `capacity` nennt nur 7/8 der Plätze.
pub(crate) fn table_bytes(capacity: usize, entry: usize) -> usize {
    capacity.div_ceil(7) * 8 * (entry + 1)
}

/// Wie der Deckel einen Kandidaten behandelt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Way {
    /// Belegt keinen Platz und wird nie abgewiesen.
    Ignored,
    /// Zählt mit, wird aber nie abgewiesen.
    Exempt,
    /// Zählt mit und wird am vollen Muster abgewiesen.
    Capped,
}

/// Was mit einer Adresse ohne ihr Fragment geschehen ist.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Address {
    /// Aufgenommen; sie belegt ihren Platz.
    Admitted,
    /// Am Deckel abgewiesen.
    Capped,
    /// Vom Fallenwächter abgewiesen.
    Trapped,
}

impl Address {
    /// Grund der Abweisung.
    fn rejected(self) -> Option<NotCrawledReason> {
        match self {
            Address::Admitted => None,
            Address::Capped => Some(NotCrawledReason::PatternCap),
            Address::Trapped => Some(NotCrawledReason::TrapGuard),
        }
    }
}

/// Kennung und Text der Adresse ohne Fragment.
fn without_fragment(encoded: &str) -> (PatternId, &str) {
    let base = encoded.split('#').next().unwrap_or_default();
    (PatternId::of(base), base)
}

/// Ein Beleg `cap`.
#[derive(Debug, Default)]
struct CapEvidence {
    /// Zählparameter der URL, mit der der Beleg entstand.
    counter_name: Option<String>,
    examples: Vec<String>,
}

/// Zustand des Musterdeckels samt Fallenwächter.
pub(crate) struct PatternGuard {
    /// Deckel; 0 = aus. Ist auch der Fallenwächter aus, bleiben nur früher abgewiesene URLs fern.
    cap: u64,
    /// Fallenwächter (CRAWL-153); `None` = aus.
    trap: Option<TrapGuard>,
    keyer: PatternKeyer,
    exempt_sitemap_urls: bool,
    counter_names: Vec<String>,
    /// robots.txt des Laufs: Was eine schon bekannte Datei sperrt, belegt keinen Platz und wird nicht abgewiesen.
    robots: Option<Arc<RobotsGate>>,
    /// Gespeicherte robots.txt-Dateien (Origin, Inhalt) eines fortgesetzten Crawls, bis das Gate sie übernimmt.
    robots_files: Vec<(String, String)>,
    clock: Arc<dyn Clock>,
    /// Aufgenommene URLs je verfolgtem Muster (für den Deckel und das Signal `content`).
    admitted: PatternMap<u32>,
    /// Muster mit Beleg `cap`.
    evidence: PatternMap<CapEvidence>,
    /// Adressen ohne Fragment. Nur mit „Fragmente crawlen“ und JavaScript-Rendering, wo jede Adresse mit Fragment für sich
    /// abgerufen wird: `/a`, `/a#x` und `/a#y` belegen zusammen einen Platz (Nachtrag 22.12.2026, Punkt 8). Sonst kommt
    /// ohnehin nur die Adresse ohne Fragment hier an.
    addresses: Option<PatternMap<Address>>,
    /// Am Deckel abgewiesene, noch nicht nachgeholte URLs.
    rejected: IdSet,
    /// Vom Fallenwächter abgewiesene, noch nicht nachgeholte URLs.
    trapped: IdSet,
}

impl PatternGuard {
    fn new(cfg: &CrawlConfig, clock: Arc<dyn Clock>) -> Result<Self, EngineError> {
        let l = &cfg.limits;
        Ok(PatternGuard {
            cap: l.max_urls_per_pattern,
            trap: TrapGuard::new(cfg, &clock),
            keyer: PatternKeyer::new(&l.pattern_rules, l.pattern_id_min_length)
                .map_err(|e| EngineError::Invalid(format!("limits.pattern_rules: {e}")))?,
            exempt_sitemap_urls: l.pattern_exempt_sitemap_urls,
            counter_names: l.pattern_counter_names.clone(),
            robots: None,
            robots_files: Vec::new(),
            clock,
            admitted: PatternMap::default(),
            evidence: PatternMap::default(),
            addresses: (cfg.advanced.crawl_fragments
                && cfg.rendering.mode == RenderingMode::JavaScript)
                .then(PatternMap::default),
            rejected: IdSet::default(),
            trapped: IdSet::default(),
        })
    }

    pub(crate) fn take_robots_files(&mut self) -> Vec<(String, String)> {
        std::mem::take(&mut self.robots_files)
    }

    pub(crate) fn set_robots(&mut self, gate: Arc<RobotsGate>) {
        self.robots = Some(gate);
    }

    /// Deckel oder Fallenwächter sind eingeschaltet.
    fn is_active(&self) -> bool {
        self.cap > 0 || self.trap.is_some()
    }

    /// Der Zählerstand je Muster wird gebraucht.
    fn counts_patterns(&self) -> bool {
        self.cap > 0 || self.trap.as_ref().is_some_and(TrapGuard::counts_patterns)
    }

    fn way(&self, c: &Cand<'_>) -> Way {
        // Externe Prüfungen (auch eigene URLs außerhalb des Startordners) und Ressourcen haben kein Muster. Rahmen sind
        // keine Ressourcen (Klärung 8 zu S4/S5).
        if c.purpose == Purpose::External || c.resource.is_some() {
            return Way::Ignored;
        }
        match c.via {
            FoundVia::Added => Way::Ignored,
            FoundVia::Start | FoundVia::List => Way::Exempt,
            FoundVia::Redirect {
                kind: RedirectType::Http | RedirectType::HstsPolicy,
                from_resource,
            } => {
                if from_resource {
                    Way::Ignored
                } else {
                    Way::Exempt
                }
            }
            FoundVia::SitemapEntry if self.exempt_sitemap_urls => Way::Exempt,
            FoundVia::Link
            | FoundVia::Redirect { .. }
            | FoundVia::SitemapEntry
            | FoundVia::SitemapHreflang
            | FoundVia::Api => Way::Capped,
        }
    }

    /// Prüft einen Kandidaten, der sonst eingereiht würde. `None` nimmt ihn an und zählt ihn; der Aufrufer reiht dann ein.
    /// `known`: Die URL steht unter `id` schon in der Datei.
    pub(crate) fn check(
        &mut self,
        c: &Cand<'_>,
        id: UrlId,
        known: bool,
        batch: &mut WriteBatch,
    ) -> Option<IntakeReject> {
        if !c.internal {
            return None;
        }
        let way = self.way(c);
        let mut capped_before = false;
        if known {
            if way != Way::Capped {
                self.rejected.clear(id.0);
                self.trapped.clear(id.0);
            } else if self.trapped.get(id.0) {
                return Some(repeat(NotCrawledReason::TrapGuard));
            } else if self.rejected.get(id.0) {
                if self.trap.is_none() {
                    return Some(repeat(NotCrawledReason::PatternCap));
                }
                // Der Fallenwächter prüft vor dem Deckel: Greift er inzwischen, gilt sein Grund (Klärung 7 zu S4/S5).
                capped_before = true;
            }
        }
        let redirected_resource = way == Way::Ignored && matches!(c.via, FoundVia::Redirect { .. });
        let flagged = known || redirected_resource;
        if !self.is_active() || (way == Way::Ignored && !flagged) {
            return None;
        }
        let key = self
            .counts_patterns()
            .then(|| self.keyer.key(&c.norm.url, &c.norm.encoded))
            .filter(|key| key.tracked);
        if way == Way::Ignored {
            // Ob die URL etwas zählen würde, ist hier gleich: Sie tut es nicht.
            if key.is_some() || self.trap.is_some() {
                push_slot(id, false, batch);
            }
            return None;
        }
        // Sperrt die schon bekannte robots.txt die URL, wird sie eingereiht und beim Abruf wie sonst als gesperrt geführt.
        if (key.is_some() || self.trap.is_some())
            && !capped_before
            && self
                .robots
                .as_ref()
                .is_some_and(|gate| gate.blocks_already(&c.norm.url))
        {
            push_slot(id, false, batch);
            return None;
        }
        let address = self.addresses.as_ref().map(|known| {
            let (address, base) = without_fragment(&c.norm.encoded);
            (address, base, known.get(&address).copied())
        });
        match address {
            Some((_, _, Some(Address::Admitted))) => {
                if let (Some(trap), true) = (&mut self.trap, key.is_some()) {
                    trap.join(id.0);
                }
                if flagged {
                    push_slot(id, true, batch);
                }
                return None;
            }
            Some((_, base, Some(state))) if way == Way::Capped => {
                let reason = state.rejected()?;
                if !self.is_rejected(id) {
                    let set = if state == Address::Trapped {
                        &mut self.trapped
                    } else {
                        &mut self.rejected
                    };
                    set.set(id.0);
                    // Dieselbe Adresse ist schon gezählt: Die Zeile verweist wie andere Fragmentzeilen auf ihre Basis.
                    batch.ext.push(os_model::ExtWrite {
                        url: id,
                        key: os_model::ExtKey::from_static("crawl.fragment_base"),
                        value: os_model::Value::Text(base.to_string()),
                    });
                }
                return Some(repeat(reason));
            }
            _ => {}
        }
        let address = address.map(|(address, ..)| address);
        let pattern = key.as_ref().map(|key| PatternId::of(&key.text));
        let admitted = pattern.map_or(0, |p| self.admitted.get(&p).copied().unwrap_or(0));
        let tracked = |admitted: u32| {
            key.as_ref().zip(pattern).map(|(key, pattern)| Tracked {
                pattern,
                key,
                admitted,
            })
        };
        let finding = self
            .trap
            .as_mut()
            .map(|trap| trap.inspect(&c.norm.url, &self.keyer));
        if let (Way::Capped, Some(trap), Some(finding)) = (way, &mut self.trap, &finding) {
            let tracked = tracked(admitted);
            if let Some(signal) = trap.rejects(finding, tracked) {
                let text = trap.reject(signal, finding, tracked, &c.norm.display, batch);
                self.rejected.clear(id.0);
                self.trapped.set(id.0);
                self.note(address, Address::Trapped);
                return Some(IntakeReject {
                    evidence: Some((signal, text)),
                    ..repeat(NotCrawledReason::TrapGuard)
                });
            }
        }
        if capped_before {
            return Some(repeat(NotCrawledReason::PatternCap));
        }
        if let (Some(pattern), Some(key)) = (pattern, &key) {
            if self.cap > 0 && way == Way::Capped && u64::from(admitted) >= self.cap {
                self.rejected.set(id.0);
                self.note(address, Address::Capped);
                self.record(pattern, key, admitted, Some(c.norm), batch);
                return Some(IntakeReject {
                    evidence: Some((TrapSignal::Cap, key.text.clone())),
                    ..repeat(NotCrawledReason::PatternCap)
                });
            }
            let admitted = admitted.saturating_add(1);
            self.admitted.insert(pattern, admitted);
            if self.evidence.contains_key(&pattern) {
                self.record(pattern, key, admitted, None, batch);
            }
        }
        if let (Some(trap), Some(finding)) = (&mut self.trap, &finding) {
            trap.admit(id, finding, tracked(admitted.saturating_add(1)), batch);
        }
        self.note(address, Address::Admitted);
        let counted = key.is_some() || finding.is_some_and(|f| f.counts());
        if flagged && counted {
            push_slot(id, true, batch);
        }
        None
    }

    fn note(&mut self, address: Option<PatternId>, state: Address) {
        if let (Some(known), Some(address)) = (&mut self.addresses, address) {
            known.insert(address, state);
        }
    }

    /// Meldet eine abgerufene Seite für das Signal `content` (siehe [`crate::trap_guard::content_page`]), bevor ihre Links
    /// entdeckt werden; ein neuer Beleg gehört in denselben Batch wie die danach gefundenen URLs. `true`: Sie zählt, und der
    /// Aufrufer hält ihren Hash mit der Seite fest ([`FLAG_CONTENT_HASH`]).
    pub(crate) fn page_fetched(
        &mut self,
        id: UrlId,
        url: &url::Url,
        encoded: &str,
        hash: PageHash,
        batch: &mut WriteBatch,
    ) -> bool {
        let Some(trap) = self.trap.as_mut().filter(|trap| trap.is_member(id)) else {
            return false;
        };
        let key = self.keyer.key(url, encoded);
        let pattern = PatternId::of(&key.text);
        let tracked = Tracked {
            pattern,
            key: &key,
            admitted: self.admitted.get(&pattern).copied().unwrap_or(0),
        };
        trap.page_fetched(tracked, hash, batch);
        true
    }

    /// Schreibt den Beleg eines Musters mit seinem jetzigen Stand; `rejected` ist eine neu abgewiesene URL.
    fn record(
        &mut self,
        pattern: PatternId,
        key: &PatternKey,
        admitted: u32,
        rejected: Option<&NormUrl>,
        batch: &mut WriteBatch,
    ) {
        let new = !self.evidence.contains_key(&pattern);
        let evidence = self.evidence.entry(pattern).or_default();
        if let Some(norm) = rejected {
            if evidence.examples.len() >= TrapEvidenceWrite::MAX_EXAMPLES {
                return; // der Beleg ändert sich nicht mehr
            }
            evidence.examples.push(norm.display.clone());
            if new {
                let name = key.counter_name(&norm.url, &self.counter_names);
                evidence.counter_name = name.map(str::to_string);
            }
        }
        if new {
            tracing::warn!(signal = %TrapSignal::Cap, pattern = %key.text, admitted, "Musterdeckel erreicht: weitere URLs dieses Musters werden nicht aufgenommen");
        }
        let mut detail = serde_json::Map::new();
        if let Some(name) = &evidence.counter_name {
            detail.insert("counter_name".into(), name.as_str().into());
        }
        if key.numeric_pair() {
            detail.insert("numeric_pair".into(), true.into());
        }
        let write = TrapEvidenceWrite {
            signal: TrapSignal::Cap,
            pattern: key.text.clone(),
            admitted: u64::from(admitted),
            detail,
            examples: evidence.examples.clone(),
            first_seen_at: self.clock.now(),
        };
        // Eine Seite verlinkt oft viele URLs desselben Musters hintereinander: Der letzte Stand genügt.
        match batch.trap_evidence.last_mut() {
            Some(last) if last.signal == write.signal && last.pattern == write.pattern => {
                last.admitted = write.admitted;
                last.examples = write.examples;
            }
            _ => batch.trap_evidence.push(write),
        }
    }

    /// Deckel oder Fallenwächter haben die URL abgewiesen, und sie ist noch nicht nachgeholt.
    pub(crate) fn is_rejected(&self, id: UrlId) -> bool {
        self.rejected.get(id.0) || self.trapped.get(id.0)
    }

    /// Vorrangregeln, deren Abgleich zu aufwendig war.
    pub(crate) fn take_warnings(&self) -> Vec<RuleWarning> {
        self.keyer.take_warnings()
    }

    /// Verfolgte Muster und geschätzte Bytes (Diagnose, CRAWL-124).
    pub(crate) fn memory(&self) -> (u64, u64) {
        // Ein Beispiel ist eine Adresse: grob ihr Verwaltungskopf plus 64 Byte Text.
        let examples: usize = self.evidence.len() * TrapEvidenceWrite::MAX_EXAMPLES * 88;
        let bytes = table_bytes(
            self.admitted.capacity(),
            std::mem::size_of::<(PatternId, u32)>(),
        ) + table_bytes(
            self.evidence.capacity(),
            std::mem::size_of::<(PatternId, CapEvidence)>(),
        ) + table_bytes(
            self.addresses.as_ref().map_or(0, |a| a.capacity()),
            std::mem::size_of::<(PatternId, Address)>(),
        ) + examples
            + self.rejected.bytes()
            + self.trapped.bytes();
        let (entries, trap_bytes) = self.trap.as_ref().map_or((0, 0), TrapGuard::memory);
        (
            self.admitted.len() as u64 + entries,
            bytes as u64 + trap_bytes,
        )
    }
}

/// Abweisung einer URL, die mit diesem Grund schon in der Datei steht.
fn repeat(reason: NotCrawledReason) -> IntakeReject {
    IntakeReject {
        reason,
        in_tables: false,
        evidence: None,
    }
}

/// Hält für das Fortsetzen fest, ob die URL einen Platz belegt.
fn push_slot(id: UrlId, taken: bool, batch: &mut WriteBatch) {
    let slot = if taken { "1" } else { "0" };
    batch
        .url_flags
        .push((id, FLAG_PATTERN_SLOT.to_string(), Some(slot.to_string())));
}

/// Schaltet Musterdeckel und Fallenwächter für einen neuen Crawl ein, bevor die erste URL aufgenommen wird.
pub(crate) fn initialize(
    core: &mut Core,
    cfg: &CrawlConfig,
    clock: Arc<dyn Clock>,
) -> Result<(), EngineError> {
    if cfg.limits.max_urls_per_pattern > 0 || cfg.trap_guard.enabled {
        let guard = PatternGuard::new(cfg, clock)?;
        // Mit `level` allein gibt es beim Crawlen nichts zu prüfen.
        core.pattern_guard = guard.is_active().then(|| Box::new(guard));
    }
    Ok(())
}

pub(crate) fn db<T, E: Into<StoreError>>(r: Result<T, E>) -> Result<T, EngineError> {
    r.map_err(|e| EngineError::Store(e.into()))
}

/// Führt `$body` für jede Zeile einer Abfrage ohne Parameter aus.
macro_rules! each_row {
    ($file:expr, $sql:expr, |$row:ident| $body:block) => {{
        let mut stmt = db($file.conn().prepare($sql))?;
        let mut rows = db(stmt.query([]))?;
        while let Some($row) = db(rows.next())? $body
    }};
}

/// Baut Musterdeckel und Fallenwächter eines begonnenen Crawls aus der Datei auf. Zählerstände entstehen mit den jetzigen
/// Einstellungen; abgewiesene URLs bleiben abgewiesen, auch wenn eine Grenze inzwischen höher oder aus ist.
pub(crate) fn restore(
    core: &mut Core,
    file: &CrawlFile,
    cfg: &CrawlConfig,
    clock: Arc<dyn Clock>,
) -> Result<(), EngineError> {
    let mut evidence: Vec<(TrapSignal, String, Vec<String>, String)> = Vec::new();
    each_row!(
        file,
        "SELECT signal, pattern, examples, detail FROM trap_evidence WHERE signal <> 'level'",
        |r| {
            let (signal, examples): (String, String) = (db(r.get(0))?, db(r.get(2))?);
            let Ok(signal) = signal.parse() else {
                continue;
            };
            let examples = serde_json::from_str(&examples).unwrap_or_default();
            evidence.push((signal, db(r.get(1))?, examples, db(r.get(3))?));
        }
    );
    if cfg.limits.max_urls_per_pattern == 0 && !cfg.trap_guard.enabled && evidence.is_empty() {
        return Ok(());
    }
    let mut guard = PatternGuard::new(cfg, clock)?;
    if !guard.is_active() && evidence.is_empty() {
        return Ok(());
    }
    if !evidence.is_empty() {
        each_row!(
            file,
            "SELECT id, not_crawled_reason = 'trap_guard' FROM urls \
             WHERE state = 'discovered' AND not_crawled_reason IN ('pattern_cap', 'trap_guard')",
            |r| {
                let id = db(r.get(0))?;
                if db(r.get(1))? {
                    guard.trapped.set(id);
                } else {
                    guard.rejected.set(id);
                }
            }
        );
    }
    for (signal, pattern, examples, detail) in evidence {
        if signal != TrapSignal::Cap {
            if let Some(trap) = &mut guard.trap {
                trap.restore_evidence(signal, &pattern, examples, &detail);
            }
        } else if guard.cap > 0 {
            let detail: serde_json::Value = serde_json::from_str(&detail).unwrap_or_default();
            let name = detail.get("counter_name").and_then(|v| v.as_str());
            let evidence = CapEvidence {
                counter_name: name.map(str::to_string),
                examples,
            };
            guard.evidence.insert(PatternId::of(&pattern), evidence);
        }
    }
    if guard.is_active() {
        each_row!(
            file,
            "SELECT origin, body FROM robots_files WHERE fetch_status = 'ok' AND body IS NOT NULL",
            |r| {
                guard.robots_files.push((db(r.get(0))?, db(r.get(1))?));
            }
        );
        // Eine URL, die beim Aufnehmen schon bekannt war, trägt eine ältere Kennung: Sie kommt nach allen anderen, damit der
        // Wächter nach der Pause nie mehr aufnimmt als ohne sie.
        let mut late: Vec<UrlRow> = Vec::new();
        each_url(file, cfg, |row| {
            if row.admitted_late && guard.trap.is_some() {
                late.push(row);
            } else {
                guard.replay(&row);
            }
        })?;
        for row in &late {
            guard.replay(row);
        }
    }
    core.pattern_guard = Some(Box::new(guard));
    Ok(())
}

impl PatternGuard {
    /// Vollzieht eine URL aus der Datei nach.
    fn replay(&mut self, row: &UrlRow) {
        let pattern = self
            .counts_patterns()
            .then(|| self.keyer.key(&row.url, &row.encoded))
            .filter(|key| key.tracked)
            .map(|key| PatternId::of(&key.text));
        let rejected = if self.trapped.get(row.id) {
            Address::Trapped
        } else {
            Address::Capped
        };
        if let Some(known) = &mut self.addresses {
            let (address, _) = without_fragment(&row.encoded);
            let before = known.get(&address).copied();
            if row.counted {
                known.insert(address, Address::Admitted);
            } else {
                known.entry(address).or_insert(rejected);
            }
            if before == Some(Address::Admitted) {
                if let Some(trap) = self.trap.as_mut().filter(|_| row.counted) {
                    if pattern.is_some() {
                        trap.join(row.id);
                    }
                    trap.replay_page(row, pattern);
                }
                return;
            }
        }
        if let Some(pattern) = pattern.filter(|_| row.counted) {
            let n = self.admitted.entry(pattern).or_insert(0);
            *n = n.saturating_add(1);
        }
        if let Some(trap) = &mut self.trap {
            trap.replay(row, pattern, &self.keyer);
            if row.counted {
                trap.replay_page(row, pattern);
            }
        }
    }
}

/// Eine interne URL aus der Crawl-Datei: aufgenommen (wartet oder ist abgerufen) oder an Deckel oder Wächter abgewiesen.
pub(crate) struct UrlRow {
    pub id: i64,
    pub url: url::Url,
    /// URL Encoded Address.
    pub encoded: String,
    /// Adresse in Anzeigeform.
    pub address: String,
    /// Aufgenommen, und die URL belegt einen Platz ihres Musters.
    pub counted: bool,
    /// Die URL war schon bekannt, als sie aufgenommen wurde.
    pub admitted_late: bool,
    /// Statuscode; 0 ohne Antwort oder Abruf.
    pub status: u16,
    /// Antwort der Kategorie HTML.
    pub html: bool,
    /// Hash, unter dem die Seite für das Signal `content` gezählt ist.
    pub content_hash: Option<String>,
    depth: Option<u32>,
}

impl UrlRow {
    /// Crawl-Tiefe einer abgerufenen internen HTML-Seite; Weiterleitungen sind keine (gleiche Zählweise wie CRAWL-155).
    pub(crate) fn page_depth(&self) -> Option<u32> {
        let page = self.counted && self.html && self.status != 0 && self.status / 100 != 3;
        self.depth.filter(|_| page)
    }
}

/// Führt `visit` für jede URL aus, die Deckel und Wächter beim Crawlen gesehen haben, in der Reihenfolge ihrer Kennungen.
/// Zeilen mit Fragment ohne eigenen Abruf stehen für ihre Basis und fehlen.
pub(crate) fn each_url(
    file: &CrawlFile,
    cfg: &CrawlConfig,
    mut visit: impl FnMut(UrlRow),
) -> Result<(), EngineError> {
    let meta = file.meta()?;
    // Ausdrücklich festgehaltene Fälle.
    let mut slots: HashMap<i64, bool> = HashMap::new();
    each_row!(
        file,
        &format!("SELECT url_id, value = '1' FROM url_flags WHERE flag = '{FLAG_PATTERN_SLOT}'"),
        |r| {
            slots.insert(db(r.get(0))?, db(r.get(1))?);
        }
    );
    // Hilfsabrufe: Sitemap-Dateien (robots.txt erkennt der Fundweg).
    let mut sitemaps: HashSet<i64> = HashSet::new();
    each_row!(
        file,
        "SELECT url_id FROM sitemaps WHERE url_id IS NOT NULL",
        |r| {
            sitemaps.insert(db(r.get(0))?);
        }
    );
    let mut fragments = IdSet::default();
    each_row!(
        file,
        "SELECT url_id FROM url_ext WHERE key = 'crawl.fragment_base'",
        |r| {
            fragments.set(db(r.get(0))?);
        }
    );
    // Ist der Crawl auf den Startordner beschränkt, sind eigene URLs außerhalb externe Prüfungen (Klärung 1 zu S4/S5).
    let folder = meta
        .start_url
        .filter(|_| cfg.scope.subfolder_only)
        .and_then(|s| url::Url::parse(&s).ok())
        .map(|url| {
            let path = url.path();
            path[..path.rfind('/').map_or(0, |i| i + 1)].to_string()
        });
    // Erster Fundweg je URL (`seq` ist der Primärschlüssel, der Lauf also sequenziell): Ressourcen und die Wege, die auch
    // außerhalb des Startordners Seiten sind.
    let mut known = IdSet::default();
    let mut resources = IdSet::default();
    let mut anywhere = IdSet::default();
    each_row!(
        file,
        "SELECT target_id, link_type FROM discovery_edges ORDER BY seq",
        |r| {
            let id: i64 = db(r.get(0))?;
            if !known.set(id) {
                continue;
            }
            let link_type: Option<String> = db(r.get(1))?;
            let Some(link_type) = link_type.and_then(|t| t.parse::<LinkType>().ok()) else {
                continue;
            };
            if ResourceKind::of_link(link_type).is_some() {
                resources.set(id);
            }
            let page_anywhere = match link_type {
                LinkType::Iframe => true,
                LinkType::Canonical | LinkType::HttpCanonical => {
                    cfg.advanced.always_follow_canonicals
                }
                _ => false,
            };
            if page_anywhere {
                anywhere.set(id);
            }
        }
    );
    each_row!(
        file,
        &format!(
            "SELECT id, url, discovered_via, state = 'discovered', address, COALESCE(status_code, 0), \
                content_class = 'HTML', \
                (SELECT value FROM url_flags WHERE url_id = urls.id AND flag = '{FLAG_CONTENT_HASH}'), \
                crawl_depth FROM urls \
          WHERE is_internal = 1 AND (state IN ('queued', 'done') \
             OR (state = 'discovered' AND not_crawled_reason IN ('pattern_cap', 'trap_guard'))) \
          ORDER BY id"
        ),
        |r| {
            let id: i64 = db(r.get(0))?;
            let encoded: String = db(r.get(1))?;
            let via: String = db(r.get(2))?;
            let rejected: bool = db(r.get(3))?;
            let Ok(url) = url::Url::parse(&encoded) else {
                continue;
            };
            if fragments.get(id) {
                continue;
            }
            let slot = slots.get(&id).copied();
            let counted = !rejected
                && slot.unwrap_or_else(|| {
                    via != "robots_txt"
                        // Von Hand hinzugefügt: derselbe gespeicherte Fundweg wie eine Listen-URL.
                        && (via != "list_input" || meta.mode == CrawlMode::List)
                        && !sitemaps.contains(&id)
                        && !resources.get(id)
                        && (anywhere.get(id)
                            || folder.as_ref().is_none_or(|f| url.path().starts_with(f)))
                });
            // Ressourcen, externe Prüfungen und von Hand hinzugefügte URLs haben kein Muster.
            if !counted && !rejected {
                continue;
            }
            visit(UrlRow {
                id,
                url,
                encoded,
                address: db(r.get(4))?,
                counted,
                admitted_late: slot == Some(true),
                status: db(r.get(5))?,
                html: db(r.get(6))?,
                content_hash: db(r.get(7))?,
                depth: db(r.get(8))?,
            });
        }
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frontier::Pop;
    use os_model::{DiscoveryKind, FixedClock, Timestamp};
    use os_url::{parse_start_url, NormUrl, RuleSet};

    fn clock() -> Arc<dyn Clock> {
        let start = Timestamp::from_db("2026-01-01T00:00:00.000Z").unwrap();
        Arc::new(FixedClock::new(start, std::time::Duration::from_millis(1)))
    }

    fn norm(s: &str) -> NormUrl {
        parse_start_url(s).unwrap()
    }

    fn cand(n: &NormUrl, via: FoundVia) -> Cand<'_> {
        Cand {
            norm: n,
            internal: true,
            kind: DiscoveryKind::Link,
            via,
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

    struct Rig {
        core: Core,
        rules: RuleSet,
        batch: WriteBatch,
    }

    impl Rig {
        fn new(cap: u64, change: impl FnOnce(&mut CrawlConfig)) -> Self {
            let mut cfg = CrawlConfig::default();
            cfg.limits.max_urls_per_pattern = cap;
            change(&mut cfg);
            let mut core = Core::new(0, None);
            core.limits = cfg.limits.clone();
            initialize(&mut core, &cfg, clock()).unwrap();
            Rig {
                core,
                rules: RuleSet::compile(&[], &[], false).unwrap(),
                batch: WriteBatch::default(),
            }
        }

        fn find(&mut self, c: &Cand<'_>) -> UrlId {
            self.core
                .discover(c, Some(1), 0, 0, &self.rules, &mut self.batch)
        }

        fn link(&mut self, url: &str) -> UrlId {
            self.find(&cand(&norm(url), FoundVia::Link))
        }

        fn queued(&self, id: UrlId) -> bool {
            self.core.frontier.contains(id)
        }

        fn slots(&self) -> Vec<(i64, &str)> {
            self.batch
                .url_flags
                .iter()
                .filter(|(_, flag, _)| flag == FLAG_PATTERN_SLOT)
                .map(|(id, _, v)| (id.0, v.as_deref().unwrap()))
                .collect()
        }
    }

    const HTTP: FoundVia = FoundVia::Redirect {
        kind: RedirectType::Http,
        from_resource: false,
    };

    // spec: CRAWL-152, CRAWL-153
    #[test]
    fn the_first_rejection_writes_the_evidence_and_repeats_write_nothing() {
        let mut rig = Rig::new(2, |_| {});
        for n in 1..=2 {
            let id = rig.link(&format!("http://site.test/liste/{n}"));
            assert!(rig.queued(id));
        }
        assert!(rig.batch.trap_evidence.is_empty() && rig.batch.trap_rejections.is_empty());
        let id = rig.link("http://site.test/liste/3");
        assert!(!rig.queued(id));
        let e = &rig.batch.trap_evidence[..];
        assert_eq!(e.len(), 1);
        assert_eq!((e[0].signal, e[0].admitted), (TrapSignal::Cap, 2));
        assert_eq!(e[0].pattern, "site.test/liste/{n}");
        assert_eq!(e[0].examples, ["http://site.test/liste/3"]);
        assert_eq!(rig.batch.trap_rejections[0].url, id);

        rig.batch = WriteBatch::default();
        rig.link("http://site.test/liste/3");
        assert_eq!(rig.batch, WriteBatch::default());

        // Höchstens fünf Beispiele, je Batch und Muster eine Zeile.
        for n in 4..=20 {
            rig.link(&format!("http://site.test/liste/{n}"));
        }
        assert_eq!(rig.batch.trap_evidence.len(), 1);
        assert_eq!(rig.batch.trap_evidence[0].examples.len(), 5);
        assert_eq!(rig.batch.trap_rejections.len(), 17);
        // Ein anderer Host ist ein anderes Muster.
        let id = rig.link("http://b.site.test/liste/3");
        assert!(rig.queued(id));
    }

    // spec: CRAWL-152
    #[test]
    fn exempt_ways_are_never_rejected_and_count_except_resources_and_added_urls() {
        let hsts = FoundVia::Redirect {
            kind: RedirectType::HstsPolicy,
            from_resource: false,
        };
        for via in [FoundVia::Start, FoundVia::List, HTTP, hsts] {
            let mut rig = Rig::new(1, |_| {});
            for n in 1..=3 {
                let n = norm(&format!("http://site.test/{n}"));
                let id = rig.find(&cand(&n, via));
                assert!(rig.queued(id), "{via:?}");
            }
            let id = rig.link("http://site.test/9");
            assert!(!rig.queued(id), "{via:?} zählt mit");
            assert_eq!(rig.batch.trap_evidence[0].admitted, 3);
            assert!(rig.slots().is_empty());
        }
        let redirected_image = FoundVia::Redirect {
            kind: RedirectType::Http,
            from_resource: true,
        };
        for via in [FoundVia::Added, redirected_image, FoundVia::Link] {
            let mut rig = Rig::new(1, |_| {});
            for n in 1..=3 {
                let n = norm(&format!("http://site.test/{n}"));
                let mut c = cand(&n, via);
                if via == FoundVia::Link {
                    c.resource = Some(ResourceKind::Images);
                    c.resource_like = true;
                    c.purpose = Purpose::Resource;
                }
                let id = rig.find(&c);
                assert!(rig.queued(id), "{via:?}");
            }
            let id = rig.link("http://site.test/9");
            assert!(rig.queued(id), "{via:?} zählt nicht mit");
        }
        for via in [
            FoundVia::SitemapEntry,
            FoundVia::SitemapHreflang,
            FoundVia::Api,
            FoundVia::Redirect {
                kind: RedirectType::MetaRefresh,
                from_resource: false,
            },
            FoundVia::Redirect {
                kind: RedirectType::JavaScript,
                from_resource: false,
            },
        ] {
            let mut rig = Rig::new(1, |_| {});
            rig.link("http://site.test/1");
            let n = norm("http://site.test/2");
            let id = rig.find(&cand(&n, via));
            assert!(!rig.queued(id), "{via:?}");
        }
        // Der Schalter nimmt nur die Einträge aus, nicht ihre hreflang-Ziele.
        let mut rig = Rig::new(1, |c| c.limits.pattern_exempt_sitemap_urls = true);
        rig.link("http://site.test/1");
        let (a, b) = (norm("http://site.test/2"), norm("http://site.test/3"));
        let a = rig.find(&cand(&a, FoundVia::SitemapEntry));
        let b = rig.find(&cand(&b, FoundVia::SitemapHreflang));
        assert_eq!((rig.queued(a), rig.queued(b)), (true, false));
    }

    // spec: CRAWL-152
    #[test]
    fn iframes_are_links_and_external_checks_have_no_pattern() {
        let mut rig = Rig::new(1, |_| {});
        rig.link("http://site.test/1");
        let n = norm("http://site.test/2");
        let mut frame = cand(&n, FoundVia::Link);
        frame.resource_like = true;
        frame.purpose = Purpose::Resource;
        let id = rig.find(&frame);
        assert!(!rig.queued(id));
        for (internal, url) in [(false, "http://other.test/"), (true, "http://site.test/x/")] {
            for k in 1..=3 {
                let n = norm(&format!("{url}{k}"));
                let mut c = cand(&n, FoundVia::Link);
                c.internal = internal;
                c.purpose = Purpose::External;
                let id = rig.find(&c);
                assert!(rig.queued(id), "{url}{k}");
            }
        }
        assert_eq!(rig.core.memory().pattern_entries, 1);
    }

    // spec: CRAWL-152
    #[test]
    fn a_rejected_url_is_fetched_when_an_http_redirect_finds_it() {
        let mut rig = Rig::new(1, |_| {});
        rig.link("http://site.test/1");
        let id = rig.link("http://site.test/2");
        assert!(rig.core.pattern_guard.as_ref().unwrap().is_rejected(id));
        rig.batch = WriteBatch::default();
        let n = norm("http://site.test/2");
        assert_eq!(rig.find(&cand(&n, HTTP)), id);
        assert!(rig.queued(id));
        assert!(!rig.core.pattern_guard.as_ref().unwrap().is_rejected(id));
        // Der Beleg trägt den neuen Stand, der Platz ist für das Fortsetzen festgehalten.
        assert_eq!(rig.batch.trap_evidence[0].admitted, 2);
        assert_eq!(rig.batch.trap_evidence[0].examples.len(), 1);
        assert_eq!(rig.slots(), [(id.0, "1")]);
    }

    // spec: CRAWL-152, CRAWL-069
    #[test]
    fn another_limit_wins_and_takes_no_slot() {
        let mut rig = Rig::new(1, |c| c.limits.max_folder_depth = Some(1));
        for n in 1..=3 {
            rig.link(&format!("http://site.test/a/b/{n}"));
        }
        assert_eq!(rig.core.memory().pattern_entries, 0);
        assert!(rig
            .batch
            .new_urls
            .iter()
            .all(|u| u.not_crawled_reason == Some(NotCrawledReason::UrlLimit)));
    }

    // spec: CRAWL-152, CRAWL-004
    #[test]
    fn a_fragment_url_takes_one_slot() {
        let mut rig = Rig::new(2, |_| {});
        let n =
            crate::fragments::normalize(&url::Url::parse("http://site.test/1#teil").unwrap(), true);
        rig.find(&cand(&n, FoundVia::Link));
        rig.link("http://site.test/1");
        let id = rig.link("http://site.test/2");
        assert!(rig.queued(id));
        let id = rig.link("http://site.test/3");
        assert!(!rig.queued(id));
    }

    // spec: CRAWL-152, CRAWL-124
    #[test]
    fn static_paths_are_not_tracked_and_memory_grows_with_patterns_only() {
        let mut rig = Rig::new(50, |_| {});
        for n in 0..300 {
            let id = rig.link(&format!(
                "http://site.test/a/{}",
                os_testsite::trap::word(n)
            ));
            assert!(rig.queued(id));
        }
        assert_eq!(rig.core.memory().pattern_entries, 0);
        for n in 0..5_000 {
            rig.link(&format!("http://site.test/p/{n}"));
        }
        let m = rig.core.memory();
        assert_eq!(m.pattern_entries, 1);
        assert!(m.pattern_bytes < 4_096, "{} Byte", m.pattern_bytes);
    }

    // spec: CRAWL-152
    #[test]
    fn switched_off_there_is_no_guard_and_nothing_is_written() {
        let mut rig = Rig::new(0, |_| {});
        assert!(rig.core.pattern_guard.is_none());
        for n in 0..100 {
            let id = rig.link(&format!("http://site.test/{n}"));
            assert!(rig.queued(id));
        }
        assert!(rig.batch.trap_evidence.is_empty() && rig.batch.url_flags.is_empty());
        assert!(matches!(rig.core.try_pop(), Pop::Item(_)));
    }

    /// Kosten der Aufnahme je URL und Speicher bei sehr vielen Mustern `/<slug>/<n>`.
    // spec: CRAWL-152, CRAWL-124
    #[test]
    #[ignore = "Benchmark: 1 Mio. URLs in 1 Mio. bzw. 100 000 Mustern, mit und ohne Musterdeckel"]
    fn admission_with_a_million_patterns() {
        const URLS: u64 = 1_000_000;
        for slugs in [URLS, URLS / 10] {
            let urls: Vec<NormUrl> = (0..URLS)
                .map(|i| {
                    norm(&format!(
                        "https://site.test/artikel-{}/{}",
                        i % slugs,
                        i / slugs + 1
                    ))
                })
                .collect();
            for cap in [0, 50, 5, 0, 50, 5] {
                let mut rig = Rig::new(cap, |_| {});
                let started = std::time::Instant::now();
                for chunk in urls.chunks(100) {
                    for n in chunk {
                        rig.find(&cand(n, FoundVia::Link));
                    }
                    rig.batch = WriteBatch::default();
                }
                let ns = started.elapsed().as_nanos() / u128::from(URLS);
                let m = rig.core.memory();
                println!(
                    "Muster {slugs:>8}, Deckel {cap:>2}: {ns:>5} ns je URL, {} verfolgt, {} Byte ({} je Muster), Kern gesamt {} Byte",
                    m.pattern_entries,
                    m.pattern_bytes,
                    m.pattern_bytes / m.pattern_entries.max(1),
                    m.total_bytes()
                );
            }
        }
    }
}
