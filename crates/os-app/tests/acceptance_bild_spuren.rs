//! Unabhängige Abnahme von AI-026, „Nichts bleibt“: Bilder mit der eingebetteten Bytefolge `MARK-IMG-026`; Suche nach der
//! Folge und ihren Base64-Formen über Datenverzeichnis, Crawl-Datei, Temp-Verzeichnis, Logs, Absturzbericht und die
//! Ausgabe des Prozesses – während des Laufs, nach dem Lauf und nach hartem Beenden mitten im Lauf.
//!
//! Der Lauf steckt in einem eigenen Prozess (dieses Testprogramm, Test `kind`), damit er hart beendet werden kann und
//! alle Ordner (`HOME`, `TMPDIR`, App-Ordner) unter einem eigenen Verzeichnis liegen. Loglevel `trace`.
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

mod acceptance_bild_support;

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use acceptance_bild_support::d05;
use acceptance_bild_support::*;

const MARKE: &[u8] = b"MARK-IMG-026";
const ORDNER: &str = "ABNAHME_BILD_ORDNER";
const ART: &str = "ABNAHME_BILD_ART";

/// Der Lauf im eigenen Prozess. Ohne die Umgebungsvariablen (normaler Testlauf) tut dieser Test nichts.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn kind() {
    let (Ok(ordner), Ok(art)) = (std::env::var(ORDNER), std::env::var(ART)) else {
        return;
    };
    let ordner = PathBuf::from(ordner);
    let melden = |name: &str, text: String| std::fs::write(ordner.join("zeichen").join(name), text);
    let ki = Ki::start().await;
    let site = Bildserver::start();
    let bild = |n: u8| grafik::png_mit(60, 40, [n, 20, 30], MARKE);
    let paare = [
        ("/a.png", "Eins"),
        ("/b.png", "Zwei"),
        ("/c.png", "Drei"),
        ("/kaputt.png", "Vier"),
    ];
    let inhalt: String = paare.iter().map(|(p, a)| img(p, a)).collect();
    site.setze(HOST, "/", seite("Start", &inhalt));
    for (i, (p, _)) in paare.iter().enumerate() {
        site.setze(HOST, p, Antwort::png(bild(i as u8)));
    }
    let wahl = Wahl {
        logstufe: "trace",
        ..Wahl::default()
    };
    let app = app(&ordner.join("app"), &ki, &wahl, Default::default());
    os_app::logging::init_for_app(&app);
    let mut cfg = profil(&site);
    cfg.speed.threads = 2;
    cfg.save_default(&app.config().paths.settings).unwrap();
    d05::crawl_to_end(&app, START).await;
    melden("gecrawlt", String::new()).unwrap();
    // Ein markiertes, aber abgeschnittenes Bild: auch der Fehlerweg darf nichts hinterlassen.
    let mut kaputt = bild(3);
    kaputt.truncate(kaputt.len() - 200);
    site.setze(HOST, "/kaputt.png", Antwort::png(kaputt));
    ki.halten(1);
    let op = d05::start_ai(&app, true).await;
    d05::wait_until("gehaltener KI-Request", Duration::from_secs(60), || {
        !ki.anfragen().is_empty()
    })
    .await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    // Beweis, dass markierte Bytes unterwegs sind.
    let markiert = ki
        .bilder()
        .iter()
        .filter(|(_, b)| grafik::enthaelt(b, MARKE))
        .count();
    melden("unterwegs", markiert.to_string()).unwrap();
    if art == "hart" {
        tokio::time::sleep(Duration::from_secs(300)).await;
        return;
    }
    if art == "absturz" {
        // Panik in einem Faden der App, während Bilder im Speicher stehen → Absturzbericht (OUT-246).
        let _ = std::thread::spawn(|| panic!("ABNAHME-PANIK-026")).join();
        melden("abgestuerzt", String::new()).unwrap();
    }
    let ende = d05::wait_op(&app, &op);
    tokio::pin!(ende);
    loop {
        tokio::select! {
            r = &mut ende => {
                r.expect("Lauf endet");
                break;
            }
            () = tokio::time::sleep(Duration::from_millis(50)) => ki.freigeben(),
        }
    }
    let datei = d05::crawl_path(&app);
    let fertig = eintraege(&datei, ALT_FRAGE)
        .into_iter()
        .map(|e| format!("{} {}", e.url, e.status))
        .collect::<Vec<_>>()
        .join("\n");
    melden("fertig", fertig).unwrap();
}

struct Lauf {
    dir: tempfile::TempDir,
    kind: Child,
}

impl Drop for Lauf {
    fn drop(&mut self) {
        let _ = self.kind.kill();
        let _ = self.kind.wait();
    }
}

impl Lauf {
    fn neu(art: &str) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path();
        for o in ["zeichen", "tmp", "heim", "app"] {
            std::fs::create_dir_all(p.join(o)).unwrap();
        }
        let ausgabe = |n: &str| Stdio::from(std::fs::File::create(p.join(n)).unwrap());
        let kind = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "kind", "--nocapture", "--test-threads=1"])
            .env(ORDNER, p)
            .env(ART, art)
            .env("OPENSPIDER_SECRET_STORE", "memory")
            .env("RUST_LOG", "trace")
            .env("RUST_BACKTRACE", "full")
            .env("HOME", p.join("heim"))
            .env("USERPROFILE", p.join("heim"))
            .env("XDG_CACHE_HOME", p.join("heim").join("cache"))
            .env("XDG_CONFIG_HOME", p.join("heim").join("config"))
            .env("XDG_DATA_HOME", p.join("heim").join("data"))
            .env("TMPDIR", p.join("tmp"))
            .env("TMP", p.join("tmp"))
            .env("TEMP", p.join("tmp"))
            .stdout(ausgabe("ausgabe.txt"))
            .stderr(ausgabe("fehler.txt"))
            .spawn()
            .expect("eigener Prozess");
        Self { dir, kind }
    }

    fn pfad(&self) -> &Path {
        self.dir.path()
    }

    /// Wartet auf ein Zeichen des Kindes und liefert dessen Text.
    fn warte(&mut self, name: &str) -> String {
        let datei = self.pfad().join("zeichen").join(name);
        let start = Instant::now();
        while !datei.exists() {
            let zu_ende = self.kind.try_wait().unwrap();
            assert!(
                zu_ende.is_none() && start.elapsed() < Duration::from_secs(180),
                "Zeichen {name} fehlt ({zu_ende:?}): {}",
                std::fs::read_to_string(self.pfad().join("fehler.txt")).unwrap_or_default()
            );
            std::thread::sleep(Duration::from_millis(50));
        }
        // Das Schreiben ist nicht atomar; kurz warten, bis der Inhalt steht.
        std::thread::sleep(Duration::from_millis(100));
        std::fs::read_to_string(datei).unwrap()
    }

    fn unterwegs(&mut self) {
        let n: usize = self.warte("unterwegs").trim().parse().unwrap();
        assert!(n >= 1, "Voraussetzung: markiertes Bild gesendet");
    }

    fn keine_spur(&self, wann: &str) {
        let (treffer, dateien) = durchsuchen(self.pfad(), &grafik::spuren(MARKE));
        assert!(treffer.is_empty(), "{wann}: Bilddaten in {treffer:#?}");
        assert!(dateien >= 5, "{wann}: nur {dateien} Dateien gelesen");
        let crawl = std::fs::read_dir(self.pfad().join("app").join("crawls"))
            .map(|d| d.flatten().count())
            .unwrap_or(0);
        assert!(crawl >= 1, "{wann}: Crawl-Datei im durchsuchten Ordner");
    }
}

// spec: AI-026
// Gegenprobe der Suche: Folge und Base64-Formen werden in jeder Lage gefunden.
#[test]
fn suche_findet_die_marke_in_jeder_base64_lage() {
    let dir = tempfile::tempdir().unwrap();
    for versatz in 0..3 {
        let mut b = vec![7u8; 30 + versatz];
        b.extend(MARKE);
        b.extend([9; 10]);
        std::fs::write(dir.path().join(format!("b{versatz}")), grafik::base64(&b)).unwrap();
    }
    std::fs::write(dir.path().join("roh"), [b"xx", MARKE, b"yy"].concat()).unwrap();
    let (treffer, dateien) = durchsuchen(dir.path(), &grafik::spuren(MARKE));
    assert_eq!((treffer.len(), dateien), (4, 4), "{treffer:?}");
}

// spec: AI-026
#[test]
fn waehrend_und_nach_dem_lauf_bleibt_nichts_auf_der_platte() {
    let mut l = Lauf::neu("fertig");
    l.unterwegs();
    l.keine_spur("während des Laufs");
    let e = l.warte("fertig");
    assert_eq!(
        e.lines().filter(|z| z.ends_with(" Success")).count(),
        3,
        "{e}"
    );
    assert!(e.contains(&format!("/kaputt.png {FORMAT}")), "{e}");
    l.keine_spur("nach dem Lauf");
    let _ = l.kind.wait();
    l.keine_spur("nach dem Ende des Prozesses");
}

// spec: AI-026
#[test]
fn nach_hartem_beenden_mitten_im_lauf_bleibt_nichts_auf_der_platte() {
    let mut l = Lauf::neu("hart");
    l.unterwegs();
    l.kind.kill().unwrap();
    l.kind.wait().unwrap();
    l.keine_spur("nach hartem Beenden");
}

// spec: AI-026
// spec: OUT-246
#[test]
fn absturzbericht_und_log_enthalten_keine_bilddaten() {
    let mut l = Lauf::neu("absturz");
    l.unterwegs();
    l.warte("abgestuerzt");
    let (treffer, _) = durchsuchen(&l.pfad().join("app"), &[b"ABNAHME-PANIK-026".to_vec()]);
    assert!(
        !treffer.is_empty(),
        "Voraussetzung: Panik steht im Log bzw. im Absturzbericht"
    );
    l.keine_spur("nach einer Panik");
    l.warte("fertig");
    l.keine_spur("nach dem Lauf");
}
