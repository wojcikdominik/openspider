//! Unabhängige Abnahme von AI-026 über die App: Stoppen, Pause und Abbruch während eines Bildabrufs, höchstens vier Bilder
//! zugleich, höchstens zwei Abrufe je Host, Tempo des Crawls, und die Anzeige im Tab „Images“ (Nachtrag 23.12.2026,
//! Punkte 4 und 7).
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

mod acceptance_bild_support;

use std::time::Duration;

use acceptance_bild_support::d05::{self, serial};
use acceptance_bild_support::*;
use serde_json::{json, Value};

const VIELE: [(&str, &str); 9] = [
    ("/1.png", "Eins"),
    ("/2.png", "Zwei"),
    ("/3.png", "Drei"),
    ("/4.png", "Vier"),
    ("/5.png", "Fuenf"),
    ("/6.png", "Sechs"),
    ("/7.png", "Sieben"),
    ("/8.png", "Acht"),
    ("/9.png", "Neun"),
];

/// Ein Weg, einen KI-Lauf anzuhalten.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Halt {
    Pause,
    Stopp,
    Abbruch,
}

/// Hält den Lauf an und wartet auf sein Ende. Die Frist ist nur ein Wartepunkt: Der Bildserver antwortet nie und das
/// Zeitlimit des Crawls liegt mit 300 s weit darüber; ohne sofortigen Abbruch endet der Lauf hier nicht.
async fn anhalten(f: &Fall, op: &str, wie: Halt) {
    match wie {
        Halt::Pause => os_ai::run::controls().pause(&f.datei),
        Halt::Stopp => os_ai::run::controls().stop(&f.datei),
        Halt::Abbruch => os_ai::run::controls().abort(&f.datei),
    }
    tokio::time::timeout(Duration::from_secs(30), d05::wait_op(&f.app, op))
        .await
        .unwrap_or_else(|_| panic!("{wie:?}: Lauf endet nicht, solange ein Bild lädt"))
        .unwrap_or_else(|e| panic!("{wie:?}: {e:?}"));
}

/// Setzt alle Bilder auf „antwortet nie“, startet den Lauf, hält ihn während des Abrufs an und prüft: sofortiges Ende,
/// Verbindungen getrennt, 0 KI-Requests, Einträge offen, keine weiteren Abrufe; danach läuft ein neuer Lauf durch.
async fn halt_waehrend_des_abrufs(wie: Halt) {
    let f = Fall::bilder(Wahl::default(), &VIELE, |c, _| {
        c.advanced.response_timeout_s = 300
    })
    .await;
    for (p, _) in VIELE {
        f.site.setze(HOST, p, Antwort::fehler(200).als(Art::Haengt));
    }
    let op = d05::start_ai(&f.app, true).await;
    d05::wait_until("erster Bildabruf", Duration::from_secs(60), || {
        !f.site.ohne_robots().is_empty()
    })
    .await;
    anhalten(&f, &op, wie).await;
    let abrufe = f.site.ohne_robots().len();
    assert!(abrufe <= 4, "{wie:?}: {abrufe} Abrufe");
    d05::wait_until("Verbindungen getrennt", Duration::from_secs(30), || {
        f.site.abgebrochen().len() == abrufe
    })
    .await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(
        f.site.ohne_robots().len(),
        abrufe,
        "{wie:?}: kein neuer Abruf"
    );
    assert_eq!(f.ki.anfragen().len(), 0, "{wie:?}");
    let e = f.eintraege(ALT_FRAGE);
    assert!(
        e.iter()
            .all(|e| e.status == "Pending" && e.detail.is_none()),
        "{wie:?}: {e:?}"
    );
    for (i, (p, _)) in VIELE.iter().enumerate() {
        f.site.setze(HOST, p, Antwort::png(farbe(i as u8)));
    }
    f.site.neu_protokollieren();
    f.lauf().await;
    let mut a = f.site.ohne_robots();
    a.sort();
    a.dedup();
    assert_eq!((a.len(), f.site.ohne_robots().len()), (9, 9), "{wie:?}");
    assert_eq!(f.ki.anfragen().len(), 9, "{wie:?}");
}

// spec: AI-026
// spec: AI-020
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn stoppen_bricht_den_bildabruf_sofort_ab() {
    let _s = serial().await;
    halt_waehrend_des_abrufs(Halt::Stopp).await;
}

// spec: AI-026
// spec: AI-020
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn pause_bricht_den_bildabruf_sofort_ab() {
    let _s = serial().await;
    halt_waehrend_des_abrufs(Halt::Pause).await;
}

// spec: AI-026
// spec: AI-020
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn abbruch_bricht_den_bildabruf_sofort_ab() {
    let _s = serial().await;
    halt_waehrend_des_abrufs(Halt::Abbruch).await;
}

// spec: AI-026
// spec: AI-020
// Wartet ein Bild auf seine Wiederholung (`Retry-After`), ist kein Abruf unterwegs: Stoppen beendet auch diese Wartezeit,
// es folgt keine Wiederholung, und der Eintrag bleibt offen statt `Skipped (image unavailable)`.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn stoppen_beendet_die_wartezeit_vor_einer_wiederholung() {
    let _s = serial().await;
    let f = Fall::bilder(Wahl::default(), &[("/a.png", "Eins")], |c, _| {
        c.http.retries_5xx = 3
    })
    .await;
    f.site.setze(
        HOST,
        "/a.png",
        Antwort::fehler(503).mit("Retry-After", "60"),
    );
    let op = d05::start_ai(&f.app, true).await;
    d05::wait_until("erster Abruf", Duration::from_secs(60), || {
        f.site.zahl(HOST, "/a.png") == 1
    })
    .await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    anhalten(&f, &op, Halt::Stopp).await;
    assert_eq!(f.site.zahl(HOST, "/a.png"), 1);
    f.pruefe(&[("/a.png", "Pending", None)]);
}

// spec: AI-026
// „höchstens vier Bilder zugleich, und werden nach dem letzten Request der Gruppe verworfen“: Solange der Anbieter nicht
// antwortet, werden nicht mehr als vier Bilder geladen; danach alle, jedes einmal.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn hoechstens_vier_bilder_zugleich() {
    let _s = serial().await;
    let f = Fall::bilder(
        Wahl {
            zugleich: 8,
            ..Wahl::default()
        },
        &VIELE,
        |_, _| {},
    )
    .await;
    f.ki.halten(9);
    let op = d05::start_ai(&f.app, true).await;
    d05::wait_until("gehaltener KI-Request", Duration::from_secs(60), || {
        !f.ki.anfragen().is_empty()
    })
    .await;
    tokio::time::sleep(Duration::from_millis(1_500)).await;
    let geladen = f.site.ohne_robots();
    assert!(
        (1..=4).contains(&geladen.len()),
        "gleichzeitig im Speicher: {geladen:?}"
    );
    assert!(f.ki.anfragen().len() <= 4);
    // Freigeben, bis alle neun beantwortet sind (`halten` gilt für die nächsten neun Requests).
    let fertig = d05::wait_op(&f.app, &op);
    tokio::pin!(fertig);
    let ergebnis = loop {
        tokio::select! {
            r = &mut fertig => break r,
            () = tokio::time::sleep(Duration::from_millis(50)) => f.ki.freigeben(),
        }
    };
    ergebnis.expect("Lauf endet");
    let mut a = f.site.ohne_robots();
    assert_eq!(a.len(), 9);
    a.sort();
    a.dedup();
    assert_eq!(a.len(), 9, "jedes Bild einmal");
    assert!(f.eintraege(ALT_FRAGE).iter().all(|e| e.status == "Success"));
}

// spec: AI-026
// „höchstens zwei gleichzeitige Bildabrufe je Host“, auch wenn der Crawl mehr Verbindungen erlaubt.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn hoechstens_zwei_abrufe_je_host() {
    let _s = serial().await;
    let f = Fall::bilder(
        Wahl {
            zugleich: 8,
            ..Wahl::default()
        },
        &VIELE,
        |c, _| c.speed.threads = 10,
    )
    .await;
    for (i, (p, _)) in VIELE.iter().enumerate() {
        let a = Antwort::png(farbe(i as u8)).nach(Duration::from_millis(150));
        f.site.setze(HOST, p, a);
    }
    f.lauf().await;
    assert_eq!(f.site.ohne_robots().len(), 9);
    let n = f.site.hoechstens_zugleich(HOST);
    assert!((1..=2).contains(&n), "{n} gleichzeitige Abrufe");
}

// ---------------------------------------------------------------------------------------------------------------
// Anzeige

/// Zeilen des Tabs „Images“ mit den Spalten der Frage AI-056 als Text je Zeile, dazu die Spaltennamen.
async fn bilder_tab(f: &Fall) -> (Vec<String>, Vec<String>) {
    let alle = d05::call(&f.app, "catalog.columns", json!({"tab": "Images"})).await;
    let mut spalten: Vec<String> = alle
        .as_array()
        .expect("Spalten")
        .iter()
        .filter_map(|c| c["key"].as_str())
        .filter(|k| k.starts_with("AI Alt Text Matches Image"))
        .map(str::to_string)
        .collect();
    assert!(!spalten.is_empty(), "Spalten der Frage im Tab Images");
    spalten.insert(0, "Address".into());
    let spec = json!({"kind": "tab", "tab": "Images", "filter": "All", "search": null, "sort": null, "segment": null, "compare": null});
    let mut h = d05::call(
        &f.app,
        "view.open",
        json!({"spec": spec, "columns": spalten}),
    )
    .await;
    if h["state"] == "building" {
        if let Some(op) = h["op"]["opId"].as_str() {
            let _ = d05::wait_op(&f.app, op).await;
        }
        h = d05::call(
            &f.app,
            "view.open",
            json!({"spec": spec, "columns": spalten}),
        )
        .await;
    }
    let z = d05::call(
        &f.app,
        "view.rows",
        json!({"viewId": h["viewId"], "version": h["version"], "offset": 0, "limit": 50, "columns": spalten}),
    )
    .await;
    let zeilen = z["cells"]
        .as_array()
        .unwrap_or_else(|| panic!("Zeilen: {z}"))
        .iter()
        .map(Value::to_string)
        .collect();
    (spalten, zeilen)
}

// spec: AI-056
// spec: AI-020
// Nachtrag 23.12.2026, Punkt 4: „Hat ein Bild mehrere Alt-Texte, zeigt der Tab ‚Images‘ das schlechteste Paar und dessen
// Alt-Text.“ Punkt 7: „Der Detailgrund steht in der Spalte ‚Status Detail‘“.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn tab_images_zeigt_das_schlechteste_paar_und_den_detailgrund() {
    let _s = serial().await;
    let ordner = tempfile::tempdir().unwrap();
    let ki = Ki::mit_antworten(
        &ordner.path().join("antworten"),
        json!({
            "passt": {"default": {"type": "predicate", "probability": 0.9512}},
            "mies": {"default": {"type": "predicate", "probability": 0.0423}},
            "geht": {"default": {"type": "predicate", "probability": 0.7031}},
        }),
    )
    .await;
    let bilder = [
        ("/a.png", "Quadrat MOCK-ID:passt"),
        ("/a.png", "IMG_2034 MOCK-ID:mies"),
        ("/a.png", "Form MOCK-ID:geht"),
        ("/weg.png", "Weg"),
    ];
    let inhalt: String = bilder.iter().map(|(p, a)| img(p, a)).collect();
    let f = Fall::mit_ki(
        ki,
        Wahl::default(),
        |s| {
            s.setze(HOST, "/", seite("Start", &inhalt));
            s.setze(HOST, "/a.png", Antwort::png(farbe(1)));
            s.setze(HOST, "/weg.png", Antwort::png(farbe(2)));
        },
        |_, _| {},
    )
    .await;
    f.site.setze(HOST, "/weg.png", Antwort::fehler(410));
    f.lauf().await;
    assert_eq!(f.ki.anfragen().len(), 3);
    let (spalten, zeilen) = bilder_tab(&f).await;
    assert!(
        spalten.iter().any(|s| s.ends_with("Status Detail")),
        "{spalten:?}"
    );
    let zeile = |teil: &str| {
        let z: Vec<&String> = zeilen.iter().filter(|z| z.contains(teil)).collect();
        assert_eq!(z.len(), 1, "eine Zeile je Bild: {zeilen:?}");
        z[0].clone()
    };
    let a = zeile("/a.png");
    assert!(
        a.contains("IMG_2034") && a.contains("0.04"),
        "schlechtestes Paar mit seinem Alt-Text: {a}"
    );
    assert!(!a.contains("MOCK-ID:passt") && !a.contains("0.95"), "{a}");
    let weg = zeile("/weg.png");
    assert!(
        weg.contains(UNERREICHBAR) && weg.contains("http_410"),
        "{weg}"
    );
}
