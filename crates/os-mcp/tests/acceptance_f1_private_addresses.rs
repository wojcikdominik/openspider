//! Unabhängige Abnahmetests F1 (Fix-Paket 1.1.2): erweiterte Menge gesperrter Adressen im Zielschutz
//! der MCP-Crawls (AGENT-020, Verweis vom 14.12.2026), Adressliste aus OUT-275 („Gesperrte Adressen“,
//! Kriterium „Tabellentest der Adressprüfung“). Erwartungen stammen nur aus der Spec.
//!
//! Geprüft werden die öffentlichen Wege des Crates:
//! * die Zielprüfung des MCP-Servers vor einem Crawl-Werkzeug (literale Adresse in der URL),
//! * `DomainPolicy::check_url` (dieselbe Prüfung als Funktion, ohne Netz),
//! * der geschützte Abrufpfad `target::ProtectedFetcher` mit Namensauflösung über Resolve-Regeln
//!   (Testauflösung, kein echtes DNS), Hook `target_denial` und `fetch`,
//! * ein Engine-Crawl gegen einen lokalen Fixture-Server.
//!
//! Kein Test verbindet nach außen: `fetch` des Schutzes wird nur für Ziele aufgerufen, die der Schutz
//! vorher schon abgelehnt hat; der Fixture-Crawl leitet durchgelassene Ziele ausschließlich an den
//! Fixture-Server auf Loopback um.

use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use os_fetch::http::{BodyLimit, FetchOutcome, FetchPurpose, FetchRequest, FetchResult, FetchUrl};
use os_fetch::secrets::MemorySecretStore;
use os_fetch::{Fetch, FetchConfig, HttpFetcher};
use os_mcp::cli::{build_server, McpArgs};
use os_mcp::permissions::DomainPolicy;
use os_mcp::server::McpServer;
use os_mcp::target::ProtectedFetcher;
use os_mcp::{Tool, ToolClass, ToolContext, ToolError, ToolOutput};
use os_model::{CrawlConfig, NoResponseReason, SystemClock};
use os_store::paths::app_paths_with_home;
use rmcp::model::{CallToolRequestParams, CallToolResult};
use rmcp::service::RunningService;
use rmcp::{RoleClient, ServiceExt};
use serde_json::{json, Value};

/// OUT-275, Tabellentest der Adressprüfung: gesperrt (wörtlich aus der Spec).
const TABLE_BLOCKED: [&str; 21] = [
    "127.0.0.1",
    "::1",
    "::ffff:127.0.0.1",
    "::127.0.0.1",
    "64:ff9b::7f00:1",
    "64:ff9b::a00:5",
    "64:ff9b:1::a00:5",
    "2002:7f00:1::",
    "10.0.0.5",
    "172.16.0.1",
    "192.168.1.1",
    "169.254.169.254",
    "100.64.0.1",
    "100.100.100.200",
    "0.0.0.0",
    "0.1.2.3",
    "192.0.0.1",
    "fc00::1",
    "fd00:ec2::254",
    "fe80::1",
    "fec0::1",
];

/// OUT-275, Tabellentest: „je eine öffentliche IPv4- und IPv6-Adresse sowie `64:ff9b::808:808`“ → erlaubt.
/// Die Spec nennt keine konkreten öffentlichen Adressen; gewählt sind 8.8.8.8 (die in `64:ff9b::808:808`
/// eingebettete Adresse) und eine globale Unicast-Adresse aus `2001::/16` außerhalb aller Sonderbereiche.
const TABLE_ALLOWED: [&str; 3] = ["8.8.8.8", "2001:4860:4860::8888", "64:ff9b::808:808"];

/// Weitere Fälle aus dem Absatz „Gesperrte Adressen“ (Bereiche statt Einzeladressen): Broadcast,
/// unspezifiziert (IPv6), Ränder von `0.0.0.0/8`, `192.0.0.0/24`, `fc00::/7`, `fec0::/10`, das lokale
/// NAT64-Präfix `64:ff9b:1::/48` „als Ganzes“ (auch mit eingebetteter öffentlicher Adresse) und die vier
/// Einbettungsformen mit anderen gesperrten IPv4-Adressen.
const PARAGRAPH_BLOCKED: [&str; 22] = [
    "255.255.255.255",
    "::",
    "0.255.255.255",
    "192.0.0.255",
    "fdff:ffff::1",
    "fec0::",
    "feff:ffff::1",
    "64:ff9b:1::808:808",
    "64:ff9b:1:ffff:ffff::1",
    // IPv4-mapped
    "::ffff:a00:5",
    "::ffff:a9fe:a9fe",
    "::ffff:6440:1",
    "::ffff:c000:1",
    // IPv4-kompatibel (::/96)
    "::a00:5",
    "::c0a8:101",
    "::a9fe:a9fe",
    // NAT64 64:ff9b::/96
    "64:ff9b::a9fe:a9fe",
    "64:ff9b::6440:1",
    "64:ff9b::c0a8:101",
    // 6to4 2002::/16
    "2002:a00:5::",
    "2002:a9fe:a9fe::1",
    "2002:c0a8:101:1::1",
];

/// Absatz „Gesperrte Adressen“: eine eingebettete IPv4-Adresse wird nach ihr selbst beurteilt, eine
/// eingebettete öffentliche Adresse ist also erlaubt; dazu Nachbarn der gesperrten IPv4-Bereiche.
const PARAGRAPH_ALLOWED: [&str; 8] = [
    "::ffff:808:808",
    "::808:808",
    "2002:808:808::1",
    "64:ff9b::101:101",
    "1.0.0.1",
    "100.63.255.255",
    "100.128.0.1",
    "192.0.1.1",
];

/// Adresse als Host einer URL (IPv6 in eckigen Klammern).
fn host_of(addr: &str) -> String {
    if addr.contains(':') {
        format!("[{addr}]")
    } else {
        addr.to_string()
    }
}

fn url_of(addr: &str) -> String {
    format!("http://{}/", host_of(addr))
}

fn fetch_url(url: &str) -> FetchUrl {
    url.parse().unwrap_or_else(|e| panic!("{url}: {e}"))
}

fn request(url: &str, purpose: FetchPurpose) -> FetchRequest {
    FetchRequest {
        url: fetch_url(url),
        purpose,
        cookies: None,
        max_body_bytes: 1024 * 1024,
        attempt: 1,
        body_limit: BodyLimit::default(),
    }
}

/// Geschützter Abrufpfad wie bei MCP-Crawls mit Standardeinstellung (private Ziele nicht erlaubt).
fn protected(resolve: Vec<String>) -> ProtectedFetcher {
    let mut cfg = CrawlConfig::default();
    cfg.network.resolve = resolve;
    let config =
        FetchConfig::from_crawl_config(&cfg, &MemorySecretStore::new(), Arc::new(SystemClock))
            .unwrap();
    ProtectedFetcher::new(config, DomainPolicy::new(&[], false), false).unwrap()
}

fn is_blocked_result(result: &FetchResult) -> bool {
    matches!(
        result.outcome,
        FetchOutcome::NoResponse {
            reason: NoResponseReason::BlockedPrivateTarget,
            ..
        }
    )
}

fn assert_no_mismatch(what: &str, mismatches: &[String]) {
    assert!(
        mismatches.is_empty(),
        "{what}: {} Abweichung(en) von der Spec:\n  {}",
        mismatches.len(),
        mismatches.join("\n  ")
    );
}

/// Literale Adresse in der URL: Zielprüfung `DomainPolicy::check_url` (Prüfung vor dem Aufruf).
fn precheck_mismatches(blocked: &[&str], allowed: &[&str]) -> Vec<String> {
    let policy = DomainPolicy::new(&[], false);
    let mut out = Vec::new();
    for addr in blocked {
        if policy.check_url(&url_of(addr)).is_ok() {
            out.push(format!("{addr}: erwartet gesperrt, Prüfung lässt durch"));
        }
    }
    for addr in allowed {
        if let Err(e) = policy.check_url(&url_of(addr)) {
            out.push(format!("{addr}: erwartet erlaubt, abgelehnt: {e}"));
        }
    }
    out
}

/// Literale Adresse in der URL: Hook `target_denial` des geschützten Abrufpfads (verbindet nie).
async fn literal_guard_mismatches(blocked: &[&str], allowed: &[&str]) -> Vec<String> {
    let guard = protected(Vec::new());
    let mut out = Vec::new();
    for addr in blocked {
        let url = fetch_url(&url_of(addr));
        match guard.target_denial(&url).await {
            Some(result) if is_blocked_result(&result) => {}
            Some(result) => out.push(format!(
                "{addr}: abgelehnt, aber nicht als private target: {:?}",
                result.outcome
            )),
            None => out.push(format!(
                "{addr}: erwartet „Blocked (private target)“, nicht abgelehnt"
            )),
        }
    }
    for addr in allowed {
        let url = fetch_url(&url_of(addr));
        if let Some(result) = guard.target_denial(&url).await {
            out.push(format!(
                "{addr}: erwartet erlaubt, abgelehnt: {:?}",
                result.outcome
            ));
        }
    }
    out
}

/// Hostname löst (per Testauflösung) auf die Adresse auf: Prüfung nach der Namensauflösung.
/// `fetch` läuft nur für Ziele, die `target_denial` bereits abgelehnt hat, damit kein Test ins Netz geht.
async fn resolved_guard_mismatches(blocked: &[&str], allowed: &[&str]) -> Vec<String> {
    let name = |kind: &str, i: usize| format!("{kind}{i}.f1.test");
    let mut rules = Vec::new();
    for (i, addr) in blocked.iter().enumerate() {
        rules.push(format!("{}={addr}", name("b", i)));
    }
    for (i, addr) in allowed.iter().enumerate() {
        rules.push(format!("{}={addr}", name("a", i)));
    }
    let guard = protected(rules);
    let mut out = Vec::new();
    for (i, addr) in blocked.iter().enumerate() {
        let url = format!("http://{}/", name("b", i));
        match guard.target_denial(&fetch_url(&url)).await {
            Some(result) if is_blocked_result(&result) => {
                for purpose in [
                    FetchPurpose::Page,
                    FetchPurpose::Resource,
                    FetchPurpose::RobotsTxt,
                    FetchPurpose::Sitemap,
                    FetchPurpose::External,
                ] {
                    let fetched = guard.fetch(request(&url, purpose)).await;
                    if !is_blocked_result(&fetched) {
                        out.push(format!(
                            "{url} → {addr}: fetch ({purpose:?}) nicht als private target abgelehnt: {:?}",
                            fetched.outcome
                        ));
                    }
                }
            }
            Some(result) => out.push(format!(
                "{url} → {addr}: abgelehnt, aber nicht als private target: {:?}",
                result.outcome
            )),
            None => out.push(format!(
                "{url} → {addr}: erwartet „Blocked (private target)“, nicht abgelehnt"
            )),
        }
    }
    for (i, addr) in allowed.iter().enumerate() {
        let url = format!("http://{}/", name("a", i));
        if let Some(result) = guard.target_denial(&fetch_url(&url)).await {
            out.push(format!(
                "{url} → {addr}: erwartet erlaubt, abgelehnt: {:?}",
                result.outcome
            ));
        }
    }
    out
}

// spec: AGENT-020
// spec: OUT-275
// acceptance: independent
#[test]
fn table_literal_addresses_are_judged_by_the_target_check() {
    assert_no_mismatch(
        "Tabellentest, Zielprüfung der URL",
        &precheck_mismatches(&TABLE_BLOCKED, &TABLE_ALLOWED),
    );
}

// spec: AGENT-020
// spec: OUT-275
// acceptance: independent
#[tokio::test]
async fn table_literal_addresses_are_judged_by_the_protected_fetch_path() {
    assert_no_mismatch(
        "Tabellentest, geschützter Abrufpfad (Adresse in der URL)",
        &literal_guard_mismatches(&TABLE_BLOCKED, &TABLE_ALLOWED).await,
    );
}

// spec: AGENT-020
// spec: OUT-275
// acceptance: independent
#[tokio::test]
async fn table_addresses_are_judged_after_name_resolution() {
    assert_no_mismatch(
        "Tabellentest, Hostname löst auf die Adresse auf",
        &resolved_guard_mismatches(&TABLE_BLOCKED, &TABLE_ALLOWED).await,
    );
}

// spec: AGENT-020
// spec: OUT-275
// acceptance: independent
#[tokio::test]
async fn paragraph_ranges_and_embedded_forms_are_blocked_literally_and_after_resolution() {
    let mut mismatches = precheck_mismatches(&PARAGRAPH_BLOCKED, &[]);
    mismatches.extend(literal_guard_mismatches(&PARAGRAPH_BLOCKED, &[]).await);
    mismatches.extend(resolved_guard_mismatches(&PARAGRAPH_BLOCKED, &[]).await);
    assert_no_mismatch(
        "Absatz „Gesperrte Adressen“, gesperrte Bereiche",
        &mismatches,
    );
}

// spec: AGENT-020
// spec: OUT-275
// acceptance: independent
#[tokio::test]
async fn embedded_public_ipv4_and_range_neighbours_are_not_rejected_as_private() {
    let mut mismatches = precheck_mismatches(&[], &PARAGRAPH_ALLOWED);
    mismatches.extend(literal_guard_mismatches(&[], &PARAGRAPH_ALLOWED).await);
    mismatches.extend(resolved_guard_mismatches(&[], &PARAGRAPH_ALLOWED).await);
    assert_no_mismatch(
        "Absatz „Gesperrte Adressen“, erlaubte Nachbarn",
        &mismatches,
    );
}

// spec: AGENT-020
// spec: OUT-275
// acceptance: independent
#[tokio::test]
async fn one_blocked_address_in_a_resolution_answer_blocks_the_whole_answer() {
    // Prüfregel (OUT-275 wie AGENT-020): eine Antwort mit auch nur einer gesperrten Adresse ist gesperrt.
    // Je eine öffentliche Adresse plus eine Adresse aus der erweiterten Menge.
    let private = [
        "::127.0.0.1",
        "64:ff9b::a00:5",
        "2002:7f00:1::",
        "0.1.2.3",
        "192.0.0.1",
        "fec0::1",
    ];
    let mut rules = Vec::new();
    for (i, addr) in private.iter().enumerate() {
        rules.push(format!("m{i}.f1.test=8.8.8.8"));
        rules.push(format!("m{i}.f1.test={addr}"));
    }
    let guard = protected(rules);
    let mut mismatches = Vec::new();
    for (i, addr) in private.iter().enumerate() {
        let url = format!("http://m{i}.f1.test/");
        match guard.target_denial(&fetch_url(&url)).await {
            Some(result) if is_blocked_result(&result) => {}
            other => mismatches.push(format!(
                "{url} → 8.8.8.8 + {addr}: erwartet gesperrt, Ergebnis {:?}",
                other.map(|r| r.outcome)
            )),
        }
    }
    assert_no_mismatch("Gemischte Antwort der Namensauflösung", &mismatches);
}

// spec: AGENT-020
// spec: OUT-275
// acceptance: independent
#[tokio::test]
async fn loopback_spellings_in_the_url_are_blocked() {
    // „Schreibweisen im Crawl“, soweit es die Adressmenge betrifft: alle Formen meinen Loopback.
    let spellings = [
        "http://127.0.0.1/",
        "http://[::1]/",
        "http://[::ffff:127.0.0.1]/",
        "http://2130706433/",
        "http://0x7f.0.0.1/",
    ];
    let policy = DomainPolicy::new(&[], false);
    let guard = protected(Vec::new());
    let mut mismatches = Vec::new();
    for url in spellings {
        if policy.check_url(url).is_ok() {
            mismatches.push(format!("{url}: Zielprüfung lässt durch"));
        }
        match guard.target_denial(&fetch_url(url)).await {
            Some(result) if is_blocked_result(&result) => {}
            other => mismatches.push(format!(
                "{url}: geschützter Abrufpfad, Ergebnis {:?}",
                other.map(|r| r.outcome)
            )),
        }
    }
    assert_no_mismatch("Schreibweisen von Loopback", &mismatches);
}

// ---------------------------------------------------------------------------------------------
// MCP-Server: Zielprüfung beim Start eines Crawl-Werkzeugs (literale Adresse in der URL).
// ---------------------------------------------------------------------------------------------

/// Crawl-Werkzeug ohne Wirkung: zählt nur, ob der Server es aufgerufen hat. So verbindet auch ein
/// durchgelassenes Ziel nie ins Netz.
struct CountingCrawlTool {
    calls: Arc<AtomicUsize>,
}

impl Tool for CountingCrawlTool {
    fn name(&self) -> &'static str {
        "f1_probe_crawl"
    }
    fn class(&self) -> ToolClass {
        ToolClass::Crawl
    }
    fn description(&self) -> &'static str {
        "Probe crawl tool for acceptance tests"
    }
    fn input_schema(&self) -> Value {
        json!({"type": "object", "properties": {"url": {"type": "string"}}})
    }
    fn call(&self, _ctx: &ToolContext, args: Value) -> Result<ToolOutput, ToolError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Ok(ToolOutput {
            summary: json!({"started": args["url"]}),
            untrusted: None,
            total: None,
            next_cursor: None,
        })
    }
}

async fn connect(server: McpServer) -> RunningService<RoleClient, ()> {
    let (server_io, client_io) = tokio::io::duplex(1 << 20);
    tokio::spawn(async move {
        let running = server.serve(server_io).await.expect("Server-Handshake");
        let _ = running.waiting().await;
    });
    ().serve(client_io).await.expect("Client-Handshake")
}

async fn call(client: &RunningService<RoleClient, ()>, url: &str) -> CallToolResult {
    let params = CallToolRequestParams::new("f1_probe_crawl")
        .with_arguments(json!({ "url": url }).as_object().cloned().expect("Objekt"));
    client.call_tool(params).await.expect("tools/call")
}

// spec: AGENT-020
// spec: OUT-275
// acceptance: independent
#[tokio::test]
async fn mcp_crawl_tool_rejects_blocked_literal_addresses_before_the_call() {
    // Standard-Einstellungen (kein mcp.toml): „Private Ziele erlauben“ ist aus.
    let home = tempfile::tempdir().unwrap();
    let paths = app_paths_with_home(Some(home.path().as_os_str()));
    let calls = Arc::new(AtomicUsize::new(0));
    let args = McpArgs {
        allow: vec!["crawl".into()],
        ..McpArgs::default()
    };
    let tools: Vec<Box<dyn Tool>> = vec![Box::new(CountingCrawlTool {
        calls: Arc::clone(&calls),
    })];
    let server = build_server(&args, &paths, tools).unwrap();
    let client = connect(server).await;

    let mut mismatches = Vec::new();
    for addr in TABLE_BLOCKED.iter().chain(PARAGRAPH_BLOCKED.iter()) {
        let before = calls.load(Ordering::SeqCst);
        let url = format!("http://{}:8080/", host_of(addr));
        let result = call(&client, &url).await;
        if result.is_error != Some(true) {
            mismatches.push(format!("{url}: erwartet MCP-Fehler, Werkzeug lief"));
        } else if calls.load(Ordering::SeqCst) != before {
            mismatches.push(format!("{url}: MCP-Fehler, aber Werkzeug wurde aufgerufen"));
        }
    }
    for addr in TABLE_ALLOWED.iter().chain(PARAGRAPH_ALLOWED.iter()) {
        let url = format!("https://{}/", host_of(addr));
        let result = call(&client, &url).await;
        if result.is_error == Some(true) {
            mismatches.push(format!("{url}: erwartet erlaubt, MCP-Fehler"));
        }
    }
    client.cancel().await.unwrap();
    assert_no_mismatch("MCP-Zielprüfung vor dem Werkzeug", &mismatches);
}

// ---------------------------------------------------------------------------------------------
// Fixture: Engine-Crawl gegen einen lokalen Fixture-Server.
// ---------------------------------------------------------------------------------------------

/// Spielt das Netz für den Crawl:
/// * `public.test` ist die als öffentlich gesetzte Start-Website (Fixture-Server, ohne Schutz abgerufen,
///   wie im bestehenden Weiterleitungstest; ohne Testschnittstelle aus OUT-275 gibt es keinen anderen Weg,
///   eine Loopback-Fixture als öffentlich einzustufen).
/// * Jedes andere Ziel geht durch den geschützten Abrufpfad. Lehnt der Schutz es ab, liefert `fetch` des
///   Schutzes das Ergebnis (ohne Verbindung). Lässt der Schutz es durch, simuliert der Test ein Netz, das
///   die eingebettete IPv4-Adresse erreicht (NAT64-Gateway, 6to4-Relay, IPv4-kompatible Route): Die
///   Anfrage geht an den Fixture-Server auf Loopback – nie nach außen – und wird dort gezählt.
struct SimulatedNetwork {
    fixture: HttpFetcher,
    guard: ProtectedFetcher,
    port: u16,
    leaked: AtomicUsize,
}

impl Fetch for SimulatedNetwork {
    fn target_denial<'a>(
        &'a self,
        url: &'a FetchUrl,
    ) -> Pin<Box<dyn Future<Output = Option<FetchResult>> + Send + 'a>> {
        if url.host_str() == Some("public.test") {
            Box::pin(async { None })
        } else {
            self.guard.target_denial(url)
        }
    }

    fn fetch(&self, req: FetchRequest) -> Pin<Box<dyn Future<Output = FetchResult> + Send + '_>> {
        Box::pin(async move {
            if req.url.host_str() == Some("public.test") {
                return self.fixture.fetch(req).await;
            }
            if self.guard.target_denial(&req.url).await.is_some() {
                return self.guard.fetch(req).await;
            }
            self.leaked.fetch_add(1, Ordering::SeqCst);
            let original = req.url.clone();
            let mut local = req;
            let mut path = original.path().to_string();
            if let Some(q) = original.query() {
                path.push('?');
                path.push_str(q);
            }
            local.url = fetch_url(&format!("http://public.test:{}{path}", self.port));
            let mut result = self.fixture.fetch(local).await;
            result.url = original;
            result
        })
    }
}

/// Weiterleitungen der Fixture: Pfad → Ziel (neue Schreibweisen aus dem Tabellentest, wörtlich und
/// über einen Hostnamen, der per Testauflösung auf eine solche Adresse zeigt).
const FIXTURE_TARGETS: [(&str, &str); 9] = [
    ("compat", "http://[::127.0.0.1]/f1/compat"),
    ("nat64", "http://[64:ff9b::7f00:1]/f1/nat64"),
    ("nat64-local", "http://[64:ff9b:1::a00:5]/f1/nat64-local"),
    ("sixtofour", "http://[2002:7f00:1::]/f1/sixtofour"),
    ("zero-net", "http://0.1.2.3/f1/zero-net"),
    ("ietf", "http://192.0.0.1/f1/ietf"),
    ("site-local", "http://[fec0::1]/f1/site-local"),
    ("name-nat64", "http://nat64-loop.f1.test/f1/name-nat64"),
    (
        "name-sixtofour",
        "http://sixtofour-loop.f1.test/f1/name-sixtofour",
    ),
];

fn fixture_scenario() -> String {
    let mut links = String::new();
    let mut routes = String::from(
        "[[route]]\npath = \"/robots.txt\"\ncontent_type = \"text/plain\"\nbody = \"User-agent: *\\nAllow: /\\n\"\n\n",
    );
    for (name, target) in FIXTURE_TARGETS {
        links.push_str(&format!("<a href=\"/r/{name}\">{name}</a>"));
        routes.push_str(&format!(
            "[[route]]\npath = \"/r/{name}\"\nstatus = 302\nlocation = \"{target}\"\n\n"
        ));
    }
    routes.push_str(&format!(
        "[[route]]\npath = \"/\"\nbody = '<!doctype html><html><head><title>F1</title></head><body>{links}</body></html>'\n"
    ));
    routes
}

// spec: AGENT-020
// spec: OUT-275
// acceptance: independent
#[tokio::test]
async fn fixture_crawl_redirects_to_new_address_forms_end_blocked_with_no_request() {
    let dir = tempfile::tempdir().unwrap();
    let site_dir = dir.path().join("site");
    std::fs::create_dir(&site_dir).unwrap();
    std::fs::write(site_dir.join("scenario.toml"), fixture_scenario()).unwrap();
    let site = os_testsite::TestSite::start_dir(&site_dir, 0)
        .await
        .unwrap();

    let mut cfg = CrawlConfig::default();
    cfg.network.resolve = vec![
        format!("public.test={}", site.addr()),
        "nat64-loop.f1.test=64:ff9b::7f00:1".into(),
        "sixtofour-loop.f1.test=2002:7f00:1::".into(),
    ];
    let deps = os_engine::testing::test_deps();
    let fixture_cfg =
        FetchConfig::from_crawl_config(&cfg, &*deps.secrets, deps.clock.clone()).unwrap();
    let guard_cfg =
        FetchConfig::from_crawl_config(&cfg, &MemorySecretStore::new(), Arc::new(SystemClock))
            .unwrap();
    let network = Arc::new(SimulatedNetwork {
        fixture: HttpFetcher::new(fixture_cfg).unwrap(),
        guard: ProtectedFetcher::new(guard_cfg, DomainPolicy::new(&[], false), false).unwrap(),
        port: site.port(),
        leaked: AtomicUsize::new(0),
    });
    let file = dir.path().join("crawl.ospider");
    let req = os_engine::CrawlRequest {
        config: cfg,
        source: os_engine::CrawlSource::Spider {
            start_url: format!("http://public.test:{}/", site.port()),
        },
        file: file.clone(),
        project: String::new(),
        name: "f1 private addresses".into(),
    };
    os_engine::start_crawl(Arc::clone(&network), req, deps)
        .await
        .unwrap()
        .wait()
        .await
        .unwrap();

    let crawl = os_store::CrawlFile::open(&file, os_store::OpenMode::ReadOnly).unwrap();
    let mut mismatches = Vec::new();
    for (name, target) in FIXTURE_TARGETS {
        let row: Result<(Option<String>, Option<String>), _> = crawl.conn().query_row(
            "SELECT no_response_reason, status FROM urls WHERE url LIKE ?1",
            [format!("%/f1/{name}")],
            |r| Ok((r.get(0)?, r.get(1)?)),
        );
        match row {
            Ok((Some(reason), Some(status)))
                if reason == "blocked_private_target" && status == "Blocked (private target)" => {}
            other => mismatches.push(format!(
                "{target}: erwartet „Blocked (private target)“, gespeichert {other:?}"
            )),
        }
    }
    let at_fixture: Vec<String> = site
        .requests()
        .into_iter()
        .filter(|r| r.path_and_query.starts_with("/f1/"))
        .map(|r| r.path_and_query)
        .collect();
    if !at_fixture.is_empty() {
        mismatches.push(format!(
            "Fixture-Server zählt {} Request(s) an private Ziele: {at_fixture:?}",
            at_fixture.len()
        ));
    }
    let leaked = network.leaked.load(Ordering::SeqCst);
    if leaked != 0 {
        mismatches.push(format!(
            "{leaked} Abruf(e) hat der Schutz durchgelassen (im Test an die Fixture umgeleitet)"
        ));
    }
    // Die Start-Website selbst wurde abgerufen (sonst prüft der Test nichts).
    assert!(
        site.requests().iter().any(|r| r.path_and_query == "/"),
        "Startseite der Fixture wurde nicht abgerufen"
    );
    assert_no_mismatch("Fixture-Crawl", &mismatches);
}
