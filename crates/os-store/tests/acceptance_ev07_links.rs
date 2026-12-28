//! Unabhängige Abnahmetests zu EV-07: Die Kopie für evnxt enthält die Linktabelle nicht (CLOUD-011, Nachtrag 28.12.2026).
//! Erwartungen aus `docs/spec/12-evnxt.md`. Die Einwilligung (CLOUD-017) prüfen `acceptance_ev06_app.rs` in `os-app` und
//! `acceptance-ev06.test.tsx` in der App.
// acceptance: independent

mod acceptance_ev01_support;
use acceptance_ev01_support::*;

use os_store::share::{Finding, FindingKind, KnownSecret, ShareError};
use rusqlite::Connection;

const ANCHOR: &str = "MRK_ev07.nur-in-links_KRM";

/// Link ohne Zeile für sein Ziel in `urls`: `target_raw` und Ankertext stehen dann nur in `links`.
fn add_link(c: &Connection, source: i64, target_raw: &str, anchor: &str) {
    c.execute(
        "INSERT INTO links(source_id,target_id,target_raw,link_type,position,anchor,follow,link_origin)
         VALUES (?1,NULL,?2,'Hyperlink',50,?3,1,'HTML')",
        rusqlite::params![source, target_raw, anchor],
    )
    .unwrap();
}

fn number(conn: &Connection, sql: &str) -> i64 {
    conn.query_row(sql, [], |r| r.get(0)).unwrap()
}

/// Verweigerung mit Fundstellen; weder Meldung noch Debug-Ausgabe nennen einen der Werte, und nichts bleibt liegen.
fn refused(site: &Site, values: &[&str]) -> (Vec<Finding>, String) {
    let error = match site.build() {
        Err(e) => e,
        Ok(_) => panic!("Senden wurde nicht verweigert"),
    };
    let message = error.to_string();
    for value in values {
        assert!(!message.contains(value), "die Meldung nennt den Wert");
        assert!(
            !format!("{error:?}").contains(value),
            "die Debug-Ausgabe nennt den Wert"
        );
    }
    assert!(listing(&site.out()).is_empty(), "Dateien bleiben liegen");
    match error {
        ShareError::Refused(findings) => (findings, message),
        other => panic!("anderer Fehler: {other}"),
    }
}

// spec: CLOUD-011
// acceptance: independent
// Keine Zeile in Tabelle und Sicht, der Ankertext auch nicht in freien Seiten; die Linkziele bleiben in `urls`.
#[test]
fn the_copy_has_no_links_and_no_trace_of_them() {
    let site = Site::new();
    site.edit(|c| add_link(c, 1, "/ev07-nur-in-links", ANCHOR));
    let original = open(&site.file);
    assert_eq!(number(&original, "SELECT COUNT(*) FROM links"), 3);
    assert_eq!(number(&original, "SELECT COUNT(*) FROM q_links"), 3);
    assert!(contains(&std::fs::read(&site.file).unwrap(), ANCHOR));

    let received = site.copy();
    assert_eq!(received.count("SELECT COUNT(*) FROM links"), 0);
    assert_eq!(received.count("SELECT COUNT(*) FROM q_links"), 0);
    received.assert_absent(ANCHOR);
    received.assert_absent("ev07-nur-in-links");

    let targets = "SELECT url_id, address FROM q_urls ORDER BY url_id";
    assert_eq!(
        dump(&received.conn, targets),
        dump(&original, targets),
        "Zeilen der Linkziele"
    );
}

// spec: CLOUD-011
// acceptance: independent
// Jeder Zähler trägt je URL einen eigenen Wert; ein Neuberechnen aus der geleerten Tabelle fiele auf.
#[test]
fn the_link_counters_stay_as_in_the_original() {
    let site = Site::new();
    site.edit(|c| {
        let counters: Vec<String> = columns(c, "url_counters")
            .into_iter()
            .map(|(name, _)| name)
            .filter(|name| name != "url_id")
            .collect();
        let set: Vec<String> = counters
            .iter()
            .enumerate()
            .map(|(i, name)| format!("{}=url_id*100+{}", quoted(name), i + 1))
            .collect();
        let changed = c
            .execute(&format!("UPDATE url_counters SET {}", set.join(",")), [])
            .unwrap();
        assert_eq!(changed, 4);
    });
    let original = open(&site.file);
    let received = site.copy();
    for sql in [
        "SELECT url_id, inlinks, unique_inlinks, outlinks, unique_outlinks, external_outlinks FROM q_urls ORDER BY url_id",
        "SELECT * FROM url_counters ORDER BY url_id",
    ] {
        let before = dump(&original, sql);
        assert_eq!(before.len(), 4, "{sql}");
        assert_eq!(dump(&received.conn, sql), before, "{sql}");
    }
}

// spec: CLOUD-011
// acceptance: independent
// Die Linktabelle macht den größten Teil der Datei aus: Die entpackte Kopie ist mindestens um ihre Größe kleiner. Gezählt wird die
// Tabelle ohne ihre Indizes, weil jeder leere Baum eine Seite behält.
#[test]
fn a_file_made_of_links_shrinks_by_the_size_of_the_table() {
    let site = Site::new();
    site.edit(|c| {
        c.execute(
            "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i < 40000)
             INSERT INTO links(source_id,target_id,target_raw,link_type,position,anchor,follow,link_path,link_origin)
             SELECT 1+i%3, 2, '/b?nr='||i, 'Hyperlink', 100+i, ?1||i, 1, '/html/body/div[2]/ul/li['||i||']/a', 'HTML' FROM n",
            [ANCHOR],
        )
        .unwrap();
        // Ohne freie Seiten, damit der Vergleich nur Inhalte misst.
        c.execute_batch("VACUUM").unwrap();
    });
    let table = number(
        &open(&site.file),
        "SELECT SUM(pgsize) FROM dbstat WHERE name='links'",
    ) as u64;
    let before = std::fs::metadata(&site.file).unwrap().len();
    assert!(
        table * 2 > before,
        "links belegt nur {table} von {before} Bytes"
    );

    let received = site.copy();
    assert_eq!(received.count("SELECT COUNT(*) FROM links"), 0);
    assert_eq!(received.count("PRAGMA freelist_count"), 0);
    assert!(
        !contains(&received.raw, ANCHOR),
        "Ankertext in den rohen Bytes"
    );
    let after = received.copy.unpacked_bytes;
    assert_eq!(after, received.raw.len() as u64);
    assert!(
        before >= after + table,
        "vorher {before}, nachher {after}, Tabelle {table} Bytes"
    );
}

// spec: CLOUD-011
// acceptance: independent
// Zugangsdaten in einem Linkziel, das nur in `links` steht, verweigern weiterhin; die Anzahl zählt nur Links mit interner Quelle.
#[test]
fn credentials_only_in_a_link_target_still_refuse() {
    for target in [
        "https://nutzer:geheimwort@example.org/x",
        "https://example.org/a?weiter=https://nutzer:geheimwort@ziel.example/x",
    ] {
        let site = Site::new();
        site.edit(|c| {
            add_link(c, 1, target, "a");
            add_link(c, 3, target, "b");
            add_link(c, 4, target, "fremde Quelle");
        });
        let (findings, message) = refused(&site, &["geheimwort", "nutzer:"]);
        let found: Vec<&Finding> = findings
            .iter()
            .filter(|f| matches!(f.kind, FindingKind::Userinfo { .. }))
            .collect();
        assert!(!found.is_empty(), "{target}: {findings:?}");
        assert!(
            found
                .iter()
                .all(|f| f.table == "links" && f.column == "target_raw"),
            "{target}: {findings:?}"
        );
        assert_eq!(found.iter().map(|f| f.count).sum::<u64>(), 2, "{target}");
        assert!(message.contains("links"), "{message}");
    }
}

// spec: CLOUD-011
// acceptance: independent
// „Geprüft werden dieselben Zeilen wie bisher, also Links mit interner Quelle“: Der Link einer fremden Seite verweigert nicht, und
// die Zugangsdaten gehen nicht mit.
#[test]
fn credentials_in_a_link_of_a_foreign_page_do_not_refuse() {
    let site = Site::new();
    site.edit(|c| add_link(c, 4, "https://nutzer:geheimwort@fremd.test/x", ANCHOR));
    let received = site.copy();
    assert_eq!(received.count("SELECT COUNT(*) FROM links"), 0);
    received.assert_absent("geheimwort");
    received.assert_absent(ANCHOR);
}

// spec: CLOUD-011
// acceptance: independent
// Bekannte Geheimnisse sucht der Nachweis an der fertigen Datei: Steht eines nur in der geleerten Linktabelle, wird gesendet, und die
// Kopie enthält es nicht. Im Quelltext, aus dem evnxt die Links liest, verweigert es weiterhin.
#[test]
fn a_known_secret_only_in_links_does_not_travel() {
    const SECRET: &str = "Geheimwert-0123456789";
    let secrets = [KnownSecret::new("Testintegration", SECRET)];
    let site = Site::new();
    site.edit(|c| {
        add_link(c, 1, &format!("/?t={SECRET}"), SECRET);
        c.execute("UPDATE links SET alt_text=?1, link_path=?1", [SECRET])
            .unwrap();
    });
    let copy = site.build_with(&secrets).unwrap();
    Received::unpack(copy, &site.dir.path().join("empfangen")).assert_absent(SECRET);

    site.edit(|c| set_html(c, 1, format!("<a href='/?t={SECRET}'>x</a>").as_bytes()));
    assert!(matches!(
        site.build_with(&secrets),
        Err(ShareError::Refused(findings)) if findings.iter().any(|f| f.table == "page_html")
    ));
}

// spec: CLOUD-011
// acceptance: independent
// Geleert wird die Kopie, nie das Original: gleiche Zeilen, gleiche Bytes, bei Erfolg und bei Verweigerung.
#[test]
fn the_links_of_the_original_are_untouched() {
    let site = Site::new();
    let folder = site.file.parent().unwrap().to_path_buf();
    let rows = || dump(&open(&site.file), "SELECT * FROM links ORDER BY id");
    let (links, files) = (rows(), listing(&folder));
    assert_eq!(links.len(), 2);
    site.build().unwrap();
    assert_eq!(listing(&folder), files, "nach Erfolg");
    assert_eq!(rows(), links, "nach Erfolg");

    site.edit(|c| add_link(c, 1, "https://nutzer:geheimwort@example.org/", "x"));
    let (links, files) = (rows(), listing(&folder));
    std::fs::remove_dir_all(site.out()).unwrap();
    refused(&site, &["geheimwort"]);
    assert_eq!(listing(&folder), files, "nach Verweigerung");
    assert_eq!(rows(), links, "nach Verweigerung");
}

// spec: CLOUD-014
// spec: CLOUD-011
// acceptance: independent
// Zweimal gebaut: gleiche Kennung. Sie gilt der Kopie; was nur in `links` steht, ändert sie deshalb nicht, ein Zähler schon.
#[test]
fn the_content_id_is_stable_and_does_not_depend_on_links() {
    let site = Site::new();
    let id = site.content_id();
    assert_eq!(site.content_id(), id, "zweiter Bau");
    for sql in [
        "UPDATE links SET anchor='anders', rel='sponsored', follow=0 WHERE id=1",
        "DELETE FROM links WHERE id=2",
        "DELETE FROM links",
    ] {
        site.edit(|c| c.execute(sql, []).unwrap());
        assert_eq!(site.content_id(), id, "{sql}");
    }
    site.edit(|c| {
        c.execute("UPDATE url_counters SET outlinks=9 WHERE url_id=1", [])
            .unwrap()
    });
    assert_ne!(site.content_id(), id, "Zähler");
}

// spec: CLOUD-011
// spec: CLOUD-014
// acceptance: independent
#[test]
fn the_rules_have_version_five() {
    assert_eq!(os_store::share::RULES_VERSION, 5);
}
