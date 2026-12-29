// acceptance: independent
//! Unabhängige Abnahmetests S1a (OUT-275, AGENT-020): Prüfregel am geschützten Abruf und „gleiches
//! Verhalten“ von geschütztem und normalem Abruf.
//!
//! Erwartungen nur aus `docs/spec/06-output-ops.md`, OUT-275 („Prüfregel“, „Gesperrte Adressen“, Positivliste,
//! Klärungen 1 und 4, „Testfixture“, Akzeptanzkriterien „Schreibweisen im Crawl“, „Port-Grenze“,
//! „Weiterleitung …“, „Namensauflösung wechselt …“, „Eine Antwort … mit einer öffentlichen und einer privaten
//! Adresse“, „Gleiches Verhalten“).
//!
//! Netz: Alle Hostnamen liegen unter `.test` und werden ausschließlich über die Testschnittstelle
//! (`TestNetwork`) oder Host-Auflösungsregeln auf Loopback gelegt. Öffentliche Adressen werden nie
//! abgerufen. Als „privat“ für einen Wechsel der Auflösung dient `127.0.0.2` (Loopback, nicht als öffentlich
//! eingestuft), damit auch ein fehlerhafter Stand nicht ins Netz verbindet.

#[path = "http_support.rs"]
mod support;

use std::net::IpAddr;
use std::sync::Arc;
use std::time::Duration;

use os_fetch::guard::{
    AllowList, GuardRule, PrivateTargets, ProtectedFetcher, TargetProtection, TestNetwork,
};
use os_fetch::{
    BasicAuthEntry, Fetch, FetchConfig, FetchOutcome, FetchResult, HttpFetcher, MemorySecretStore,
};
use os_model::{CrawlConfig, ManualClock, NoResponseReason, ProxyMode, Timestamp};
use os_testsite::TestSite;
use support::{page_request, response, MiniServer, Reply, Request};
use url::Url;

const BLOCKED_STATUS: &str = "Blocked (private target)";

// ---------------------------------------------------------------------------------------------
// Hilfen
// ---------------------------------------------------------------------------------------------

/// Fixture-Server (eigenes Szenario im temporären Verzeichnis, keine Datei unter `tests/fixtures`).
struct Fixture {
    _dir: tempfile::TempDir,
    site: TestSite,
}

impl Fixture {
    async fn start() -> Self {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("scenario.toml"),
            r#"
[[route]]
path = "/"
content_type = "text/html; charset=utf-8"
body = "<!doctype html><html><head><title>S1a</title></head><body>s1a fixture</body></html>"
[route.headers]
X-S1a = "eins"
Cache-Control = "no-store"

[[route]]
path = "/redirect"
status = 301
location = "/"

[[route]]
path = "/missing"
status = 404
body = "nicht da"

[[route]]
path = "/hsts"
body = "HSTS"
[route.headers]
Strict-Transport-Security = "max-age=600"
"#,
        )
        .unwrap();
        let site = TestSite::start_dir(dir.path(), 0).await.unwrap();
        Fixture { _dir: dir, site }
    }

    fn port(&self) -> u16 {
        self.site.port()
    }

    fn url(&self, scheme: &str, host: &str, path: &str) -> String {
        format!("{scheme}://{host}:{}{path}", self.port())
    }
}

fn loopback() -> IpAddr {
    "127.0.0.1".parse().unwrap()
}

fn ip(text: &str) -> IpAddr {
    text.parse().unwrap()
}

fn manual_clock() -> Arc<ManualClock> {
    Arc::new(ManualClock::new(Timestamp::UNIX_EPOCH))
}

/// Abrufkonfiguration ohne Proxy (Testrechner-Umgebung soll nicht hineinwirken).
fn base_config(clock: Arc<ManualClock>) -> FetchConfig {
    let mut cfg =
        FetchConfig::from_crawl_config(&CrawlConfig::default(), &MemorySecretStore::new(), clock)
            .unwrap();
    cfg.network.proxy.mode = ProxyMode::None;
    cfg.response_timeout = Duration::from_secs(5);
    cfg
}

fn guarded_with(
    cfg: FetchConfig,
    mode: PrivateTargets,
    allow: &[String],
    net: &TestNetwork,
) -> ProtectedFetcher {
    let rule = GuardRule::new(mode).with_allow_list(AllowList::parse(allow).unwrap());
    ProtectedFetcher::with_test_network(HttpFetcher::new(cfg).unwrap(), rule, net.clone()).unwrap()
}

fn guarded(mode: PrivateTargets, allow: &[String], net: &TestNetwork) -> ProtectedFetcher {
    guarded_with(base_config(manual_clock()), mode, allow, net)
}

async fn fetch(f: &dyn FetchDyn, url: &str) -> FetchResult {
    f.get(Url::parse(url).unwrap()).await
}

type BoxedFetch<'a> = std::pin::Pin<Box<dyn std::future::Future<Output = FetchResult> + 'a>>;

/// Kleine Hülle, damit `HttpFetcher` und `ProtectedFetcher` gleich aufgerufen werden.
trait FetchDyn {
    fn get(&self, url: Url) -> BoxedFetch<'_>;
}

impl<F: Fetch> FetchDyn for F {
    fn get(&self, url: Url) -> BoxedFetch<'_> {
        Box::pin(self.fetch(page_request(url)))
    }
}

fn is_blocked_result(r: &FetchResult) -> bool {
    matches!(
        &r.outcome,
        FetchOutcome::NoResponse { reason, .. }
            if *reason == NoResponseReason::BlockedPrivateTarget
                && reason.status_text() == BLOCKED_STATUS
    )
}

fn describe(r: &FetchResult) -> String {
    match &r.outcome {
        FetchOutcome::Response(resp) => format!("Antwort {}", resp.status),
        FetchOutcome::NoResponse { reason, detail, .. } => {
            format!("keine Antwort {reason:?} ({detail})")
        }
    }
}

fn status(r: &FetchResult) -> Option<u16> {
    match &r.outcome {
        FetchOutcome::Response(resp) => Some(resp.status),
        FetchOutcome::NoResponse { .. } => None,
    }
}

fn body(r: &FetchResult) -> Vec<u8> {
    match &r.outcome {
        FetchOutcome::Response(resp) => resp.body.to_vec(),
        FetchOutcome::NoResponse { .. } => Vec::new(),
    }
}

fn no_response_reason(r: &FetchResult) -> Option<NoResponseReason> {
    match &r.outcome {
        FetchOutcome::NoResponse { reason, .. } => Some(*reason),
        FetchOutcome::Response(_) => None,
    }
}

/// Vergleichbares Abbild eines Ergebnisses (ohne `Date`, das sich mit der Wanduhr ändern kann).
fn snapshot(r: &FetchResult) -> String {
    match &r.outcome {
        FetchOutcome::Response(resp) => {
            let headers: Vec<_> = resp
                .headers
                .iter()
                .filter(|(n, _)| !n.eq_ignore_ascii_case("date"))
                .collect();
            let request_headers: Vec<_> = resp
                .request_headers
                .iter()
                .filter(|(n, _)| !n.eq_ignore_ascii_case("date"))
                .collect();
            format!(
                "url={} status={} reason={:?} text={} version={} headers={headers:?} \
                 request_headers={request_headers:?} body={:?} size={} content_length={:?} \
                 truncated={} md5={} synthetic={:?} set_cookies={:?} decode_error={:?}",
                r.url,
                resp.status,
                resp.reason_phrase,
                resp.status_text,
                resp.http_version,
                String::from_utf8_lossy(&resp.body),
                resp.size_bytes,
                resp.content_length,
                resp.truncated,
                resp.md5_hex,
                resp.synthetic,
                resp.set_cookies,
                resp.decode_error,
            )
        }
        FetchOutcome::NoResponse { reason, .. } => format!("url={} no_response={reason:?}", r.url),
    }
}

// ---------------------------------------------------------------------------------------------
// Prüfregel
// ---------------------------------------------------------------------------------------------

// spec: OUT-275
// spec: AGENT-020
#[tokio::test]
async fn unlisted_hostname_resolving_to_loopback_is_blocked_without_connection() {
    let fx = Fixture::start().await;
    let net = TestNetwork::new();
    net.answer("fremd.s1a.test", [loopback()]);
    let f = guarded(PrivateTargets::Block, &[], &net);
    let url = fx.url("http", "fremd.s1a.test", "/");

    let denial = f.target_denial(&Url::parse(&url).unwrap()).await;
    assert!(
        denial.as_ref().is_some_and(is_blocked_result),
        "target_denial: erwartet „{BLOCKED_STATUS}“, erhalten {:?}",
        denial.as_ref().map(describe)
    );
    let r = fetch(&f, &url).await;
    assert!(
        is_blocked_result(&r),
        "erwartet „{BLOCKED_STATUS}“, erhalten {}",
        describe(&r)
    );
    assert_eq!(net.connection_attempts(), 0, "Verbindungsversuche");
    assert_eq!(fx.site.connections(), 0, "Verbindungen am Fixture-Server");
    assert!(fx.site.requests().is_empty(), "Requests am Fixture-Server");
}

// spec: OUT-275
#[tokio::test]
async fn listed_hostname_resolving_to_loopback_reaches_the_fixture() {
    // „Ein gelisteter Hostname darf auf Loopback und private Netze auflösen.“ Port-Grenze: Eintrag mit Port.
    let fx = Fixture::start().await;
    let port = fx.port();
    let cases: [(&str, &str, &str); 5] = [
        // (Eintrag ohne Port-Teil, Host der URL, Host in der Testauflösung)
        ("eigen.s1a.test", "eigen.s1a.test", "eigen.s1a.test"),
        // „EIGEN.test:<port> trifft“
        ("EIGEN.s1a.test", "eigen.s1a.test", "eigen.s1a.test"),
        ("eigen.s1a.test", "EIGEN.S1A.TEST", "eigen.s1a.test"),
        // IDN: Unicode-Eintrag, Punycode-URL und umgekehrt
        (
            "bücher.s1a.test",
            "xn--bcher-kva.s1a.test",
            "xn--bcher-kva.s1a.test",
        ),
        (
            "xn--bcher-kva.s1a.test",
            "bücher.s1a.test",
            "xn--bcher-kva.s1a.test",
        ),
    ];
    let mut wrong = Vec::new();
    for (entry, url_host, dns_host) in cases {
        let net = TestNetwork::new();
        net.answer(dns_host, [loopback()]);
        let f = guarded(PrivateTargets::Block, &[format!("{entry}:{port}")], &net);
        let r = fetch(&f, &fx.url("http", url_host, "/")).await;
        if status(&r) != Some(200) || !String::from_utf8_lossy(&body(&r)).contains("s1a fixture") {
            wrong.push(format!(
                "Eintrag {entry}:{port}, URL-Host {url_host}: erwartet Fixture-Antwort 200, erhalten {}",
                describe(&r)
            ));
        }
        if net.connection_attempts() == 0 {
            wrong.push(format!(
                "Eintrag {entry}:{port}: Antwort ohne gezählten Verbindungsversuch"
            ));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

// spec: OUT-275
#[tokio::test]
async fn trailing_dot_in_url_hostname_matches_listed_entry() {
    // Klärung 4: „Ein Punkt am Ende eines Hostnamens wird vor dem Vergleich entfernt.“
    let fx = Fixture::start().await;
    let port = fx.port();
    let net = TestNetwork::new();
    net.answer("eigen.s1a.test", [loopback()]);
    let f = guarded(
        PrivateTargets::Block,
        &[format!("eigen.s1a.test:{port}")],
        &net,
    );
    let r = fetch(&f, &fx.url("http", "eigen.s1a.test.", "/")).await;
    assert_eq!(status(&r), Some(200), "{}", describe(&r));

    let net2 = TestNetwork::new();
    net2.answer("eigen.s1a.test", [loopback()]);
    let f2 = guarded(
        PrivateTargets::Block,
        &[format!("eigen.s1a.test.:{port}")],
        &net2,
    );
    let r2 = fetch(&f2, &fx.url("http", "eigen.s1a.test", "/")).await;
    assert_eq!(status(&r2), Some(200), "{}", describe(&r2));
}

// spec: OUT-275
#[tokio::test]
async fn port_limit_and_subdomains_of_listed_hostnames_are_blocked() {
    // Kriterium „Port-Grenze“: Eintrag ohne Port → http://eigen.test:<port>/ abgelehnt (0 Requests);
    // mit eigen.test:<port> → http://eigen.test:<port2>/ abgelehnt; sub.eigen.test:<port> trifft nicht.
    let fx = Fixture::start().await;
    let port = fx.port();
    let port2 = fx.site.port2();
    let cases: [(String, String, &str); 3] = [
        (
            "eigen.s1a.test".to_string(),
            fx.url("http", "eigen.s1a.test", "/"),
            "eigen.s1a.test",
        ),
        (
            format!("eigen.s1a.test:{port}"),
            format!("http://eigen.s1a.test:{port2}/"),
            "eigen.s1a.test",
        ),
        (
            format!("eigen.s1a.test:{port}"),
            fx.url("http", "sub.eigen.s1a.test", "/"),
            "sub.eigen.s1a.test",
        ),
    ];
    let mut wrong = Vec::new();
    for (entry, url, dns_host) in cases {
        let net = TestNetwork::new();
        net.answer(dns_host, [loopback()]);
        let f = guarded(PrivateTargets::Block, std::slice::from_ref(&entry), &net);
        let r = fetch(&f, &url).await;
        if !is_blocked_result(&r) {
            wrong.push(format!(
                "Eintrag {entry}, {url}: erwartet „{BLOCKED_STATUS}“, erhalten {}",
                describe(&r)
            ));
        }
        if net.connection_attempts() != 0 {
            wrong.push(format!(
                "Eintrag {entry}, {url}: {} Verbindungsversuch(e)",
                net.connection_attempts()
            ));
        }
    }
    assert_eq!(fx.site.connections(), 0, "Verbindungen am Fixture-Server");
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

// spec: OUT-275
#[tokio::test]
async fn listed_hostname_resolving_to_always_blocked_address_is_rejected() {
    // Kriterium: „Löst ein gelisteter Hostname auf eine Link-local-Adresse, auf 100.100.100.200 oder auf
    // fd00:ec2::254 auf, wird er trotz Listeneintrag abgelehnt.“ Dazu Klärung 1 (immer gesperrt, auch
    // eingebettet). Kein Abruf erreicht eine dieser Adressen: geprüft wird vor jeder Verbindung.
    let fx = Fixture::start().await;
    let port = fx.port();
    let addresses = [
        "169.254.169.254",
        "169.254.0.1",
        "fe80::1",
        "100.100.100.200",
        "fd00:ec2::254",
        "64:ff9b::a9fe:a9fe",
        "::ffff:169.254.169.254",
        "0.0.0.0",
        "::",
        "192.0.0.1",
        "64:ff9b:1::a00:5",
    ];
    let mut wrong = Vec::new();
    for address in addresses {
        let net = TestNetwork::new();
        net.answer("eigen.s1a.test", [ip(address)]);
        let f = guarded(
            PrivateTargets::Block,
            &[format!("eigen.s1a.test:{port}")],
            &net,
        );
        let url = fx.url("http", "eigen.s1a.test", "/");
        let denial = f.target_denial(&Url::parse(&url).unwrap()).await;
        if !denial.as_ref().is_some_and(is_blocked_result) {
            wrong.push(format!(
                "{address}: target_denial erwartet „{BLOCKED_STATUS}“, erhalten {:?}",
                denial.as_ref().map(describe)
            ));
            // Ohne Ablehnung nicht abrufen: das Ziel läge außerhalb von Loopback.
            continue;
        }
        let r = fetch(&f, &url).await;
        if !is_blocked_result(&r) {
            wrong.push(format!(
                "{address}: fetch erwartet „{BLOCKED_STATUS}“, erhalten {}",
                describe(&r)
            ));
        }
        if net.connection_attempts() != 0 {
            wrong.push(format!(
                "{address}: {} Verbindungsversuch(e)",
                net.connection_attempts()
            ));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

// spec: OUT-275
// spec: AGENT-020
#[tokio::test]
async fn answer_with_public_and_private_address_is_blocked_as_a_whole() {
    // Prüfregel: „eine Antwort der Namensauflösung, die auch nur eine gesperrte Adresse enthält, ist als
    // Ganzes gesperrt“; Kriterium: „Eine Antwort … mit einer öffentlichen und einer privaten Adresse →
    // abgelehnt.“ Öffentlich: die Fixture-Adresse (im Test als öffentlich eingestuft); privat: 127.0.0.2.
    let fx = Fixture::start().await;
    let port = fx.port();
    let mut wrong = Vec::new();
    let cases: [(Vec<IpAddr>, Vec<String>, &str); 4] = [
        (
            vec![loopback(), ip("127.0.0.2")],
            vec![],
            "öffentlich, privat",
        ),
        (
            vec![ip("127.0.0.2"), loopback()],
            vec![],
            "privat, öffentlich",
        ),
        // gelistet: privat erlaubt, aber Link-local in derselben Antwort sperrt das Ganze
        (
            vec![loopback(), ip("169.254.169.254")],
            vec![format!("mix.s1a.test:{port}")],
            "gelistet: Loopback, Link-local",
        ),
        (
            vec![ip("fd00:ec2::254"), loopback()],
            vec![format!("mix.s1a.test:{port}")],
            "gelistet: Metadaten, Loopback",
        ),
    ];
    for (answer, allow, label) in cases {
        let net = TestNetwork::new();
        net.treat_as_public(loopback());
        net.answer("mix.s1a.test", answer);
        let f = guarded(PrivateTargets::Block, &allow, &net);
        let r = fetch(&f, &fx.url("http", "mix.s1a.test", "/")).await;
        if !is_blocked_result(&r) {
            wrong.push(format!(
                "{label}: erwartet „{BLOCKED_STATUS}“, erhalten {}",
                describe(&r)
            ));
        }
        if net.connection_attempts() != 0 {
            wrong.push(format!(
                "{label}: {} Verbindungsversuch(e)",
                net.connection_attempts()
            ));
        }
    }
    assert_eq!(fx.site.connections(), 0, "Verbindungen am Fixture-Server");
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

// spec: OUT-275
// spec: AGENT-020
#[tokio::test]
async fn changing_answer_is_reused_at_most_two_seconds_then_rechecked_and_blocked() {
    // Kriterium: „Namensauflösung wechselt zwischen zwei Verbindungen von einer als öffentlich geltenden auf
    // eine private Adresse → die zweite Verbindung wird abgelehnt; verbunden wird nie mit einer ungeprüften
    // Adresse. Mit simulierter Uhr: Innerhalb von 2 s wird die geprüfte Antwort wiederverwendet, danach neu
    // aufgelöst und neu geprüft.“
    let fx = Fixture::start().await;
    let clock = manual_clock();
    let net = TestNetwork::new();
    net.treat_as_public(loopback());
    net.answer("wechsel.s1a.test", [loopback()]);
    net.answer("wechsel.s1a.test", [ip("127.0.0.2")]);
    let f = guarded_with(base_config(clock.clone()), PrivateTargets::Block, &[], &net);
    let url = fx.url("http", "wechsel.s1a.test", "/");

    let first = fetch(&f, &url).await;
    assert_eq!(
        status(&first),
        Some(200),
        "erster Abruf: {}",
        describe(&first)
    );
    let lookups_after_first = net.lookups();
    assert!(
        lookups_after_first >= 1,
        "erster Abruf ohne Namensauflösung"
    );

    // innerhalb von 2 s (simuliert): Wiederverwendung, keine neue Auflösung
    clock.advance(Duration::from_millis(1_999));
    let second = fetch(&f, &url).await;
    assert_eq!(
        status(&second),
        Some(200),
        "zweiter Abruf (1,999 s): {}",
        describe(&second)
    );
    assert_eq!(
        net.lookups(),
        lookups_after_first,
        "innerhalb von 2 s wurde neu aufgelöst"
    );
    let attempts_before_switch = net.connection_attempts();

    // nach Ablauf: neu auflösen, neu prüfen → 127.0.0.2 ist privat → abgelehnt
    clock.advance(Duration::from_millis(2));
    let third = fetch(&f, &url).await;
    assert!(
        is_blocked_result(&third),
        "dritter Abruf (2,001 s): erwartet „{BLOCKED_STATUS}“, erhalten {}",
        describe(&third)
    );
    assert!(
        net.lookups() > lookups_after_first,
        "nach 2 s wurde nicht neu aufgelöst"
    );
    assert_eq!(
        net.connection_attempts(),
        attempts_before_switch,
        "nach dem Wechsel auf die private Adresse wurde verbunden"
    );

    // weiter gesperrt (die letzte Antwort gilt weiter), auch nach erneutem Ablauf
    clock.advance(Duration::from_secs(5));
    let fourth = fetch(&f, &url).await;
    assert!(
        is_blocked_result(&fourth),
        "vierter Abruf: {}",
        describe(&fourth)
    );

    // Nie mit der ungeprüften Adresse verbunden: jeder Verbindungsversuch kam am Fixture-Server (127.0.0.1) an.
    assert_eq!(
        net.connection_attempts(),
        fx.site.connections(),
        "Verbindungsversuche des Schutzes und Verbindungen am Fixture-Server weichen ab"
    );
    assert_eq!(fx.site.requests().len(), 2, "Requests am Fixture-Server");
}

// spec: OUT-275
// spec: AGENT-020
#[tokio::test]
async fn literal_ip_spellings_in_url_are_blocked_without_connection() {
    // Kriterium „Schreibweisen im Crawl“: http://127.0.0.1/, http://[::1]/, http://[::ffff:127.0.0.1]/,
    // http://2130706433/, http://0x7f.0.0.1/ → „Blocked (private target)“, Verbindungszähler 0. Zusätzlich
    // dieselben Formen mit dem Port der Fixture (ein Durchlass wäre dort messbar) und weitere gültige
    // URL-Schreibweisen derselben Adressen.
    let fx = Fixture::start().await;
    let port = fx.port();
    let mut urls: Vec<String> = [
        "http://127.0.0.1/",
        "http://[::1]/",
        "http://[::ffff:127.0.0.1]/",
        "http://2130706433/",
        "http://0x7f.0.0.1/",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    for host in [
        "127.0.0.1",
        "[::1]",
        "[::ffff:127.0.0.1]",
        "2130706433",
        "0x7f.0.0.1",
        "127.1",
        "0177.0.0.1",
        "0x7f000001",
        "[0:0:0:0:0:0:0:1]",
        "[::127.0.0.1]",
        "[::ffff:7f00:1]",
        "[64:ff9b::7f00:1]",
    ] {
        urls.push(format!("http://{host}:{port}/"));
    }
    let net = TestNetwork::new();
    let f = guarded(PrivateTargets::Block, &[], &net);
    let mut wrong = Vec::new();
    for url in &urls {
        let parsed = Url::parse(url).unwrap_or_else(|e| panic!("{url} ist als URL ungültig: {e}"));
        let denial = f.target_denial(&parsed).await;
        if !denial.as_ref().is_some_and(is_blocked_result) {
            wrong.push(format!(
                "{url}: target_denial erwartet „{BLOCKED_STATUS}“, erhalten {:?}",
                denial.as_ref().map(describe)
            ));
            // Ohne Ablehnung nicht abrufen (eine NAT64-Form läge außerhalb von Loopback).
            continue;
        }
        let r = fetch(&f, url).await;
        if !is_blocked_result(&r) {
            wrong.push(format!(
                "{url}: erwartet „{BLOCKED_STATUS}“, erhalten {}",
                describe(&r)
            ));
        }
    }
    assert_eq!(
        net.connection_attempts(),
        0,
        "Verbindungszähler der Testschnittstelle"
    );
    assert_eq!(fx.site.connections(), 0, "Verbindungen am Fixture-Server");
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

// spec: OUT-275
#[tokio::test]
async fn allow_mode_rejects_nothing() {
    // „Ohne Schalter ändert sich nichts“, Standard `allow`: keine Adressprüfung.
    let fx = Fixture::start().await;
    let net = TestNetwork::new();
    net.answer("frei.s1a.test", [loopback()]);
    net.answer("meta.s1a.test", [ip("169.254.169.254")]);
    let f = guarded(PrivateTargets::Allow, &[], &net);

    let by_name = fetch(&f, &fx.url("http", "frei.s1a.test", "/")).await;
    assert_eq!(status(&by_name), Some(200), "{}", describe(&by_name));
    let literal = fetch(&f, &fx.url("http", "127.0.0.1", "/")).await;
    assert_eq!(status(&literal), Some(200), "{}", describe(&literal));

    // Ohne Abruf (gesperrte Adressen außerhalb von Loopback): keine Ablehnung.
    for url in [
        fx.url("http", "frei.s1a.test", "/"),
        fx.url("http", "meta.s1a.test", "/"),
        "http://169.254.169.254/latest/".to_string(),
        "http://[fd00:ec2::254]/".to_string(),
    ] {
        let denial = f.target_denial(&Url::parse(&url).unwrap()).await;
        assert!(
            denial.is_none(),
            "allow lehnt {url} ab: {:?}",
            denial.as_ref().map(describe)
        );
    }
    assert_eq!(fx.site.requests().len(), 2);
}

// spec: OUT-275
// spec: AGENT-020
#[tokio::test]
async fn target_protection_reports_mode_and_exceptions() {
    let net = TestNetwork::new();
    let cases = [
        (PrivateTargets::Block, vec![], false),
        (
            PrivateTargets::Block,
            vec!["eigen.s1a.test".to_string()],
            true,
        ),
        (PrivateTargets::Allow, vec![], false),
    ];
    for (mode, allow, exceptions) in cases {
        let f = guarded(mode, &allow, &net);
        let expected = TargetProtection::Guarded {
            private_targets: mode,
            exceptions,
        };
        assert_eq!(f.target_protection(), expected, "{mode:?} {allow:?}");
        assert_eq!(
            f.target_protection().blocks_private_targets(),
            mode == PrivateTargets::Block
        );
        // Konstruktor ohne Testnetz meldet dasselbe.
        let rule = GuardRule::new(mode).with_allow_list(AllowList::parse(&allow).unwrap());
        let plain = ProtectedFetcher::new(base_config(manual_clock()), rule).unwrap();
        assert_eq!(plain.target_protection(), expected);
    }
    let normal = HttpFetcher::new(base_config(manual_clock())).unwrap();
    assert_eq!(normal.target_protection(), TargetProtection::Unprotected);
    assert!(!normal.target_protection().blocks_private_targets());
    assert_eq!(
        PrivateTargets::default(),
        PrivateTargets::Allow,
        "Standard `allow`"
    );
    assert_eq!(PrivateTargets::Block.as_str(), "block");
    assert_eq!(PrivateTargets::Allow.as_str(), "allow");
}

// ---------------------------------------------------------------------------------------------
// Gleiches Verhalten
// ---------------------------------------------------------------------------------------------

/// Normaler Abruf mit Host-Auflösungsregel (CRAWL-123) und geschützter Abruf über die Testschnittstelle
/// (Fixture-Adresse als öffentlich eingestuft, Modus `block`) mit sonst gleicher Konfiguration.
fn pair(
    fx_addr: std::net::SocketAddr,
    host: &str,
    tweak: impl Fn(&mut FetchConfig),
) -> (HttpFetcher, ProtectedFetcher, TestNetwork) {
    let mut normal_cfg = base_config(manual_clock());
    tweak(&mut normal_cfg);
    normal_cfg.resolve = vec![format!("{host}={fx_addr}")];
    let normal = HttpFetcher::new(normal_cfg).unwrap();

    let mut guarded_cfg = base_config(manual_clock());
    tweak(&mut guarded_cfg);
    let net = TestNetwork::new();
    net.treat_as_public(fx_addr.ip());
    net.answer(host, [fx_addr.ip()]);
    let guarded = guarded_with(guarded_cfg, PrivateTargets::Block, &[], &net);
    (normal, guarded, net)
}

// spec: OUT-275
#[tokio::test]
async fn same_behaviour_http_status_headers_body() {
    let fx = Fixture::start().await;
    let (normal, guarded, net) = pair(fx.site.addr(), "same.s1a.test", |_| {});
    let mut wrong = Vec::new();
    for path in ["/", "/redirect", "/missing"] {
        let url = fx.url("http", "same.s1a.test", path);
        let a = fetch(&normal, &url).await;
        let b = fetch(&guarded, &url).await;
        if status(&a).is_none() {
            wrong.push(format!(
                "{path}: normaler Abruf ohne Antwort: {}",
                describe(&a)
            ));
        }
        if snapshot(&a) != snapshot(&b) {
            wrong.push(format!(
                "{path}:\n  normal:    {}\n  geschützt: {}",
                snapshot(&a),
                snapshot(&b)
            ));
        }
    }
    assert!(net.connection_attempts() >= 1);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

// spec: OUT-275
#[tokio::test]
async fn same_behaviour_https_with_trusted_test_certificate() {
    // „vertrauenswürdige Zertifikate (OUT-270) … bleiben wirksam“: Testzertifikat der Fixture als
    // zusätzliche Wurzel in beiden Pfaden.
    let fx = Fixture::start().await;
    let ca = fx.site.ca_cert_pem().into_bytes();
    let (normal, guarded, _net) = pair(fx.site.addr(), "same.s1a.test", |c| {
        c.extra_root_certs = vec![ca.clone()];
    });
    let mut wrong = Vec::new();
    for path in ["/", "/missing"] {
        let url = fx.url("https", "same.s1a.test", path);
        let a = fetch(&normal, &url).await;
        let b = fetch(&guarded, &url).await;
        if status(&a).is_none() {
            wrong.push(format!(
                "{path}: normaler Abruf ohne Antwort: {}",
                describe(&a)
            ));
        }
        if snapshot(&a) != snapshot(&b) {
            wrong.push(format!(
                "{path}:\n  normal:    {}\n  geschützt: {}",
                snapshot(&a),
                snapshot(&b)
            ));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

// spec: OUT-275
#[tokio::test]
async fn same_behaviour_https_without_trusted_certificate_fails_alike() {
    let fx = Fixture::start().await;
    let (normal, guarded, _net) = pair(fx.site.addr(), "same.s1a.test", |c| {
        c.extra_root_certs.clear();
    });
    let url = fx.url("https", "same.s1a.test", "/");
    let a = fetch(&normal, &url).await;
    let b = fetch(&guarded, &url).await;
    assert!(no_response_reason(&a).is_some(), "normal: {}", describe(&a));
    assert_eq!(
        no_response_reason(&a),
        no_response_reason(&b),
        "normal: {} / geschützt: {}",
        describe(&a),
        describe(&b)
    );
}

// spec: OUT-275
#[tokio::test]
async fn same_behaviour_hsts_state() {
    // „HSTS … bleibt wirksam“: nach einer HTTPS-Antwort mit HSTS leiten beide Pfade http:// synthetisch um.
    let fx = Fixture::start().await;
    let ca = fx.site.ca_cert_pem().into_bytes();
    let (normal, guarded, _net) = pair(fx.site.addr(), "same.s1a.test", |c| {
        c.extra_root_certs = vec![ca.clone()];
    });
    let mut wrong = Vec::new();
    for (step, url) in [
        ("https /hsts", fx.url("https", "same.s1a.test", "/hsts")),
        ("http / danach", fx.url("http", "same.s1a.test", "/")),
    ] {
        let a = fetch(&normal, &url).await;
        let b = fetch(&guarded, &url).await;
        if snapshot(&a) != snapshot(&b) {
            wrong.push(format!(
                "{step}:\n  normal:    {}\n  geschützt: {}",
                snapshot(&a),
                snapshot(&b)
            ));
        }
        if step.starts_with("http /") {
            match &a.outcome {
                FetchOutcome::Response(r) if r.synthetic.is_some() => {}
                _ => wrong.push(format!(
                    "Vorbedingung: normaler Abruf ohne HSTS-Umleitung: {}",
                    snapshot(&a)
                )),
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Digest-Server: 401 mit Challenge, mit `Authorization: Digest …` 200.
async fn digest_server() -> MiniServer {
    MiniServer::start(|req: &Request| {
        match req.header("authorization") {
            Some(v) if v.starts_with("Digest ") && v.contains("username=\"nutzer\"") => {
                Reply::Raw(response(
                    200,
                    "OK",
                    &[("content-type", "text/plain")],
                    b"angemeldet",
                ))
            }
            _ => Reply::Raw(response(
                401,
                "Unauthorized",
                &[(
                    "www-authenticate",
                    "Digest realm=\"s1a\", qop=\"auth\", nonce=\"dcd98b7102dd2f0e8b11d0f600bfb0c093\", opaque=\"5ccc069c403ebaf9f0171e9517f40e41\", algorithm=MD5",
                )],
                b"bitte anmelden",
            )),
        }
    })
    .await
}

// spec: OUT-275
#[tokio::test]
async fn same_behaviour_digest_authentication() {
    // „Anmeldung (Basic, Digest, NTLM) … bleibt wirksam“; Digest über das Profil (Challenge-Anmeldung).
    let server = digest_server().await;
    let host = "digest.s1a.test";
    let url = format!("http://{host}:{}/geheim", server.addr.port());
    let entry = BasicAuthEntry {
        prefix: format!("http://{host}:{}/", server.addr.port()),
        username: "nutzer".into(),
        password: "kennwort".into(),
    };

    let mut normal_cfg = base_config(manual_clock());
    normal_cfg.resolve = vec![format!("{host}={}", server.addr)];
    let normal = HttpFetcher::new(normal_cfg)
        .unwrap()
        .with_challenge_auth(std::slice::from_ref(&entry), &[])
        .unwrap();

    let net = TestNetwork::new();
    net.treat_as_public(server.addr.ip());
    net.answer(host, [server.addr.ip()]);
    let inner = HttpFetcher::new(base_config(manual_clock()))
        .unwrap()
        .with_challenge_auth(std::slice::from_ref(&entry), &[])
        .unwrap();
    let guarded = ProtectedFetcher::with_test_network(
        inner,
        GuardRule::new(PrivateTargets::Block),
        net.clone(),
    )
    .unwrap();

    let a = fetch(&normal, &url).await;
    let after_normal = server.requests().len();
    let b = fetch(&guarded, &url).await;
    let after_guarded = server.requests().len() - after_normal;
    assert_eq!(status(&a), Some(200), "normal: {}", describe(&a));
    assert_eq!(
        (status(&b), body(&b)),
        (status(&a), body(&a)),
        "geschützt: {}",
        describe(&b)
    );
    assert_eq!(
        after_guarded, after_normal,
        "Zahl der Requests (Challenge + Anmeldung) weicht ab"
    );
    assert!(
        server.requests().iter().skip(after_normal).any(|r| r
            .header("authorization")
            .is_some_and(|v| v.starts_with("Digest "))),
        "geschützter Abruf sendet keine Digest-Anmeldung"
    );
}

// spec: OUT-275
#[tokio::test]
async fn same_behaviour_reserved_invalid_tld() {
    // Die reservierte TLD `.invalid` wird nie aufgelöst; beide Pfade liefern denselben Fehlergrund und
    // der geschützte Abruf verbindet nicht.
    let net = TestNetwork::new();
    let guarded = guarded(PrivateTargets::Block, &[], &net);
    let normal = HttpFetcher::new(base_config(manual_clock())).unwrap();
    for url in [
        "http://nichts.invalid/",
        "https://tief.unten.invalid:8443/x",
    ] {
        let a = fetch(&normal, url).await;
        let b = fetch(&guarded, url).await;
        assert!(no_response_reason(&a).is_some(), "normal: {}", describe(&a));
        assert_eq!(
            no_response_reason(&a),
            no_response_reason(&b),
            "{url}: normal {} / geschützt {}",
            describe(&a),
            describe(&b)
        );
        assert_ne!(
            no_response_reason(&b),
            Some(NoResponseReason::BlockedPrivateTarget),
            "{url}: .invalid ist kein privates Ziel"
        );
    }
    assert_eq!(net.connection_attempts(), 0);
}
