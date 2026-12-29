//! Unabhängige Abnahmetests zu EV-03: Schlüssel, Geheimnisse, Bestätigungen, Stand der Uploads und Zuordnungsregeln (CLOUD-001, CLOUD-010,
//! CLOUD-011, CLOUD-012, CLOUD-013, CLOUD-017). Erwartungen aus `docs/spec/12-evnxt.md`.
// acceptance: independent

mod acceptance_ev03_support;
use acceptance_ev03_support::*;

use std::collections::BTreeSet;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use os_fetch::{MemorySecretStore, SecretError, SecretStore};
use os_integrations::evnxt::rules::{
    candidates, has_sensitive_params, host_matches, inspect, is_private_address, read_secrets,
    required_confirmations,
};
use os_integrations::evnxt::{
    openable_report, Confirmation, Control, EvnxtConnection, EvnxtError, EvnxtKey, HaltReason,
    SendError, SendOutcome, Standing, WatchEnd,
};
use os_integrations::ApiCtx;
use os_model::evnxt::{UploadState, Website};
use os_model::{BasicAuth, CrawlConfig, HeaderEntry};
use os_store::share::KnownSecret;
use serde_json::json;
use url::Url;

// ---------------------------------------------------------------------------------------------------------------
// Protokoll aller Meldungen dieses Testprogramms

struct Recorder(Mutex<String>);

struct Fields<'a>(&'a mut String);

impl tracing::field::Visit for Fields<'_> {
    fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
        self.0.push_str(&format!("{}={value:?} ", field.name()));
    }
}

struct Handle(Arc<Recorder>);

impl tracing::Subscriber for Handle {
    fn enabled(&self, _: &tracing::Metadata<'_>) -> bool {
        true
    }
    fn new_span(&self, span: &tracing::span::Attributes<'_>) -> tracing::span::Id {
        span.record(&mut Fields(&mut self.0 .0.lock().unwrap()));
        tracing::span::Id::from_u64(1)
    }
    fn record(&self, _: &tracing::span::Id, values: &tracing::span::Record<'_>) {
        values.record(&mut Fields(&mut self.0 .0.lock().unwrap()));
    }
    fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}
    fn event(&self, event: &tracing::Event<'_>) {
        let mut log = self.0 .0.lock().unwrap();
        log.push_str(event.metadata().target());
        log.push(' ');
        event.record(&mut Fields(&mut log));
        log.push('\n');
    }
    fn enter(&self, _: &tracing::span::Id) {}
    fn exit(&self, _: &tracing::span::Id) {}
}

fn recorder() -> Arc<Recorder> {
    static LOG: OnceLock<Arc<Recorder>> = OnceLock::new();
    LOG.get_or_init(|| {
        let log = Arc::new(Recorder(Mutex::default()));
        tracing::subscriber::set_global_default(Handle(log.clone())).unwrap();
        log
    })
    .clone()
}

/// Weder eine Datei des Rechners noch Verlauf, Meldungen oder Protokoll enthalten einen Schlüssel.
fn assert_key_nowhere(w: &World, texts: &[String]) {
    let keys = [KEY, KEY_NEW, KEY_OTHER];
    for file in files(w.dir.path()) {
        let bytes = std::fs::read(&file).unwrap();
        for key in keys {
            assert!(
                !bytes.windows(key.len()).any(|x| x == key.as_bytes()),
                "Schlüssel in {}",
                file.display()
            );
        }
    }
    let journal = format!("{:?}", w.evnxt.journal().for_crawl(&w.crawl_id).unwrap());
    let log = recorder().0.lock().unwrap().clone();
    for text in texts.iter().chain([&journal, &log]) {
        for key in keys {
            assert!(!text.contains(key), "Schlüssel in: {text}");
        }
    }
}

fn describe<T: std::fmt::Debug>(result: &Result<T, SendError>) -> Vec<String> {
    match result {
        Ok(v) => vec![format!("{v:?}")],
        Err(e) => vec![format!("{e:?}"), e.to_string(), e.code().to_string()],
    }
}

// spec: CLOUD-001
// spec: CLOUD-012
// acceptance: independent
// Der Dienst wiederholt den Schlüssel in jeder Fehlermeldung, im Kontonamen und in Feldern: Er erscheint in keiner Datei, keinem
// Fehler, keinem Verlauf und keinem Protokoll.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_key_appears_nowhere_even_if_the_service_echoes_it() {
    recorder();
    let echo = |status, code: &'static str| {
        Act::Fail(
            status,
            code,
            json!({"hinweis": format!("Bearer {KEY}"), "upload_id": KEY, "report_url": format!("https://evnxt.de/?k={KEY}")}),
            vec![],
        )
    };
    for ep in [Ep::Account, Ep::Announce, Ep::Part, Ep::Complete] {
        for (status, code) in [
            (401, "unauthenticated"),
            (403, KEY),
            (422, "validation_failed"),
            (422, KEY),
            (409, "already_exists"),
            (413, "too_large"),
            (503, "temporarily_unavailable"),
        ] {
            let w = World::new().await;
            w.server.book().account_name = format!("Konto {KEY}");
            w.server.fault_on(ep, 1, echo(status, code));
            let (control, log) = watching(|_| false);
            let result = w.send_order(w.order(), &control).await;
            let mut texts = describe(&result);
            texts.push(format!("{log:?} {control:?} {:?}", w.connect(KEY)));
            assert_key_nowhere(&w, &texts);
        }
    }
    // Meldung und Adresse eines gescheiterten Uploads.
    let w = World::new().await;
    w.send().await.unwrap();
    w.server.book().uploads[0].report_url = Some(format!("https://evnxt.de/a?key={KEY}"));
    w.clock.advance(Duration::from_secs(60));
    within(w.evnxt.poll(&w.connect(KEY), ACCOUNT))
        .await
        .unwrap();
    assert_key_nowhere(&w, &[]);
}

// spec: CLOUD-012
// acceptance: independent
// Angehalten, fortgesetzt, verworfen: Der Schlüssel steht auch dann in keiner Datei.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_key_is_not_part_of_the_journal() {
    recorder();
    let w = World::new().await;
    w.halted().await;
    assert_key_nowhere(&w, &[]);
    let result = within(
        w.evnxt
            .resume(&w.connect(KEY_NEW), w.resume_order(), &Control::default()),
    )
    .await;
    assert_key_nowhere(&w, &describe(&result));
    w.assert_delivered_once();
}

// spec: CLOUD-001
// spec: CLOUD-012
// acceptance: independent
// Keine Weiterleitung wird befolgt, gleich an welcher Stelle, mit welchem Status und wohin: Der fremde Host sieht keine Verbindung.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn redirects_never_carry_the_key_away() {
    recorder();
    for ep in [
        Ep::Account,
        Ep::Announce,
        Ep::Part,
        Ep::Complete,
        Ep::Status,
        Ep::Abort,
    ] {
        for status in [301, 302, 303, 307, 308] {
            let trap = Trap::start().await;
            let w = World::new().await;
            for target in [
                format!("http://{}/api/v1/account", trap.address),
                format!("http://localhost:{}/", trap.address.port()),
                "/api/v1/umgeleitet".to_string(),
            ] {
                w.server.fault_on(ep, 1, Act::Redirect(status, target));
            }
            let what = format!("{ep:?}, {status}");
            let connection = w.connect(KEY);
            match ep {
                Ep::Status => {
                    w.send().await.unwrap();
                    for _ in 0..3 {
                        w.clock.advance(Duration::from_secs(60));
                        let _ = within(w.evnxt.poll(&connection, ACCOUNT)).await;
                    }
                    assert!(w.server.count(Ep::Status) > 0, "{what}");
                }
                Ep::Abort => {
                    w.halted().await;
                    let _ =
                        within(w.evnxt.discard(Some(&connection), &w.crawl_id, Some(SITE))).await;
                    assert!(w.server.count(Ep::Abort) > 0, "{what}");
                }
                _ => {
                    for _ in 0..3 {
                        let mut order = w.order();
                        order.max_halt = Some(Duration::ZERO);
                        let result = w.send_order(order, &Control::default()).await;
                        assert!(result.is_err(), "{what}: {result:?}");
                        assert_key_nowhere(&w, &describe(&result));
                    }
                    assert_eq!(w.server.completed().len(), 0, "{what}");
                }
            }
            assert_eq!(trap.count(), 0, "{what}: fremder Host erreicht");
            assert_eq!(
                w.server.count(Ep::Other),
                0,
                "{what}: Weiterleitung befolgt"
            );
        }
    }
}

// spec: CLOUD-001
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn unencrypted_foreign_addresses_are_refused() {
    let ctx = || ApiCtx {
        cfg: CrawlConfig::default(),
        secrets: Arc::new(MemorySecretStore::new()),
        network: Default::default(),
        allow_api_override: true,
        quota_ledger: None,
    };
    for base in [
        "http://evnxt.de",
        "http://192.168.0.5:8080",
        "http://127.0.0.1.evil.test",
        "http://localhost.evil.test",
        "ftp://127.0.0.1",
        "http://0.0.0.0",
    ] {
        let result = EvnxtConnection::with_base(&ctx(), EvnxtKey::new(KEY).unwrap(), base);
        assert!(
            matches!(result, Err(EvnxtError::InvalidAddress)),
            "{base}: {result:?}"
        );
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Geheimnisse im Crawl: Es fließt nichts

async fn refused_before_announcing(
    recipe: Recipe,
    secrets: Vec<KnownSecret>,
    value: &str,
) -> String {
    let w = World::with(recipe).await;
    let mut order = w.order();
    order.secrets = secrets;
    order.confirmed = BTreeSet::from([Confirmation::Login, Confirmation::SiteCookies]);
    let result = w.send_order(order, &Control::default()).await;
    let error = result.unwrap_err();
    assert!(matches!(error, SendError::Copy(_)), "{error:?}");
    assert_eq!(w.server.count(Ep::Announce), 0);
    assert_eq!(w.server.count(Ep::Part), 0);
    w.assert_no_leftovers();
    let message = error.to_string();
    assert!(!message.contains(value) && !format!("{error:?}").contains(value));
    message
}

fn with_source(html: &str) -> Recipe {
    Recipe {
        sql: format!("UPDATE page_html SET body=CAST('{html}' AS BLOB) WHERE url_id=1;"),
        ..Recipe::default()
    }
}

// spec: CLOUD-011
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_known_secret_in_the_source_stops_the_upload() {
    let message = refused_before_announcing(
        with_source("<p>kennwort-4711</p>"),
        vec![KnownSecret::new("Search Console", "kennwort-4711")],
        "kennwort-4711",
    )
    .await;
    assert!(message.contains("page_html"), "{message}");

    // Der evnxt-Schlüssel und eigene Request-Header werden ohne Zutun gesucht.
    refused_before_announcing(with_source(&format!("<p>{KEY}</p>")), vec![], KEY).await;
    let mut recipe = with_source("<p>kopfwert-4711-abcdef</p>");
    recipe.config.http.headers = vec![HeaderEntry {
        name: "X-Zugang".into(),
        value: "kopfwert-4711-abcdef".into(),
        host: None,
    }];
    refused_before_announcing(recipe, vec![], "kopfwert-4711-abcdef").await;

    // Sechsstellig: zufällig möglich, wird nicht gesucht.
    let w = World::with(with_source("<p>471100</p>")).await;
    let mut order = w.order();
    order.secrets = vec![KnownSecret::new("Test", "471100")];
    w.send_order(order, &Control::default()).await.unwrap();
}

// spec: CLOUD-011
// acceptance: independent
// Zugangsdaten in Antwort-Headern und robots.txt verhindern das Senden nicht; der Dienst empfängt sie aber nie.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn credentials_served_by_the_site_never_reach_the_service() {
    let w = World::with(Recipe {
        sql: "INSERT INTO http_headers VALUES
                (1,'response',5,'Location','https://nutzerxy:kennwort77@example.org/x'),
                (1,'response',6,'Link','<HTTPS://nutzerxy:kennwort77@example.org/y>; rel=canonical');
              INSERT INTO robots_files VALUES ('https://example.org','https://example.org/robots.txt','ok',200,1,
                '# kontakt@example.org' || char(10) || 'Sitemap: https://nutzerxy:kennwort77@example.org/s.xml',NULL,
                '2026-12-01T10:00:01.000Z');"
            .into(),
        ..Recipe::default()
    })
    .await;
    w.send().await.unwrap();
    w.assert_delivered_once();
    let file = w.server.completed()[0].file();
    let received = os_store::read_api::decode_page_body("zstd", &file, 1 << 30).unwrap();
    let has = |needle: &str| {
        received
            .windows(needle.len())
            .any(|x| x == needle.as_bytes())
    };
    assert!(!has("nutzerxy") && !has("kennwort77"));
    assert!(has("https://<entfernt>@example.org/x"));
    assert!(has("# kontakt@example.org"));
}

// spec: CLOUD-011
// acceptance: independent
// Harmloser eigener Header (`X-Env: staging1`): Hinweis mit eigener Bestätigung; ohne Bedienung gilt er als Nein.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_harmless_own_header_asks_before_sending() {
    let recipe = || {
        let mut recipe = with_source("<p>staging1</p>");
        recipe.config.http.headers = vec![HeaderEntry {
            name: "X-Env".into(),
            value: "staging1".into(),
            host: None,
        }];
        recipe
    };
    // Ohne Bedienung, auch wenn andere Bestätigungen vorliegen: nichts angemeldet, aufgeräumt.
    let w = World::with(recipe()).await;
    let mut order = w.order();
    order.confirmed = BTreeSet::from([Confirmation::Login, Confirmation::PrivateAddress]);
    let result = w.send_order(order, &Control::default()).await;
    assert!(
        matches!(result, Err(SendError::ConfirmationMissing(_))),
        "{result:?}"
    );
    assert_eq!(w.server.count(Ep::Announce), 0);
    w.assert_no_leftovers();

    for answer in [false, true] {
        let w = World::with(recipe()).await;
        let mut order = w.order();
        order.ask_about_cookies = true;
        let cell: Arc<OnceLock<Control>> = Arc::default();
        let control = Control::new({
            let cell = cell.clone();
            move |status| {
                if !status.question.is_empty() {
                    let named = status.question.iter().any(|f| f.table == "page_html");
                    cell.get().unwrap().answer(answer && named);
                }
            }
        });
        cell.set(control.clone()).unwrap();
        let result = w.send_order(order, &control).await;
        assert_eq!(result.is_ok(), answer, "{result:?}");
        assert_eq!(w.server.count(Ep::Announce), usize::from(answer));
        w.assert_no_leftovers();
    }
}

// spec: CLOUD-011
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn credentials_in_an_address_stop_the_upload() {
    let message = refused_before_announcing(
        Recipe {
            sql: "INSERT INTO links(source_id,target_raw,link_type,position,follow,link_origin)
                  VALUES (1,'https://nutzer:geheimwort@example.org/','Hyperlink',0,1,'HTML');"
                .into(),
            ..Recipe::default()
        },
        vec![],
        "geheimwort",
    )
    .await;
    assert!(
        message.contains("links") && message.contains('1'),
        "{message}"
    );
}

// spec: CLOUD-011
// acceptance: independent
// Folgt der Crawl einer Weiterleitung auf eine Adresse mit Zugangsdaten, nennt die Verweigerung die weiterleitende Seite.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_redirect_to_credentials_is_refused_with_its_source() {
    let message = refused_before_announcing(
        Recipe {
            sql: "UPDATE urls SET status_code=301, redirect_type='http',
                    redirect_url='https://nutzer:geheimwort@example.org/ziel' WHERE id=2;
                  INSERT INTO urls(id,url,address,origin,is_internal,state,discovered_via,folder_depth,url_length)
                    VALUES (3,'https://nutzer:geheimwort@example.org/ziel','https://nutzer:geheimwort@example.org/ziel',
                            'https://example.org',1,'done','redirect',0,42);"
                .into(),
            ..Recipe::default()
        },
        vec![],
        "geheimwort",
    )
    .await;
    assert!(
        message.contains("https://example.org/b"),
        "die weiterleitende Seite fehlt: {message}"
    );
}

// spec: CLOUD-011
// acceptance: independent
// Gesperrter Schlüsselbund: Die Meldung nennt die Integration; ein fehlender Eintrag ist kein Fehler.
#[test]
fn an_unreadable_keychain_entry_names_the_integration() {
    struct Locked;
    impl SecretStore for Locked {
        fn get(&self, _: &str) -> Option<String> {
            None
        }
        fn try_get(&self, id: &str) -> Result<Option<String>, SecretError> {
            match id {
                "majestic" => Err(SecretError::new("gesperrt")),
                _ => Ok(None),
            }
        }
    }
    let error =
        read_secrets(&Locked, &[("Ahrefs", "ahrefs"), ("Majestic", "majestic")]).unwrap_err();
    assert!(error.to_string().contains("Majestic"), "{error}");
    assert!(read_secrets(&Locked, &[("Ahrefs", "ahrefs")])
        .unwrap()
        .is_empty());
}

// ---------------------------------------------------------------------------------------------------------------
// Eigene Bestätigungen (CLOUD-010, CLOUD-011)

// spec: CLOUD-010
// acceptance: independent
// Anmeldung und private Adresse verlangen bei jedem Senden eine eigene Bestätigung.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn login_and_private_address_need_their_own_confirmation_every_time() {
    let mut config = CrawlConfig::default();
    config.auth.basic = vec![BasicAuth {
        prefix: "https://example.org/".into(),
        username: "nutzer".into(),
        secret_ref: "ref".into(),
    }];
    let login = Recipe {
        config,
        ..Recipe::default()
    };
    let private = Recipe {
        start_url: "http://127.0.0.1:8080/".into(),
        ..Recipe::default()
    };
    for (recipe, domain, needed, other) in [
        (
            login,
            "example.org",
            Confirmation::Login,
            Confirmation::PrivateAddress,
        ),
        (
            private,
            "127.0.0.1",
            Confirmation::PrivateAddress,
            Confirmation::Login,
        ),
    ] {
        let w = World::with(recipe).await;
        w.server.book().sites[0].domain = domain.into();
        for confirmed in [
            BTreeSet::new(),
            BTreeSet::from([other, Confirmation::SiteCookies]),
        ] {
            let mut order = w.order();
            order.confirmed = confirmed;
            let result = w.send_order(order, &Control::default()).await;
            let Err(SendError::ConfirmationMissing(missing)) = &result else {
                panic!("{result:?}")
            };
            assert_eq!(missing[..], [needed]);
        }
        assert_eq!(w.server.count(Ep::Announce) + w.server.count(Ep::Part), 0);
        assert_eq!(w.builds.load(Ordering::SeqCst), 0);
        let mut order = w.order();
        order.confirmed = BTreeSet::from([needed]);
        w.send_order(order, &Control::default()).await.unwrap();
        // Die Bestätigung wird nicht gemerkt.
        let again = w.send().await;
        assert!(
            matches!(again, Err(SendError::ConfirmationMissing(_))),
            "{again:?}"
        );
    }
}

fn with_cookie(config: CrawlConfig) -> Recipe {
    Recipe {
        config,
        sql: "INSERT INTO cookies(url_id,position,origin,name,value,secure,http_only,raw)
                VALUES (1,0,'response','sid','a1b2c3d4e5f6a7b8c9d0e1f2a3b4c5d6',0,0,'x');
              UPDATE page_html SET body=CAST('<i>a1b2c3d4e5f6a7b8c9d0e1f2a3b4c5d6</i>' AS BLOB) WHERE url_id=1;"
            .into(),
        ..Recipe::default()
    }
}

// spec: CLOUD-011
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_site_cookie_in_the_source_is_never_sent_unasked() {
    // Ohne Rückfrage: abgelehnt, nichts gesendet, aufgeräumt.
    let w = World::with(with_cookie(CrawlConfig::default())).await;
    let result = w.send().await;
    assert!(
        matches!(&result, Err(SendError::ConfirmationMissing(c)) if c[..] == [Confirmation::SiteCookies]),
        "{result:?}"
    );
    assert_eq!(w.server.count(Ep::Announce), 0);
    w.assert_no_leftovers();

    // Mit Rückfrage: Die Antwort entscheidet.
    for answer in [false, true] {
        let w = World::with(with_cookie(CrawlConfig::default())).await;
        let mut order = w.order();
        order.ask_about_cookies = true;
        let cell: Arc<OnceLock<Control>> = Arc::default();
        let control = Control::new({
            let cell = cell.clone();
            move |status| {
                if !status.question.is_empty() {
                    assert!(status.question.iter().any(|f| f.table == "page_html"));
                    cell.get().unwrap().answer(answer);
                }
            }
        });
        cell.set(control.clone()).unwrap();
        let result = w.send_order(order, &control).await;
        assert_eq!(result.is_ok(), answer, "{result:?}");
        assert_eq!(w.server.count(Ep::Announce), usize::from(answer));
        w.assert_no_leftovers();
    }

    // Mit Anmeldung hilft auch die Bestätigung nicht.
    let mut config = CrawlConfig::default();
    config.auth.profile_refs = vec!["kunde".into()];
    let message = refused_before_announcing(
        with_cookie(config),
        vec![],
        "a1b2c3d4e5f6a7b8c9d0e1f2a3b4c5d6",
    )
    .await;
    assert!(message.contains("page_html"), "{message}");
}

// ---------------------------------------------------------------------------------------------------------------
// Stand gesendeter Uploads (CLOUD-013)

// spec: CLOUD-013
// acceptance: independent
// Wechsel ohne Neustart, mindestens 30 s zwischen zwei Abfragen, ein unbekannter Zustand wird weiter abgefragt, nach dem Endzustand
// ist Schluss.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_sent_upload_is_polled_until_it_is_final() {
    let w = World::new().await;
    w.send().await.unwrap();
    let script = ["received", "processing", "ganz_neuer_zustand", "ready"];
    w.server.book().script = script.iter().map(|s| s.to_string()).collect();
    let connection = w.connect(KEY);
    let seen = Mutex::new(Vec::new());
    let end = within(
        w.evnxt
            .watch(&connection, ACCOUNT, &Control::default(), |changed| {
                assert_eq!(changed, [w.crawl_id]);
                let history = w.evnxt.journal().history().unwrap();
                seen.lock()
                    .unwrap()
                    .push(Standing::of(&history[0].current, None));
            }),
    )
    .await
    .unwrap();
    assert_eq!(end, WatchEnd::Idle);
    let seen = seen.into_inner().unwrap();
    assert_eq!(seen.last(), Some(&Standing::Ready));
    assert!(seen[..seen.len() - 1]
        .iter()
        .all(|s| [Standing::Processing, Standing::Transferred].contains(s)));
    let at: Vec<Duration> = w.server.seen(Ep::Status).iter().map(|r| r.at).collect();
    assert_eq!(at.len(), 4);
    for pair in at.windows(2) {
        assert!(pair[1] - pair[0] >= Duration::from_secs(30), "{at:?}");
    }
    w.clock.advance(Duration::from_secs(3600));
    let report = within(w.reopen().poll(&connection, ACCOUNT)).await.unwrap();
    assert_eq!(report.open, 0);
    assert_eq!(w.server.count(Ep::Status), 4, "Endzustand");
    w.server.assert_contract();
}

// spec: CLOUD-013
// acceptance: independent
// 30 s gelten auch über einen Neustart; 401 beendet die Abfrage; fremde Konten werden nicht abgefragt.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn polling_respects_restart_revocation_and_account() {
    let w = World::new().await;
    w.send().await.unwrap();
    let connection = w.connect(KEY);
    w.clock.advance(Duration::from_secs(31));
    within(w.evnxt.poll(&connection, ACCOUNT)).await.unwrap();
    assert_eq!(w.server.count(Ep::Status), 1);
    w.clock.advance(Duration::from_secs(5));
    within(w.reopen().poll(&connection, ACCOUNT)).await.unwrap();
    assert_eq!(
        w.server.count(Ep::Status),
        1,
        "5 s nach der letzten Abfrage"
    );

    w.clock.advance(Duration::from_secs(600));
    let start = w.server.total();
    within(w.evnxt.poll(&w.connect(KEY_OTHER), OTHER_ACCOUNT))
        .await
        .unwrap();
    assert!(w.server.book().requests[start..]
        .iter()
        .all(|r| r.ep == Ep::Account));

    w.server.revoke(KEY);
    let end = within(
        w.evnxt
            .watch(&connection, ACCOUNT, &Control::default(), |_| {}),
    )
    .await
    .unwrap();
    assert_eq!(end, WatchEnd::Halted(HaltReason::KeyInvalid));
    assert_eq!(w.server.count(Ep::Status), 2, "genau ein Versuch");
}

// spec: CLOUD-013
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_removed_upload_is_shown_as_gone_without_error() {
    let w = World::new().await;
    let outcome = w.send().await.unwrap();
    assert!(matches!(outcome, SendOutcome::Sent(_)));
    w.server.book().uploads[0].removed = true;
    w.clock.advance(Duration::from_secs(60));
    within(w.evnxt.poll(&w.connect(KEY), ACCOUNT))
        .await
        .unwrap();
    let history = w.reopen().journal().history().unwrap();
    assert_eq!(Standing::of(&history[0].current, None), Standing::Gone);

    // Ein abgeschalteter Dienst antwortet überall mit 404; das ist nicht „Upload unbekannt“.
    let w = World::new().await;
    w.send().await.unwrap();
    w.server.fault(
        1000,
        Act::Fail(404, "not_found", json!({}), vec![]),
        |_, _| true,
    );
    w.clock.advance(Duration::from_secs(60));
    let _ = within(w.evnxt.poll(&w.connect(KEY), ACCOUNT)).await;
    let history = w.evnxt.journal().history().unwrap();
    assert_eq!(history[0].current.state, Some(UploadState::Received));
    assert!(!history[0].current.gone);
}

// spec: CLOUD-013
// acceptance: independent
#[test]
fn only_addresses_of_the_service_are_opened() {
    let service = Url::parse("https://evnxt.de").unwrap();
    for (address, ok) in [
        ("https://evnxt.de/auswertung/1", true),
        ("https://app.evnxt.de/auswertung/1", true),
        ("https://EVNXT.de/x", true),
        ("http://evnxt.de/auswertung/1", false),
        ("https://evnxt.example.test/", false),
        ("https://evnxt.de.example.test/", false),
        ("https://notevnxt.de/", false),
        ("https://nutzer@evnxt.de/", false),
        ("https://nutzer:pw@evnxt.de/", false),
        ("https://evnxt.de@evil.test/", false),
        ("https://evil.test\\@evnxt.de/", false),
        ("javascript:alert(1)", false),
        ("file:///etc/passwd", false),
        ("", false),
    ] {
        assert_eq!(
            openable_report(address, &service).is_some(),
            ok,
            "{address}"
        );
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Regeln vor dem Senden (CLOUD-010)

// spec: CLOUD-010
// acceptance: independent
#[test]
fn hosts_match_at_the_label_boundary() {
    for (start, domain, ok) in [
        ("https://example.org/", "example.org", true),
        ("https://www.example.org/", "example.org", true),
        ("https://example.org/", "www.example.org", true),
        ("https://shop.example.org/", "example.org", true),
        ("https://SHOP.Example.org:8443/a", "example.org", true),
        ("https://notexample.org/", "example.org", false),
        ("https://example.org/", "shop.example.org", false),
        ("https://example.org.evil.test/", "example.org", false),
        ("https://example.org@evil.test/", "example.org", false),
        ("https://evil.test/example.org", "example.org", false),
        ("https://bücher.example/", "xn--bcher-kva.example", true),
        ("https://xn--bcher-kva.example/", "bücher.example", true),
        ("https://www.bücher.example/", "BÜCHER.example", true),
        ("https://example.org/", "", false),
    ] {
        assert_eq!(host_matches(start, domain), ok, "{start} zu {domain}");
    }
}

// spec: CLOUD-010
// acceptance: independent
#[test]
fn the_longest_matching_domain_is_preselected() {
    let site = |id: &str, domain: &str, allowed: bool| -> Website {
        serde_json::from_value(json!({"id": id, "domain": domain, "uploads_allowed": allowed}))
            .unwrap()
    };
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("a.ospider");
    write_crawl(
        &file,
        &Recipe {
            start_url: "https://shop.example.org/".into(),
            bulk: 10,
            ..Recipe::default()
        },
    );
    let facts = inspect(&file, &SimClock::new()).unwrap().facts;
    let sites = [
        site("a", "example.org", true),
        site("b", "notexample.org", true),
        site("c", "shop.example.org", true),
        site("d", "andere.de", true),
    ];
    let found = candidates(&facts, &sites);
    let ids: BTreeSet<&str> = found.matching.iter().map(|w| w.id.as_str()).collect();
    assert_eq!(ids, BTreeSet::from(["a", "c"]));
    assert_eq!(found.matching[found.preselected.unwrap()].id, "c");
    // Gesperrt: sichtbar, aber nicht vorausgewählt.
    let found = candidates(
        &facts,
        &[
            site("a", "example.org", true),
            site("c", "shop.example.org", false),
        ],
    );
    assert_eq!(found.matching.len(), 2);
    assert_eq!(found.matching[found.preselected.unwrap()].id, "a");
    let none = candidates(&facts, &[site("d", "andere.de", true)]);
    assert!(none.matching.is_empty() && none.preselected.is_none());
}

// spec: CLOUD-010
// acceptance: independent
#[test]
fn private_addresses_and_sensitive_parameters_are_recognised() {
    for (url, private) in [
        ("http://127.0.0.1/", true),
        ("http://127.8.8.8/", true),
        ("http://localhost:3000/", true),
        ("http://[::1]/", true),
        ("http://10.1.2.3/", true),
        ("http://172.16.0.1/", true),
        ("http://172.31.255.255/", true),
        ("http://192.168.178.1/", true),
        ("http://[fd00::1]/", true),
        ("http://intranet/", true),
        ("http://nas.local/", true),
        ("http://wiki.firma.internal/", true),
        ("http://site.TEST/", true),
        ("https://example.org/", false),
        ("https://172.32.0.1/", false),
        ("https://local.example.org/", false),
        ("https://test.de/", false),
        ("https://internal.de/", false),
    ] {
        assert_eq!(is_private_address(url), private, "{url}");
    }
    for name in [
        "key",
        "api_key",
        "token",
        "access_token",
        "password",
        "secret",
    ] {
        assert!(has_sensitive_params(&format!(
            "https://example.org/?a=1&{name}=x"
        )));
    }
    for url in [
        "https://example.org/?seite=2",
        "https://example.org/token",
        "https://example.org/?monkey=1",
    ] {
        assert!(!has_sensitive_params(url), "{url}");
    }

    // Die Zahl der Adressen steht in den Angaben; der Hinweis verlangt keine Bestätigung.
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("a.ospider");
    write_crawl(
        &file,
        &Recipe {
            bulk: 10,
            sql: "INSERT INTO urls(id,url,address,origin,is_internal,state,discovered_via,folder_depth,url_length)
                    VALUES (3,'https://karten.example/?key=1','x','x',0,'done','link',0,1),
                           (4,'https://karten.example/?b=1&token=2','x','x',0,'done','link',0,1),
                           (5,'https://karten.example/?b=1','x','x',0,'done','link',0,1);"
                .into(),
            ..Recipe::default()
        },
    );
    let facts = inspect(&file, &SimClock::new()).unwrap().facts;
    assert_eq!(facts.sensitive_urls, 2);
    assert!(required_confirmations(&facts).is_empty());
}
