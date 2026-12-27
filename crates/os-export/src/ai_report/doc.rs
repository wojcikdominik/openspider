//! Inhalt des Maßnahmenplans als Folge von Blöcken (08 AI-106, AI-107). Alle Formate geben genau diese Blöcke aus: gleiche
//! Maßnahmen, gleiche Reihenfolge, gleiche Zahlen. Feste Texte gibt es je Sprache in [`Labels`].
use serde::Serialize;

use os_model::ai::audit::{
    format_count, format_pct, text_parts, ActionPlan, AuditAudience, AuditLanguage, AuditOptions,
    FactKind, PlanAction, TextPart,
};

/// Stück einer Zeile. Alle Inhalte sind Rohtext; jedes Format maskiert selbst.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Inline {
    Text(String),
    /// Datengebundene Zahl mit ihrem Schlüssel in `audit-facts.json`.
    Number {
        text: String,
        key: String,
    },
    /// Adresse aus dem Crawl, nicht vertrauenswürdig.
    Address(String),
}

/// Zelle, Absatz oder Listeneintrag.
pub type Line = Vec<Inline>;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Block {
    /// Hauptabschnitt.
    Section(String),
    /// Maßnahme.
    Subsection(Line),
    Paragraph(Line),
    /// Hinweis zum vorigen Text, z. B. „Text geprüft“.
    Note(String),
    Table {
        header: Vec<String>,
        rows: Vec<Vec<Line>>,
    },
    List {
        ordered: bool,
        items: Vec<Line>,
    },
}

/// Der Bericht vor der Formatierung.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Document {
    pub language: AuditLanguage,
    pub title: String,
    /// Adresse der Website; nur auf ihren Host dürfen Links zeigen.
    pub site: String,
    pub blocks: Vec<Block>,
}

struct Labels {
    title: &'static str,
    field: &'static str,
    value: &'static str,
    website: &'static str,
    crawl_date: &'static str,
    segment: &'static str,
    whole_crawl: &'static str,
    language: &'static str,
    language_name: &'static str,
    model: &'static str,
    policy: &'static str,
    unrestricted: &'static str,
    eu_only: &'static str,
    local_only: &'static str,
    summary: &'static str,
    no_summary: &'static str,
    figures: &'static str,
    area: &'static str,
    figure: &'static str,
    urls: &'static str,
    share: &'static str,
    indexable: &'static str,
    with_issues: &'static str,
    actions: &'static str,
    no_actions: &'static str,
    shown: &'static str,
    of: &'static str,
    issues_in_plan: &'static str,
    priority: &'static str,
    high: &'static str,
    medium: &'static str,
    low: &'static str,
    affected: &'static str,
    clicks: &'static str,
    issues: &'static str,
    effort: &'static str,
    effort_open: &'static str,
    steps: &'static str,
    examples: &'static str,
    checked: &'static str,
    catalog: &'static str,
    appendix: &'static str,
    method: &'static str,
    method_clicks: &'static str,
    efforts: &'static str,
    created: &'static str,
    audience: &'static str,
    management: &'static str,
    implementation: &'static str,
    origin: &'static str,
}

const DE: Labels = Labels {
    title: "Maßnahmenplan",
    field: "Angabe",
    value: "Wert",
    website: "Website",
    crawl_date: "Crawl-Datum",
    segment: "Segment",
    whole_crawl: "Ganzer Crawl",
    language: "Sprache",
    language_name: "Deutsch",
    model: "Modell",
    policy: "KI-Richtlinie",
    unrestricted: "Keine Einschränkung",
    eu_only: "Nur EU",
    local_only: "Nur lokal",
    summary: "Kurzfazit",
    no_summary: "Das Modell hat kein Kurzfazit geliefert.",
    figures: "Kennzahlen",
    area: "Bereich",
    figure: "Kennzahl",
    urls: "URLs",
    share: "Anteil",
    indexable: "Davon indexierbar",
    with_issues: "URLs mit Issues",
    actions: "Maßnahmen",
    no_actions: "Der Crawl enthält keine Issues.",
    shown: "Dieser Plan enthält ",
    of: " von ",
    issues_in_plan: " gefundenen Issues.",
    priority: "Priorität",
    high: "Hoch",
    medium: "Mittel",
    low: "Niedrig",
    affected: "Betroffene URLs",
    clicks: "Klicks",
    issues: "Issues",
    effort: "Aufwand",
    effort_open: "Nicht geschätzt",
    steps: "Schritte",
    examples: "Beispieladressen",
    checked: "Text geprüft: Zahlen ohne Beleg im Crawl wurden entfernt.",
    catalog: "Text aus dem Issue-Katalog, das Modell hat hierzu keine Antwort geliefert.",
    appendix: "Anhang",
    method: "Die Reihenfolge der Maßnahmen berechnet OpenSpider: zuerst die Priorität, dann die Zahl der betroffenen indexierbaren URLs, dann die Kennung des Issues. Alle Zahlen stammen aus dem Crawl.",
    method_clicks: "Die Zahl der betroffenen URLs ist mit den Klicks der Google Search Console gewichtet.",
    efforts: "Aufwand ist eine Schätzung des Modells: S bis zu einem Tag, M bis zu einer Woche, L mehr.",
    created: "Erstellt am",
    audience: "Zielgruppe",
    management: "Management",
    implementation: "Umsetzungsteam",
    origin: "KI-formuliert, Zahlen aus Crawl-Daten.",
};

const EN: Labels = Labels {
    title: "Action plan",
    field: "Field",
    value: "Value",
    website: "Website",
    crawl_date: "Crawl date",
    segment: "Segment",
    whole_crawl: "Whole crawl",
    language: "Language",
    language_name: "English",
    model: "Model",
    policy: "AI policy",
    unrestricted: "No restriction",
    eu_only: "EU only",
    local_only: "Local only",
    summary: "Summary",
    no_summary: "The model did not return a summary.",
    figures: "Key figures",
    area: "Section",
    figure: "Figure",
    urls: "URLs",
    share: "Share",
    indexable: "Indexable",
    with_issues: "URLs with issues",
    actions: "Actions",
    no_actions: "The crawl contains no issues.",
    shown: "This plan covers ",
    of: " of ",
    issues_in_plan: " issues found.",
    priority: "Priority",
    high: "High",
    medium: "Medium",
    low: "Low",
    affected: "Affected URLs",
    clicks: "Clicks",
    issues: "Issues",
    effort: "Effort",
    effort_open: "Not estimated",
    steps: "Steps",
    examples: "Example addresses",
    checked: "Text checked: numbers without evidence in the crawl were removed.",
    catalog: "Text from the issue catalogue, the model returned no answer for this issue.",
    appendix: "Appendix",
    method: "OpenSpider calculates the order of the actions: first the priority, then the number of affected indexable URLs, then the id of the issue. All numbers come from the crawl.",
    method_clicks: "The number of affected URLs is weighted with the clicks from Google Search Console.",
    efforts: "Effort is an estimate by the model: S up to one day, M up to one week, L more.",
    created: "Created on",
    audience: "Audience",
    management: "Management",
    implementation: "Implementation team",
    origin: "Worded by AI, numbers from crawl data.",
};

/// Abschnitte der Crawl Overview in der Kennzahlentabelle; die übrigen Zeilen stehen in `audit-facts.json`.
const FIGURES: [&str; 5] = [
    "Summary",
    "Response Codes \u{2013} Internal",
    "Response Codes \u{2013} External",
    "Crawl Depth",
    "Issues",
];

fn text(value: impl Into<String>) -> Line {
    vec![Inline::Text(value.into())]
}

struct Builder<'a> {
    plan: &'a ActionPlan,
    options: &'a AuditOptions,
    l: &'static Labels,
    blocks: Vec<Block>,
}

impl Builder<'_> {
    fn number(&self, value: u64, key: impl Into<String>) -> Inline {
        Inline::Number {
            text: format_count(value, self.options.language),
            key: key.into(),
        }
    }

    fn share(&self, value: f64, key: impl Into<String>) -> Inline {
        Inline::Number {
            text: format_pct(value, self.options.language),
            key: key.into(),
        }
    }

    /// Modelltext mit aufgelösten Platzhaltern.
    fn resolved(&self, value: &str) -> Line {
        text_parts(value)
            .into_iter()
            .filter_map(|part| match part {
                TextPart::Text(t) => Some(Inline::Text(t.to_string())),
                TextPart::Fact { kind, issue } => {
                    let text = self
                        .plan
                        .input
                        .facts
                        .resolve(kind, issue, self.options.language)?;
                    let name = match kind {
                        FactKind::Count => "count",
                        FactKind::Pct => "pct",
                    };
                    Some(Inline::Number {
                        text,
                        key: format!("issues.{issue}.{name}"),
                    })
                }
            })
            .collect()
    }

    fn head(&mut self) {
        let l = self.l;
        let policy = match self.plan.policy.as_str() {
            "eu-only" => l.eu_only,
            "local-only" => l.local_only,
            _ => l.unrestricted,
        };
        let input = &self.plan.input;
        let segment = self.options.segment.clone();
        let site = match input.site.starts_with("http") {
            true => vec![Inline::Address(input.site.clone())],
            false => text(input.site.clone()),
        };
        let rows = [
            (l.website, site),
            (l.crawl_date, text(input.crawl_date.clone())),
            (l.segment, text(segment.unwrap_or(l.whole_crawl.into()))),
            (l.language, text(l.language_name)),
            (l.model, text(self.plan.model.clone())),
            (l.policy, text(policy)),
        ];
        self.blocks.push(Block::Table {
            header: vec![l.field.into(), l.value.into()],
            rows: rows
                .into_iter()
                .map(|(name, value)| vec![text(name), value])
                .collect(),
        });
    }

    fn figures(&mut self) {
        let l = self.l;
        self.blocks.push(Block::Section(l.figures.into()));
        let facts = &self.plan.input.facts;
        let rows: Vec<Vec<Line>> = facts
            .overview
            .iter()
            .filter(|row| FIGURES.contains(&row.section.as_str()))
            .filter_map(|row| {
                let urls = row.urls.filter(|n| *n > 0)?;
                let key = format!("overview.{}.{}", row.section, row.item);
                Some(vec![
                    text(row.section.clone()),
                    text(row.item.clone()),
                    vec![self.number(urls, format!("{key}.urls"))],
                    row.pct
                        .map(|p| vec![self.share(p, format!("{key}.pct"))])
                        .unwrap_or_default(),
                ])
            })
            .collect();
        if !rows.is_empty() {
            self.blocks.push(Block::Table {
                header: [l.area, l.figure, l.urls, l.share].map(String::from).into(),
                rows,
            });
        }
        let rows: Vec<Vec<Line>> = facts
            .segments
            .iter()
            .map(|s| {
                let cell =
                    |value, name| vec![self.number(value, format!("segments.{}.{name}", s.name))];
                vec![
                    text(s.name.clone()),
                    cell(s.urls, "urls"),
                    cell(s.indexable, "indexable"),
                    cell(s.issues, "issues"),
                ]
            })
            .collect();
        if !rows.is_empty() {
            self.blocks.push(Block::Table {
                header: [l.segment, l.urls, l.indexable, l.with_issues]
                    .map(String::from)
                    .into(),
                rows,
            });
        }
    }

    fn action(&mut self, position: usize, action: &PlanAction) {
        let l = self.l;
        let id = action.main_issue();
        let Some(issue) = self.plan.issue(id) else {
            return;
        };
        let mut heading = text(format!("{position}. "));
        heading.extend(self.resolved(&action.title));
        self.blocks.push(Block::Subsection(heading));
        let labelled = |name: &str, mut value: Line| {
            value.insert(0, Inline::Text(format!("{name}: ")));
            value
        };
        let priority = match issue.priority.as_str() {
            "High" => l.high,
            "Medium" => l.medium,
            _ => l.low,
        };
        let mut facts = vec![labelled(l.priority, text(priority))];
        if let Some(fact) = self.plan.input.facts.issues.get(id) {
            let mut affected = vec![self.number(fact.count, format!("issues.{id}.count"))];
            if let Some(pct) = fact.pct {
                affected.push(Inline::Text(" (".into()));
                affected.push(self.share(pct, format!("issues.{id}.pct")));
                affected.push(Inline::Text(")".into()));
            }
            facts.push(labelled(l.affected, affected));
            let indexable =
                self.number(fact.indexable_count, format!("issues.{id}.indexable_count"));
            facts.push(labelled(l.indexable, vec![indexable]));
            if let Some(clicks) = fact.clicks {
                let clicks = self.number(clicks, format!("issues.{id}.clicks"));
                facts.push(labelled(l.clicks, vec![clicks]));
            }
        }
        let names: Vec<&str> = action
            .issue_ids
            .iter()
            .filter_map(|id| self.plan.issue(id))
            .map(|i| i.name.as_str())
            .collect();
        facts.push(labelled(l.issues, text(names.join("; "))));
        facts.push(labelled(
            l.effort,
            text(action.effort.map_or(l.effort_open, |e| e.as_str())),
        ));
        self.blocks.push(Block::List {
            ordered: false,
            items: facts,
        });
        self.blocks
            .push(Block::Paragraph(self.resolved(&action.rationale)));
        if !action.steps.is_empty() {
            self.blocks
                .push(Block::Paragraph(text(format!("{}:", l.steps))));
            self.blocks.push(Block::List {
                ordered: true,
                items: action.steps.iter().map(|s| self.resolved(s)).collect(),
            });
        }
        if self.options.examples && !issue.examples.is_empty() {
            self.blocks
                .push(Block::Paragraph(text(format!("{}:", l.examples))));
            self.blocks.push(Block::List {
                ordered: false,
                items: issue
                    .examples
                    .iter()
                    .map(|url| vec![Inline::Address(url.clone())])
                    .collect(),
            });
        }
        if action.checked {
            self.blocks.push(Block::Note(l.checked.into()));
        }
        if !action.ai {
            self.blocks.push(Block::Note(l.catalog.into()));
        }
    }

    fn appendix(&mut self) {
        let l = self.l;
        self.blocks.push(Block::Section(l.appendix.into()));
        self.blocks.push(Block::Paragraph(text(l.method)));
        let clicks = self.plan.input.facts.issues.values();
        if clicks.into_iter().any(|f| f.clicks.is_some()) {
            self.blocks.push(Block::Paragraph(text(l.method_clicks)));
        }
        let audience = match self.options.audience {
            AuditAudience::Management => l.management,
            AuditAudience::Implementation => l.implementation,
        };
        let created: String = self.plan.created_at.chars().take(10).collect();
        self.blocks.push(Block::List {
            ordered: false,
            items: vec![
                text(l.efforts),
                text(format!("{}: {audience}", l.audience)),
                text(format!("{}: {}", l.model, self.plan.model)),
                text(format!("{}: {created}", l.created)),
            ],
        });
        self.blocks.push(Block::Note(l.origin.into()));
    }
}

/// Baut den Bericht aus dem Plan.
pub fn build(plan: &ActionPlan) -> Document {
    let options = &plan.input.options;
    let l = match options.language {
        AuditLanguage::De => &DE,
        AuditLanguage::En => &EN,
    };
    let mut b = Builder {
        plan,
        options,
        l,
        blocks: Vec::new(),
    };
    b.head();
    b.blocks.push(Block::Section(l.summary.into()));
    let summary = match plan.summary.text.is_empty() {
        true => text(l.no_summary),
        false => b.resolved(&plan.summary.text),
    };
    b.blocks.push(Block::Paragraph(summary));
    if plan.summary.checked {
        b.blocks.push(Block::Note(l.checked.into()));
    }
    b.figures();
    b.blocks.push(Block::Section(l.actions.into()));
    let total = plan.input.total_issues;
    b.blocks.push(Block::Paragraph(match total {
        0 => text(l.no_actions),
        _ => vec![
            Inline::Text(l.shown.into()),
            b.number(plan.actions.len() as u64, "plan.actions"),
            Inline::Text(l.of.into()),
            b.number(total as u64, "plan.total_issues"),
            Inline::Text(l.issues_in_plan.into()),
        ],
    }));
    for (i, action) in plan.actions.iter().enumerate() {
        b.action(i + 1, action);
    }
    b.appendix();
    Document {
        language: options.language,
        title: l.title.into(),
        site: plan.input.site.clone(),
        blocks: b.blocks,
    }
}
