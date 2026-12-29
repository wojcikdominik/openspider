//! Hilfen der unabhängigen Abnahme AGENT-022: baut Crawl-Dateien mit genau bekannten Zeilen, ruft `diagnose_crawl` auf und
//! prüft die Rundreise jedes Befunds über `query_urls`, `sql_query` und `export`. Eigenes Testziel ohne Tests.
// acceptance: independent
#![allow(dead_code, unused_imports)]

#[path = "tools_support.rs"]
pub mod base;

use std::collections::BTreeSet;
use std::path::PathBuf;

use os_mcp::{ToolContext, ToolError, ToolOutput};
use os_model::time::{IdSource, SeededIds};
use os_model::{CrawlConfig, CrawlMode, RenderingMode, Timestamp};
use os_store::{CrawlFile, CrawlInit, OpenMode, StorageProfile};
use serde_json::{json, Value};

pub use base::{Client, Reply, Stored, Table, World};

pub const HOST: &str = "www.diag.test";

/// Die 13 Codes des Befundkatalogs.
pub const CODES: [&str; 13] = [
    "start_url_failed",
    "robots_blocked",
    "robots_unreachable",
    "connection_errors",
    "timeouts",
    "host_error_rate",
    "throttled",
    "auth_required",
    "redirect_chains",
    "render_failures",
    "blocked_resources",
    "limit_reached",
    "scope_excluded",
];

/// Zustand einer URL in der Crawl-Datei.
#[derive(Debug, Clone, Copy)]
pub enum Kind {
    Ok,
    Code(u16),
    Refused,
    ConnectionError,
    Dns,
    ConnectTimeout,
    ResponseTimeout,
    Tls,
    Robots,
    /// Gesperrt, weil die robots.txt des Hosts nicht erreichbar war (CRAWL-100).
    RobotsUnreachable,
    /// Entdeckt, aber aus diesem Grund nicht abgerufen.
    Skipped(&'static str),
    Queued,
}

/// Inhalt einer Crawl-Datei.
pub struct Site {
    sql: String,
    next: i64,
    internal: usize,
    pub cfg: CrawlConfig,
    pub start: Option<String>,
    pub state: &'static str,
    pub end_reason: &'static str,
}

impl Default for Site {
    fn default() -> Self {
        Site::new()
    }
}

pub fn quoted(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

impl Site {
    /// Crawl mit der Startseite `http://www.diag.test/` im Zustand `start`.
    pub fn starting(start: Kind) -> Site {
        let mut site = Site::empty();
        let url = format!("http://{HOST}/");
        site.start = Some(url.clone());
        site.add(&url, start);
        site
    }

    pub fn new() -> Site {
        Site::starting(Kind::Ok)
    }

    /// Ohne URLs und ohne Start-URL.
    pub fn empty() -> Site {
        Site {
            sql: String::new(),
            next: 1,
            internal: 0,
            cfg: CrawlConfig::default(),
            start: None,
            state: "Completed",
            end_reason: "queue_empty",
        }
    }

    pub fn sql(&mut self, sql: &str) {
        self.sql.push_str(sql);
        self.sql.push_str(";\n");
    }

    pub fn add(&mut self, url: &str, kind: Kind) -> i64 {
        self.internal += 1;
        self.row(url, kind, true)
    }

    pub fn external(&mut self, url: &str, kind: Kind) -> i64 {
        self.row(url, kind, false)
    }

    /// `n` URLs `http://<host>/<prefix>/<i>`.
    pub fn many(&mut self, n: usize, host: &str, prefix: &str, kind: Kind) -> Vec<i64> {
        (0..n)
            .map(|i| self.add(&format!("http://{host}/{prefix}/{i}"), kind))
            .collect()
    }

    /// Füllt mit fehlerfreien Seiten auf, bis der Crawl `total` interne URLs hat.
    pub fn fill(&mut self, total: usize) {
        assert!(self.internal <= total, "{} > {total}", self.internal);
        self.many(total - self.internal, HOST, "ok", Kind::Ok);
    }

    fn row(&mut self, url: &str, kind: Kind, internal: bool) -> i64 {
        let id = self.next;
        self.next += 1;
        let (scheme, rest) = url.split_once("://").expect("absolute URL");
        let authority = rest.split(['/', '?']).next().unwrap();
        let none = |reason: &'static str, text: &'static str| (0, text, Some(reason));
        let (code, status, reason) = match kind {
            Kind::Ok => (200, "OK", None),
            Kind::Code(c) => (c, "Status", None),
            Kind::Refused => none("connection_refused", "Connection Refused"),
            Kind::ConnectionError => none("connection_error", "Connection Error"),
            Kind::Dns => none("dns_lookup_failed", "DNS Lookup Failed"),
            Kind::ConnectTimeout => none("connection_timeout", "Connection Timeout"),
            Kind::ResponseTimeout => none("response_timeout", "Connection Timeout"),
            Kind::Tls => none("tls_error", "TLS Error"),
            Kind::Robots => none("blocked_by_robots", "Blocked by Robots.txt"),
            Kind::RobotsUnreachable => none(
                "blocked_by_robots_unreachable",
                "Blocked by Robots.txt (robots.txt unreachable)",
            ),
            Kind::Skipped(_) | Kind::Queued => (0, "", None),
        };
        let (state, skipped) = match kind {
            Kind::Skipped(r) => ("discovered", quoted(r)),
            Kind::Queued => ("queued", "NULL".into()),
            _ => ("done", "NULL".into()),
        };
        let fetched = state == "done";
        let blocked = matches!(kind, Kind::Robots | Kind::RobotsUnreachable);
        let html = code == 200;
        let or_null = |on: bool, v: String| if on { v } else { "NULL".to_string() };
        self.sql(&format!(
            "INSERT INTO urls (id,url,address,origin,is_internal,in_tables,state,not_crawled_reason,discovered_via,\
             crawl_depth,folder_depth,url_length,crawl_timestamp,status_code,status,no_response_reason,content_type,\
             content_class,robots_blocked) VALUES ({id},{u},{u},{o},{i},{t},'{state}',{skipped},'link',{d},1,{len},{ts},{c},\
             {s},{r},{ct},{cc},{b})",
            u = quoted(url),
            o = quoted(&format!("{scheme}://{authority}")),
            i = u8::from(internal),
            t = u8::from(!matches!(kind, Kind::Skipped(_))),
            d = u8::from(id > 1),
            len = url.chars().count(),
            ts = or_null(fetched, "'2026-01-01T00:00:01.000Z'".into()),
            c = or_null(fetched, code.to_string()),
            s = or_null(fetched, quoted(status)),
            r = reason.map_or("NULL".to_string(), quoted),
            ct = or_null(html, "'text/html; charset=utf-8'".into()),
            cc = if html { "'HTML'" } else { "'Unknown'" },
            b = u8::from(blocked),
        ));
        if matches!(kind, Kind::Queued) {
            self.sql(&format!(
                "INSERT INTO queue (url_id,seq,depth) VALUES ({id},{id},1)"
            ));
        }
        id
    }

    /// Weiterleitung `from` → `to` (beide schon angelegt).
    pub fn redirect(&mut self, from: i64, to: i64) {
        self.sql(&format!(
            "UPDATE urls SET status_code = 301, status = 'Moved Permanently', content_type = NULL, content_class = 'Unknown', \
             redirect_type = 'http', redirect_target_id = {to}, redirect_url = (SELECT url FROM urls WHERE id = {to}) \
             WHERE id = {from}"
        ));
    }

    /// Kette mit zwei Weiterleitungen; angelegt werden drei URLs.
    pub fn chain(&mut self, host: &str, name: &str) {
        let ids: Vec<i64> = ["a", "b", "ziel"]
            .iter()
            .map(|p| self.add(&format!("http://{host}/{name}/{p}"), Kind::Ok))
            .collect();
        self.redirect(ids[0], ids[1]);
        self.redirect(ids[1], ids[2]);
    }

    /// Schleife über die genannten URLs (eine URL: leitet auf sich selbst weiter).
    pub fn cycle(&mut self, ids: &[i64]) {
        for (i, id) in ids.iter().enumerate() {
            self.redirect(*id, ids[(i + 1) % ids.len()]);
            self.sql(&format!(
                "INSERT INTO url_flags (url_id,flag) VALUES ({id},'redirect_loop')"
            ));
        }
    }

    pub fn rendering(&mut self) {
        self.cfg.rendering.mode = RenderingMode::JavaScript;
    }

    /// Ergebnis des Renderings einer Seite (`ok`, `failed`, `timeout` = `load` nie ausgelöst, `crashed`).
    pub fn rendered(&mut self, id: i64, status: &str) {
        self.rendering();
        self.sql(&render_sql(id, status));
    }

    pub fn wait_limit(&mut self, id: i64) {
        self.rendered(id, "ok");
        self.sql(&format!(
            "INSERT INTO url_ext (url_id,key,v_text) VALUES ({id},'render.wait_result','Max Reached')"
        ));
    }

    pub fn blocked_resource(&mut self, id: i64, reason: &str) {
        self.rendered(id, "ok");
        self.sql(&format!(
            "INSERT INTO render_blocked (url_id,position,url,reason) VALUES ({id},0,'http://{HOST}/gesperrt/app.js','{reason}')"
        ));
    }

    pub fn robots_file(&mut self, origin: &str, status: &str, code: u16) {
        self.sql(&format!(
            "INSERT INTO robots_files (origin,robots_url,fetch_status,status_code,attempts) \
             VALUES ({},{},'{status}',{code},3)",
            quoted(origin),
            quoted(&format!("{origin}/robots.txt")),
        ));
    }

    /// Ereignis nach CRAWL-149.
    pub fn host_paused(&mut self, host: &str) {
        self.sql(&format!(
            "INSERT INTO crawl_events (at,kind,code,message) VALUES ('2026-01-01T00:01:00.000Z','warn','host_paused',{})",
            quoted(&format!("Host {host}: antwortet seit 60 s nicht, pausiert; 7 URLs zurückgestellt"))
        ));
    }
}

pub fn render_sql(id: i64, status: &str) -> String {
    let set = if status == "ok" {
        String::new()
    } else {
        format!("UPDATE urls SET status = 'Rendering fehlgeschlagen' WHERE id = {id};")
    };
    format!("INSERT INTO render_pages (url_id,status) VALUES ({id},'{status}');{set}")
}

/// Crawl-Ordner, Exportordner und Werkzeugkontext (SQL im echten Hilfsprozess).
pub struct Env {
    pub world: World,
    home: tempfile::TempDir,
    pub ctx: ToolContext,
}

impl Default for Env {
    fn default() -> Self {
        Env::new()
    }
}

impl Env {
    pub fn new() -> Env {
        Env::over(World::new())
    }

    pub fn over(world: World) -> Env {
        let home = tempfile::tempdir().unwrap();
        let mut settings = os_model::settings::AppSettings::default();
        settings.export.directory = Some(home.path().to_string_lossy().into_owned());
        settings.save(home.path()).unwrap();
        let mut ctx = ToolContext::new(world.dir.path().into()).with_sql_worker(
            env!("CARGO_BIN_EXE_openspider-mcp").into(),
            vec!["--sql-worker".into()],
        );
        ctx.settings_dir = home.path().into();
        Env { world, home, ctx }
    }

    pub fn path(&self, id: &str) -> PathBuf {
        self.world.dir.path().join(format!("{id}.ospider"))
    }

    /// Schreibt die Crawl-Datei; `seed` bestimmt die Kennung.
    pub fn write(&self, site: Site, seed: u64) -> String {
        let created = Timestamp::from_db("2026-01-01T00:00:00.000Z").unwrap();
        let crawl_id = SeededIds::new(seed).new_crawl_id(created);
        let id = crawl_id.to_string();
        let mode = if site.start.is_some() {
            CrawlMode::Spider
        } else {
            CrawlMode::List
        };
        let mut config = site.cfg;
        config.mode = mode;
        let init = CrawlInit {
            crawl_id,
            mode,
            start_url: site.start,
            list_source: None,
            project: "Abnahme".into(),
            name: "Diagnose".into(),
            config,
            created_at: created,
        };
        let file = CrawlFile::create(&self.path(&id), &init, StorageProfile::Balanced).unwrap();
        file.conn()
            .execute_batch(&format!("BEGIN;\n{}COMMIT;", site.sql))
            .unwrap();
        file.set_meta("started_at", "2026-01-01T00:00:00.000Z")
            .unwrap();
        if site.state == "Completed" {
            file.set_meta("ended_at", "2026-01-01T00:02:05.000Z")
                .unwrap();
            file.set_meta("end_reason", site.end_reason).unwrap();
        } else {
            file.set_meta("heartbeat_at", &Timestamp::now_utc().to_db())
                .unwrap();
        }
        file.set_meta("state", site.state).unwrap();
        file.checkpoint_and_truncate().unwrap();
        id
    }

    pub fn call(&self, name: &str, args: Value) -> Result<ToolOutput, ToolError> {
        os_mcp::tools::all()
            .iter()
            .find(|t| t.name() == name)
            .unwrap_or_else(|| panic!("Werkzeug {name} fehlt"))
            .call(&self.ctx, args)
    }

    pub fn diagnose(&self, id: &str, extra: Value) -> Diag {
        let out = self
            .call("diagnose_crawl", with(json!({"crawl_id": id}), extra))
            .unwrap_or_else(|e| panic!("diagnose_crawl: {e}"));
        Diag {
            summary: out.summary,
            data: out.untrusted.unwrap_or(Value::Null),
        }
    }

    /// Alle Befunde.
    pub fn all(&self, id: &str) -> Diag {
        self.diagnose(id, json!({"max_findings": 20}))
    }

    fn view(&self, id: &str, view: &Value, search: Option<&Value>) -> (u64, BTreeSet<String>) {
        let mut args = json!({"crawl_id": id, "tab": view["tab"], "filter": view["filter"], "columns": ["Address"], "limit": 500});
        if let Some(s) = search {
            args["search"] = s.clone();
        }
        let out = self
            .call("query_urls", args)
            .unwrap_or_else(|e| panic!("query_urls {view}: {e}"));
        let total = out.total.expect("total");
        (total, cells(&out))
    }

    /// Rundreise (Kriterium 2 und erste Klarstellung): Zahlen der Antwort gegen `query_urls`, `sql_query` und `export`.
    pub fn check(&self, id: &str, diag: &Diag, host: bool) {
        let search = diag.data.get("query_search");
        assert_eq!(
            search.is_some(),
            host,
            "query_search nur mit host: {}",
            diag.data
        );
        for f in diag.findings() {
            let code = f["code"].as_str().unwrap();
            let query = &f["query"];
            let urls = f["metrics"]["urls"].as_u64().expect("metrics.urls");
            let exact = query["exact"].as_bool().expect("query.exact");
            let data = diag.data_of(code);
            assert!(
                query["tab"].is_string() || query["report"].is_string(),
                "{code}: weder Tab noch Report: {query}"
            );
            let mut affected = BTreeSet::new();
            if query["tab"].is_string() {
                let (total, rows) = self.view(id, query, search);
                let mut sum = total;
                assert_eq!(
                    query["total"],
                    json!(total),
                    "{code}: query.total gegen query_urls {query}"
                );
                for more in query["more"].as_array().into_iter().flatten() {
                    let (n, extra) = self.view(id, more, search);
                    assert_eq!(more["total"], json!(n), "{code}: {more}");
                    assert!(
                        n <= total,
                        "{code}: query nennt den größten Filter: {query}"
                    );
                    sum += n;
                    affected.extend(extra);
                }
                if exact {
                    // Klarstellung 29.12.2026: Bei mehreren Filtern ergibt die Summe aller `total` die gemeldete Zahl; die
                    // Filter überschneiden sich dann nicht, keine URL zählt doppelt.
                    assert_eq!(urls, sum, "{code}: exact, aber ungleiche Zahlen: {f}");
                    affected.extend(rows);
                    if urls <= 500 {
                        assert_eq!(affected.len() as u64, urls, "{code}: doppelt gezählt: {f}");
                    }
                }
            }
            if !exact {
                let sql = query["sql"]
                    .as_str()
                    .or_else(|| data.and_then(|d| d["sql"].as_str()))
                    .unwrap_or_else(|| panic!("{code}: exact = false ohne sql: {f}"));
                let out = self
                    .call(
                        "sql_query",
                        json!({"crawl_id": id, "sql": sql, "limit": 500}),
                    )
                    .unwrap_or_else(|e| panic!("{code}: {sql}: {e}"));
                assert!(urls <= 500, "Test bleibt unter einer Seite");
                assert_eq!(
                    out.untrusted.as_ref().unwrap()["rows"]
                        .as_array()
                        .unwrap()
                        .len() as u64,
                    urls,
                    "{code}: {sql}"
                );
                affected = cells(&out);
            }
            if let Some(report) = query["report"].as_str() {
                let rows = self.export(id, &query["export_kind"], report);
                if report == "Queued URLs" && !host {
                    let numbers: Vec<u64> = f["metrics"]
                        .as_object()
                        .unwrap()
                        .values()
                        .filter_map(Value::as_u64)
                        .collect();
                    assert!(
                        numbers.contains(&(rows as u64)),
                        "{code}: {rows} Zeilen, Kennzahlen {numbers:?}"
                    );
                } else {
                    assert!(rows > 0, "{code}: Report {report} ist leer");
                }
            }
            let examples = diag.examples(code);
            assert!(examples.len() <= 3, "{code}: {examples:?}");
            if query["tab"].is_string() && urls <= 500 {
                for e in &examples {
                    assert!(affected.contains(e), "{code}: Beispiel {e} nicht betroffen");
                }
            }
        }
    }

    pub fn export(&self, id: &str, kind: &Value, name: &str) -> usize {
        let out = self
            .call(
                "export",
                json!({"crawl_id": id, "kind": kind, "name": name, "format": "csv"}),
            )
            .unwrap_or_else(|e| panic!("export {kind} {name}: {e}"));
        let file = out.summary["files"][0].as_str().expect("Datei").to_string();
        Table::read(file.as_ref()).rows.len()
    }
}

fn cells(out: &ToolOutput) -> BTreeSet<String> {
    out.untrusted.as_ref().map_or_else(BTreeSet::new, |u| {
        u["rows"]
            .as_array()
            .into_iter()
            .flatten()
            .flat_map(|r| r.as_array().unwrap())
            .filter_map(|c| c.as_str().map(str::to_string))
            .collect()
    })
}

pub fn with(mut args: Value, extra: Value) -> Value {
    for (k, v) in extra.as_object().unwrap() {
        args[k] = v.clone();
    }
    args
}

/// Antwort von `diagnose_crawl`.
#[derive(Debug)]
pub struct Diag {
    pub summary: Value,
    /// Untrusted-Block.
    pub data: Value,
}

impl Diag {
    pub fn findings(&self) -> &[Value] {
        self.summary["findings"].as_array().expect("findings")
    }

    pub fn codes(&self) -> Vec<&str> {
        self.findings()
            .iter()
            .map(|f| f["code"].as_str().unwrap())
            .collect()
    }

    pub fn has(&self, code: &str) -> bool {
        assert!(CODES.contains(&code), "{code}");
        self.codes().contains(&code)
    }

    pub fn finding(&self, code: &str) -> &Value {
        self.findings()
            .iter()
            .find(|f| f["code"] == code)
            .unwrap_or_else(|| panic!("{code} fehlt in {:?}", self.codes()))
    }

    pub fn urls(&self, code: &str) -> u64 {
        self.finding(code)["metrics"]["urls"].as_u64().unwrap()
    }

    pub fn severity(&self, code: &str) -> &str {
        self.finding(code)["severity"].as_str().unwrap()
    }

    pub fn data_of(&self, code: &str) -> Option<&Value> {
        self.data["findings"]
            .as_array()?
            .iter()
            .find(|f| f["code"] == code)
    }

    pub fn examples(&self, code: &str) -> Vec<String> {
        self.data_of(code)
            .and_then(|d| d["examples"].as_array())
            .into_iter()
            .flatten()
            .map(|e| e.as_str().unwrap().to_string())
            .collect()
    }

    /// Reihenfolge laut Spec: Schwere, dann Zahl der betroffenen URLs.
    pub fn assert_sorted(&self) {
        let rank = |f: &Value| match f["severity"].as_str().unwrap() {
            "high" => 0,
            "medium" => 1,
            "low" => 2,
            other => panic!("Schwere {other}"),
        };
        let keys: Vec<_> = self
            .findings()
            .iter()
            .map(|f| {
                (
                    rank(f),
                    std::cmp::Reverse(f["metrics"]["urls"].as_u64().unwrap()),
                )
            })
            .collect();
        assert!(keys.is_sorted(), "{:?}: {keys:?}", self.codes());
    }
}

/// Baut einen Crawl und diagnostiziert ihn vollständig; die Rundreise ist dabei schon geprüft.
pub fn probe(build: impl FnOnce(&mut Site)) -> Diag {
    probe_from(Site::new(), build)
}

pub fn probe_from(mut site: Site, build: impl FnOnce(&mut Site)) -> Diag {
    build(&mut site);
    let env = Env::new();
    let id = env.write(site, 22);
    let diag = env.all(&id);
    diag.assert_sorted();
    env.check(&id, &diag, false);
    diag
}

/// Ein Crawl mit allen 13 Befunden. `slug` steht in jeder auffälligen URL, `host` trägt sie.
pub fn everything(host: &str, slug: &str) -> Site {
    let mut s = Site::starting(Kind::Code(500));
    let p = |name: &str| format!("{name}/{slug}");
    s.many(40, host, &p("robots"), Kind::Robots);
    s.robots_file("http://tot.diag.test", "unreachable", 503);
    s.many(6, "tot.diag.test", &p("zu"), Kind::RobotsUnreachable);
    s.many(15, host, &p("refused"), Kind::Refused);
    s.many(15, host, &p("timeout"), Kind::ConnectTimeout);
    s.many(3, host, &p("rate"), Kind::Code(429));
    s.many(12, host, &p("auth"), Kind::Code(403));
    for i in 0..12 {
        s.chain(host, &format!("{}/{i}", p("kette")));
    }
    for id in s.many(6, host, &p("render"), Kind::Ok) {
        s.rendered(id, "failed");
    }
    let page = s.many(1, host, &p("ressource"), Kind::Ok)[0];
    s.blocked_resource(page, "robots");
    s.many(5, host, &p("wartet"), Kind::Queued);
    s.end_reason = "limit_reached";
    s.many(300, host, &p("aus"), Kind::Skipped("excluded"));
    s.fill(640);
    s
}

/// Migriert eine Archivdatei und liefert ihre Kennung.
pub fn migrated_id(path: &std::path::Path) -> String {
    let file = CrawlFile::open(path, OpenMode::ReadWrite).unwrap();
    let id = file.meta().unwrap().crawl_id.to_string();
    file.checkpoint_and_truncate().unwrap();
    id
}
