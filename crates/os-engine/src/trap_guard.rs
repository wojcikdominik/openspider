//! Fallenwächter (CRAWL-153): Signale `repeat`, `depth`, `params` und `content` als Bremse, `level` als Beleg am Ende.
//!
//! [`TrapGuard`] hängt im [`crate::pattern_guard::PatternGuard`] vor dem Musterdeckel und arbeitet wie dieser unter der Sperre
//! des Kernzustands. Ablauf je Kandidat, der alle anderen Prüfungen bestanden hat: [`inspect`](TrapGuard::inspect) stellt
//! fest, welche Signale die URL trägt, [`rejects`](TrapGuard::rejects) entscheidet, und erst wenn auch der Deckel zustimmt,
//! belegt [`admit`](TrapGuard::admit) die Plätze.
//!
//! * **Ein Signal je URL:** `repeat`, `depth` und `params` gelten in dieser Reihenfolge, nur das erste getragene Signal
//!   entscheidet und zählt. Ein wegen `content` gesperrtes Muster nimmt daneben keine URL mehr auf.
//! * **`params`:** Es zählen nur Kombinationen: URLs, denen ohne die Namen der Blätterung ([`PAGING_NAMES`]) mindestens zwei
//!   Parameternamen bleiben. Alle anderen trägt das Signal nie; sonst gingen Blätterseiten verloren. Eine Namensmenge gilt
//!   als gesehen, sobald eine URL mit ihr die übrigen Prüfungen bestanden hat, auch wenn Wächter oder Deckel sie abweisen.
//! * **`content`:** Gezählt werden die Seiten der aufgenommenen URLs mit mindestens [`MIN_WORDS`] Wörtern Text, damit leere
//!   Gerüste, deren Inhalt erst im Browser entsteht, nichts sperren (siehe [`content_page`]). Je Muster bleiben höchstens
//!   [`CANDIDATES`] Hashes im RAM; siehe [`PageHashes`].
//! * **Speicher:** wächst mit der Zahl der Muster, dazu ein Bit je URL (nur mit `content`).
//! * **Fortsetzen:** Der Zustand entsteht aus der Crawl-Datei, indem ihre URLs in der Reihenfolge ihrer Kennungen dieselben
//!   Schritte noch einmal durchlaufen. Gezählte Seiten tragen das URL-Flag [`os_model::ext::FLAG_CONTENT_HASH`], Sperren wegen `content`
//!   stehen im Beleg.

use std::collections::hash_map::Entry;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use os_model::{
    Clock, ContentClass, CrawlConfig, FetchFacts, ParsedPage, RenderingMode, TrapEvidenceWrite,
    TrapGuardConfig, TrapGuardSignal, TrapSignal, UrlId, WriteBatch,
};
use os_store::{CrawlFile, OpenMode};
use os_url::pattern::{param_names, path_segments, pattern_host};
use os_url::{PatternKey, PatternKeyer};
use serde_json::{Map, Value};
use url::Url;

use crate::error::EngineError;
use crate::frontier::QueueItem;
use crate::pattern_guard::{db, each_url, table_bytes, PatternId, PatternMap, UrlRow};
use crate::queue::IdSet;

/// Höchstzahl der Hashes, die je Muster im RAM bleiben (`content`).
const CANDIDATES: usize = 128;

/// Wörter, die der Text einer Seite mindestens hat, damit sie für `content` zählt.
const MIN_WORDS: usize = 10;

/// Parameternamen der Blätterung, die `params` vor dem Zählen weglässt (ohne Groß-/Kleinschreibung).
const PAGING_NAMES: [&str; 7] = ["page", "p", "paged", "seite", "pg", "offset", "start"];

/// Namen, die `params` als Kombination zählt; `None` bei weniger als zwei.
fn combination(url: &Url) -> Option<String> {
    let mut names = param_names(url);
    names.retain(|n| !PAGING_NAMES.iter().any(|p| p.eq_ignore_ascii_case(n)));
    (names.len() >= 2).then(|| names.join("&"))
}

fn has(cfg: &TrapGuardConfig, signal: TrapGuardSignal) -> bool {
    cfg.enabled && cfg.signals.contains(&signal)
}

/// Hinweise beim Start eines Laufs.
pub(crate) fn log_hints(cfg: &CrawlConfig) {
    if !cfg.trap_guard.enabled {
        return;
    }
    if cfg.limits.max_urls_per_pattern == 0 {
        tracing::warn!("Fallenwächter ohne Musterdeckel: Zähl- und Kalenderfallen werden nicht gebremst (limits.max_urls_per_pattern = 0)");
    }
    if has(&cfg.trap_guard, TrapGuardSignal::Content) && !cfg.extraction.hash {
        tracing::warn!("Fallenwächter: Das Signal content wirkt nicht, weil das Speichern des Hash abgeschaltet ist (extraction.hash = false)");
    }
}

/// Wiederholter Block im Pfad: Zahl der Segmente bis einschließlich seines ersten Vorkommens und seine Länge. Frühester
/// Beginn, dann kürzeste Blocklänge.
fn repeated_block(segments: &[&str]) -> Option<(usize, usize)> {
    let digits = |s: &&str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    (0..segments.len()).find_map(|start| {
        (1..=3).find_map(|len| {
            let times = if len == 1 { 3 } else { 2 };
            let run = segments.get(start..start + len * times)?;
            let (block, rest) = run.split_at(len);
            let same = rest
                .iter()
                .zip(block.iter().cycle())
                .all(|(a, b)| a.eq_ignore_ascii_case(b));
            (same && !block.iter().all(digits)).then_some((start + len, len))
        })
    })
}

/// Host und die ersten `count` Segmente, kleingeschrieben.
fn prefix(url: &Url, segments: &[&str], count: usize) -> String {
    let mut out = pattern_host(url);
    for segment in &segments[..count] {
        out.push('/');
        out.push_str(&segment.to_ascii_lowercase());
    }
    out
}

/// Hash einer Seite in zwei Hälften; die zweite ist 0, solange sie nicht bekannt ist.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct PageHash(u64, u64);

impl PageHash {
    /// Aus 32 Hexziffern (MD5 des Quelltexts, [`os_model::ext::FLAG_CONTENT_HASH`]).
    fn from_hex(hex: &str) -> Option<Self> {
        let half = |r| hex.get(r).and_then(|h| u64::from_str_radix(h, 16).ok());
        (hex.len() == 32).then_some(PageHash(half(0..16)?, half(16..32)?))
    }

    /// Hash eines Texts (FNV-1a, 128 Bit): Er steht in der Datei und bleibt deshalb über Programmversionen gleich.
    fn of_text(text: &str) -> Self {
        let hash = text
            .bytes()
            .fold(0x6c62_272e_07bb_0142_62b8_2175_6295_c58d_u128, |h, b| {
                (h ^ u128::from(b)).wrapping_mul(0x0000_0000_0100_0000_0000_0000_0000_013b)
            });
        PageHash((hash >> 64) as u64, hash as u64)
    }

    /// 32 Hexziffern, wenn beide Hälften bekannt sind.
    pub(crate) fn to_hex(self) -> String {
        if self.1 == 0 {
            format!("{:016x}", self.0)
        } else {
            format!("{:016x}{:016x}", self.0, self.1)
        }
    }
}

/// Adresse und Hash einer eben abgerufenen Seite, wenn das Signal `content` sie zählen kann: Antwort mit 2xx und HTML, deren
/// Text (der des Inhaltsbereichs, den der Parser ohnehin liefert) mindestens [`MIN_WORDS`] Wörter hat. Verglichen wird der
/// Quelltext, mit JavaScript-Rendering der gerenderte Text; `parsed` ist dann das gerenderte Dokument und `render_status` das
/// Ergebnis des Browsers. Eine Seite, die er nicht laden konnte, zählt nicht. Eine Fragment-URL zählt nicht: Sie liefert
/// dasselbe wie ihre Basis. „Neu crawlen“ ersetzt eine schon gezählte Seite.
pub(crate) fn content_page(
    cfg: &CrawlConfig,
    item: &QueueItem,
    facts: &FetchFacts,
    parsed: Option<&ParsedPage>,
    render_status: Option<&str>,
) -> Option<(Url, PageHash)> {
    if !has(&cfg.trap_guard, TrapGuardSignal::Content) || item.replace {
        return None;
    }
    let ok = facts.no_response_reason.is_none()
        && facts.content_class == ContentClass::Html
        && (200..300).contains(&facts.status_code);
    let hash = facts.hash_md5.as_deref().filter(|_| ok)?;
    let text = parsed?.ext.iter().find_map(|(key, value)| match value {
        os_model::Value::Text(text) if key.as_str() == "content.text" => Some(text),
        _ => None,
    })?;
    text.split_whitespace().nth(MIN_WORDS - 1)?;
    let hash = if cfg.rendering.mode == RenderingMode::JavaScript {
        render_status.filter(|s| *s == "ok")?;
        PageHash::of_text(text)
    } else {
        PageHash::from_hex(hash)?
    };
    let url = Url::parse(&item.url).ok()?;
    url.fragment().is_none().then_some((url, hash))
}

/// Messwerte eines Belegs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Measure {
    Repeat {
        block_length: u32,
    },
    Depth {
        path_segments: u32,
    },
    Params {
        param_sets: u32,
    },
    Content {
        pages: u32,
        same: u32,
        hash: PageHash,
    },
}

impl Measure {
    fn detail(self) -> Map<String, Value> {
        let mut out = Map::new();
        match self {
            Measure::Repeat { block_length } => {
                out.insert("block_length".into(), block_length.into());
            }
            Measure::Depth { path_segments } => {
                out.insert("path_segments".into(), path_segments.into());
            }
            Measure::Params { param_sets } => {
                out.insert("param_sets".into(), param_sets.into());
            }
            Measure::Content { pages, same, hash } => {
                let share = u64::from(same) * 100 / u64::from(pages.max(1));
                out.insert("pages".into(), pages.into());
                out.insert("same_pages".into(), same.into());
                out.insert("share".into(), share.into());
                out.insert("hash".into(), hash.to_hex().into());
            }
        }
        out
    }

    fn from_detail(signal: TrapSignal, detail: &str) -> Option<Self> {
        let detail: Map<String, Value> = serde_json::from_str(detail).ok()?;
        let number = |key: &str| u32::try_from(detail.get(key)?.as_u64()?).ok();
        Some(match signal {
            TrapSignal::Repeat => Measure::Repeat {
                block_length: number("block_length")?,
            },
            TrapSignal::Depth => Measure::Depth {
                path_segments: number("path_segments")?,
            },
            TrapSignal::Params => Measure::Params {
                param_sets: number("param_sets")?,
            },
            TrapSignal::Content => {
                let hex = detail.get("hash")?.as_str()?;
                let half = |r| hex.get(r).and_then(|h| u64::from_str_radix(h, 16).ok());
                Measure::Content {
                    pages: number("pages")?,
                    same: number("same_pages")?,
                    hash: PageHash(half(0..16)?, half(16..32).unwrap_or(0)),
                }
            }
            TrapSignal::Cap | TrapSignal::Level => return None,
        })
    }

    /// Neuer Stand eines bestehenden Belegs: `depth` nennt die größte Tiefe, `content` die letzte Sperre, sonst bleibt der
    /// erste Wert.
    fn update(&mut self, new: Measure) -> bool {
        let next = match (*self, new) {
            (Measure::Depth { path_segments: a }, Measure::Depth { path_segments: b }) => {
                Measure::Depth {
                    path_segments: a.max(b),
                }
            }
            (Measure::Content { .. }, Measure::Content { .. }) => new,
            (old, _) => old,
        };
        std::mem::replace(self, next) != next
    }
}

/// Ein geschriebener Beleg.
struct Evidence {
    measure: Measure,
    examples: Vec<String>,
}

/// Zählerstand eines Musters aus tiefen Pfaden.
#[derive(Debug, Clone, Copy, Default)]
struct DepthState {
    admitted: u32,
    deepest: u32,
}

/// Zählerstand eines Pfadstamms.
#[derive(Debug, Default)]
struct ParamState {
    /// Aufgenommene URLs mit einer Kombination von Parametern.
    admitted: u32,
    /// Davon vor der URL, mit der die Schwelle erreicht war; `None` = nicht erreicht.
    before: Option<std::num::NonZeroU32>,
    /// Hashes der gesehenen Namensmengen, bis die Schwelle erreicht ist (die erste ohne eigene Zuteilung; 0 = keine).
    first: u64,
    #[allow(clippy::box_collection)] // ein Wort statt drei je Pfadstamm
    more: Option<Box<Vec<u64>>>,
}

impl ParamState {
    /// Merkt sich die Namensmenge; ab `threshold` verschiedenen ist die Schwelle erreicht.
    fn see(&mut self, set: u64, threshold: u32) {
        if self.reached() {
            return;
        }
        if self.first == 0 {
            self.first = set;
        } else if self.first != set {
            let more = self.more.get_or_insert_with(Default::default);
            if !more.contains(&set) {
                more.push(set);
            }
        }
        let seen = 1 + self.more.as_ref().map_or(0, |m| m.len());
        if seen >= threshold as usize {
            self.before = std::num::NonZeroU32::new(self.admitted.saturating_add(1));
            self.more = None;
        }
    }

    fn reached(&self) -> bool {
        self.before.is_some()
    }

    /// Seit der Schwelle aufgenommene URLs.
    fn extra(&self) -> u32 {
        self.before.map_or(0, |b| self.admitted - (b.get() - 1))
    }
}

/// Ein gemerkter Hash eines Musters.
#[derive(Debug, Clone, Copy)]
struct Candidate {
    hash: PageHash,
    count: u32,
    /// Vom verdrängten Hash übernommener Teil von `count`.
    taken: u32,
}

/// Hashes der abgerufenen Seiten eines Musters mit begrenztem Speicher (Space-Saving): Ein neuer Hash verdrängt bei vollem
/// Speicher den seltensten und übernimmt dessen Zähler. `count - taken` überschätzt einen Hash nie; bis [`CANDIDATES`]
/// verschiedene Hashes ist die Zahl genau, darüber fehlen höchstens `pages / CANDIDATES` Seiten. Ein Muster wird also nie zu
/// früh gesperrt.
#[derive(Debug, Default)]
struct PageHashes {
    pages: u32,
    candidates: Vec<Candidate>,
}

impl PageHashes {
    fn add(&mut self, hash: PageHash) {
        self.pages = self.pages.saturating_add(1);
        if let Some(c) = self.candidates.iter_mut().find(|c| c.hash.0 == hash.0) {
            c.count = c.count.saturating_add(1);
            c.hash = hash;
        } else if self.candidates.len() < CANDIDATES {
            self.candidates.push(Candidate {
                hash,
                count: 1,
                taken: 0,
            });
        } else if let Some(rarest) = self.candidates.iter_mut().min_by_key(|c| c.count) {
            *rarest = Candidate {
                hash,
                count: rarest.count.saturating_add(1),
                taken: rarest.count,
            };
        }
    }

    /// Häufigster Hash und die Zahl seiner Seiten.
    fn top(&self) -> Option<(PageHash, u32)> {
        self.candidates
            .iter()
            .map(|c| (c.hash, c.count - c.taken))
            .max_by_key(|(_, n)| *n)
    }
}

/// Welches der Signale `repeat` und `depth` eine URL trägt.
struct Carried {
    signal: TrapSignal,
    pattern: PatternId,
    text: String,
    measure: Measure,
}

/// Was der Wächter an einer URL festgestellt hat.
pub(crate) struct Finding {
    path: Option<Carried>,
    /// Pfadstamm einer URL mit einer Kombination von Parametern.
    stem: Option<(PatternId, String)>,
}

impl Finding {
    /// Die URL belegt bei ihrer Aufnahme einen Platz in einem Zähler des Wächters.
    pub(crate) fn counts(&self) -> bool {
        self.path.is_some() || self.stem.is_some()
    }
}

/// Eine URL mit ihrem verfolgten Muster und der Zahl seiner aufgenommenen URLs.
#[derive(Clone, Copy)]
pub(crate) struct Tracked<'a> {
    pub pattern: PatternId,
    pub key: &'a PatternKey,
    pub admitted: u32,
}

/// Zustand des Fallenwächters.
pub(crate) struct TrapGuard {
    cfg: TrapGuardConfig,
    clock: Arc<dyn Clock>,
    repeat_on: bool,
    depth_on: bool,
    params_on: bool,
    content_on: bool,
    /// `repeat`: aufgenommene URLs je Muster.
    repeat: PatternMap<u32>,
    depth: PatternMap<DepthState>,
    params: PatternMap<ParamState>,
    /// Aufgenommene URLs eines verfolgten Musters: Nur ihre Seiten zählen für `content`.
    members: IdSet,
    /// Hash der ersten Seite eines Musters; ab der zweiten steht das Muster in `pages`.
    first_page: PatternMap<[u32; 2]>,
    pages: PatternMap<Box<PageHashes>>,
    /// Text der Muster in `pages`, nur während des Nachvollziehens aus der Datei.
    replayed: PatternMap<String>,
    /// Wegen `content` gesperrte Muster.
    locked: PatternMap<()>,
    evidence: [PatternMap<Evidence>; 4],
}

fn slot(signal: TrapSignal) -> usize {
    match signal {
        TrapSignal::Repeat => 0,
        TrapSignal::Depth => 1,
        TrapSignal::Params => 2,
        TrapSignal::Content | TrapSignal::Cap | TrapSignal::Level => 3,
    }
}

impl TrapGuard {
    /// `None`, wenn kein bremsendes Signal eingeschaltet ist.
    pub(crate) fn new(cfg: &CrawlConfig, clock: &Arc<dyn Clock>) -> Option<Self> {
        let on = |signal| has(&cfg.trap_guard, signal);
        let guard = TrapGuard {
            cfg: cfg.trap_guard.clone(),
            clock: Arc::clone(clock),
            repeat_on: on(TrapGuardSignal::Repeat),
            depth_on: on(TrapGuardSignal::Depth),
            params_on: on(TrapGuardSignal::Params),
            content_on: on(TrapGuardSignal::Content) && cfg.extraction.hash,
            repeat: PatternMap::default(),
            depth: PatternMap::default(),
            params: PatternMap::default(),
            members: IdSet::default(),
            first_page: PatternMap::default(),
            pages: PatternMap::default(),
            replayed: PatternMap::default(),
            locked: PatternMap::default(),
            evidence: Default::default(),
        };
        (guard.repeat_on || guard.depth_on || guard.params_on || guard.content_on).then_some(guard)
    }

    /// Der Wächter braucht den Musterschlüssel und die Zahl der aufgenommenen URLs je Muster.
    pub(crate) fn counts_patterns(&self) -> bool {
        self.content_on
    }

    /// Stellt fest, welche Signale die URL trägt, und merkt sich ihre Namensmenge und Tiefe.
    pub(crate) fn inspect(&mut self, url: &Url, keyer: &PatternKeyer) -> Finding {
        let mut path = None;
        if self.repeat_on || self.depth_on {
            let segments = path_segments(url);
            let block = self.repeat_on.then(|| repeated_block(&segments)).flatten();
            let limit = self.cfg.max_path_segments as usize;
            if let Some((end, len)) = block {
                let mut text = prefix(url, &segments, end);
                text.push('/');
                path = Some(Carried {
                    signal: TrapSignal::Repeat,
                    pattern: PatternId::of(&text),
                    text,
                    measure: Measure::Repeat {
                        block_length: len as u32,
                    },
                });
            } else if self.depth_on && segments.len() > limit {
                let text = prefix(url, &segments, limit);
                let pattern = PatternId::of(&text);
                let state = self.depth.entry(pattern).or_default();
                state.deepest = state.deepest.max(segments.len() as u32);
                path = Some(Carried {
                    signal: TrapSignal::Depth,
                    pattern,
                    text,
                    measure: Measure::Depth {
                        path_segments: state.deepest,
                    },
                });
            }
        }
        let mut stem = None;
        if self.params_on && url.query().is_some() {
            if let Some(names) = combination(url) {
                let text = keyer.stem(url);
                let pattern = PatternId::of(&text);
                // 0 heißt „keine Menge“.
                let set = crate::seen::url_key(&names).max(1);
                let threshold = self.cfg.param_sets;
                self.params.entry(pattern).or_default().see(set, threshold);
                stem = Some((pattern, text));
            }
        }
        Finding { path, stem }
    }

    /// Signal, unter dem die URL abgewiesen wird.
    pub(crate) fn rejects(
        &self,
        finding: &Finding,
        tracked: Option<Tracked<'_>>,
    ) -> Option<TrapSignal> {
        let full = match (&finding.path, &finding.stem) {
            (Some(c), _) => {
                let admitted = if c.signal == TrapSignal::Repeat {
                    self.repeat.get(&c.pattern).copied().unwrap_or(0)
                } else {
                    self.depth.get(&c.pattern).map_or(0, |d| d.admitted)
                };
                (admitted >= self.cfg.evidence_pages).then_some(c.signal)
            }
            (None, Some((stem, _))) => self
                .params
                .get(stem)
                .filter(|p| p.reached() && p.extra() >= self.cfg.param_extra_urls)
                .map(|_| TrapSignal::Params),
            (None, None) => None,
        };
        full.or_else(|| {
            tracked
                .filter(|t| self.locked.contains_key(&t.pattern))
                .map(|_| TrapSignal::Content)
        })
    }

    /// Hält die Abweisung unter `signal` im Beleg fest; liefert dessen Muster.
    pub(crate) fn reject(
        &mut self,
        signal: TrapSignal,
        finding: &Finding,
        tracked: Option<Tracked<'_>>,
        address: &str,
        batch: &mut WriteBatch,
    ) -> String {
        let (pattern, text, admitted, measure) = match (signal, finding, tracked) {
            (TrapSignal::Content, _, Some(t)) => (t.pattern, &t.key.text, t.admitted, None),
            (_, Finding { path: Some(c), .. }, _) => {
                let admitted = if c.signal == TrapSignal::Repeat {
                    self.repeat.get(&c.pattern).copied().unwrap_or(0)
                } else {
                    self.depth.get(&c.pattern).map_or(0, |d| d.admitted)
                };
                (c.pattern, &c.text, admitted, Some(c.measure))
            }
            (
                _,
                Finding {
                    stem: Some((stem, text)),
                    ..
                },
                _,
            ) => {
                let admitted = self.params.get(stem).map_or(0, |p| p.admitted);
                let measure = Measure::Params {
                    param_sets: self.cfg.param_sets,
                };
                (*stem, text, admitted, Some(measure))
            }
            _ => return String::new(),
        };
        self.record(
            signal,
            pattern,
            text,
            admitted,
            measure,
            Some(address),
            batch,
        );
        text.clone()
    }

    /// Zählt eine aufgenommene URL.
    fn count(&mut self, id: i64, finding: &Finding, tracked: bool) {
        if let Some(c) = &finding.path {
            let n = if c.signal == TrapSignal::Repeat {
                self.repeat.entry(c.pattern).or_default()
            } else {
                &mut self.depth.entry(c.pattern).or_default().admitted
            };
            *n = n.saturating_add(1);
        }
        if let Some((stem, _)) = &finding.stem {
            let state = self.params.entry(*stem).or_default();
            state.admitted = state.admitted.saturating_add(1);
        }
        if self.content_on && tracked {
            self.members.set(id);
        }
    }

    /// Zählt eine aufgenommene URL und führt die Belege ihrer Muster nach (nur ausgenommene Fundwege kommen an einem vollen
    /// Muster hier an). `tracked.admitted` schließt die URL ein.
    pub(crate) fn admit(
        &mut self,
        id: UrlId,
        finding: &Finding,
        tracked: Option<Tracked<'_>>,
        batch: &mut WriteBatch,
    ) {
        self.count(id.0, finding, tracked.is_some());
        if self.evidence.iter().all(|e| e.is_empty()) {
            return;
        }
        if let Some(c) = &finding.path {
            let admitted = if c.signal == TrapSignal::Repeat {
                self.repeat.get(&c.pattern).copied().unwrap_or(0)
            } else {
                self.depth.get(&c.pattern).map_or(0, |d| d.admitted)
            };
            let measure = Some(c.measure);
            self.refresh(c.signal, c.pattern, &c.text, admitted, measure, batch);
        }
        if let Some((stem, text)) = &finding.stem {
            let admitted = self.params.get(stem).map_or(0, |p| p.admitted);
            self.refresh(TrapSignal::Params, *stem, text, admitted, None, batch);
        }
        if let Some(t) = tracked {
            let text = &t.key.text;
            self.refresh(
                TrapSignal::Content,
                t.pattern,
                text,
                t.admitted,
                None,
                batch,
            );
        }
    }

    /// Schreibt einen bestehenden Beleg mit neuem Stand.
    fn refresh(
        &mut self,
        signal: TrapSignal,
        pattern: PatternId,
        text: &str,
        admitted: u32,
        measure: Option<Measure>,
        batch: &mut WriteBatch,
    ) {
        if self.evidence[slot(signal)].contains_key(&pattern) {
            self.record(signal, pattern, text, admitted, measure, None, batch);
        }
    }

    /// Zählt eine Seite des Musters und liefert den Messwert, wenn er für eine Sperre reicht.
    fn count_page(&mut self, pattern: PatternId, hash: PageHash) -> Option<Measure> {
        let state = if let Some(state) = self.pages.get_mut(&pattern) {
            state
        } else if let Some([hi, lo]) = self.first_page.remove(&pattern) {
            let first = PageHash((u64::from(hi) << 32) | u64::from(lo), 0);
            let state = self.pages.entry(pattern).or_default();
            state.add(first);
            state
        } else {
            self.first_page
                .insert(pattern, [(hash.0 >> 32) as u32, hash.0 as u32]);
            return None; // `content_min_pages` ist mindestens 2
        };
        state.add(hash);
        self.verdict(pattern)
    }

    /// Messwert eines Musters, wenn er mit den jetzigen Schwellen für eine Sperre reicht.
    fn verdict(&self, pattern: PatternId) -> Option<Measure> {
        let state = self.pages.get(&pattern)?;
        if state.pages < self.cfg.content_min_pages {
            return None;
        }
        let (hash, same) = state.top()?;
        let measure = Measure::Content {
            pages: state.pages,
            same,
            hash,
        };
        self.is_lock(measure).then_some(measure)
    }

    /// Erfüllt der Messwert die jetzigen Schwellen?
    fn is_lock(&self, measure: Measure) -> bool {
        let Measure::Content { pages, same, .. } = measure else {
            return false;
        };
        pages >= self.cfg.content_min_pages
            && u64::from(same) * 100 >= u64::from(self.cfg.content_share) * u64::from(pages)
    }

    /// Die Seite dieser URL zählt für `content`.
    pub(crate) fn is_member(&self, id: UrlId) -> bool {
        self.members.get(id.0)
    }

    /// Zählt eine abgerufene Seite und sperrt ihr Muster, wenn genug Seiten denselben Quelltext haben.
    pub(crate) fn page_fetched(
        &mut self,
        tracked: Tracked<'_>,
        hash: PageHash,
        batch: &mut WriteBatch,
    ) {
        if self.locked.contains_key(&tracked.pattern) {
            return;
        }
        if let Some(measure) = self.count_page(tracked.pattern, hash) {
            self.lock(tracked.pattern);
            self.record(
                TrapSignal::Content,
                tracked.pattern,
                &tracked.key.text,
                tracked.admitted,
                Some(measure),
                None,
                batch,
            );
        }
    }

    /// Gesperrte Muster zählen keine Seiten mehr.
    fn lock(&mut self, pattern: PatternId) {
        self.locked.insert(pattern, ());
        self.pages.remove(&pattern);
    }

    /// Schreibt den Beleg eines Musters mit seinem jetzigen Stand; `rejected` ist die Adresse einer neu abgewiesenen URL.
    #[allow(clippy::too_many_arguments)]
    fn record(
        &mut self,
        signal: TrapSignal,
        pattern: PatternId,
        text: &str,
        admitted: u32,
        measure: Option<Measure>,
        rejected: Option<&str>,
        batch: &mut WriteBatch,
    ) {
        let known = &mut self.evidence[slot(signal)];
        let mut changed = rejected.is_none();
        let evidence = match (known.entry(pattern), measure) {
            (Entry::Occupied(e), _) => e.into_mut(),
            (Entry::Vacant(e), Some(measure)) => {
                tracing::warn!(%signal, pattern = %text, admitted, "Fallenwächter: weitere URLs dieses Musters werden nicht aufgenommen");
                changed = true;
                let examples = Vec::new();
                e.insert(Evidence { measure, examples })
            }
            (Entry::Vacant(_), None) => return,
        };
        if let Some(measure) = measure {
            changed |= evidence.measure.update(measure);
        }
        if let Some(address) = rejected {
            if evidence.examples.len() < TrapEvidenceWrite::MAX_EXAMPLES {
                evidence.examples.push(address.to_string());
                changed = true;
            }
        }
        if !changed {
            return;
        }
        let write = TrapEvidenceWrite {
            signal,
            pattern: text.to_string(),
            admitted: u64::from(admitted),
            detail: evidence.measure.detail(),
            examples: evidence.examples.clone(),
            first_seen_at: self.clock.now(),
        };
        // Eine Seite verlinkt oft viele URLs desselben Musters hintereinander: Der letzte Stand genügt.
        match batch.trap_evidence.last_mut() {
            Some(last) if last.signal == signal && last.pattern == write.pattern => {
                last.admitted = write.admitted;
                last.detail = write.detail;
                last.examples = write.examples;
            }
            _ => batch.trap_evidence.push(write),
        }
    }

    /// Übernimmt einen Beleg aus der Datei. Eine Sperre wegen `content` gilt weiter, solange ihr Messwert die jetzigen
    /// Schwellen erfüllt.
    pub(crate) fn restore_evidence(
        &mut self,
        signal: TrapSignal,
        pattern: &str,
        examples: Vec<String>,
        detail: &str,
    ) {
        let Some(measure) = Measure::from_detail(signal, detail) else {
            return;
        };
        let pattern = PatternId::of(pattern);
        if self.content_on && self.is_lock(measure) {
            self.locked.insert(pattern, ());
        }
        self.evidence[slot(signal)].insert(pattern, Evidence { measure, examples });
    }

    /// Eine weitere Adresse mit oder ohne Fragment teilt sich den Platz einer aufgenommenen: Nur ihre Seite kann noch zählen.
    pub(crate) fn join(&mut self, id: i64) {
        if self.content_on {
            self.members.set(id);
        }
    }

    /// Vollzieht Fund und Aufnahme einer URL aus der Datei nach.
    pub(crate) fn replay(
        &mut self,
        row: &UrlRow,
        pattern: Option<PatternId>,
        keyer: &PatternKeyer,
    ) {
        let finding = self.inspect(&row.url, keyer);
        if !row.counted {
            return;
        }
        self.count(row.id, &finding, pattern.is_some());
    }

    /// Vollzieht den Abruf einer aufgenommenen URL aus der Datei nach.
    pub(crate) fn replay_page(&mut self, row: &UrlRow, key: Option<&PatternKey>) {
        let page = row.content_hash.as_deref().and_then(PageHash::from_hex);
        if let (true, Some(key), Some(hash)) = (self.content_on, key, page) {
            let pattern = PatternId::of(&key.text);
            if !self.locked.contains_key(&pattern) {
                let _ = self.count_page(pattern, hash);
                if self.pages.contains_key(&pattern) {
                    self.replayed
                        .entry(pattern)
                        .or_insert_with(|| key.text.clone());
                }
            }
        }
    }

    /// Prüft nach dem Nachvollziehen aller URLs, welche Muster mit den jetzigen Schwellen wegen `content` gesperrt sind:
    /// Gesenkte Schwellen gelten ab dem Fortsetzen, nicht erst mit der nächsten Seite. `repeat`, `depth` und `params`
    /// vergleichen ihre Zählerstände ohnehin bei jedem Fund. Die neuen Belege stehen danach in `batch`.
    pub(crate) fn finish_replay(&mut self, admitted: &PatternMap<u32>, batch: &mut WriteBatch) {
        let mut patterns: Vec<(String, PatternId)> = std::mem::take(&mut self.replayed)
            .into_iter()
            .map(|(pattern, text)| (text, pattern))
            .collect();
        patterns.sort_unstable_by(|a, b| a.0.cmp(&b.0));
        for (text, pattern) in patterns {
            let Some(measure) = self.verdict(pattern) else {
                continue;
            };
            self.lock(pattern);
            let admitted = admitted.get(&pattern).copied().unwrap_or(0);
            let signal = TrapSignal::Content;
            self.record(signal, pattern, &text, admitted, Some(measure), None, batch);
        }
    }

    /// Muster und geschätzte Bytes (Diagnose, CRAWL-124).
    pub(crate) fn memory(&self) -> (u64, u64) {
        fn map<V>(m: &PatternMap<V>) -> usize {
            table_bytes(m.capacity(), std::mem::size_of::<(PatternId, V)>())
        }
        let sets: usize = self
            .params
            .values()
            .filter_map(|p| p.more.as_ref())
            .map(|m| 24 + m.capacity() * 8)
            .sum();
        let hashes: usize = self
            .pages
            .values()
            .map(|p| {
                std::mem::size_of::<PageHashes>()
                    + p.candidates.capacity() * std::mem::size_of::<Candidate>()
            })
            .sum();
        // Ein Beispiel ist eine Adresse: grob ihr Verwaltungskopf plus 64 Byte Text.
        let evidence: usize = self
            .evidence
            .iter()
            .map(|e| map(e) + e.len() * TrapEvidenceWrite::MAX_EXAMPLES * 88)
            .sum();
        let bytes = map(&self.repeat)
            + map(&self.depth)
            + map(&self.params)
            + sets
            + map(&self.first_page)
            + map(&self.pages)
            + hashes
            + map(&self.locked)
            + evidence
            + self.members.bytes();
        let entries = self.repeat.len() + self.depth.len() + self.params.len();
        (entries as u64, bytes as u64)
    }
}

/// Das Signal `level` ist eingeschaltet.
pub(crate) fn wants_level(cfg: &CrawlConfig) -> bool {
    has(&cfg.trap_guard, TrapGuardSignal::Level)
}

/// Belege `level` am Ende des Crawls aus der vollständig geschriebenen Datei; Belege eines früheren Endes werden dabei
/// entfernt. Ein Fehler hier beendet den Crawl nicht.
pub(crate) async fn level_evidence(
    path: PathBuf,
    cfg: Arc<CrawlConfig>,
    clock: Arc<dyn Clock>,
) -> Vec<TrapEvidenceWrite> {
    let done = tokio::task::spawn_blocking(move || level_from_file(&path, &cfg, &*clock)).await;
    let error = match done {
        Ok(Ok(evidence)) => return evidence,
        Ok(Err(e)) => e.to_string(),
        Err(e) => e.to_string(),
    };
    tracing::warn!(%error, "Fallenwächter: Das Signal level ließ sich am Ende des Crawls nicht auswerten");
    Vec::new()
}

/// Ein Muster, das eine Crawl-Tiefe beherrscht.
struct LevelHit {
    depth: u32,
    pages: u64,
    previous: u64,
    in_pattern: u64,
    admitted: u64,
    text: String,
    examples: Vec<String>,
}

fn level_from_file(
    path: &Path,
    cfg: &CrawlConfig,
    clock: &dyn Clock,
) -> Result<Vec<TrapEvidenceWrite>, EngineError> {
    let file = CrawlFile::open(path, OpenMode::ReadWrite)?;
    let old: i64 = db(file.conn().query_row(
        "SELECT COUNT(*) FROM trap_evidence WHERE signal = 'level'",
        [],
        |r| r.get(0),
    ))?;
    if old > 0 {
        db(file
            .conn()
            .execute("DELETE FROM trap_evidence WHERE signal = 'level'", []))?;
    }
    let t = &cfg.trap_guard;
    // Vorauswahl ohne Musterschlüssel: Fast jeder Crawl endet hier.
    let mut wide: BTreeMap<u32, PatternMap<u32>> = BTreeMap::new();
    {
        let mut stmt = db(file.conn().prepare(
            "SELECT crawl_depth, COUNT(*) FROM urls WHERE is_internal = 1 AND state = 'done' \
             AND content_class = 'HTML' AND crawl_depth > 0 GROUP BY crawl_depth",
        ))?;
        let mut rows = db(stmt.query([]))?;
        while let Some(r) = db(rows.next())? {
            let (depth, pages): (u32, i64) = (db(r.get(0))?, db(r.get(1))?);
            if u64::try_from(pages).unwrap_or(0) >= t.level_min_urls {
                wide.insert(depth, PatternMap::default());
            }
        }
    }
    if wide.is_empty() {
        return Ok(Vec::new());
    }
    let keyer = PatternKeyer::new(&cfg.limits.pattern_rules, cfg.limits.pattern_id_min_length)
        .map_err(|e| EngineError::Invalid(format!("limits.pattern_rules: {e}")))?;
    let mut totals: BTreeMap<u32, u64> = BTreeMap::new();
    each_url(&file, cfg, |row| {
        let Some(depth) = row.page_depth() else {
            return;
        };
        *totals.entry(depth).or_default() += 1;
        if let Some(patterns) = wide.get_mut(&depth) {
            let key = keyer.key(&row.url, &row.encoded);
            if key.tracked {
                *patterns.entry(PatternId::of(&key.text)).or_default() += 1;
            }
        }
    })?;
    let mut hits: HashMap<PatternId, LevelHit> = HashMap::new();
    for (depth, patterns) in wide {
        let pages = totals.get(&depth).copied().unwrap_or(0);
        let previous = totals.get(&(depth - 1)).copied().unwrap_or(0);
        if pages < t.level_min_urls || pages as f64 <= t.level_factor * previous as f64 {
            continue;
        }
        for (pattern, n) in patterns {
            let in_pattern = u64::from(n);
            if in_pattern * 100 >= u64::from(t.level_share) * pages {
                // Beherrscht ein Muster mehrere Tiefen, nennt der Beleg die erste.
                hits.entry(pattern).or_insert(LevelHit {
                    depth,
                    pages,
                    previous,
                    in_pattern,
                    admitted: 0,
                    text: String::new(),
                    examples: Vec::new(),
                });
            }
        }
    }
    if hits.is_empty() {
        return Ok(Vec::new());
    }
    each_url(&file, cfg, |row| {
        if !row.counted {
            return;
        }
        let key = keyer.key(&row.url, &row.encoded);
        let Some(hit) = hits
            .get_mut(&PatternId::of(&key.text))
            .filter(|_| key.tracked)
        else {
            return;
        };
        hit.admitted += 1;
        if row.page_depth() == Some(hit.depth)
            && hit.examples.len() < TrapEvidenceWrite::MAX_EXAMPLES
        {
            hit.examples.push(row.address.clone());
        }
        hit.text = key.text;
    })?;
    let mut hits: Vec<LevelHit> = hits.into_values().collect();
    hits.sort_by(|a, b| (a.depth, &a.text).cmp(&(b.depth, &b.text)));
    Ok(hits
        .into_iter()
        .map(|hit| {
            tracing::warn!(signal = %TrapSignal::Level, pattern = %hit.text, depth = hit.depth, "Fallenwächter: Ein Muster beherrscht eine Crawl-Tiefe");
            let mut detail = Map::new();
            detail.insert("depth".into(), hit.depth.into());
            detail.insert("pages".into(), hit.pages.into());
            detail.insert("previous_pages".into(), hit.previous.into());
            detail.insert("pattern_pages".into(), hit.in_pattern.into());
            detail.insert("share".into(), (hit.in_pattern * 100 / hit.pages).into());
            TrapEvidenceWrite {
                signal: TrapSignal::Level,
                pattern: hit.text,
                admitted: hit.admitted,
                detail,
                examples: hit.examples,
                first_seen_at: clock.now(),
            }
        })
        .collect())
}

#[cfg(test)]
#[path = "trap_guard_tests.rs"]
mod tests;
