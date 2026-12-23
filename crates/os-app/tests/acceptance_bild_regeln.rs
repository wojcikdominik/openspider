//! Unabhängige Abnahme von AI-026 über die App (Crawl → `ai.decisionsRun`): welche Bilder ein KI-Lauf lädt, wie oft und
//! nach welchen Regeln des Crawls (robots.txt, Zielschutz, Anmeldung, Proxy, Weiterleitungen, fremde Hosts, Größe), dazu
//! Statuswerte und Detailgründe aus AI-020, Nachtrag 22.12.2026, und die Festlegungen vom 23.12.2026.
//!
//! Jeder Test zählt am eigenen Bildserver; das Protokoll beginnt nach dem Crawl neu.
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

mod acceptance_bild_support;

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::time::Duration;

use acceptance_bild_support::d05::{self, serial};
use acceptance_bild_support::*;
use os_fetch::guard::TestNetwork;
use os_model::{CrawlState, RobotsMode};
use serde_json::{json, Value};

const MIB: u64 = 1024 * 1024;

// ---------------------------------------------------------------------------------------------------------------
// Welche Bilder, wie oft

// spec: AI-026
// spec: AI-030
// spec: AI-056
// „je tatsächlich benötigtem Bild genau einen Abruf mit dem User-Agent des Crawls, dazu einen Abruf von /robots.txt und
// keine Seite; Inhalt von urls … vorher und nachher gleich“; Paare (Bild-URL, normalisierter Alt-Text), Groß- und
// Kleinschreibung unterscheiden; `data:`-Bilder, nur verlinkte Bilder und CSS-Hintergründe gehören nicht dazu.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn ein_abruf_je_bild_ein_request_je_paar_und_keine_seite() {
    let _s = serial().await;
    let f = Fall::neu(
        Wahl::default(),
        |s| {
            let daten = format!("data:image/png;base64,{}", grafik::base64(&farbe(9)));
            let start = [
                img("/a.png", "Rotes Quadrat"),
                img("/b.png", "Grünes Quadrat"),
                img("/b.png", "IMG_2034"),
                img("/deko.png", ""),
                "<p><img src=\"/ohne.png\"></p>".into(),
                img("/vektor.svg", "Vektor"),
                img(&daten, "Eingebettet"),
                "<div style=\"background-image:url(/hintergrund.png)\">x</div>".into(),
                "<a href=\"/nur-link.png\">Bild</a> <a href=\"/zwei\">Zwei</a>".into(),
            ]
            .concat();
            s.setze(HOST, "/", seite("Start", &start));
            let zwei = [
                img("/a.png", "  Rotes   Quadrat "),
                img("/b.png", "grünes quadrat"),
            ]
            .concat();
            s.setze(HOST, "/zwei", seite("Zwei", &zwei));
            for (i, p) in [
                "/a.png",
                "/b.png",
                "/deko.png",
                "/ohne.png",
                "/hintergrund.png",
                "/nur-link.png",
            ]
            .iter()
            .enumerate()
            {
                s.setze(HOST, p, Antwort::png(farbe(i as u8)));
            }
            s.setze(
                HOST,
                "/vektor.svg",
                Antwort::neu(
                    200,
                    "image/svg+xml",
                    "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"40\" height=\"40\"/>",
                ),
            );
        },
        |c, _| {
            c.http.headers = vec![os_model::config::HeaderEntry {
                name: "X-Abnahme".into(),
                value: "bild-026".into(),
                host: None,
            }];
        },
    )
    .await;
    let vorher = crawl_daten(&f.datei);
    let r = f.lauf().await;

    let mut abrufe = f.site.ohne_robots();
    abrufe.sort();
    assert_eq!(abrufe, ["GET ai.test/a.png", "GET ai.test/b.png"]);
    assert_eq!(
        f.site.zahl(HOST, "/robots.txt"),
        1,
        "robots.txt einmal frisch"
    );
    let ua_crawl = f.crawl[0].kopfzeile("user-agent").map(str::to_string);
    assert!(ua_crawl.is_some());
    for a in f.site.abrufe() {
        assert_eq!(a.kopfzeile("user-agent"), ua_crawl.as_deref(), "{a:?}");
        if a.pfad != "/robots.txt" {
            assert_eq!(a.kopfzeile("x-abnahme"), Some("bild-026"), "{a:?}");
        }
    }

    let anfragen = f.ki.anfragen();
    assert_eq!(anfragen.len(), 4, "ein Request je Paar");
    let (a, b) = (farbe(0), farbe(1));
    let mut gesendet: Vec<bool> = Vec::new();
    for q in &anfragen {
        let bilder = bilder_in(q);
        assert_eq!(bilder.len(), 1, "je Request genau ein Bild");
        assert_eq!(bilder[0].0, "image/png");
        assert!(bilder[0].1 == a || bilder[0].1 == b, "Bytes unverändert");
        gesendet.push(bilder[0].1 == a);
    }
    assert_eq!(gesendet.iter().filter(|x| **x).count(), 1);

    let ist: Vec<(String, Option<String>, String)> = f
        .eintraege(ALT_FRAGE)
        .into_iter()
        .map(|e| (e.url, e.alt, e.status))
        .collect();
    let e = |p: &str, alt: Option<&str>, s: &str| {
        (
            format!("http://ai.test{p}"),
            alt.map(str::to_string),
            s.to_string(),
        )
    };
    let mut soll = vec![
        e("/a.png", Some("Rotes Quadrat"), "Success"),
        e("/b.png", Some("Grünes Quadrat"), "Success"),
        e("/b.png", Some("IMG_2034"), "Success"),
        e("/b.png", Some("grünes quadrat"), "Success"),
        e("/deko.png", Some(""), LEER),
        e("/ohne.png", None, LEER),
        e("/vektor.svg", Some("Vektor"), FORMAT),
    ];
    soll.sort();
    let mut ist = ist;
    ist.sort();
    assert_eq!(ist, soll);

    assert_eq!(crawl_daten(&f.datei), vorher, "Crawl-Daten unverändert");
    let meldungen = r["notices"].to_string();
    assert!(
        meldungen.contains("Bilder: 2 geladen (") && meldungen.contains("0 nicht verfügbar"),
        "Zusammenfassung am Ende des Laufs: {meldungen}"
    );
}

// spec: AI-026
// spec: AI-020
// spec: AI-030
// „Ein Bild für zwei Fragen … im selben Lauf → 1 Abruf; dasselbe Bild mit Antwort 503 (alle Wiederholungen) → keine
// weitere Abruffolge im selben Lauf.“ „danach liefert der Server 200, neuer Lauf → genau dieser Eintrag wird geladen und
// gesendet“; ohne Feld `alt` ein Eintrag je Bild-URL.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn drei_fragen_ein_abruf_und_503_erst_im_neuen_lauf_wieder() {
    let _s = serial().await;
    let f = Fall::bilder(
        Wahl::default(),
        &[
            ("/a.png", "Eins"),
            ("/a.png", "Zwei"),
            ("/kaputt.png", "Drei"),
        ],
        |c, _| {
            c.http.retries_5xx = 1;
            bildfrage(c, "nur-bild", &["image"]);
            bildfrage(c, "bild-alt", &["image", "alt"]);
        },
    )
    .await;
    f.site.setze(HOST, "/kaputt.png", Antwort::fehler(503));
    f.lauf().await;
    assert_eq!(f.site.zahl(HOST, "/a.png"), 1);
    assert_eq!(
        f.site.zahl(HOST, "/kaputt.png"),
        2,
        "ein Abruf und eine Wiederholung für alle drei Fragen"
    );
    let nur = f.eintraege("nur-bild");
    assert_eq!(nur.len(), 2, "ein Eintrag je Bild-URL: {nur:?}");
    assert_eq!(f.eintraege("bild-alt").len(), 3);
    for frage in [ALT_FRAGE, "nur-bild", "bild-alt"] {
        for e in f.eintraege(frage) {
            let soll = if e.url.ends_with("/kaputt.png") {
                (UNERREICHBAR, Some("http_503"))
            } else {
                ("Success", None)
            };
            assert_eq!(
                (e.status.as_str(), e.detail.as_deref()),
                soll,
                "{frage}: {e:?}"
            );
        }
    }
    let vorher = f.ki.anfragen().len();

    let heil = farbe(77);
    f.site
        .setze(HOST, "/kaputt.png", Antwort::png(heil.clone()));
    f.site.neu_protokollieren();
    f.lauf().await;
    assert_eq!(f.site.ohne_robots(), ["GET ai.test/kaputt.png"]);
    let neu = f.ki.bilder().split_off(vorher);
    assert!(!neu.is_empty() && neu.iter().all(|(_, b)| *b == heil));
    for frage in [ALT_FRAGE, "nur-bild", "bild-alt"] {
        for e in f.eintraege(frage) {
            assert_eq!(
                (e.status.as_str(), &e.detail),
                ("Success", &None),
                "{frage}"
            );
        }
    }
    f.site.neu_protokollieren();
    f.lauf().await;
    assert_eq!(
        f.site.ohne_robots(),
        Vec::<String>::new(),
        "alles beantwortet"
    );
}

// spec: AI-026
// „nie während des laufenden Crawls“: automatische Ausführung an, Bildfrage aktiv → jedes Bild nur vom Crawl geladen,
// kein KI-Request; danach „KI-Analyse starten“ → Einträge laufen.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn waehrend_des_crawls_wird_kein_bild_fuer_die_ki_geladen() {
    let _s = serial().await;
    let f = Fall::bilder(
        Wahl::default(),
        &[("/a.png", "Eins"), ("/b.png", "Zwei")],
        |c, _| c.ai.auto_run.0 = true,
    )
    .await;
    // `Fall::neu` prüft 0 KI-Requests während des Crawls.
    for p in ["/a.png", "/b.png"] {
        let n = f
            .crawl
            .iter()
            .filter(|a| a.pfad == p && a.methode == "GET")
            .count();
        assert!(n <= 1, "{p}: {n} Abrufe während des Crawls");
    }
    tokio::time::sleep(Duration::from_millis(500)).await;
    f.nichts_hinaus("nach dem Crawl ohne Start");
    f.lauf().await;
    f.pruefe(&[("/a.png", "Success", None), ("/b.png", "Success", None)]);
}

// ---------------------------------------------------------------------------------------------------------------
// Ohne Voraussetzung kein Abruf

// spec: AI-018
// spec: AI-026
// „Bildaufgabe ohne Einwilligung → Pending (consent), 0 KI-Requests und 0 Bildabrufe“; der Dialog nennt Zahl der Bilder
// und Hosts. Nach der Bestätigung laufen genau diese Einträge.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn ohne_einwilligung_kein_abruf_und_der_dialog_nennt_bilder_und_hosts() {
    let _s = serial().await;
    let f = Fall::bilder(
        Wahl {
            einwilligung: None,
            ..Wahl::default()
        },
        &[("/a.png", "Eins"), ("/b.png", "Zwei"), ("/deko.png", "")],
        |_, _| {},
    )
    .await;
    f.lauf().await;
    f.nichts_hinaus("ohne Einwilligung");
    f.pruefe(&[
        ("/a.png", "Pending (consent)", None),
        ("/b.png", "Pending (consent)", None),
    ]);
    let d = f.dialog().await;
    assert_eq!(d["images"]["count"], json!(2), "{d}");
    assert_eq!(d["images"]["hosts"], json!(1), "{d}");
    f.nichts_hinaus("Dialog");
    f.einwilligen().await;
    f.nichts_hinaus("Bestätigung allein");
    f.lauf().await;
    f.pruefe(&[("/a.png", "Success", None), ("/b.png", "Success", None)]);
    assert_eq!(f.site.ohne_robots().len(), 2);
}

// spec: AI-018
// Die Einwilligung gilt je Feldmenge: Fehlt ein Feld (hier `image`), wird erneut gefragt – vor dem ersten Abruf.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn einwilligung_ohne_das_feld_bild_laedt_nichts() {
    let _s = serial().await;
    let f = Fall::bilder(
        Wahl {
            einwilligung: Some(vec!["alt", "image_context", "url", "title", "page_text"]),
            ..Wahl::default()
        },
        &[("/a.png", "Eins")],
        |_, _| {},
    )
    .await;
    f.lauf().await;
    f.nichts_hinaus("Einwilligung ohne Bild");
    f.pruefe(&[("/a.png", "Pending (consent)", None)]);
}

// spec: AI-012
// spec: AI-026
// Nicht bestätigte Kosten → `Pending (confirmation)` ohne Abruf; der Voranschlag selbst lädt nichts und nennt Einträge
// (ohne bekannte Ausschlüsse), Bilder und Hosts.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn voranschlag_und_unbestaetigte_kosten_laden_nichts() {
    let _s = serial().await;
    let f = Fall::bilder(
        Wahl {
            schwelle: 1,
            ..Wahl::default()
        },
        &[
            ("/a.png", "Eins"),
            ("/a.png", "Anders"),
            ("/b.png", "Zwei"),
            ("/deko.png", ""),
        ],
        |_, _| {},
    )
    .await;
    let v = d05::call(&f.app, "ai.costEstimate", Value::Null).await;
    f.nichts_hinaus("Voranschlag");
    let zahl: u64 = v["sections"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|s| s["rows"].as_array().cloned().unwrap_or_default())
        .map(|z| z["items"].as_u64().unwrap_or(0))
        .sum();
    assert_eq!(zahl, 3, "Items ohne leeres Alt: {v}");
    assert_eq!(v["images"]["count"], json!(2), "{v}");
    assert_eq!(v["images"]["hosts"], json!(1), "{v}");

    d05::run_ai(&f.app, false)
        .await
        .expect("Lauf ohne Bestätigung");
    f.nichts_hinaus("ohne Bestätigung");
    let e = f.eintraege(ALT_FRAGE);
    assert_eq!(
        e.iter()
            .filter(|e| e.status == "Pending (confirmation)")
            .count(),
        3,
        "{e:?}"
    );
    f.lauf().await;
    assert_eq!(f.site.ohne_robots().len(), 2);
    assert_eq!(f.ki.anfragen().len(), 3);
}

// spec: AI-013
// spec: AI-026
// „Budget 0 bei bezahltem Modell“ → `Budget exceeded`, 0 Abrufe.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn budget_null_laedt_nichts() {
    let _s = serial().await;
    let f = Fall::bilder(
        Wahl::default(),
        &[("/a.png", "Eins"), ("/b.png", "Zwei")],
        |c, _| c.ai.budget.crawl = os_model::budget::MicroUsd(0),
    )
    .await;
    f.lauf().await;
    f.nichts_hinaus("Budget 0");
    f.pruefe(&[
        ("/a.png", "Budget exceeded", None),
        ("/b.png", "Budget exceeded", None),
    ]);
}

// spec: AI-026
// „Schlüssel fehlt“ → 0 Abrufe.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn ohne_schluessel_kein_abruf() {
    let _s = serial().await;
    let f = Fall::bilder(
        Wahl {
            schluessel: false,
            ..Wahl::default()
        },
        &[("/a.png", "Eins")],
        |_, _| {},
    )
    .await;
    f.lauf().await;
    f.nichts_hinaus("ohne Schlüssel");
    let e = f.je_pfad();
    assert_ne!(e["/a.png"].0, "Success", "{e:?}");
    assert_ne!(e["/a.png"].0, UNERREICHBAR, "{e:?}");
}

// ---------------------------------------------------------------------------------------------------------------
// robots.txt

const SPERRE: &str = "User-agent: *\nDisallow: /geheim/\n";

fn bilder_mit_sperre(s: &Bildserver) {
    s.setze(HOST, "/robots.txt", Antwort::text(SPERRE));
    s.setze(HOST, "/umleitung.png", Antwort::weiter("/geheim/ziel.png"));
    s.setze(HOST, "/geheim/ziel.png", Antwort::png(farbe(50)));
}

const ROBOTS_BILDER: [(&str, &str); 3] = [
    ("/geheim/a.png", "Gesperrt"),
    ("/umleitung.png", "Umgeleitet"),
    ("/offen.png", "Offen"),
];

// spec: AI-026
// „robots.txt sperrt das Bild inzwischen → Skipped (image unavailable), Detail robots, 0 Abrufe des Bildes“; „jedes Ziel
// einzeln geprüft“ gilt auch für das Ziel einer Weiterleitung.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn robots_txt_gilt_frisch_auch_fuer_weiterleitungsziele() {
    let _s = serial().await;
    let f = Fall::bilder(Wahl::default(), &ROBOTS_BILDER, |_, _| {}).await;
    bilder_mit_sperre(&f.site);
    f.lauf().await;
    f.pruefe(&[
        ("/geheim/a.png", UNERREICHBAR, Some("robots")),
        ("/umleitung.png", UNERREICHBAR, Some("robots")),
        ("/offen.png", "Success", None),
    ]);
    assert_eq!(f.site.zahl(HOST, "/geheim/a.png"), 0);
    assert_eq!(f.site.zahl(HOST, "/geheim/ziel.png"), 0);
    assert_eq!(f.site.zahl(HOST, "/robots.txt"), 1);
    assert_eq!(f.ki.anfragen().len(), 1);
}

// spec: AI-026
// „mit dem Modus ‚ignorieren‘ im Crawl → geladen“.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn robots_modus_ignorieren_des_crawls_gilt_auch_fuer_bilder() {
    let _s = serial().await;
    let f = Fall::bilder(Wahl::default(), &ROBOTS_BILDER, |c, _| {
        c.robots.mode = RobotsMode::Ignore
    })
    .await;
    bilder_mit_sperre(&f.site);
    f.lauf().await;
    f.pruefe(&[
        ("/geheim/a.png", "Success", None),
        ("/umleitung.png", "Success", None),
        ("/offen.png", "Success", None),
    ]);
}

// spec: AI-026
// „eigene Dateien nach CRAWL-102“ gelten weiter: Die Datei des Servers wird dann nicht gefragt.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn eigene_robots_datei_des_crawls_gilt_auch_fuer_bilder() {
    let _s = serial().await;
    let f = Fall::bilder(Wahl::default(), &ROBOTS_BILDER, |_, _| {}).await;
    f.umstellen(|c| {
        c.robots.custom_files.insert(HOST.into(), SPERRE.into());
    })
    .await;
    f.lauf().await;
    f.pruefe(&[
        ("/geheim/a.png", UNERREICHBAR, Some("robots")),
        ("/offen.png", "Success", None),
    ]);
    assert_eq!(f.site.zahl(HOST, "/geheim/a.png"), 0);
}

// ---------------------------------------------------------------------------------------------------------------
// Weiterleitungen und Fehler

// spec: AI-026
// spec: AI-020
// „Weiterleitungskette über der Grenze → Detail redirects; 404 → http_404; Zeitlimit → timeout“; Nachtrag 23.12.2026,
// Punkt 2: fremder Host ohne Option → `redirects`, 401 → `auth`.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn weiterleitungen_und_fehler_mit_detailgrund() {
    let _s = serial().await;
    let f = Fall::bilder(
        Wahl::default(),
        &[
            ("/gut.png", "Gut"),
            ("/kurz0.png", "Kurze Kette"),
            ("/kette0.png", "Lange Kette"),
            ("/schleife.png", "Schleife"),
            ("/fremd.png", "Fremd"),
            ("/datei.png", "Datei"),
            ("/weg.png", "Weg"),
            ("/verboten.png", "Verboten"),
            ("/unangemeldet.png", "Unangemeldet"),
            ("/langsam.png", "Langsam"),
            ("/zu.png", "Zu"),
        ],
        |c, _| {
            c.limits.max_redirects = 2;
            c.advanced.response_timeout_s = 2;
        },
    )
    .await;
    let s = &f.site;
    s.setze(HOST, "/kurz0.png", Antwort::weiter("/kurz1.png"));
    s.setze(
        HOST,
        "/kurz1.png",
        Antwort::weiter("http://ai.test/kurz2.png"),
    );
    s.setze(HOST, "/kurz2.png", Antwort::png(farbe(60)));
    for i in 0..3 {
        s.setze(
            HOST,
            &format!("/kette{i}.png"),
            Antwort::weiter(&format!("/kette{}.png", i + 1)),
        );
    }
    s.setze(HOST, "/kette3.png", Antwort::png(farbe(61)));
    s.setze(HOST, "/schleife.png", Antwort::weiter("/schleife.png"));
    s.setze(
        HOST,
        "/fremd.png",
        Antwort::weiter("http://fremd.test/x.png"),
    );
    s.setze("fremd.test", "/x.png", Antwort::png(farbe(62)));
    s.setze(HOST, "/datei.png", Antwort::weiter("file:///etc/hosts"));
    s.setze(HOST, "/weg.png", Antwort::fehler(404));
    s.setze(HOST, "/verboten.png", Antwort::fehler(403));
    s.setze(HOST, "/unangemeldet.png", Antwort::fehler(401));
    s.setze(HOST, "/langsam.png", Antwort::fehler(200).als(Art::Haengt));
    s.setze(HOST, "/zu.png", Antwort::fehler(200).als(Art::Schliesst));
    f.lauf().await;
    f.pruefe(&[
        ("/gut.png", "Success", None),
        ("/kurz0.png", "Success", None),
        ("/kette0.png", UNERREICHBAR, Some("redirects")),
        ("/schleife.png", UNERREICHBAR, Some("redirects")),
        ("/fremd.png", UNERREICHBAR, Some("redirects")),
        ("/weg.png", UNERREICHBAR, Some("http_404")),
        ("/verboten.png", UNERREICHBAR, Some("http_403")),
        ("/unangemeldet.png", UNERREICHBAR, Some("auth")),
        ("/langsam.png", UNERREICHBAR, Some("timeout")),
        ("/zu.png", UNERREICHBAR, Some("connection")),
    ]);
    assert_eq!(f.je_pfad()["/datei.png"].0, UNERREICHBAR);
    assert_eq!(s.zahl(HOST, "/kette3.png"), 0, "Ziel hinter der Grenze");
    assert_eq!(s.zahl_host("fremd.test"), 0, "auch keine robots.txt dort");
    assert_eq!(f.ki.anfragen().len(), 2);
}

// ---------------------------------------------------------------------------------------------------------------
// Zielschutz

struct Geschuetzt {
    ki: Ki,
    www: Bildserver,
    app: os_app::App,
    datei: std::path::PathBuf,
    _dir: tempfile::TempDir,
}

/// Neues Testnetz für den KI-Lauf: `www` bleibt erreichbar, der Bildhost zeigt jetzt auf `bilder`. Ein neues Netz, weil
/// das alte seine früheren Antworten der Reihe nach abarbeitet.
fn neues_netz(app: &os_app::App, bilder: IpAddr) -> TestNetwork {
    let netz = TestNetwork::new();
    netz.answer("www.site.test", [IpAddr::V4(Ipv4Addr::LOCALHOST)]);
    netz.answer("bilder.site.test", [bilder]);
    netz.treat_as_public(IpAddr::V4(Ipv4Addr::LOCALHOST));
    os_app::session::protection::attach_test_network(app, netz.clone());
    netz
}

/// Mit `block` begonnener Crawl von `www.site.test` (über den MCP-Dienst der App) mit Bildern auf `www` und `bilder`;
/// 127.0.0.1 gilt im Testnetz als öffentlich, alles andere bleibt privat.
async fn geschuetzter_crawl() -> Geschuetzt {
    let ki = Ki::start().await;
    let www = Bildserver::start();
    let p = www.port;
    let inhalt = [
        img("/gut.png", "Gut"),
        img("/um.png", "Umgeleitet"),
        img("/zahl.png", "Adresse"),
        img(&format!("http://bilder.site.test:{p}/b.png"), "Bildhost"),
    ]
    .concat();
    www.setze("www.site.test", "/", seite("Start", &inhalt));
    for (i, pfad) in ["/gut.png", "/um.png", "/zahl.png"].iter().enumerate() {
        www.setze("www.site.test", pfad, Antwort::png(farbe(i as u8)));
    }
    www.setze("bilder.site.test", "/b.png", Antwort::png(farbe(4)));
    let dir = tempfile::tempdir().unwrap();
    let app = app(
        dir.path(),
        &ki,
        &Wahl::default().mit_externen(),
        Default::default(),
    );
    let netz = TestNetwork::new();
    netz.answer("www.site.test", [IpAddr::V4(Ipv4Addr::LOCALHOST)]);
    netz.answer("bilder.site.test", [IpAddr::V4(Ipv4Addr::LOCALHOST)]);
    netz.treat_as_public(IpAddr::V4(Ipv4Addr::LOCALHOST));
    os_app::session::protection::attach_test_network(&app, netz.clone());
    let mut cfg = profil(&www);
    cfg.network.resolve.clear();
    cfg.scope.all_subdomains = true;
    let zugang = os_app::mcp::session::Access(app.downgrade());
    tokio::task::spawn_blocking(move || {
        use os_mcp::SessionAccess as _;
        zugang.start_configured(
            os_mcp::SessionStart {
                source: os_mcp::SessionSource::Spider {
                    url: format!("http://www.site.test:{p}/"),
                },
                profile: None,
            },
            cfg,
            os_mcp::permissions::DomainPolicy::new(&[], false),
        )
    })
    .await
    .unwrap()
    .unwrap_or_else(|e| panic!("geschützter Crawl: {e:?}"));
    d05::wait_state(&app, CrawlState::Completed, Duration::from_secs(60)).await;
    let datei = d05::crawl_path(&app);
    assert_eq!(
        d05::meta(&datei, "private_targets").as_deref(),
        Some("block"),
        "Voraussetzung"
    );
    assert_eq!(www.zahl("bilder.site.test", "/b.png"), 1, "Voraussetzung");
    www.neu_protokollieren();
    Geschuetzt {
        ki,
        www,
        app,
        datei,
        _dir: dir,
    }
}

fn je_alt(datei: &std::path::Path) -> std::collections::BTreeMap<String, (String, Option<String>)> {
    eintraege(datei, ALT_FRAGE)
        .into_iter()
        .map(|e| (e.alt.unwrap_or_default(), (e.status, e.detail)))
        .collect()
}

// spec: AI-026
// spec: OUT-275
// „Bildhost löst beim KI-Lauf auf 10.0.0.5 auf, und Weiterleitung eines Bildes auf 127.0.0.1 → 0 Verbindungen zu diesen
// Adressen, Detail private_target“. 127.0.0.1 ist hier der (als öffentlich geltende) Bildserver, als privates Ziel dient
// deshalb ein zweiter Server auf [::1].
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn zielschutz_des_crawls_gilt_fuer_bilder_und_weiterleitungen() {
    let _s = serial().await;
    let g = geschuetzter_crawl().await;
    let privat = Bildserver::start_an("[::1]:0");
    // Der Bildhost zeigt inzwischen auf eine private Adresse.
    let netz = neues_netz(&g.app, IpAddr::V6(Ipv6Addr::LOCALHOST));
    let (p, i) = (g.www.port, privat.port);
    g.www.setze(
        "www.site.test",
        "/um.png",
        Antwort::weiter(&format!("http://bilder.site.test:{p}/b.png")),
    );
    g.www.setze(
        "www.site.test",
        "/zahl.png",
        Antwort::weiter(&format!("http://[::1]:{i}/x.png")),
    );
    // Externe Ziele erlaubt, damit nicht schon die Regel für fremde Hosts greift.
    let mut dto = d05::call(&g.app, "config.get", Value::Null).await;
    dto["config"]["ai"]["images"]["include_external"] = json!(true);
    d05::call(
        &g.app,
        "config.set",
        json!({"schemaVersion": dto["schemaVersion"], "generator": dto["generator"], "config": dto["config"]}),
    )
    .await;
    d05::run_ai(&g.app, true).await.expect("KI-Lauf");
    let e = je_alt(&g.datei);
    assert_eq!(e["Gut"], ("Success".into(), None));
    for alt in ["Bildhost", "Umgeleitet", "Adresse"] {
        assert_eq!(
            e[alt],
            (UNERREICHBAR.into(), Some("private_target".into())),
            "{alt}"
        );
    }
    assert_eq!(privat.abrufe().len(), 0, "0 Verbindungen zum privaten Ziel");
    assert_eq!(g.www.zahl_host("bilder.site.test"), 0);
    // Höchstens die vier Abrufe auf www: robots.txt, gut, um, zahl.
    assert!(netz.connection_attempts() <= 4);
    assert_eq!(g.ki.anfragen().len(), 1);
}

// spec: AI-026
// spec: OUT-275
// Nachtrag 23.12.2026, Punkt 3: „Hatte ein geschützter Crawl eine Positivliste, lädt die App geschützt ohne sie; dort
// freigegebene private Hosts werden private_target.“
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn geschuetzter_crawl_mit_positivliste_laedt_ohne_sie() {
    let _s = serial().await;
    let g = geschuetzter_crawl().await;
    {
        // Wie nach einem Start mit `--allow-private-host bilder.site.test`.
        let f = os_store::CrawlFile::open(&g.datei, os_store::OpenMode::ReadWrite).unwrap();
        f.set_meta("private_targets_exceptions", "1").unwrap();
    }
    let netz = neues_netz(&g.app, IpAddr::V4(Ipv4Addr::new(10, 0, 0, 5)));
    d05::run_ai(&g.app, true).await.expect("KI-Lauf");
    let e = je_alt(&g.datei);
    assert_eq!(e["Gut"], ("Success".into(), None), "geschützt geladen");
    assert_eq!(
        e["Bildhost"],
        (UNERREICHBAR.into(), Some("private_target".into()))
    );
    assert_eq!(g.www.zahl_host("bilder.site.test"), 0);
    assert!(
        netz.connection_attempts() <= 4,
        "kein Verbindungsversuch zu 10.0.0.5"
    );
}

// ---------------------------------------------------------------------------------------------------------------
// Anmeldung

/// `Basic abnahme:geheim-026`.
const BASIC: &str = "Basic YWJuYWhtZTpnZWhlaW0tMDI2";

fn anmeldung(c: &mut os_model::CrawlConfig, g: &os_fetch::secrets::MemorySecretStore) {
    c.auth.basic = vec![os_model::config::BasicAuth {
        prefix: "http://ai.test/privat/".into(),
        username: "abnahme".into(),
        secret_ref: "auth-basic-abnahme".into(),
    }];
    g.set("auth-basic-abnahme", "geheim-026");
}

async fn hinter_anmeldung() -> Fall {
    Fall::neu(
        Wahl::default().mit_externen(),
        |s| {
            assert_eq!(
                BASIC,
                format!("Basic {}", grafik::base64(b"abnahme:geheim-026"))
            );
            s.schuetze("/privat/", BASIC);
            let inhalt = [
                img("/privat/p.png", "Privat"),
                img("/offen.png", "Offen"),
                img("http://cdn-extern.test/e.png", "Extern"),
            ]
            .concat();
            s.setze(HOST, "/", seite("Start", &inhalt));
            s.setze(HOST, "/privat/p.png", Antwort::png(farbe(1)));
            s.setze(HOST, "/offen.png", Antwort::png(farbe(2)));
            s.setze("cdn-extern.test", "/e.png", Antwort::png(farbe(3)));
        },
        |c, g| {
            anmeldung(c, g);
            c.ai.images.include_external = true;
        },
    )
    .await
}

// spec: AI-026
// „Bild hinter Basic-Anmeldung → mit hinterlegten Daten geladen, Zugangsdaten nur am passenden Host“.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn basic_anmeldung_geht_nur_an_das_passende_ziel() {
    let _s = serial().await;
    let f = hinter_anmeldung().await;
    // Ein internes Bild leitet nach dem Crawl auf den fremden Host weiter: Zugangsdaten gehen nicht mit.
    f.site.setze(
        HOST,
        "/offen.png",
        Antwort::weiter("http://cdn-extern.test/ziel.png"),
    );
    f.site
        .setze("cdn-extern.test", "/ziel.png", Antwort::png(farbe(9)));
    f.lauf().await;
    f.pruefe(&[
        ("/privat/p.png", "Success", None),
        ("/offen.png", "Success", None),
        ("http://cdn-extern.test/e.png", "Success", None),
    ]);
    for a in f.site.abrufe() {
        let hat = a.kopfzeile("authorization");
        if a.host == HOST && a.pfad.starts_with("/privat/") {
            assert_eq!(hat, Some(BASIC));
        } else {
            assert_eq!(hat, None, "{} {}", a.host, a.pfad);
        }
    }
    assert_eq!(f.site.zahl("cdn-extern.test", "/ziel.png"), 1);
}

// spec: AI-026
// „ohne [hinterlegte Daten] → Detail auth, 0 Abrufe“; der fremde Host ist nicht betroffen.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn fehlt_die_anmeldung_wird_der_host_nicht_abgerufen() {
    let _s = serial().await;
    let f = hinter_anmeldung().await;
    os_fetch::secrets::SecretStoreMut::delete(&*f.geheimnisse, "auth-basic-abnahme").unwrap();
    f.lauf().await;
    f.pruefe(&[
        ("/privat/p.png", UNERREICHBAR, Some("auth")),
        ("http://cdn-extern.test/e.png", "Success", None),
    ]);
    assert_eq!(f.site.zahl(HOST, "/privat/p.png"), 0);
}

// ---------------------------------------------------------------------------------------------------------------
// Fremde Hosts

const EXTERN: &str = "cdn-extern.test";

async fn mit_fremden_bildern(wahl: Wahl) -> Fall {
    Fall::neu(
        wahl,
        |s| {
            let inhalt = [
                img("/i.png", "Intern"),
                img("http://cdn-extern.test/e.png", "Extern"),
                img("http://cdn-extern.test/fehlt.png", "Extern weg"),
            ]
            .concat();
            s.setze(HOST, "/", seite("Start", &inhalt));
            s.setze(HOST, "/i.png", Antwort::png(farbe(1)));
            s.setze(
                EXTERN,
                "/e.png",
                Antwort::png(farbe(2)).mit("Set-Cookie", "spur=1; Path=/"),
            );
        },
        |c, g| {
            anmeldung(c, g);
            c.auth.basic[0].prefix = "http://ai.test/".into();
            c.http.headers = vec![os_model::config::HeaderEntry {
                name: "X-Geheim".into(),
                value: "nur-intern".into(),
                host: None,
            }];
        },
    )
    .await
}

// spec: AI-026
// spec: AI-018
// „Externe Bilder: Standard → 0 Abrufe, Skipped (scope); Option an → geladen, ohne Anmeldung und eigene Header des
// Crawls“; „externe Bilder nachträglich eingeschaltet → neuer Dialog vor dem ersten externen Abruf“; nur im Crawl mit 200
// geprüfte externe Bilder. Nachtrag 23.12.2026, Punkt 5: Der Ausschluss entfällt mit seinem Grund.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn fremde_bilder_nur_mit_option_und_eigener_einwilligung() {
    let _s = serial().await;
    let f = mit_fremden_bildern(Wahl::default()).await;
    f.lauf().await;
    let (e, weg) = (
        "http://cdn-extern.test/e.png",
        "http://cdn-extern.test/fehlt.png",
    );
    f.pruefe(&[
        ("/i.png", "Success", None),
        (e, BEREICH, None),
        (weg, BEREICH, None),
    ]);
    assert_eq!(f.site.zahl_host(EXTERN), 0, "Standard: 0 Abrufe");

    f.umstellen(|c| c.ai.images.include_external = true).await;
    f.lauf().await;
    f.pruefe(&[(e, "Pending (consent)", None), (weg, BEREICH, None)]);
    assert_eq!(f.site.zahl_host(EXTERN), 0, "vor der neuen Einwilligung");
    let d = f.dialog().await;
    let neu = d["requests"][0]["addedFields"].to_string();
    assert!(neu.contains("external_image"), "Dialog nennt das Feld: {d}");

    f.einwilligen().await;
    f.site.neu_protokollieren();
    f.lauf().await;
    f.pruefe(&[
        ("/i.png", "Success", None),
        (e, "Success", None),
        (weg, BEREICH, None),
    ]);
    assert_eq!(f.site.ohne_robots(), ["GET cdn-extern.test/e.png"]);
    for a in f.site.abrufe() {
        assert_eq!(a.host, EXTERN);
        for name in ["authorization", "x-geheim", "cookie"] {
            assert_eq!(a.kopfzeile(name), None, "{name}: {a:?}");
        }
        assert!(a
            .kopfzeile("user-agent")
            .is_some_and(|u| u.starts_with("BildAbnahme/1.0")));
    }
}

// spec: AI-018
// spec: AI-026
// „neuer Dialog vor dem ersten externen Abruf“ gilt auch, wenn ein internes Bild auf einen fremden Host weiterleitet:
// Option an, Einwilligung nur für `image` → kein Abruf beim fremden Host und kein Bild von dort an den Anbieter.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn weiterleitung_auf_fremden_host_braucht_die_einwilligung_fuer_externe_bilder() {
    let _s = serial().await;
    let f = Fall::bilder(Wahl::default(), &[("/i.png", "Intern")], |c, _| {
        c.ai.images.include_external = true
    })
    .await;
    f.site.setze(
        HOST,
        "/i.png",
        Antwort::weiter("http://cdn-extern.test/x.png"),
    );
    f.site.setze(EXTERN, "/x.png", Antwort::png(farbe(5)));
    f.lauf().await;
    assert_eq!(
        f.site.zahl_host(EXTERN),
        0,
        "Abrufe beim fremden Host ohne Einwilligung für `external_image`: {:?}, Einträge {:?}",
        f.site.ohne_robots(),
        f.je_pfad()
    );
    assert_eq!(f.ki.anfragen().len(), 0, "fremdes Bild an den Anbieter");
}

// spec: AI-026
// „intern … (einschließlich der CDN-Hosts nach CRAWL-108)“: ohne Option und ohne Einwilligung für externe Bilder geladen,
// Zugangsdaten bleiben beim Host, für den sie gelten.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn cdn_host_des_crawls_zaehlt_als_intern() {
    let _s = serial().await;
    let f = Fall::neu(
        Wahl::default(),
        |s| {
            s.setze(
                HOST,
                "/",
                seite("Start", &img("http://cdn.test/c.png", "CDN")),
            );
            s.setze("cdn.test", "/c.png", Antwort::png(farbe(1)));
        },
        |c, g| {
            anmeldung(c, g);
            c.auth.basic[0].prefix = "http://ai.test/".into();
            c.cdns = vec!["cdn.test".into()];
        },
    )
    .await;
    f.lauf().await;
    f.pruefe(&[("http://cdn.test/c.png", "Success", None)]);
    for a in f.site.abrufe() {
        assert_eq!(
            (a.host.as_str(), a.kopfzeile("authorization")),
            ("cdn.test", None)
        );
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Proxy

// spec: AI-026
// „Der Abruf verwendet … Proxy“: Mit eingestelltem Proxy geht jeder Abruf (robots.txt und Bilder) über ihn.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn bilder_gehen_ueber_den_proxy_des_crawls() {
    let _s = serial().await;
    let ki = Ki::start().await;
    let site = Bildserver::start();
    site.setze(HOST, "/", seite("Start", &img("/a.png", "Eins")));
    site.setze(HOST, "/a.png", Antwort::png(farbe(1)));
    let dir = tempfile::tempdir().unwrap();
    let wahl = Wahl {
        proxy: Some(site.port),
        ..Wahl::default()
    };
    let app = app(dir.path(), &ki, &wahl, Default::default());
    let mut cfg = profil(&site);
    // Ohne Host-Auflösung ist `ai.test` nur über den Proxy erreichbar.
    cfg.network.resolve.clear();
    cfg.save_default(&app.config().paths.settings).unwrap();
    d05::crawl_to_end(&app, START).await;
    assert!(
        site.abrufe().iter().all(|a| a.ueber_proxy),
        "Voraussetzung: Crawl über den Proxy"
    );
    site.neu_protokollieren();
    d05::run_ai(&app, true).await.expect("KI-Lauf");
    let a = site.abrufe();
    assert_eq!(site.ohne_robots(), ["GET ai.test/a.png"]);
    assert!(a.iter().all(|a| a.ueber_proxy), "{a:?}");
    assert_eq!(ki.anfragen().len(), 1);
}

// ---------------------------------------------------------------------------------------------------------------
// Größe und Format

// spec: AI-026
// „Höchstens 20 MiB …; meldet der Crawl oder Content-Length mehr, wird nicht geladen, sonst beim Überschreiten
// abgebrochen“; „PNG mit Kopf 20.000 × 20.000 px → Skipped (image too large)“.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn groessengrenze_mit_und_ohne_content_length() {
    let _s = serial().await;
    let mut gross = farbe(8);
    gross.resize((21 * MIB) as usize, 0);
    let f = Fall::neu(
        Wahl::default(),
        |s| {
            let inhalt = [
                img("/bekannt.png", "Bekannt"),
                img("/angekuendigt.png", "Angekuendigt"),
                img("/endlos.png", "Endlos"),
                img("/kopf.png", "Kopf"),
                img("/gut.png", "Gut"),
            ]
            .concat();
            s.setze(HOST, "/", seite("Start", &inhalt));
            s.setze(HOST, "/bekannt.png", Antwort::png(gross));
            for (i, p) in ["/angekuendigt.png", "/endlos.png", "/kopf.png", "/gut.png"]
                .iter()
                .enumerate()
            {
                s.setze(HOST, p, Antwort::png(farbe(i as u8)));
            }
        },
        |_, _| {},
    )
    .await;
    // Kündigt 21 MiB an und schickt nichts: Wer den Körper lesen will, läuft in das Zeitlimit.
    f.site.setze(
        HOST,
        "/angekuendigt.png",
        Antwort::png(Vec::new()).als(Art::NurAngekuendigt { laenge: 21 * MIB }),
    );
    f.site.setze(
        HOST,
        "/endlos.png",
        Antwort::png(farbe(1)).als(Art::OhneLaenge { bytes: 96 * MIB }),
    );
    f.site.setze(
        HOST,
        "/kopf.png",
        Antwort::png(grafik::png_kopf(20_000, 20_000)),
    );
    f.lauf().await;
    f.pruefe(&[
        ("/bekannt.png", ZU_GROSS, None),
        ("/angekuendigt.png", ZU_GROSS, None),
        ("/endlos.png", ZU_GROSS, None),
        ("/kopf.png", ZU_GROSS, None),
        ("/gut.png", "Success", None),
    ]);
    assert_eq!(f.site.zahl(HOST, "/bekannt.png"), 0, "Größe laut Crawl");
    // Grenze der Spec: 20 MiB + 64 KiB gelesen. Am Server sind zusätzlich die Socketpuffer beider Seiten sichtbar
    // (je nach System einige MiB); 40 MiB trennt sicher vom vollständigen Körper (96 MiB).
    let n = f.site.abrufe_von(HOST, "/endlos.png")[0].geschrieben;
    assert!(n < 40 * MIB, "{n} Bytes geschrieben");
    assert_eq!(f.ki.anfragen().len(), 1);
}

fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(d05::repo_file(&format!(
        "tests/fixtures/ai/bild-acceptance/{name}"
    )))
    .unwrap_or_else(|e| panic!("{name}: {e}"))
}

// spec: AI-026
// Das Format bestimmen die ersten Bytes; kaputte, abgeschnittene, winzige, animierte und falsch deklarierte Dateien, die
// der Server erst beim KI-Lauf liefert. Nichts davon geht unpassend an den Anbieter.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn formate_werden_an_den_bytes_erkannt_und_geprueft() {
    let _s = serial().await;
    let abgeschnitten = |mut b: Vec<u8>| {
        b.truncate(b.len() * 6 / 10);
        b
    };
    // Pfad, neue Antwort, Status, Medientyp des gesendeten Bildes.
    let faelle: Vec<(&str, Antwort, &str, Option<&str>)> = vec![
        (
            "/animiert.gif",
            Antwort::neu(200, "image/gif", grafik::gif(100, 100, &[1, 2])),
            "Success",
            Some("image/png"),
        ),
        (
            "/animiert.webp",
            Antwort::neu(200, "image/webp", fixture("animiert.webp")),
            "Success",
            Some("image/png"),
        ),
        (
            "/jpeg.jpg",
            Antwort::neu(200, "image/png", fixture("motiv.jpg")),
            "Success",
            Some("image/jpeg"),
        ),
        (
            "/webp.webp",
            Antwort::neu(200, "application/octet-stream", fixture("motiv.webp")),
            "Success",
            Some("image/webp"),
        ),
        (
            "/falsch.jpg",
            Antwort::neu(200, "image/jpeg", farbe(3)),
            "Success",
            Some("image/png"),
        ),
        (
            "/punkt.gif",
            Antwort::neu(200, "image/gif", grafik::gif(1, 1, &[1])),
            ZU_KLEIN,
            None,
        ),
        (
            "/flach.png",
            Antwort::png(grafik::png(300, 9, [1, 2, 3])),
            ZU_KLEIN,
            None,
        ),
        (
            "/anmeldeseite.png",
            seite("Anmelden", "<form></form>"),
            FORMAT,
            None,
        ),
        (
            "/vektor.png",
            Antwort::png(b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>".to_vec()),
            FORMAT,
            None,
        ),
        (
            "/avif.png",
            Antwort::png(fixture("motiv.avif")),
            FORMAT,
            None,
        ),
        ("/leer.png", Antwort::png(Vec::new()), FORMAT, None),
        (
            "/ab.jpg",
            Antwort::neu(200, "image/jpeg", abgeschnitten(fixture("motiv.jpg"))),
            FORMAT,
            None,
        ),
        (
            "/ab.png",
            Antwort::png(abgeschnitten(grafik::png(200, 100, [9, 9, 9]))),
            FORMAT,
            None,
        ),
        (
            "/ab.gif",
            Antwort::neu(200, "image/gif", abgeschnitten(grafik::gif(100, 100, &[1]))),
            FORMAT,
            None,
        ),
        (
            "/ab.webp",
            Antwort::neu(200, "image/webp", abgeschnitten(fixture("motiv.webp"))),
            FORMAT,
            None,
        ),
    ];
    let alts: Vec<String> = (0..faelle.len())
        .map(|i| format!("Motiv-{i:02}-"))
        .collect();
    let bilder: Vec<(&str, &str)> = faelle
        .iter()
        .zip(&alts)
        .map(|(f, a)| (f.0, a.as_str()))
        .collect();
    let f = Fall::bilder(Wahl::default(), &bilder, |_, _| {}).await;
    for (pfad, antwort, _, _) in &faelle {
        f.site.setze(HOST, pfad, antwort.clone());
    }
    f.lauf().await;
    let soll: Vec<(&str, &str, Option<&str>)> = faelle.iter().map(|x| (x.0, x.2, None)).collect();
    f.pruefe(&soll);
    for ((pfad, antwort, _, art), alt) in faelle.iter().zip(&alts) {
        let gesendet: Vec<(String, Vec<u8>)> =
            f.ki.anfrage_mit(alt).iter().flat_map(bilder_in).collect();
        match art {
            None => assert!(gesendet.is_empty(), "{pfad}: nichts gesendet"),
            Some(art) => {
                assert_eq!(gesendet.len(), 1, "{pfad}");
                assert_eq!(gesendet[0].0, *art, "{pfad}");
                if pfad.starts_with("/animiert") {
                    assert!(gesendet[0].1.starts_with(b"\x89PNG"), "{pfad}");
                } else {
                    assert_eq!(gesendet[0].1, antwort.koerper, "{pfad}: unverändert");
                }
            }
        }
    }
}

// spec: AI-012
// spec: AI-018
// spec: AI-026
// Wortlaut der Oberfläche: Dialog „Datenfluss bestätigen“, Voranschlag und Einstellung. Prüft nur, dass die Sätze der
// Spec in den Texten stehen, nicht ihre Anzeige.
#[test]
fn texte_der_oberflaeche_nennen_die_saetze_der_spec() {
    let texte = |teil: &str| {
        std::fs::read_to_string(d05::repo_file(&format!(
            "apps/desktop/src/features/ai/{teil}/i18n/de.ftl"
        )))
        .unwrap_or_else(|e| panic!("{teil}: {e}"))
    };
    for (teil, satz) in [
        (
            "consent",
            "Die Bilder werden dafür kurz von der Website geladen und nicht gespeichert",
        ),
        (
            "consent",
            "Bilder werden nicht geschwärzt; sie können Personen zeigen",
        ),
        ("cost", "Bilder werden neu geladen: "),
        ("settings", "Externe Bilder einbeziehen"),
    ] {
        assert!(texte(teil).contains(satz), "{teil}: „{satz}“");
    }
}
