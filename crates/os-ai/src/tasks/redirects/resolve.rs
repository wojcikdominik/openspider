//! Vom Zwischenergebnis zur Zeile der Ansicht (AI-083). Reine Rechnung: geänderte Schwellen brauchen keine Anfrage.
use serde::{Deserialize, Serialize};

use super::candidates::{certainty, Candidate, Match, Targets};
use super::{normalize, Fallback, HostRewrite, Method, OldPage, Thresholds};

/// Wert der Spalte `Mapping Status` und Filter der Ansicht (AI-080).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum MappingStatus {
    Mapped,
    Review,
    Unmapped,
    #[serde(rename = "Still Live")]
    StillLive,
    Excluded,
}

impl MappingStatus {
    pub const ALL: [Self; 5] = [
        Self::Mapped,
        Self::Review,
        Self::Unmapped,
        Self::StillLive,
        Self::Excluded,
    ];
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Mapped => "Mapped",
            Self::Review => "Review",
            Self::Unmapped => "Unmapped",
            Self::StillLive => "Still Live",
            Self::Excluded => "Excluded",
        }
    }
}

/// Warum eine Zeile kein (sicheres) Ziel hat.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "status", rename_all = "kebab-case")]
pub enum Hint {
    /// Kein Kandidat, und die Suche nach ähnlichen Seiten lief nicht.
    NoEmbeddings,
    /// Kein Verfahren fand eine passende Seite.
    NoCandidate,
    /// Die KI hielt keinen Kandidaten für passend.
    NoneFits,
    /// Die KI hat die Antwort verweigert.
    Refusal,
    /// Noch nicht bestätigt: Status nach AI-020, z. B. `Pending (consent)` oder `Budget exceeded`.
    Unconfirmed(String),
}

/// Stand einer Zeile ohne Schwellen und Ersatzziele.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum State {
    StillLive,
    Excluded,
    /// Verfahren abgeschlossen, mit oder ohne Ziel.
    Decided,
    /// Wartet auf die KI-Bestätigung.
    Open,
    Refused,
}

/// Gespeichertes Ergebnis einer alten Adresse.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Mapping {
    pub candidates: Vec<Candidate>,
    pub state: State,
    pub target: Option<String>,
    pub method: Option<Method>,
    pub confidence: Option<f64>,
    pub similarity: Option<f64>,
    /// `decisions-api` bzw. `self-reported` (AI-034).
    pub probability_source: Option<String>,
    pub hint: Option<Hint>,
    /// Manuell gewähltes Ziel; übersteht jede Neuberechnung.
    pub manual: Option<String>,
    pub old_status: Option<u16>,
    pub old_title: Option<String>,
}

impl Mapping {
    pub fn new(old: &OldPage, found: Match) -> Self {
        let mut out = Self {
            candidates: Vec::new(),
            state: State::Decided,
            target: None,
            method: None,
            confidence: None,
            similarity: None,
            probability_source: None,
            hint: None,
            manual: None,
            old_status: old.status_code,
            old_title: old.title.clone(),
        };
        match found {
            _ if old.excluded => out.state = State::Excluded,
            Match::StillLive => out.state = State::StillLive,
            Match::Certain { target, method } => {
                out.candidates = vec![Candidate {
                    address: target.clone(),
                    method,
                    similarity: None,
                }];
                out.target = Some(target);
                out.method = Some(method);
                out.confidence = Some(certainty(method));
            }
            Match::Open(candidates) => {
                out.candidates = candidates;
                out.state = State::Open;
            }
        }
        out
    }

    /// Antwort der KI-Bestätigung (AI-082): `choice` ist `c1` … `ck` oder `none`.
    pub fn confirm(&mut self, choice: &str, probability: f64, source: Option<String>) {
        self.state = State::Decided;
        self.method = Some(Method::Llm);
        self.probability_source = source;
        self.confidence = Some(probability);
        let chosen = crate::decisions::format::candidate_index(choice)
            .and_then(|i| self.candidates.get(i.checked_sub(1)?));
        self.target = chosen.map(|c| c.address.clone());
        self.similarity = chosen.and_then(|c| c.similarity);
        self.hint = self.target.is_none().then_some(Hint::NoneFits);
    }

    pub fn refuse(&mut self) {
        self.state = State::Refused;
        self.hint = Some(Hint::Refusal);
    }
}

/// Zeile der Ansicht „Redirect Mapping“ (Spalten nach AI-083).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Row {
    pub old_address: String,
    pub old_status_code: Option<u16>,
    pub old_title: Option<String>,
    pub new_address: Option<String>,
    pub new_title: Option<String>,
    pub method: Option<Method>,
    pub confidence: Option<f64>,
    pub similarity: Option<f64>,
    pub probability_source: Option<String>,
    pub mapping_status: MappingStatus,
    pub alternatives: Vec<String>,
    pub candidates: Vec<Candidate>,
    pub hint: Option<Hint>,
}

/// Wendet Schwellen, Ersatzziele und manuelle Zuordnung an.
pub fn resolve(
    old_address: &str,
    m: &Mapping,
    targets: &Targets,
    rewrites: &[HostRewrite],
    t: &Thresholds,
) -> Row {
    let mut row = Row {
        old_address: old_address.to_string(),
        old_status_code: m.old_status,
        old_title: m.old_title.clone(),
        new_address: m.target.clone(),
        new_title: None,
        method: m.method,
        confidence: m.confidence,
        similarity: m.similarity,
        probability_source: m.probability_source.clone(),
        mapping_status: MappingStatus::Unmapped,
        alternatives: Vec::new(),
        candidates: m.candidates.clone(),
        hint: m.hint.clone(),
    };
    if let Some(manual) = &m.manual {
        row.new_address = Some(manual.clone());
        row.method = Some(Method::Manual);
        row.confidence = Some(certainty(Method::Manual));
        row.similarity = None;
        row.probability_source = None;
        row.hint = None;
        row.mapping_status = MappingStatus::Mapped;
    } else {
        let confidence = m.confidence.unwrap_or_default();
        row.mapping_status = match (m.state, &m.target) {
            (State::StillLive, _) => MappingStatus::StillLive,
            (State::Excluded, _) => MappingStatus::Excluded,
            (State::Refused, _) => MappingStatus::Review,
            (State::Decided, Some(_)) if confidence >= t.accept => MappingStatus::Mapped,
            (State::Decided, Some(_)) if confidence >= t.review => MappingStatus::Review,
            _ => MappingStatus::Unmapped,
        };
        if row.mapping_status == MappingStatus::Unmapped {
            row.new_address = None;
            // Eine offene Zeile kann noch ein echtes Ziel bekommen; ein Ersatzziel käme zu früh.
            let fallback = (m.state != State::Open)
                .then(|| fallback(old_address, targets, rewrites, t))
                .flatten();
            if let Some((address, method)) = fallback {
                row.new_address = Some(address);
                row.method = Some(method);
                row.confidence = None;
                row.similarity = None;
                row.probability_source = None;
            }
        }
    }
    row.new_title = row
        .new_address
        .as_deref()
        .and_then(|a| targets.page(a))
        .and_then(|p| p.title.clone());
    row.alternatives = m
        .candidates
        .iter()
        .map(|c| c.address.clone())
        .filter(|a| Some(a) != row.new_address.as_ref())
        .collect();
    row
}

fn fallback(
    old_address: &str,
    targets: &Targets,
    rewrites: &[HostRewrite],
    t: &Thresholds,
) -> Option<(String, Method)> {
    let default = || Some((t.default_page.clone()?, Method::FallbackDefault));
    match t.fallback {
        Fallback::None => None,
        Fallback::Default => default(),
        Fallback::Parent => normalize::rewrite(old_address, rewrites)
            .and_then(|u| targets.parent_of(&u))
            .map(|p| (p.address.clone(), Method::FallbackParent))
            .or_else(default),
    }
}

#[cfg(test)]
mod tests {
    use super::super::NewPage;
    use super::*;

    fn targets() -> Targets {
        let page = |id: i64, path: &str| NewPage {
            url_id: id,
            address: format!("https://neu.example{path}"),
            title: Some(format!("Titel {id}")),
            ..NewPage::default()
        };
        Targets::new(vec![page(1, "/schuhe/"), page(2, "/a"), page(3, "/b")], [])
    }
    fn open() -> Mapping {
        let c = |path: &str| Candidate {
            address: format!("https://neu.example{path}"),
            method: Method::Embedding,
            similarity: Some(0.7),
        };
        Mapping::new(&OldPage::default(), Match::Open(vec![c("/a"), c("/b")]))
    }
    fn row(m: &Mapping, t: &Thresholds) -> Row {
        resolve(
            "https://alt.example/alt/schuhe/sneaker-x",
            m,
            &targets(),
            &[],
            t,
        )
    }

    // spec: AI-083
    #[test]
    fn thresholds_decide_between_mapped_review_and_unmapped() {
        for (p, status) in [
            (0.85, MappingStatus::Mapped),
            (0.8499, MappingStatus::Review),
            (0.5, MappingStatus::Review),
            (0.4999, MappingStatus::Unmapped),
        ] {
            let mut m = open();
            m.confirm("c2", p, Some("decisions-api".into()));
            let r = row(&m, &Thresholds::default());
            assert_eq!(r.mapping_status, status, "{p}");
            assert_eq!(r.confidence, Some(p));
            let kept = (status != MappingStatus::Unmapped).then(|| "https://neu.example/b".into());
            assert_eq!(r.new_address, kept);
        }
    }

    // spec: AI-082
    #[test]
    fn none_is_unmapped_and_a_refusal_goes_to_review() {
        let mut m = open();
        m.confirm("none", 0.97, None);
        let r = row(&m, &Thresholds::default());
        assert_eq!(r.mapping_status, MappingStatus::Unmapped);
        assert_eq!((r.new_address, r.hint), (None, Some(Hint::NoneFits)));
        assert_eq!(r.alternatives.len(), 2);
        let mut m = open();
        m.refuse();
        let r = row(&m, &Thresholds::default());
        assert_eq!(r.mapping_status, MappingStatus::Review);
        assert_eq!(r.hint, Some(Hint::Refusal));
    }

    // spec: AI-083
    #[test]
    fn fallback_uses_the_parent_level_then_the_default_page() {
        let mut m = open();
        let mut t = Thresholds {
            fallback: Fallback::Parent,
            default_page: Some("https://neu.example/a".into()),
            ..Thresholds::default()
        };
        // Noch offen: kein Ersatzziel.
        assert_eq!(row(&m, &t).new_address, None);
        m.confirm("none", 0.9, None);
        let r = row(&m, &t);
        assert_eq!(
            r.new_address.as_deref(),
            Some("https://neu.example/schuhe/")
        );
        assert_eq!(r.method, Some(Method::FallbackParent));
        assert_eq!(r.mapping_status, MappingStatus::Unmapped);
        let elsewhere = resolve("https://alt.example/x/y", &m, &targets(), &[], &t);
        assert_eq!(elsewhere.method, Some(Method::FallbackDefault));
        t.fallback = Fallback::None;
        assert_eq!(row(&m, &t).new_address, None);
    }

    // spec: AI-083
    #[test]
    fn manual_choice_wins_with_full_confidence() {
        let mut m = open();
        m.manual = Some("https://neu.example/a".into());
        let r = row(&m, &Thresholds::default());
        assert_eq!(r.method.map(Method::as_str), Some("manual"));
        assert_eq!(r.confidence, Some(1.0));
        assert_eq!(r.mapping_status, MappingStatus::Mapped);
        assert_eq!(r.new_title.as_deref(), Some("Titel 2"));
        assert_eq!(r.alternatives, ["https://neu.example/b"]);
    }
}
