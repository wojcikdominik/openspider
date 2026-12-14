//! Gemeinsamer Zielschutz in `os_fetch::guard` (OUT-275, Teilpaket S1a; AGENT-020): geschützter Abruf,
//! Positivliste, Prüfung bei jeder Verbindung mit simulierter Uhr, Gateway für den Browser und gleiches
//! Verhalten wie der normale Abruf. Alle Ziele liegen auf Loopback; die Testschnittstelle
//! ([`os_fetch::guard::TestNetwork`]) speist die Namensauflösung ein und zählt Verbindungsversuche.

#[path = "http_support.rs"]
mod support;

use std::net::{IpAddr, Ipv4Addr};
use std::sync::Arc;
use std::time::Duration;

use os_fetch::guard::{
    AllowList, GuardRule, PrivateTargets, ProtectedFetcher, TargetGuard, TargetProtection,
    TestNetwork,
};
use os_fetch::{
    BasicAuthEntry, Fetch, FetchConfig, FetchOutcome, FetchResult, HttpFetcher, HttpResponse,
};
use os_model::{Clock, ManualClock, NoResponseReason, ProxyMode, SystemClock, Timestamp};
use os_testsite::TestSite;
use support::*;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use url::Url;

const LOOPBACK: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);

fn fixture_config(clock: Arc<dyn Clock>) -> FetchConfig {
    let mut cfg = config(clock);
    cfg.network.proxy.mode = ProxyMode::None;
    cfg
}

fn rule(list: &[&str]) -> GuardRule {
    GuardRule::new(PrivateTargets::Block).with_allow_list(AllowList::parse(list).unwrap())
}

fn guarded(cfg: FetchConfig, rule: GuardRule, test: &TestNetwork) -> ProtectedFetcher {
    ProtectedFetcher::with_test_network(HttpFetcher::new(cfg).unwrap(), rule, test.clone()).unwrap()
}

fn u(text: &str) -> Url {
    Url::parse(text).unwrap()
}

fn is_blocked(result: &FetchResult) -> bool {
    matches!(
        result.outcome,
        FetchOutcome::NoResponse {
            reason: NoResponseReason::BlockedPrivateTarget,
            ..
        }
    )
}

async fn fetch(f: &ProtectedFetcher, url: &str) -> FetchResult {
    f.fetch(page_request(u(url))).await
}

/// Vergleichbarer Teil einer Antwort (ohne Zeiten).
fn same(
    r: &HttpResponse,
) -> (
    u16,
    String,
    String,
    Vec<u8>,
    Option<os_fetch::SyntheticResponse>,
) {
    (
        r.status,
        r.status_text.clone(),
        r.http_version.clone(),
        r.body.to_vec(),
        r.synthetic,
    )
}

fn outcome_kind(r: &FetchResult) -> String {
    match &r.outcome {
        FetchOutcome::Response(resp) => format!("{:?}", same(resp)),
        FetchOutcome::NoResponse { reason, .. } => format!("{reason:?}"),
    }
}

// spec: OUT-275
// spec: AGENT-020
// Weiterleitung einer erlaubten Fixture-URL auf eine Metadaten-Adresse → Ziel abgelehnt, kein Request.
#[tokio::test]
async fn redirect_of_an_allowed_fixture_url_to_metadata_is_blocked_without_request() {
    let site = TestSite::start("agent-m2-crawl").await.unwrap();
    let port = site.port();
    let test = TestNetwork::new();
    test.answer("eigen.test", [LOOPBACK]);
    let f = guarded(
        fixture_config(Arc::new(SystemClock)),
        rule(&[&format!("eigen.test:{port}")]),
        &test,
    );
    let first = expect_response(fetch(&f, &format!("http://eigen.test:{port}/redirect")).await);
    assert_eq!(first.status, 302);
    let location = first.header("location").unwrap().to_string();
    assert!(
        location.starts_with("http://169.254.169.254/latest/"),
        "{location}"
    );
    assert!(f
        .target_denial(&u(&location))
        .await
        .is_some_and(|r| is_blocked(&r)));
    assert!(is_blocked(&fetch(&f, &location).await));
    assert_eq!(
        test.connection_attempts(),
        1,
        "nur die erlaubte Fixture-URL"
    );
    assert_eq!(site.requests().len(), 1);
    assert!(site.requests().iter().all(|r| r.host == "eigen.test"));
}

// spec: OUT-275
// Ein gelisteter Hostname, der auf Link-local, 100.100.100.200 oder fd00:ec2::254 auflöst, bleibt gesperrt.
#[tokio::test]
async fn listed_host_resolving_to_link_local_or_metadata_is_blocked_despite_listing() {
    let test = TestNetwork::new();
    let cases = [
        ("link.test", "169.254.169.254"),
        ("link6.test", "fe80::1"),
        ("meta.test", "100.100.100.200"),
        ("meta6.test", "fd00:ec2::254"),
        ("meta64.test", "64:ff9b::a9fe:a9fe"),
        ("null.test", "0.0.0.0"),
    ];
    let hosts: Vec<&str> = cases.iter().map(|(h, _)| *h).collect();
    for (host, ip) in cases {
        test.answer(host, [ip.parse().unwrap()]);
    }
    test.answer("eigen.test", ["10.0.0.5".parse().unwrap()]);
    test.answer("fremd.test", ["10.0.0.5".parse().unwrap()]);
    let mut list = hosts.clone();
    list.push("eigen.test");
    let f = guarded(fixture_config(Arc::new(SystemClock)), rule(&list), &test);
    for host in hosts {
        let result = fetch(&f, &format!("http://{host}/latest/")).await;
        assert!(is_blocked(&result), "{host}: {:?}", result.outcome);
    }
    // Gegenprobe ohne Verbindung: ein gelisteter Name darf ins private Netz, ein nicht gelisteter nicht.
    assert_eq!(
        f.approved_addresses(&u("http://eigen.test/"))
            .await
            .unwrap(),
        vec!["10.0.0.5:80".parse().unwrap()]
    );
    let denied = f
        .approved_addresses(&u("http://fremd.test/"))
        .await
        .unwrap_err();
    assert_eq!(denied.reason, NoResponseReason::BlockedPrivateTarget);
    assert!(denied.detail.contains("fremd.test"), "{}", denied.detail);
    assert_eq!(test.connection_attempts(), 0);
}

// spec: OUT-275
// spec: AGENT-020
// Namensauflösung wechselt zwischen zwei Verbindungen; simulierte Uhr: 2 s Wiederverwendung, danach neu prüfen.
#[tokio::test]
async fn changing_resolution_is_checked_again_after_two_seconds_of_simulated_time() {
    let site = TestSite::start("agent-m2-crawl").await.unwrap();
    let port = site.port();
    let clock = Arc::new(ManualClock::new(Timestamp::UNIX_EPOCH));
    let test = TestNetwork::new();
    test.treat_as_public(LOOPBACK);
    test.answer("wechsel.test", [LOOPBACK]);
    test.answer("wechsel.test", ["10.0.0.5".parse().unwrap()]);
    let f = guarded(fixture_config(clock.clone()), rule(&[]), &test);
    let url = format!("http://wechsel.test:{port}/");
    assert!(f.target_denial(&u(&url)).await.is_none());
    assert_eq!(expect_response(fetch(&f, &url).await).status, 200);
    assert_eq!(
        test.lookups(),
        1,
        "Vorprüfung und Abruf teilen eine Antwort"
    );
    assert_eq!(test.connection_attempts(), 1);
    clock.advance(Duration::from_millis(1999));
    assert_eq!(
        expect_response(fetch(&f, &format!("http://wechsel.test:{port}/page")).await).status,
        200
    );
    assert_eq!(
        test.lookups(),
        1,
        "innerhalb von 2 s wiederverwendet (Schlüssel Host, Port)"
    );
    clock.advance(Duration::from_millis(1));
    let second = fetch(&f, &url).await;
    assert!(is_blocked(&second), "{:?}", second.outcome);
    assert_eq!(test.lookups(), 2, "nach 2 s neu aufgelöst");
    assert!(f
        .target_denial(&u(&url))
        .await
        .is_some_and(|r| is_blocked(&r)));
    assert_eq!(
        test.connection_attempts(),
        1,
        "nie mit ungeprüfter Adresse verbunden"
    );
    assert_eq!(site.requests().len(), 2);
}

// spec: OUT-275
// spec: AGENT-020
// Eine Antwort der Namensauflösung mit einer öffentlichen und einer privaten Adresse → abgelehnt.
#[tokio::test]
async fn mixed_public_and_private_answer_is_rejected_as_a_whole() {
    let site = TestSite::start("agent-m2-crawl").await.unwrap();
    let port = site.port();
    let test = TestNetwork::new();
    test.treat_as_public(LOOPBACK);
    test.answer("a.test", [LOOPBACK, "10.0.0.5".parse().unwrap()]);
    test.answer("b.test", ["192.168.1.1".parse().unwrap(), LOOPBACK]);
    test.answer(
        "c.test",
        [
            "8.8.8.8".parse().unwrap(),
            "64:ff9b::a00:5".parse().unwrap(),
        ],
    );
    let f = guarded(fixture_config(Arc::new(SystemClock)), rule(&[]), &test);
    for host in ["a.test", "b.test", "c.test"] {
        let url = format!("http://{host}:{port}/");
        assert!(
            f.target_denial(&u(&url))
                .await
                .is_some_and(|r| is_blocked(&r)),
            "{host}"
        );
        assert!(is_blocked(&fetch(&f, &url).await), "{host}");
    }
    assert_eq!(test.connection_attempts(), 0);
    assert!(site.requests().is_empty());
}

// spec: OUT-275
// Schreibweisen von Loopback in der URL: abgelehnt, der Verbindungszähler bleibt bei 0.
#[tokio::test]
async fn loopback_spellings_are_blocked_and_never_connect() {
    let site = TestSite::start("agent-m2-crawl").await.unwrap();
    let port = site.port();
    let test = TestNetwork::new();
    let f = guarded(fixture_config(Arc::new(SystemClock)), rule(&[]), &test);
    for url in [
        format!("http://127.0.0.1:{port}/"),
        format!("http://[::1]:{port}/"),
        format!("http://[::ffff:127.0.0.1]:{port}/"),
        format!("http://2130706433:{port}/"),
        format!("http://0x7f.0.0.1:{port}/"),
        format!("http://localhost:{port}/"),
    ] {
        assert!(is_blocked(&fetch(&f, &url).await), "{url}");
    }
    assert_eq!(test.connection_attempts(), 0);
    assert!(site.requests().is_empty());
    // Dieselbe Adresse, im Test als öffentlich eingestuft: ein Abruf, ein Verbindungsversuch.
    test.treat_as_public(LOOPBACK);
    let f = guarded(fixture_config(Arc::new(SystemClock)), rule(&[]), &test);
    let ok = expect_response(fetch(&f, &format!("http://127.0.0.1:{port}/")).await);
    assert_eq!(ok.status, 200);
    assert_eq!(test.connection_attempts(), 1);
}

// spec: OUT-275
#[test]
#[should_panic(expected = "keine Loopback-Adresse")]
fn only_loopback_addresses_can_be_treated_as_public() {
    TestNetwork::new().treat_as_public("10.0.0.5".parse().unwrap());
}

// spec: OUT-275
// Positivliste gegen die Fixture: Port-Grenze, Groß-/Kleinschreibung, IDN, Subdomain, fremde Namen.
#[tokio::test]
async fn allow_list_port_boundary_case_idn_and_subdomain_against_the_fixture() {
    let site = TestSite::start("agent-m2-crawl").await.unwrap();
    let (port, port2) = (site.port(), site.port2());
    let test = TestNetwork::new();
    for host in [
        "eigen.test",
        "sub.eigen.test",
        "fremd.test",
        "xn--bcher-kva.test",
    ] {
        test.answer(host, [LOOPBACK]);
    }
    let cfg = || fixture_config(Arc::new(SystemClock));
    let ok = |r: FetchResult| matches!(r.outcome, FetchOutcome::Response(ref x) if x.status == 200);

    // Eintrag ohne Port: nur 80 und 443.
    let f = guarded(cfg(), rule(&["eigen.test"]), &test);
    assert!(is_blocked(
        &fetch(&f, &format!("http://eigen.test:{port}/")).await
    ));
    assert!(site.requests().is_empty());

    let f = guarded(cfg(), rule(&[&format!("eigen.test:{port}")]), &test);
    assert!(ok(fetch(&f, &format!("http://eigen.test:{port}/")).await));
    let before = site.requests().len();
    for url in [
        format!("http://eigen.test:{port2}/"),
        format!("http://sub.eigen.test:{port}/"),
        format!("http://fremd.test:{port}/"),
        format!("http://127.0.0.1:{port}/intern"),
    ] {
        assert!(is_blocked(&fetch(&f, &url).await), "{url}");
    }
    assert_eq!(
        site.requests().len(),
        before,
        "abgelehnte Ziele: 0 Requests"
    );

    let f = guarded(cfg(), rule(&[&format!("EIGEN.test:{port}")]), &test);
    assert!(ok(fetch(&f, &format!("http://eigen.test:{port}/")).await));
    for entry in [
        format!("bücher.test:{port}"),
        format!("xn--bcher-kva.test:{port}"),
    ] {
        let f = guarded(cfg(), rule(&[&entry]), &test);
        assert!(
            ok(fetch(&f, &format!("http://bücher.test:{port}/")).await),
            "{entry}"
        );
    }
}

// spec: OUT-275
// spec: CRAWL-118
// Gleiches Verhalten: eine Seite hinter Digest-Anmeldung liefert über den geschützten Abruf dasselbe wie
// über den normalen (Fixture-Adresse im Test als öffentlich eingestuft), auch der Nonce-Zähler.
#[tokio::test]
async fn digest_page_is_the_same_through_the_protected_fetch() {
    use md5::{Digest, Md5};
    let server = MiniServer::start(|req| {
        let authorization = req.header("authorization").unwrap_or("");
        let challenge = |nonce: &str, stale: bool| {
            Reply::Raw(response(
                401,
                "Unauthorized",
                &[(
                    "WWW-Authenticate",
                    &format!("Digest realm=\"fixture\", nonce=\"{nonce}\", algorithm=MD5, qop=\"auth\", stale={stale}"),
                )],
                b"",
            ))
        };
        if !authorization.starts_with("Digest ") {
            return challenge("old", false);
        }
        if authorization.contains("nonce=\"old\"") {
            return challenge("new", true);
        }
        let field = |key: &str| {
            authorization
                .split_once(&format!("{key}=\""))
                .unwrap()
                .1
                .split('"')
                .next()
                .unwrap()
                .to_string()
        };
        let nc = authorization.split_once("nc=").unwrap().1.split(',').next().unwrap();
        let hash = |s: &str| hex::encode(Md5::digest(s.as_bytes()));
        let a1 = hash("user:fixture:password");
        let a2 = hash(&format!("GET:{}", req.target));
        let expected = hash(&format!("{a1}:new:{nc}:{}:auth:{a2}", field("cnonce")));
        if field("response") != expected {
            return Reply::Raw(response(403, "Forbidden", &[], b"falsch"));
        }
        ok_text(nc)
    })
    .await;
    let entry = BasicAuthEntry {
        prefix: server.url("/").to_string(),
        username: "user".into(),
        password: "password".into(),
    };
    let test = TestNetwork::new();
    test.treat_as_public(LOOPBACK);
    let mut cfg = fixture_config(Arc::new(SystemClock));
    cfg.basic_auth = vec![entry.clone()];
    // Zugangsdaten aus der Konfiguration und aus einem Profil (Challenge-Anmeldung).
    for profile in [false, true] {
        let mut cfg = cfg.clone();
        let build = |cfg: FetchConfig| {
            let f = HttpFetcher::new(cfg).unwrap();
            if profile {
                f.with_challenge_auth(std::slice::from_ref(&entry), &[])
                    .unwrap()
            } else {
                f
            }
        };
        if profile {
            cfg.basic_auth.clear();
        }
        let normal = build(cfg.clone());
        let protected =
            ProtectedFetcher::with_test_network(build(cfg), rule(&[]), test.clone()).unwrap();
        let mut seen = Vec::new();
        for path in ["/one?x=1", "/two"] {
            let a = expect_response(get(&normal, server.url(path)).await);
            let b = expect_response(protected.fetch(page_request(server.url(path))).await);
            assert_eq!(same(&a), same(&b), "{path} (Profil: {profile})");
            seen.push(String::from_utf8(b.body.to_vec()).unwrap());
        }
        assert_eq!(seen, ["00000001", "00000002"], "Profil: {profile}");
    }
    assert!(test.connection_attempts() >= 2);
}

// spec: OUT-275
// spec: OUT-270
// spec: CRAWL-018 [M2]
// Gleiches Verhalten: vertrauenswürdiges Testzertifikat aus den Netzeinstellungen, Zertifikatsfehler,
// `ignore_certificate_errors`, HTTP-Version und HSTS (Zustand geteilt über alle festgelegten Clients).
#[tokio::test]
async fn trusted_certificate_hsts_and_client_options_are_the_same_through_the_protected_fetch() {
    let site = TestSite::start("crawl-m2-http").await.unwrap();
    let port = site.port();
    let dir = tempfile::tempdir().unwrap();
    let ca = dir.path().join("ca.pem");
    std::fs::write(&ca, site.ca_cert_pem()).unwrap();
    let test = TestNetwork::new();
    test.treat_as_public(LOOPBACK);
    let mut base = fixture_config(Arc::new(SystemClock));
    base.resolve = vec![format!("*.test={}", site.addr())];
    base.network
        .trusted_certificates
        .push(ca.to_string_lossy().into_owned());
    let url = |scheme: &str, host: &str, path: &str| format!("{scheme}://{host}:{port}{path}");
    for (ignore_errors, http1) in [(false, false), (true, false), (false, true)] {
        let mut cfg = base.clone();
        cfg.http.ignore_certificate_errors = ignore_errors;
        if http1 {
            cfg.http.version = os_model::HttpVersion::Http1;
        }
        let normal = HttpFetcher::new(cfg.clone()).unwrap();
        let protected = guarded(cfg, rule(&[]), &test);
        for target in [
            url("https", "site.test", "/"),
            url("https", "expired.site.test", "/"),
            url("https", "wronghost.site.test", "/"),
            url("https", "site.test", "/hsts"),
            url("http", "site.test", "/"),
            url("http", "blog.site.test", "/"),
            url("http", "x.invalid", "/"),
        ] {
            let a = normal.fetch(page_request(u(&target))).await;
            let b = protected.fetch(page_request(u(&target))).await;
            assert_eq!(
                outcome_kind(&a),
                outcome_kind(&b),
                "{target} (ignore={ignore_errors}, http1={http1})"
            );
        }
        if !ignore_errors {
            // HSTS gelernt über einen festgelegten Client, angewendet von einem anderen (blog.site.test).
            let r = expect_response(
                protected
                    .fetch(page_request(u(&url("http", "blog.site.test", "/"))))
                    .await,
            );
            assert_eq!(r.status, 307);
            assert_eq!(r.synthetic, Some(os_fetch::SyntheticResponse::Hsts));
        }
    }
    assert!(site
        .requests()
        .iter()
        .all(|r| r.host.ends_with("site.test")));
}

// spec: OUT-275
// spec: CRAWL-123
// Sonderregel `.invalid` und `network_settings()` gelten auch im geschützten Pfad; die Testauflösung wird für
// `.invalid` nicht gefragt.
#[tokio::test]
async fn reserved_invalid_tld_and_network_settings_in_the_protected_path() {
    let test = TestNetwork::new();
    let cfg = fixture_config(Arc::new(SystemClock));
    let f = guarded(cfg.clone(), rule(&[]), &test);
    for url in [
        "http://x.invalid/",
        "https://INVALID./",
        "http://a.b.invalid:8080/",
    ] {
        let (reason, detail, _) = expect_no_response(fetch(&f, url).await);
        assert_eq!(reason, NoResponseReason::DnsLookupFailed, "{url}");
        assert!(detail.contains(".invalid"), "{detail}");
    }
    assert_eq!(test.lookups(), 0);
    let unknown = expect_no_response(fetch(&f, "http://unbekannt.test/").await);
    assert_eq!(unknown.0, NoResponseReason::DnsLookupFailed);
    assert_eq!(test.lookups(), 1);
    assert_eq!(test.connection_attempts(), 0);
    let normal = HttpFetcher::new(cfg).unwrap();
    assert_eq!(
        format!("{:?}", f.network_settings()),
        format!("{:?}", normal.network_settings())
    );
    assert!(f.network_settings().is_some());
}

// spec: OUT-275
// spec: AGENT-020
#[tokio::test]
async fn fetchers_report_their_protection() {
    let cfg = fixture_config(Arc::new(SystemClock));
    let normal = HttpFetcher::new(cfg.clone()).unwrap();
    assert_eq!(normal.target_protection(), TargetProtection::Unprotected);
    assert!(!normal.target_protection().blocks_private_targets());
    let block = ProtectedFetcher::new(cfg.clone(), rule(&["eigen.test"])).unwrap();
    assert_eq!(
        block.target_protection(),
        TargetProtection::Guarded {
            private_targets: PrivateTargets::Block,
            exceptions: true
        }
    );
    assert!(block.target_protection().blocks_private_targets());
    let allow = ProtectedFetcher::new(cfg, GuardRule::new(PrivateTargets::Allow)).unwrap();
    assert_eq!(
        allow.target_protection(),
        TargetProtection::Guarded {
            private_targets: PrivateTargets::Allow,
            exceptions: false
        }
    );
    assert!(!allow.target_protection().blocks_private_targets());
    assert_eq!(PrivateTargets::Block.as_str(), "block");
    assert_eq!(PrivateTargets::default().as_str(), "allow");
}

// spec: OUT-275
// Eingehängte URL-Vorprüfung (so hängt sich die MCP-Domainliste ein) und Modus `allow` ohne Adressprüfung.
#[tokio::test]
async fn precheck_hook_and_allow_mode() {
    let site = TestSite::start("agent-m2-crawl").await.unwrap();
    let port = site.port();
    let test = TestNetwork::new();
    test.answer("gut.test", [LOOPBACK]);
    test.answer("anders.test", [LOOPBACK]);
    let only_gut = GuardRule::new(PrivateTargets::Allow).with_precheck(Arc::new(|url: &str| {
        if url.contains("://gut.test") {
            Ok(())
        } else {
            Err(format!("{url} außerhalb der Liste"))
        }
    }));
    let f = guarded(fixture_config(Arc::new(SystemClock)), only_gut, &test);
    let ok = expect_response(fetch(&f, &format!("http://gut.test:{port}/")).await);
    assert_eq!(ok.status, 200, "allow: Loopback erreichbar");
    let denied = fetch(&f, &format!("http://anders.test:{port}/")).await;
    assert!(is_blocked(&denied));
    assert!(f
        .target_denial(&u(&format!("http://anders.test:{port}/")))
        .await
        .is_some());
    assert_eq!(
        test.lookups(),
        1,
        "die Vorprüfung läuft vor der Namensauflösung"
    );
    assert_eq!(site.requests().len(), 1);
}

/// SOCKS5-Verbindung über das Gateway; liefert den Antwortcode und bei Erfolg den Strom.
async fn socks(port: u16, target: &str, target_port: u16) -> (u8, TcpStream) {
    let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port))
        .await
        .unwrap();
    stream.write_all(&[5, 1, 0]).await.unwrap();
    let mut greeting = [0; 2];
    stream.read_exact(&mut greeting).await.unwrap();
    assert_eq!(greeting, [5, 0]);
    let mut request = vec![5, 1, 0];
    match target.parse::<Ipv4Addr>() {
        Ok(ip) => {
            request.push(1);
            request.extend(ip.octets());
        }
        Err(_) => {
            request.extend([3, target.len() as u8]);
            request.extend(target.as_bytes());
        }
    }
    request.extend(target_port.to_be_bytes());
    stream.write_all(&request).await.unwrap();
    let mut reply = [0; 10];
    stream.read_exact(&mut reply).await.unwrap();
    (reply[1], stream)
}

// spec: OUT-275
// spec: AGENT-020
// Gateway für den Browser: dieselbe Prüfung wie der Abruf, Zähler der Verbindungsversuche.
#[tokio::test]
async fn gateway_checks_like_the_fetch_and_counts_connection_attempts() {
    let site = TestSite::start("agent-m2-crawl").await.unwrap();
    let (port, port2) = (site.port(), site.port2());
    let test = TestNetwork::new();
    test.answer("eigen.test", [LOOPBACK]);
    test.answer("fremd.test", [LOOPBACK]);
    test.answer("meta.test", ["169.254.169.254".parse().unwrap()]);
    let guard = TargetGuard::new(
        rule(&[&format!("eigen.test:{port}"), "meta.test"]),
        &[],
        Duration::from_secs(5),
        Arc::new(SystemClock),
    )
    .unwrap()
    .with_test_network(test.clone());
    let (gateway, task) = os_fetch::guard::gateway::start(Arc::new(guard))
        .await
        .unwrap();
    let (code, mut stream) = socks(gateway, "eigen.test", port).await;
    assert_eq!(code, 0);
    stream
        .write_all(b"GET / HTTP/1.1\r\nHost: eigen.test\r\nConnection: close\r\n\r\n")
        .await
        .unwrap();
    let mut response = Vec::new();
    stream.read_to_end(&mut response).await.unwrap();
    assert!(
        response.starts_with(b"HTTP/1.1 200"),
        "{}",
        String::from_utf8_lossy(&response)
    );
    assert_eq!(test.connection_attempts(), 1);
    for (host, target_port) in [
        ("eigen.test", port2),
        ("fremd.test", port),
        ("127.0.0.1", port),
        ("meta.test", 80),
        ("localhost", port),
    ] {
        let (code, _) = socks(gateway, host, target_port).await;
        assert_eq!(code, 2, "{host}:{target_port}");
    }
    assert_eq!(test.connection_attempts(), 1);
    assert_eq!(site.requests().len(), 1);
    task.abort();
}
