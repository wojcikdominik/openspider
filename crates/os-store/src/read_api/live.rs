//! Die übrigen Sichten der Abfrage-Schicht (08 AI-100): Sie stehen nicht in der Crawl-Datei, sondern entstehen beim
//! Öffnen der Leseverbindung des Sandkastens als temporäre Sichten, für „Frag den Crawl“ und das MCP-Werkzeug
//! `sql_query` gleich. Die Datei und ihre Schemaversion bleiben unverändert.
use std::fmt::Write as _;

use rusqlite::{params, Connection};

use super::ColumnDoc;

/// Eine temporäre Sicht.
pub struct LiveView {
    pub name: &'static str,
    /// Was eine Zeile ist (für die Schema-Beschreibung, AI-100).
    pub meaning: &'static str,
    /// Nur bei eingeschalteter KI (05 UI-004).
    pub ai: bool,
    /// Tabellen stehen mit Schema: In eine temporäre Sicht reicht sonst ein gleichnamiges `WITH` der Abfrage hinein.
    select: &'static str,
    /// Spalte, Typ, Beschreibung.
    columns: &'static [(&'static str, &'static str, &'static str)],
}

/// Sicht der Befunde; ihre Zeilen liefert die Analyse, siehe [`fill_issues`].
pub const ISSUES: &str = "q_issues";

pub const LIVE_VIEWS: &[LiveView] = &[
    LiveView {
        name: "q_images",
        meaning: "one row per image reference found on a page",
        ai: false,
        select: "SELECT
  i.page_id AS page_url_id, i.image_id AS image_url_id, p.address AS page_address,
  COALESCE(t.address, i.resolved, i.src_raw) AS image_address,
  i.alt_present AS has_alt_attribute, i.alt AS alt_text, i.alt_len AS alt_text_length, i.title AS title,
  i.width_attr AS width_attribute, i.height_attr AS height_attribute,
  i.real_w AS real_width, i.real_h AS real_height, i.display_w AS display_width, i.display_h AS display_height,
  i.link_path AS link_path, i.link_position AS link_position, i.origin AS link_origin,
  CASE WHEN t.state = 'done' THEN t.status_code END AS status_code, COALESCE(i.bytes, t.size_bytes) AS size_bytes
FROM main.image_instances i JOIN main.urls p ON p.id = i.page_id LEFT JOIN main.urls t ON t.id = i.image_id",
        columns: &[
            ("page_url_id", "INTEGER", "Seite mit dem Bild (q_urls.url_id)."),
            ("image_url_id", "INTEGER", "Bild (q_urls.url_id); NULL, wenn die Adresse nicht im Crawl steht."),
            ("page_address", "TEXT", "Adresse der Seite."),
            ("image_address", "TEXT", "Adresse des Bilds."),
            ("has_alt_attribute", "INTEGER", "1 = Alt-Attribut vorhanden (auch leer), 0 = Attribut fehlt."),
            ("alt_text", "TEXT", "Alternativtext."),
            ("alt_text_length", "INTEGER", "Länge des Alternativtexts in Zeichen."),
            ("title", "TEXT", "Wert des title-Attributs."),
            ("width_attribute", "TEXT", "Wert des width-Attributs."),
            ("height_attribute", "TEXT", "Wert des height-Attributs."),
            ("real_width", "INTEGER", "Tatsächliche Breite in Pixeln, sofern gemessen."),
            ("real_height", "INTEGER", "Tatsächliche Höhe in Pixeln, sofern gemessen."),
            ("display_width", "INTEGER", "Dargestellte Breite in Pixeln, sofern gerendert."),
            ("display_height", "INTEGER", "Dargestellte Höhe in Pixeln, sofern gerendert."),
            ("link_path", "TEXT", "Pfad des Bilds im Dokument."),
            ("link_position", "TEXT", "Position im Dokument (Navigation, Content, Footer, …)."),
            ("link_origin", "TEXT", "Herkunft des Bilds: HTML oder gerendert."),
            ("status_code", "INTEGER", "HTTP-Statuscode des Bilds; NULL, wenn es nicht abgerufen wurde."),
            ("size_bytes", "INTEGER", "Größe des Bilds in Byte."),
        ],
    },
    LiveView {
        name: "q_issues",
        meaning: "one row per URL and issue that affects it",
        ai: false,
        select: "SELECT
  h.url_id AS url_id, u.address AS address, d.issue_id AS issue_id, d.issue_name AS issue_name, d.tab AS tab,
  d.filter AS filter, d.issue_type AS issue_type, d.issue_priority AS issue_priority
FROM temp.live_issue_urls h JOIN temp.live_issues d ON d.id = h.issue JOIN main.urls u ON u.id = h.url_id",
        columns: &[
            ("url_id", "INTEGER", "Betroffene URL (q_urls.url_id)."),
            ("address", "TEXT", "Adresse der URL."),
            ("issue_id", "TEXT", "Kennung des Issues."),
            ("issue_name", "TEXT", "Name des Issues: Tab und Filter."),
            ("tab", "TEXT", "Tab, zu dem das Issue gehört."),
            ("filter", "TEXT", "Filter des Tabs, dessen Treffer das Issue bilden."),
            ("issue_type", "TEXT", "Art des Issues."),
            ("issue_priority", "TEXT", "Priorität des Issues."),
        ],
    },
    LiveView {
        name: "q_segments",
        meaning: "one row per URL and segment it belongs to",
        ai: false,
        select: "SELECT
  s.url_id AS url_id, u.address AS address, s.segment_id AS segment_id, json_extract(d.value, '$.name') AS segment
FROM main.url_segments s JOIN main.urls u ON u.id = s.url_id
JOIN json_each((SELECT m.value FROM main.crawl_meta m WHERE m.key = 'segments.definitions'), '$.list') d
  ON CAST(d.key AS INTEGER) = s.segment_id",
        columns: &[
            ("url_id", "INTEGER", "URL (q_urls.url_id)."),
            ("address", "TEXT", "Adresse der URL."),
            ("segment_id", "INTEGER", "Nummer des Segments innerhalb der Datei."),
            ("segment", "TEXT", "Name des Segments."),
        ],
    },
    LiveView {
        name: "q_hreflang",
        meaning: "one row per hreflang annotation",
        ai: false,
        select: "SELECT
  h.url_id AS url_id, h.target_id AS hreflang_url_id, u.address AS address, h.code_raw AS hreflang_language,
  COALESCE(t.address, h.url, h.href_raw) AS hreflang_url,
  CASE h.source WHEN 'html' THEN 'HTML' WHEN 'http' THEN 'HTTP Header' ELSE 'XML Sitemap' END AS annotation_source,
  h.position AS position, h.code_valid AS is_valid_code, h.invalid_reason AS invalid_reason,
  CASE WHEN t.state = 'done' THEN t.status_code END AS status_code,
  CASE WHEN t.state = 'done' THEN t.indexability END AS indexability,
  CASE WHEN h.target_id = h.url_id THEN 1 ELSE 0 END AS is_self_reference
FROM main.hreflang h JOIN main.urls u ON u.id = h.url_id LEFT JOIN main.urls t ON t.id = h.target_id",
        columns: &[
            ("url_id", "INTEGER", "URL mit der Angabe (q_urls.url_id)."),
            ("hreflang_url_id", "INTEGER", "Ziel der Angabe (q_urls.url_id); NULL, wenn es nicht im Crawl steht."),
            ("address", "TEXT", "Adresse der URL mit der Angabe."),
            ("hreflang_language", "TEXT", "Sprach- und Regionscode wie angegeben."),
            ("hreflang_url", "TEXT", "Adresse des Ziels."),
            ("annotation_source", "TEXT", "Herkunft der Angabe."),
            ("position", "INTEGER", "Laufende Nummer der Angabe je URL und Herkunft."),
            ("is_valid_code", "INTEGER", "1 = gültiger Code, 0 = ungültig."),
            ("invalid_reason", "TEXT", "Grund, wenn der Code ungültig ist."),
            ("status_code", "INTEGER", "HTTP-Statuscode des Ziels; NULL, wenn es nicht abgerufen wurde."),
            ("indexability", "TEXT", "Indexierbarkeit des Ziels."),
            ("is_self_reference", "INTEGER", "1 = die Angabe zeigt auf die URL selbst."),
        ],
    },
    LiveView {
        name: "q_redirects",
        meaning: "one row per redirecting URL, a single hop; follow a chain by joining redirect_url_id with url_id",
        ai: false,
        select: "SELECT
  u.id AS url_id, u.redirect_target_id AS redirect_url_id, u.address AS address,
  CASE u.redirect_type WHEN 'http' THEN 'HTTP Redirect' WHEN 'hsts_policy' THEN 'HSTS Policy'
       WHEN 'javascript' THEN 'JavaScript Redirect' WHEN 'meta_refresh' THEN 'Meta Refresh Redirect'
       WHEN 'http_refresh' THEN 'HTTP Refresh Redirect' END AS redirect_type,
  u.status_code AS status_code, COALESCE(t.address, u.redirect_url) AS redirect_url,
  CASE WHEN t.state = 'done' THEN t.status_code END AS target_status_code,
  CASE WHEN t.state = 'done' THEN t.indexability END AS target_indexability
FROM main.urls u LEFT JOIN main.urls t ON t.id = u.redirect_target_id
WHERE u.redirect_type IS NOT NULL AND u.in_tables = 1",
        columns: &[
            ("url_id", "INTEGER", "Weiterleitende URL (q_urls.url_id)."),
            ("redirect_url_id", "INTEGER", "Ziel (q_urls.url_id); NULL, wenn es nicht im Crawl steht."),
            ("address", "TEXT", "Adresse der weiterleitenden URL."),
            ("redirect_type", "TEXT", "Art der Weiterleitung."),
            ("status_code", "INTEGER", "HTTP-Statuscode der weiterleitenden URL."),
            ("redirect_url", "TEXT", "Adresse des Ziels."),
            ("target_status_code", "INTEGER", "HTTP-Statuscode des Ziels; NULL, wenn es nicht abgerufen wurde."),
            ("target_indexability", "TEXT", "Indexierbarkeit des Ziels."),
        ],
    },
    LiveView {
        name: "q_structured_data",
        meaning: "one row per structured data item",
        ai: false,
        select: "SELECT
  s.id AS item_id, s.url_id AS url_id, u.address AS address, s.format AS format, s.type_path AS type, s.json AS json,
  (SELECT count(*) FROM main.sd_issues e WHERE e.item_id = s.id AND e.severity = 'error') AS errors,
  (SELECT count(*) FROM main.sd_issues e WHERE e.item_id = s.id AND e.severity = 'warning') AS warnings
FROM main.sd_items s JOIN main.urls u ON u.id = s.url_id",
        columns: &[
            ("item_id", "INTEGER", "Schlüssel des Elements innerhalb der Datei."),
            ("url_id", "INTEGER", "URL (q_urls.url_id)."),
            ("address", "TEXT", "Adresse der URL."),
            ("format", "TEXT", "Format der Auszeichnung (JSON-LD, Microdata oder RDFa)."),
            ("type", "TEXT", "Typ des Elements, bei verschachtelten Elementen als Pfad."),
            ("json", "TEXT", "Eigenschaften des Elements als JSON."),
            ("errors", "INTEGER", "Anzahl der Fehler aus der Validierung."),
            ("warnings", "INTEGER", "Anzahl der Warnungen aus der Validierung."),
        ],
    },
    LiveView {
        name: "q_ai_answers",
        meaning: "one row per URL and AI question",
        ai: true,
        select: "SELECT
  a.url_id AS url_id, u.address AS address, a.question_id AS question_id, a.question_version AS question_version,
  a.params_json AS parameters, a.answer_json AS answer, a.raw_confidence AS confidence, a.source AS source,
  a.model AS model, a.status AS status, a.status_detail AS status_detail
FROM main.ai_answers a JOIN main.urls u ON u.id = a.url_id",
        columns: &[
            ("url_id", "INTEGER", "URL (q_urls.url_id)."),
            ("address", "TEXT", "Adresse der URL."),
            ("question_id", "TEXT", "Kennung der Frage."),
            ("question_version", "TEXT", "Version der Frage."),
            ("parameters", "TEXT", "Parameter der Frage als JSON."),
            ("answer", "TEXT", "Antwort als JSON; NULL, solange keine vorliegt."),
            ("confidence", "REAL", "Vom Modell genannte Sicherheit zwischen 0 und 1."),
            ("source", "TEXT", "Herkunft der Antwort."),
            ("model", "TEXT", "Modell, das geantwortet hat."),
            ("status", "TEXT", "Stand der Beantwortung."),
            ("status_detail", "TEXT", "Einzelheiten zum Stand."),
        ],
    },
    LiveView {
        name: "q_integrations",
        meaning: "one row per URL, data source and metric",
        ai: false,
        select: "SELECT
  a.url_id AS url_id, u.address AS address, a.source AS source, a.metric AS metric, a.level AS level,
  a.v_real AS value, a.v_text AS value_text, a.fetched_at AS fetched_at
FROM main.api_values a JOIN main.urls u ON u.id = a.url_id",
        columns: &[
            ("url_id", "INTEGER", "URL (q_urls.url_id)."),
            ("address", "TEXT", "Adresse der URL."),
            ("source", "TEXT", "Datenquelle, aus der der Wert stammt."),
            ("metric", "TEXT", "Name der Kennzahl."),
            ("level", "TEXT", "Bezug des Werts: url oder ein weiterer Bereich."),
            ("value", "REAL", "Wert als Zahl; NULL bei Textwerten."),
            ("value_text", "TEXT", "Wert als Text; NULL bei Zahlen."),
            ("fetched_at", "TEXT", "Zeitpunkt des Abrufs."),
        ],
    },
];

/// Die Sichten bei diesem Stand des KI-Schalters.
pub fn live_views(ai_on: bool) -> impl Iterator<Item = &'static LiveView> {
    LIVE_VIEWS.iter().filter(move |v| ai_on || !v.ai)
}

/// Ein Befund mit den betroffenen URLs.
pub struct IssueHits {
    pub issue_id: String,
    pub issue_name: String,
    pub tab: String,
    pub filter: String,
    pub issue_type: String,
    pub issue_priority: String,
    pub url_ids: Vec<i64>,
}

/// Beschreibungen der temporären Sichten.
pub(super) fn docs(ai_on: bool) -> impl Iterator<Item = ColumnDoc> {
    live_views(ai_on).flat_map(|v| {
        v.columns.iter().map(|(column, sql_type, text)| ColumnDoc {
            view: v.name.into(),
            column: (*column).into(),
            sql_type: (*sql_type).into(),
            description: (*text).into(),
        })
    })
}

/// Legt die Sichten auf `conn` an; muss vor `PRAGMA query_only=ON` laufen. Eine Sicht, deren Tabellen die Datei nicht
/// hat, entfällt; `q_issues` auch ohne `crawl_meta`, denn dann ist die Datei kein Crawl und nicht auswertbar.
pub(crate) fn attach(conn: &Connection, ai_on: bool) -> rusqlite::Result<()> {
    conn.execute_batch(
        "CREATE TEMP TABLE live_issues (id INTEGER PRIMARY KEY, issue_id TEXT, issue_name TEXT, tab TEXT, filter TEXT,
           issue_type TEXT, issue_priority TEXT);
         CREATE TEMP TABLE live_issue_urls (issue INTEGER, url_id INTEGER, PRIMARY KEY (issue, url_id)) WITHOUT ROWID;",
    )?;
    let mut rows = String::new();
    for view in live_views(ai_on) {
        let name = view.name;
        conn.execute_batch(&format!("CREATE TEMP VIEW {name} AS {}", view.select))?;
        let evaluable = name != ISSUES || conn.prepare("SELECT 1 FROM main.crawl_meta").is_ok();
        if !evaluable || conn.prepare(&format!("SELECT * FROM {name}")).is_err() {
            conn.execute_batch(&format!("DROP VIEW temp.{name}"))?;
            continue;
        }
        for (column, sql_type, text) in view.columns {
            let _ = write!(rows, ", ('{name}', '{column}', '{sql_type}', '{text}')");
        }
    }
    // Die Beschreibung aller Sichten (`q_columns`) kennt auch die temporären.
    if !rows.is_empty() && conn.prepare("SELECT * FROM main.q_columns").is_ok() {
        conn.execute_batch(&format!(
            "CREATE TEMP VIEW q_columns AS SELECT \"view\", \"column\", type, description FROM main.q_columns
             UNION ALL SELECT column1, column2, column3, column4 FROM (VALUES {})",
            rows.trim_start_matches(", ")
        ))?;
    }
    Ok(())
}

/// Füllt [`ISSUES`] nach [`attach`].
pub(crate) fn fill_issues(conn: &Connection, issues: &[IssueHits]) -> rusqlite::Result<()> {
    let tx = conn.unchecked_transaction()?;
    {
        let mut issue = tx.prepare("INSERT INTO temp.live_issues VALUES (?1,?2,?3,?4,?5,?6,?7)")?;
        let mut url = tx.prepare("INSERT OR IGNORE INTO temp.live_issue_urls VALUES (?1,?2)")?;
        for (n, i) in (1i64..).zip(issues) {
            issue.execute(params![
                n,
                i.issue_id,
                i.issue_name,
                i.tab,
                i.filter,
                i.issue_type,
                i.issue_priority
            ])?;
            for id in &i.url_ids {
                url.execute([n, *id])?;
            }
        }
    }
    tx.commit()
}
