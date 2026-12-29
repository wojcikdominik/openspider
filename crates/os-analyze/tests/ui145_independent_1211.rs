// acceptance: independent
//! Unabhängige Abnahmetests zum Nachtrag 11.12.2026 von 05 UI-145 „Zählung ohne Link-Index“ samt „Ergänzung
//! 11.12.2026“, mit den Einträgen, auf die er sich stützt: UI-018 (gemeinsame Zählung) und die Grundmenge G
//! seitenbezogener KI-Aufgaben (08 Konventionen „Grundmenge und Geltungsbereich“, Tab „AI Decisions“ AI-039).
//!
//! Erwartungen allein aus `docs/spec/05-ui.md` und `docs/spec/08-ai.md`. Produktcode nur gelesen, um öffentliche
//! Schnittstellen zu finden (`tabs::configured_for_file`, `views::filter_counts_in`, `views::query_view_in`,
//! `views::plan_in`, `views::overview_facts`, `os_store::queries::app_support::overview_summary`,
//! `os_store::link_index`, `os_engine::ai_input::load_pages`).
//!
//! **Abfragen beobachten:** Die Tests hängen sich über die öffentliche SQLite-Schnittstelle (`sqlite3_auto_extension`,
//! `sqlite3_trace_v2`) in jede Verbindung ein, die der Prozess öffnet, und schneiden die SQL-Texte mit (Parameter
//! eingesetzt), die auf dem Test-Thread laufen. So wird genau die Abfrage geprüft, die der Kern ausführt, ohne sie
//! nachzubauen und ohne Eingriff in den Produktcode.
//!
//! **Erkenner „vollständiger Tabellendurchlauf innerhalb einer korrelierten Unterabfrage“:** `EXPLAIN QUERY PLAN`
//! liefert einen Baum (`id`, `parent`, `detail`). Ein vollständiger Durchlauf ist eine Zeile `SCAN <tabelle>` (auch
//! `SCAN … USING [COVERING] INDEX …`: ein Lauf über den ganzen Index), ausgenommen `SCAN CONSTANT ROW` und virtuelle
//! Tabellen (`json_each`). Er läuft je Zeile der äußeren Menge, wenn
//! (a) ein Vorfahr im Baum `CORRELATED … SUBQUERY` ist (SQLite führt korrelierte Unterabfragen je äußerer Zeile neu
//! aus), oder
//! (b) er als innere Schleife eines Joins steht: ein früherer Geschwisterknoten ist eine Schleife (`SCAN`/`SEARCH`), die
//! nicht höchstens eine Zeile liefert (Gleichheit auf dem ganzzahligen Primärschlüssel oder einem
//! `sqlite_autoindex_…`). Fall (b) deckt eine korrelierte Unterabfrage ab, die SQLite in einen Join umschreibt.
//! Gezählt werden nur Durchläufe über Tabellen der Crawl-Datei (Name oder Alias einer Tabelle aus `sqlite_master`), nicht
//! über Zwischenergebnisse der Abfrage selbst (`(subquery-N)`, CTE, Co-Routine): Diese berechnen Werte der aktuellen
//! Zeile (z. B. Zerlegung der Adresse) und durchlaufen keine Tabelle.
//! Unkorrelierte Unterabfragen (`LIST SUBQUERY`, `SCALAR SUBQUERY`, `MATERIALIZE`) laufen einmal je Abfrage und sind
//! erlaubt. Gegenproben: siehe `erkenner_*`.
//!
//! **Grenze des Plantexts (Nachlauf 11.12.2026):** Liegt zwischen dem `SCAN` und der korrelierten Unterabfrage ein
//! `MATERIALIZE`-Knoten, sagt der Plantext nicht, ob SQLite das Zwischenergebnis einmal je Abfrage oder je äußerer Zeile
//! bildet. Solche Stellen meldet der Erkenner als *ungewiss*; entschieden wird durch Messung der wirklich ausgeführten
//! Abfrage (`sqlite3_stmt_status`, `SQLITE_STMTSTATUS_FULLSCAN_STEP`) bei wachsender äußerer Menge und wachsender Tabelle:
//! Wachsen die Durchlaufschritte mit dem Produkt beider Größen, ist es ein Durchlauf je Zeile, sonst nicht
//! (`messung_*`). Eine ungewisse Stelle gilt nur dann als erfüllt, wenn genau sie gemessen ist; jede andere ungewisse
//! Stelle bleibt ein Fehler.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use os_analyze::defs::TabDef;
use os_analyze::tabs;
use os_analyze::views::{
    filter_counts_in, overview_facts, plan_in, query_view_in, ColumnSelection, FilterCount,
    ViewQuery, URLS_FROM,
};
use os_model::{CancelToken, CrawlConfig, CrawlMode, Timestamp};
use os_store::{CrawlFile, CrawlInit, StorageProfile};
use rusqlite::Connection;
use serde_json::json;

// ---------------------------------------------------------------------------------------------------------------
// Mitschnitt der ausgeführten SQL-Texte (öffentliche SQLite-Schnittstelle)

mod spur {
    use rusqlite::ffi;
    use std::cell::RefCell;
    use std::ffi::{c_char, c_int, c_uint, c_void, CStr};

    thread_local! {
        static AKTIV: RefCell<Option<Vec<String>>> = const { RefCell::new(None) };
    }
    static EINMAL: std::sync::Once = std::sync::Once::new();

    extern "C" fn rueckruf(
        mask: c_uint,
        _ctx: *mut c_void,
        p: *mut c_void,
        x: *mut c_void,
    ) -> c_int {
        if mask != ffi::SQLITE_TRACE_STMT || x.is_null() {
            return 0;
        }
        let laeuft = AKTIV.with(|a| a.borrow().is_some());
        if !laeuft {
            return 0;
        }
        // SAFETY: Bei SQLITE_TRACE_STMT ist `p` die Anweisung und `x` ihr SQL-Text (nullterminiert), beide gültig für
        // die Dauer des Rückrufs; das Ergebnis von `sqlite3_expanded_sql` gehört uns und wird freigegeben.
        let text = unsafe {
            let roh = CStr::from_ptr(x as *const c_char)
                .to_string_lossy()
                .into_owned();
            if roh.starts_with("--") {
                return 0;
            }
            let voll = ffi::sqlite3_expanded_sql(p as *mut ffi::sqlite3_stmt);
            if voll.is_null() {
                roh
            } else {
                let s = CStr::from_ptr(voll).to_string_lossy().into_owned();
                ffi::sqlite3_free(voll.cast());
                s
            }
        };
        AKTIV.with(|a| {
            if let Some(v) = a.borrow_mut().as_mut() {
                v.push(text);
            }
        });
        0
    }

    extern "C" fn einhaengen(
        db: *mut ffi::sqlite3,
        _fehler: *mut *mut c_char,
        _api: *const ffi::sqlite3_api_routines,
    ) -> c_int {
        // SAFETY: `db` ist die gerade geöffnete Verbindung; der Rückruf braucht keinen Kontext.
        unsafe {
            ffi::sqlite3_trace_v2(
                db,
                ffi::SQLITE_TRACE_STMT,
                Some(rueckruf),
                std::ptr::null_mut(),
            );
        }
        ffi::SQLITE_OK
    }

    /// Hängt den Mitschnitt in jede danach geöffnete Verbindung des Prozesses ein.
    pub fn einrichten() {
        EINMAL.call_once(|| {
            // SAFETY: registriert eine Einstiegsfunktion mit der von SQLite erwarteten Signatur.
            let rc = unsafe { ffi::sqlite3_auto_extension(Some(einhaengen)) };
            assert_eq!(rc, ffi::SQLITE_OK, "sqlite3_auto_extension");
        });
    }

    /// Führt `f` aus und liefert die SQL-Texte, die dabei auf diesem Thread ausgeführt wurden.
    pub fn mitschneiden<T>(f: impl FnOnce() -> T) -> (T, Vec<String>) {
        AKTIV.with(|a| *a.borrow_mut() = Some(Vec::new()));
        let wert = f();
        let texte = AKTIV.with(|a| a.borrow_mut().take()).unwrap_or_default();
        (wert, texte)
    }
}

// ---------------------------------------------------------------------------------------------------------------
// EXPLAIN QUERY PLAN und Erkenner

#[derive(Debug, Clone)]
struct Knoten {
    id: i64,
    parent: i64,
    detail: String,
}

fn abfrageplan(conn: &Connection, sql: &str) -> Vec<Knoten> {
    let mut stmt = conn
        .prepare(&format!("EXPLAIN QUERY PLAN {sql}"))
        .unwrap_or_else(|e| panic!("EXPLAIN QUERY PLAN scheitert: {e}\n{sql}"));
    let mut rows = stmt.raw_query();
    let mut out = Vec::new();
    while let Some(r) = rows.next().unwrap() {
        out.push(Knoten {
            id: r.get(0).unwrap(),
            parent: r.get(1).unwrap(),
            detail: r.get(3).unwrap(),
        });
    }
    out
}

fn plan_als_text(plan: &[Knoten]) -> String {
    fn tiefe(plan: &[Knoten], k: &Knoten) -> usize {
        let mut d = 0;
        let mut p = k.parent;
        while let Some(e) = plan.iter().find(|x| x.id == p) {
            d += 1;
            p = e.parent;
        }
        d
    }
    plan.iter()
        .map(|k| format!("{}{}", "  ".repeat(tiefe(plan, k)), k.detail))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Ein vollständiger Durchlauf (Tabelle oder ganzer Index).
fn ist_durchlauf(detail: &str) -> bool {
    detail.starts_with("SCAN ")
        && !detail.starts_with("SCAN CONSTANT ROW")
        && !detail.contains("VIRTUAL TABLE")
}

fn ist_schleife(detail: &str) -> bool {
    detail.starts_with("SCAN ") || detail.starts_with("SEARCH ")
}

/// Höchstens eine Zeile: Gleichheit auf dem ganzzahligen Primärschlüssel oder auf einem UNIQUE-/PRIMARY-KEY-Index
/// (`sqlite_autoindex_…`) ohne Bereichsbedingung.
fn hoechstens_eine_zeile(detail: &str) -> bool {
    detail.starts_with("SEARCH ")
        && (detail.contains("INTEGER PRIMARY KEY (rowid=?)")
            || (detail.contains("sqlite_autoindex_")
                && !detail.contains('>')
                && !detail.contains('<')))
}

/// Name hinter `SCAN` (Alias, Tabelle, CTE oder `(subquery-N)`).
fn durchlauf_name(detail: &str) -> &str {
    let rest = &detail["SCAN ".len()..];
    if rest.starts_with('(') {
        rest.find(')').map_or(rest, |i| &rest[..=i])
    } else {
        rest.split(' ').next().unwrap_or(rest)
    }
}

/// Tabellen der Crawl-Datei (klein geschrieben).
fn tabellen(conn: &Connection) -> BTreeSet<String> {
    let mut stmt = conn
        .prepare("SELECT lower(name) FROM sqlite_master WHERE type = 'table'")
        .unwrap();
    let mut rows = stmt.raw_query();
    let mut out = BTreeSet::new();
    while let Some(r) = rows.next().unwrap() {
        out.insert(r.get::<_, String>(0).unwrap());
    }
    out
}

/// Tabelle der Datei, die `name` in `sql` bezeichnet (Tabellenname oder Alias), klein geschrieben.
fn tabelle_von(tabellen: &BTreeSet<String>, sql: &str, name: &str) -> Option<String> {
    let klein = name.to_ascii_lowercase();
    if tabellen.contains(&klein) {
        return Some(klein);
    }
    let woerter: Vec<&str> = sql
        .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .filter(|w| !w.is_empty())
        .collect();
    woerter.iter().enumerate().find_map(|(i, w)| {
        if *w != name || i == 0 {
            return None;
        }
        let mut j = i - 1;
        if woerter[j].eq_ignore_ascii_case("AS") && j > 0 {
            j -= 1;
        }
        let t = woerter[j].to_ascii_lowercase();
        tabellen.contains(&t).then_some(t)
    })
}

/// Bezeichnet `name` in `sql` eine Tabelle der Datei (Tabellenname oder Alias einer Tabelle)? Zwischenergebnisse
/// (CTE, `(subquery-N)`, Co-Routinen) sind keine Tabellen der Crawl-Datei.
fn ist_tabelle(tabellen: &BTreeSet<String>, sql: &str, name: &str) -> bool {
    if tabellen.contains(&name.to_ascii_lowercase()) {
        return true;
    }
    let woerter: Vec<&str> = sql
        .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .filter(|w| !w.is_empty())
        .collect();
    woerter.iter().enumerate().any(|(i, w)| {
        if *w != name || i == 0 {
            return false;
        }
        let mut j = i - 1;
        if woerter[j].eq_ignore_ascii_case("AS") && j > 0 {
            j -= 1;
        }
        tabellen.contains(&woerter[j].to_ascii_lowercase())
    })
}

/// Vollständige Durchläufe einer Tabelle der Datei, die je Zeile einer äußeren Menge laufen (Fall a oder b, siehe
/// Kopf).
fn durchlaeufe_je_zeile(plan: &[Knoten], ist_tabelle: &dyn Fn(&str) -> bool) -> Vec<String> {
    einordnen(plan, ist_tabelle).0
}

/// Ungewisse Stellen: `SCAN` einer Tabelle in einem `MATERIALIZE` innerhalb einer korrelierten Unterabfrage (Name des
/// Durchlaufs, Meldung).
fn ungewiss_materialisiert(
    plan: &[Knoten],
    ist_tabelle: &dyn Fn(&str) -> bool,
) -> Vec<(String, String)> {
    einordnen(plan, ist_tabelle).1
}

#[allow(clippy::type_complexity)]
fn einordnen(
    plan: &[Knoten],
    ist_tabelle: &dyn Fn(&str) -> bool,
) -> (Vec<String>, Vec<(String, String)>) {
    let mut out = Vec::new();
    let mut ungewiss = Vec::new();
    for k in plan
        .iter()
        .filter(|k| ist_durchlauf(&k.detail) && ist_tabelle(durchlauf_name(&k.detail)))
    {
        let mut p = k.parent;
        let mut korreliert = None;
        let mut materialisiert = None;
        while let Some(e) = plan.iter().find(|x| x.id == p) {
            if e.detail.starts_with("CORRELATED ") {
                korreliert = Some(e.detail.clone());
                break;
            }
            if e.detail.starts_with("MATERIALIZE ") {
                materialisiert = Some(e.detail.clone());
            }
            p = e.parent;
        }
        if let Some(sub) = korreliert {
            match materialisiert {
                Some(m) => ungewiss.push((
                    durchlauf_name(&k.detail).to_string(),
                    format!("„{}“ in „{m}“ innerhalb „{sub}“", k.detail),
                )),
                None => out.push(format!("„{}“ innerhalb „{sub}“", k.detail)),
            }
            continue;
        }
        let aussen = plan.iter().find(|s| {
            s.parent == k.parent
                && s.id < k.id
                && ist_schleife(&s.detail)
                && !hoechstens_eine_zeile(&s.detail)
        });
        if let Some(s) = aussen {
            out.push(format!(
                "„{}“ als innere Schleife unter „{}“",
                k.detail, s.detail
            ));
        }
    }
    (out, ungewiss)
}

/// Namen, unter denen `tabelle` im SQL-Text vorkommt (Alias, sonst der Tabellenname).
fn aliase(sql: &str, tabelle: &str) -> BTreeSet<String> {
    const SCHLUESSELWOERTER: [&str; 22] = [
        "WHERE",
        "ON",
        "JOIN",
        "LEFT",
        "INNER",
        "CROSS",
        "GROUP",
        "ORDER",
        "LIMIT",
        "USING",
        "NATURAL",
        "UNION",
        "EXCEPT",
        "INTERSECT",
        "HAVING",
        "WINDOW",
        "INDEXED",
        "NOT",
        "AND",
        "OR",
        "SELECT",
        "FROM",
    ];
    let woerter: Vec<&str> = sql
        .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .filter(|w| !w.is_empty())
        .collect();
    let mut out = BTreeSet::new();
    // Nur Vorkommen als Tabellenquelle (nach FROM/JOIN), nicht als Spalten- oder Indexname.
    for (i, w) in woerter.iter().enumerate() {
        if !w.eq_ignore_ascii_case(tabelle) {
            continue;
        }
        let davor = i.checked_sub(1).map(|j| woerter[j].to_ascii_uppercase());
        if !matches!(davor.as_deref(), Some("FROM" | "JOIN")) {
            continue;
        }
        let mut j = i + 1;
        if woerter.get(j).is_some_and(|n| n.eq_ignore_ascii_case("AS")) {
            j += 1;
        }
        match woerter.get(j) {
            Some(n) if !SCHLUESSELWOERTER.contains(&n.to_ascii_uppercase().as_str()) => {
                out.insert((*n).to_string());
            }
            _ => {
                out.insert(tabelle.to_string());
            }
        }
    }
    out
}

/// Zeilen des Plans, die `tabelle` (unter einem ihrer Namen) ganz durchlaufen, auch über einen ihrer Indizes.
fn durchlaeufe_von<'a>(plan: &'a [Knoten], namen: &BTreeSet<String>) -> Vec<&'a Knoten> {
    plan.iter()
        .filter(|k| {
            ist_durchlauf(&k.detail)
                && namen.iter().any(|n| {
                    let rest = &k.detail["SCAN ".len()..];
                    rest == n || rest.starts_with(&format!("{n} "))
                })
        })
        .collect()
}

fn ist_lesende_abfrage(sql: &str) -> bool {
    let s = sql.trim_start().to_ascii_uppercase();
    s.starts_with("SELECT") || s.starts_with("WITH")
}

fn kurz(sql: &str) -> String {
    let s: String = sql.split_whitespace().collect::<Vec<_>>().join(" ");
    if s.chars().count() > 600 {
        format!("{} …", s.chars().take(600).collect::<String>())
    } else {
        s
    }
}

/// Prüft jede mitgeschnittene lesende Abfrage; liefert Befunde mit Plan. Ungewisse Stellen (siehe Kopf) sind Befunde,
/// außer `gemessen` nennt die durchlaufene Tabelle als durch Messung entschieden.
fn befunde(conn: &Connection, texte: &[String], wo: &str) -> Vec<String> {
    befunde_mit(conn, texte, wo, &|_| false)
}

fn befunde_mit(
    conn: &Connection,
    texte: &[String],
    wo: &str,
    gemessen: &dyn Fn(&str) -> bool,
) -> Vec<String> {
    let t = tabellen(conn);
    let mut gesehen = BTreeSet::new();
    let mut out = Vec::new();
    for sql in texte.iter().filter(|s| ist_lesende_abfrage(s)) {
        if !gesehen.insert(sql.clone()) {
            continue;
        }
        let plan = abfrageplan(conn, sql);
        let (mut treffer, ungewiss) = einordnen(&plan, &|n| ist_tabelle(&t, sql, n));
        for (name, meldung) in ungewiss {
            let tabelle = tabelle_von(&t, sql, &name).unwrap_or(name);
            if !gemessen(&tabelle) {
                treffer.push(format!("ungewiss, nicht gemessen: {meldung}"));
            }
        }
        if !treffer.is_empty() {
            out.push(format!(
                "[{wo}] {}\nSQL: {}\nPlan:\n{}",
                treffer.join("; "),
                kurz(sql),
                plan_als_text(&plan)
            ));
        }
    }
    out
}

// ---------------------------------------------------------------------------------------------------------------
// Fixture: Crawl-Datei mit Seiten, Ressourcen, robots.txt, Bildern und Randfällen

const HOST: &str = "http://u145.test";
const FREMD: &str = "http://fremd-u145.test";
const FRAGE: &str = "u145-frage";

/// Eine URL der Fixture: Kennung, Pfad (bzw. volle Adresse bei externen), intern, Statuscode, Inhaltsklasse,
/// Content-Type, Entdeckung, Zustand, Indexierbarkeit.
type Url = (
    i64,
    &'static str,
    bool,
    Option<i64>,
    &'static str,
    Option<&'static str>,
    &'static str,
    &'static str,
    Option<&'static str>,
);

const HTML: Option<&str> = Some("text/html; charset=utf-8");

const URLS: [Url; 20] = [
    // Seite ohne jeden eingehenden Verweis (Start).
    (
        1,
        "/",
        true,
        Some(200),
        "HTML",
        HTML,
        "start",
        "done",
        Some("Indexable"),
    ),
    (
        2,
        "/a",
        true,
        Some(200),
        "HTML",
        HTML,
        "link",
        "done",
        Some("Indexable"),
    ),
    (
        3,
        "/b",
        true,
        Some(200),
        "HTML",
        HTML,
        "link",
        "done",
        Some("Non-Indexable"),
    ),
    // Antworten ohne verwertbaren Inhalt (3xx/4xx/5xx).
    (
        4,
        "/umleitung",
        true,
        Some(301),
        "Unknown",
        None,
        "link",
        "done",
        Some("Non-Indexable"),
    ),
    (
        5,
        "/fehlt",
        true,
        Some(404),
        "HTML",
        HTML,
        "link",
        "done",
        Some("Non-Indexable"),
    ),
    (
        6,
        "/kaputt",
        true,
        Some(500),
        "Unknown",
        None,
        "link",
        "done",
        Some("Non-Indexable"),
    ),
    // Seite, auf die nur ein Canonical-Verweis zeigt.
    (
        7,
        "/nur-canonical",
        true,
        Some(200),
        "HTML",
        HTML,
        "link",
        "done",
        Some("Indexable"),
    ),
    // Ressourcen.
    (
        8,
        "/stil.css",
        true,
        Some(200),
        "CSS",
        Some("text/css"),
        "link",
        "done",
        None,
    ),
    (
        9,
        "/app.js",
        true,
        Some(200),
        "JavaScript",
        Some("text/javascript"),
        "link",
        "done",
        None,
    ),
    // URL, auf die nur Ressourcenverweise zeigen, ohne verwertbaren Inhalt (404 eines Skripts).
    (
        10,
        "/fehlt.js",
        true,
        Some(404),
        "Unknown",
        None,
        "link",
        "done",
        None,
    ),
    // Bild mit Bildverweis und Bildinstanz.
    (
        11,
        "/logo.png",
        true,
        Some(200),
        "Images",
        Some("image/png"),
        "link",
        "done",
        None,
    ),
    // Bild nur als Bildinstanz (kein Eintrag in `links`).
    (
        12,
        "/hintergrund.jpg",
        true,
        Some(200),
        "Images",
        Some("image/jpeg"),
        "link",
        "done",
        None,
    ),
    // robots.txt.
    (
        13,
        "/robots.txt",
        true,
        Some(200),
        "Other",
        Some("text/plain"),
        "robots_txt",
        "done",
        None,
    ),
    // URL ohne Antwort (Statuscode 0, Zeitüberschreitung): Zugehörigkeit zu G nicht festgelegt (siehe Bericht).
    (
        14,
        "/zeitueberschreitung",
        true,
        Some(0),
        "Unknown",
        None,
        "link",
        "done",
        None,
    ),
    // Entdeckt, nie abgerufen.
    (
        15, "/wartend", true, None, "Unknown", None, "link", "queued", None,
    ),
    // Externe URLs.
    (
        16,
        "http://fremd-u145.test/seite",
        false,
        Some(200),
        "HTML",
        HTML,
        "link",
        "done",
        Some("Indexable"),
    ),
    (
        17,
        "http://fremd-u145.test/bib.js",
        false,
        Some(200),
        "JavaScript",
        Some("text/javascript"),
        "link",
        "done",
        None,
    ),
    // Medium, nur über einen Medienverweis.
    (
        18,
        "/film.mp4",
        true,
        Some(200),
        "Media",
        Some("video/mp4"),
        "link",
        "done",
        None,
    ),
    // Seite mit Hyperlink und Ressourcenverweis zugleich.
    (
        19,
        "/gemischt",
        true,
        Some(200),
        "HTML",
        HTML,
        "link",
        "done",
        Some("Indexable"),
    ),
    (
        20,
        "/c",
        true,
        Some(200),
        "HTML",
        HTML,
        "link",
        "done",
        Some("Indexable"),
    ),
];

/// Verweise: Quelle, Ziel (None = nicht aufgelöst), Linktyp.
const LINKS: [(i64, Option<i64>, &str); 22] = [
    (1, Some(2), "Hyperlink"),
    (1, Some(3), "Hyperlink"),
    (2, Some(3), "Hyperlink"),
    (1, Some(4), "Hyperlink"),
    (4, Some(2), "HTTP Redirect"),
    (2, Some(5), "Hyperlink"),
    (3, Some(6), "Hyperlink"),
    (3, Some(7), "Canonical"),
    (1, Some(8), "CSS"),
    (2, Some(8), "CSS"),
    (1, Some(9), "JavaScript"),
    (2, Some(10), "JavaScript"),
    (1, Some(11), "Image"),
    (1, Some(14), "Hyperlink"),
    (1, Some(15), "Hyperlink"),
    (1, Some(16), "Hyperlink"),
    (1, Some(17), "JavaScript"),
    (3, Some(18), "Media"),
    (1, Some(19), "Hyperlink"),
    (2, Some(19), "CSS"),
    (19, Some(20), "Hyperlink"),
    (2, None, "Hyperlink"),
];

/// Bildinstanzen: Seite, Bild.
const BILDER: [(i64, i64); 2] = [(1, 11), (2, 12)];

/// G nach 08 (Konventionen „Grundmenge und Geltungsbereich“), von Hand: interne Seiten-URLs mit HTML-Antwort oder
/// Antwort ohne verwertbaren Inhalt (3xx/4xx/5xx); keine Ressourcen (Bilder, CSS, JS, Medien, PDF), keine robots.txt,
/// keine externen URLs, keine nie abgerufene URL.
const G: [i64; 9] = [1, 2, 3, 4, 5, 6, 7, 19, 20];
/// Nach der Spec nicht entscheidbar (URL ohne Antwort, Statuscode 0); bleibt beim Vergleich mit G außen vor.
const G_UNKLAR: [i64; 1] = [14];

fn adresse(pfad: &str) -> String {
    if pfad.starts_with("http") {
        pfad.to_string()
    } else {
        format!("{HOST}{pfad}")
    }
}

fn sql_text(s: Option<&str>) -> String {
    s.map_or("NULL".into(), |s| format!("'{}'", s.replace('\'', "''")))
}

fn frage() -> serde_json::Value {
    json!({
        "id": FRAGE, "version": "1.0.0", "name": "U145 Frage", "type": "predicate",
        "instructions": "Abnahmefrage UI-145: trifft die Aussage auf die Seite zu?",
        "subject": "page", "inputs": ["url", "title"]
    })
}

/// Profil mit eingeschalteter KI und einer aktiven Seitenfrage (Spalten und Filter des Tabs „AI Decisions“).
fn profil() -> CrawlConfig {
    let mut cfg = CrawlConfig::default();
    cfg.ai.enabled = true;
    cfg.ai.questions = vec![frage()];
    cfg.ai.active_questions = vec![FRAGE.to_string()];
    cfg
}

fn befuellen(
    conn: &Connection,
    urls: &[Url],
    links: &[(i64, Option<i64>, &str)],
    bilder: &[(i64, i64)],
) {
    let mut sql = String::new();
    for (id, pfad, intern, status, klasse, typ, via, zustand, index) in urls {
        let a = adresse(pfad);
        let origin = if *intern { HOST } else { FREMD };
        let grund = if *status == Some(0) {
            Some("connection_timeout")
        } else {
            None
        };
        let zeit = if *zustand == "done" {
            Some("2026-12-11T08:00:00.000Z")
        } else {
            None
        };
        sql.push_str(&format!(
            "INSERT INTO urls (id, url, address, origin, is_internal, state, discovered_via, folder_depth, url_length, \
             status_code, no_response_reason, content_type, content_class, in_tables, indexability, title_1, \
             crawl_timestamp) VALUES ({id}, {a}, {a}, '{origin}', {intern}, '{zustand}', '{via}', 1, {len}, {status}, \
             {grund}, {typ}, '{klasse}', 1, {index}, {titel}, {zeit});\n",
            a = sql_text(Some(&a)),
            intern = i64::from(*intern),
            len = a.chars().count(),
            status = status.map_or("NULL".into(), |s| s.to_string()),
            grund = sql_text(grund),
            typ = sql_text(*typ),
            index = sql_text(*index),
            titel = if *klasse == "HTML" { sql_text(Some(&format!("Seite {pfad}"))) } else { "NULL".into() },
            zeit = sql_text(zeit),
        ));
    }
    for (pos, (quelle, ziel, typ)) in links.iter().enumerate() {
        let roh = ziel
            .and_then(|z| urls.iter().chain(URLS.iter()).find(|u| u.0 == z))
            .map_or("mailto:info@u145.test".to_string(), |u| adresse(u.1));
        sql.push_str(&format!(
            "INSERT INTO links (source_id, target_id, target_raw, link_type, position, follow) \
             VALUES ({quelle}, {ziel}, {roh}, '{typ}', {pos}, 1);\n",
            ziel = ziel.map_or("NULL".into(), |z| z.to_string()),
            roh = sql_text(Some(&roh)),
        ));
    }
    for (pos, (seite, bild)) in bilder.iter().enumerate() {
        let roh = urls
            .iter()
            .chain(URLS.iter())
            .find(|u| u.0 == *bild)
            .map(|u| adresse(u.1))
            .unwrap();
        sql.push_str(&format!(
            "INSERT INTO image_instances (page_id, image_id, src_raw, source, alt_present, alt, position) \
             VALUES ({seite}, {bild}, {roh}, 'img', 1, 'Bild', {pos});\n",
            roh = sql_text(Some(&roh)),
        ));
    }
    conn.execute_batch(&sql).unwrap();
}

fn ki_daten(conn: &Connection) {
    conn.execute_batch(&format!(
        "INSERT INTO ai_runs(id, started_at, config_json) VALUES (1, '2026-12-11T08:10:00Z', '{{}}');
         INSERT INTO ai_questions (id, version, definition_json) VALUES ('{FRAGE}', '1.0.0', {def});
         INSERT INTO ai_answers (url_id, question_id, question_version, params_hash, params_json, answer_json,
           raw_confidence, source, model, status, request_id)
           VALUES (1, '{FRAGE}', '1.0.0', '', '{{}}', '{{\"type\":\"predicate\",\"probability\":0.9}}', NULL,
             'decisions-api', 'mock-gpt', 'Success', NULL),
                  (2, '{FRAGE}', '1.0.0', '', '{{}}', '{{\"type\":\"predicate\",\"probability\":0.2}}', NULL,
             'decisions-api', 'mock-gpt', 'Success', NULL),
                  (3, '{FRAGE}', '1.0.0', '', '{{}}', NULL, NULL, NULL, NULL, 'Skipped (scope)', NULL),
                  (5, '{FRAGE}', '1.0.0', '', '{{}}', NULL, NULL, NULL, NULL, 'Pending', NULL);",
        def = sql_text(Some(&frage().to_string())),
    ))
    .unwrap();
}

/// Neue Crawl-Datei im Zustand eines pausierten Crawls (`Paused`); `index` bestimmt, ob `links_target` steht.
fn crawl_datei(dir: &Path, name: &str, index: bool) -> CrawlFile {
    // Der Mitschnitt hängt nur in Verbindungen, die nach `einrichten` geöffnet werden – also vor dem Anlegen der Datei.
    spur::einrichten();
    let at = Timestamp::from_db("2026-12-11T08:00:00.000Z").unwrap();
    let init = CrawlInit {
        crawl_id: os_model::IdSource::new_crawl_id(&os_model::SeededIds::new(1211), at),
        mode: CrawlMode::Spider,
        start_url: Some(format!("{HOST}/")),
        list_source: None,
        project: "Abnahme UI-145".into(),
        name: name.into(),
        config: profil(),
        created_at: at,
    };
    let file = CrawlFile::create(
        &dir.join(format!("{name}.ospider")),
        &init,
        StorageProfile::Balanced,
    )
    .unwrap();
    befuellen(file.conn(), &URLS, &LINKS, &BILDER);
    ki_daten(file.conn());
    file.set_meta("state", "Paused").unwrap();
    if index {
        os_store::link_index::ensure(file.conn()).unwrap();
    } else {
        os_store::link_index::drop_index(file.conn()).unwrap();
    }
    assert_eq!(os_store::link_index::present(file.conn()).unwrap(), index);
    file
}

fn registry(file: &CrawlFile, cfg: &CrawlConfig) -> Vec<TabDef> {
    tabs::configured_for_file(cfg, file)
}

fn ai_tab(tabs: &[TabDef]) -> &TabDef {
    tabs.iter()
        .find(|t| t.id == "AI Decisions")
        .expect("Tab „AI Decisions“ in der Registry")
}

/// Alle URL-Kennungen einer Ansicht (Seiten zu 500 Zeilen).
fn zeilen(
    tabs: &[TabDef],
    file: &CrawlFile,
    cfg: &CrawlConfig,
    tab: &str,
    filter: &str,
) -> Vec<i64> {
    let mut out = Vec::new();
    let mut start = 0u64;
    loop {
        let mut q = ViewQuery::new(tab, filter);
        q.limit = 500;
        q.start = os_analyze::views::PageStart::Offset(start);
        let seite =
            query_view_in(tabs, file, cfg, &q).unwrap_or_else(|e| panic!("{tab}/{filter}: {e:?}"));
        let n = seite.row_keys.len() as u64;
        out.extend(seite.row_keys.iter().map(|k| k.0));
        if n < 500 {
            break;
        }
        start += n;
    }
    out.sort_unstable();
    out
}

fn ohne_unklare(ids: &[i64]) -> Vec<i64> {
    ids.iter()
        .copied()
        .filter(|i| !G_UNKLAR.contains(i))
        .collect()
}

// ---------------------------------------------------------------------------------------------------------------
// Erkenner und Gegenproben

/// Die Grundmenge, wie der Nachtrag ihre Abfrage vor der Behebung beschreibt: Suche je URL in `links` nach eingehenden
/// Verweisen (`target_id`). Von Hand geschrieben als bewusst korrelierte Gegenprobe.
const KORRELIERT: &str = "SELECT COUNT(*) FROM urls u WHERE u.is_internal = 1 \
     AND NOT (EXISTS (SELECT 1 FROM links l WHERE l.target_id = u.id AND l.link_type = 'Image') \
          AND NOT EXISTS (SELECT 1 FROM links l2 WHERE l2.target_id = u.id AND l2.link_type <> 'Image'))";
/// Korrelierte skalare Unterabfrage (lässt sich nicht in einen Join umschreiben).
const KORRELIERT_SKALAR: &str =
    "SELECT u.id, (SELECT COUNT(*) FROM links l WHERE l.target_id = u.id) FROM urls u";
/// Korrelierte Unterabfragen über Zwischenergebnisse (keine Tabelle der Datei).
const ZWISCHEN_UNTERABFRAGE: &str = "SELECT (SELECT x FROM (SELECT u.address AS x)) FROM urls u";
const ZWISCHEN_CTE: &str =
    "SELECT (WITH RECURSIVE w(n) AS (SELECT u.id UNION ALL SELECT n - 1 FROM w WHERE n > 0) \
     SELECT COUNT(*) FROM w) FROM urls u";
/// Unkorrelierte Menge: ein Durchlauf je Abfrage.
const UNKORRELIERT: &str = "SELECT COUNT(*) FROM urls u WHERE u.id NOT IN \
     (SELECT l.target_id FROM links l WHERE l.target_id IS NOT NULL GROUP BY l.target_id)";

// spec: UI-145
#[test]
fn erkenner_meldet_bewusst_korrelierte_abfragen_ohne_index() {
    let dir = tempfile::tempdir().unwrap();
    let file = crawl_datei(dir.path(), "gegenprobe", false);
    for sql in [KORRELIERT, KORRELIERT_SKALAR] {
        let plan = abfrageplan(file.conn(), sql);
        let treffer = durchlaeufe_je_zeile(&plan, &|n| ist_tabelle(&tabellen(file.conn()), sql, n));
        assert!(
            !treffer.is_empty(),
            "Gegenprobe nicht erkannt:\n{sql}\n{}",
            plan_als_text(&plan)
        );
        assert!(
            treffer.iter().any(|t| t.contains("SCAN l")),
            "der Durchlauf über `links` muss gemeldet sein: {treffer:?}\n{}",
            plan_als_text(&plan)
        );
    }
}

// spec: UI-145
#[test]
fn erkenner_laesst_unkorrelierte_mengen_und_indexsuchen_zu() {
    let dir = tempfile::tempdir().unwrap();
    let ohne = crawl_datei(dir.path(), "gegenprobe-ohne", false);
    let t = tabellen(ohne.conn());
    let plan = abfrageplan(ohne.conn(), UNKORRELIERT);
    assert!(
        durchlaeufe_je_zeile(&plan, &|n| ist_tabelle(&t, UNKORRELIERT, n)).is_empty(),
        "unkorrelierte Menge fälschlich gemeldet:\n{}",
        plan_als_text(&plan)
    );
    // Genau ein Durchlauf über `links`.
    assert_eq!(
        durchlaeufe_von(&plan, &aliase(UNKORRELIERT, "links")).len(),
        1,
        "{}",
        plan_als_text(&plan)
    );
    let mit = crawl_datei(dir.path(), "gegenprobe-mit", true);
    for sql in [KORRELIERT, KORRELIERT_SKALAR] {
        let plan = abfrageplan(mit.conn(), sql);
        assert!(
            durchlaeufe_je_zeile(&plan, &|n| ist_tabelle(&t, sql, n)).is_empty(),
            "Indexsuche je URL fälschlich gemeldet:\n{}",
            plan_als_text(&plan)
        );
        assert!(
            plan.iter()
                .any(|k| k.detail.starts_with("SEARCH l ") && k.detail.contains("links_target")),
            "{}",
            plan_als_text(&plan)
        );
    }
    // Zwischenergebnisse (Unterabfrage im FROM, CTE) innerhalb einer korrelierten Unterabfrage sind keine Tabellen.
    for sql in [ZWISCHEN_UNTERABFRAGE, ZWISCHEN_CTE] {
        let plan = abfrageplan(ohne.conn(), sql);
        assert!(
            durchlaeufe_je_zeile(&plan, &|n| ist_tabelle(&t, sql, n)).is_empty(),
            "Zwischenergebnis fälschlich als Tabelle gemeldet:\n{}",
            plan_als_text(&plan)
        );
    }
    assert_eq!(
        aliase(KORRELIERT, "links"),
        BTreeSet::from(["l".to_string(), "l2".to_string()])
    );
}

// ---------------------------------------------------------------------------------------------------------------
// Kriterium 1: Pläne der Zählung ohne `links_target`

// spec: UI-145
// spec: UI-018
#[test]
fn gemeinsame_zaehlung_ohne_link_index_hat_keinen_durchlauf_je_zeile() {
    spur::einrichten();
    let dir = tempfile::tempdir().unwrap();
    let file = crawl_datei(dir.path(), "zaehlung-ohne", false);
    let cfg = profil();
    // Laufender Crawl (UI-018 „Live“): Zusammenfassung und alle Filter aller Tabs der Registry.
    let (ergebnis, texte) = spur::mitschneiden(|| {
        let summary = os_store::queries::app_support::overview_summary(file.conn()).unwrap();
        let tabs = registry(&file, &cfg);
        let counts = filter_counts_in(&tabs, &file, &cfg).unwrap();
        (summary, tabs, counts)
    });
    let (_, tabs, counts) = ergebnis;
    assert!(
        counts
            .iter()
            .any(|c| c.tab == "AI Decisions" && c.filter == "All" && c.count.is_some()),
        "die Zählung muss „AI Decisions“ mitzählen: {counts:#?}"
    );
    assert!(
        texte.iter().any(|t| t.contains("links")),
        "Mitschnitt ohne Abfrage über `links` – Mitschnitt wirkungslos? {} Texte",
        texte.len()
    );
    let mut alle = befunde(file.conn(), &texte, "Live-Zählung");
    // Nach Pause (UI-018 „Settled“) bzw. exakte Zählung: Übersichtsfakten derselben Datei.
    let (_, texte) =
        spur::mitschneiden(|| overview_facts(&file, &cfg, &CancelToken::new()).unwrap());
    alle.extend(befunde(file.conn(), &texte, "Zählung nach Pause"));
    assert!(
        alle.is_empty(),
        "{} Abfrage(n) der gemeinsamen Zählung durchlaufen ohne `links_target` eine Tabelle je Zeile:\n\n{}",
        alle.len(),
        alle.join("\n\n")
    );
    // Abdeckung: jeder Tab der Registry mit zählbarem Filter hat Zahlen geliefert.
    for t in &tabs {
        assert!(
            counts.iter().any(|c| c.tab == t.id) || t.filters.is_empty() || t.is_stub(),
            "Tab {} fehlt in der Zählung",
            t.id
        );
    }
}

// spec: UI-145
#[test]
fn jeder_filter_jedes_tabs_ohne_link_index_hat_keinen_durchlauf_je_zeile() {
    let dir = tempfile::tempdir().unwrap();
    let file = crawl_datei(dir.path(), "filter-ohne", false);
    let cfg = profil();
    let tabs = registry(&file, &cfg);
    let schema = tabellen(file.conn());
    let mut alle = Vec::new();
    let mut geprueft = 0;
    for t in &tabs {
        for f in &t.filters {
            let Ok(p) = plan_in(&tabs, &ViewQuery::new(t.id, f.id), &cfg) else {
                continue;
            };
            // Zählabfrage eines Filters: Grundmenge des Tabs und Filterprädikat.
            let sql = format!(
                "SELECT COUNT(*) FROM {URLS_FROM} WHERE ({}) AND ({})",
                p.population_sql, p.filter_sql
            );
            geprueft += 1;
            let plan = abfrageplan(file.conn(), &sql);
            let treffer = durchlaeufe_je_zeile(&plan, &|n| ist_tabelle(&schema, &sql, n));
            if !treffer.is_empty() {
                alle.push(format!(
                    "{} / {}: {}\nPlan:\n{}",
                    t.id,
                    f.id,
                    treffer.join("; "),
                    plan_als_text(&plan)
                ));
            }
        }
    }
    assert!(geprueft > 100, "zu wenige Filter geprüft: {geprueft}");
    assert!(
        alle.is_empty(),
        "{} von {geprueft} Filterzählern durchlaufen ohne `links_target` eine Tabelle je Zeile:\n\n{}",
        alle.len(),
        alle.join("\n\n")
    );
}

// spec: UI-145
#[test]
fn tabellen_views_ohne_link_index_haben_keinen_durchlauf_je_zeile() {
    spur::einrichten();
    let dir = tempfile::tempdir().unwrap();
    let file = crawl_datei(dir.path(), "views-ohne", false);
    let cfg = profil();
    let tabs = registry(&file, &cfg);
    let mut alle = Vec::new();
    for t in &tabs {
        for f in &t.filters {
            let (_, texte) = spur::mitschneiden(|| {
                let mut q = ViewQuery::new(t.id, f.id);
                q.limit = 500;
                let _ = query_view_in(&tabs, &file, &cfg, &q);
            });
            // Gemessen (messung_psi_error_*): die Spalte „PSI Error“ der Tabs PageSpeed und Mobile über `api_errors`.
            let gemessen =
                |tabelle: &str| matches!(t.id, "PageSpeed" | "Mobile") && tabelle == "api_errors";
            alle.extend(befunde_mit(
                file.conn(),
                &texte,
                &format!("{} / {}", t.id, f.id),
                &gemessen,
            ));
        }
    }
    assert!(
        alle.is_empty(),
        "{} Abfrage(n) von Tabellen-Views durchlaufen ohne `links_target` eine Tabelle je Zeile:\n\n{}",
        alle.len(),
        alle.join("\n\n")
    );
}

// ---------------------------------------------------------------------------------------------------------------
// Kriterium 2: gleiche Zahlen mit und ohne `links_target`, G von Hand

fn zahlen(counts: &[FilterCount]) -> BTreeMap<(String, String), (Option<u64>, String)> {
    counts
        .iter()
        .map(|c| {
            (
                (c.tab.clone(), c.filter.clone()),
                (c.count, format!("{:?}", c.state)),
            )
        })
        .collect()
}

// spec: UI-145
// spec: UI-018
#[test]
fn zahlen_aller_tabs_und_filter_sind_ohne_link_index_dieselben() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = profil();
    let mit = crawl_datei(dir.path(), "gleich-mit", true);
    let ohne = crawl_datei(dir.path(), "gleich-ohne", false);
    let tabs_mit = registry(&mit, &cfg);
    let tabs_ohne = registry(&ohne, &cfg);
    let z_mit = zahlen(&filter_counts_in(&tabs_mit, &mit, &cfg).unwrap());
    let z_ohne = zahlen(&filter_counts_in(&tabs_ohne, &ohne, &cfg).unwrap());
    assert!(z_mit.len() > 100, "zu wenige Filter: {}", z_mit.len());
    let abweichend: Vec<String> = z_mit
        .keys()
        .chain(z_ohne.keys())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .filter(|k| z_mit.get(*k) != z_ohne.get(*k))
        .map(|k| {
            format!(
                "{} / {}: mit {:?}, ohne {:?}",
                k.0,
                k.1,
                z_mit.get(k),
                z_ohne.get(k)
            )
        })
        .collect();
    assert!(
        abweichend.is_empty(),
        "Zahlen ohne `links_target` weichen ab:\n{}",
        abweichend.join("\n")
    );
    // Dieselben URLs je Tab und Filter (Tabellen-Views).
    let mut abweichend = Vec::new();
    for t in &tabs_mit {
        for f in &t.filters {
            let mut q = ViewQuery::new(t.id, f.id);
            q.limit = 1;
            if query_view_in(&tabs_mit, &mit, &cfg, &q).is_err() {
                continue;
            }
            let a = zeilen(&tabs_mit, &mit, &cfg, t.id, f.id);
            let b = zeilen(&tabs_ohne, &ohne, &cfg, t.id, f.id);
            if a != b {
                abweichend.push(format!("{} / {}: mit {a:?}, ohne {b:?}", t.id, f.id));
            }
        }
    }
    assert!(
        abweichend.is_empty(),
        "URLs ohne `links_target` weichen ab:\n{}",
        abweichend.join("\n")
    );
}

// spec: UI-145
// spec: AI-039 [M4]
#[test]
fn ai_decisions_zeigt_mit_und_ohne_link_index_genau_die_grundmenge_g() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = profil();
    for index in [true, false] {
        let file = crawl_datei(dir.path(), &format!("g-{index}"), index);
        let tabs = registry(&file, &cfg);
        let rows = zeilen(&tabs, &file, &cfg, "AI Decisions", "All");
        assert_eq!(
            ohne_unklare(&rows),
            G.to_vec(),
            "Grundmenge G (links_target = {index}); Zeilen {rows:?}"
        );
        let all = filter_counts_in(&tabs, &file, &cfg)
            .unwrap()
            .into_iter()
            .find(|c| c.tab == "AI Decisions" && c.filter == "All")
            .and_then(|c| c.count)
            .expect("Zähler „AI Decisions: All“");
        assert_eq!(
            all,
            rows.len() as u64,
            "Zähler und Tabelle „AI Decisions“ (links_target = {index})"
        );
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Ergänzung: Grundmenge „AI Decisions“ mit `links_target` je URL über den Index, ohne höchstens ein Durchlauf

fn ai_abfragen(file: &CrawlFile, cfg: &CrawlConfig) -> (Vec<String>, Vec<String>) {
    spur::einrichten();
    let tabs = registry(file, cfg);
    ai_tab(&tabs);
    // Nur der Tab „AI Decisions“, damit die mitgeschnittenen Zählabfragen allein seine sind.
    let tab: Vec<TabDef> = registry(file, cfg)
        .into_iter()
        .filter(|t| t.id == "AI Decisions")
        .collect();
    let (_, zaehlung) = spur::mitschneiden(|| filter_counts_in(&tab, file, cfg).unwrap());
    let (_, view) = spur::mitschneiden(|| {
        let mut q = ViewQuery::new("AI Decisions", "All");
        q.limit = 500;
        query_view_in(&tabs, file, cfg, &q).unwrap()
    });
    let nur_links = |v: Vec<String>| -> Vec<String> {
        let mut v: Vec<String> = v
            .into_iter()
            .filter(|s| ist_lesende_abfrage(s) && !aliase(s, "links").is_empty())
            .collect();
        v.dedup();
        v
    };
    (nur_links(zaehlung), nur_links(view))
}

// spec: UI-145
// spec: AI-039 [M4]
#[test]
fn ai_decisions_mit_link_index_sucht_je_url_ueber_den_index() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = profil();
    let file = crawl_datei(dir.path(), "ai-mit", true);
    let (zaehlung, view) = ai_abfragen(&file, &cfg);
    assert!(
        !zaehlung.is_empty(),
        "keine Zählabfrage über `links` mitgeschnitten"
    );
    assert!(
        !view.is_empty(),
        "keine View-Abfrage über `links` mitgeschnitten"
    );
    for (art, texte) in [("Zählung", &zaehlung), ("Tabellen-View", &view)] {
        for sql in texte {
            let plan = abfrageplan(file.conn(), sql);
            let namen = aliase(sql, "links");
            let scans = durchlaeufe_von(&plan, &namen);
            assert!(
                scans.is_empty(),
                "{art}: Durchlauf über `links` bzw. `links_target` trotz Index: {scans:?}\nSQL: {}\nPlan:\n{}",
                kurz(sql),
                plan_als_text(&plan)
            );
            assert!(
                plan.iter().any(|k| k.detail.starts_with("SEARCH ")
                    && k.detail.contains("INDEX links_target (target_id=?")),
                "{art}: keine Suche je URL über `links_target`\nSQL: {}\nPlan:\n{}",
                kurz(sql),
                plan_als_text(&plan)
            );
        }
    }
}

// spec: UI-145
// spec: AI-039 [M4]
#[test]
fn ai_decisions_ohne_link_index_hoechstens_ein_durchlauf_je_abfrage() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = profil();
    let file = crawl_datei(dir.path(), "ai-ohne", false);
    let (zaehlung, view) = ai_abfragen(&file, &cfg);
    assert!(
        !zaehlung.is_empty(),
        "keine Zählabfrage über `links` mitgeschnitten"
    );
    assert!(
        !view.is_empty(),
        "keine View-Abfrage über `links` mitgeschnitten"
    );
    for (art, texte) in [("Zählung", &zaehlung), ("Tabellen-View", &view)] {
        for sql in texte {
            let plan = abfrageplan(file.conn(), sql);
            let je_zeile =
                durchlaeufe_je_zeile(&plan, &|n| ist_tabelle(&tabellen(file.conn()), sql, n));
            assert!(
                je_zeile.is_empty(),
                "{art}: Durchlauf je Zeile ohne Index: {je_zeile:?}\nSQL: {}\nPlan:\n{}",
                kurz(sql),
                plan_als_text(&plan)
            );
            let scans = durchlaeufe_von(&plan, &aliase(sql, "links"));
            assert!(
                scans.len() <= 1,
                "{art}: {} Durchläufe über `links` in einer Abfrage\nSQL: {}\nPlan:\n{}",
                scans.len(),
                kurz(sql),
                plan_als_text(&plan)
            );
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Ergänzung: Eingabe der KI-Warteschlange

fn seiten(file: &CrawlFile, cfg: &CrawlConfig) -> (Vec<i64>, Vec<String>) {
    spur::einrichten();
    let (seiten, texte) =
        spur::mitschneiden(|| os_engine::ai_input::load_pages(file.path(), cfg).unwrap());
    let mut ids: Vec<i64> = seiten.iter().map(|p| p.url_id).collect();
    ids.sort_unstable();
    (ids, texte)
}

// spec: UI-145
// spec: AI-039 [M4]
#[test]
fn ki_warteschlange_liest_mit_und_ohne_link_index_dieselben_seiten_der_grundmenge() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = profil();
    let mit = crawl_datei(dir.path(), "queue-mit", true);
    let ohne = crawl_datei(dir.path(), "queue-ohne", false);
    let (a, _) = seiten(&mit, &cfg);
    let (b, _) = seiten(&ohne, &cfg);
    assert_eq!(
        a, b,
        "Eingabe der KI-Warteschlange mit und ohne `links_target`"
    );
    assert_eq!(
        ohne_unklare(&a),
        G.to_vec(),
        "Eingabe der KI-Warteschlange = Grundmenge G"
    );
    // Fortsetzen eines Crawls, KI-Lauf, Kostenschätzung lesen über denselben Leser der Warteschlange.
    let loader = os_engine::ai_input::page_loader();
    let mut c: Vec<i64> = loader(ohne.path(), &cfg)
        .unwrap()
        .iter()
        .map(|p| p.url_id)
        .collect();
    c.sort_unstable();
    assert_eq!(c, b, "Leser der Warteschlange (page_loader)");
}

// spec: UI-145
#[test]
fn ki_warteschlange_ohne_link_index_hat_keinen_durchlauf_je_zeile() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = profil();
    let file = crawl_datei(dir.path(), "queue-plan-ohne", false);
    let (_, texte) = seiten(&file, &cfg);
    let ueber_links: Vec<&String> = texte
        .iter()
        .filter(|s| ist_lesende_abfrage(s) && !aliase(s, "links").is_empty())
        .collect();
    assert!(
        !ueber_links.is_empty(),
        "keine Abfrage über `links` mitgeschnitten ({} Texte)",
        texte.len()
    );
    let alle = befunde(file.conn(), &texte, "KI-Warteschlange");
    assert!(
        alle.is_empty(),
        "Eingabe der KI-Warteschlange durchläuft ohne `links_target` eine Tabelle je Zeile:\n\n{}",
        alle.join("\n\n")
    );
    for sql in ueber_links {
        let plan = abfrageplan(file.conn(), sql);
        let scans = durchlaeufe_von(&plan, &aliase(sql, "links"));
        assert!(
            scans.len() <= 1,
            "{} Durchläufe über `links` in einer Abfrage\nSQL: {}\nPlan:\n{}",
            scans.len(),
            kurz(sql),
            plan_als_text(&plan)
        );
    }
}

// spec: UI-145
#[test]
fn ki_warteschlange_mit_link_index_sucht_je_url_ueber_den_index() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = profil();
    let file = crawl_datei(dir.path(), "queue-plan-mit", true);
    let (_, texte) = seiten(&file, &cfg);
    let ueber_links: Vec<&String> = texte
        .iter()
        .filter(|s| ist_lesende_abfrage(s) && !aliase(s, "links").is_empty())
        .collect();
    assert!(
        !ueber_links.is_empty(),
        "keine Abfrage über `links` mitgeschnitten"
    );
    for sql in ueber_links {
        let plan = abfrageplan(file.conn(), sql);
        let scans = durchlaeufe_von(&plan, &aliase(sql, "links"));
        assert!(
            scans.is_empty(),
            "Durchlauf über `links` bzw. `links_target` trotz Index: {scans:?}\nSQL: {}\nPlan:\n{}",
            kurz(sql),
            plan_als_text(&plan)
        );
        assert!(
            plan.iter().any(|k| k.detail.starts_with("SEARCH ")
                && k.detail.contains("INDEX links_target (target_id=?")),
            "keine Suche je URL über `links_target`\nSQL: {}\nPlan:\n{}",
            kurz(sql),
            plan_als_text(&plan)
        );
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Messung ungewisser Stellen: Durchlaufschritte bei wachsender äußerer Menge und wachsender Tabelle

/// Crawl-Datei mit `seiten` internen HTML-Seiten (Status 200), je einem PSI-Fehler in `api_errors` und `polster`
/// weiteren PSI-Fehlern zu URLs außerhalb des Crawls (wachsende Tabelle ohne wachsende äußere Menge).
fn psi_datei(dir: &Path, name: &str, seiten: i64, polster: i64) -> CrawlFile {
    // Wie in `crawl_datei`: Mitschnitt vor dem Öffnen der Verbindung einhängen.
    spur::einrichten();
    let at = Timestamp::from_db("2026-12-11T08:00:00.000Z").unwrap();
    let init = CrawlInit {
        crawl_id: os_model::IdSource::new_crawl_id(&os_model::SeededIds::new(1212), at),
        mode: CrawlMode::Spider,
        start_url: Some(format!("{HOST}/")),
        list_source: None,
        project: "Abnahme UI-145".into(),
        name: name.into(),
        config: profil(),
        created_at: at,
    };
    let file = CrawlFile::create(
        &dir.join(format!("{name}.ospider")),
        &init,
        StorageProfile::Balanced,
    )
    .unwrap();
    let tx = file.conn().unchecked_transaction().unwrap();
    {
        let mut url = tx
            .prepare(
                "INSERT INTO urls (id, url, address, origin, is_internal, state, discovered_via, folder_depth, \
                 url_length, status_code, content_type, content_class, in_tables, indexability, crawl_timestamp) \
                 VALUES (?1, ?2, ?2, ?3, 1, 'done', 'link', 1, 20, 200, 'text/html', 'HTML', 1, 'Indexable', \
                 '2026-12-11T08:00:00.000Z')",
            )
            .unwrap();
        let mut fehler = tx
            .prepare(
                "INSERT INTO api_errors (source, url, code, message, at) \
                 VALUES ('psi', ?1, '500', 'Unable to process request', '2026-12-11T08:00:00Z')",
            )
            .unwrap();
        for id in 1..=seiten {
            let a = format!("{HOST}/p{id}");
            url.execute(rusqlite::params![id, a, HOST]).unwrap();
            fehler.execute([&a]).unwrap();
        }
        for k in 1..=polster {
            fehler.execute([format!("{HOST}/ausserhalb{k}")]).unwrap();
        }
    }
    tx.commit().unwrap();
    file.set_meta("state", "Paused").unwrap();
    os_store::link_index::drop_index(file.conn()).unwrap();
    file
}

/// Durchlaufschritte (`SQLITE_STMTSTATUS_FULLSCAN_STEP`) einer vollständig ausgeführten Abfrage.
fn schritte(conn: &Connection, sql: &str) -> i64 {
    let mut stmt = conn.prepare(sql).unwrap();
    {
        let mut rows = stmt.raw_query();
        while rows.next().unwrap().is_some() {}
    }
    i64::from(stmt.get_status(rusqlite::StatementStatus::FullscanStep))
}

const KLEIN: i64 = 50;
const GROSS: i64 = 100;
const POLSTER: i64 = 2_000;

/// Misst `abfragen` (liefert die auszuführenden SQL-Texte zu einer Datei) auf vier Dateien und gibt die Schritte sowie
/// den Zuwachs je zusätzlicher äußerer Zeile und zusätzlicher Tabellenzeile zurück: rund 0 bei „Summe“, ≥ 1 bei
/// „Produkt“ (ein Durchlauf der Tabelle je äußerer Zeile).
fn messen(
    name: &str,
    abfragen: &dyn Fn(&CrawlFile) -> Vec<String>,
) -> (BTreeMap<(i64, i64), i64>, f64) {
    let dir = tempfile::tempdir().unwrap();
    let mut s = BTreeMap::new();
    for (n, p) in [(KLEIN, 0), (GROSS, 0), (KLEIN, POLSTER), (GROSS, POLSTER)] {
        let file = psi_datei(dir.path(), &format!("{name}-{n}-{p}"), n, p);
        let texte = abfragen(&file);
        assert!(!texte.is_empty(), "{name}: keine Abfrage zu messen");
        let summe: i64 = texte.iter().map(|sql| schritte(file.conn(), sql)).sum();
        s.insert((n, p), summe);
    }
    let zuwachs = (s[&(GROSS, POLSTER)] - s[&(KLEIN, POLSTER)]) - (s[&(GROSS, 0)] - s[&(KLEIN, 0)]);
    let je = zuwachs as f64 / ((GROSS - KLEIN) * POLSTER) as f64;
    (s, je)
}

/// Die Abfragen der Tabellen-View `tab`/„All“ über `api_errors`, wie der Kern sie ausführt (Mitschnitt).
fn view_abfragen(tab: &'static str) -> impl Fn(&CrawlFile) -> Vec<String> {
    move |file: &CrawlFile| {
        spur::einrichten();
        let cfg = profil();
        let tabs = registry(file, &cfg);
        let (seite, texte) = spur::mitschneiden(|| {
            let mut q = ViewQuery::new(tab, "All");
            q.limit = 500;
            q.columns = ColumnSelection::All;
            query_view_in(&tabs, file, &cfg, &q).unwrap()
        });
        assert!(seite.total > 0, "{tab}: leere Ansicht");
        let mut v: Vec<String> = texte
            .into_iter()
            .filter(|s| ist_lesende_abfrage(s) && s.contains("api_errors"))
            .collect();
        v.dedup();
        v
    }
}

/// Alte, korrelierte Form der Spalte „PSI Error“ (jüngster Fehler je URL), von Hand: Gegenprobe der Messung.
const PSI_KORRELIERT: &str = "SELECT u.id, (SELECT TRIM(COALESCE(e.code, '') || ' ' || e.message) FROM api_errors e \
     WHERE e.source = 'psi' AND e.url = u.url ORDER BY e.id DESC LIMIT 1) FROM urls u WHERE u.is_internal = 1";
/// Korreliertes, materialisiertes Zwischenergebnis (hängt von `u` ab): Gegenprobe für die Messung ungewisser Stellen.
const PSI_MATERIALISIERT_KORRELIERT: &str = "SELECT u.id, (WITH x AS MATERIALIZED (SELECT e.id FROM api_errors e \
     WHERE e.source = 'psi' AND e.url = u.url) SELECT COUNT(*) FROM x) FROM urls u WHERE u.is_internal = 1";

// spec: UI-145
#[test]
fn messung_gegenprobe_korrelierte_formen_wachsen_mit_dem_produkt() {
    for sql in [PSI_KORRELIERT, PSI_MATERIALISIERT_KORRELIERT] {
        let (s, je) = messen("gegenprobe", &|_| vec![sql.to_string()]);
        eprintln!("Gegenprobe: Schritte {s:?}, je Zeile und Tabellenzeile {je:.4}\n{sql}");
        assert!(
            je >= 0.5,
            "Gegenprobe muss je äußerer Zeile die Tabelle durchlaufen: {je:.3} Schritte je Zeile und Tabellenzeile, {s:?}\n{sql}"
        );
    }
    // Plantext: die alte Form ist sicher gemeldet; die materialisierte Form ist ungewiss oder sicher gemeldet.
    let dir = tempfile::tempdir().unwrap();
    let file = psi_datei(dir.path(), "gegenprobe-plan", 3, 3);
    let t = tabellen(file.conn());
    let plan = abfrageplan(file.conn(), PSI_KORRELIERT);
    assert!(
        !durchlaeufe_je_zeile(&plan, &|n| ist_tabelle(&t, PSI_KORRELIERT, n)).is_empty(),
        "alte Form nicht gemeldet:\n{}",
        plan_als_text(&plan)
    );
    let plan = abfrageplan(file.conn(), PSI_MATERIALISIERT_KORRELIERT);
    let ist = |n: &str| ist_tabelle(&t, PSI_MATERIALISIERT_KORRELIERT, n);
    assert!(
        !durchlaeufe_je_zeile(&plan, &ist).is_empty()
            || !ungewiss_materialisiert(&plan, &ist).is_empty(),
        "korreliertes Zwischenergebnis weder gemeldet noch ungewiss:\n{}",
        plan_als_text(&plan)
    );
}

// spec: UI-145
#[test]
fn messung_psi_error_pagespeed_waechst_nur_mit_der_summe() {
    let (s, je) = messen("pagespeed", &view_abfragen("PageSpeed"));
    eprintln!("PageSpeed / All: Schritte {s:?}, je Zeile und Tabellenzeile {je:.4}");
    assert!(
        je < 0.05,
        "PageSpeed / All durchläuft `api_errors` je Zeile: {je:.3} Schritte je Zeile und Tabellenzeile, {s:?}"
    );
}

// spec: UI-145
#[test]
fn messung_psi_error_mobile_waechst_nur_mit_der_summe() {
    let (s, je) = messen("mobile", &view_abfragen("Mobile"));
    eprintln!("Mobile / All: Schritte {s:?}, je Zeile und Tabellenzeile {je:.4}");
    assert!(
        je < 0.05,
        "Mobile / All durchläuft `api_errors` je Zeile: {je:.3} Schritte je Zeile und Tabellenzeile, {s:?}"
    );
}

/// Wert der Spalte `spalte` je URL-Kennung in der Ansicht `tab`/„All“.
fn spalte(file: &CrawlFile, tab: &str, spalte: &str) -> BTreeMap<i64, String> {
    let cfg = profil();
    let tabs = registry(file, &cfg);
    let mut q = ViewQuery::new(tab, "All");
    q.limit = 500;
    q.columns = ColumnSelection::All;
    let seite = query_view_in(&tabs, file, &cfg, &q).unwrap();
    let i = seite
        .columns
        .iter()
        .position(|c| c == spalte)
        .unwrap_or_else(|| panic!("{tab}: Spalte {spalte} fehlt: {:?}", seite.columns));
    seite
        .row_keys
        .iter()
        .zip(&seite.rows)
        .map(|(k, r)| {
            let v = match &r[i] {
                os_model::Value::Text(t) => t.clone(),
                os_model::Value::Null => String::new(),
                other => format!("{other:?}"),
            };
            (k.0, v)
        })
        .collect()
}

// spec: UI-145
// spec: INTEG-143
// spec: TECH-230
#[test]
fn psi_error_zeigt_code_und_meldung_des_juengsten_fehlers() {
    // 04 INTEG-143: `PSI Error` = Code und Meldung des Fehlers, der nach allen Wiederholungen besteht (der jüngste);
    // erschöpftes Kontingent als `Quota exceeded: <Meldung>`; Fehler anderer Quellen gehören nicht dazu.
    let dir = tempfile::tempdir().unwrap();
    let file = psi_datei(dir.path(), "psi-wert", 0, 0);
    file.conn()
        .execute_batch(&format!(
            "INSERT INTO urls (id, url, address, origin, is_internal, state, discovered_via, folder_depth, url_length,
               status_code, content_type, content_class, in_tables, indexability) VALUES
               (1, '{HOST}/e1', '{HOST}/e1', '{HOST}', 1, 'done', 'link', 1, 20, 200, 'text/html', 'HTML', 1, 'Indexable'),
               (2, '{HOST}/e2', '{HOST}/e2', '{HOST}', 1, 'done', 'link', 1, 20, 200, 'text/html', 'HTML', 1, 'Indexable'),
               (3, '{HOST}/ok', '{HOST}/ok', '{HOST}', 1, 'done', 'link', 1, 20, 200, 'text/html', 'HTML', 1, 'Indexable');
             INSERT INTO api_errors (id, source, url, code, message, at) VALUES
               (1, 'psi', '{HOST}/e1', '500', 'Alt', '2026-12-11T08:00:00Z'),
               (2, 'psi', '{HOST}/e2', '500', 'Unable to process request', '2026-12-11T08:00:30Z'),
               (3, 'psi', '{HOST}/e1', 'ERRORED_DOCUMENT_REQUEST', 'Neu', '2026-12-11T08:01:00Z'),
               (4, 'psi', '{HOST}/e2', '429', 'Quota exceeded', '2026-12-11T08:02:00Z'),
               (5, 'gsc', '{HOST}/ok', '500', 'Fremde Quelle', '2026-12-11T08:03:00Z');"
        ))
        .unwrap();
    let ps = spalte(&file, "PageSpeed", "PSI Error");
    assert_eq!(
        ps.get(&1).map(String::as_str),
        Some("ERRORED_DOCUMENT_REQUEST Neu"),
        "{ps:?}"
    );
    assert!(
        ps.get(&2).is_some_and(|v| v.starts_with("Quota exceeded:")),
        "Kontingent: {ps:?}"
    );
    assert_eq!(
        ps.get(&3).map(String::as_str),
        Some(""),
        "ohne PSI-Fehler leer: {ps:?}"
    );
    let mobile = spalte(&file, "Mobile", "PSI Error");
    assert_eq!(
        mobile.get(&1).map(String::as_str),
        Some("ERRORED_DOCUMENT_REQUEST Neu"),
        "{mobile:?}"
    );
    // Ob eine URL ohne Mobile-Daten im Mobile-Tab steht, regelt dessen Grundmenge, nicht diese Spalte: falls ja, leer.
    assert!(
        mobile.get(&3).is_none_or(String::is_empty),
        "ohne PSI-Fehler leer: {mobile:?}"
    );
}
