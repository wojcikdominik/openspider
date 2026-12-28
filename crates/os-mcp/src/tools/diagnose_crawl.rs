//! Werkzeug `diagnose_crawl` (AGENT-022): die wichtigsten Ursachen von Crawl-Problemen mit Belegen und Abhilfen.
//!
//! Dünne Hülle um [`os_analyze::diagnose`]. In der Zusammenfassung stehen nur Zahlen, feste Kennungen und eigene Texte;
//! URLs, Hosts und Abfragen, die einen Host enthalten, stehen im Untrusted-Block (AGENT-004).

use os_analyze::diagnose::{self, texts, DiagnoseError, Diagnosis, Finding, Options};
use os_analyze::issues::Lang;
use os_analyze::tabs;
use os_model::CrawlState;
use serde_json::{json, Map, Value as Json};

use super::common::{lang_arg, object, open_crawl, opt_str, reject_unknown, view_error};
use crate::server::render_output;
use crate::tool::{Tool, ToolClass, ToolContext, ToolError, ToolOutput};

/// Name des Werkzeugs.
pub const NAME: &str = "diagnose_crawl";

/// Höchstzahl der Zeichen einer Antwort mit Standardwerten; mit mehr Befunden wächst sie anteilig.
pub const MAX_CHARS: usize = 8_000;

/// Das Werkzeug `diagnose_crawl`.
pub struct DiagnoseCrawl;

impl Tool for DiagnoseCrawl {
    fn name(&self) -> &'static str {
        NAME
    }

    fn class(&self) -> ToolClass {
        ToolClass::Read
    }

    fn description(&self) -> &'static str {
        "Explains why a crawl is incomplete or has errors: the main causes (start URL failed, robots.txt \
         blocks, connection errors, timeouts, hosts with many errors, throttling, denied access, redirect \
         chains, rendering errors, blocked resources, limits, excluded targets), sorted by severity, with \
         numbers, an explanation and suggestions that name the setting. Reads only the crawl file; also works \
         while the crawl is running (numbers are then preliminary). Per finding, metrics.urls is the number \
         of affected URLs and query names the tab and filter for query_urls (total = rows of that filter) or \
         a report (export_kind = kind of the export tool). If the filter also contains other URLs, exact is false and sql (for sql_query) returns \
         exactly the affected URLs. Up to 3 example URLs and hosts per finding are in the marked data block. \
         host restricts everything to one host; then pass query_search from the data block as search to \
         query_urls. max_findings 1 to 20 (default 8); omitted counts the findings left out. lang selects the \
         text language (de or en, default en)."
    }

    fn input_schema(&self) -> Json {
        json!({
            "type": "object",
            "properties": {
                "crawl_id": {"type": "string", "description": "ID from list_crawls"},
                "host": {"type": "string", "description": "Only this host, e.g. www.example.com"},
                "max_findings": {"type": "integer", "minimum": 1, "maximum": diagnose::MAX_FINDINGS,
                                 "default": diagnose::DEFAULT_FINDINGS},
                "lang": {"type": "string", "enum": ["de", "en"], "default": "en"}
            },
            "required": ["crawl_id"],
            "additionalProperties": false
        })
    }

    fn call(&self, ctx: &ToolContext, args: Json) -> Result<ToolOutput, ToolError> {
        reject_unknown(&args, &["crawl_id", "host", "max_findings", "lang"])?;
        let max_findings = max_findings(&args)?;
        let lang = lang_arg(&args)?;
        let host = opt_str(&args, "host")?.map(str::to_string);
        let crawl = open_crawl(ctx, &args)?;
        let id = crawl.id.to_string();
        let state = super::crawl::live_state(ctx, &id, &crawl.file)?;
        // Dieselben Tabs wie `query_urls`, damit jede genannte Ansicht dort gilt.
        let tab_defs =
            tabs::configured_for_switch(&crawl.cfg, Some(&crawl.file), (ctx.ai_preview)().is_on());
        let options = Options { host, max_findings };
        let mut diagnosis = diagnose::run(&tab_defs, &crawl.file, &crawl.cfg, &options)
            .map_err(|e| diagnose_error(e, options.host.as_deref()))?;

        let limit = MAX_CHARS
            .max(MAX_CHARS * max_findings / diagnose::DEFAULT_FINDINGS)
            .min(ctx.max_chars);
        let mut shortened = false;
        loop {
            let out = output(&id, state, lang, &diagnosis, shortened);
            if chars(&out) <= limit || !drop_longest(&mut diagnosis) {
                return Ok(out);
            }
            shortened = true;
        }
    }
}

fn max_findings(args: &Json) -> Result<usize, ToolError> {
    match args.get("max_findings") {
        None | Some(Json::Null) => Ok(diagnose::DEFAULT_FINDINGS),
        Some(v) => v
            .as_u64()
            .and_then(|n| usize::try_from(n).ok())
            .filter(|n| (1..=diagnose::MAX_FINDINGS).contains(n))
            .ok_or_else(|| {
                ToolError::InvalidArguments(format!(
                    "max_findings muss eine ganze Zahl von 1 bis {} sein (war {v})",
                    diagnose::MAX_FINDINGS
                ))
            }),
    }
}

fn diagnose_error(e: DiagnoseError, host: Option<&str>) -> ToolError {
    match e {
        DiagnoseError::View(e) => view_error(e),
        DiagnoseError::UnknownHost { known, total } if total == 0 => {
            ToolError::InvalidArguments(format!(
                "Unbekannter Host \"{}\". Der Crawl enthält noch keine Hosts.{}",
                host.unwrap_or_default(),
                known.concat()
            ))
        }
        DiagnoseError::UnknownHost { known, total } => {
            let more = match total - known.len() {
                0 => String::new(),
                n => format!(" und {n} weitere"),
            };
            ToolError::InvalidArguments(format!(
                "Unbekannter Host \"{}\". Hosts des Crawls: {}{more}.",
                host.unwrap_or_default(),
                known.join(", ")
            ))
        }
    }
}

fn output(id: &str, state: CrawlState, lang: Lang, d: &Diagnosis, shortened: bool) -> ToolOutput {
    let mut notes = Vec::new();
    if state == CrawlState::Running {
        notes.push(texts::note("preliminary", lang));
    }
    if d.no_data() {
        notes.push(texts::note("no_data", lang));
    } else if d.findings.is_empty() {
        notes.push(texts::note("no_findings", lang));
    }
    let mut summary = vec![
        ("crawl_id", json!(id)),
        ("state", json!(state.as_str())),
        (
            "summary",
            json!({
                "urls_crawled": d.urls_crawled,
                "urls_failed": d.urls_failed,
                "duration_s": d.duration_s,
                "end_reason": d.end_reason.map(|r| r.as_str()),
                "completeness": completeness(d),
            }),
        ),
        (
            "findings",
            Json::Array(d.findings.iter().map(|f| finding(f, lang)).collect()),
        ),
        ("omitted", json!(d.omitted)),
    ];
    if !notes.is_empty() {
        summary.push(("notes", json!(notes)));
    }
    if shortened {
        summary.push(("examples_shortened", json!(true)));
    }
    let data: Vec<Json> = d.findings.iter().filter_map(untrusted).collect();
    let mut block = Map::new();
    if let Some(search) = &d.search {
        block.insert("query_search".into(), json!(search));
    }
    if !data.is_empty() {
        block.insert("findings".into(), Json::Array(data));
    }
    ToolOutput {
        summary: object(summary),
        untrusted: (!block.is_empty()).then_some(Json::Object(block)),
        total: None,
        next_cursor: None,
    }
}

/// Zähler aus CRAWL-154, nur die von 0 verschiedenen.
fn completeness(d: &Diagnosis) -> Json {
    let mut out = Map::new();
    out.insert("restricted".into(), json!(d.restrictions.restricted()));
    for (key, value) in d.restrictions.entries() {
        if let Some(n) = value.and_then(|v| v.parse::<u64>().ok()) {
            if n > 0 && key != "restricted" {
                out.insert(key.into(), json!(n));
            }
        }
    }
    Json::Object(out)
}

/// Enthält die Abfrage Hosts aus dem Crawl, gehört sie in den Untrusted-Block.
fn sql_names_hosts(sql: &str) -> bool {
    sql.contains("u.origin IN")
}

fn finding(f: &Finding, lang: Lang) -> Json {
    let texts = texts::code(f.code);
    let head = texts.headline(lang);
    let mut metrics = Map::new();
    metrics.insert("urls".into(), json!(f.urls));
    metrics.insert("share_percent".into(), json!(f.share));
    metrics.insert("hosts".into(), json!(f.host_count));
    for (key, n) in &f.details {
        match *key {
            "ended_by_url_limit" => metrics.insert((*key).into(), json!(*n > 0)),
            _ => metrics.insert((*key).into(), json!(n)),
        };
    }
    if let Some(reason) = &f.reason {
        metrics.insert("reason".into(), json!(reason));
    }
    if f.code == diagnose::Code::Throttled {
        // Die Dauer steht nicht in der Crawl-Datei; das sagt auch die Erklärung.
        metrics.insert("throttled_s".into(), Json::Null);
    }
    let mut query = Map::new();
    let mut views = f
        .queries
        .iter()
        .map(|q| json!({"tab": q.tab, "filter": q.filter, "total": q.total}));
    if let Some(Json::Object(first)) = views.next() {
        query = first;
    }
    let more: Vec<Json> = views.collect();
    if !more.is_empty() {
        query.insert("more".into(), Json::Array(more));
    }
    if let Some(report) = f.report {
        query.insert("report".into(), json!(report));
        // `export` führt „Queued URLs“ als Bulk-Export, „Crawl Overview“ als Report.
        let kind = if report == "Queued URLs" {
            "bulk"
        } else {
            "report"
        };
        query.insert("export_kind".into(), json!(kind));
    }
    query.insert("exact".into(), json!(f.sql.is_none()));
    if let Some(sql) = f.sql.as_deref().filter(|s| !sql_names_hosts(s)) {
        query.insert("sql".into(), json!(sql));
    }
    let suggestions: Vec<Json> = texts
        .suggestions
        .iter()
        .map(|s| match &s.setting {
            Some(key) => json!({"text": s.text(lang), "setting": key}),
            None => json!({"text": s.text(lang)}),
        })
        .collect();
    json!({
        "code": f.code.as_str(),
        "severity": f.severity.as_str(),
        "title": head.title,
        "metrics": metrics,
        "examples": f.examples.len(),
        "query": query,
        "explanation": head.explanation,
        "suggestions": suggestions,
    })
}

fn untrusted(f: &Finding) -> Option<Json> {
    let mut out = Map::new();
    if !f.hosts.is_empty() {
        let hosts: Vec<Json> = f
            .hosts
            .iter()
            .map(|h| json!({"host": h.host, "urls": h.urls}))
            .collect();
        out.insert("hosts".into(), json!(hosts));
    }
    if !f.examples.is_empty() {
        out.insert("examples".into(), json!(f.examples));
    }
    if let Some(sql) = f.sql.as_deref().filter(|s| sql_names_hosts(s)) {
        out.insert("sql".into(), json!(sql));
    }
    if out.is_empty() {
        return None;
    }
    out.insert("code".into(), json!(f.code.as_str()));
    Some(Json::Object(out))
}

/// Zeichen der fertigen Antwort samt Rahmen des Untrusted-Blocks.
fn chars(out: &ToolOutput) -> usize {
    let copy = ToolOutput {
        summary: out.summary.clone(),
        untrusted: out.untrusted.clone(),
        total: out.total,
        next_cursor: out.next_cursor.clone(),
    };
    render_output(copy, usize::MAX, false)
        .content
        .iter()
        .filter_map(|c| c.as_text())
        .map(|t| t.text.chars().count())
        .sum()
}

/// Entfernt die längste Beispiel-URL, danach die längste Abfrage bzw. die Hosts mit Namen; `false`, wenn nichts mehr da ist.
fn drop_longest(d: &mut Diagnosis) -> bool {
    let longest = d
        .findings
        .iter()
        .enumerate()
        .flat_map(|(i, f)| {
            f.examples
                .iter()
                .enumerate()
                .map(move |(j, e)| (e.len(), i, j))
        })
        .max();
    if let Some((_, i, j)) = longest {
        d.findings[i].examples.remove(j);
        return true;
    }
    // Ohne `sql` darf eine ungenaue Ansicht nicht als genau gelten: lieber einen Befund auslassen und mitzählen.
    if d.findings.len() > 1 {
        d.findings.pop();
        d.omitted += 1;
        return true;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    // spec: AGENT-022
    #[test]
    fn max_findings_accepts_1_to_20_and_names_the_range_otherwise() {
        assert_eq!(max_findings(&json!({})).unwrap(), 8);
        assert_eq!(max_findings(&json!({"max_findings": 1})).unwrap(), 1);
        assert_eq!(max_findings(&json!({"max_findings": 20})).unwrap(), 20);
        for bad in [json!(0), json!(21), json!(-1), json!(2.5), json!("8")] {
            let ToolError::InvalidArguments(msg) =
                max_findings(&json!({"max_findings": bad})).unwrap_err()
            else {
                panic!("falscher Fehlertyp");
            };
            assert!(msg.contains("1 bis 20"), "{msg}");
        }
    }
}
