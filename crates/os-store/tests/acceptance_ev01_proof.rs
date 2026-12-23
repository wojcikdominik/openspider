//! Unabhängige Abnahmetests zu EV-01: Nachweis vor dem Senden (CLOUD-011), Inhaltskennung (CLOUD-014) und Erkennung sendbarer
//! Crawls (CLOUD-018, CLOUD-010). Erwartungen aus `docs/spec/12-evnxt.md`.
// acceptance: independent

mod acceptance_ev01_support;
use acceptance_ev01_support::*;

use std::collections::BTreeMap;

use os_model::{
    BasicAuth, CrawlConfig, CrawlState, FormLogin, HeaderEntry, SystemClock, Timestamp,
};
use os_store::share::{
    assess, Assessment, Finding, FindingKind, KnownSecret, NotSendable, ShareError,
};

/// Verweigerung mit Fundstellen; die Meldung nennt den Wert nie, und nichts bleibt liegen.
fn refused(site: &Site, secrets: &[KnownSecret], values: &[&str]) -> Vec<Finding> {
    let error = match site.build_with(secrets) {
        Err(e) => e,
        Ok(_) => panic!("Senden wurde nicht verweigert"),
    };
    for text in [error.to_string(), format!("{error:?}")] {
        for value in values {
            assert!(!text.contains(value), "die Meldung nennt den Wert: {text}");
        }
    }
    assert_eq!(
        listing(&site.out()).len(),
        0,
        "Zwischendateien bleiben liegen"
    );
    match error {
        ShareError::Refused(findings) => findings,
        other => panic!("anderer Fehler: {other}"),
    }
}

fn is_refused(site: &Site, secrets: &[KnownSecret]) -> bool {
    match site.build_with(secrets) {
        Ok(copy) => {
            std::fs::remove_file(copy.path).unwrap();
            false
        }
        Err(ShareError::Refused(_)) => true,
        Err(other) => panic!("anderer Fehler: {other}"),
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Zugangsdaten in Adressen

// spec: CLOUD-011
// acceptance: independent
// Je ein Fall für jede genannte Stelle; die Meldung nennt Tabelle und Anzahl.
#[test]
fn credentials_in_addresses_are_refused_with_table_and_count() {
    const URL: &str = "https://nutzer:geheimwort@example.org/x";
    let cases: &[(&str, &str, u64)] = &[
        ("urls", "UPDATE urls SET url='{}' WHERE id=2", 1),
        ("urls", "UPDATE urls SET address='{}' WHERE id=2", 1),
        (
            "urls",
            "UPDATE urls SET redirect_url='{}' WHERE id IN (2,3)",
            2,
        ),
        ("urls", "UPDATE urls SET redirect_url='{}' WHERE id=4", 1),
        ("links", "UPDATE links SET target_raw='{}'", 2),
        ("canonicals", "UPDATE canonicals SET raw='{}'", 1),
        ("canonicals", "UPDATE canonicals SET resolved='{}'", 1),
        ("sitemaps", "UPDATE sitemaps SET url='{}'", 1),
        ("sitemaps", "UPDATE sitemaps SET final_url='{}'", 1),
        (
            "sitemap_entries",
            "UPDATE sitemap_entries SET loc_raw='{}'",
            1,
        ),
        (
            "crawl_meta",
            "UPDATE crawl_meta SET value='{}' WHERE key='start_url'",
            1,
        ),
    ];
    for (table, sql, count) in cases {
        let site = Site::new();
        site.edit(|c| c.execute(&sql.replace("{}", URL), []).unwrap());
        let findings = refused(&site, &[], &["geheimwort", "nutzer:"]);
        let found = findings
            .iter()
            .find(|f| f.table == *table && matches!(f.kind, FindingKind::Userinfo { .. }))
            .unwrap_or_else(|| panic!("{sql}: {findings:?}"));
        assert_eq!(found.count, *count, "{sql}");
        let message = ShareError::Refused(findings.clone()).to_string();
        assert!(
            message.contains(table) && message.contains(&count.to_string()),
            "{message}"
        );
    }
}

// spec: CLOUD-011
// acceptance: independent
#[test]
fn credentials_in_the_configuration_are_refused() {
    let mut config = CrawlConfig::default();
    config.scope.include = vec!["https://nutzer:geheimwort@example.org/.*".into()];
    let findings = refused(&Site::with_config(config), &[], &["geheimwort"]);
    assert!(
        findings.iter().any(|f| f.table == "crawl_config"),
        "{findings:?}"
    );
}

// spec: CLOUD-011
// acceptance: independent
// `user@` und `user:pass@` in allen Schreibweisen, die ein Browser als Zugangsdaten liest, auch in einer zweiten Adresse in Pfad oder
// Abfrage; dort sind `:`, `/` und `@` je einzeln im Klartext, einfach oder doppelt kodiert (Nachtrag 23.12.2026).
#[test]
fn every_spelling_of_userinfo_is_found() {
    let mut missed = Vec::new();
    for raw in [
        "https://nutzer@example.org/",
        "https://nutzer:kennwort@example.org/",
        "https://:kennwort@example.org/",
        "HTTPS://Nutzer:Kennwort@Example.org",
        "http://nutzer:kennwort@example.org:8080/a?b#c",
        "ftp://nutzer:kennwort@example.org/datei",
        "//nutzer:kennwort@example.org/a",
        "  https://nutzer:kennwort@example.org/",
        "https://nutzer%40firma:kennwort@example.org/",
        "https://nutzer:kenn@wort@example.org/",
        "https:\\\\nutzer:kennwort@example.org/",
        "https://nutzer:kennwort@[::1]/",
        "https://nutzer:kennwort@example.org?x",
        "https://example.org?u=https://a:b@c/",
        "https://example.org/a?weiter=https://nutzer:kennwort%40ziel.example/x",
        "https://example.org/a?weiter=https%3A//nutzer%3akennwort@ziel.example/x",
        "https://example.org/a?weiter=https%3A%2F%2Fnutzer%3Akennwort%40ziel.example%2Fx",
        "https://example.org/a?weiter=https%253A%252F%252Fnutzer%253Akennwort%2540ziel.example",
        "https://example.org/umleiten/https://nutzer:kennwort@ziel.example/x",
        "/umleiten/https%3A%2F%2Fnutzer%40ziel.example",
    ] {
        let site = Site::new();
        site.edit(|c| {
            c.execute("UPDATE links SET target_raw=?1 WHERE id=1", [raw])
                .unwrap()
        });
        if !is_refused(&site, &[]) {
            missed.push(raw);
        }
    }
    assert!(missed.is_empty(), "nicht erkannt: {missed:#?}");
}

// spec: CLOUD-011
// acceptance: independent
// Ein `@` außerhalb der Zugangsdaten sperrt das Senden nicht; im Quelltext wird nicht nach Zugangsdaten gesucht.
#[test]
fn an_at_sign_elsewhere_does_not_block() {
    let mut wrong = Vec::new();
    for raw in [
        "mailto:info@example.org",
        "https://example.org/@nutzer",
        "https://example.org/a?mail=nutzer:x@example.org",
        "https://example.org/#nutzer@x",
        "/bild@2x.png",
        "bild@2x.png",
        "tel:+49@1",
        "https://example.org/a?weiter=https://ziel.example/x&mail=info@example.org",
        "https://example.org/a?weiter=https%3A%2F%2Fziel.example%2F%40nutzer",
        "https://example.org/umleiten/https://ziel.example/@nutzer",
    ] {
        let site = Site::new();
        site.edit(|c| {
            c.execute("UPDATE links SET target_raw=?1 WHERE id=1", [raw])
                .unwrap();
            set_html(
                c,
                1,
                b"<a href='https://nutzer:kennwort@example.org/'>x</a>",
            );
        });
        if is_refused(&site, &[]) {
            wrong.push(raw);
        }
    }
    assert!(wrong.is_empty(), "zu Unrecht verweigert: {wrong:#?}");
}

// spec: CLOUD-011
// acceptance: independent
// Führt ein Link auf eine Adresse mit Zugangsdaten in der Abfrage, nennt die Meldung die Seite mit dem Link. Trägt diese Seite selbst
// Zugangsdaten in ihrer Adresse, erscheinen auch die nicht.
#[test]
fn a_link_to_credentials_is_refused_with_its_source() {
    const TARGET: &str = "https://example.org/a?weiter=https://nutzer:geheimwort@ziel.example/x";
    for (page, named) in [
        (
            "https://shop.example.org/angebot",
            "https://shop.example.org/angebot",
        ),
        (
            "https://shop.example.org/start?von=https://zweiter:kennwort77@ziel.example/y",
            "shop.example.org/start",
        ),
    ] {
        let site = Site::new();
        site.edit(|c| {
            c.execute("UPDATE urls SET url=?1, address=?1 WHERE id=3", [page])
                .unwrap();
            add_url(c, 9, TARGET, true);
            c.execute(
                "INSERT INTO links(source_id,target_id,target_raw,link_type,position,follow,link_origin)
                 VALUES (3,9,?1,'Hyperlink',0,1,'HTML')",
                [TARGET],
            )
            .unwrap();
        });
        let findings = refused(&site, &[], &["geheimwort", "nutzer:", "kennwort77"]);
        let message = ShareError::Refused(findings).to_string();
        assert!(
            message.contains(named),
            "die verlinkende Seite fehlt: {message}"
        );
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Bekannte Geheimnisse

const SECRET: &str = "Pä$$/w+rd=7&x y";

/// Die drei Schreibweisen aus der Spec.
fn spellings() -> Vec<(&'static str, String)> {
    vec![
        ("Klartext", SECRET.to_string()),
        ("Base64", base64(SECRET.as_bytes())),
        ("Basic-Paar", base64(format!("nutzer:{SECRET}").as_bytes())),
        ("prozentkodiert", percent(SECRET)),
        ("prozentkodiert, klein", {
            let mut out = String::new();
            let encoded = percent(SECRET);
            let mut rest = encoded.chars();
            while let Some(c) = rest.next() {
                out.push(c);
                if c == '%' {
                    out.extend(rest.by_ref().take(2).map(|h| h.to_ascii_lowercase()));
                }
            }
            out
        }),
    ]
}

// spec: CLOUD-011
// acceptance: independent
// Jede Textspalte der Kopie, die einen freien Wert tragen kann, mal jede Schreibweise.
#[test]
fn a_known_secret_is_found_in_every_column_and_spelling() {
    let places: &[(&str, &str)] = &[
        ("urls.title_1", "UPDATE urls SET title_1=?1 WHERE id=1"),
        (
            "urls.meta_desc_1",
            "UPDATE urls SET meta_desc_1=?1 WHERE id=1",
        ),
        ("urls.h1_1", "UPDATE urls SET h1_1=?1 WHERE id=1"),
        (
            "urls.url",
            "UPDATE urls SET url='https://example.org/?t='||?1 WHERE id=2",
        ),
        (
            "urls.address",
            "UPDATE urls SET address='https://example.org/?t='||?1 WHERE id=2",
        ),
        (
            "urls.redirect_url",
            "UPDATE urls SET redirect_url='https://example.org/?t='||?1 WHERE id=2",
        ),
        ("urls.status", "UPDATE urls SET status=?1 WHERE id=2"),
        (
            "urls.content_type",
            "UPDATE urls SET content_type=?1 WHERE id=2",
        ),
        (
            "links.target_raw",
            "UPDATE links SET target_raw='/?t='||?1 WHERE id=1",
        ),
        (
            "links.anchor",
            "UPDATE links SET anchor='vor '||?1||' nach' WHERE id=1",
        ),
        ("links.alt_text", "UPDATE links SET alt_text=?1 WHERE id=1"),
        (
            "links.link_path",
            "UPDATE links SET link_path=?1 WHERE id=1",
        ),
        ("canonicals.raw", "UPDATE canonicals SET raw='/?t='||?1"),
        ("sitemaps.error", "UPDATE sitemaps SET error=?1"),
        (
            "sitemaps.url",
            "UPDATE sitemaps SET url='https://example.org/?t='||?1",
        ),
        (
            "sitemap_entries.loc_raw",
            "UPDATE sitemap_entries SET loc_raw='https://example.org/?t='||?1",
        ),
        (
            "sitemap_entries.lastmod",
            "UPDATE sitemap_entries SET lastmod=?1",
        ),
        ("robots_files.body", "UPDATE robots_files SET body='# '||?1"),
        (
            "http_headers.value",
            "UPDATE http_headers SET value=?1 WHERE url_id=1",
        ),
        (
            "crawl_meta.value",
            "INSERT OR REPLACE INTO crawl_meta VALUES ('user_agent','Bot '||?1)",
        ),
    ];
    let secrets = [KnownSecret::basic("Testintegration", "nutzer", SECRET)];
    let mut missed = Vec::new();
    for (place, sql) in places {
        for (name, value) in spellings() {
            let site = Site::new();
            site.edit(|c| c.execute(sql, [&value]).unwrap());
            match site.build_with(&secrets) {
                Err(ShareError::Refused(findings)) => {
                    let message = ShareError::Refused(findings.clone()).to_string();
                    let (table, column) = place.split_once('.').unwrap();
                    assert!(
                        findings
                            .iter()
                            .any(|f| f.table == table && f.column == column),
                        "{place}: {findings:?}"
                    );
                    assert!(message.contains("Testintegration"), "{message}");
                    assert!(
                        !message.contains(SECRET) && !message.contains(&value),
                        "{message}"
                    );
                }
                Ok(_) => missed.push(format!("{place} ({name})")),
                Err(other) => panic!("{place}: {other}"),
            }
        }
    }
    assert!(missed.is_empty(), "Geheimnis nicht gefunden: {missed:#?}");
}

// spec: CLOUD-011
// acceptance: independent
// Quelltext wird entpackt durchsucht, gleich wie er gespeichert ist; die Meldung nennt `page_html`.
#[test]
fn a_known_secret_is_found_in_the_page_source() {
    let secrets = [KnownSecret::basic("Testintegration", "nutzer", SECRET)];
    for (name, value) in spellings() {
        for compression in ["zstd", "none", "ohne Angabe"] {
            let site = Site::new();
            let html = format!("<html><!-- {value} --></html>");
            site.edit(|c| {
                set_html(c, 2, html.as_bytes());
                match compression {
                    "zstd" => 0,
                    "none" => c
                        .execute(
                            "UPDATE page_html SET compression='none', body=?1 WHERE url_id=2",
                            [html.as_bytes()],
                        )
                        .unwrap(),
                    _ => c
                        .execute(
                            "UPDATE page_html SET compression=NULL, body=?1 WHERE url_id=2",
                            [html.as_bytes()],
                        )
                        .unwrap(),
                }
            });
            let findings = refused(&site, &secrets, &[SECRET, &value]);
            assert!(
                findings
                    .iter()
                    .any(|f| f.table == "page_html" && f.count == 1),
                "{name}, {compression}: {findings:?}"
            );
        }
    }
}

// spec: CLOUD-011
// acceptance: independent
// Die Lage im Quelltext spielt keine Rolle, auch nicht über Grenzen eines blockweisen Lesers hinweg.
#[test]
fn a_secret_across_block_boundaries_is_found() {
    let secret = "Geheimwert-0123456789";
    let secrets = [KnownSecret::new("Test", secret)];
    let mut missed = Vec::new();
    for boundary in [
        4096,
        8192,
        16_384,
        32_768,
        65_536,
        131_072,
        262_144,
        1 << 20,
        1 << 21,
    ] {
        for before in [1, 10, 20] {
            let mut html = vec![b'a'; boundary - before];
            html.extend_from_slice(secret.as_bytes());
            html.extend_from_slice(&[b'b'; 5000]);
            let site = Site::new();
            site.edit(|c| set_html(c, 1, &html));
            if !is_refused(&site, &secrets) {
                missed.push(boundary - before);
            }
        }
    }
    assert!(missed.is_empty(), "nicht gefunden ab Byte {missed:?}");
}

// spec: CLOUD-011
// acceptance: independent
// Unter 8 Zeichen wird nicht gesucht, ab 8 schon.
#[test]
fn the_minimum_length_is_eight() {
    for (value, expected) in [("123456", false), ("abc-567", false), ("abc-5678", true)] {
        let site = Site::new();
        site.edit(|c| set_html(c, 1, format!("<p>{value}</p>").as_bytes()));
        assert_eq!(
            is_refused(&site, &[KnownSecret::new("Test", value)]),
            expected,
            "{value}"
        );
    }
}

// spec: CLOUD-011
// acceptance: independent
// Werte eigener Request-Header des Crawls werden ohne Zutun des Aufrufers gesucht.
#[test]
fn own_request_header_values_are_searched_automatically() {
    let mut config = CrawlConfig::default();
    config.http.headers = vec![HeaderEntry {
        name: "X-Zugang".into(),
        value: "kopfwert-4711-abc".into(),
        host: None,
    }];
    let site = Site::with_config(config);
    // Ohne Vorkommen: Kopie entsteht, der Wert steht nirgends darin.
    let received = site.copy();
    received.assert_absent("kopfwert-4711-abc");
    received.assert_absent("X-Zugang");
    std::fs::remove_file(&received.copy.path).unwrap();

    site.edit(|c| set_html(c, 1, b"<p>kopfwert-4711-abc</p>"));
    let findings = refused(&site, &[], &["kopfwert-4711-abc"]);
    assert!(findings.iter().any(|f| f.table == "page_html"));
}

// spec: CLOUD-011
// acceptance: independent
// Eigene Header: Zugangsdaten nach dem Namen oder ein langer gemischter Wert verweigern das Senden, alles andere ist ein Hinweis mit
// eigener Bestätigung. Der Header selbst geht nie mit.
#[test]
fn own_headers_refuse_or_ask_depending_on_name_and_value() {
    let cases = [
        // Name sagt: Zugangsdaten.
        ("Authorization", "abcdefgh", true),
        ("proxy-authorization", "abcdefgh", true),
        ("COOKIE", "abcdefgh", true),
        ("X-Api-Key", "abcdefgh", true),
        ("x-csrf-TOKEN", "abcdefgh", true),
        ("X-Client-Secret", "abcdefgh", true),
        ("X-Auth", "abcdefgh", true),
        ("X-Passwort", "abcdefgh", true),
        ("X-Session-Id", "abcdefgh", true),
        ("X-Hub-Signature", "abcdefgh", true),
        // Der Wert sieht wie ein Schlüssel aus.
        ("X-Env", "a1b2c3d4e5f6a7b8", true),
        // Harmlos.
        ("X-Env", "staging1", false),
        ("X-Env", "a1b2c3d4e5f6a7b", false),
        ("X-Env", "abcdefghijklmnopqrst", false),
        ("X-Env", "12345678901234567890", false),
        ("Accept-Language", "deutsch-schweiz", false),
    ];
    let mut wrong = Vec::new();
    for (name, value, refuses) in cases {
        let mut config = CrawlConfig::default();
        config.http.headers = vec![HeaderEntry {
            name: name.into(),
            value: value.into(),
            host: None,
        }];
        let site = Site::with_config(config);
        // Ohne Vorkommen im Quelltext: kein Hinweis, und der Header geht nicht mit.
        let received = site.copy();
        if !received.copy.needs_confirmation.is_empty() {
            wrong.push(format!("{name}: {value} ohne Fund"));
        }
        received.assert_absent(value);
        std::fs::remove_file(&received.copy.path).unwrap();

        site.edit(|c| set_html(c, 1, format!("<p>{value}</p>").as_bytes()));
        match site.build() {
            Err(ShareError::Refused(findings)) if refuses => {
                assert!(findings.iter().any(|f| f.table == "page_html"));
            }
            Ok(copy) if !refuses => {
                let named = copy
                    .needs_confirmation
                    .iter()
                    .any(|f| f.table == "page_html" && !f.to_string().contains(value));
                if !named {
                    wrong.push(format!("{name}: {value} ohne Hinweis"));
                }
            }
            Ok(_) => wrong.push(format!("{name}: {value} nicht verweigert")),
            Err(ShareError::Refused(_)) => wrong.push(format!("{name}: {value} verweigert")),
            Err(other) => panic!("{name}: {other}"),
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

// spec: CLOUD-011
// acceptance: independent
// Eigener `Cookie`-Header: Jeder einzelne Wert wird gesucht. Ab 16 Zeichen mit Buchstaben und Ziffern verweigert er das Senden, sonst ab
// 8 Zeichen verlangt er eine Bestätigung.
#[test]
fn every_value_of_an_own_cookie_header_is_searched() {
    const SID: &str = "a1b2c3d4e5f6a7b8c9d0";
    const TOKEN: &str = "YWJjMTIzNDU2Nzg5MGRlZg==";
    #[derive(Debug, PartialEq)]
    enum Outcome {
        Refused,
        Asked,
        Clean,
    }
    use Outcome::{Asked, Clean, Refused};
    let header = format!(
        "lang=de; sid={SID};ansicht=dunkelblau; kurz=abc1234; fast=a1b2c3d4e5f6a7b; ziffern=12345678901234567890; tok={TOKEN}; zitat=\"q1w2e3r4t5z6u7i8o9\""
    );
    let cases: Vec<(String, Outcome)> = vec![
        (header.clone(), Refused),
        (SID.into(), Refused),
        (base64(SID.as_bytes()), Refused),
        (TOKEN.into(), Refused),
        (percent(TOKEN), Refused),
        ("q1w2e3r4t5z6u7i8o9".into(), Refused),
        ("dunkelblau".into(), Asked),
        ("a1b2c3d4e5f6a7b".into(), Asked),
        ("12345678901234567890".into(), Asked),
        ("abc1234".into(), Clean),
        ("de".into(), Clean),
        ("ansicht".into(), Clean),
    ];
    let mut wrong = Vec::new();
    for name in ["Cookie", "cookie"] {
        for (value, expected) in &cases {
            let mut config = CrawlConfig::default();
            config.http.headers = vec![HeaderEntry {
                name: name.into(),
                value: header.clone(),
                host: None,
            }];
            let site = Site::with_config(config);
            site.edit(|c| set_html(c, 1, format!("<i>{value}</i>").as_bytes()));
            let found = match site.build() {
                Err(e @ ShareError::Refused(_)) => {
                    assert!(!e.to_string().contains(value.as_str()), "{e}");
                    Refused
                }
                Err(other) => panic!("{value}: {other}"),
                Ok(copy) if copy.needs_confirmation.is_empty() => Clean,
                Ok(copy) => {
                    for finding in &copy.needs_confirmation {
                        assert!(!finding.to_string().contains(value.as_str()), "{finding}");
                    }
                    Asked
                }
            };
            if found != *expected {
                wrong.push(format!("{name}, {value}: {found:?} statt {expected:?}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

// spec: CLOUD-011
// acceptance: independent
// Steht ein Geheimnis nur dort, wo die Bereinigung es entfernt, wird gesendet, und die Kopie enthält es in keiner Schreibweise.
#[test]
fn secrets_in_removed_places_do_not_block_and_do_not_travel() {
    let mut config = CrawlConfig::default();
    config.http.headers = vec![HeaderEntry {
        name: "X-Token".into(),
        value: SECRET.into(),
        host: None,
    }];
    let site = Site::with_config(config);
    site.edit(|c| {
        for (i, (_, value)) in spellings().into_iter().enumerate() {
            let i = i as i64;
            add_header(c, 1, "request", i, "Authorization", &value);
            add_header(c, 1, "response", 10 + i, "Set-Cookie", &value);
            add_header(c, 1, "response", 20 + i, "X-Echo", &value);
            c.execute(
                "INSERT INTO cookies(url_id,position,origin,name,value,secure,http_only,raw)
                 VALUES (1,?1,'response','sid',?2,0,0,?2)",
                rusqlite::params![i, value],
            )
            .unwrap();
            c.execute(
                "INSERT INTO crawl_events(at,kind,code,message) VALUES ('x','x','x',?1)",
                [&value],
            )
            .unwrap();
        }
        c.execute(
            "UPDATE urls SET robots_matched_line=?1, title_2=?1",
            [SECRET],
        )
        .unwrap();
    });
    let copy = site
        .build_with(&[KnownSecret::basic("Test", "nutzer", SECRET)])
        .unwrap();
    let received = Received::unpack(copy, &site.dir.path().join("empfangen"));
    for (_, value) in spellings() {
        received.assert_absent(&value);
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Cookies der Website

const COOKIE: &str = "a1b2c3d4e5f6a7b8c9d0e1f2a3b4c5d6";

fn site_with_cookie(config: CrawlConfig, value: &str) -> Site {
    let site = Site::with_config(config);
    site.edit(|c| {
        c.execute(
            "INSERT INTO cookies(url_id,position,origin,name,value,secure,http_only,raw)
             VALUES (1,0,'response','k',?1,0,0,'k='||?1)",
            [value],
        )
        .unwrap();
        set_html(
            c,
            1,
            format!("<html lang=de><i id='{value}'></i></html>").as_bytes(),
        );
    });
    site
}

/// Die drei Arten der Anmeldung aus CLOUD-010.
fn logins() -> Vec<(&'static str, CrawlConfig)> {
    let mut basic = CrawlConfig::default();
    basic.auth.basic = vec![BasicAuth {
        prefix: "https://example.org/".into(),
        username: "nutzer".into(),
        secret_ref: "ref".into(),
    }];
    let mut form = CrawlConfig::default();
    form.auth.form = vec![FormLogin {
        login_url: "https://example.org/login".into(),
        ..FormLogin::default()
    }];
    let mut profile = CrawlConfig::default();
    profile.auth.profile_refs = vec!["kunde".into()];
    vec![("Basic", basic), ("Formular", form), ("Profil", profile)]
}

// spec: CLOUD-011
// acceptance: independent
#[test]
fn a_site_cookie_needs_confirmation_without_login_and_blocks_with_login() {
    let site = site_with_cookie(CrawlConfig::default(), COOKIE);
    let copy = site.build().unwrap();
    assert!(!copy.with_login);
    assert!(
        copy.needs_confirmation
            .iter()
            .any(|f| f.table == "page_html" && f.kind == FindingKind::SiteCookie && f.count == 1),
        "{:?}",
        copy.needs_confirmation
    );
    for finding in &copy.needs_confirmation {
        assert!(!finding.to_string().contains(COOKIE));
    }

    for (name, config) in logins() {
        let findings = refused(&site_with_cookie(config.clone(), COOKIE), &[], &[COOKIE]);
        assert!(
            findings.iter().any(|f| f.table == "page_html"),
            "{name}: {findings:?}"
        );
        // Ohne Fund ist ein Crawl mit Anmeldung sendbar und als solcher gekennzeichnet.
        assert!(
            Site::with_config(config).build().unwrap().with_login,
            "{name}"
        );
    }
}

// spec: CLOUD-011
// acceptance: independent
// Gesucht werden nur Werte ab 16 Zeichen mit Buchstaben und Ziffern.
#[test]
fn short_or_plain_cookies_are_no_finding() {
    let (_, login) = logins().remove(0);
    for (value, expected) in [
        ("de", false),
        ("a1b2c3d4e5f6a7b", false),
        ("a1b2c3d4e5f6a7b8", true),
        ("1234567890123456789", false),
        ("abcdefghijklmnopqrst", false),
    ] {
        let copy = site_with_cookie(CrawlConfig::default(), value)
            .build()
            .unwrap();
        assert_eq!(!copy.needs_confirmation.is_empty(), expected, "{value}");
        assert_eq!(
            is_refused(&site_with_cookie(login.clone(), value), &[]),
            expected,
            "{value} mit Anmeldung"
        );
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Inhaltskennung (CLOUD-014)

// spec: CLOUD-014
// acceptance: independent
// Unwesentliches ändert die Kennung nicht: Ansichts-Caches, Programmversion, neu gepackter Quelltext, Tabellen außerhalb der Kopie.
#[test]
fn the_content_id_ignores_what_does_not_matter() {
    let site = Site::new();
    let id = site.content_id();
    assert_eq!(id.len(), 64);
    assert!(id
        .bytes()
        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)));
    assert_eq!(site.content_id(), id, "zweiter Bau");
    let changes = [
        (
            "Sortieren und Filtern",
            "INSERT INTO view_cache VALUES ('internal','x','y',1,x'0102')",
        ),
        (
            "Programmversion",
            "UPDATE crawl_meta SET value='9.9.9' WHERE key='last_writer_version'",
        ),
        (
            "Zeitpunkt der Konfiguration",
            "UPDATE crawl_config SET updated_at='2026-12-01T00:00:00.000Z'",
        ),
        (
            "Name",
            "UPDATE crawl_meta SET value='Anderer Name' WHERE key='name'",
        ),
        (
            "Herzschlag",
            "UPDATE crawl_meta SET value='2026-10-14T00:00:00.000Z' WHERE key='heartbeat_at'",
        ),
        (
            "Protokoll",
            "INSERT INTO crawl_events(at,kind,code,message) VALUES ('a','b','c','d')",
        ),
        (
            "Anfrage-Header",
            "INSERT INTO http_headers VALUES (1,'request',0,'User-Agent','x')",
        ),
        (
            "entfallender Header",
            "INSERT INTO http_headers VALUES (1,'response',90,'X-Zaehler','5')",
        ),
        ("Neuaufbau", "VACUUM"),
    ];
    for (name, sql) in changes {
        site.edit(|c| c.execute_batch(sql).unwrap());
        assert_eq!(site.content_id(), id, "{name}");
    }
    site.edit(|c| {
        let html = b"<html><title>Seite 1</title></html>";
        c.execute(
            "UPDATE page_html SET body=?1 WHERE url_id=1",
            [zstd::stream::encode_all(&html[..], 19).unwrap()],
        )
        .unwrap();
        // Dieselben Zeilen in anderer Einfügereihenfolge.
        c.execute_batch(
            "CREATE TEMP TABLE t AS SELECT * FROM links; DELETE FROM links;
             INSERT INTO links SELECT * FROM t ORDER BY id DESC;",
        )
        .unwrap();
    });
    assert_eq!(site.content_id(), id, "anders gepackt und eingefügt");

    // Öffnen zum Schreiben durch die App.
    drop(os_store::CrawlFile::open(&site.file, os_store::OpenMode::ReadWrite).unwrap());
    assert_eq!(site.content_id(), id, "geöffnet");
}

// spec: CLOUD-014
// acceptance: independent
// Jede inhaltliche Änderung in einer der genannten Sichten ergibt eine eigene Kennung.
#[test]
fn the_content_id_sees_every_change() {
    let mut threads = CrawlConfig::default();
    threads.speed.threads = 2;
    let changes = [
        "UPDATE urls SET address=address||'x' WHERE id=2",
        "UPDATE urls SET is_internal=0 WHERE id=2",
        "UPDATE urls SET state='queued' WHERE id=2",
        "UPDATE urls SET content_type='text/plain' WHERE id=2",
        "UPDATE urls SET status_code=201 WHERE id=2",
        "UPDATE urls SET status='Ok' WHERE id=2",
        "UPDATE urls SET indexability='Non-Indexable' WHERE id=2",
        "UPDATE urls SET indexability_status='noindex' WHERE id=2",
        "UPDATE urls SET title_1='Titel ' WHERE id=2",
        "UPDATE urls SET title_1=NULL WHERE id=2",
        "UPDATE urls SET title_1='' WHERE id=2",
        "UPDATE urls SET meta_desc_1='x' WHERE id=2",
        "UPDATE urls SET h1_1='h2', h2_1='h1' WHERE id=2",
        "UPDATE urls SET h2_1='x' WHERE id=2",
        "UPDATE urls SET word_count=11 WHERE id=2",
        "UPDATE urls SET size_bytes=1001 WHERE id=2",
        "UPDATE urls SET transferred_bytes=5 WHERE id=2",
        "UPDATE urls SET response_time_ms=21 WHERE id=2",
        "UPDATE urls SET crawl_depth=2 WHERE id=2",
        "UPDATE urls SET folder_depth=1 WHERE id=2",
        "UPDATE urls SET redirect_url='https://example.org/neu' WHERE id=2",
        "UPDATE urls SET redirect_type='http' WHERE id=2",
        "UPDATE urls SET http_version='HTTP/2' WHERE id=2",
        "UPDATE urls SET hash_md5='ff' WHERE id=2",
        "UPDATE urls SET last_modified='2026-01-01T00:00:00.000Z' WHERE id=2",
        "UPDATE urls SET crawl_timestamp='2026-10-13T07:37:01.000Z' WHERE id=2",
        "UPDATE url_counters SET inlinks=9 WHERE url_id=2",
        "UPDATE url_counters SET external_outlinks=9 WHERE url_id=2",
        "UPDATE canonicals SET resolved='https://example.org/c'",
        "DELETE FROM urls WHERE id=4",
        "UPDATE links SET anchor='a', alt_text='bc' WHERE id=1",
        "UPDATE links SET follow=0 WHERE id=1",
        "UPDATE links SET rel='' WHERE id=1",
        "UPDATE links SET rel='sponsored' WHERE id=1",
        "UPDATE links SET target_attr='_blank' WHERE id=1",
        "UPDATE links SET link_position='Footer' WHERE id=1",
        "UPDATE links SET link_type='Image' WHERE id=1",
        "DELETE FROM links WHERE id=2",
        "INSERT INTO links SELECT 3,source_id,target_id,target_raw,link_type,2,anchor,alt_text,follow,rel,target_attr,path_type,link_path,link_position,link_origin,in_head,crawlable,uncrawlable_reason,pdf_page FROM links WHERE id=1",
        "UPDATE sitemap_entries SET lastmod='2026-10-02'",
        "UPDATE sitemap_entries SET lastmod=NULL",
        "UPDATE sitemap_entries SET changefreq='daily'",
        "UPDATE sitemap_entries SET priority=0.6",
        "UPDATE sitemap_entries SET loc_raw='/b'",
        "UPDATE http_headers SET value='text/html' WHERE url_id=2",
        "UPDATE http_headers SET name='ETag' WHERE url_id=2",
        "INSERT INTO http_headers VALUES (2,'response',1,'X-Robots-Tag','noindex')",
        "UPDATE page_html SET encoding='windows-1252' WHERE url_id=2",
        "UPDATE page_html SET truncated=1 WHERE url_id=2",
        "DELETE FROM page_html WHERE url_id=2",
        "UPDATE crawl_meta SET value='limit_reached' WHERE key='end_reason'",
        "UPDATE crawl_meta SET value='2026-10-13T07:40:01.000Z' WHERE key='ended_at'",
        "UPDATE crawl_meta SET value='2026-10-13T07:36:01.000Z' WHERE key='started_at'",
        "INSERT OR REPLACE INTO crawl_meta VALUES ('restricted','1')",
        "INSERT OR REPLACE INTO crawl_meta VALUES ('user_agent','Anderer Bot')",
    ];
    let mut ids = BTreeMap::new();
    ids.insert(Site::new().content_id(), "unverändert");
    let mut same = Vec::new();
    for sql in changes {
        let site = Site::new();
        site.edit(|c| c.execute_batch(sql).unwrap());
        if let Some(other) = ids.insert(site.content_id(), sql) {
            same.push(format!("{sql} = {other}"));
        }
    }
    for (name, html) in [
        (
            "ein Byte Quelltext",
            &b"<html><title>Seite 3</title></html>"[..],
        ),
        (
            "ein Byte mehr",
            &b"<html><title>Seite 2</title></html>\n"[..],
        ),
    ] {
        let site = Site::new();
        site.edit(|c| set_html(c, 2, html));
        if let Some(other) = ids.insert(site.content_id(), name) {
            same.push(format!("{name} = {other}"));
        }
    }
    if let Some(other) = ids.insert(Site::with_config(threads).content_id(), "Konfiguration") {
        same.push(format!("Konfiguration = {other}"));
    }
    assert!(same.is_empty(), "gleiche Kennung: {same:#?}");
}

// ---------------------------------------------------------------------------------------------------------------
// Sendbar oder nicht (CLOUD-018, CLOUD-010)

fn verdict(site: &Site) -> Assessment {
    let verdict = assess(&site.file, &SystemClock).unwrap();
    // Der Bau folgt demselben Urteil und legt sonst nichts an.
    match (verdict, site.build()) {
        (Assessment::Sendable, Ok(copy)) => std::fs::remove_file(copy.path).unwrap(),
        (Assessment::NotSendable(a), Err(ShareError::NotSendable(b))) => assert_eq!(a, b),
        (a, b) => panic!("Erkennung {a:?}, Bau {b:?}"),
    }
    assert_eq!(listing(&site.out()).len(), 0);
    verdict
}

// spec: CLOUD-010
// acceptance: independent
#[test]
fn only_completed_spider_crawls_can_be_sent() {
    for state in ["Running", "Paused", "Incomplete", "Failed"] {
        let site = Site::new();
        site.edit(|c| {
            c.execute("UPDATE crawl_meta SET value=?1 WHERE key='state'", [state])
                .unwrap();
            c.execute(
                "UPDATE crawl_meta SET value=?1 WHERE key='heartbeat_at'",
                [Timestamp::now_utc()
                    .plus(std::time::Duration::from_secs(60))
                    .to_db()],
            )
            .unwrap();
        });
        let Assessment::NotSendable(NotSendable::State(found)) = verdict(&site) else {
            panic!("{state}")
        };
        assert_eq!(found, state.parse::<CrawlState>().unwrap());
    }
    // Ein abgestürzter Lauf steht noch auf `Running`.
    let site = Site::new();
    site.edit(|c| {
        c.execute(
            "UPDATE crawl_meta SET value='Running' WHERE key='state'",
            [],
        )
        .unwrap()
    });
    assert!(matches!(
        verdict(&site),
        Assessment::NotSendable(NotSendable::State(_))
    ));
    let site = Site::new();
    site.edit(|c| {
        c.execute_batch(
            "UPDATE crawl_meta SET value='list' WHERE key='mode'; DELETE FROM crawl_meta WHERE key='start_url';",
        )
        .unwrap()
    });
    assert_eq!(
        verdict(&site),
        Assessment::NotSendable(NotSendable::ListMode)
    );
    for reason in ["limit_reached", "stopped"] {
        let site = Site::new();
        site.edit(|c| {
            c.execute(
                "UPDATE crawl_meta SET value=?1 WHERE key='end_reason'",
                [reason],
            )
            .unwrap()
        });
        assert_eq!(verdict(&site), Assessment::Sendable, "{reason}");
    }
}

// spec: CLOUD-018
// acceptance: independent
// Die gespeicherten Daten entscheiden, nicht die Schalter.
#[test]
fn stored_source_and_headers_decide() {
    let cases = [
        ("", Assessment::Sendable),
        (
            "DELETE FROM crawl_meta WHERE key IN ('html_stored','response_headers_stored')",
            Assessment::Sendable,
        ),
        (
            "DELETE FROM http_headers",
            Assessment::NotSendable(NotSendable::HeadersNotStored),
        ),
        (
            "UPDATE http_headers SET direction='request'",
            Assessment::NotSendable(NotSendable::HeadersNotStored),
        ),
        (
            "UPDATE http_headers SET name='Set-Cookie'",
            Assessment::NotSendable(NotSendable::HeadersNotStored),
        ),
        (
            "DELETE FROM page_html",
            Assessment::NotSendable(NotSendable::NoHtmlPages),
        ),
        (
            "DELETE FROM page_html; UPDATE crawl_meta SET value='0' WHERE key='html_stored'",
            Assessment::NotSendable(NotSendable::SourceNotStored),
        ),
        (
            "DELETE FROM page_html; DELETE FROM http_headers; DELETE FROM crawl_meta WHERE key='html_stored'",
            Assessment::NotSendable(NotSendable::SourceNotStored),
        ),
    ];
    for (sql, expected) in cases {
        let site = Site::new();
        site.edit(|c| c.execute_batch(sql).unwrap());
        assert_eq!(verdict(&site), expected, "{sql}");
    }
}

// spec: CLOUD-018
// acceptance: independent
// Migrierte Datei (Schema 6) mit und ohne Quelltext.
#[test]
fn an_old_file_is_judged_by_its_data() {
    let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/crawl-files/schema-v6-html.ospider");
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("alt.ospider");
    std::fs::copy(fixture, &file).unwrap();
    let before = listing(dir.path());
    assert_eq!(assess(&file, &SystemClock).unwrap(), Assessment::Sendable);
    assert_eq!(listing(dir.path()), before);
    edit(&file, |c| c.execute("DELETE FROM page_html", []).unwrap());
    assert_eq!(
        assess(&file, &SystemClock).unwrap(),
        Assessment::NotSendable(NotSendable::SourceNotStored)
    );
}
