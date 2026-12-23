//! Unabhängige Abnahme von AI-026 im Laufrahmen `os_ai::run`: Statuswerte und Detailgründe je Fehler des Laders,
//! Reihenfolge der Prüfungen vor dem Laden (Fähigkeit, Richtlinie, Einwilligung, Budget), Cache nach dem Laden, erneute
//! Läufe. Der Lader ist hier eine Attrappe, die jeden Abruf mitschreibt; die Regeln des Crawls prüfen
//! `acceptance_bild_regeln.rs` (App) und `acceptance_bild_lader.rs` (Engine).
// acceptance: independent

#[path = "../../os-app/tests/acceptance_bild_support/grafik.rs"]
mod grafik;
#[path = "run_support.rs"]
mod rs;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use os_ai::decisions::exec::Selection;
use os_ai::policy::ConsentGate;
use os_ai::run::{
    estimate_decisions_with, run_decisions_with, JobConfirmation, JobOutcome, RunEnv,
};
use os_ai::AiStatus;
use os_model::ai::hook::{
    ImageAiFields, ImageBytes, ImageLoad, ImageLoadError, ImageLoader, PageAiFields, RunImages,
};
use os_model::CrawlConfig;
use rs::*;

const FRAGE: &str = "alt-text-describes-image";
const UNERREICHBAR: &str = "Skipped (image unavailable)";

type Antworten = BTreeMap<String, Result<Vec<u8>, ImageLoadError>>;

/// Attrappe des Laders: feste Antworten, Protokoll der Abrufe, höchste Zahl gleichzeitiger Abrufe.
#[derive(Default)]
struct Lader {
    antworten: Mutex<Antworten>,
    abrufe: Mutex<Vec<String>>,
    jetzt: AtomicUsize,
    hoechstens: AtomicUsize,
}

impl Lader {
    fn abrufe(&self) -> Vec<String> {
        let mut a = self.abrufe.lock().unwrap().clone();
        a.sort();
        a
    }
    fn setze(&self, url: &str, antwort: Result<Vec<u8>, ImageLoadError>) {
        self.antworten.lock().unwrap().insert(url.into(), antwort);
    }
}

impl ImageLoader for Lader {
    fn load<'a>(&'a self, url: &'a str) -> ImageLoad<'a> {
        Box::pin(async move {
            self.abrufe.lock().unwrap().push(url.to_string());
            let n = self.jetzt.fetch_add(1, Ordering::SeqCst) + 1;
            self.hoechstens.fetch_max(n, Ordering::SeqCst);
            tokio::time::sleep(Duration::from_millis(20)).await;
            self.jetzt.fetch_sub(1, Ordering::SeqCst);
            self.antworten.lock().unwrap()[url].clone().map(ImageBytes)
        })
    }
}

fn adresse(i: usize) -> String {
    format!("http://ai.test:8080/bild-{i}.png")
}

struct Aufbau {
    lader: Arc<Lader>,
    bilder: RunImages,
    datei: PathBuf,
    cfg: CrawlConfig,
    _dir: TempDir,
}

/// Crawl-Datei mit einem internen Bild je Antwort (Kennungen ab 1), Frage AI-056 aktiv.
fn aufbau(antworten: Vec<Result<Vec<u8>, ImageLoadError>>, budget: u64) -> Aufbau {
    let dir = tmp("bild-lauf");
    let zeilen: Vec<PageAiFields> = (0..antworten.len())
        .map(|i| PageAiFields {
            url_id: i as i64 + 1,
            url: adresse(i),
            content_class: "image".into(),
            status_code: Some(200),
            ..PageAiFields::default()
        })
        .collect();
    let datei = crawl_file(&dir.0, &zeilen);
    let eintraege = zeilen
        .iter()
        .enumerate()
        .map(|(i, z)| ImageAiFields {
            url_id: z.url_id,
            url: z.url.clone(),
            internal: true,
            status_code: Some(200),
            content_type: Some("image/png".into()),
            size_bytes: Some(1_000),
            alt: Some(format!("Motiv {i}")),
            page_url: "http://ai.test:8080/".into(),
            pages: 1,
            ..ImageAiFields::default()
        })
        .collect();
    let lader = Arc::new(Lader::default());
    for (i, a) in antworten.into_iter().enumerate() {
        lader.setze(&adresse(i), a);
    }
    let mut cfg = config(&[], budget);
    cfg.ai.active_questions = vec![FRAGE.into()];
    Aufbau {
        bilder: RunImages {
            entries: eintraege,
            include_external: false,
            loader: Some(lader.clone()),
        },
        lader,
        datei,
        cfg,
        _dir: dir,
    }
}

impl Aufbau {
    async fn lauf_mit(&self, env: &RunEnv, auswahl: Selection) -> JobOutcome {
        let mut auftrag = job(&self.datei, &self.cfg, &[], JobConfirmation::Confirmed);
        auftrag.selection = auswahl;
        run_decisions_with(env, auftrag, Some(self.bilder.clone()))
            .await
            .unwrap_or_else(|e| panic!("Lauf: {e}"))
    }
    async fn lauf(&self, env: &RunEnv) -> JobOutcome {
        self.lauf_mit(env, Selection::Open).await
    }
    fn eintraege(&self) -> Vec<(String, Option<String>)> {
        eintraege(&self.datei)
    }
}

/// (Status, Detailgrund) je Bild nach Kennung.
fn eintraege(datei: &Path) -> Vec<(String, Option<String>)> {
    let f = os_store::CrawlFile::open(datei, os_store::OpenMode::ReadOnly).unwrap();
    let mut s = f
        .conn()
        .prepare("SELECT status, status_detail FROM ai_answers ORDER BY url_id")
        .unwrap();
    let z = s
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    z
}

fn bild(n: u8) -> Result<Vec<u8>, ImageLoadError> {
    Ok(grafik::png(20, 20, [n, 50, 60]))
}

fn anfragen(mock: &Mock) -> usize {
    mock.log().iter().filter(|r| r.method == "POST").count()
}

// spec: AI-020
// spec: AI-026
// „Zum ersten gehört ein Detailgrund aus der festen Menge robots, private_target, auth, redirects, timeout, connection,
// http_<code>“; zu große Bilder haben ihren eigenen Status ohne Detailgrund. „Beide Werte zählen nicht zum Filter
// ‚Errors‘.“ Am Ende: „Bilder: <n> geladen (<Bytes>), <m> nicht verfügbar, <k> übersprungen“.
#[tokio::test]
async fn jeder_ladefehler_hat_seinen_status_und_detailgrund() {
    let mock = Mock::start().await;
    let a = aufbau(
        vec![
            Err(ImageLoadError::Robots),
            Err(ImageLoadError::PrivateTarget),
            Err(ImageLoadError::Auth),
            Err(ImageLoadError::Redirects),
            Err(ImageLoadError::Timeout),
            Err(ImageLoadError::Connection),
            Err(ImageLoadError::Http(404)),
            Err(ImageLoadError::Http(503)),
            Err(ImageLoadError::TooLarge),
            Ok(grafik::png(5, 5, [1, 1, 1])),
            bild(1),
        ],
        5_000_000,
    );
    let env = env(&mock, &["openai"], NO_CONFIRMATION);
    let r = a.lauf(&env).await;
    let mut soll: Vec<(String, Option<String>)> = [
        "robots",
        "private_target",
        "auth",
        "redirects",
        "timeout",
        "connection",
        "http_404",
        "http_503",
    ]
    .iter()
    .map(|d| (UNERREICHBAR.to_string(), Some(d.to_string())))
    .collect();
    soll.push(("Skipped (image too large)".into(), None));
    soll.push(("Skipped (image too small)".into(), None));
    soll.push(("Success".into(), None));
    assert_eq!(a.eintraege(), soll);
    assert_eq!(anfragen(&mock), 1);
    assert_eq!(a.lader.abrufe().len(), 11, "jedes Bild einmal");
    assert_eq!(r.images.unavailable, 8);
    let text: Vec<String> = r.notices.iter().map(|n| n.message_de()).collect();
    assert!(
        text.iter()
            .any(|t| t.starts_with("Bilder: ") && t.contains(", 8 nicht verfügbar, ")),
        "{text:?}"
    );

    for s in [
        AiStatus::SkippedImageUnavailable,
        AiStatus::SkippedImageTooSmall,
    ] {
        assert!(!s.is_error(), "{s} zählt nicht zu „Errors“");
        assert!(!Selection::Failed.selects(Some(&s.to_string())));
    }

    // Neuer Lauf: nur die nicht abrufbaren Bilder; zu groß und zu klein bleiben, Erfolgreiche ebenso.
    a.lader.abrufe.lock().unwrap().clear();
    for i in 0..8 {
        a.lader.setze(&adresse(i), bild(100 + i as u8));
    }
    a.lauf(&env).await;
    let soll: Vec<String> = (0..8).map(adresse).collect();
    assert_eq!(a.lader.abrufe(), soll);
    assert_eq!(anfragen(&mock), 9);
    assert!(a.eintraege()[..8]
        .iter()
        .all(|e| *e == ("Success".to_string(), None)));
}

// spec: AI-026
// spec: AI-056
// „Modell ohne Bildfähigkeit als einziges verfügbares → alle Einträge Skipped (no capable model), 0 Bildabrufe“;
// „Richtlinie verbietet den Anbieter“ und „keine Einwilligung“ → 0 Bildabrufe.
#[tokio::test]
async fn ohne_faehigkeit_richtlinie_oder_einwilligung_wird_nichts_geladen() {
    let mock = Mock::start().await;
    let grund = env(&mock, &["anthropic"], NO_CONFIRMATION);
    let mut ohne_bild = grund.clone();
    for z in ohne_bild.provider_states.values_mut() {
        for m in &mut z.models {
            m.model.capabilities.vision = false;
        }
    }
    let mut nur_lokal = grund.clone();
    nur_lokal.policy.local_only = true;
    let mut ohne_ja = grund;
    ohne_ja.consent = ConsentGate::cli(false);
    for (name, env, status) in [
        (
            "ohne Bildfähigkeit",
            ohne_bild,
            Some("Skipped (no capable model)"),
        ),
        ("nur lokal", nur_lokal, None),
        ("ohne Einwilligung", ohne_ja, Some("Pending (consent)")),
    ] {
        let a = aufbau(vec![bild(1), bild(2)], 5_000_000);
        a.lauf(&env).await;
        assert_eq!(a.lader.abrufe(), Vec::<String>::new(), "{name}");
        assert_eq!(anfragen(&mock), 0, "{name}");
        let e = a.eintraege();
        assert_eq!(e.len(), 2, "{name}");
        for (s, d) in &e {
            assert_ne!(s, "Success", "{name}");
            assert_ne!(s, UNERREICHBAR, "{name}");
            assert_eq!(*d, None, "{name}");
            if let Some(soll) = status {
                assert_eq!(s, soll, "{name}");
            }
        }
    }
}

// spec: AI-013
// spec: AI-026
// „Ist das Budget erreicht, erhalten Bildeinträge eines bezahlten Modells Budget exceeded“ und kein weiteres Bild wird
// geladen: Mit 1 µUSD passt kein Request; höchstens die vier schon begonnenen Bilder sind dann geladen, nicht alle 12.
#[tokio::test]
async fn nach_erreichtem_budget_wird_kein_weiteres_bild_geladen() {
    let mock = Mock::start().await;
    let a = aufbau((0..12).map(bild).collect(), 1);
    a.lauf(&env(&mock, &["openai"], NO_CONFIRMATION)).await;
    assert_eq!(anfragen(&mock), 0);
    assert!(a.lader.abrufe().len() <= 4, "{:?}", a.lader.abrufe());
    assert_eq!(
        a.eintraege(),
        vec![("Budget exceeded".to_string(), None); 12]
    );
}

// spec: AI-012
// spec: AI-026
// „Für Bildaufgaben ruft der Voranschlag kein Bild ab“ – auch wenn ein Lader übergeben ist; „von <h> Hosts, etwa <x> MB“
// aus den Angaben des Crawls; Bild-Tokens ohne belegten Wert „grob geschätzt“ mit 5.000 je Bild.
#[tokio::test]
async fn voranschlag_ruft_den_lader_nie_auf() {
    let mock = Mock::start().await;
    let mut a = aufbau((0..3).map(bild).collect(), 5_000_000);
    a.bilder.entries[2].url = "http://bilder.test/bild-2.png".into();
    let auftrag = job(&a.datei, &a.cfg, &[], JobConfirmation::Unconfirmed);
    let v = estimate_decisions_with(
        &env(&mock, &["openai"], NO_CONFIRMATION),
        &auftrag,
        Some(&a.bilder),
    )
    .unwrap();
    assert_eq!(a.lader.abrufe(), Vec::<String>::new());
    assert_eq!(anfragen(&mock), 0);
    let b = v.images.expect("Zeile „Bilder werden neu geladen“");
    assert_eq!((b.images, b.hosts, b.bytes), (3, 2, 3_000));
    assert!(b.rough_tokens);
    let tokens: u64 = v.tasks.iter().map(|t| t.estimate.est_input_tokens).sum();
    assert!(tokens >= 15_000, "3 × 5.000 Bild-Tokens in {tokens}");
}

// spec: AI-015
// spec: AI-026
// Reihenfolge „Bild laden und aufbereiten → Cache-Prüfung“: Der Cache-Schlüssel hängt an den Bytes. „Neu analysieren“ mit
// gleichem Bild → kein KI-Request, mit geändertem Bild unter derselben Adresse → neuer Request.
#[tokio::test]
async fn cache_haengt_an_den_geladenen_bytes() {
    let mock = Mock::start().await;
    let a = aufbau(vec![bild(1), bild(2)], 5_000_000);
    let env = env(&mock, &["openai"], NO_CONFIRMATION);
    a.lauf(&env).await;
    assert_eq!(anfragen(&mock), 2);
    a.lauf_mit(&env, Selection::All).await;
    assert_eq!(anfragen(&mock), 2, "unveränderte Bilder aus dem Cache");
    a.lader.setze(&adresse(1), bild(99));
    a.lauf_mit(&env, Selection::All).await;
    assert_eq!(anfragen(&mock), 3, "nur das geänderte Bild");
}

// spec: AI-026
// „höchstens vier Bilder zugleich“ über mehrere Hosts.
#[tokio::test]
async fn hoechstens_vier_abrufe_gleichzeitig() {
    let mock = Mock::start().await;
    let a = aufbau((0..14).map(bild).collect(), 50_000_000);
    a.lauf(&env(&mock, &["openai"], NO_CONFIRMATION)).await;
    assert_eq!(a.lader.abrufe().len(), 14);
    assert!(a.lader.hoechstens.load(Ordering::SeqCst) <= 4);
    assert!(a.eintraege().iter().all(|e| e.0 == "Success"));
}
