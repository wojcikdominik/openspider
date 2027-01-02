//! Hilfen der unabhängigen Abnahme M4-L01 (interne Linkvorschläge; 08 AI-090 bis AI-093).
//!
//! Website, App und Vektoren wie in `acceptance_e_support`: Das erste Kennwort eines Seitentexts bestimmt den Vektor. Ein
//! eigener Endpunkt auf dem Testserver liefert Embeddings (Modell `e`) und Antworten der Aufgabe `link-anchor` (Modell `m`).
//! Gesteuert wird nur über Commands der App.
// acceptance: independent
#![allow(dead_code, clippy::disallowed_types, clippy::disallowed_methods)]

use std::collections::{BTreeMap, BTreeSet};

use os_ai::policy::ConsentKey;
use os_app::commands::ai_consent::consent_gate;
use os_app::dto::CmdError;
use os_model::config::{
    CustomBilling, ModelChoice, SegmentCondition, SegmentConfig, SegmentGroup, TaskModelConfig,
};
use os_model::{CrawlConfig, SegmentOp};
use os_testsite::{SiteOptions, TestSite};
use serde_json::{json, Value};

use super::e::{
    self, book, call, config, custom, outcome, settings, start, table, url, Bench, Page, Site, DIM,
};
use super::p01::{chat, model, Reply, Seen, Server};

pub const PROVIDER: &str = "custom:l01";
pub const EXPORT: &str = "AI Suggestions:AI Link Suggestions";

// ---------------------------------------------------------------------------------------------------------------
// Seiten und Vektoren

/// Seite mit Kennwort am Anfang des Texts; Title, Meta Description und H1 tragen eigene Marker. `body` ist HTML.
pub fn doc(path: &str, word: &str, body: &str) -> Page {
    let mut p = e::page(
        path,
        &format!("{word} Einleitung.</p><h1>Kopf {word}</h1><p>{body}"),
    );
    p.title = format!("Titel {word}");
    p.head = format!("<meta name=\"description\" content=\"Kurz {word}\">");
    p
}

/// Quelle, deren Text den Satz [`sentence`] enthält.
pub fn source(path: &str, word: &str) -> Page {
    doc(path, word, &sentence(word))
}

pub fn sentence(word: &str) -> String {
    format!("Im Text von {word} geht es um gute Zelte.")
}

/// Vektor mit dem Kosinus `cos` zur ersten Achse; `axis` (ab 1) trägt den Rest.
pub fn at_cos(cos: f64, axis: usize) -> Vec<f64> {
    let mut v = vec![0.0; DIM];
    v[0] = cos;
    v[axis] = (1.0 - cos * cos).max(0.0).sqrt();
    v
}

/// Alle Kennwörter mit demselben Vektor.
pub fn same(words: &[&str]) -> BTreeMap<String, Vec<f64>> {
    words
        .iter()
        .map(|w| (w.to_string(), at_cos(1.0, 1)))
        .collect()
}

pub fn segment(name: &str, path: &str) -> SegmentConfig {
    SegmentConfig {
        name: name.into(),
        color: "#336699".into(),
        groups: vec![SegmentGroup {
            conditions: vec![SegmentCondition {
                field: "Address".into(),
                op: SegmentOp::Contains,
                value: path.into(),
            }],
        }],
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Antworten des Modells

/// Eine Anfrage der Aufgabe `link-anchor`.
pub struct Ask {
    /// Alle Texte außer der Anweisung.
    pub input: String,
    /// Systemanweisung.
    pub system: String,
    /// Wie oft zu diesem Paar schon gefragt wurde.
    pub round: usize,
}

impl Ask {
    fn read(seen: &Seen) -> Self {
        let body = seen.json();
        let mut input = String::new();
        for m in body["messages"].as_array().into_iter().flatten() {
            if m["role"] == "system" {
                continue;
            }
            match &m["content"] {
                Value::String(s) => input.push_str(s),
                Value::Array(parts) => parts
                    .iter()
                    .filter_map(|p| p["text"].as_str())
                    .for_each(|t| input.push_str(t)),
                _ => {}
            }
            input.push('\n');
        }
        Self {
            input,
            system: seen.system(),
            round: 0,
        }
    }
    /// Ziel ist die Seite mit diesem Kennwort.
    pub fn to(&self, word: &str) -> bool {
        self.input.contains(&format!("Titel {word}"))
    }
    /// Quelle ist die Seite mit diesem Kennwort.
    pub fn from(&self, word: &str) -> bool {
        self.input.contains(&format!("{word} Einleitung."))
    }
    /// Kennwort der Quelle.
    pub fn source(&self) -> String {
        let end = self
            .input
            .find(" Einleitung.")
            .unwrap_or_else(|| panic!("Quelltext fehlt: {}", self.input));
        self.input[..end]
            .rsplit(|c: char| !c.is_ascii_alphanumeric())
            .next()
            .unwrap()
            .to_string()
    }
    /// Kennwort des Ziels.
    pub fn target(&self) -> String {
        let at = self
            .input
            .find("Titel ")
            .unwrap_or_else(|| panic!("Ziel-Title fehlt: {}", self.input));
        self.input[at + "Titel ".len()..]
            .chars()
            .take_while(char::is_ascii_alphanumeric)
            .collect()
    }
}

pub fn pick(sentence: &str, anchor: &str, fit: f64) -> Value {
    json!({"sentence": sentence, "anchor": anchor, "fit": fit, "abstain": false})
}

/// Gültige Antwort zu einer Seite aus [`source`].
pub fn good(ask: &Ask, fit: f64) -> Value {
    pick(&sentence(&ask.source()), "gute Zelte", fit)
}

// ---------------------------------------------------------------------------------------------------------------
// Aufbau

type Reaction = Box<dyn Fn(&Ask) -> String + Send + Sync>;

pub struct Setup {
    pub pages: Vec<Page>,
    /// Seiten, auf die nichts verlinkt; bekannt nur aus der Sitemap.
    pub orphans: Vec<Page>,
    pub vectors: BTreeMap<String, Vec<f64>>,
    /// Inhalt der `scenario.toml` (Weiterleitungen).
    pub scenario: String,
    pub billing: CustomBilling,
    /// Ausgabe-Tokens je Antwort.
    pub output_tokens: u64,
    pub embeddings: bool,
    pub consent: bool,
    pub config: Box<dyn FnOnce(&mut CrawlConfig)>,
    reaction: Reaction,
}

impl Setup {
    pub fn new(
        pages: Vec<Page>,
        vectors: BTreeMap<String, Vec<f64>>,
        reaction: impl Fn(&Ask) -> Value + Send + Sync + 'static,
    ) -> Self {
        Self::raw(pages, vectors, move |a| reaction(a).to_string())
    }

    /// Wie [`Setup::new`], mit frei gewähltem Antworttext.
    pub fn raw(
        pages: Vec<Page>,
        vectors: BTreeMap<String, Vec<f64>>,
        reaction: impl Fn(&Ask) -> String + Send + Sync + 'static,
    ) -> Self {
        Self {
            pages,
            orphans: Vec::new(),
            vectors,
            scenario: String::new(),
            billing: CustomBilling::Free,
            output_tokens: 200,
            embeddings: true,
            consent: true,
            config: Box::new(|_| {}),
            reaction: Box::new(reaction),
        }
    }

    pub fn config(mut self, change: impl FnOnce(&mut CrawlConfig) + 'static) -> Self {
        self.config = Box::new(change);
        self
    }

    /// Crawl, Embeddings und Crawl-Analyse sind fertig, noch kein Vorschlag.
    pub async fn ready(self) -> World {
        let site = site(&self.pages, &self.orphans, &self.scenario).await;
        let (vectors, reaction, output) = (book(self.vectors), self.reaction, self.output_tokens);
        let rounds = std::sync::Mutex::new(BTreeMap::<(String, String), usize>::new());
        let server = Server::start(move |seen, _| {
            if !is_chat(seen) {
                return e::answer(&vectors, seen);
            }
            let mut ask = Ask::read(seen);
            {
                let mut rounds = rounds.lock().unwrap();
                let n = rounds.entry((ask.source(), ask.target())).or_default();
                ask.round = *n;
                *n += 1;
            }
            let mut body = chat(&reaction(&ask));
            body["usage"] = super::p01::usage(1_000, output);
            Reply::json(200, body)
        })
        .await;
        let endpoint = {
            let mut c = custom("l01", &server);
            c.models.push(model("m", Some(self.billing)));
            c
        };
        let bench = start(&settings(|s| s.ai_app.custom_endpoints.push(endpoint)), &[]);
        let mut cfg = config(&site);
        e::choose(&mut cfg, PROVIDER, "e");
        cfg.embeddings.enabled = self.embeddings;
        cfg.ai.tasks.insert(
            "link-anchor".into(),
            TaskModelConfig {
                model: Some(ModelChoice {
                    provider: PROVIDER.into(),
                    model: "m".into(),
                    endpoint: "chat-completions".into(),
                }),
                ..TaskModelConfig::default()
            },
        );
        cfg.segments.list = vec![segment("Ziele", "/ziel")];
        if !self.orphans.is_empty() {
            cfg.sitemaps.crawl_linked = true;
            cfg.sitemaps.urls = vec![url("/sitemap.xml")];
        }
        (self.config)(&mut cfg);
        bench.crawl(&cfg).await;
        let world = World {
            server,
            site,
            bench,
        };
        if self.embeddings {
            world.bench.grant(PROVIDER);
            world.bench.run().await;
        }
        world.analyse().await;
        if self.consent {
            world.grant();
        }
        world
    }
}

/// Wie `Site::new`, zusätzlich mit Weiterleitungen und Orphans. Die Startseite verlinkt alle Seiten außer den Orphans.
async fn site(pages: &[Page], orphans: &[Page], scenario: &str) -> Site {
    let dir = tempfile::tempdir().unwrap();
    let host = dir.path().join("hosts/e.test");
    std::fs::create_dir_all(&host).unwrap();
    std::fs::write(
        dir.path().join("index.html"),
        "<!doctype html><title>Wurzel</title>\n",
    )
    .unwrap();
    if !scenario.is_empty() {
        std::fs::write(dir.path().join("scenario.toml"), scenario).unwrap();
    }
    let links: String = pages
        .iter()
        .map(|p| format!("<a href=\"{}\">x</a> ", p.path))
        .collect();
    std::fs::write(
        host.join("index.html"),
        format!("<!doctype html><html><head><title>Start</title></head><body><nav>{links}</nav></body></html>"),
    )
    .unwrap();
    let urls: String = orphans
        .iter()
        .map(|p| format!("<url><loc>{}</loc></url>", url(&p.path)))
        .collect();
    std::fs::write(
        host.join("sitemap.xml"),
        format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?><urlset xmlns=\"http://www.sitemaps.org/schemas/sitemap/0.9\">{urls}</urlset>"),
    )
    .unwrap();
    let site = TestSite::start_dir_with(
        dir.path(),
        SiteOptions {
            port: 0,
            log_requests: true,
        },
    )
    .await
    .expect("Website startet");
    let out = Site { dir, site };
    pages.iter().chain(orphans).for_each(|p| out.write(p));
    out
}

pub fn is_chat(seen: &Seen) -> bool {
    seen.method == "POST" && seen.target.contains("/chat/completions")
}

// ---------------------------------------------------------------------------------------------------------------
// Ablauf

pub struct World {
    pub server: Server,
    pub site: Site,
    pub bench: Bench,
}

/// Paar als (Quelle, Ziel), nur Pfade.
pub type Pair = (String, String);

pub fn pair(from: &str, to: &str) -> Pair {
    (from.into(), to.into())
}

fn path_of(v: &Value) -> String {
    let address = v.as_str().unwrap();
    address.strip_prefix(e::HOST).unwrap_or(address).to_string()
}

/// (Quelle, Ziel) einer Zeile.
pub fn pair_of(row: &Value) -> Pair {
    (
        path_of(&row["sourceAddress"]),
        path_of(&row["targetAddress"]),
    )
}

impl World {
    /// Vollständige Crawl-Analyse (Link Score, Orphans).
    pub async fn analyse(&self) {
        outcome(&self.bench.app, "analysis.start", json!({"steps": null}))
            .await
            .unwrap_or_else(|e| panic!("analysis.start: {e:?}"));
    }

    /// Einwilligung für die Felder der Aufgabe.
    pub fn grant(&self) {
        let origin = format!("http://{}", self.server.addr);
        let key = ConsentKey::new(PROVIDER, "link-anchor", os_ai::tasks::links::run::fields())
            .with_origin(Some(origin));
        consent_gate(&self.bench.app)
            .unwrap()
            .grant(key, 1_764_000_000_000, None)
            .unwrap();
    }

    /// Anfragen der Aufgabe `link-anchor`.
    pub fn asks(&self) -> Vec<Ask> {
        self.server
            .seen()
            .iter()
            .filter(|s| is_chat(s))
            .map(Ask::read)
            .collect()
    }

    /// Gefragte Paare als Kennwörter (Quelle, Ziel).
    pub fn asked(&self) -> BTreeSet<Pair> {
        self.asks()
            .iter()
            .map(|a| (a.source(), a.target()))
            .collect()
    }

    /// Plant und startet einen Lauf; `extra` überschreibt Einstellungen. Ohne Angabe sind die Seiten unter `/ziel` die Ziele.
    pub async fn try_run(&self, extra: Value) -> Result<Value, CmdError> {
        let mut plan = json!({"segment": "Ziele"});
        for (k, v) in extra.as_object().unwrap() {
            plan[k] = v.clone();
        }
        e::try_call(&self.bench.app, "ai.linksPlan", plan).await?;
        self.start("open").await
    }

    /// Lauf mit den Einstellungen des letzten Laufs.
    pub async fn start(&self, selection: &str) -> Result<Value, CmdError> {
        outcome(
            &self.bench.app,
            "ai.linksRun",
            json!({"tasks": ["link-anchor"], "selection": selection, "confirmed": true}),
        )
        .await
    }

    pub async fn run(&self, extra: Value) -> Value {
        let r = self
            .try_run(extra)
            .await
            .unwrap_or_else(|e| panic!("ai.linksRun: {e:?}"));
        println!("Lauf: {r}");
        assert_eq!(r["commitErrors"], json!([]), "{r}");
        r
    }

    /// Zeilen eines Filters; `null` = Standardansicht.
    pub async fn list(&self, filter: Value, group: &str) -> Value {
        call(
            &self.bench.app,
            "ai.linksList",
            json!({"filter": filter, "group": group, "search": "", "offset": 0, "limit": 500}),
        )
        .await
    }

    pub async fn rows(&self) -> Vec<Value> {
        self.filtered(Value::Null).await
    }

    pub async fn filtered(&self, filter: Value) -> Vec<Value> {
        self.list(filter, "target").await["rows"]
            .as_array()
            .unwrap()
            .clone()
    }

    pub async fn pairs(&self) -> BTreeSet<Pair> {
        self.rows().await.iter().map(pair_of).collect()
    }

    pub async fn review(&self, ids: &[i64], decision: &str) -> Value {
        call(
            &self.bench.app,
            "ai.linksReview",
            json!({"ids": ids, "decision": decision}),
        )
        .await
    }

    pub async fn limits(&self, min_fit: f64, per_target: u64, per_source: u64) {
        call(
            &self.bench.app,
            "ai.linksSet",
            json!({"minFit": min_fit, "maxPerTarget": per_target, "maxPerSource": per_source}),
        )
        .await;
    }

    /// Exportdatei als CSV-Text.
    pub async fn csv(&self) -> String {
        let dir = tempfile::tempdir().unwrap();
        let r = self
            .bench
            .try_bulk(EXPORT, dir.path(), "csv")
            .await
            .unwrap_or_else(|e| panic!("{EXPORT}: {e:?}"));
        std::fs::read_to_string(r["path"].as_str().unwrap()).unwrap()
    }

    pub async fn export(&self) -> (Vec<String>, Vec<Vec<String>>) {
        table(&self.csv().await)
    }

    /// Eine Zahl aus der Crawl-Datei.
    pub fn count(&self, sql: &str) -> i64 {
        self.bench
            .file()
            .conn()
            .query_row(sql, [], |r| r.get(0))
            .unwrap_or_else(|e| panic!("{sql}: {e}"))
    }
}
