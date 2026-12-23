//! Unabhängige Abnahmetests zu EV-01: Was in der bereinigten Kopie steht und was nicht (CLOUD-011).
//!
//! Erwartungen aus `docs/spec/12-evnxt.md`. Die Einstufung der Tabellen, Spalten, Metadaten und Header ist hier von Hand aus der
//! Spec und den `q_`-Sichten abgeleitet und benutzt keine Liste des Produkts.
// acceptance: independent

mod acceptance_ev01_support;
use acceptance_ev01_support::*;

use std::collections::BTreeSet;

use os_model::{CancelToken, CrawlConfig, SystemClock};
use os_store::share::{build_copy_with, CopyRequest, Phase, ShareError};
use os_store::{Migration, MIGRATIONS};
use rusqlite::types::Value;
use rusqlite::Connection;

/// Einstufung einer Text- oder Blob-Spalte einer Tabelle der Positivliste.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Use {
    /// Eine `q_`-Sicht liest sie: unverändert.
    Read,
    /// Kennzeichen oder Schlüssel: darf bleiben.
    Flag,
    /// Freitext, den keine Sicht liest: leer.
    Clear,
}
use Use::{Clear, Flag, Read};

/// Jede Textspalte der Positivliste. Eine neue Spalte lässt `every_column_…` fehlschlagen, bis sie hier steht.
const TEXT_COLUMNS: &[(&str, &[(&str, Use)])] = &[
    (
        "urls",
        &[
            ("url", Read),
            ("address", Read),
            ("origin", Flag),
            ("state", Read),
            ("not_crawled_reason", Flag),
            ("discovered_via", Flag),
            ("crawl_timestamp", Read),
            ("status", Read),
            ("no_response_reason", Flag),
            ("content_type", Read),
            ("content_class", Read),
            ("http_version", Read),
            ("last_modified_raw", Clear),
            ("last_modified", Read),
            ("redirect_url", Read),
            ("redirect_type", Read),
            ("hash_md5", Read),
            ("charset", Clear),
            ("robots_matched_line", Clear),
            ("robots_txt_url", Clear),
            ("title_1", Read),
            ("title_2", Clear),
            ("meta_desc_1", Read),
            ("meta_desc_2", Clear),
            ("meta_kw_1", Clear),
            ("meta_kw_2", Clear),
            ("h1_1", Read),
            ("h1_2", Clear),
            ("h2_1", Read),
            ("h2_2", Clear),
            ("canonical_url", Clear),
            ("indexability", Read),
            ("indexability_status", Read),
        ],
    ),
    ("url_counters", &[]),
    (
        "links",
        &[
            ("target_raw", Read),
            ("link_type", Read),
            ("anchor", Read),
            ("alt_text", Read),
            ("rel", Read),
            ("target_attr", Read),
            ("path_type", Read),
            ("link_path", Read),
            ("link_position", Read),
            ("link_origin", Read),
            ("uncrawlable_reason", Flag),
        ],
    ),
    (
        "canonicals",
        &[("source", Read), ("raw", Read), ("resolved", Read)],
    ),
    (
        "sitemaps",
        &[
            ("url", Read),
            ("kind", Read),
            ("found_via", Read),
            ("error", Read),
            ("final_url", Read),
        ],
    ),
    (
        "sitemap_entries",
        &[("loc_raw", Read), ("lastmod", Read), ("changefreq", Read)],
    ),
    (
        "robots_files",
        &[
            ("origin", Read),
            ("robots_url", Read),
            ("fetch_status", Read),
            ("body", Read),
            ("note", Clear),
            ("fetched_at", Read),
        ],
    ),
    (
        "trap_evidence",
        &[
            ("signal", Read),
            ("pattern", Read),
            ("detail", Read),
            ("examples", Read),
            ("first_seen_at", Read),
        ],
    ),
    ("url_flags", &[("flag", Read), ("value", Read)]),
    (
        "page_html",
        &[("encoding", Read), ("body", Read), ("compression", Read)],
    ),
    (
        "http_headers",
        &[("direction", Read), ("name", Read), ("value", Read)],
    ),
    ("crawl_config", &[("osconfig", Read), ("updated_at", Read)]),
    ("crawl_meta", &[("key", Read), ("value", Read)]),
];

/// Schlüssel aus `crawl_meta`, die `q_manifest` liest.
const MANIFEST_SOURCES: &[&str] = &[
    "schema_version",
    "openspider_version",
    "last_writer_version",
    "owner_kind",
    "crawl_id",
    "name",
    "project",
    "mode",
    "start_url",
    "list_source",
    "created_at",
    "started_at",
    "ended_at",
    "heartbeat_at",
    "state",
    "end_reason",
    "user_agent",
    "config_sha256",
    "analysis_state",
    "analysis_auto",
    "html_stored",
    "response_headers_stored",
    "private_targets",
    "private_targets_exceptions",
    "queue_remaining",
    "discarded_depth_limit",
    "discarded_folder_depth",
    "discarded_query_params",
    "discarded_url_length",
    "discarded_redirect_limit",
    "discarded_pattern_cap",
    "discarded_trap_guard",
    "discarded_session_guard",
    "blocked_robots_unreachable",
    "pages_truncated",
    "pages_links_capped",
    "hosts_given_up",
    "blocked_robots",
    "blocked_private_target",
    "trap_patterns",
    "restricted",
    "external_urls_checked",
    "external_urls_skipped",
    "skipped_images",
    "skipped_css",
    "skipped_javascript",
    "skipped_media",
];

/// Header der Kopie: TEAM-003 und die Zusätze aus CLOUD-011, in der Schreibweise der Spec.
const HEADERS: &[&str] = &[
    "Content-Type",
    "Content-Length",
    "Content-Encoding",
    "Content-Language",
    "Cache-Control",
    "Expires",
    "Age",
    "Date",
    "Last-Modified",
    "ETag",
    "Vary",
    "Server",
    "Location",
    "Link",
    "X-Robots-Tag",
    "Retry-After",
    "Strict-Transport-Security",
    "Content-Security-Policy",
    "Content-Security-Policy-Report-Only",
    "X-Content-Type-Options",
    "X-Frame-Options",
    "Referrer-Policy",
    "Permissions-Policy",
    "Cross-Origin-Opener-Policy",
    "Cross-Origin-Embedder-Policy",
    "Cross-Origin-Resource-Policy",
    "Access-Control-Allow-Origin",
    "Content-Disposition",
    "X-Powered-By",
    "Alt-Svc",
    "Refresh",
];

fn shared(table: &str) -> Option<&'static [(&'static str, Use)]> {
    TEXT_COLUMNS
        .iter()
        .find(|(t, _)| *t == table)
        .map(|(_, c)| *c)
}

fn is_text(kind: &str) -> bool {
    !matches!(kind, "INTEGER" | "REAL")
}

/// Ein Crawl, in dem jede Tabelle eine Zeile mit eigenen Markierungen in jeder Textspalte hat.
fn marked_crawl(config: CrawlConfig) -> Site {
    let site = Site::with_config(config);
    site.edit(|c| {
        for table in tables(c) {
            if table.starts_with("sqlite_")
                || matches!(table.as_str(), "crawl_config" | "crawl_meta")
            {
                continue;
            }
            let fixed: Vec<(&str, Value)> = match table.as_str() {
                "urls" => vec![
                    ("id", Value::Integer(1)),
                    ("url", text(format!("{START}{}", marker("urls", "url")))),
                    (
                        "address",
                        text(format!("{START}{}", marker("urls", "address"))),
                    ),
                    ("origin", text("https://example.org")),
                    ("state", text("done")),
                    ("content_class", text("HTML")),
                    ("status_code", Value::Integer(200)),
                ],
                "links" => vec![("id", Value::Integer(100))],
                "url_flags" => vec![("flag", text("trap_evidence"))],
                "robots_files" => vec![
                    ("origin", text("https://example.org")),
                    ("fetch_status", text("ok")),
                ],
                "page_html" => vec![
                    ("compression", text("zstd")),
                    (
                        "body_bytes",
                        Value::Integer(marker("page_html", "body").len() as i64),
                    ),
                    ("truncated", Value::Integer(0)),
                    (
                        "body",
                        Value::Blob(zstd(marker("page_html", "body").as_bytes())),
                    ),
                ],
                "http_headers" => vec![
                    ("direction", text("response")),
                    ("name", text("ETag")),
                    ("position", Value::Integer(50)),
                ],
                _ => vec![],
            };
            fill_row(c, &table, &table, &fixed);
        }
        for key in [
            "name",
            "project",
            "list_source",
            "generator",
            "next_url_id",
            "paused_at",
            "analysis_at",
            "social_captured",
            "import_path",
            "kuenftiger_schluessel",
        ] {
            c.execute(
                "INSERT OR REPLACE INTO crawl_meta VALUES (?1, ?2)",
                [key, &marker("crawl_meta", key)],
            )
            .unwrap();
        }
        c.execute(
            "INSERT OR REPLACE INTO crawl_meta VALUES ('owner_pid', '')",
            [],
        )
        .unwrap();
        // Gelöschte Inhalte liegen in freien Seiten der Datei.
        c.execute_batch("PRAGMA secure_delete=OFF;").unwrap();
        for i in 0..400 {
            c.execute(
                "INSERT INTO crawl_events(at,kind,code,message) VALUES ('x','x','x',?1)",
                [format!(
                    "{} {i} {}",
                    marker("frei", "geloescht"),
                    "x".repeat(400)
                )],
            )
            .unwrap();
        }
        c.execute("DELETE FROM crawl_events WHERE at='x'", [])
            .unwrap();
        c.execute_batch("ANALYZE;").unwrap();
    });
    site
}

// spec: CLOUD-011
// acceptance: independent
// Jede Tabelle ist eingestuft: Positivliste oder leer; auch die von SQLite angelegten.
#[test]
fn every_table_outside_the_list_is_empty() {
    let site = marked_crawl(CrawlConfig::default());
    let original = open(&site.file);
    let received = site.copy();
    assert_eq!(
        tables(&received.conn)
            .into_iter()
            .filter(|t| !t.starts_with("sqlite_"))
            .collect::<Vec<_>>(),
        tables(&original)
            .into_iter()
            .filter(|t| !t.starts_with("sqlite_"))
            .collect::<Vec<_>>(),
        "das Schema bleibt vollständig"
    );
    for table in tables(&original) {
        let count = format!("SELECT COUNT(*) FROM \"{table}\"");
        let before: i64 = original.query_row(&count, [], |r| r.get(0)).unwrap();
        assert!(
            before > 0,
            "{table} ist im Original leer; der Test prüft nichts"
        );
    }
    for table in tables(&received.conn) {
        let after = received.count(&format!("SELECT COUNT(*) FROM \"{table}\""));
        if shared(&table).is_some() {
            assert!(after > 0, "{table} fehlt in der Kopie");
        } else {
            assert_eq!(after, 0, "{table} steht nicht auf der Positivliste");
        }
    }
    for (table, _) in TEXT_COLUMNS {
        assert!(tables(&original).iter().any(|t| t == table), "{table}");
    }
}

// spec: CLOUD-011
// acceptance: independent
// Eine neue Textspalte in einer geteilten Tabelle verlangt eine Einstufung.
#[test]
fn every_column_of_the_shared_tables_is_classified() {
    let site = Site::new();
    let conn = open(&site.file);
    for (table, known) in TEXT_COLUMNS {
        let actual: BTreeSet<String> = columns(&conn, table)
            .into_iter()
            .filter(|(_, kind)| is_text(kind))
            .map(|(name, _)| name)
            .collect();
        let known: BTreeSet<String> = known.iter().map(|(n, _)| n.to_string()).collect();
        assert_eq!(actual, known, "Textspalten von {table}");
    }
}

// spec: CLOUD-011
// acceptance: independent
// Jede Tabelle, jede Textspalte und jedes Textfeld der Konfiguration trägt eine Markierung; in der Kopie stehen nur die der
// Positivliste, geprüft über alle Spalten und als Bytesuche über die rohe Datei.
#[test]
fn only_listed_markers_reach_the_copy() {
    let (config, skipped) = marked_config();
    assert_eq!(skipped, Vec::<String>::new(), "Felder ohne Markierung");
    let site = marked_crawl(config);

    let mut required = BTreeSet::new();
    let mut tolerated = BTreeSet::new();
    for (table, columns) in TEXT_COLUMNS {
        for (column, usage) in *columns {
            match usage {
                Read => required.insert(marker(table, column)),
                Flag => tolerated.insert(marker(table, column)),
                Clear => false,
            };
        }
    }
    let config_text = open(&site.file)
        .query_row("SELECT osconfig FROM crawl_config", [], |r| {
            r.get::<_, String>(0)
        })
        .unwrap();
    let all_config = markers_in(config_text.as_bytes());
    assert!(
        all_config.len() > 60,
        "zu wenige Markierungen: {all_config:?}"
    );
    let kept_config: BTreeSet<String> = all_config
        .iter()
        .filter(|m| {
            let path = m.trim_start_matches("MRK_cfg.");
            [
                "generator",
                "scope.",
                "spider.",
                "limits.",
                "speed.",
                "user_agent.",
                "extraction.",
                "rendering.viewport.",
            ]
            .iter()
            .any(|p| path.starts_with(p))
                || (path.starts_with("robots.") && !path.starts_with("robots.custom_files"))
        })
        .cloned()
        .collect();
    assert!(!kept_config.is_empty());

    let original_raw = std::fs::read(&site.file).unwrap();
    let received = site.copy();
    let found: BTreeSet<String> = received
        .contents()
        .iter()
        .flat_map(|(_, _, value)| markers_in(value))
        .collect();

    // Spalten mit festem Wert tragen keine Markierung.
    let written: BTreeSet<String> = contents(&open(&site.file))
        .iter()
        .flat_map(|(_, _, value)| markers_in(value))
        .collect();
    let required: BTreeSet<String> = required.intersection(&written).cloned().collect();
    assert!(required.len() > 40, "{}", required.len());

    let allowed: BTreeSet<String> = required
        .iter()
        .chain(&tolerated)
        .chain(&kept_config)
        .cloned()
        .collect();
    let extra: Vec<_> = found.difference(&allowed).collect();
    assert!(extra.is_empty(), "nicht erlaubt in der Kopie: {extra:?}");
    let missing: Vec<_> = required
        .union(&kept_config)
        .filter(|m| !found.contains(*m))
        .collect();
    assert!(missing.is_empty(), "fehlt in der Kopie: {missing:?}");

    let mut checked = 0;
    for forbidden in written
        .difference(&allowed)
        .chain([&marker("frei", "geloescht")])
    {
        // Im Original stehen sie (der Quelltext ist komprimiert, alles andere lesbar).
        checked += usize::from(contains(&original_raw, forbidden));
        assert!(
            !contains(&received.raw, forbidden),
            "{forbidden} steht in den rohen Bytes"
        );
    }
    assert!(
        checked > 150,
        "nur {checked} Markierungen im Original gefunden"
    );
    assert!(contains(&original_raw, &marker("frei", "geloescht")));
}

// spec: CLOUD-011
// acceptance: independent
// Eine künftige Tabelle ist leer, bis die Spec sie nennt.
#[test]
fn a_future_table_is_empty() {
    let site = Site::new();
    let mut migrations = MIGRATIONS.to_vec();
    migrations.push(Migration {
        version: MIGRATIONS.last().unwrap().version + 1,
        name: "kuenftig",
        sql: "CREATE TABLE kuenftige_tabelle(id INTEGER PRIMARY KEY, inhalt TEXT);
              INSERT INTO kuenftige_tabelle(inhalt) VALUES ('MRK_kuenftig.inhalt_KRM');
              CREATE TABLE \"Künftig \"\"zwei\"\"\"(inhalt TEXT) ;
              INSERT INTO \"Künftig \"\"zwei\"\"\" VALUES ('MRK_kuenftig.zwei_KRM');",
    });
    let copy = build_copy_with(
        &CopyRequest {
            source: &site.file,
            dest: &site.out().join("neu.zst"),
            secrets: &[],
            cancel: &CancelToken::new(),
            clock: &SystemClock,
            progress: &|_| {},
        },
        &migrations,
    )
    .unwrap();
    let received = Received::unpack(copy, &site.dir.path().join("empfangen"));
    assert_eq!(received.count("SELECT COUNT(*) FROM kuenftige_tabelle"), 0);
    assert_eq!(
        received.count("SELECT COUNT(*) FROM \"Künftig \"\"zwei\"\"\""),
        0
    );
    received.assert_absent("MRK_kuenftig");
}

// spec: CLOUD-011
// acceptance: independent
#[test]
fn metadata_keeps_only_what_the_manifest_reads() {
    let site = marked_crawl(CrawlConfig::default());
    site.edit(|c| {
        for key in MANIFEST_SOURCES {
            c.execute("INSERT OR IGNORE INTO crawl_meta VALUES (?1, '1')", [key])
                .unwrap();
        }
    });
    let received = site.copy();
    let mut kept = 0;
    for row in dump(&received.conn, "SELECT key, value FROM crawl_meta") {
        let (Value::Text(key), Value::Text(value)) = (&row[0], &row[1]) else {
            panic!("{row:?}")
        };
        assert!(MANIFEST_SOURCES.contains(&key.as_str()), "{key} = {value}");
        if ["name", "project", "list_source", "heartbeat_at"].contains(&key.as_str()) {
            assert_eq!(value, "", "{key}");
        }
        kept += 1;
    }
    assert!(kept >= MANIFEST_SOURCES.len() - 4, "{kept}");
}

// spec: CLOUD-011
// acceptance: independent
#[test]
fn only_listed_response_headers_are_kept() {
    let site = Site::new();
    let forbidden = [
        "Set-Cookie",
        "set-cookie2",
        "SET-COOKIE",
        "X-Internal-Token",
        "Authorization",
        "Proxy-Authorization",
        "Cookie",
        "X-Api-Key",
        "WWW-Authenticate",
        "Via",
        "X-Forwarded-For",
        "X-Amz-Request-Id",
        "Content-Type-X",
        "X-Content-Type",
        " ETag",
        "Set-Cookie ",
        "",
    ];
    site.edit(|c| {
        c.execute("DELETE FROM http_headers", []).unwrap();
        for (i, name) in HEADERS.iter().enumerate() {
            let value = marker("erlaubt", name);
            let name = match i % 3 {
                0 => name.to_string(),
                1 => name.to_uppercase(),
                _ => name.to_lowercase(),
            };
            add_header(c, 1, "response", i as i64, &name, &value);
            add_header(c, 1, "request", i as i64, &name, &marker("anfrage", &name));
        }
        for (i, name) in forbidden.iter().enumerate() {
            let value = marker("verboten", &i.to_string());
            add_header(c, 1, "response", 100 + i as i64, name, &value);
        }
    });
    let received = site.copy();
    assert_eq!(
        received.count("SELECT COUNT(*) FROM http_headers"),
        HEADERS.len() as i64
    );
    assert_eq!(
        received.count("SELECT COUNT(*) FROM q_response_headers"),
        HEADERS.len() as i64
    );
    for name in HEADERS {
        assert!(received.has(&marker("erlaubt", name)), "{name} fehlt");
    }
    received.assert_absent("MRK_verboten");
    received.assert_absent("MRK_anfrage");
}

/// Zugangsdaten der Fälle unten; keine davon darf in der Kopie stehen.
const CREDENTIALS: &[&str] = &[
    "nutzerxy",
    "NUTZERXY",
    "kennwort77",
    "KENNWORT77",
    "zweiter88",
    "geheim99",
];

/// Baut eine Kopie mit diesen Werten in einem Header und in der robots.txt und vergleicht beide mit dem erwarteten Text.
fn assert_redacted(cases: &[(&str, &str, &str)]) {
    let mut wrong = Vec::new();
    for (header, before, after) in cases {
        let site = Site::new();
        site.edit(|c| {
            add_header(c, 1, "response", 5, header, before);
            c.execute(
                "UPDATE robots_files SET body=?1 WHERE origin='https://example.org'",
                [format!(
                    "User-agent: *\nSitemap: {before}\nDisallow: /privat\n"
                )],
            )
            .unwrap();
        });
        let received = match site.build() {
            Ok(copy) => Received::unpack(copy, &site.dir.path().join("empfangen")),
            Err(e) => {
                wrong.push(format!("{before}: verweigert ({e})"));
                continue;
            }
        };
        let read = |sql: &str| dump(&received.conn, sql).remove(0).remove(0);
        let found = read("SELECT value FROM http_headers WHERE url_id=1 AND position=5");
        if found != text(*after) {
            wrong.push(format!("{header}: {found:?} statt {after:?}"));
        }
        let found = read("SELECT body FROM q_robots_files WHERE origin='https://example.org'");
        if found
            != text(format!(
                "User-agent: *\nSitemap: {after}\nDisallow: /privat\n"
            ))
        {
            wrong.push(format!("robots.txt: {found:?} statt {after:?}"));
        }
        for credential in CREDENTIALS {
            if contains(&received.raw, credential) || received.has(credential) {
                wrong.push(format!("{before}: {credential} steht in der Kopie"));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

// spec: CLOUD-011
// acceptance: independent
// Zugangsdaten in Adressen in Antwort-Headern und robots.txt: nur sie werden ersetzt, der Rest bleibt Zeichen für Zeichen.
#[test]
fn credentials_in_headers_and_robots_are_redacted() {
    assert_redacted(&[
        (
            "Location",
            "https://nutzerxy:kennwort77@example.org/x?a=1#b",
            "https://<entfernt>@example.org/x?a=1#b",
        ),
        ("Location", "https://nutzerxy@example.org", "https://<entfernt>@example.org"),
        ("Location", "https://:kennwort77@example.org/", "https://<entfernt>@example.org/"),
        (
            "Location",
            "HTTPS://NUTZERXY:KENNWORT77@Example.org:8443/X",
            "HTTPS://<entfernt>@Example.org:8443/X",
        ),
        (
            "Location",
            "ftp://nutzerxy:kennwort77@[::1]:21/datei",
            "ftp://<entfernt>@[::1]:21/datei",
        ),
        (
            "Location",
            "https://nutzerxy%40firma.de:kennwort77%3Ageheim99@example.org/",
            "https://<entfernt>@example.org/",
        ),
        (
            "Location",
            "https://nutzerxy%3Akennwort77@example.org/",
            "https://<entfernt>@example.org/",
        ),
        (
            "Location",
            "https://nutzerxy:kennwort77!$&'()*+,;=:geheim99@example.org/",
            "https://<entfernt>@example.org/",
        ),
        (
            "Location",
            "https://nutzerxy:kennwort77@geheim99@example.org/",
            "https://<entfernt>@example.org/",
        ),
        (
            "Location",
            "https://nutzerxy:kennwort77ä€ß@bücher.example/",
            "https://<entfernt>@bücher.example/",
        ),
        (
            "Location",
            "https://example.org/login?weiter=https://nutzerxy:kennwort77@example.org/x",
            "https://example.org/login?weiter=https://<entfernt>@example.org/x",
        ),
        (
            "Link",
            "<https://nutzerxy:kennwort77@example.org/a>; rel=\"canonical\", <https://zweiter88:geheim99@cdn.example.org/b>; rel=preload",
            "<https://<entfernt>@example.org/a>; rel=\"canonical\", <https://<entfernt>@cdn.example.org/b>; rel=preload",
        ),
        (
            "Refresh",
            "5; url=https://nutzerxy:kennwort77@example.org/",
            "5; url=https://<entfernt>@example.org/",
        ),
        (
            "Refresh",
            "0;URL='https://nutzerxy:kennwort77@example.org/'",
            "0;URL='https://<entfernt>@example.org/'",
        ),
        (
            "Content-Security-Policy",
            "default-src 'self' https://nutzerxy:kennwort77@cdn.example.org wss://zweiter88:geheim99@ws.example.org; img-src *",
            "default-src 'self' https://<entfernt>@cdn.example.org wss://<entfernt>@ws.example.org; img-src *",
        ),
        (
            "Content-Security-Policy-Report-Only",
            "report-uri https://nutzerxy:kennwort77@example.org/csp",
            "report-uri https://<entfernt>@example.org/csp",
        ),
    ]);
}

// spec: CLOUD-011
// acceptance: independent
// Schemalose Adressen (`//nutzer:kennwort@host`) sind ebenso Adressen mit Zugangsdaten.
#[test]
fn credentials_in_schemeless_addresses_are_redacted() {
    assert_redacted(&[
        (
            "Location",
            "//nutzerxy:kennwort77@example.org/x",
            "//<entfernt>@example.org/x",
        ),
        (
            "Link",
            "<//nutzerxy:kennwort77@example.org/a>; rel=preload",
            "<//<entfernt>@example.org/a>; rel=preload",
        ),
    ]);
}

// spec: CLOUD-011
// acceptance: independent
// „auch prozentkodiert“: eine ganze Adresse mit Zugangsdaten in der Query einer anderen. Die Form des Ersatzes ist offen, die
// Zugangsdaten dürfen nicht mitgehen, Ziel und Rest bleiben.
#[test]
fn credentials_in_percent_encoded_addresses_do_not_travel() {
    let mut wrong = Vec::new();
    for value in [
        "https://example.org/login?weiter=https%3A%2F%2Fnutzerxy%3Akennwort77%40ziel.example%2Fx&a=1",
        "https://example.org/login?weiter=https%3a%2f%2fnutzerxy%3akennwort77%40ziel.example%2fx&a=1",
        "https://example.org/login?weiter=https://nutzerxy:kennwort77%40ziel.example/x&a=1",
    ] {
        let site = Site::new();
        site.edit(|c| {
            add_header(c, 1, "response", 5, "Location", value);
            c.execute("UPDATE robots_files SET body='Sitemap: '||?1", [value])
                .unwrap();
        });
        match site.build() {
            Ok(copy) => {
                let received = Received::unpack(copy, &site.dir.path().join("empfangen"));
                for credential in ["nutzerxy", "kennwort77"] {
                    if received.has(credential) || contains(&received.raw, credential) {
                        wrong.push(format!("{value}: {credential} steht in der Kopie"));
                    }
                }
                let kept = received.has("https://example.org/login?weiter=")
                    && received.has("ziel.example")
                    && received.has("&a=1");
                if !kept {
                    wrong.push(format!("{value}: der übrige Text fehlt"));
                }
            }
            Err(e) => wrong.push(format!("{value}: verweigert ({e})")),
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

// spec: CLOUD-011
// acceptance: independent
// Ein `@` ohne Zugangsdaten bleibt: im Pfad, in der Query, in E-Mail-Adressen.
#[test]
fn an_at_sign_without_credentials_is_left_alone() {
    let same = [
        ("Location", "https://example.org/@name/x"),
        ("Location", "https://example.org/a:b@c"),
        ("Location", "https://example.org?mail=info@example.org"),
        ("Location", "https://example.org#name:x@y"),
        ("Location", "/wege/@name"),
        ("Link", "</bild@2x.png>; rel=preload; as=image"),
        ("Link", "<mailto:info@example.org>; rel=author"),
        ("Refresh", "5; url=https://example.org/ kontakt@example.org"),
        (
            "Location",
            "https://example.org/s.xml # kontakt@example.org",
        ),
    ];
    let cases: Vec<(&str, &str, &str)> = same.iter().map(|(h, v)| (*h, *v, *v)).collect();
    assert_redacted(&cases);
}

// spec: CLOUD-011
// acceptance: independent
// Die ganze robots.txt bleibt bis auf die Zugangsdaten unverändert, auch Zeilenenden und E-Mail-Adressen; das Original behält sie.
#[test]
fn only_the_credentials_of_a_robots_file_change() {
    let body = "# kontakt@example.org\r\nUser-agent: *\r\nDisallow: /@intern\r\n\
                Sitemap: https://nutzerxy:kennwort77@example.org/a.xml\r\n\
                Sitemap:https://zweiter88@example.org/b.xml\n# Ende: hilfe@example.org";
    let site = Site::new();
    site.edit(|c| {
        c.execute(
            "UPDATE robots_files SET body=?1 WHERE origin='https://example.org'",
            [body],
        )
        .unwrap();
    });
    let before = listing(site.file.parent().unwrap());
    let received = site.copy();
    assert_eq!(
        dump(
            &received.conn,
            "SELECT body FROM q_robots_files WHERE origin='https://example.org'"
        ),
        vec![vec![text(
            body.replace("nutzerxy:kennwort77", "<entfernt>")
                .replace("zweiter88", "<entfernt>")
        )]]
    );
    for credential in CREDENTIALS {
        received.assert_absent(credential);
    }
    assert_eq!(listing(site.file.parent().unwrap()), before);
}

/// Spalten von `urls`, deren Wert aus dem Inhalt der Antwort stammt (CLOUD-011, „Inhalte“).
const CONTENT_TEXT: &[&str] = &[
    "charset",
    "hash_md5",
    "title_1",
    "title_2",
    "meta_desc_1",
    "meta_desc_2",
    "meta_kw_1",
    "meta_kw_2",
    "h1_1",
    "h1_2",
    "h2_1",
    "h2_2",
    "canonical_url",
];
const CONTENT_NUMBERS: &[&str] = &[
    "title_count",
    "title_1_len",
    "title_1_px",
    "title_1_in_head",
    "title_2_len",
    "title_2_px",
    "title_2_in_head",
    "meta_desc_count",
    "meta_desc_1_len",
    "meta_desc_1_px",
    "meta_desc_1_in_head",
    "meta_desc_2_len",
    "meta_desc_2_px",
    "meta_desc_2_in_head",
    "meta_kw_count",
    "meta_kw_1_len",
    "meta_kw_2_len",
    "h1_count",
    "h1_1_len",
    "h1_2_len",
    "h2_count",
    "h2_1_len",
    "h2_2_len",
    "word_count",
    "text_ratio",
    "canonical_count",
    "canonical_target_id",
    "has_rel_next",
    "has_rel_prev",
    "hreflang_count",
];

/// Ergänzt eine Seite eines fremden Hosts mit Markierungen in jeder Spalte, dazu Quelltext, Header und robots.txt.
fn add_foreign(c: &Connection, id: i64, origin: &str, place: &str) {
    fill_row(
        c,
        "urls",
        place,
        &[
            ("id", Value::Integer(id)),
            ("url", text(format!("{origin}/ziel"))),
            ("address", text(format!("{origin}/ziel"))),
            ("origin", text(origin)),
            ("is_internal", Value::Integer(0)),
            ("state", text("done")),
            ("status_code", Value::Integer(404)),
            ("status", text("Not Found")),
            ("content_type", text("text/html")),
            ("content_class", text("HTML")),
            ("redirect_url", text(format!("{origin}/weiter"))),
            ("redirect_type", text("http")),
            ("http_version", text("HTTP/1.1")),
            ("not_crawled_reason", Value::Null),
            ("no_response_reason", Value::Null),
            ("discovered_via", text("link")),
            ("crawl_timestamp", text("2026-10-13T07:37:00.000Z")),
            ("last_modified", Value::Null),
            ("indexability", text("Non-Indexable")),
            ("indexability_status", text("Client Error")),
            ("response_time_ms", Value::Integer(77)),
        ],
    );
    c.execute(
        "INSERT INTO links(source_id,target_id,target_raw,link_type,position,follow,link_origin)
         VALUES (1,?1,?2,'Hyperlink',?1,1,'HTML')",
        rusqlite::params![id, format!("{origin}/ziel")],
    )
    .unwrap();
    set_html(c, id, marker(place, "quelltext").as_bytes());
    for (i, name) in ["ETag", "Server", "Location", "X-Powered-By"]
        .iter()
        .enumerate()
    {
        add_header(c, id, "response", i as i64, name, &marker(place, name));
    }
    fill_row(
        c,
        "robots_files",
        &format!("{place}-robots"),
        &[("origin", text(origin)), ("fetch_status", text("ok"))],
    );
}

// spec: CLOUD-011
// acceptance: independent
// „Fremde Hosts“ samt „Inhalte“: Von fremden Hosts gehen weder robots.txt noch Header, Quelltext oder Inhaltsfelder mit. Die
// Namen sind so gewählt, dass ein Vergleich nach Teilstring, Endung oder Anfang auffällt.
#[test]
fn nothing_but_address_and_result_of_foreign_hosts() {
    let origins = [
        "http://localhost:9321",
        "http://127.0.0.1:8080",
        "http://192.168.1.1",
        "http://[::1]:9000",
        "https://example.org.evil.test",
        "https://notexample.org",
        "https://extern.example.org",
        "https://org",
        "https://fremd.test:8443",
    ];
    let site = Site::new();
    site.edit(|c| {
        for (i, origin) in origins.iter().enumerate() {
            add_foreign(c, 50 + i as i64, origin, &format!("fremd{i}"));
        }
    });
    assert!(contains(&std::fs::read(&site.file).unwrap(), "MRK_fremd0"));
    let received = site.copy();

    // Alles in einem Bericht, damit ein roter Lauf jede Fundstelle nennt.
    let mut leaks: BTreeSet<String> = BTreeSet::new();
    for (table, column, value) in received.contents() {
        if contains(&value, "MRK_fremd") {
            leaks.insert(format!("{table}.{column}"));
        }
    }
    for (i, origin) in origins.iter().enumerate() {
        let id = 50 + i as i64;
        for table in ["page_html", "http_headers"] {
            let sql = format!("SELECT COUNT(*) FROM {table} WHERE url_id={id}");
            if received.count(&sql) != 0 {
                leaks.insert(format!("{table}: {origin}"));
            }
        }
        let sql = format!("SELECT COUNT(*) FROM robots_files WHERE origin='{origin}'");
        if received.count(&sql) != 0 {
            leaks.insert(format!("robots_files: {origin}"));
        }
        for column in CONTENT_TEXT.iter().chain(CONTENT_NUMBERS) {
            let sql = format!("SELECT COALESCE({column}, 0) IN (0, '') FROM urls WHERE id={id}");
            if received.count(&sql) != 1 {
                leaks.insert(format!("urls.{column}"));
            }
        }
        // Adresse und Ergebnis bleiben.
        assert_eq!(
            dump(
                &received.conn,
                &format!(
                    "SELECT address, is_internal, crawled, status_code, status, content_type, redirect_url, response_time
                       FROM q_urls WHERE url_id={id}"
                )
            ),
            vec![vec![
                text(format!("{origin}/ziel")),
                Value::Integer(0),
                Value::Integer(1),
                Value::Integer(404),
                text("Not Found"),
                text("text/html"),
                text(format!("{origin}/weiter")),
                Value::Real(0.077),
            ]],
            "{origin}"
        );
        assert_eq!(
            received.count(&format!(
                "SELECT COUNT(*) FROM q_links WHERE target_url_id={id} AND target_status_code=404"
            )),
            1,
            "Link auf {origin}"
        );
    }
    assert!(
        leaks.is_empty(),
        "Inhalte fremder Hosts in der Kopie: {leaks:#?}"
    );
    received.assert_absent("MRK_fremd");
}

// spec: CLOUD-011
// acceptance: independent
// Zu fremden Hosts bleibt allein `Content-Length` mit einer reinen Zahl, damit `q_urls.size_bytes` stimmt. Ein manipulierter
// Wert darf nicht mitgehen.
#[test]
fn only_a_numeric_content_length_of_foreign_hosts_is_kept() {
    let values = [
        ("48213", true),
        ("0", true),
        ("48213; MRK_laenge.a_KRM", false),
        ("MRK_laenge.b_KRM", false),
        ("", false),
        (" 48213", false),
        ("48213 ", false),
        ("48213\n", false),
        ("+48213", false),
        ("-1", false),
        ("0x1F", false),
        ("1e5", false),
        ("48213,48213", false),
        ("48.213", false),
        ("٤٨٢", false),
    ];
    let site = Site::new();
    site.edit(|c| {
        for (i, (value, _)) in values.iter().enumerate() {
            let id = 50 + i as i64;
            add_url(c, id, &format!("http://localhost:9321/datei-{i}.pdf"), false);
            c.execute(
                "UPDATE urls SET content_class='PDF', content_type='application/pdf', size_bytes=0 WHERE id=?1",
                [id],
            )
            .unwrap();
            let name = if i % 2 == 0 { "Content-Length" } else { "content-length" };
            add_header(c, id, "response", 0, name, value);
            add_header(c, id, "response", 1, "ETag", "MRK_laenge.etag_KRM");
            add_header(c, id, "request", 0, "Content-Length", "77");
        }
        // Zu internen Hosts gilt die Liste, nicht die Zahlenregel.
        add_header(c, 1, "response", 9, "Content-Length", "unveraendert");
    });
    let original = open(&site.file);
    let received = site.copy();
    let mut wrong = Vec::new();
    for (i, (value, kept)) in values.iter().enumerate() {
        let id = 50 + i as i64;
        let rows = dump(
            &received.conn,
            &format!("SELECT lower(name), value FROM http_headers WHERE url_id={id}"),
        );
        let expected = if *kept {
            vec![vec![text("content-length"), text(*value)]]
        } else {
            vec![]
        };
        if rows != expected {
            wrong.push(format!("{value:?}: {rows:?}"));
        }
        if *kept {
            let size = format!("SELECT size_bytes FROM q_urls WHERE url_id={id}");
            assert_eq!(
                dump(&received.conn, &size),
                dump(&original, &size),
                "{value}"
            );
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
    received.assert_absent("MRK_laenge");
    assert!(received.has("unveraendert"));
}

// spec: CLOUD-011
// acceptance: independent
// Folgt der Crawl Weiterleitungen immer (`advanced.always_follow_redirects`), wertet er auch die fremde Zielseite aus: Ihre Links
// und Canonicals sind Inhalt der fremden Seite und fehlen in der Kopie, der Link der Website dorthin bleibt.
#[test]
fn links_and_canonicals_found_on_foreign_pages_stay_home() {
    let mut config = CrawlConfig::default();
    config.advanced.always_follow_redirects = true;
    let site = Site::with_config(config);
    site.edit(|c| {
        // Interne Seite, die auf einen fremden Host weiterleitet, und dessen ausgewertete Zielseite.
        add_url(c, 10, "https://example.org/weiter", true);
        c.execute(
            "UPDATE urls SET status_code=301, redirect_type='http', redirect_url='http://localhost:9321/ziel' WHERE id=10",
            [],
        )
        .unwrap();
        add_foreign(c, 11, "http://localhost:9321", "fremd-ziel");
        for (id, target) in [(500, 1), (501, 11), (502, 4)] {
            fill_row(
                c,
                "links",
                "fremd-link",
                &[
                    ("id", Value::Integer(id)),
                    ("source_id", Value::Integer(11)),
                    ("target_id", Value::Integer(target)),
                    ("position", Value::Integer(id)),
                ],
            );
        }
        fill_row(
            c,
            "canonicals",
            "fremd-canonical",
            &[("url_id", Value::Integer(11)), ("source", text("html"))],
        );
        // Von der Subdomain aus: intern, bleibt.
        c.execute(
            "INSERT INTO links(id,source_id,target_id,target_raw,link_type,position,anchor,follow,link_origin)
             VALUES (600,3,11,'http://localhost:9321/ziel','Hyperlink',0,'MRK_shop.anker_KRM',1,'HTML')",
            [],
        )
        .unwrap();
        c.execute(
            "INSERT INTO canonicals VALUES (3,'html',0,'MRK_shop.canonical_KRM','https://shop.example.org/',3,1)",
            [],
        )
        .unwrap();
    });
    let original_links = open(&site.file)
        .query_row("SELECT COUNT(*) FROM links", [], |r| r.get::<_, i64>(0))
        .unwrap();
    let received = site.copy();
    let foreign = |table: &str, column: &str| {
        received.count(&format!("SELECT COUNT(*) FROM {table} WHERE {column}=11"))
    };
    assert_eq!(
        (
            foreign("links", "source_id"),
            foreign("canonicals", "url_id")
        ),
        (0, 0),
        "Zeilen (links, canonicals) mit fremder Quelle"
    );
    received.assert_absent("MRK_fremd-link");
    received.assert_absent("MRK_fremd-canonical");
    assert_eq!(
        received.count("SELECT COUNT(*) FROM links"),
        original_links - 3,
        "Links der Website auf fremde Hosts bleiben"
    );
    assert!(received.has("MRK_shop.anker_KRM") && received.has("MRK_shop.canonical_KRM"));
    assert_eq!(
        dump(
            &received.conn,
            "SELECT status_code, redirect_url FROM q_urls WHERE url_id=10"
        ),
        vec![vec![
            Value::Integer(301),
            text("http://localhost:9321/ziel")
        ]]
    );
}

// spec: CLOUD-011
// acceptance: independent
// Interne Hosts sind Hosts mit mindestens einer internen URL: Die Subdomain behält robots.txt, Header und Quelltext, ebenso eine
// als extern geführte URL desselben Hosts (z. B. außerhalb des Startordners).
#[test]
fn internal_hosts_keep_their_content() {
    let site = Site::new();
    site.edit(|c| {
        add_header(c, 3, "response", 5, "ETag", "MRK_shop.etag_KRM");
        c.execute(
            "UPDATE robots_files SET body='MRK_shop.robots_KRM' WHERE origin='https://shop.example.org'",
            [],
        )
        .unwrap();
        set_html(c, 3, b"MRK_shop.html_KRM");
        add_url(c, 9, "https://example.org/ausserhalb", false);
        add_header(c, 9, "response", 0, "ETag", "MRK_ausserhalb.etag_KRM");
        c.execute("UPDATE urls SET title_1='MRK_ausserhalb.titel_KRM' WHERE id=9", [])
            .unwrap();
        set_html(c, 9, b"MRK_ausserhalb.html_KRM");
    });
    let received = site.copy();
    for kept in [
        "MRK_shop.etag_KRM",
        "MRK_shop.robots_KRM",
        "MRK_shop.html_KRM",
        "MRK_ausserhalb.etag_KRM",
        "MRK_ausserhalb.titel_KRM",
        "MRK_ausserhalb.html_KRM",
    ] {
        assert!(received.has(kept), "{kept} fehlt");
    }
}

// spec: CLOUD-011
// acceptance: independent
// Bei `robots_files` zählen Schema und Port.
#[test]
fn robots_files_need_scheme_and_port_of_an_internal_url() {
    let site = Site::new();
    site.edit(|c| {
        add_url(c, 9, "http://test.example.org:8080/a", true);
        add_robots(
            c,
            "http://test.example.org:8080",
            "ok",
            "MRK_port.richtig_KRM",
        );
        for (i, origin) in [
            "http://example.org",
            "https://example.org:8443",
            "http://test.example.org",
            "https://test.example.org:8080",
            "http://test.example.org:80801",
        ]
        .iter()
        .enumerate()
        {
            add_robots(c, origin, "ok", &marker("falsch", &i.to_string()));
        }
    });
    let received = site.copy();
    assert_eq!(
        dump(
            &received.conn,
            "SELECT origin FROM q_robots_files ORDER BY 1"
        ),
        [
            "http://test.example.org:8080",
            "https://example.org",
            "https://shop.example.org"
        ]
        .map(|o| vec![text(o)])
    );
    received.assert_absent("MRK_falsch");
}

// spec: CLOUD-011
// acceptance: independent
// Eine eigene robots.txt des Nutzers stammt nicht von der Website: Zeile bleibt, Text und Notiz nicht.
#[test]
fn a_custom_robots_file_loses_its_text() {
    let mut config = CrawlConfig::default();
    config
        .robots
        .custom_files
        .insert("example.org".into(), "MRK_eigene.konfig_KRM".into());
    let site = Site::with_config(config);
    site.edit(|c| {
        c.execute(
            "UPDATE robots_files SET fetch_status='custom', body='MRK_eigene.robots_KRM', note='MRK_eigene.notiz_KRM'
              WHERE origin='https://example.org'",
            [],
        )
        .unwrap();
    });
    let received = site.copy();
    received.assert_absent("MRK_eigene");
    assert_eq!(
        dump(
            &received.conn,
            "SELECT fetch_status, body FROM q_robots_files WHERE origin='https://example.org'"
        ),
        vec![vec![text("custom"), Value::Null]]
    );
}

// spec: CLOUD-011
// acceptance: independent
// Die Leseschnittstelle weicht nur an den genannten Stellen ab.
#[test]
fn views_match_the_original_except_where_the_spec_says_so() {
    let mut config = CrawlConfig::default();
    config.speed.threads = 3;
    config.scope.include = vec!["https://example\\.org/.*".into()];
    let site = Site::with_config(config);
    site.edit(|c| {
        c.execute_batch(
            "UPDATE crawl_meta SET value='0.0.1' WHERE key='last_writer_version';
             INSERT OR REPLACE INTO crawl_meta VALUES ('list_source','/Users/nutzer/liste.txt');
             INSERT OR REPLACE INTO crawl_meta VALUES ('restricted','1');",
        )
        .unwrap();
        add_header(c, 1, "response", 7, "X-Internal-Token", "abc");
    });
    let original = open(&site.file);
    let received = site.copy();
    let internal_urls = "SELECT id FROM urls WHERE id <> 4";
    for sql in [
        "SELECT * FROM q_links".to_string(),
        "SELECT * FROM q_sitemap_urls".into(),
        "SELECT * FROM q_sitemaps".into(),
        "SELECT * FROM q_columns".into(),
        "SELECT * FROM q_robots_files".into(),
        format!("SELECT * FROM q_urls WHERE url_id IN ({internal_urls})"),
        format!("SELECT * FROM q_page_html WHERE url_id IN ({internal_urls})"),
        format!("SELECT * FROM q_response_headers WHERE url_id IN ({internal_urls}) AND name <> 'x-internal-token'"),
    ] {
        let before = dump(&original, &sql);
        assert!(!before.is_empty(), "{sql}");
        assert_eq!(dump(&received.conn, &sql), before, "{sql}");
    }
    assert_eq!(
        received.count("SELECT COUNT(*) FROM q_response_headers WHERE name='x-internal-token'"),
        0
    );

    let manifest = "SELECT key, value FROM q_manifest";
    for (before, after) in dump(&original, manifest)
        .into_iter()
        .zip(dump(&received.conn, manifest))
    {
        assert_eq!(before[0], after[0]);
        let Value::Text(key) = &before[0] else {
            panic!()
        };
        match key.as_str() {
            "name" | "project" | "list_source" => {
                assert_ne!(before[1], Value::Null, "{key}");
                assert_eq!(after[1], Value::Null, "{key}");
            }
            "last_writer_version" => {}
            "config_sha256" => {
                let osconfig: String = received
                    .conn
                    .query_row("SELECT osconfig FROM q_config", [], |r| r.get(0))
                    .unwrap();
                assert_eq!(after[1], text(sha256(osconfig.as_bytes())));
            }
            _ => assert_eq!(before[1], after[1], "{key}"),
        }
    }
    assert_eq!(
        received.copy.manifest,
        dump(
            &received.conn,
            "SELECT key, value FROM q_manifest ORDER BY key"
        )
        .into_iter()
        .map(|row| match (&row[0], &row[1]) {
            (Value::Text(k), Value::Text(v)) => (k.clone(), Some(v.clone())),
            (Value::Text(k), _) => (k.clone(), None),
            other => panic!("{other:?}"),
        })
        .collect::<Vec<_>>()
    );
}

// spec: CLOUD-011
// acceptance: independent
// Konfiguration: genannte Abschnitte wie im Original, alles andere Standardwert.
#[test]
fn the_configuration_is_reduced_to_the_listed_sections() {
    let (config, _) = marked_config();
    let site = Site::with_config(config.clone());
    let received = site.copy();
    let osconfig: String = received
        .conn
        .query_row("SELECT osconfig FROM q_config", [], |r| r.get(0))
        .unwrap();
    let json = |c: &CrawlConfig| serde_json::to_value(c).unwrap();
    let mut expected = json(&CrawlConfig::default());
    let source = json(&config);
    for section in [
        "schema_version",
        "generator",
        "mode",
        "scope",
        "spider",
        "limits",
        "speed",
        "user_agent",
        "robots",
        "extraction",
    ] {
        assert!(expected.get(section).is_some(), "{section}");
        expected[section] = source[section].clone();
    }
    expected["robots"]["custom_files"] = serde_json::json!({});
    for key in ["mode", "viewport"] {
        expected["rendering"][key] = source["rendering"][key].clone();
    }
    assert_eq!(
        json(&CrawlConfig::from_toml_str(&osconfig).unwrap()),
        expected
    );
}

// spec: CLOUD-011
// acceptance: independent
// Ein abgeschlossener zstd-Frame; Größen und Prüfsumme stimmen; die entpackte Datei ist vollständig und ohne freie Seiten.
#[test]
fn the_package_is_one_verified_frame() {
    let site = marked_crawl(CrawlConfig::default());
    let received = site.copy();
    let packed = std::fs::read(&received.copy.path).unwrap();
    assert_eq!(received.copy.size_bytes, packed.len() as u64);
    assert_eq!(received.copy.sha256, sha256(&packed));
    assert_eq!(received.copy.unpacked_bytes, received.raw.len() as u64);
    assert_eq!(&packed[..4], 0xFD2F_B528_u32.to_le_bytes());
    // Nach genau einem Frame ist die Datei zu Ende.
    let mut decoder = zstd::stream::read::Decoder::with_buffer(&*packed)
        .unwrap()
        .single_frame();
    std::io::copy(&mut decoder, &mut std::io::sink()).unwrap();
    assert!(decoder.finish().is_empty(), "Bytes nach dem ersten Frame");
    assert_eq!(packed[4] & 3, 0, "Frame nennt ein Wörterbuch");

    assert_eq!(received.count("PRAGMA freelist_count"), 0);
    let check: String = received
        .conn
        .query_row("PRAGMA integrity_check", [], |r| r.get(0))
        .unwrap();
    assert_eq!(check, "ok");
    assert_eq!(
        std::fs::read_dir(site.out()).unwrap().count(),
        1,
        "nur die fertige Kopie"
    );
}

// spec: CLOUD-011
// acceptance: independent
#[test]
fn the_example_reader_accepts_the_copy() {
    let site = Site::new();
    let received = site.copy();
    drop(received.conn);
    let script =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/ci/read_api_smoke.py");
    let Ok(output) = std::process::Command::new("python3")
        .arg(script)
        .arg(&received.path)
        .output()
    else {
        eprintln!("python3 fehlt; Beispielleser nicht geprüft");
        return;
    };
    assert!(
        output.status.success(),
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

// spec: CLOUD-011
// acceptance: independent
// Das Original bleibt byte-gleich, und neben ihm entsteht keine Datei: bei Erfolg, Verweigerung und Abbruch.
#[test]
fn the_original_is_never_touched() {
    let site = marked_crawl(CrawlConfig::default());
    let folder = site.file.parent().unwrap().to_path_buf();
    let before = listing(&folder);
    site.build().unwrap();
    assert_eq!(listing(&folder), before, "nach Erfolg");

    let secret = os_store::share::KnownSecret::new("Test", marker("urls", "title_1"));
    assert!(matches!(
        site.build_with(&[secret]),
        Err(ShareError::Refused(_))
    ));
    assert_eq!(listing(&folder), before, "nach Verweigerung");
}

// spec: CLOUD-011
// acceptance: independent
// Inhalte, die erst im WAL stehen, gehören zum Crawl; auch dann ändert der Bau keine Datei des Originals.
#[test]
fn uncheckpointed_content_is_copied_without_touching_the_original() {
    let site = Site::new();
    let writer = Connection::open(&site.file).unwrap();
    os_store::collation::ensure(&writer).unwrap();
    writer
        .execute_batch("PRAGMA journal_mode=WAL; PRAGMA wal_autocheckpoint=0;")
        .unwrap();
    writer
        .execute("UPDATE urls SET title_1='Nur im WAL' WHERE id=1", [])
        .unwrap();
    let hash = |suffix: &str| {
        let mut name = site.file.as_os_str().to_owned();
        name.push(suffix);
        sha256(&std::fs::read(name).unwrap())
    };
    let before = (hash(""), hash("-wal"));
    let received = site.copy();
    assert_eq!(
        received.count("SELECT COUNT(*) FROM q_urls WHERE title_1='Nur im WAL'"),
        1
    );
    assert_eq!((hash(""), hash("-wal")), before);
    drop(writer);
}

// spec: CLOUD-012
// acceptance: independent
// „Original wird nach dem Schnappschuss geändert oder gelöscht“: ohne Einfluss.
#[test]
fn changes_after_the_snapshot_do_not_matter() {
    for delete in [false, true] {
        let site = Site::new();
        let once = std::sync::Once::new();
        let copy = os_store::share::build_copy(&CopyRequest {
            source: &site.file,
            dest: &site.out().join("kopie.zst"),
            secrets: &[],
            cancel: &CancelToken::new(),
            clock: &SystemClock,
            progress: &|p| {
                if p.phase == Phase::Clean {
                    once.call_once(|| {
                        if delete {
                            std::fs::remove_file(&site.file).unwrap();
                        } else {
                            site.edit(|c| {
                                c.execute("UPDATE urls SET title_1='Danach' WHERE id=1", [])
                                    .unwrap()
                            });
                        }
                    });
                }
            },
        })
        .unwrap();
        assert!(once.is_completed());
        let received = Received::unpack(copy, &site.dir.path().join("empfangen"));
        assert_eq!(
            received.count("SELECT COUNT(*) FROM q_urls WHERE url_id=1 AND title_1='Titel'"),
            1,
            "gelöscht: {delete}"
        );
    }
}

// spec: CLOUD-012
// acceptance: independent
// Abbruch in jedem Abschnitt des Baus: keine Datei bleibt liegen.
#[test]
fn cancelling_in_any_phase_leaves_no_file() {
    for phase in [
        Phase::Snapshot,
        Phase::Clean,
        Phase::Rebuild,
        Phase::Verify,
        Phase::Fingerprint,
        Phase::Pack,
    ] {
        let site = marked_crawl(CrawlConfig::default());
        let before = listing(site.file.parent().unwrap());
        let cancel = CancelToken::new();
        let seen = std::sync::atomic::AtomicBool::new(false);
        let result = os_store::share::build_copy(&CopyRequest {
            source: &site.file,
            dest: &site.out().join("kopie.zst"),
            secrets: &[],
            cancel: &cancel,
            clock: &SystemClock,
            progress: &|p| {
                if p.phase == phase {
                    seen.store(true, std::sync::atomic::Ordering::SeqCst);
                    cancel.cancel();
                }
            },
        });
        assert!(
            seen.load(std::sync::atomic::Ordering::SeqCst),
            "{phase:?} nie gemeldet"
        );
        assert!(
            matches!(result, Err(ShareError::Cancelled)),
            "{phase:?}: {result:?}"
        );
        assert_eq!(listing(&site.out()).len(), 0, "{phase:?}");
        assert_eq!(listing(site.file.parent().unwrap()), before, "{phase:?}");
    }
}

// spec: CLOUD-011
// acceptance: independent
// Ältere Schemata: Kopie im aktuellen Schema, Original byte-gleich, die Schalter des Manifests bleiben unbekannt.
#[test]
fn older_files_are_copied_in_the_current_schema() {
    let fixtures =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/crawl-files");
    for name in ["schema-v5-html.ospider", "schema-v6-html.ospider"] {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("original");
        std::fs::create_dir(&folder).unwrap();
        let file = folder.join(name);
        std::fs::copy(fixtures.join(name), &file).unwrap();
        // Eine Markierung in einer Tabelle, die die Kopie nicht führt, und im Original liegender Quelltext.
        edit(&file, |c| {
            c.execute(
                "INSERT INTO crawl_events(at,kind,code,message) VALUES ('x','x','x','MRK_alt.ereignis_KRM')",
                [],
            )
            .unwrap();
        });
        let before = listing(&folder);
        let out = dir.path().join("ziel");
        std::fs::create_dir(&out).unwrap();
        let copy = build(&file, &out, &[]).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(listing(&folder), before, "{name}");
        let received = Received::unpack(copy, &dir.path().join("empfangen"));
        let current = i64::from(MIGRATIONS.last().unwrap().version);
        assert_eq!(received.count("PRAGMA user_version"), current, "{name}");
        let manifest = |key: &str| {
            dump(
                &received.conn,
                &format!("SELECT value FROM q_manifest WHERE key='{key}'"),
            )
        };
        assert_eq!(
            manifest("schema_version"),
            vec![vec![text(current.to_string())]]
        );
        for key in ["html_stored", "response_headers_stored"] {
            assert_eq!(manifest(key), vec![vec![Value::Null]], "{name}: {key}");
        }
        assert_eq!(received.count("SELECT COUNT(*) FROM q_page_html"), 3);
        assert_eq!(
            received.count("SELECT COUNT(*) FROM http_headers WHERE direction='request'"),
            0
        );
        received.assert_absent("MRK_alt");
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Konfiguration mit einer Markierung in jedem Textfeld, aufgebaut aus dem JSON-Schema.

/// Zweiter Wert: Felder, die sich so nicht füllen ließen.
fn marked_config() -> (CrawlConfig, Vec<String>) {
    let schema = os_model::json_schema();
    let mut value = serde_json::to_value(CrawlConfig::default()).unwrap();
    let mut skipped = Vec::new();
    for (key, node) in schema["properties"].as_object().unwrap() {
        if !["schema_version", "mode"].contains(&key.as_str()) {
            fill_config(&mut value, schema, node, key, &mut skipped);
        }
    }
    (serde_json::from_value(value).unwrap(), skipped)
}

/// Füllt ein Feld als Ganzes; nimmt die Konfiguration es so nicht an, dann seine Unterfelder einzeln.
fn fill_config(
    value: &mut serde_json::Value,
    root: &serde_json::Value,
    node: &serde_json::Value,
    path: &str,
    skipped: &mut Vec<String>,
) {
    let mut node = node;
    while let Some(reference) = node.get("$ref").and_then(|r| r.as_str()) {
        node = root.pointer(reference.trim_start_matches('#')).unwrap();
    }
    let mut fillings = vec![sample(root, node, path, 0)];
    if node.get("additionalProperties").is_some() {
        // Zuordnung mit verknüpften Werten (z. B. Schwellwerte): Der Schlüssel mit leerem Inhalt genügt.
        let key = marker("cfg", &format!("{path}.schluessel"));
        fillings.push(serde_json::json!({ key: {} }));
    }
    let pointer = format!("/{}", path.replace('.', "/"));
    let (parent, key) = pointer.rsplit_once('/').unwrap();
    for filling in fillings {
        let mut attempt = value.clone();
        attempt.pointer_mut(parent).unwrap()[key] = filling;
        let usable = serde_json::from_value::<CrawlConfig>(attempt.clone())
            .ok()
            .and_then(|c| c.to_toml_string().ok())
            .is_some_and(|t| CrawlConfig::from_toml_str(&t).is_ok());
        if usable {
            *value = attempt;
            return;
        }
    }
    match node.get("properties").and_then(|p| p.as_object()) {
        Some(properties) => {
            for (key, child) in properties {
                fill_config(value, root, child, &format!("{path}.{key}"), skipped);
            }
        }
        None => skipped.push(path.to_string()),
    }
}

fn sample(
    root: &serde_json::Value,
    node: &serde_json::Value,
    path: &str,
    depth: u32,
) -> serde_json::Value {
    use serde_json::{json, Value};
    assert!(depth < 20, "Schema zu tief: {path}");
    if let Some(reference) = node.get("$ref").and_then(Value::as_str) {
        let target = root.pointer(reference.trim_start_matches('#')).unwrap();
        return sample(root, target, path, depth + 1);
    }
    if let Some(constant) = node.get("const") {
        return constant.clone();
    }
    if let Some(first) = node.get("enum").and_then(|e| e.get(0)) {
        return first.clone();
    }
    for key in ["allOf", "anyOf", "oneOf"] {
        if let Some(options) = node.get(key).and_then(Value::as_array) {
            let option = options
                .iter()
                .find(|o| o.get("type").and_then(Value::as_str) != Some("null"))
                .unwrap();
            return sample(root, option, path, depth + 1);
        }
    }
    let is = |kind: &str| match node.get("type") {
        Some(Value::String(t)) => t == kind,
        Some(Value::Array(ts)) => ts.iter().any(|t| t == kind),
        _ => false,
    };
    if is("object") || node.get("properties").is_some() {
        let mut object = serde_json::Map::new();
        if let Some(properties) = node.get("properties").and_then(Value::as_object) {
            for (key, child) in properties {
                object.insert(
                    key.clone(),
                    sample(root, child, &format!("{path}.{key}"), depth + 1),
                );
            }
        }
        if let Some(child) = node.get("additionalProperties").filter(|a| a.is_object()) {
            object.insert(
                marker("cfg", &format!("{path}.schluessel")),
                sample(root, child, &format!("{path}.wert"), depth + 1),
            );
        }
        return Value::Object(object);
    }
    if is("array") {
        return match node.get("items").filter(|i| i.is_object()) {
            Some(items) => json!([sample(root, items, &format!("{path}.0"), depth + 1)]),
            // Beliebige JSON-Dokumente, z. B. eigene Fragen und Prompts.
            None => json!([{ "text": marker("cfg", &format!("{path}.0.text")) }]),
        };
    }
    if is("string") {
        return json!(marker("cfg", path));
    }
    if is("boolean") {
        return json!(true);
    }
    let low = node.get("minimum").and_then(Value::as_f64).unwrap_or(0.0);
    let one = if low > 1.0 { low } else { 1.0 };
    if is("integer") {
        json!(one.ceil() as u64)
    } else {
        json!(one)
    }
}
