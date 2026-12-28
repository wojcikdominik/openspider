//! Unabhängige Abnahme „Eigene Header an Lighthouse nur mit Erlaubnis“ am API-Lauf eines Crawls (04 INTEG-132,
//! Nachtrag 28.12.2026; Host-Angabe nach 01 CRAWL-115): Timeout, externe Seiten und Basic-Auth. Lighthouse ist das
//! Node-Ersatzprogramm `tests/fixtures/integ-psi-headers/fake-lighthouse.js` (ohne Netz und Chrome).
// acceptance: independent

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use os_fetch::MemorySecretStore;
use os_integrations::crawl_glue::ApiRun;
use os_integrations::psi::local::{LocalOptions, LocalRunner};
use os_integrations::ApiCtx;
use os_model::config::BasicAuth;
use os_model::{Clock, CrawlConfig, CrawlMode, HeaderEntry, ManualClock, Timestamp};
use os_store::{CrawlFile, CrawlInit, StorageProfile};
use serde_json::Value;

const FAKE: &str = include_str!("../../../tests/fixtures/integ-psi-headers/fake-lighthouse.js");

struct Lab {
    dir: tempfile::TempDir,
    script: PathBuf,
}

/// Ein Lauf des Ersatzprogramms: Adresse, Header-Datei, Inhalt (Namen klein).
type Call = (String, Option<PathBuf>, BTreeMap<String, String>);

impl Lab {
    fn new() -> Lab {
        let dir = tempfile::tempdir().unwrap();
        let script = dir.path().join("index.js");
        std::fs::write(&script, FAKE).unwrap();
        Lab { dir, script }
    }

    fn config(&self, headers: Vec<HeaderEntry>) -> CrawlConfig {
        let mut cfg = CrawlConfig::default();
        cfg.http.accept_language = None;
        cfg.http.headers = headers;
        cfg.api.psi.enabled = true;
        cfg.api.psi.local = true;
        cfg.api.psi.lighthouse_path = Some(self.script.clone());
        cfg.api.psi.send_headers = true;
        cfg
    }

    fn calls(&self) -> Vec<Call> {
        std::fs::read_to_string(self.dir.path().join("runs.log"))
            .unwrap_or_default()
            .lines()
            .map(|l| {
                let v: Value = serde_json::from_str(l).unwrap();
                (
                    v["url"].as_str().unwrap().to_owned(),
                    v["file"].as_str().map(PathBuf::from),
                    serde_json::from_value::<Option<_>>(v["headers"].clone())
                        .unwrap()
                        .unwrap_or_default(),
                )
            })
            .collect()
    }

    /// Ruft PageSpeed für einen gespeicherten Crawl ab; `urls` sind Adressen mit „intern“.
    async fn collect(
        &self,
        cfg: CrawlConfig,
        secrets: MemorySecretStore,
        urls: &[(&str, bool)],
        timeout: Option<Duration>,
    ) -> CrawlFile {
        let file = crawl_file(self.dir.path(), &cfg, urls);
        let ctx = ApiCtx {
            cfg: cfg.clone(),
            secrets: Arc::new(secrets),
            network: Default::default(),
            allow_api_override: true,
            quota_ledger: Some(self.dir.path().join("api-quotas.json")),
        };
        let ledger = self.dir.path().join("crawl.api-quotas.json");
        let mut run = ApiRun::new(ctx, clock(), ledger);
        if let Some(timeout) = timeout {
            let opts = LocalOptions {
                timeout,
                ..LocalOptions::from_config(&cfg.api.psi)
            };
            run = run.with_psi_local(Arc::new(LocalRunner::discover(&opts).unwrap()));
        }
        assert_eq!(run.validate(true).unwrap(), Vec::<String>::new());
        run.collect(&file).await.unwrap();
        file
    }
}

fn clock() -> Arc<dyn Clock> {
    Arc::new(ManualClock::new(
        Timestamp::from_db("2026-12-28T12:00:00Z").unwrap(),
    ))
}

fn header(name: &str, value: &str, host: Option<&str>) -> HeaderEntry {
    HeaderEntry {
        name: name.into(),
        value: value.into(),
        host: host.map(String::from),
    }
}

fn crawl_file(dir: &Path, cfg: &CrawlConfig, urls: &[(&str, bool)]) -> CrawlFile {
    let file = CrawlFile::create(
        &dir.join("crawl.ospider"),
        &CrawlInit {
            crawl_id: "01900000-0000-7000-8000-000000001321".parse().unwrap(),
            mode: CrawlMode::Spider,
            start_url: Some(urls[0].0.into()),
            list_source: None,
            project: "header".into(),
            name: "header".into(),
            config: cfg.clone(),
            created_at: clock().now(),
        },
        StorageProfile::default(),
    )
    .unwrap();
    for (i, (url, internal)) in urls.iter().enumerate() {
        let origin = url.splitn(4, '/').take(3).collect::<Vec<_>>().join("/");
        file.conn()
            .execute(
                "INSERT INTO urls(id,url,address,origin,is_internal,in_tables,state,discovered_via,\
                 folder_depth,url_length,content_class,status_code) \
                 VALUES(?1,?2,?2,?3,?4,1,'fetched','link',1,?5,'HTML',200)",
                (
                    i as i64 + 1,
                    *url,
                    origin,
                    i64::from(*internal),
                    url.len() as i64,
                ),
            )
            .unwrap();
    }
    file
}

fn text(file: &CrawlFile, url: &str, metric: &str) -> Option<String> {
    let mut stmt = file
        .conn()
        .prepare(
            "SELECT v.v_text FROM api_values v JOIN urls u ON u.id = v.url_id \
             WHERE v.source = 'psi' AND v.metric = ?1 AND u.url = ?2",
        )
        .unwrap();
    let rows: Vec<Option<String>> = stmt
        .query_map([metric, url], |r| r.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    rows.into_iter().flatten().next()
}

fn score(file: &CrawlFile) -> Option<f64> {
    file.conn()
        .query_row(
            "SELECT v_real FROM api_values WHERE source = 'psi' AND metric = 'Performance Score'",
            [],
            |r| r.get(0),
        )
        .unwrap()
}

fn map(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs
        .iter()
        .map(|(n, v)| (n.to_string(), v.to_string()))
        .collect()
}

// „Die Header-Datei ist nach dem Lauf gelöscht“ – auch nach dem Timeout je URL; die nächste URL läuft normal.
// spec: INTEG-132
// acceptance: independent
#[tokio::test]
async fn the_header_file_is_deleted_after_a_timeout() {
    let lab = Lab::new();
    let cfg = lab.config(vec![header("X-Token", "geheim-4711", None)]);
    let hangs = "https://site.test/haengt";
    let next = "https://site.test/danach";
    let file = lab
        .collect(
            cfg,
            MemorySecretStore::new(),
            &[(hangs, true), (next, true)],
            Some(Duration::from_secs(10)),
        )
        .await;
    let calls = lab.calls();
    for url in [hangs, next] {
        let (_, path, headers) = calls
            .iter()
            .find(|c| c.0 == url)
            .unwrap_or_else(|| panic!("{url}: kein Lauf, {calls:#?}"));
        assert_eq!(headers, &map(&[("x-token", "geheim-4711")]), "{url}");
        let path = path.as_ref().expect("Header als Datei übergeben");
        assert!(!path.exists(), "{url}: {} blieb liegen", path.display());
    }
    assert_eq!(text(&file, hangs, "PSI Status").as_deref(), Some("Error"));
    assert_eq!(text(&file, hangs, "PSI Error").as_deref(), Some("Timeout"));
    assert_eq!(text(&file, next, "PSI Status").as_deref(), Some("Success"));
}

// Regel 3: Header nur, wenn die Seite im Crawl intern ist – auch wenn die Host-Angabe eine externe Seite nennt.
// spec: INTEG-132
// spec: CRAWL-115
// acceptance: independent
#[tokio::test]
async fn an_external_page_never_gets_own_headers() {
    let lab = Lab::new();
    let cfg = lab.config(vec![
        header("X-Token", "alle", None),
        header("X-Extern", "extern", Some("fremd.test")),
    ]);
    let internal = "https://site.test/";
    lab.collect(
        cfg,
        MemorySecretStore::new(),
        &[(internal, true), ("https://fremd.test/", false)],
        None,
    )
    .await;
    let calls = lab.calls();
    assert!(calls.iter().any(|c| c.0 == internal), "{calls:#?}");
    for (url, _, headers) in &calls {
        let want = if url == internal {
            map(&[("x-token", "alle")])
        } else {
            BTreeMap::new()
        };
        assert_eq!(headers, &want, "{url}");
    }
}

/// Base64 von „pruefer:geheim-4711“.
const AUTHORIZATION: &str = "Basic cHJ1ZWZlcjpnZWhlaW0tNDcxMQ==";
const PROTECTED: &str = "https://site.test/geschuetzt/";

fn assert_refused(file: &CrawlFile) {
    assert_eq!(
        text(file, PROTECTED, "PSI Status").as_deref(),
        Some("Error")
    );
    let error = text(file, PROTECTED, "PSI Error").unwrap_or_default();
    assert!(error.starts_with("ERRORED_DOCUMENT_REQUEST"), "{error}");
}

// Erstes Kriterium: Die Basic-Auth-Seite liefert mit eigenem Header `Authorization` und erlaubtem Senden ein
// Ergebnis; ohne Erlaubnis oder ohne den Header ERRORED_DOCUMENT_REQUEST.
// spec: INTEG-132
// acceptance: independent
#[tokio::test]
async fn a_basic_auth_page_needs_an_own_authorization_header_and_the_setting() {
    for (own, send) in [(true, true), (true, false), (false, true)] {
        let lab = Lab::new();
        let headers = if own {
            vec![header("Authorization", AUTHORIZATION, None)]
        } else {
            Vec::new()
        };
        let mut cfg = lab.config(headers);
        cfg.api.psi.send_headers = send;
        let file = lab
            .collect(cfg, MemorySecretStore::new(), &[(PROTECTED, true)], None)
            .await;
        let calls = lab.calls();
        assert!(!calls.is_empty());
        for (_, path, headers) in &calls {
            let want = if own && send {
                map(&[("authorization", AUTHORIZATION)])
            } else {
                BTreeMap::new()
            };
            assert_eq!(headers, &want, "eigener Header {own}, an {send}");
            assert!(!path.as_ref().is_some_and(|p| p.exists()), "{path:?}");
        }
        if own && send {
            assert_eq!(
                text(&file, PROTECTED, "PSI Status").as_deref(),
                Some("Success")
            );
            // Das Ersatzprogramm meldet 0,97.
            assert_eq!(score(&file), Some(97.0));
        } else {
            assert_refused(&file);
        }
    }
}

// Regel 6: Zugangsdaten aus einem Anmeldeprofil gehen auch mit eingeschalteter Einstellung nicht an Lighthouse.
// spec: INTEG-132
// acceptance: independent
#[tokio::test]
async fn stored_login_credentials_never_reach_lighthouse() {
    let lab = Lab::new();
    let mut cfg = lab.config(Vec::new());
    cfg.auth.basic = vec![BasicAuth {
        prefix: PROTECTED.into(),
        username: "pruefer".into(),
        secret_ref: "basic-geschuetzt".into(),
    }];
    let secrets = MemorySecretStore::new();
    secrets.set("basic-geschuetzt", "geheim-4711");
    let file = lab.collect(cfg, secrets, &[(PROTECTED, true)], None).await;
    assert!(!lab.calls().is_empty());
    // Je Lauf eine Zeile mit allen Aufrufparametern und dem Inhalt der Header-Datei.
    let log = std::fs::read_to_string(lab.dir.path().join("runs.log")).unwrap();
    let encoded = AUTHORIZATION.trim_start_matches("Basic ");
    for word in ["pruefer", "geheim-4711", encoded, "uthorization"] {
        assert!(!log.contains(word), "{word}: {log}");
    }
    assert_refused(&file);
}
