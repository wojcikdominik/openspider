//! Unabhängige Abnahme CRAWL-150: Wann das Ruhefenster beginnt, was es verlängert, was bei Neuladen,
//! Weiternavigieren und Rahmen gilt, und dass die Messung für die Seite unsichtbar bleibt.
//!
//! Alle Erwartungen stammen aus `docs/spec/01-crawl.md`. Später Inhalt entsteht erst zur Laufzeit als
//! `<p id="da-…">`. Fast jeder Test hat eine Gegenprobe: dieselbe Seite mit einer Einstellung oder Variante, bei
//! der das Gegenteil herauskommen muss. Obergrenzen gemessener Dauern stehen in `mod zeitbudget`.
use os_render::api::{IdleOpts, MainResponse, WaitResult};
use os_render::{LaunchOpts, RenderOpts, RenderedPage, Renderer};
use os_testsite::TestSite;

const FIXTURE: &str = "acceptance-crawl150-beobachter";

// Ein Browser zur Zeit; die Tests einer Datei laufen sonst nebeneinander.
static CHROMIUM: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Woher der Browser das Hauptdokument bekommt (CRAWL-078, Nachtrag 14.12.2026).
#[derive(Debug, Clone, Copy, PartialEq)]
enum Weg {
    /// Ohne Antwort der Engine.
    Direkt,
    /// Antwort der Engine liegt vor, die Adresse ist nicht öffentlich: Der Browser lädt selbst.
    Selbst,
    /// Der Browser bekommt die Antwort der Engine eingespielt.
    Eingespielt,
}

/// Ergebnis samt Uhrzeit (Unix, ms), zu der das Warten spätestens zu Ende war.
struct Messung {
    page: RenderedPage,
    ende: i64,
}

impl Messung {
    /// Höchstens so viele ms lagen zwischen der letzten Änderung (`data-zeit`, Uhr der Seite) und dem Ende des Wartens.
    /// `wait_ms` allein taugt dafür nicht: Es zählt ab der Meldung von `load` an den Renderer, und die kommt auf einem
    /// ausgelasteten Rechner beliebig spät nach dem `load` der Seite, ab dem deren Zeitgeber laufen.
    ///
    /// Beide Schätzungen des Endes liegen nie zu früh, die kleinere gilt: (1) Rückkehr des Aufrufs abzüglich der Zeit,
    /// die der Renderer nach dem Warten noch brauchte; (2) Navigationsbeginn der Seite (`data-beginn`) plus Lade- und
    /// Wartezeit, denn der Renderer zählt spätestens ab der Navigation. Je 2 ms gleichen abgeschnittene ms aus.
    fn fenster_ms(&self) -> i64 {
        let zeiten = &self.page.timings;
        let marke = |name: &str| -> i64 {
            let text = format!("data-{name}=\"");
            let werte = self.page.dom_html.split(text.as_str()).skip(1);
            werte
                .filter_map(|rest| rest.split('"').next()?.parse().ok())
                .max()
                .unwrap_or_else(|| panic!("data-{name} fehlt: {}", kurz(&self.page)))
        };
        let ab_navigation = marke("beginn") + i64::from(zeiten.load_ms + zeiten.wait_ms);
        self.ende.min(ab_navigation) + 2 - marke("zeit")
    }
}

impl std::ops::Deref for Messung {
    type Target = RenderedPage;
    fn deref(&self) -> &RenderedPage {
        &self.page
    }
}

fn jetzt() -> i64 {
    let seit = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    seit.unwrap().as_millis() as i64
}

struct Probe {
    site: TestSite,
    renderer: Renderer,
}

impl Probe {
    async fn start() -> Self {
        Self {
            site: TestSite::start(FIXTURE).await.unwrap(),
            renderer: Renderer::launch(LaunchOpts {
                max_tabs: 4,
                ..LaunchOpts::default()
            })
            .await
            .expect("Chrome installieren oder OPENSPIDER_CHROMIUM setzen"),
        }
    }

    async fn render(&self, path: &str, weg: Weg, opts: RenderOpts) -> Messung {
        self.render_as(path, path, weg, opts).await
    }

    /// `file` ist die Fassung, die die Engine von `path` erhalten hat.
    async fn render_as(&self, path: &str, file: &str, weg: Weg, mut opts: RenderOpts) -> Messung {
        if weg != Weg::Direkt {
            let file = file.split('?').next().unwrap().trim_start_matches('/');
            opts.main_response = Some(MainResponse {
                status: 200,
                headers: vec![("Content-Type".into(), "text/html".into())],
                body: std::fs::read(os_testsite::fixtures_root().join(FIXTURE).join(file)).unwrap(),
            });
        }
        if weg == Weg::Selbst {
            opts.main_response_address = Some("127.0.0.1".parse().unwrap());
        }
        let page = self
            .renderer
            .render(&self.site.url(path), &opts)
            .await
            .unwrap_or_else(|error| panic!("{path} ({weg:?}): {error}"));
        let zeiten = &page.timings;
        let danach = i64::from(zeiten.total_ms) - i64::from(zeiten.load_ms + zeiten.wait_ms);
        Messung {
            ende: jetzt() - danach,
            page,
        }
    }
}

/// Wie die Engine: Wechselt das Dokument genau beim Auslesen, wird noch einmal gelesen. Sonst scheitern die Seiten, die
/// sich selbst neu laden, zufällig.
fn fixed(wait_ms: u32) -> RenderOpts {
    RenderOpts {
        ajax_timeout_ms: wait_ms,
        retry_document_context: true,
        screenshots: false,
        ..RenderOpts::default()
    }
}

/// `ajax_timeout_ms` steht absichtlich auf einem Wert, der als Wartezeit auffiele.
fn idle(window_ms: u32, max_ms: u32, ignore_open_ms: u32) -> RenderOpts {
    RenderOpts {
        idle: Some(IdleOpts {
            window_ms,
            max_ms,
            ignore_open_ms,
        }),
        ..fixed(100)
    }
}

fn da(page: &RenderedPage, name: &str) -> bool {
    page.dom_html.contains(&format!("id=\"da-{name}\""))
}

/// Kurzfassung für Fehlermeldungen.
fn kurz(page: &RenderedPage) -> String {
    format!(
        "{:?} {:?} {}\n{}",
        page.wait_result, page.timings, page.final_url, page.dom_html
    )
}

// Das DOM steht mindestens 2 s vor `load` still. „Gemessen ab dem load-Ereignis“: Danach muss trotzdem ein volles
// Fenster vergehen; was 2 s nach `load` kommt, liegt in einem Fenster von 3 s und verlängert es.
// Gegenprobe: Mit 300 ms Fenster ist dieselbe Seite vor dem späten Inhalt ruhig.
// spec: CRAWL-150
// acceptance: independent
#[tokio::test]
async fn stille_vor_load_zaehlt_nicht_zum_fenster() {
    let _lock = CHROMIUM.lock().await;
    let probe = Probe::start().await;
    let spaet = "/spaetes-load.html?nach=2000";
    let (direkt, selbst, nichts, gegenprobe) = tokio::join!(
        probe.render(spaet, Weg::Direkt, idle(3_000, 20_000, 10_000)),
        probe.render(spaet, Weg::Selbst, idle(3_000, 20_000, 10_000)),
        probe.render(
            "/spaetes-load.html",
            Weg::Direkt,
            idle(1_500, 20_000, 10_000)
        ),
        probe.render(spaet, Weg::Direkt, idle(300, 20_000, 10_000)),
    );
    for page in [&direkt, &selbst, &nichts, &gegenprobe] {
        assert!(
            page.timings.load_ms >= 2_400,
            "Voraussetzung: {}",
            kurz(page)
        );
        assert_eq!(page.wait_result, WaitResult::Idle, "{}", kurz(page));
    }
    for page in [&direkt, &selbst] {
        assert!(da(page, "spaet"), "{}", kurz(page));
        assert!(page.fenster_ms() >= 3_000, "{}", kurz(page));
    }
    assert!(nichts.timings.wait_ms >= 1_500, "{}", kurz(&nichts));
    assert!(!da(&gegenprobe, "spaet"), "{}", kurz(&gegenprobe));
    assert!(gegenprobe.timings.wait_ms >= 300, "{}", kurz(&gegenprobe));
    probe.renderer.close().await;
}

// Auch die Obergrenze zählt ab `load`: 2,5 s Laden mit dauernder DOM-Änderung verbrauchen nichts von den 2 s,
// und die Unruhe vor `load` ist danach vergessen.
// Gegenprobe: dieselbe Obergrenze mit einem längeren Fenster wird erreicht.
// spec: CRAWL-150
// acceptance: independent
#[tokio::test]
async fn unruhe_vor_load_verbraucht_die_obergrenze_nicht() {
    let _lock = CHROMIUM.lock().await;
    let probe = Probe::start().await;
    let seite = "/unruhe-vor-load.html";
    let (ruhig, gegenprobe) = tokio::join!(
        probe.render(seite, Weg::Direkt, idle(1_000, 2_000, 10_000)),
        probe.render(seite, Weg::Direkt, idle(5_000, 2_000, 10_000)),
    );
    assert!(ruhig.timings.load_ms >= 2_400, "{}", kurz(&ruhig));
    assert!(ruhig.dom_html.contains("....."), "{}", kurz(&ruhig));
    assert_eq!(ruhig.wait_result, WaitResult::Idle, "{}", kurz(&ruhig));
    assert!(ruhig.timings.wait_ms >= 1_000, "{}", kurz(&ruhig));
    assert_eq!(
        gegenprobe.wait_result,
        WaitResult::MaxReached,
        "{}",
        kurz(&gegenprobe)
    );
    assert!(gegenprobe.timings.wait_ms >= 2_000, "{}", kurz(&gegenprobe));
    probe.renderer.close().await;
}

// Jede Art von DOM-Änderung („Beobachtung aller Mutationen“) alle 300 ms hält ein Fenster von 1,5 s offen, bis nach
// 3 s der Inhalt kommt; auch wenn die Seite ihr Wurzelelement austauscht.
// Gegenprobe: ohne Unruhe (`art=nichts`) ist die Seite vorher ruhig, der Inhalt fehlt.
// spec: CRAWL-150
// acceptance: independent
#[tokio::test]
async fn dom_aenderungen_nach_load_verlaengern_das_warten() {
    let _lock = CHROMIUM.lock().await;
    let probe = Probe::start().await;
    let render = |art: &str, weg| {
        let path = format!("/nach-load.html?art={art}");
        let probe = &probe;
        async move { probe.render(&path, weg, idle(1_500, 20_000, 10_000)).await }
    };
    let (attribut, text, knoten, wurzel) = tokio::join!(
        render("attribut", Weg::Direkt),
        render("text", Weg::Direkt),
        render("knoten", Weg::Direkt),
        render("wurzel", Weg::Direkt),
    );
    let (selbst, eingespielt, nichts) = tokio::join!(
        render("attribut", Weg::Selbst),
        render("attribut", Weg::Eingespielt),
        render("nichts", Weg::Direkt),
    );
    for (art, page) in [
        ("attribut", &attribut),
        ("text", &text),
        ("knoten", &knoten),
        ("wurzel", &wurzel),
        ("attribut, selbst geladen", &selbst),
        ("attribut, eingespielt", &eingespielt),
    ] {
        assert!(da(page, "spaet"), "{art}: {}", kurz(page));
        assert_eq!(page.wait_result, WaitResult::Idle, "{art}: {}", kurz(page));
        assert!(page.fenster_ms() >= 1_500, "{art}: {}", kurz(page));
    }
    assert!(!da(&nichts, "spaet"), "{}", kurz(&nichts));
    assert_eq!(nichts.wait_result, WaitResult::Idle, "{}", kurz(&nichts));
    probe.renderer.close().await;
}

// Hauptthread-Aufgaben von 120 ms ohne jede DOM-Änderung und ohne Anfrage halten das Fenster offen.
// Gegenprobe: dieselben Zeitgeber ohne Rechenlast.
// spec: CRAWL-150
// acceptance: independent
#[tokio::test]
async fn lange_aufgaben_nach_load_verlaengern_das_warten() {
    let _lock = CHROMIUM.lock().await;
    let probe = Probe::start().await;
    let opts = || idle(1_500, 20_000, 10_000);
    let lang = probe
        .render("/nach-load.html?art=aufgabe", Weg::Direkt, opts())
        .await;
    assert!(da(&lang, "spaet"), "{}", kurz(&lang));
    assert_eq!(lang.wait_result, WaitResult::Idle, "{}", kurz(&lang));
    assert!(lang.fenster_ms() >= 1_500, "{}", kurz(&lang));
    let kurze = probe
        .render("/nach-load.html?art=nichts", Weg::Direkt, opts())
        .await;
    assert!(!da(&kurze, "spaet"), "{}", kurz(&kurze));
    probe.renderer.close().await;
}

// Eine Anfrage, die länger offen ist als das Fenster, verhindert die Ruhe, gleich ob sie nach oder schon vor `load`
// beginnt. Gegenprobe: Mit `idle_ignore_open_s` = 1 zählt dieselbe Anfrage nicht mehr, der Inhalt fehlt.
// spec: CRAWL-150
// acceptance: independent
#[tokio::test]
async fn offene_anfragen_verlaengern_das_warten() {
    let _lock = CHROMIUM.lock().await;
    let probe = Probe::start().await;
    let (nach, selbst, vor, gegen_nach) = tokio::join!(
        probe.render(
            "/anfrage-nach-load.html",
            Weg::Direkt,
            idle(500, 20_000, 10_000)
        ),
        probe.render(
            "/anfrage-nach-load.html",
            Weg::Selbst,
            idle(500, 20_000, 10_000)
        ),
        probe.render(
            "/anfrage-vor-load.html",
            Weg::Direkt,
            idle(500, 20_000, 15_000)
        ),
        probe.render(
            "/anfrage-nach-load.html",
            Weg::Direkt,
            idle(500, 20_000, 1_000)
        ),
    );
    let gegen_vor = probe
        .render(
            "/anfrage-vor-load.html",
            Weg::Direkt,
            idle(500, 20_000, 1_000),
        )
        .await;
    for page in [&nach, &selbst, &vor] {
        assert!(da(page, "daten"), "{}", kurz(page));
        assert_eq!(page.wait_result, WaitResult::Idle, "{}", kurz(page));
        assert!(page.fenster_ms() >= 500, "{}", kurz(page));
    }
    assert!(vor.timings.load_ms < 4_500, "{}", kurz(&vor));
    for page in [&gegen_nach, &gegen_vor] {
        assert!(!da(page, "daten"), "{}", kurz(page));
        assert_eq!(page.wait_result, WaitResult::Idle, "{}", kurz(page));
    }
    probe.renderer.close().await;
}

// `idle_ignore_open_s` zählt, wie lange die Anfrage offen ist, nicht wie lange `load` her ist: Eine Anfrage seit
// Dokumentbeginn (2,5 s vor `load`) fällt bei 3 s kurz nach `load` heraus. Inhalt 3 s nach `load` fehlt dann.
// Gegenprobe: Mit 15 s zählt sie weiter, der Inhalt ist da.
// spec: CRAWL-150
// acceptance: independent
#[tokio::test]
async fn alter_einer_anfrage_zaehlt_ab_ihrem_beginn() {
    let _lock = CHROMIUM.lock().await;
    let probe = Probe::start().await;
    let seite = "/alte-anfrage.html";
    let (kurz_offen, lang_offen) = tokio::join!(
        probe.render(seite, Weg::Direkt, idle(500, 20_000, 3_000)),
        probe.render(seite, Weg::Direkt, idle(500, 20_000, 15_000)),
    );
    assert!(!da(&kurz_offen, "spaet"), "{}", kurz(&kurz_offen));
    assert_eq!(
        kurz_offen.wait_result,
        WaitResult::Idle,
        "{}",
        kurz(&kurz_offen)
    );
    assert!(da(&lang_offen, "spaet"), "{}", kurz(&lang_offen));
    assert_eq!(
        lang_offen.wait_result,
        WaitResult::Idle,
        "{}",
        kurz(&lang_offen)
    );
    probe.renderer.close().await;
}

// Die Seite lädt sich 300 ms nach `load` neu: Es zählt die Ruhe der neuen Fassung, deren später Inhalt ist da.
// Gegenprobe: Mit 200 ms Fenster ist die erste Fassung vor dem Neuladen ruhig oder die zweite vor ihrem Inhalt.
// spec: CRAWL-150
// acceptance: independent
#[tokio::test]
async fn nach_dem_neuladen_gilt_die_ruhe_der_neuen_fassung() {
    let _lock = CHROMIUM.lock().await;
    let probe = Probe::start().await;
    for weg in [Weg::Direkt, Weg::Selbst] {
        let page = probe
            .render("/neu-laden.html", weg, idle(2_500, 20_000, 10_000))
            .await;
        assert!(da(&page, "zweite"), "{weg:?}: {}", kurz(&page));
        assert_eq!(
            page.wait_result,
            WaitResult::Idle,
            "{weg:?}: {}",
            kurz(&page)
        );
        // Nach dem späten Inhalt der zweiten Fassung ein volles Fenster.
        assert!(page.fenster_ms() >= 2_500, "{weg:?}: {}", kurz(&page));
    }
    let gegenprobe = probe
        .render("/neu-laden.html", Weg::Direkt, idle(200, 20_000, 10_000))
        .await;
    assert!(!da(&gegenprobe, "zweite"), "{}", kurz(&gegenprobe));
    probe.renderer.close().await;
}

// Eine Seite, die sich endlos neu lädt, wird nie ruhig; die Obergrenze gilt trotzdem.
// Gegenprobe: Mit einem Fenster von 100 ms passt es zwischen zwei Neuladungen.
// spec: CRAWL-150
// acceptance: independent
#[tokio::test]
async fn endloses_neuladen_endet_an_der_obergrenze() {
    let _lock = CHROMIUM.lock().await;
    let probe = Probe::start().await;
    let page = probe
        .render("/immer-neu.html", Weg::Direkt, idle(2_000, 4_000, 10_000))
        .await;
    assert_eq!(page.wait_result, WaitResult::MaxReached, "{}", kurz(&page));
    assert!(page.timings.wait_ms >= 4_000, "{}", kurz(&page));
    assert!(page.dom_html.contains("Immer neu"), "{}", kurz(&page));
    assert!(probe.site.count("127.0.0.1", "/immer-neu.html") >= 3);
    let gegenprobe = probe
        .render("/immer-neu.html", Weg::Direkt, idle(100, 20_000, 10_000))
        .await;
    assert_eq!(
        gegenprobe.wait_result,
        WaitResult::Idle,
        "{}",
        kurz(&gegenprobe)
    );
    probe.renderer.close().await;
}

// Navigiert die Seite 1 s nach `load` per Skript weiter, war sie nicht ruhig: Das Fenster von 2 s endet frühestens
// 2 s danach, und Adresse und DOM gehören zum selben Dokument. Ob später Inhalt des Ziels enthalten sein muss, sagt
// die Spec nicht; hier steht deshalb keine Prüfung dazu.
// Gegenprobe: Mit 100 ms Fenster wird die Ausgangsseite vor der Navigation übernommen.
// spec: CRAWL-150, CRAWL-016
// acceptance: independent
#[tokio::test]
async fn weiternavigieren_beginnt_das_fenster_neu() {
    let _lock = CHROMIUM.lock().await;
    let probe = Probe::start().await;
    for weg in [Weg::Direkt, Weg::Selbst, Weg::Eingespielt] {
        let page = probe
            .render("/weiter.html", weg, idle(2_000, 20_000, 10_000))
            .await;
        assert!(
            page.final_url.ends_with("/ziel.html"),
            "{weg:?}: {}",
            kurz(&page)
        );
        assert!(
            page.dom_html.contains("<title>Ziel</title>"),
            "{weg:?}: {}",
            kurz(&page)
        );
        assert_eq!(
            page.wait_result,
            WaitResult::Idle,
            "{weg:?}: {}",
            kurz(&page)
        );
        assert!(page.fenster_ms() >= 2_000, "{weg:?}: {}", kurz(&page));
    }
    let gegenprobe = probe
        .render("/weiter.html", Weg::Direkt, idle(100, 20_000, 10_000))
        .await;
    assert!(
        gegenprobe.dom_html.contains("<title>Weiter</title>"),
        "{}",
        kurz(&gegenprobe)
    );
    probe.renderer.close().await;
}

// „Keine offene Anfrage des Dokuments und seiner Frames“: eine Anfrage aus einem Rahmen desselben Hosts und ein erst
// nach `load` eingefügter, langsamer Rahmen halten die Ruhe auf. Ein stiller Rahmen verhindert sie nicht.
// Gegenprobe: Mit `idle_ignore_open_s` = 1 zählen dieselben Anfragen nicht mehr.
// spec: CRAWL-150
// acceptance: independent
#[tokio::test]
async fn anfragen_aus_rahmen_desselben_hosts_zaehlen() {
    let _lock = CHROMIUM.lock().await;
    let probe = Probe::start().await;
    let (innen, spaeter, still) = tokio::join!(
        probe.render("/rahmen.html", Weg::Direkt, idle(500, 20_000, 10_000)),
        probe.render(
            "/rahmen-spaeter.html",
            Weg::Direkt,
            idle(500, 20_000, 10_000)
        ),
        probe.render("/rahmen-still.html", Weg::Direkt, idle(500, 20_000, 10_000)),
    );
    let (gegen_innen, gegen_spaeter) = tokio::join!(
        probe.render("/rahmen.html", Weg::Direkt, idle(500, 20_000, 1_000)),
        probe.render(
            "/rahmen-spaeter.html",
            Weg::Direkt,
            idle(500, 20_000, 1_000)
        ),
    );
    for page in [&innen, &spaeter] {
        assert!(da(page, "rahmen"), "{}", kurz(page));
        assert_eq!(page.wait_result, WaitResult::Idle, "{}", kurz(page));
        assert!(page.fenster_ms() >= 500, "{}", kurz(page));
    }
    assert_eq!(still.wait_result, WaitResult::Idle, "{}", kurz(&still));
    for page in [&gegen_innen, &gegen_spaeter] {
        assert!(!da(page, "rahmen"), "{}", kurz(page));
        assert_eq!(page.wait_result, WaitResult::Idle, "{}", kurz(page));
    }
    probe.renderer.close().await;
}

// Das Fenster muss am Stück ruhig sein: Änderungen alle 700 ms lassen 2 s nie zu, 200 ms dagegen schon.
// spec: CRAWL-150
// acceptance: independent
#[tokio::test]
async fn pausen_kuerzer_als_das_fenster_summieren_sich_nicht() {
    let _lock = CHROMIUM.lock().await;
    let probe = Probe::start().await;
    let (max, ruhig) = tokio::join!(
        probe.render("/takt-700.html", Weg::Direkt, idle(2_000, 5_000, 10_000)),
        probe.render("/takt-700.html", Weg::Direkt, idle(200, 20_000, 10_000)),
    );
    assert_eq!(max.wait_result, WaitResult::MaxReached, "{}", kurz(&max));
    assert!(max.timings.wait_ms >= 5_000, "{}", kurz(&max));
    assert!(!max.load_timed_out);
    assert_eq!(ruhig.wait_result, WaitResult::Idle, "{}", kurz(&ruhig));
    probe.renderer.close().await;
}

// Ohne `load` gibt es keine Ruhe, auch wenn das DOM längst still steht: Antwort-Timeout + `idle_max_s`, Ergebnis
// `Max Reached`. Der Inhalt 3 s nach Dokumentbeginn ist dabei.
// spec: CRAWL-150
// acceptance: independent
#[tokio::test]
async fn ohne_load_gilt_die_volle_frist_trotz_stillem_dom() {
    let _lock = CHROMIUM.lock().await;
    let probe = Probe::start().await;
    let mut opts = idle(100, 3_000, 1_000);
    opts.response_timeout_ms = 3_000;
    let page = probe.render("/nie-load.html", Weg::Direkt, opts).await;
    assert!(page.load_timed_out, "{}", kurz(&page));
    assert_eq!(page.wait_result, WaitResult::MaxReached, "{}", kurz(&page));
    assert!(page.timings.total_ms >= 6_000, "{}", kurz(&page));
    assert!(da(&page, "spaet"), "{}", kurz(&page));
    probe.renderer.close().await;
}

// Bekommt der Browser ein anderes Dokument als die Engine (hier 503), wird die Antwort der Engine gerendert
// (CRAWL-078, „Kein Rückschritt“). Auch in diesem zweiten Anlauf gilt die Ruhe dieses Dokuments.
// Gegenprobe: 100 ms Fenster endet vor dem Inhalt.
// spec: CRAWL-150, CRAWL-078
// acceptance: independent
#[tokio::test]
async fn zweiter_anlauf_mit_der_antwort_der_engine_wird_ebenso_beobachtet() {
    let _lock = CHROMIUM.lock().await;
    let probe = Probe::start().await;
    for (window, erwartet) in [(1_500, true), (100, false)] {
        let page = probe
            .render_as(
                "/nur-engine.html",
                "/nur-engine-fassung.html",
                Weg::Selbst,
                idle(window, 20_000, 10_000),
            )
            .await;
        assert!(
            page.dom_html.contains("<h1>Fassung der Engine</h1>"),
            "{}",
            kurz(&page)
        );
        assert_eq!(page.wait_result, WaitResult::Idle, "{}", kurz(&page));
        assert_eq!(da(&page, "spaet"), erwartet, "{window}: {}", kurz(&page));
    }
    assert!(probe.site.count("127.0.0.1", "/nur-engine.html") >= 1);
    probe.renderer.close().await;
}

// Die Messung gehört nicht der Seite: Ersetzt die Seite Beobachter, Uhren und Zeitgeber, gilt die Definition von
// „ruhig“ weiter. Ebenso unter einer Content-Security-Policy, die fremde Skripte verbietet; dort entsteht auch kein
// Verstoß. Gegenprobe: 100 ms Fenster endet vor dem Inhalt.
// spec: CRAWL-150
// acceptance: independent
#[tokio::test]
async fn seite_kann_die_messung_nicht_verstellen() {
    let _lock = CHROMIUM.lock().await;
    let probe = Probe::start().await;
    for seite in ["/verstellt.html", "/csp.html"] {
        let (lang, gegenprobe) = tokio::join!(
            probe.render(seite, Weg::Direkt, idle(1_500, 20_000, 10_000)),
            probe.render(seite, Weg::Direkt, idle(100, 20_000, 10_000)),
        );
        assert!(da(&lang, "spaet"), "{}", kurz(&lang));
        assert_eq!(lang.wait_result, WaitResult::Idle, "{}", kurz(&lang));
        assert!(lang.fenster_ms() >= 1_500, "{}", kurz(&lang));
        assert!(!da(&gegenprobe, "spaet"), "{}", kurz(&gegenprobe));
        assert!(lang.console.is_empty(), "{seite}: {:?}", lang.console);
        if seite == "/csp.html" {
            assert!(lang.dom_html.contains("Verstöße: 0<"), "{}", kurz(&lang));
        }
    }
    probe.renderer.close().await;
}

// Ein Skript der Seite sieht mit `network_idle` genau dasselbe wie mit der festen Wartezeit: gleiche Namen an window,
// document und navigator (auch nicht aufzählbare und Symbole), unveränderte Browserfunktionen, keine Marken in
// performance, auch im Rahmen. Das gerenderte HTML ist Byte für Byte gleich.
// Gegenprobe: Jede Spur, die die Seite testweise selbst legt, fällt in diesem Vergleich auf.
// spec: CRAWL-150
// acceptance: independent
#[tokio::test]
async fn beobachter_ist_fuer_die_seite_unsichtbar() {
    let _lock = CHROMIUM.lock().await;
    let probe = Probe::start().await;
    for weg in [Weg::Direkt, Weg::Selbst] {
        let ruhe = probe
            .render("/spuren.html", weg, idle(1_500, 20_000, 10_000))
            .await;
        let fest = probe.render("/spuren.html", weg, fixed(1_500)).await;
        for page in [&ruhe, &fest] {
            for teil in ["\"zuBeginn\":", "\"spaeter\":", "\"rahmen\":"] {
                assert!(page.dom_html.contains(teil), "{weg:?}: {}", kurz(page));
            }
            // Dreimal keine ausgetauschte Funktion und keine Marke.
            for leer in ["\"fremd\":[]", "\"marken\":[]"] {
                assert_eq!(page.dom_html.matches(leer).count(), 3, "{}", kurz(page));
            }
        }
        assert_eq!(ruhe.dom_html, fest.dom_html, "{weg:?}");
        assert_eq!(ruhe.wait_result, WaitResult::Idle);
        assert_eq!(ruhe.console, fest.console);
        for spur in ["global", "symbol", "ersetzt", "attribut"] {
            let mit_spur = probe
                .render(&format!("/spuren.html?spur={spur}"), weg, fixed(1_500))
                .await;
            assert_ne!(mit_spur.dom_html, fest.dom_html, "{weg:?}: {spur}");
        }
    }
    let still = probe
        .render("/still.html", Weg::Direkt, idle(500, 20_000, 10_000))
        .await;
    assert!(
        still
            .dom_html
            .ends_with("<body><h1>Still</h1>\n<p>Nichts lädt nach.</p>\n\n</body></html>"),
        "{}",
        still.dom_html
    );
    assert!(
        still
            .dom_html
            .contains("<html lang=\"de\"><head><meta charset=\"utf-8\"><title>Still</title>\n"),
        "{}",
        still.dom_html
    );
    probe.renderer.close().await;
}

// `wait_strategy = fixed` bleibt CRAWL-080: Weder Stille beendet das Warten früher noch verlängert Unruhe es über den
// Inhalt nach 3 s hinaus; Ergebnis immer `Fixed`. Gegenprobe: dieselbe Seite mit längerer Wartezeit hat den Inhalt.
// spec: CRAWL-150, CRAWL-080
// acceptance: independent
#[tokio::test]
async fn feste_wartezeit_bleibt_unberuehrt() {
    let _lock = CHROMIUM.lock().await;
    let probe = Probe::start().await;
    let unruhig = "/nach-load.html?art=attribut";
    let (still, frueh, spaet, langsam) = tokio::join!(
        probe.render("/still.html", Weg::Direkt, fixed(2_000)),
        probe.render(unruhig, Weg::Direkt, fixed(1_000)),
        probe.render(unruhig, Weg::Direkt, fixed(5_000)),
        probe.render("/spaetes-load.html?nach=2000", Weg::Direkt, fixed(4_000)),
    );
    for (page, wartezeit) in [
        (&still, 2_000),
        (&frueh, 1_000),
        (&spaet, 5_000),
        (&langsam, 4_000),
    ] {
        assert_eq!(page.wait_result, WaitResult::Fixed, "{}", kurz(page));
        assert!(page.timings.wait_ms >= wartezeit, "{}", kurz(page));
    }
    assert!(!da(&frueh, "spaet"), "{}", kurz(&frueh));
    assert!(da(&spaet, "spaet"), "{}", kurz(&spaet));
    assert!(da(&langsam, "spaet"), "{}", kurz(&langsam));
    probe.renderer.close().await;
}

/// Gemessene Dauern gegen feste Obergrenzen; laufen seriell ohne parallele Last. Den Zuschlag von 300 ms nennt die
/// Spec für das Ruhefenster; für die Obergrenze nennt sie keinen, dort gilt hier derselbe Wert.
mod zeitbudget {
    use super::*;

    // „Statische Seite: Render Wait ≤ Ruhefenster + 300 ms“, für kurze und lange Fenster und auch nach langem Laden.
    // spec: CRAWL-150
    // acceptance: independent
    #[tokio::test]
    async fn ruhige_seite_wartet_hoechstens_fenster_plus_300_ms() {
        let _lock = CHROMIUM.lock().await;
        let probe = Probe::start().await;
        for seite in ["/still.html", "/spaetes-load.html", "/rahmen-still.html"] {
            for window in [100, 500, 2_000, 5_000] {
                let page = probe
                    .render(seite, Weg::Selbst, idle(window, 20_000, 10_000))
                    .await;
                assert_eq!(page.wait_result, WaitResult::Idle, "{}", kurz(&page));
                assert!(
                    (window..=window + 300).contains(&page.timings.wait_ms),
                    "{seite}, Fenster {window}: {}",
                    kurz(&page)
                );
            }
        }
        probe.renderer.close().await;
    }

    // Wie `delayed.html?ms=2000`: letzte Aktivität 2 s nach `load`, danach ein Fenster und höchstens 300 ms.
    // spec: CRAWL-150
    // acceptance: independent
    #[tokio::test]
    async fn letzte_aenderung_plus_fenster_plus_300_ms() {
        let _lock = CHROMIUM.lock().await;
        let probe = Probe::start().await;
        let page = probe
            .render(
                "/spaetes-load.html?nach=2000",
                Weg::Selbst,
                idle(3_000, 20_000, 10_000),
            )
            .await;
        assert!(da(&page, "spaet"), "{}", kurz(&page));
        assert!(
            page.fenster_ms() >= 3_000 && page.timings.wait_ms <= 5_300,
            "{}",
            kurz(&page)
        );
        probe.renderer.close().await;
    }

    // Die Obergrenze zählt ab dem ersten `load`: Neuladen nach 2,5 s verlängert die 4 s nicht.
    // spec: CRAWL-150
    // acceptance: independent
    #[tokio::test]
    async fn obergrenze_zaehlt_ab_dem_ersten_load() {
        let _lock = CHROMIUM.lock().await;
        let probe = Probe::start().await;
        for (seite, max) in [
            ("/neu-dann-unruhig.html", 4_000),
            ("/immer-neu.html", 4_000),
            ("/takt-700.html", 1_000),
        ] {
            let page = probe
                .render(seite, Weg::Direkt, idle(900, max, 10_000))
                .await;
            assert_eq!(page.wait_result, WaitResult::MaxReached, "{}", kurz(&page));
            assert_eq!(da(&page, "zweite"), seite == "/neu-dann-unruhig.html");
            assert!(
                (max..=max + 300).contains(&page.timings.wait_ms),
                "{seite}: {}",
                kurz(&page)
            );
        }
        probe.renderer.close().await;
    }

    // Die feste Wartezeit steht als feste Wartezeit im Ergebnis (Zuschlag wie oben).
    // spec: CRAWL-150, CRAWL-080
    // acceptance: independent
    #[tokio::test]
    async fn feste_wartezeit_wird_nicht_ueberzogen() {
        let _lock = CHROMIUM.lock().await;
        let probe = Probe::start().await;
        for seite in ["/still.html", "/takt-700.html"] {
            let page = probe.render(seite, Weg::Selbst, fixed(1_000)).await;
            assert_eq!(page.wait_result, WaitResult::Fixed);
            assert!(
                (1_000..=1_300).contains(&page.timings.wait_ms),
                "{seite}: {}",
                kurz(&page)
            );
        }
        probe.renderer.close().await;
    }
}
