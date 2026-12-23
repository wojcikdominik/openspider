//! Hilfen der unabhängigen Abnahme von AI-026 (Bilder für KI-Läufe) über die App: eigener Bildserver, erzeugte Grafiken,
//! ai-mock, App mit eigenem Ordner, Lesen der Einträge. Erwartungen stehen in den Tests und kommen nur aus
//! `docs/spec/08-ai.md`; der Code wurde nur gelesen, um die Aufrufe zu finden.
//!
//! Alle Hosts enden auf `.test` und zeigen über die Host-Auflösung des Profils (CRAWL-123) auf den Bildserver. Schlüssel
//! sind erfunden und liegen nur im Arbeitsspeicher.
// acceptance: independent
#![allow(
    dead_code,
    unused_imports,
    clippy::disallowed_types,
    clippy::disallowed_methods
)]

#[path = "../acceptance_d05_support/mod.rs"]
pub mod d05;
pub mod grafik;
pub mod server;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use base64::Engine as _;
use os_ai::policy::{ConsentGate, ConsentKey, FieldSet};
use os_ai::run::{FileConsentStore, CONSENT_FILE};
use os_app::dto::config::CrawlConfigDto;
use os_app::{App, AppConfig};
use os_fetch::secrets::MemorySecretStore;
use os_model::budget::MicroUsd;
use os_model::config::ProviderEndpoint;
use os_model::settings::AppSettings;
use os_model::CrawlConfig;
use os_testsite::mocks::ai::AiMock;
use os_testsite::mocks::MockServer;
use serde_json::{json, Value};

pub use server::{Abruf, Antwort, Art, Bildserver};

pub const HOST: &str = "ai.test";
pub const START: &str = "http://ai.test/";
/// Bibliotheksfrage AI-056.
pub const ALT_FRAGE: &str = "alt-text-describes-image";
pub const UNERREICHBAR: &str = "Skipped (image unavailable)";
pub const ZU_GROSS: &str = "Skipped (image too large)";
pub const ZU_KLEIN: &str = "Skipped (image too small)";
pub const FORMAT: &str = "Skipped (unsupported format)";
pub const LEER: &str = "Skipped (empty input)";
pub const BEREICH: &str = "Skipped (scope)";

/// Felder der Frage AI-056 (Eingaben `image`, `alt`, `image_context`).
pub const FELDER: [&str; 3] = ["image", "alt", "image_context"];

// ---------------------------------------------------------------------------------------------------------------
// ai-mock

pub struct Ki {
    pub mock: AiMock,
    pub server: MockServer,
}

impl Ki {
    pub async fn start() -> Self {
        Self::mit(AiMock::fixtures().expect("ai-mock-Fragmente lesbar")).await
    }

    /// Mock mit eigenen Antworten (`MOCK-ID` → Antwort).
    pub async fn mit_antworten(ordner: &Path, antworten: Value) -> Self {
        std::fs::create_dir_all(ordner).unwrap();
        std::fs::write(ordner.join("bild.json"), antworten.to_string()).unwrap();
        Self::mit(AiMock::from_fragments(ordner).expect("eigene Antworten")).await
    }

    async fn mit(mock: AiMock) -> Self {
        let server = MockServer::start(mock.registrations())
            .await
            .expect("ai-mock startet");
        Self { mock, server }
    }

    fn steuern(&self, pfad: &str, koerper: &str) -> bool {
        use std::io::{Read, Write};
        let Ok(mut s) =
            std::net::TcpStream::connect_timeout(&self.server.addr(), Duration::from_secs(2))
        else {
            return false;
        };
        let _ = s.set_read_timeout(Some(Duration::from_secs(5)));
        let anfrage = format!(
            "POST /__mock/{pfad} HTTP/1.1\r\nHost: {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{koerper}",
            self.server.addr(),
            koerper.len()
        );
        let mut b = [0u8; 64];
        s.write_all(anfrage.as_bytes()).is_ok()
            && s.read(&mut b)
                .is_ok_and(|n| b[..n].starts_with(b"HTTP/1.1 200"))
    }

    /// Hält die nächsten `zahl` Requests an OpenAI, bis [`Ki::freigeben`] kommt.
    pub fn halten(&self, zahl: usize) {
        let k = json!({"provider": "openai", "scenario": "hold", "count": zahl});
        assert!(self.steuern("scenario", &k.to_string()), "hold");
    }

    pub fn freigeben(&self) {
        self.steuern("release", r#"{"provider":"openai"}"#);
    }

    /// Körper aller KI-Requests in Eingangsreihenfolge (gehaltene eingeschlossen).
    pub fn anfragen(&self) -> Vec<Value> {
        self.mock
            .requests()
            .into_iter()
            .filter(|r| r.method == "POST" && !r.path.starts_with("/__mock"))
            .map(|r| serde_json::from_str(&r.body).unwrap_or(Value::Null))
            .collect()
    }

    /// Gesendete Bilder: je Bild Medientyp und Bytes.
    pub fn bilder(&self) -> Vec<(String, Vec<u8>)> {
        self.anfragen().iter().flat_map(bilder_in).collect()
    }

    /// Der einzige Request, dessen Text `text` enthält.
    pub fn anfrage_mit(&self, text: &str) -> Vec<Value> {
        let mut a = self.anfragen();
        a.retain(|v| ohne_bilder(v).to_string().contains(text));
        a
    }
}

impl Drop for Ki {
    fn drop(&mut self) {
        self.freigeben();
    }
}

fn texte(v: &Value, f: &mut impl FnMut(&str)) {
    match v {
        Value::String(s) => f(s),
        Value::Array(a) => a.iter().for_each(|x| texte(x, f)),
        Value::Object(o) => o.values().for_each(|x| texte(x, f)),
        _ => {}
    }
}

/// Alle Data-URLs eines Requests, dekodiert.
pub fn bilder_in(koerper: &Value) -> Vec<(String, Vec<u8>)> {
    let mut out = Vec::new();
    texte(koerper, &mut |s| {
        if let Some((art, daten)) = s
            .strip_prefix("data:")
            .and_then(|r| r.split_once(";base64,"))
        {
            let bytes = base64::engine::general_purpose::STANDARD
                .decode(daten)
                .expect("gültiges Base64");
            out.push((art.to_string(), bytes));
        }
    });
    out
}

/// Der Request ohne die Data-URLs (für Textsuche und Meldungen).
pub fn ohne_bilder(v: &Value) -> Value {
    match v {
        Value::String(s) if s.starts_with("data:") => json!("<Bild>"),
        Value::Array(a) => a.iter().map(ohne_bilder).collect(),
        Value::Object(o) => o
            .iter()
            .map(|(k, x)| (k.clone(), ohne_bilder(x)))
            .collect::<serde_json::Map<_, _>>()
            .into(),
        _ => v.clone(),
    }
}

// ---------------------------------------------------------------------------------------------------------------
// App

#[derive(Clone)]
pub struct Wahl {
    /// Einwilligung der Aufgabe `decision-vision` für genau diese Felder (`None` = keine).
    pub einwilligung: Option<Vec<&'static str>>,
    pub schluessel: bool,
    /// „Bestätigung verlangen ab“ in µUSD.
    pub schwelle: u64,
    /// Gleichzeitige KI-Requests.
    pub zugleich: u16,
    /// HTTP-Proxy auf diesem Port (App-Einstellung).
    pub proxy: Option<u16>,
    pub logstufe: &'static str,
}

impl Default for Wahl {
    fn default() -> Self {
        Self {
            einwilligung: Some(FELDER.to_vec()),
            schluessel: true,
            schwelle: 1_000_000_000,
            zugleich: 2,
            proxy: None,
            logstufe: "info",
        }
    }
}

impl Wahl {
    pub fn mit_externen(mut self) -> Self {
        let mut f = FELDER.to_vec();
        f.push("external_image");
        self.einwilligung = Some(f);
        self
    }
}

/// App mit eigenem Ordner `dir` und dem ai-mock als OpenAI.
pub fn app(dir: &Path, ki: &Ki, wahl: &Wahl, geheimnisse: Arc<MemorySecretStore>) -> App {
    let config = AppConfig::new(dir);
    let mut s = AppSettings::default();
    s.general.language = os_model::UiLanguage::De;
    s.ai_app.preview_enabled = true;
    s.ai_app.confirmation_threshold = MicroUsd(wahl.schwelle);
    s.ai_app.provider_endpoints.insert(
        "openai".into(),
        ProviderEndpoint {
            base_url: Some(format!("{}/v1", ki.server.base_url("openai"))),
            concurrent_requests: wahl.zugleich,
            ..ProviderEndpoint::default()
        },
    );
    if let Some(port) = wahl.proxy {
        s.network.proxy.mode = os_model::ProxyMode::Manual;
        s.network.proxy.kind = os_model::ProxyKind::Http;
        s.network.proxy.host = "127.0.0.1".into();
        s.network.proxy.port = port;
        s.network.proxy.bypass = vec!["127.0.0.1".into(), "localhost".into()];
    }
    s.logging.level = wahl.logstufe.into();
    s.save(&config.paths.settings).unwrap();
    if let Some(felder) = &wahl.einwilligung {
        let gate = ConsentGate::with_store(Arc::new(FileConsentStore::new(
            config.paths.settings.join(CONSENT_FILE),
        )))
        .unwrap();
        let felder = FieldSet::from_ids(felder.iter().copied()).unwrap();
        gate.grant(
            ConsentKey::new("openai", "decision-vision", felder),
            1,
            None,
        )
        .unwrap();
    }
    if wahl.schluessel {
        geheimnisse.set("ai.openai", d05::TEST_KEY);
    }
    App::new(AppConfig::new(dir).with_secrets(geheimnisse)).expect("App startet")
}

/// Profil: Frage AI-056 aktiv, kein automatischer KI-Lauf, keine Wiederholungen, `*.test` → Bildserver.
pub fn profil(server: &Bildserver) -> CrawlConfig {
    let mut c = CrawlConfig::default();
    c.analysis.auto_at_end = false;
    c.speed.threads = 5;
    c.robots.retries = 0;
    c.http.retries_network = 0;
    c.http.retries_5xx = 0;
    c.advanced.response_timeout_s = 20;
    c.user_agent.http = Some("BildAbnahme/1.0 (+http://ai.test/bot)".into());
    c.network.resolve = vec![format!("*.test=127.0.0.1:{}", server.port)];
    c.ai.enabled = true;
    c.ai.auto_run.0 = false;
    c.ai.active_questions = vec![ALT_FRAGE.into()];
    c
}

/// Eigene Bildfrage mit den Eingaben `felder`.
pub fn bildfrage(c: &mut CrawlConfig, id: &str, felder: &[&str]) {
    c.ai.questions.push(json!({
        "id": id,
        "version": "1.0.0",
        "name": format!("Abnahme {id}"),
        "type": "predicate",
        "instructions": format!("Abnahmefrage {id}: trifft die Aussage auf das Bild zu?"),
        "subject": "image",
        "inputs": felder,
    }));
    c.ai.active_questions.push(id.into());
}

/// HTML-Seite mit `inhalt` im Hauptbereich.
pub fn seite(titel: &str, inhalt: &str) -> Antwort {
    Antwort::html(format!(
        "<!doctype html><html lang=\"de\"><head><meta charset=\"utf-8\"><title>{titel}</title></head>\
         <body><main><h1>{titel}</h1><p>Text der Seite {titel}.</p>{inhalt}</main></body></html>"
    ))
}

/// `<img>` mit Alt-Text.
pub fn img(src: &str, alt: &str) -> String {
    format!("<p><img src=\"{src}\" alt=\"{alt}\"></p>")
}

/// Ein kleines, einfarbiges PNG je Kennziffer.
pub fn farbe(n: u8) -> Vec<u8> {
    grafik::png(40, 30, [n.wrapping_mul(37), 255 - n, n.wrapping_mul(91)])
}

/// Gecrawlte Site mit offener App; das Protokoll des Bildservers beginnt nach dem Crawl neu.
pub struct Fall {
    pub ki: Ki,
    pub site: Bildserver,
    pub app: App,
    pub datei: PathBuf,
    pub geheimnisse: Arc<MemorySecretStore>,
    /// Abrufe während des Crawls.
    pub crawl: Vec<Abruf>,
    pub dir: tempfile::TempDir,
}

impl Fall {
    pub async fn neu(
        wahl: Wahl,
        aufbau: impl FnOnce(&Bildserver),
        anpassen: impl FnOnce(&mut CrawlConfig, &MemorySecretStore),
    ) -> Fall {
        Self::mit_ki(Ki::start().await, wahl, aufbau, anpassen).await
    }

    pub async fn mit_ki(
        ki: Ki,
        wahl: Wahl,
        aufbau: impl FnOnce(&Bildserver),
        anpassen: impl FnOnce(&mut CrawlConfig, &MemorySecretStore),
    ) -> Fall {
        let site = Bildserver::start();
        aufbau(&site);
        let mut cfg = profil(&site);
        let geheimnisse = Arc::new(MemorySecretStore::new());
        anpassen(&mut cfg, &geheimnisse);
        let dir = tempfile::tempdir().unwrap();
        let app = app(dir.path(), &ki, &wahl, geheimnisse.clone());
        cfg.save_default(&app.config().paths.settings).unwrap();
        d05::crawl_to_end(&app, START).await;
        let datei = d05::crawl_path(&app);
        assert!(
            ki.anfragen().is_empty(),
            "Voraussetzung: kein KI-Request während des Crawls"
        );
        let crawl = site.abrufe();
        site.neu_protokollieren();
        Fall {
            ki,
            site,
            app,
            datei,
            geheimnisse,
            crawl,
            dir,
        }
    }

    /// Site mit den Bildern `(Pfad, Alt)` auf der Startseite; jedes Bild ist im Crawl ein gültiges PNG.
    pub async fn bilder(
        wahl: Wahl,
        bilder: &[(&str, &str)],
        anpassen: impl FnOnce(&mut CrawlConfig, &MemorySecretStore),
    ) -> Fall {
        let inhalt: String = bilder.iter().map(|(p, a)| img(p, a)).collect();
        let pfade: Vec<String> = bilder.iter().map(|(p, _)| p.to_string()).collect();
        Self::neu(
            wahl,
            move |s| {
                s.setze(HOST, "/", seite("Start", &inhalt));
                for (i, p) in pfade.iter().enumerate() {
                    s.setze(HOST, p, Antwort::png(farbe(i as u8 + 1)));
                }
            },
            anpassen,
        )
        .await
    }

    /// „KI-Analyse starten“, bestätigt, bis zum Ende.
    pub async fn lauf(&self) -> Value {
        d05::run_ai(&self.app, true)
            .await
            .unwrap_or_else(|e| panic!("KI-Lauf: {e:?}"))
    }

    pub fn eintraege(&self, frage: &str) -> Vec<Eintrag> {
        eintraege(&self.datei, frage)
    }

    /// Einträge der Frage AI-056 je Bildpfad (nur für Sites mit genau einem Alt-Text je Bild).
    pub fn je_pfad(&self) -> BTreeMap<String, (String, Option<String>)> {
        self.eintraege(ALT_FRAGE)
            .into_iter()
            .map(|e| {
                let pfad = e.url.strip_prefix("http://ai.test").unwrap_or(&e.url);
                (pfad.to_string(), (e.status, e.detail))
            })
            .collect()
    }

    /// Prüft Status und Detailgrund je Bildpfad und meldet alle Abweichungen auf einmal.
    pub fn pruefe(&self, soll: &[(&str, &str, Option<&str>)]) {
        let ist = self.je_pfad();
        let falsch: Vec<String> = soll
            .iter()
            .filter_map(|(pfad, status, detail)| {
                let i = ist.get(*pfad);
                let passt = i.is_some_and(|(s, d)| s == status && d.as_deref() == *detail);
                (!passt).then(|| format!("{pfad}: soll {status} / {detail:?}, ist {i:?}"))
            })
            .collect();
        assert!(falsch.is_empty(), "{}", falsch.join("\n"));
    }

    /// Ändert das Profil der geöffneten Crawl-Datei (`config.set`).
    pub async fn umstellen(&self, f: impl FnOnce(&mut CrawlConfig)) {
        let dto = d05::call(&self.app, "config.get", Value::Null).await;
        let mut cfg: CrawlConfig = serde_json::from_value(dto["config"].clone()).unwrap();
        f(&mut cfg);
        let dto = CrawlConfigDto {
            schema_version: cfg.schema_version,
            generator: cfg.generator.clone(),
            config: serde_json::to_value(&cfg).unwrap(),
        };
        d05::call(&self.app, "config.set", serde_json::to_value(dto).unwrap()).await;
    }

    /// Dialog „Datenfluss bestätigen“ (`ai.consentStatus`).
    pub async fn dialog(&self) -> Value {
        d05::call(&self.app, "ai.consentStatus", Value::Null).await
    }

    /// Bestätigt alle offenen Anfragen des Dialogs.
    pub async fn einwilligen(&self) {
        let d = self.dialog().await;
        let offen: Vec<Value> = d["requests"]
            .as_array()
            .expect("offene Anfragen")
            .iter()
            .map(|r| r["row"]["key"].clone())
            .collect();
        assert!(!offen.is_empty(), "Voraussetzung: offene Anfrage: {d}");
        d05::call(&self.app, "ai.consentGrant", json!({ "grant": offen })).await;
    }

    /// Kein Abruf der Website und kein KI-Request seit dem Crawl.
    pub fn nichts_hinaus(&self, wann: &str) {
        assert_eq!(
            self.site.ohne_robots(),
            Vec::<String>::new(),
            "{wann}: 0 Bildabrufe"
        );
        assert_eq!(self.ki.anfragen().len(), 0, "{wann}: 0 KI-Requests");
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Eintrag {
    pub url: String,
    pub alt: Option<String>,
    pub status: String,
    pub detail: Option<String>,
}

/// Einträge einer Frage aus `ai_answers` (`url_id` = Bild, Alt-Text in `params_json`, Grund in `status_detail`).
pub fn eintraege(datei: &Path, frage: &str) -> Vec<Eintrag> {
    let f = d05::ro(datei);
    let mut stmt = f
        .conn()
        .prepare(
            "SELECT u.url, json_extract(a.params_json, '$.alt'), a.status, a.status_detail \
             FROM ai_answers a JOIN urls u ON u.id = a.url_id WHERE a.question_id = ?1 \
             ORDER BY u.url, 2",
        )
        .unwrap();
    let zeilen = stmt
        .query_map([frage], |r| {
            Ok(Eintrag {
                url: r.get(0)?,
                alt: r.get(1)?,
                status: r.get(2)?,
                detail: r.get(3)?,
            })
        })
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    zeilen
}

/// Alle Zeilen der Crawl-Tabellen, die ein Bildabruf nicht ändern darf.
pub fn crawl_daten(datei: &Path) -> Vec<String> {
    let f = d05::ro(datei);
    let mut out = Vec::new();
    for tabelle in ["urls", "http_headers", "image_instances"] {
        let mut stmt = f
            .conn()
            .prepare(&format!("SELECT * FROM {tabelle}"))
            .unwrap_or_else(|e| panic!("{tabelle}: {e}"));
        // `change_seq` ist der interne Änderungszähler der Ansichten: Ihn erhöht auch eine KI-Antwort zum Bild.
        let spalten: Vec<usize> = (0..stmt.column_count())
            .filter(|i| stmt.column_name(*i).unwrap() != "change_seq")
            .collect();
        let mut zeilen = stmt.query([]).unwrap();
        while let Some(z) = zeilen.next().unwrap() {
            let werte: Vec<String> = spalten
                .iter()
                .map(|i| format!("{:?}", z.get_ref(*i).unwrap()))
                .collect();
            out.push(format!("{tabelle}: {}", werte.join("|")));
        }
    }
    out.sort();
    out
}

/// Sucht `nadeln` in allen Dateien unter `ordner`; Rückgabe: Treffer als `Datei (Nadel n)` und Zahl gelesener Dateien.
pub fn durchsuchen(ordner: &Path, nadeln: &[Vec<u8>]) -> (Vec<String>, usize) {
    let (mut treffer, mut dateien) = (Vec::new(), 0);
    let mut offen = vec![ordner.to_path_buf()];
    while let Some(p) = offen.pop() {
        let Ok(eintraege) = std::fs::read_dir(&p) else {
            continue;
        };
        for e in eintraege.flatten() {
            let Ok(art) = e.file_type() else { continue };
            if art.is_dir() {
                offen.push(e.path());
            } else if art.is_file() {
                let Ok(inhalt) = std::fs::read(e.path()) else {
                    continue;
                };
                dateien += 1;
                for (i, n) in nadeln.iter().enumerate() {
                    if grafik::enthaelt(&inhalt, n) {
                        treffer.push(format!("{} (Nadel {i})", e.path().display()));
                    }
                }
            }
        }
    }
    (treffer, dateien)
}
