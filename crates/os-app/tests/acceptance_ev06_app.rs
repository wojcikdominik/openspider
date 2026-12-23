//! Unabhängige Abnahme EV-06, App-Kern: Konto, Einwilligung und Sendedialog (12-evnxt.md CLOUD-001 bis CLOUD-003, CLOUD-010,
//! CLOUD-017), gegen den evnxt-Mock und eine Fixture-Site.
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

mod acceptance_ev06_support;

use std::time::{Duration, Instant};

use acceptance_ev06_support::*;
use os_model::config::HeaderEntry;
use os_testsite::mocks::evnxt::*;
use serde_json::{json, Value};

// spec: CLOUD-002
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn without_an_account_no_request_leaves_for_evnxt() {
    let (site, service, home) = (site().await, Service::start().await, Home::new());
    home.save_default(&config(&site, true));
    let ui = home.start(&service);
    let status = ui.call("evnxt.status", Value::Null).await;
    assert_eq!(status["state"], "disconnected");
    assert!(status["account"].is_null() && status["error"].is_null());

    let (id, _) = ui.crawl(spider(START)).await;
    ui.operation("analysis.start", json!({"steps": null})).await;
    let out = home.path().join("csv");
    ui.operation(
        "export.multi",
        json!({"items": [{"kind": "tab", "name": "Internal:All"}], "format": "csv", "dir": out, "singleWorkbook": false, "skipEmpty": false}),
    )
    .await;
    assert!(!files(&out).is_empty(), "Export geschrieben");
    ui.call("crawls.list", json!({"show": "all"})).await;
    assert!(ui.uploads(&id).await.is_empty());
    ui.call("mcp.status", Value::Null).await;
    ui.time.advance(Duration::from_secs(3600)).await;
    ui.quit().await;

    assert_eq!(service.mock.requests().len(), 0, "0 Anfragen an evnxt");
    assert!(
        !home.crawls().join(".evnxt").exists(),
        "ohne Konto entstehen keine Daten zu evnxt"
    );
}

// spec: CLOUD-002
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_unreachable_service_is_silent_until_the_user_acts() {
    let (service, home) = (Service::start().await, Home::new());
    let ui = home.start(&service);
    ui.connect(KEY_GOOD).await;
    ui.quit().await;

    service.mock.set_scenario(Scenario::ServiceOff);
    let ui = home.start(&service);
    tokio::time::sleep(Duration::from_millis(500)).await;
    let status = ui.call("evnxt.status", Value::Null).await;
    assert_ne!(status["state"], "error", "{status}");
    assert!(status["error"].is_null(), "{status}");
    assert!(
        !ui.events.text().contains("err-evnxt"),
        "keine Meldung beim Start"
    );

    let _ = ui.try_call("evnxt.refresh", Value::Null).await;
    let status = ui.call("evnxt.status", Value::Null).await;
    assert_eq!(status["state"], "error", "nach der Aktion: {status}");
    assert!(
        status["account"].is_object(),
        "das Konto bleibt verbunden, die Einstiege bleiben sichtbar"
    );
}

// spec: CLOUD-001
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn connecting_sends_exactly_one_request_and_never_returns_the_key() {
    let (service, home) = (Service::start().await, Home::new());
    let ui = home.start(&service);
    let status = ui.connect(KEY_GOOD).await;
    assert_eq!(service.mock.requests().len(), 1);
    assert_eq!(service.count(Endpoint::Account), 1);
    assert_eq!(status["state"], "connected");
    assert_eq!(status["account"]["name"], "Muster GmbH");
    assert_eq!(
        status["account"]["scopes"],
        json!(["crawl:read", "crawl:write"])
    );
    assert!(!status.to_string().contains(KEY_GOOD));
    // Nach einem Neustart besteht die Verbindung weiter (Schlüssel gemerkt).
    ui.quit().await;
    let ui = home.start(&service);
    until("Verbindung nach dem Neustart", || {
        !ui.app.config().home.as_os_str().is_empty()
    })
    .await;
    let t = Instant::now();
    loop {
        let s = ui.call("evnxt.status", Value::Null).await;
        if s["account"]["name"] == "Muster GmbH" {
            break;
        }
        assert!(t.elapsed() < WAIT, "{s}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

// spec: CLOUD-001
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_key_that_is_not_remembered_is_gone_after_a_restart() {
    let (service, home) = (Service::start().await, Home::new());
    let ui = home.start(&service);
    let s = ui
        .call("evnxt.connect", json!({"key": KEY_GOOD, "remember": false}))
        .await;
    assert_eq!(s["sessionOnly"], true);
    ui.quit().await;
    let before = service.mock.requests().len();
    let ui = home.start(&service);
    tokio::time::sleep(Duration::from_millis(400)).await;
    let s = ui.call("evnxt.status", Value::Null).await;
    assert!(s["account"].is_null(), "{s}");
    assert_eq!(service.mock.requests().len(), before);
}

// spec: CLOUD-001
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_rejected_key_shows_code_and_message_and_an_echoed_key_stays_hidden() {
    let (service, home) = (Service::start().await, Home::new());
    let ui = home.start(&service);
    let _ = ui
        .try_call("evnxt.connect", json!({ "key": KEY_BAD }))
        .await;
    let s = ui.call("evnxt.status", Value::Null).await;
    assert_eq!(s["state"], "error");
    assert_eq!(s["error"]["args"]["status"], 401, "{s}");
    assert_eq!(s["error"]["args"]["code"], "unauthenticated", "{s}");
    assert!(s["account"].is_null());

    service.mock.set_scenario(Scenario::EchoKey);
    let answer = ui
        .try_call("evnxt.connect", json!({ "key": KEY_GOOD }))
        .await;
    let s = ui.call("evnxt.status", Value::Null).await;
    ui.app.flush_tick();
    for (place, text) in [
        ("Antwort", format!("{answer:?}")),
        ("Status", s.to_string()),
        ("Ereignisse", ui.events.text()),
    ] {
        assert!(!text.contains(KEY_GOOD), "Schlüssel in: {place}");
    }
    ui.quit().await;
    assert_eq!(containing(home.path(), KEY_GOOD), Vec::<String>::new());
}

// spec: CLOUD-001
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_malformed_connect_call_does_not_quote_the_key() {
    let (service, home) = (Service::start().await, Home::new());
    let ui = home.start(&service);
    for args in [
        json!({"key": [KEY_GOOD]}),
        json!(KEY_GOOD),
        json!({"key": KEY_GOOD, "remember": "ja"}),
        json!({"key": format!("{KEY_GOOD}\n{KEY_GOOD}")}),
    ] {
        let e = ui.try_call("evnxt.connect", args).await.unwrap_err();
        assert!(!format!("{e:?}").contains(KEY_GOOD));
    }
    assert_eq!(service.mock.requests().len(), 0);
}

// spec: CLOUD-001
// spec: CLOUD-010
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_read_only_key_cannot_send() {
    let (site, service, home) = (site().await, Service::start().await, Home::new());
    home.save_default(&config(&site, true));
    let ui = home.start(&service);
    let s = ui.connect(KEY_READONLY).await;
    assert_eq!(s["account"]["canSend"], false);
    ui.agree().await;
    let (id, _) = ui.crawl(spider(START)).await;
    let p = ui.prepare(&id).await;
    assert_eq!(p["account"]["canSend"], false);
    let direct = ui
        .try_call(
            "evnxt.send",
            Ui::send_args(&id, ACCOUNT_READONLY, SITE_EXAMPLE),
        )
        .await;
    let e = match direct {
        Err(e) => serde_json::to_value(e).unwrap(),
        Ok(_) => ui.send_ended(&id).await["error"].clone(),
    };
    assert_eq!(e["args"]["code"], "insufficient_scope", "{e}");
    assert_eq!(service.writes(), 0);
    assert!(home.packages().is_empty(), "keine Datei erzeugt");
}

// spec: CLOUD-003
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn quota_is_shown_as_reported_and_fetched_again() {
    let r = ready().await;
    let quota = |p: &Value| p["websites"][0]["website"]["quota"].clone();
    let p = r.ui.prepare(&r.crawl).await;
    assert_eq!(quota(&p)["used"], 3);
    assert_eq!(quota(&p)["limit"], 100);
    assert_eq!(quota(&p)["unit"], "uploads_per_month");
    // Beim nächsten Öffnen gilt die neue Antwort des Dienstes.
    r.service.mock.edit_account(ACCOUNT_GOOD, |a| {
        a.websites[0].quota.as_mut().unwrap().used = 41;
    });
    let accounts = r.service.count(Endpoint::Account);
    let p = r.ui.prepare(&r.crawl).await;
    assert_eq!(quota(&p)["used"], 41);
    assert_eq!(r.service.count(Endpoint::Account), accounts + 1);
    // Nach einem Upload zeigt das Konto den neuen Verbrauch, ohne dass jemand aktualisiert.
    r.ui.call(
        "evnxt.send",
        Ui::send_args(&r.crawl, ACCOUNT_GOOD, SITE_EXAMPLE),
    )
    .await;
    assert_eq!(r.ui.send_ended(&r.crawl).await["state"], "sent");
    let t = Instant::now();
    loop {
        let s = r.ui.call("evnxt.status", Value::Null).await;
        if s["websites"][0]["quota"]["used"] == 42 {
            break;
        }
        assert!(t.elapsed() < WAIT, "Kontingent nach dem Upload: {s}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    // Nichts davon überlebt die Sitzung.
    r.ui.quit().await;
    r.service.mock.set_scenario(Scenario::Hang);
    let ui = r.home.start(&r.service);
    let s = ui.call("evnxt.status", Value::Null).await;
    assert!(s["websites"].is_null(), "{s}");
}

// spec: CLOUD-017
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn nothing_is_sent_without_consent_and_withdrawing_asks_again() {
    let r = ready().await;
    r.ui.call("evnxt.consentWithdraw", Value::Null).await;
    let p = r.ui.prepare(&r.crawl).await;
    assert_eq!(p["consentGranted"], false);
    let args = Ui::send_args(&r.crawl, ACCOUNT_GOOD, SITE_EXAMPLE);
    let failed = match r.ui.try_call("evnxt.send", args.clone()).await {
        Err(e) => code(&e),
        Ok(_) => r.ui.send_ended(&r.crawl).await["error"]["args"]["code"]
            .as_str()
            .unwrap()
            .to_string(),
    };
    assert_eq!(failed, "consent_missing");
    assert_eq!(r.service.writes(), 0, "keine Anmeldung, keine Crawl-Daten");
    assert!(r.home.packages().is_empty());

    r.ui.agree().await;
    assert_eq!(r.ui.prepare(&r.crawl).await["consentGranted"], true);
    r.ui.call("evnxt.send", args).await;
    assert_eq!(r.ui.send_ended(&r.crawl).await["state"], "sent");
    // Auch nach einem gelungenen Upload fragt ein Zurücknehmen erneut.
    r.ui.call("evnxt.consentWithdraw", Value::Null).await;
    assert_eq!(r.ui.prepare(&r.crawl).await["consentGranted"], false);
}

// spec: CLOUD-017
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn consent_counts_for_one_account_and_one_version_of_the_list() {
    let r = ready().await;
    let c = r.ui.call("evnxt.consentStatus", Value::Null).await;
    assert_eq!(c["granted"], true);
    // Zustimmung zu einer Übersicht, die der Nutzer so nicht (mehr) sieht, zählt nicht.
    let version = c["contentVersion"].as_u64().unwrap();
    r.ui.call("evnxt.consentWithdraw", Value::Null).await;
    for args in [
        json!({"accountId": ACCOUNT_GOOD, "contentVersion": version + 1}),
        json!({"accountId": ACCOUNT_GOOD, "contentVersion": version - 1}),
        json!({"accountId": ACCOUNT_OTHER, "contentVersion": version}),
    ] {
        let _ = r.ui.try_call("evnxt.consentGrant", args.clone()).await;
        let c = r.ui.call("evnxt.consentStatus", Value::Null).await;
        assert_eq!(c["granted"], false, "nach {args}");
    }
    r.ui.agree().await;
    // Anderes Konto: neue Frage. Zurück im ersten Konto gilt dessen Zustimmung.
    r.ui.connect(KEY_OTHER).await;
    let c = r.ui.call("evnxt.consentStatus", Value::Null).await;
    assert_eq!(
        (&c["accountId"], &c["granted"]),
        (&json!("19"), &json!(false))
    );
    r.ui.connect(KEY_GOOD).await;
    let c = r.ui.call("evnxt.consentStatus", Value::Null).await;
    assert_eq!(c["granted"], true);
    // Eine Zustimmung zu einer älteren Inhaltsliste gilt nach einem Update nicht mehr.
    r.ui.quit().await;
    let mut changed = 0;
    for f in files(&r.home.crawls().join(".evnxt")) {
        let Ok(text) = std::fs::read_to_string(&f) else {
            continue;
        };
        if let Ok(mut v) = serde_json::from_str::<Value>(&text) {
            if v["accounts"][ACCOUNT_GOOD]["version"].is_u64() {
                v["accounts"][ACCOUNT_GOOD]["version"] = json!(version - 1);
                std::fs::write(&f, v.to_string()).unwrap();
                changed += 1;
            }
        }
    }
    assert_eq!(changed, 1, "Ablage der Einwilligung gefunden");
    let ui = r.home.start(&r.service);
    let t = Instant::now();
    let c = loop {
        let c = ui.call("evnxt.consentStatus", Value::Null).await;
        if c["accountId"] == ACCOUNT_GOOD {
            break c;
        }
        assert!(t.elapsed() < WAIT);
        tokio::time::sleep(Duration::from_millis(50)).await;
    };
    assert_eq!(c["granted"], false, "neue Fassung fragt erneut");
}

// spec: CLOUD-017
// spec: CLOUD-011
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_overview_names_every_kind_of_the_allow_list() {
    let r = ready().await;
    let c = r.ui.call("evnxt.consentStatus", Value::Null).await;
    let mut kinds: Vec<&str> = c["dataKinds"]
        .as_array()
        .unwrap()
        .iter()
        .map(|k| k.as_str().unwrap())
        .collect();
    kinds.sort_unstable();
    // Positivliste aus CLOUD-011, nach Datenart.
    assert_eq!(
        kinds,
        [
            "canonicals",
            "configuration",
            "crawlFacts",
            "links",
            "pageSource",
            "pages",
            "responseHeaders",
            "robotsFiles",
            "sitemaps"
        ]
    );
}

// spec: CLOUD-010
// spec: CLOUD-018
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn every_crawl_that_cannot_be_sent_says_why() {
    let r = ready().await;
    r.ui.call("crawl.clear", Value::Null).await;
    let write = |key: &str, value: &str| {
        let f = os_store::CrawlFile::open(&r.file, os_store::OpenMode::ReadWrite).unwrap();
        f.set_meta(key, value).unwrap();
    };
    for (state, reason) in [
        ("Paused", "paused"),
        ("Incomplete", "incomplete"),
        ("Failed", "failed"),
    ] {
        write("state", state);
        let p = r.ui.prepare(&r.crawl).await;
        assert_eq!(p["notSendable"], reason, "{p}");
        let args = Ui::send_args(&r.crawl, ACCOUNT_GOOD, SITE_EXAMPLE);
        match r.ui.try_call("evnxt.send", args).await {
            Err(_) => {}
            Ok(_) => assert_eq!(r.ui.send_ended(&r.crawl).await["state"], "failed"),
        }
    }
    write("state", "Completed");
    assert!(r.ui.prepare(&r.crawl).await["notSendable"].is_null());

    // Erkennungstabelle aus CLOUD-018 und der Listen-Crawl.
    for (html, headers, reason, restart) in [
        (false, false, "sourceNotStored", true),
        (false, true, "sourceNotStored", true),
        (true, false, "headersNotStored", true),
    ] {
        let mut c = config(&r.site, false);
        c.extraction.store_html = html;
        c.extraction.http_headers = headers;
        r.home.save_default(&c);
        r.ui.try_call("crawl.clear", Value::Null).await.ok();
        let (id, _) = r.ui.crawl(spider(START)).await;
        let p = r.ui.prepare(&id).await;
        assert_eq!(p["notSendable"], reason, "HTML {html}, Header {headers}");
        assert_eq!(p["offersRestart"], restart);
    }
    r.home.save_default(&config(&r.site, true));
    r.ui.try_call("crawl.clear", Value::Null).await.ok();
    let (id, _) = r
        .ui
        .crawl(json!({"source": {"kind": "list", "items": [START], "label": "Liste"}, "scope": "domain"}))
        .await;
    let p = r.ui.prepare(&id).await;
    assert_eq!(p["notSendable"], "listMode");
    assert_eq!(r.service.writes(), 0);
    assert!(r.home.packages().is_empty(), "keine Kopie gebaut");
}

// spec: CLOUD-010
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_running_and_a_paused_crawl_are_not_sendable() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("index.html"),
        "<html><title>Start</title><a href=\"/warte\">warte</a></html>",
    )
    .unwrap();
    std::fs::write(
        dir.path().join("scenario.toml"),
        "[[route]]\npath = \"/warte\"\nhang = true\n",
    )
    .unwrap();
    let (site, service, home) = (
        site_in(dir.path().to_path_buf()).await,
        Service::start().await,
        Home::new(),
    );
    home.save_default(&config(&site, true));
    let ui = home.start(&service);
    ui.connect(KEY_GOOD).await;
    ui.agree().await;
    let id = ui.start_crawl(spider(START)).await;
    until("Seite wird abgerufen", || {
        site.count("example.org", "/warte") > 0
    })
    .await;
    let p = ui.prepare(&id).await;
    assert_eq!(p["notSendable"], "running", "{p}");
    assert_eq!(service.writes(), 0);
}

// spec: CLOUD-010
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_crawl_that_hit_a_limit_is_sendable_with_a_note() {
    let (site, service, home) = (site().await, Service::start().await, Home::new());
    let mut c = config(&site, true);
    c.limits.max_urls = 3;
    home.save_default(&c);
    let ui = home.start(&service);
    ui.connect(KEY_GOOD).await;
    ui.agree().await;
    let (id, file) = ui.crawl(spider(START)).await;
    assert_ne!(manifest(&file, "completeness").as_deref(), Some("complete"));
    let p = ui.prepare(&id).await;
    assert_eq!(p["incomplete"], true, "{p}");
    assert!(p["notSendable"].is_null());
    ui.call("evnxt.send", Ui::send_args(&id, ACCOUNT_GOOD, SITE_EXAMPLE))
        .await;
    assert_eq!(ui.send_ended(&id).await["state"], "sent");
}

// spec: CLOUD-018
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_crawl_without_any_html_page_offers_no_restart() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("scenario.toml"),
        "[[route]]\npath = \"/heft.pdf\"\ncontent_type = \"application/pdf\"\nbody = \"%PDF-1.4\"\n",
    )
    .unwrap();
    let (site, service, home) = (
        site_in(dir.path().to_path_buf()).await,
        Service::start().await,
        Home::new(),
    );
    home.save_default(&config(&site, true));
    let ui = home.start(&service);
    ui.connect(KEY_GOOD).await;
    let (id, _) = ui.crawl(spider("http://example.org/heft.pdf")).await;
    let p = ui.prepare(&id).await;
    assert_eq!(p["notSendable"], "noHtmlPages", "{p}");
    assert_eq!(p["offersRestart"], false);
}

// spec: CLOUD-010
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn only_matching_websites_are_offered_and_the_longest_domain_is_chosen() {
    let r = ready_for("http://shop.example.org/").await;
    let ids = |p: &Value| -> Vec<String> {
        p["websites"]
            .as_array()
            .unwrap()
            .iter()
            .map(|w| w["website"]["id"].as_str().unwrap().to_string())
            .collect()
    };
    let p = r.ui.prepare(&r.crawl).await;
    assert_eq!(ids(&p), [SITE_SHOP, SITE_EXAMPLE]);
    assert_eq!(p["preselected"], SITE_SHOP);
    // Nicht freigeschaltet: sichtbar, aber nicht wählbar.
    r.service.mock.edit_account(ACCOUNT_GOOD, |a| {
        a.websites
            .iter_mut()
            .find(|w| w.id == SITE_SHOP)
            .unwrap()
            .uploads_allowed = false;
    });
    let p = r.ui.prepare(&r.crawl).await;
    assert!(ids(&p).contains(&SITE_SHOP.to_string()));
    let locked = &p["websites"]
        .as_array()
        .unwrap()
        .iter()
        .find(|w| w["website"]["id"] == SITE_SHOP)
        .unwrap()["website"];
    assert_eq!(locked["uploadsAllowed"], false);

    // Keine passt: leer, bis die Website in evnxt angelegt ist.
    let saved = r.service.mock.account(ACCOUNT_GOOD).websites;
    r.service
        .mock
        .edit_account(ACCOUNT_GOOD, |a| a.websites.clear());
    let p = r.ui.prepare(&r.crawl).await;
    assert!(ids(&p).is_empty() && p["preselected"].is_null());
    r.ui.call("evnxt.openService", Value::Null).await;
    assert_eq!(r.ui.browser.opened().len(), 1, "Verweis auf evnxt");
    r.service
        .mock
        .edit_account(ACCOUNT_GOOD, |a| a.websites = saved);
    assert_eq!(ids(&r.ui.prepare(&r.crawl).await).len(), 2);
    assert_eq!(r.service.writes(), 0);
}

/// Sendet ohne die verlangte Bestätigung und prüft, dass nichts hinausgeht; dann mit ihr.
async fn needs(ui: &Ui, service: &Service, crawl: &str, website: &str, confirmation: &str) {
    let p = ui.prepare(crawl).await;
    assert_eq!(p["confirmations"], json!([confirmation]), "{p}");
    let mut args = Ui::send_args(crawl, ACCOUNT_GOOD, website);
    let failed = match ui.try_call("evnxt.send", args.clone()).await {
        Err(e) => code(&e),
        Ok(_) => ui.send_ended(crawl).await["error"]["args"]["code"].to_string(),
    };
    assert!(failed.contains("confirmation_missing"), "{failed}");
    assert_eq!(service.writes(), 0, "ohne Bestätigung nichts übertragen");
    args["confirmed"] = json!([confirmation]);
    ui.call("evnxt.send", args).await;
    let s = ui.send_ended(crawl).await;
    assert_eq!(s["state"], "sent", "{s}");
    // „bei jedem Senden“: Die Bestätigung gilt nicht weiter.
    assert_eq!(
        ui.prepare(crawl).await["confirmations"],
        json!([confirmation])
    );
}

// spec: CLOUD-010
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_private_start_address_needs_its_own_confirmation() {
    let site = site().await;
    let r_start = site.url("/");
    let (service, home) = (Service::start().await, Home::new());
    home.save_default(&config(&site, true));
    let ui = home.start(&service);
    ui.connect(KEY_GOOD).await;
    ui.agree().await;
    let (id, _) = ui.crawl(spider(&r_start)).await;
    needs(&ui, &service, &id, SITE_LOOPBACK, "privateAddress").await;
}

// spec: CLOUD-010
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_crawl_with_login_needs_its_own_confirmation() {
    let (site, service, home) = (site().await, Service::start().await, Home::new());
    home.secrets
        .set("basic/ev06", "Kennwort-das-nirgends-steht");
    let mut c = config(&site, true);
    c.auth.basic.push(os_model::config::BasicAuth {
        prefix: "http://example.org/intern/".into(),
        username: "nutzer".into(),
        secret_ref: "basic/ev06".into(),
    });
    home.save_default(&c);
    let ui = home.start(&service);
    ui.connect(KEY_GOOD).await;
    ui.agree().await;
    let (id, _) = ui.crawl(spider(START)).await;
    needs(&ui, &service, &id, SITE_EXAMPLE, "login").await;
}

const COOKIE: &str = "a1B2c3D4e5F6a7B8c9D0e1F2a3B4c5D6";

/// Site, die einen Cookie-Wert und den Wert eines eigenen Headers in den Quelltext schreibt.
fn echo_site() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("scenario.toml"),
        format!(
            "[[route]]\npath = \"/\"\ncontent_type = \"text/html\"\nset_cookie = \"visitor={COOKIE}\"\nbody = \"<html><title>x</title><p>{COOKIE}</p><p>staging1</p></html>\"\n"
        ),
    )
    .unwrap();
    dir
}

// spec: CLOUD-010
// spec: CLOUD-011
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn cookie_and_own_header_values_in_the_source_ask_before_anything_is_sent() {
    let dir = echo_site();
    for (own_header, kind) in [(false, "siteCookie"), (true, "ownHeader")] {
        let (site, service, home) = (
            site_in(dir.path().to_path_buf()).await,
            Service::start().await,
            Home::new(),
        );
        let mut c = config(&site, true);
        // Cookies der Website stehen nur mit diesem Schalter im Original (Tabelle `cookies`).
        c.extraction.cookies = true;
        if own_header {
            c.http.headers.push(HeaderEntry {
                name: "X-Env".into(),
                value: "staging1".into(),
                host: None,
            });
        }
        home.save_default(&c);
        let ui = home.start(&service);
        ui.connect(KEY_GOOD).await;
        ui.agree().await;
        let (id, _) = ui.crawl(spider(START)).await;
        let args = Ui::send_args(&id, ACCOUNT_GOOD, SITE_EXAMPLE);
        for send in [false, true] {
            ui.call("evnxt.send", args.clone()).await;
            let s = ui
                .send_until(&id, "Rückfrage", |s| {
                    s["question"].as_array().is_some_and(|q| !q.is_empty())
                        || s["state"] != "running"
                })
                .await;
            let question = s["question"].to_string();
            assert!(question.contains(kind), "{s}");
            assert!(question.contains("page_html"), "nennt die Fundstelle: {s}");
            for value in [COOKIE, "staging1"] {
                assert!(!s.to_string().contains(value), "nie der Wert");
            }
            assert_eq!(service.writes(), 0, "vor der Antwort geht nichts hinaus");
            ui.call("evnxt.answer", json!({"crawlId": id, "send": send}))
                .await;
            let s = ui.send_ended(&id).await;
            assert_eq!(s["state"], if send { "sent" } else { "cancelled" }, "{s}");
            until("Kopie entfernt", || home.packages().is_empty()).await;
        }
        assert_eq!(service.mock.uploads().len(), 1);
    }
}

// spec: CLOUD-010
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_used_up_quota_stops_before_a_copy_is_built() {
    let r = ready().await;
    r.service.mock.edit_account(ACCOUNT_GOOD, |a| {
        for w in &mut a.websites {
            w.quota.as_mut().unwrap().used = 100;
        }
    });
    let p = r.ui.prepare(&r.crawl).await;
    assert_eq!(p["websites"][0]["quotaBlocked"], true);
    assert!(p["websites"][0]["website"]["quota"]["renewsAt"].is_string());
    let args = Ui::send_args(&r.crawl, ACCOUNT_GOOD, SITE_EXAMPLE);
    let e = match r.ui.try_call("evnxt.send", args.clone()).await {
        Err(e) => serde_json::to_value(e).unwrap(),
        Ok(_) => r.ui.send_ended(&r.crawl).await["error"].clone(),
    };
    assert_eq!(e["args"]["code"], "quota_exhausted");
    assert!(e["args"]["renewsAt"].is_string(), "{e}");
    assert_eq!(r.service.writes(), 0);
    // Erst bei der Anmeldung verbraucht: dieselbe Meldung.
    r.service.mock.edit_account(ACCOUNT_GOOD, |a| {
        for w in &mut a.websites {
            w.quota.as_mut().unwrap().used = 3;
        }
    });
    r.service.mock.set_scenario(Scenario::QuotaExhausted);
    r.ui.call("evnxt.send", args).await;
    let s = r.ui.send_ended(&r.crawl).await;
    assert_eq!(s["error"]["args"]["code"], "quota_exhausted", "{s}");
    assert!(s["error"]["args"]["renewsAt"].is_string(), "{s}");
    assert_eq!(r.service.mock.crawl_bytes(), 0);
    until("keine Zwischendatei", || r.home.packages().is_empty()).await;
}

// spec: CLOUD-010
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_copy_above_the_size_limit_is_never_announced() {
    let r = ready().await;
    r.service.mock.set_limits(500, 100);
    let p = r.ui.prepare(&r.crawl).await;
    assert_eq!(p["maxBytes"], 500);
    assert!(
        p["estimatedBytes"].as_u64().unwrap() > 500,
        "Warnung möglich"
    );
    r.ui.call(
        "evnxt.send",
        Ui::send_args(&r.crawl, ACCOUNT_GOOD, SITE_EXAMPLE),
    )
    .await;
    let s = r.ui.send_ended(&r.crawl).await;
    let args = &s["error"]["args"];
    assert_eq!(args["code"], "too_large", "{s}");
    assert_eq!(args["limit"], 500);
    assert!(args["size"].as_u64().unwrap() > 500);
    assert_eq!(r.service.writes(), 0);
    until("keine Zwischendatei", || r.home.packages().is_empty()).await;
}

// spec: CLOUD-010
// spec: CLOUD-013
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn sending_uploads_one_file_for_the_chosen_website_and_leaves_the_crawl_alone() {
    let r = ready().await;
    r.ui.call("crawl.clear", Value::Null).await;
    // CLOUD-010 verlangt Byte-Gleichheit. Die gerade geschlossene Datei beschreibt die App noch im Hintergrund, eine nie
    // geöffnete Kopie nicht: Jede Änderung daran käme vom Senden.
    let (crawl, original) = r.ui.untouched_copy(&r.crawl).await;
    let before = std::fs::read(&original).unwrap();
    r.ui.call(
        "evnxt.send",
        Ui::send_args(&crawl, ACCOUNT_GOOD, SITE_EXAMPLE),
    )
    .await;
    let s = r.ui.send_ended(&crawl).await;
    assert_eq!(s["state"], "sent", "{s}");
    let uploads = r.service.mock.uploads();
    assert_eq!(uploads.len(), 1);
    let u = &uploads[0];
    assert_eq!(u.website, SITE_EXAMPLE);
    let file = u.file();
    assert_eq!(u.request["size_bytes"], file.len() as u64);
    assert_eq!(u.request["sha256"], sha256_hex([file.as_slice()]));
    assert_eq!(std::fs::read(&original).unwrap(), before, "byte-gleich");
    let shown = r.ui.uploads(&crawl).await;
    assert_eq!(shown.len(), 1);
    assert_eq!(shown[0]["standing"], "transferred");
    assert_eq!(shown[0]["accountName"], "Muster GmbH");
    assert_eq!(shown[0]["websiteDomain"], "example.org");
    assert!(shown[0]["sentAt"].is_string());
}

// spec: CLOUD-001
// spec: CLOUD-012
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_key_appears_nowhere_after_connecting_sending_and_disconnecting() {
    let r = ready().await;
    r.service.mock.set_limits(2_000_000_000, 4_096);
    r.ui.call(
        "evnxt.send",
        Ui::send_args(&r.crawl, ACCOUNT_GOOD, SITE_EXAMPLE),
    )
    .await;
    assert_eq!(r.ui.send_ended(&r.crawl).await["state"], "sent");
    let mut answers = String::new();
    for cmd in [
        "evnxt.status",
        "evnxt.sends",
        "evnxt.uploads",
        "evnxt.consentStatus",
        "settings.get",
        "diag.debugInfo",
    ] {
        answers += &r.ui.call(cmd, Value::Null).await.to_string();
    }
    let bundle = r.home.path().join("diagnose.zip");
    r.ui.operation("diag.bundle", json!({ "dest": bundle }))
        .await;
    assert!(bundle.is_file());
    r.ui.app.flush_tick();
    assert!(r.ui.events.count() > 0);
    assert!(!answers.contains(KEY_GOOD), "Antworten der Befehle");
    assert!(!r.ui.events.text().contains(KEY_GOOD), "Ereignisse");
    assert_eq!(containing(r.home.path(), KEY_GOOD), Vec::<String>::new());

    use os_fetch::SecretStore;
    assert_eq!(r.home.secrets.get("evnxt").as_deref(), Some(KEY_GOOD));
    r.ui.call("evnxt.disconnect", Value::Null).await;
    assert_eq!(r.home.secrets.get("evnxt"), None, "aus dem Schlüsselbund");
    r.ui.quit().await;
    assert_eq!(containing(r.home.path(), KEY_GOOD), Vec::<String>::new());
}
