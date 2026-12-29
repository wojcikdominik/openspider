//! Links nach Position nicht verfolgen (INTEG-085, `link_positions.exclude`).
//!
//! Eine Regel trifft einen Hyperlink (`<a>`, `<area>`) anhand der beim Parsen ermittelten Position oder eines Teilstrings
//! seines Pfads. Der Link bleibt gespeichert, dient aber nicht zur Entdeckung ([`apply`]); ein Ziel, das auch über einen
//! anderen Link erreichbar ist, wird gleich in welcher Reihenfolge gecrawlt, weil das Ziel nur als „bekannt, nicht
//! eingereiht“ im Seen-Set steht (wie bei nofollow, CRAWL-056).
//!
//! Wird der Link schon aus einem anderen Grund nicht verfolgt (Include/Exclude, Schalter „Crawlen“, Startordner,
//! Sitzungsschutz, URL-Grenzen), behält dieser Vorrang: Der Link nennt dann keine Regel und zählt nicht. Nur bei nofollow
//! nennt er sie trotzdem.
//!
//! Der Name der treffenden Regel steht je Seite im Zusatzfakt `linkpos.excluded`; Format und Abfragen gehören
//! [`os_store::position_rules`].

use os_model::{
    CancelToken, CrawlConfig, ExtKey, ExtWrite, ExtractedLink, LinkPosition, LinkPositionExclude,
    LinkPositionScope, LinkType, NotCrawledReason, UrlId, Value,
};
use os_store::CrawlFile;
use os_url::{RuleDecision, RuleSet, ScopeClass};

use crate::decide::LinkDecision;
use crate::error::EngineError;

struct Rule {
    def: LinkPositionExclude,
    allow: Option<RuleSet>,
}

/// Übersetzte Regeln eines Laufs.
#[derive(Default)]
pub struct PositionRules {
    rules: Vec<Rule>,
}

impl PositionRules {
    /// Übersetzt `link_positions.exclude`. `allow_url` folgt den Include-Regeln (CRAWL-109), auch bei
    /// `scope.regex_partial_match`.
    pub fn compile(cfg: &CrawlConfig) -> Result<Self, EngineError> {
        let rules = cfg
            .link_positions
            .exclude
            .iter()
            .map(|def| {
                let allow = if def.allow_url.trim().is_empty() {
                    None
                } else {
                    let set = RuleSet::compile(
                        std::slice::from_ref(&def.allow_url),
                        &[],
                        cfg.scope.regex_partial_match,
                    )
                    .map_err(|e| EngineError::Invalid(format!("link_positions.exclude: {e}")))?;
                    Some(set)
                };
                Ok(Rule {
                    def: def.clone(),
                    allow,
                })
            })
            .collect::<Result<_, EngineError>>()?;
        Ok(PositionRules { rules })
    }

    /// Ist keine Regel eingestellt?
    pub fn is_empty(&self) -> bool {
        self.rules.is_empty()
    }

    /// Index der ersten Regel, die den Link trifft; `target` ist das Ziel als URL-kodierte Adresse, `internal` sein Bereich.
    pub fn find(&self, link: &ExtractedLink, target: &str, internal: bool) -> Option<usize> {
        if self.rules.is_empty() || link.link_type != LinkType::Hyperlink || !link.crawlable {
            return None;
        }
        self.find_at(link.position.as_str(), &link.xpath, target, internal)
    }

    /// Wie [`find`](Self::find) für einen gespeicherten Hyperlink (Vorschau im Konfigurationsdialog).
    pub fn find_at(
        &self,
        position: &str,
        path: &str,
        target: &str,
        internal: bool,
    ) -> Option<usize> {
        self.rules.iter().position(|rule| {
            (internal || rule.def.scope == LinkPositionScope::All)
                && (rule.def.positions.iter().any(|p| p == position)
                    || rule.def.path_contains.iter().any(|p| path_matches(path, p)))
                && !rule
                    .allow
                    .as_ref()
                    .is_some_and(|set| set.decide(target) == RuleDecision::Allowed)
        })
    }

    /// Name der Regel.
    pub fn name(&self, rule: usize) -> &str {
        &self.rules[rule].def.name
    }

    /// Zusatzfakten der Seite aus den Treffern (Position der Linkzeile, Regel); `hyperlinks` nennt die Positionen aller
    /// Hyperlink-Zeilen. Ohne Treffer leer: Die Crawl-Datei bleibt dann unverändert.
    pub(crate) fn facts(&self, url: UrlId, hyperlinks: &[(u32, Option<usize>)]) -> Vec<ExtWrite> {
        let marks: Vec<_> = hyperlinks
            .iter()
            .map(|(position, rule)| (*position, rule.map(|r| self.name(r))))
            .collect();
        let Some((links, ranges)) = os_store::position_rules::encode(&marks) else {
            return Vec::new();
        };
        vec![
            ExtWrite {
                url,
                key: ExtKey::from_static(os_store::position_rules::KEY_RULES),
                value: Value::Text(ranges),
            },
            ExtWrite {
                url,
                key: ExtKey::from_static(os_store::position_rules::KEY_LINKS),
                value: Value::Int(links),
            },
        ]
    }
}

/// Trefferzahl je Regel in einem gespeicherten Crawl (Vorschau im Konfigurationsdialog); `None` ohne gespeicherte
/// Link-Pfade. Gerechnet wird mit Positionen, Regeln und Vorrang aus `cfg`, auch wenn sie noch nicht übernommen sind; je
/// Link zählt nur die erste treffende Regel. Der Sitzungsschutz zählt nicht mit: Er hängt an der laufenden Anmeldung.
pub fn preview(
    file: &CrawlFile,
    cfg: &CrawlConfig,
    cancel: &CancelToken,
) -> Result<Option<Vec<u64>>, EngineError> {
    let rules = PositionRules::compile(cfg)?;
    let precedence = Precedence::new(file, cfg)?;
    let mut hits = vec![0u64; cfg.link_positions.exclude.len()];
    let mut stored = false;
    os_store::position_rules::each_stored_link(file.conn(), |link| {
        stored = true;
        let landmark = if link.in_head || link.path.starts_with("//head/") {
            LinkPosition::Head
        } else {
            LinkPosition::Content
        };
        let position = os_parse::link_position::classify(link.path, landmark, &cfg.link_positions);
        let hit = rules
            .find_at(position.as_str(), link.path, link.target, link.internal)
            .filter(|_| !precedence.rejects(link.target, link.internal));
        if let Some(rule) = hit {
            hits[rule] += 1;
        }
        !cancel.is_cancelled()
    })?;
    cancel.checkpoint().map_err(|_| EngineError::Cancelled)?;
    Ok(stored.then_some(hits))
}

/// Was in der Vorschau vor den Positionsregeln gilt, wie `decide::decide` und `Core::rejects_target` im Lauf.
struct Precedence<'a> {
    cfg: &'a CrawlConfig,
    rules: Option<RuleSet>,
    start_url: Option<String>,
    /// Startordner, wenn Seiten außerhalb nicht geprüft werden.
    folder: Option<String>,
}

impl<'a> Precedence<'a> {
    fn new(file: &CrawlFile, cfg: &'a CrawlConfig) -> Result<Self, EngineError> {
        let start_url = file.meta()?.start_url;
        let folder = start_url
            .as_deref()
            .filter(|_| cfg.scope.subfolder_only && !cfg.scope.crawl_outside_start_folder)
            .and_then(crate::external_checks::start_folder);
        // Ein noch ungültiges Include-/Exclude-Muster meldet der Dialog an seinem Feld; die Vorschau rechnet ohne.
        let rules = RuleSet::compile(
            &cfg.scope.include,
            &cfg.scope.exclude,
            cfg.scope.regex_partial_match,
        )
        .ok()
        .filter(|_| !cfg.scope.include.is_empty() || !cfg.scope.exclude.is_empty());
        Ok(Precedence {
            cfg,
            rules,
            start_url,
            folder,
        })
    }

    fn rejects(&self, target: &str, internal: bool) -> bool {
        let scope = if internal {
            ScopeClass::Internal
        } else {
            ScopeClass::External
        };
        let link = ExtractedLink {
            link_type: LinkType::Hyperlink,
            resolved: Some(target.to_owned()),
            crawlable: true,
            ..Default::default()
        };
        if !governs(&crate::decide::decide(&link, scope, self.cfg, true)) {
            return true;
        }
        let blocked = self.start_url.as_deref() != Some(target)
            && self
                .rules
                .as_ref()
                .is_some_and(|rules| rules.decide(target) != RuleDecision::Allowed);
        blocked
            || url::Url::parse(target).is_ok_and(|url| {
                let outside = internal
                    && self
                        .folder
                        .as_ref()
                        .is_some_and(|folder| !url.path().starts_with(folder));
                outside
                    || crate::frontier::url_limit_counter(
                        &self.cfg.limits,
                        &os_url::normalize(&url),
                    )
                    .is_some()
            })
    }
}

/// Teilstring-Vergleich mit dem Link-Pfad. Der gespeicherte Pfad nennt vor den Attributen immer den Geschwisterindex
/// (`div[2][@id='mega-menu']`); Muster ohne ihn (`div[@id='mega-menu']`, Schreibweise der Spec) treffen ebenfalls.
fn path_matches(path: &str, part: &str) -> bool {
    path.contains(part) || (part.contains("[@") && without_attribute_index(path).contains(part))
}

/// Der Pfad ohne Geschwisterindizes, denen ein Attribut folgt: `div[2][@id='x']` → `div[@id='x']`.
fn without_attribute_index(path: &str) -> String {
    let mut out = String::with_capacity(path.len());
    let mut rest = path;
    while let Some(at) = rest.find("][@") {
        let head = &rest[..at];
        let index = head.rfind('[').filter(|open| {
            let digits = &head[open + 1..];
            !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())
        });
        match index {
            Some(open) => out.push_str(&head[..open]),
            None => out.push_str(&rest[..=at]),
        }
        rest = &rest[at + 1..];
    }
    out.push_str(rest);
    out
}

/// Entscheidet bei diesem Link die Positionsregel? Ein ausgeschalteter Schalter hat Vorrang, nofollow nicht.
pub(crate) fn governs(decision: &LinkDecision) -> bool {
    decision.crawl || decision.reason == Some(NotCrawledReason::Nofollow)
}

/// Entscheidung für einen getroffenen Link: gespeichert wie bisher, nie verfolgt. Ist das Crawlen schon aus einem anderen
/// Grund aus (Schalter), bleibt dieser stehen; nofollow und die Regel wirken gleich.
pub(crate) fn apply(decision: LinkDecision) -> LinkDecision {
    LinkDecision {
        store: decision.store,
        crawl: false,
        reason: if governs(&decision) && decision.store {
            Some(NotCrawledReason::PositionRule)
        } else {
            decision.reason
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rules(exclude: Vec<LinkPositionExclude>) -> PositionRules {
        let mut cfg = CrawlConfig::default();
        cfg.link_positions.exclude = exclude;
        PositionRules::compile(&cfg).unwrap()
    }

    fn link(position: LinkPosition, xpath: &str) -> ExtractedLink {
        ExtractedLink {
            link_type: LinkType::Hyperlink,
            xpath: xpath.into(),
            position,
            crawlable: true,
            ..Default::default()
        }
    }

    // spec: INTEG-085
    #[test]
    fn path_parts_match_with_and_without_the_sibling_index() {
        let path = "/html[1]/body[1]/div[12][@id='mega-menu'][@class='a b']/ul[1]/a[3]";
        for part in [
            "div[@id='mega-menu']",
            "div[12][@id='mega-menu']",
            "[@class='a b']",
            "/ul[1]/",
        ] {
            assert!(path_matches(path, part), "{part}");
        }
        for part in ["div[@id='Mega-Menu']", "div[1][@id='mega-menu']", "ul/"] {
            assert!(!path_matches(path, part), "{part}");
        }
    }

    // spec: INTEG-085
    #[test]
    fn only_hyperlinks_in_scope_are_hit_and_the_first_rule_wins() {
        let r = rules(vec![
            LinkPositionExclude {
                name: "Pfad".into(),
                path_contains: vec!["div[@class='facets']".into()],
                ..Default::default()
            },
            LinkPositionExclude {
                name: "Fuß".into(),
                positions: vec!["Footer".into()],
                scope: LinkPositionScope::All,
                ..Default::default()
            },
        ]);
        let target = "https://site.test/a";
        let both = link(
            LinkPosition::Footer,
            "/html[1]/div[2][@class='facets']/a[1]",
        );
        assert_eq!(r.find(&both, target, true), Some(0));
        // Die erste Regel gilt nur für interne Ziele.
        assert_eq!(r.find(&both, target, false), Some(1));
        assert_eq!(r.name(1), "Fuß");
        assert_eq!(
            r.find(&link(LinkPosition::Content, "/a"), target, true),
            None
        );
        let image = ExtractedLink {
            link_type: LinkType::Image,
            ..both.clone()
        };
        assert_eq!(r.find(&image, target, true), None);
    }

    // spec: INTEG-085
    #[test]
    fn allow_url_follows_the_include_semantics() {
        let rule = LinkPositionExclude {
            name: "Filter".into(),
            positions: vec!["Footer".into()],
            allow_url: r".*\?farbe=[a-z]+".into(),
            ..Default::default()
        };
        let l = link(LinkPosition::Footer, "/a");
        let r = rules(vec![rule.clone()]);
        assert_eq!(r.find(&l, "https://s.test/k?farbe=rot", true), None);
        assert_eq!(
            r.find(&l, "https://s.test/k?farbe=rot&groesse=m", true),
            Some(0)
        );
        let mut cfg = CrawlConfig::default();
        cfg.link_positions.exclude = vec![LinkPositionExclude {
            allow_url: "(".into(),
            ..rule
        }];
        assert!(PositionRules::compile(&cfg).is_err());
    }

    // spec: INTEG-085
    #[test]
    fn a_hit_acts_like_crawling_switched_off_for_this_link() {
        let d = |store, crawl, reason| LinkDecision {
            store,
            crawl,
            reason,
        };
        let rule = Some(NotCrawledReason::PositionRule);
        assert_eq!(apply(d(true, true, None)), d(true, false, rule));
        assert_eq!(
            apply(d(true, false, Some(NotCrawledReason::Nofollow))),
            d(true, false, rule)
        );
        let off = d(true, false, Some(NotCrawledReason::StoreOnly));
        assert_eq!(apply(off), off);
        assert_eq!(apply(d(false, true, None)), d(false, false, None));
    }
}
