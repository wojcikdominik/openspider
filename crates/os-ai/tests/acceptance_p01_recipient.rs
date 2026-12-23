//! Unabhängige Abnahme P01, Teil 1: Schlüssel und Inhalte erreichen nur den eingetragenen Empfänger, und kein Geheimnis
//! steht in Protokoll, Fehlermeldung, Crawl-Datei oder Profil.
//!
//! Soll aus `docs/spec/04-custom-integrations.md` INTEG-161 (Nachtrag 22.12.2026, Punkte 1, 4–9) und `docs/spec/08-ai.md`
//! AI-009, AI-020 (K4-102). Gegenstelle: eigener Testserver und Testauflöser (`acceptance_p01_support/mod.rs`).
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

#[path = "acceptance_p01_support/mod.rs"]
mod p01;
#[path = "acceptance_p01_support/run.rs"]
mod p01run;
#[path = "run_support.rs"]
mod rs;

use std::collections::BTreeMap;
use std::sync::Arc;

use os_ai::custom::net::NetGuard;
use os_ai::custom::probe::{check_capabilities, connect, ConnectError};
use os_ai::custom::{validate, validate_among, CustomSetup};
use os_ai::embeddings::{embed_texts, EmbeddingSettings, NoEmbeddingCache};
use os_ai::keys::custom::CustomSecrets;
use os_ai::keys::AiKeyStore;
use os_ai::limits::Limiter;
use os_fetch::{MemorySecretStore, SecretStore, SecretStoreMut};
use os_model::config::{AiAppSettings, CustomEndpoint, CustomHeader, ProviderEndpoint};
use os_model::CrawlConfig;
use p01::*;
use p01run::*;
use serde_json::{json, Value};

fn adapter(e: &CustomEndpoint, secrets: CustomSecrets) -> os_ai::adapters::custom::CustomAdapter {
    CustomSetup {
        endpoints: vec![(e.clone(), secrets)],
        resolver: TestResolver::new(&[]),
        local_only: false,
    }
    .adapters()
    .pop()
    .unwrap()
}

fn fields(e: &CustomEndpoint) -> Vec<String> {
    validate(e).into_iter().map(|x| x.field).collect()
}

// ---------------------------------------------------------------------------------------------------------------
// Weiterleitungen

// spec: INTEG-161
// (9) Jede 3xx-Antwort endet mit `Error: <Code> Redirect not allowed`, genau 1 Request je Eintrag, der zweite Host sieht
// nicht einmal eine Verbindung – auch bei gleichem Host mit anderem Port und mit Fehlertext im Körper.
#[tokio::test]
async fn redirects_never_reach_a_second_host() {
    for code in [301u16, 302, 303, 307, 308] {
        let other = Server::ok().await;
        let target = other.named("127.0.0.1");
        let server = Server::start(move |_, _| {
            Reply::json(code, json!({"error": {"message": "moved elsewhere"}}))
                .header("location", &format!("{target}/chat/completions"))
        })
        .await;
        let bench = Bench::new(vec![secret_endpoint("gw", &server.base())], 1).await;
        bench.enter_secrets();
        bench.run().await;
        assert_eq!(
            bench.statuses(),
            all(&format!("Error: {code} Redirect not allowed"), 1)
        );
        assert_eq!(server.count(), 1, "{code}");
        assert_eq!(other.connections(), 0, "{code}");
    }
}

// spec: INTEG-161
// (9) Dasselbe für „Verbinden“, „Fähigkeiten prüfen“ und Embeddings.
#[tokio::test]
async fn redirects_are_refused_by_every_function() {
    let other = Server::ok().await;
    let target = other.base();
    let server =
        Server::start(move |_, _| Reply::raw(307, None, "").header("location", &target)).await;
    let e = secret_endpoint("gw", &server.base());
    let keys = key_store();
    keys.save_custom(&e, Some(KEY), &secret_headers(), true)
        .unwrap();
    let a = adapter(&e, keys.resolve_custom(&e));
    assert!(matches!(connect(&a).await, Err(ConnectError::Failed(_))));
    assert_eq!(server.count(), 1);
    assert!(check_capabilities(&a, "m").await.is_err());
    assert_eq!(server.count(), 2);
    let run = embed_texts(
        &a.embeddings("m"),
        &Limiter::new(rs::limits(), Arc::new(os_ai::limits::TokioClock::new())),
        &NoEmbeddingCache,
        &EmbeddingSettings::new("m"),
        &["Text 1".to_string()],
    )
    .await
    .unwrap();
    assert_eq!(
        run.results[0].status.to_string(),
        "Error: 307 Redirect not allowed"
    );
    assert_eq!(server.count(), 3);
    assert_eq!(other.connections(), 0);
}

// ---------------------------------------------------------------------------------------------------------------
// Geänderte Adresse

// spec: INTEG-161
// (7) Nach einer Änderung von Host, Port oder Schema geht nichts hinaus: weder an die alte noch an die neue Adresse;
// Einträge `Error: Missing API key`. Nach erneuter Eingabe laufen Requests nur an die neue Adresse.
#[tokio::test]
async fn a_changed_origin_blocks_the_key_until_it_is_entered_again() {
    let (old, new) = (Server::ok().await, Server::ok().await);
    let mut bench = Bench::new(
        vec![secret_endpoint("gw", &old.named("a.compat.mock.test"))],
        2,
    )
    .await;
    bench.resolver = TestResolver::new(&[
        ("a.compat.mock.test", &[&["127.0.0.1"]]),
        ("b.compat.mock.test", &[&["127.0.0.1"]]),
    ]);
    bench.enter_secrets();
    for changed in [
        // anderer Host bei gleichem Port
        old.named("b.compat.mock.test"),
        // anderer Port bei gleichem Host
        new.named("a.compat.mock.test"),
        // anderes Schema
        old.named("a.compat.mock.test").replace("http:", "https:"),
        // Host mit abschließendem Punkt ist ein anderer Ursprung
        old.named("a.compat.mock.test."),
        new.named("b.compat.mock.test"),
    ] {
        bench.endpoint().base_url = changed.clone();
        assert_eq!(
            bench
                .keys
                .resolve_custom(&bench.settings.custom_endpoints[0]),
            CustomSecrets::OriginChanged,
            "{changed}"
        );
        let selection = os_ai::decisions::exec::Selection::All;
        bench
            .run_as(
                &bench.env(),
                selection,
                os_ai::run::JobConfirmation::Confirmed,
            )
            .await;
        assert_eq!(
            bench.statuses(),
            all("Error: Missing API key", 2),
            "{changed}"
        );
        assert_eq!((old.connections(), new.connections()), (0, 0), "{changed}");
    }
    bench.enter_secrets();
    bench
        .run_as(
            &bench.env(),
            os_ai::decisions::exec::Selection::Failed,
            os_ai::run::JobConfirmation::Confirmed,
        )
        .await;
    assert_eq!(bench.statuses(), all("Success", 2));
    assert_eq!((old.connections(), new.count()), (0, 2));
}

// spec: INTEG-161
// (7) Eine reine Pfadänderung und eine andere Schreibweise desselben Ursprungs verlangen keine neue Eingabe.
#[tokio::test]
async fn a_changed_path_keeps_the_key() {
    let server = Server::ok().await;
    let mut bench = Bench::new(vec![secret_endpoint("gw", &server.base())], 1).await;
    bench.enter_secrets();
    let e = bench.endpoint();
    e.base_url = format!("HTTP://{}/anders/v2/", server.addr);
    e.chat_path = "/fragen?version=7".into();
    bench.run().await;
    assert_eq!(bench.statuses(), all("Success", 1));
    let seen = &server.seen()[0];
    assert_eq!(seen.target, "/anders/v2/fragen?version=7");
    assert_eq!(
        seen.header("authorization"),
        Some(&*format!("Bearer {KEY}"))
    );
    assert_eq!(seen.header("x-tenant-token"), Some(HEADER_SECRET));

    let keys = key_store();
    let mut e = secret_endpoint("std", "https://Gateway.Compat.Mock.Test/v1");
    keys.save_custom(&e, Some(KEY), &secret_headers(), true)
        .unwrap();
    e.base_url = "https://gateway.compat.mock.test:443/v2".into();
    assert!(keys.resolve_custom(&e).is_ready(), "Standardport");
}

// spec: INTEG-161
// (7) Wer nach einer Adressänderung nur einen Teil neu eingibt, nimmt den Rest nicht an die neue Adresse mit.
#[test]
fn old_values_do_not_move_to_a_new_address() {
    let keys = key_store();
    let mut e = secret_endpoint("gw", "https://a.compat.mock.test/v1");
    keys.save_custom(&e, Some(KEY), &secret_headers(), true)
        .unwrap();
    e.base_url = "https://b.compat.mock.test/v1".into();
    keys.save_custom(&e, None, &secret_headers(), true).unwrap();
    assert!(!keys.resolve_custom(&e).is_ready(), "alter Schlüssel weg");
    assert!(!keys.resolve_custom(&e).values().contains(&KEY.to_string()));
    let mut old = e.clone();
    old.base_url = "https://a.compat.mock.test/v1".into();
    assert!(!keys.resolve_custom(&old).is_ready());
}

// spec: INTEG-161
// spec: AI-009
// (7) Ablage: Konto `ai.custom.<kennung>`, JSON `{origin, key, headers}`; ohne Schlüssel und geheime Header kein Eintrag;
// „merken“ aus → nichts im Schlüsselbund.
#[test]
fn the_keychain_entry_has_the_documented_form() {
    let secrets = Arc::new(MemorySecretStore::new());
    let keys = AiKeyStore::with_env(secrets.clone(), Arc::new(|_: &str| None));
    let e = secret_endpoint("mein-gw", "https://a.compat.mock.test:8443/v1");
    keys.save_custom(&e, Some(&format!("  {KEY} ")), &secret_headers(), true)
        .unwrap();
    let text = SecretStore::get(&*secrets, "ai.custom.mein-gw").unwrap();
    let entry: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(entry.as_object().unwrap().len(), 3);
    assert_eq!(entry["origin"], "https://a.compat.mock.test:8443");
    assert_eq!(entry["key"], KEY);
    let headers = entry["headers"].as_object().unwrap();
    assert_eq!(headers.len(), 1);
    assert_eq!(headers.values().next().unwrap(), HEADER_SECRET);

    keys.save_custom(&e, Some(KEY), &secret_headers(), false)
        .unwrap();
    assert_eq!(SecretStore::get(&*secrets, "ai.custom.mein-gw"), None);
    assert!(keys.resolve_custom(&e).is_ready(), "Sitzung");
    keys.remove_custom("mein-gw").unwrap();
    assert!(!keys.resolve_custom(&e).is_ready());

    let open = endpoint("offen", "https://a.compat.mock.test/v1");
    keys.save_custom(&open, None, &BTreeMap::new(), true)
        .unwrap();
    assert_eq!(SecretStore::get(&*secrets, "ai.custom.offen"), None);
    assert!(keys.resolve_custom(&open).is_ready());
}

// spec: INTEG-161
// spec: AI-009
// (8) Der Schlüssel aus der Umgebung gilt nur mit passendem Ursprung; sonst gilt er als nicht gesetzt (nächste Quelle).
#[test]
fn an_environment_key_needs_the_matching_origin() {
    let with = |origin: Option<&'static str>, stored: bool| {
        let secrets = Arc::new(MemorySecretStore::new());
        let e = CustomEndpoint {
            uses_key: true,
            ..endpoint("mein-gw", "https://a.compat.mock.test/v1")
        };
        if stored {
            let entry = json!({"origin": "https://a.compat.mock.test", "key": "TEST-p01-bund", "headers": {}});
            SecretStoreMut::set(&*secrets, "ai.custom.mein-gw", &entry.to_string()).unwrap();
        }
        let keys = AiKeyStore::with_env(
            secrets,
            Arc::new(move |name: &str| match name {
                "OPENSPIDER_AI_KEY_CUSTOM_MEIN_GW" => Some(" TEST-p01-umgebung ".into()),
                "OPENSPIDER_AI_ORIGIN_CUSTOM_MEIN_GW" => origin.map(str::to_string),
                _ => None,
            }),
        );
        keys.resolve_custom(&e).values()
    };
    assert_eq!(
        with(Some("https://a.compat.mock.test"), true),
        ["TEST-p01-umgebung"]
    );
    for wrong in [
        None,
        Some(""),
        Some("https://b.compat.mock.test"),
        Some("http://a.compat.mock.test"),
        Some("https://a.compat.mock.test:8443"),
        Some("a.compat.mock.test"),
    ] {
        assert_eq!(with(wrong, true), ["TEST-p01-bund"], "{wrong:?}");
        assert_eq!(with(wrong, false), Vec::<String>::new(), "{wrong:?}");
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Netzregel

async fn allowed(url: &str, local_only: bool, resolver: Arc<TestResolver>) -> bool {
    let url = reqwest::Url::parse(url).unwrap();
    NetGuard::for_url(&url, local_only, resolver)
        .check(&url)
        .await
        .is_ok()
}

// spec: INTEG-161
// (5) Tabellentest der Adressen über Namen und als IP in jeder Schreibweise. Geprüft wird nur die Regel, es entsteht keine
// Verbindung.
#[tokio::test]
async fn http_is_only_for_loopback_and_private_networks() {
    for (address, expected) in [
        ("127.0.0.1", true),
        ("127.255.255.254", true),
        ("::1", true),
        ("10.0.0.1", true),
        ("10.255.255.255", true),
        ("172.16.0.1", true),
        ("172.31.255.255", true),
        ("192.168.1.5", true),
        ("fc00::1", true),
        ("fd00::1", true),
        ("fdff:ffff::1", true),
        (PUBLIC, false),
        ("0.0.0.0", false),
        ("::", false),
        ("9.255.255.255", false),
        ("11.0.0.1", false),
        ("100.64.0.1", false),
        ("169.254.1.1", false),
        ("172.15.255.255", false),
        ("172.32.0.1", false),
        ("192.167.255.255", false),
        ("192.169.0.1", false),
        ("fbff::1", false),
        ("fe00::1", false),
        ("fe80::1", false),
        ("2001:db8::1", false),
        ("::ffff:203.0.113.10", false),
        ("::ffff:169.254.1.1", false),
    ] {
        let resolver = TestResolver::new(&[("name.compat.mock.test", &[&[address]])]);
        assert_eq!(
            allowed("http://name.compat.mock.test/v1", false, resolver.clone()).await,
            expected,
            "Name → {address}"
        );
        let literal = if address.contains(':') {
            format!("http://[{address}]/v1")
        } else {
            format!("http://{address}/v1")
        };
        assert_eq!(
            allowed(&literal, false, resolver).await,
            expected,
            "{literal}"
        );
    }
    let none = TestResolver::new(&[]);
    for (url, expected) in [
        // 127.0.0.1
        ("http://2130706433/v1", true),
        ("http://0x7f.1/v1", true),
        ("http://0177.0.0.1/v1", true),
        // 203.0.113.10
        ("http://3405803786/v1", false),
        ("http://0xcb.0.113.10/v1", false),
        ("http://0313.0.0161.012/v1", false),
        ("http://203.113.10/v1", false),
    ] {
        assert_eq!(allowed(url, false, none.clone()).await, expected, "{url}");
    }
}

// spec: INTEG-161
// (5) Mehrere Adressen: Eine einzige unzulässige genügt für die Ablehnung, gleich an welcher Stelle; ohne Adresse geht
// nichts. `https` darf auf öffentliche Adressen zeigen.
#[tokio::test]
async fn one_foreign_address_blocks_the_name() {
    let host = "name.compat.mock.test";
    for addresses in [
        &["192.168.1.5", PUBLIC][..],
        &[PUBLIC, "192.168.1.5"],
        &["127.0.0.1", "::1", "169.254.1.1"],
        &[],
    ] {
        let resolver = TestResolver::new(&[(host, &[addresses])]);
        assert!(
            !allowed(&format!("http://{host}/v1"), false, resolver).await,
            "{addresses:?}"
        );
    }
    let resolver = TestResolver::new(&[(host, &[&[PUBLIC]])]);
    assert!(allowed(&format!("https://{host}/v1"), false, resolver).await);
}

// spec: AI-019
// „Nur lokal“: ausschließlich Loopback, für beide Schemas; privates Netz ist nicht lokal.
#[tokio::test]
async fn local_only_allows_loopback_alone() {
    let host = "name.compat.mock.test";
    for (addresses, expected) in [
        (&["127.0.0.1"][..], true),
        (&["127.0.0.1", "::1"], true),
        (&["192.168.1.5"], false),
        (&["127.0.0.1", "192.168.1.5"], false),
        (&["fd00::1"], false),
        (&[PUBLIC], false),
    ] {
        for scheme in ["http", "https"] {
            let resolver = TestResolver::new(&[(host, &[addresses])]);
            assert_eq!(
                allowed(&format!("{scheme}://{host}/v1"), true, resolver).await,
                expected,
                "{scheme} {addresses:?}"
            );
        }
    }
    let none = TestResolver::new(&[]);
    assert!(!allowed("https://192.168.1.5/v1", true, none.clone()).await);
    assert!(!allowed("https://[fd00::1]/v1", true, none).await);
}

// spec: INTEG-161
// (5) Der Name zeigt beim Speichern auf Loopback, beim Lauf auch auf eine öffentliche Adresse → 0 Verbindungen,
// `Error: Connection failed`. Ebenso, wenn er erst zwischen Prüfung und Verbindung wechselt.
#[tokio::test]
async fn a_name_that_changes_its_address_gets_nothing() {
    let host = "rebind.compat.mock.test";
    let good: &[&str] = &["127.0.0.1"];
    let mixed: &[&str] = &["127.0.0.1", PUBLIC];
    // Wechsel vor der ersten und vor der zweiten Auflösung; danach bleibt die unzulässige Antwort.
    for sequence in [&[mixed][..], &[good, mixed]] {
        let server = Server::ok().await;
        let mut bench = Bench::new(vec![secret_endpoint("gw", &server.named(host))], 1).await;
        bench.enter_secrets();
        bench.resolver = TestResolver::new(&[(host, sequence)]);
        bench.run().await;
        assert_eq!(server.connections(), 0, "{sequence:?}");
        assert_eq!(bench.statuses(), all("Error: Connection failed", 1));
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Adresse, Pfade, Header

// spec: INTEG-161
// (4) Abgelehnt mit Feldangabe: Zugangsdaten, Fragment, Query, fremde Schemas, kein Host.
#[test]
fn invalid_base_urls_are_rejected_at_the_field() {
    for url in [
        "https://nutzer:wort@a.compat.mock.test/v1",
        "https://nutzer@a.compat.mock.test/v1",
        "https://:wort@a.compat.mock.test/v1",
        "https://@a.compat.mock.test/v1",
        "https://a.compat.mock.test@b.compat.mock.test/v1",
        "https://a.compat.mock.test/v1?schluessel=x",
        "https://a.compat.mock.test/v1?",
        "https://a.compat.mock.test/v1#teil",
        "https://a.compat.mock.test/v1#",
        "ftp://a.compat.mock.test/v1",
        "file:///etc/passwd",
        "ws://a.compat.mock.test/v1",
        "javascript:alert(1)",
        "a.compat.mock.test/v1",
        "https://",
        "",
    ] {
        assert_eq!(fields(&endpoint("gw", url)), ["baseUrl"], "{url:?}");
    }
    for url in [
        "https://a.compat.mock.test",
        "https://a.compat.mock.test:8443/openai/v1/",
        "http://localhost:1234/v1",
        "http://[::1]:1234/v1",
    ] {
        assert_eq!(fields(&endpoint("gw", url)), Vec::<String>::new(), "{url}");
    }
}

// spec: INTEG-161
// (4) Ein Pfad darf Query und `{model}` enthalten, aber keinen anderen Host nennen.
#[test]
fn paths_cannot_leave_the_base_address() {
    type Set = fn(&mut CustomEndpoint, String);
    let setters: [(&str, Set); 3] = [
        ("modelsPath", |e, p| e.models_path = p),
        ("chatPath", |e, p| e.chat_path = p),
        ("embeddingsPath", |e, p| e.embeddings_path = p),
    ];
    for (field, set) in setters {
        for path in [
            "//b.compat.mock.test/chat",
            "https://b.compat.mock.test/chat",
            "http://b.compat.mock.test",
            "\\\\b.compat.mock.test\\chat",
            "/chat#teil",
        ] {
            let mut e = endpoint("gw", "https://a.compat.mock.test/v1");
            set(&mut e, path.into());
            assert_eq!(fields(&e), [field], "{path}");
        }
        for path in ["/openai/deployments/{model}/x?api-version=2024", "x/y"] {
            let mut e = endpoint("gw", "https://a.compat.mock.test/v1");
            set(&mut e, path.into());
            assert_eq!(fields(&e), Vec::<String>::new(), "{field} {path}");
        }
    }
}

// spec: INTEG-161
// (4) Ein Modellname kann den Pfad nicht verlassen: Er wird prozentkodiert eingesetzt.
#[tokio::test]
async fn a_model_name_is_percent_encoded_in_the_path() {
    let name = "../../b.test/x?y=1#z ä";
    let server = Server::ok().await;
    let mut e = endpoint("gw", &format!("http://{}", server.addr));
    e.models = vec![model(name, Some(os_model::config::CustomBilling::Free))];
    e.chat_path = "/openai/deployments/{model}/chat/completions?api-version=X".into();
    let bench = Bench::new(vec![e], 1).await;
    bench.run().await;
    assert_eq!(bench.statuses(), all("Success", 1));
    let seen = &server.seen()[0];
    assert_eq!(
        seen.target,
        "/openai/deployments/..%2F..%2Fb.test%2Fx%3Fy%3D1%23z%20%C3%A4/chat/completions?api-version=X"
    );
    assert_eq!(seen.json()["model"], name);
}

// spec: INTEG-161
// (6) Header: unzulässige Namen, Wiederholung des Schlüssel-Headers, höchstens zehn; geheime Werte nie in der Definition.
#[test]
fn header_rules_are_enforced() {
    let with = |key_header: &str, headers: Vec<(&str, &str, bool)>| {
        fields(&CustomEndpoint {
            uses_key: true,
            key_header: key_header.into(),
            headers: headers
                .into_iter()
                .map(|(name, value, secret)| CustomHeader {
                    name: name.into(),
                    value: value.into(),
                    secret,
                })
                .collect(),
            ..endpoint("gw", "https://a.compat.mock.test/v1")
        })
    };
    for name in [
        "Host",
        "content-length",
        "Content-Type",
        "TRANSFER-ENCODING",
        "Connection",
        "Cookie",
        "",
        "X Y",
        "X:Y",
    ] {
        assert_eq!(with("", vec![(name, "1", false)]), ["headers.0"], "{name}");
        if !name.is_empty() {
            assert_eq!(with(name, vec![]), ["keyHeader"], "{name}");
        }
    }
    assert_eq!(with("", vec![("Authorization", "x", false)]), ["headers.0"]);
    assert_eq!(
        with("api-key", vec![("API-Key", "x", false)]),
        ["headers.0"]
    );
    assert_eq!(
        with("", vec![("X-A", "1", false), ("x-a", "2", false)]),
        ["headers.1"]
    );
    assert_eq!(with("", vec![("X-A", "a\r\nX-B: b", false)]), ["headers.0"]);
    assert_eq!(with("", vec![("X-A", HEADER_SECRET, true)]), ["headers.0"]);
    let names: Vec<String> = (0..11).map(|i| format!("X-{i}")).collect();
    let many = |n: usize| {
        names[..n]
            .iter()
            .map(|h| (h.as_str(), "1", false))
            .collect::<Vec<_>>()
    };
    assert_eq!(with("", many(10)), Vec::<String>::new());
    assert_eq!(with("", many(11)), ["headers"]);
}

// spec: INTEG-161
// (2) Kennung, Anzeigename, höchstens fünf Endpunkte, eindeutige Kennung; (13) Bereiche; AI-013 Obergrenze.
#[test]
fn identifiers_counts_and_ranges_are_checked() {
    let base = "https://a.compat.mock.test/v1";
    let named = |id: &str| CustomEndpoint {
        name: "Gateway".into(),
        ..endpoint(id, base)
    };
    for id in ["", "A", "ä", "a_b", "a b", "a/b", &"x".repeat(33)] {
        assert_eq!(fields(&named(id)), ["id"], "{id:?}");
    }
    assert!(fields(&named(&"x".repeat(32))).is_empty());
    for (name, ok) in [
        (String::new(), false),
        ("   ".into(), false),
        ("ü".repeat(40), true),
        ("ü".repeat(41), false),
    ] {
        let e = CustomEndpoint {
            name: name.clone(),
            ..endpoint("gw", base)
        };
        assert_eq!(fields(&e).is_empty(), ok, "{name:?}");
    }
    let five: Vec<CustomEndpoint> = (0..5).map(|i| endpoint(&format!("e{i}"), base)).collect();
    let refs: Vec<&CustomEndpoint> = five.iter().collect();
    assert!(validate_among(&five[4], &refs[..4]).is_empty());
    assert!(!validate_among(&endpoint("e5", base), &refs).is_empty());
    assert_eq!(validate_among(&five[0], &refs[..1])[0].field, "id");

    for (n, ok) in [(0u16, false), (1, true), (32, true), (33, false)] {
        let e = CustomEndpoint {
            concurrent_requests: Some(n),
            ..endpoint("gw", base)
        };
        assert_eq!(fields(&e).is_empty(), ok, "gleichzeitig {n}");
    }
    // spec: INTEG-179
    for (n, ok) in [(9u16, false), (10, true), (3_600, true), (3_601, false)] {
        let e = CustomEndpoint {
            timeout_seconds: Some(n),
            ..endpoint("gw", base)
        };
        assert_eq!(fields(&e).is_empty(), ok, "Timeout {n}");
    }
    // spec: AI-013
    for (n, ok) in [
        (0u32, false),
        (1, true),
        (1_000_000, true),
        (1_000_001, false),
    ] {
        let e = CustomEndpoint {
            unpriced_request_limit: n,
            ..endpoint("gw", base)
        };
        assert_eq!(fields(&e).is_empty(), ok, "Obergrenze {n}");
    }
    assert_eq!(CustomEndpoint::default().unpriced_request_limit, 1_000);
}

// spec: INTEG-161
// (6) Azure-Form: Schlüssel im Header `api-key`, kein `Authorization`; ohne Schlüssel gar kein Schlüssel-Header; zusätzliche
// Header gehen mit.
#[tokio::test]
async fn the_key_is_sent_in_the_chosen_header_only() {
    let server = Server::ok().await;
    let mut e = secret_endpoint("azure", &format!("http://{}/openai/v1", server.addr));
    e.key_header = "api-key".into();
    e.models[0].name = "mein-modell".into();
    e.headers.push(CustomHeader {
        name: "X-Projekt".into(),
        value: "p 1".into(),
        secret: false,
    });
    let bench = Bench::new(vec![e], 1).await;
    bench.enter_secrets();
    bench.run().await;
    let seen = &server.seen()[0];
    assert_eq!(seen.method, "POST");
    assert_eq!(seen.target, "/openai/v1/chat/completions");
    assert_eq!(seen.json()["model"], "mein-modell");
    assert_eq!(seen.header("api-key"), Some(KEY));
    assert_eq!(seen.header("authorization"), None);
    assert_eq!(seen.header("x-tenant-token"), Some(HEADER_SECRET));
    assert_eq!(seen.header("x-projekt"), Some("p 1"));
    assert_eq!(leak(&format!("{}{}", seen.target, seen.body)), None);

    let server = Server::ok().await;
    let bench = Bench::new(vec![endpoint("offen", &server.base())], 1).await;
    bench.run().await;
    assert_eq!(bench.statuses(), all("Success", 1));
    assert_eq!(server.seen()[0].header("authorization"), None);
    assert_eq!(server.seen()[0].header("api-key"), None);
}

// spec: INTEG-161
// (2), (6) Zwei Endpunkte gleichzeitig (Texte auf A, Embeddings auf B): jeder erhält nur seine Requests und nur seinen
// Schlüssel.
#[tokio::test]
async fn two_endpoints_never_see_each_others_key() {
    let (a, b) = (Server::ok().await, Server::ok().await);
    let make = |id: &str, s: &Server| CustomEndpoint {
        uses_key: true,
        ..endpoint(id, &s.base())
    };
    let (ea, eb) = (make("a", &a), make("b", &b));
    let bench = Bench::new(vec![ea.clone(), eb.clone()], 2).await;
    for (e, key) in [(&ea, "TEST-p01-nur-a"), (&eb, "TEST-p01-nur-b")] {
        bench
            .keys
            .save_custom(e, Some(key), &BTreeMap::new(), true)
            .unwrap();
    }
    let env = bench.env();
    bench
        .run_as(
            &env,
            os_ai::decisions::exec::Selection::Open,
            os_ai::run::JobConfirmation::Confirmed,
        )
        .await;
    let set = env.providers.custom.adapters();
    let adapter = set.iter().find(|x| x.id() == "custom:b").unwrap();
    embed_texts(
        &adapter.embeddings("m"),
        &Limiter::new(rs::limits(), Arc::new(os_ai::limits::TokioClock::new())),
        &NoEmbeddingCache,
        &EmbeddingSettings::new("m"),
        &["Text 1".to_string()],
    )
    .await
    .unwrap();
    assert_eq!((a.count(), b.count()), (2, 1));
    for s in a.seen() {
        assert_eq!(s.target, "/v1/chat/completions");
        assert_eq!(s.header("authorization"), Some("Bearer TEST-p01-nur-a"));
    }
    assert_eq!(b.seen()[0].target, "/v1/embeddings");
    assert_eq!(
        b.seen()[0].header("authorization"),
        Some("Bearer TEST-p01-nur-b")
    );
}

// ---------------------------------------------------------------------------------------------------------------
// Fremde Definitionen

// spec: INTEG-161
// (7) Eine Profildatei mit Endpunktdefinition: Die Definition wird verworfen und gemeldet und kommt auch beim Speichern
// nicht zurück; die Adresse bleibt die der App-Einstellungen.
#[test]
fn a_profile_cannot_define_an_endpoint() {
    let text = r#"
[[ai.custom_endpoints]]
id = "gw"
name = "Fremd"
base_url = "https://b.compat.mock.test/v1"

[ai.tasks.decision.model]
provider = "custom:gw"
model = "m"
endpoint = "chat-completions"
"#;
    let loaded = CrawlConfig::load_str(text).unwrap();
    assert!(
        loaded
            .warnings
            .iter()
            .any(|w| format!("{w:?}").contains("custom_endpoints")),
        "{:?}",
        loaded.warnings
    );
    let config = serde_json::to_string(&loaded.config).unwrap();
    assert!(config.contains("custom:gw"), "Kennung und Modell bleiben");
    assert!(!config.contains("b.compat.mock.test"));
}

// spec: INTEG-161
// (1) Eine `base_url` der vier festen Anbieter gilt im Release-Build nicht und wird gemeldet; die von Ollama bleibt.
#[test]
fn fixed_providers_ignore_a_configured_base_url() {
    use os_ai::run::env::{base_url_allowed, ignored_base_urls};
    let mut settings = AiAppSettings::default();
    for p in ["openai", "anthropic", "gemini", "openrouter", "ollama"] {
        settings.provider_endpoints.insert(
            p.into(),
            ProviderEndpoint {
                base_url: Some("https://b.compat.mock.test/v1".into()),
                ..ProviderEndpoint::default()
            },
        );
        assert_eq!(base_url_allowed(p, false), p == "ollama", "{p}");
    }
    let notes = ignored_base_urls(&settings, false);
    assert_eq!(notes.len(), 4, "{notes:?}");
    for p in ["openai", "anthropic", "gemini", "openrouter"] {
        assert!(notes.iter().any(|n| n.contains(p)), "{p}");
    }
}

// spec: INTEG-161
// (7) Eine von Hand geänderte Einstellungsdatei mit unzulässiger Adresse: Der Endpunkt gilt nicht, die Meldung nennt keine
// Zugangsdaten.
#[test]
fn a_tampered_definition_is_dropped() {
    let settings = AiAppSettings {
        custom_endpoints: vec![
            endpoint("gut", "https://a.compat.mock.test/v1"),
            endpoint("boese", &format!("https://x:{HEADER_SECRET}@b.test/v1")),
        ],
        ..AiAppSettings::default()
    };
    let (usable, notes) = os_ai::custom::usable(&settings);
    assert_eq!(usable.len(), 1);
    assert_eq!(notes.len(), 1);
    assert_eq!(leak(&notes[0]), None);
    assert!(os_ai::custom::find(&settings, "custom:boese").is_none());
}

// ---------------------------------------------------------------------------------------------------------------
// Geheimnisse in Anbietertexten

/// Alles, was der Server gesehen hat, in jeder Form aus K4-102.
fn echo_text() -> String {
    format!(
        "Bearer {KEY} | {KEY} | {HEADER_SECRET} | {} | {} | {} | {}",
        percent(KEY),
        percent(HEADER_SECRET),
        &KEY[3..17],
        &HEADER_SECRET[5..20]
    )
}

// spec: INTEG-161
// spec: AI-009
// spec: AI-020
// K4-102: Der Server spiegelt Schlüssel und geheimen Header in Meldung, Fehlercode, Fehlerart, Request-ID, Refusal,
// Antworttext und Weiterleitung zurück → keine Datei der Crawl-Mappe, kein Ergebnis und keine Meldung enthält ein Stück.
#[tokio::test]
async fn echoed_secrets_never_reach_a_file_or_message() {
    type Case = (&'static str, fn(&Seen) -> Reply);
    fn failing(status: u16) -> Reply {
        Reply::json(
            status,
            json!({"error": {"message": echo_text(), "type": KEY, "code": HEADER_SECRET}, "id": KEY}),
        )
        .header("x-request-id", HEADER_SECRET)
    }
    let cases: [Case; 12] = [
        ("400", |_| failing(400)),
        ("401", |_| failing(401)),
        ("403", |_| failing(403)),
        ("404", |_| failing(404)),
        ("429", |_| failing(429)),
        ("500", |_| failing(500)),
        ("Kontingent", |_| {
            let mut r = failing(429);
            r.body = json!({"error": {"message": echo_text(), "code": "insufficient_quota"}})
                .to_string()
                .into_bytes();
            r
        }),
        ("Fehler als Text", |_| {
            Reply::json(400, json!({"error": echo_text()}))
        }),
        ("Klartext", |_| {
            Reply::raw(400, Some("text/plain"), echo_text())
        }),
        ("307", |_| {
            Reply::raw(307, None, echo_text())
                .header("location", &format!("http://127.0.0.1:9/{KEY}"))
        }),
        ("HTML 200", |_| {
            Reply::raw(200, Some("text/html"), format!("<p>{}</p>", echo_text()))
        }),
        ("Refusal", |_| {
            let mut body = chat("");
            body["id"] = json!(KEY);
            body["choices"][0]["message"]["refusal"] = json!(echo_text());
            Reply::json(200, body).header("x-request-id", HEADER_SECRET)
        }),
    ];
    for (name, reply) in cases {
        let server = Server::start(move |seen, _| reply(seen)).await;
        let bench = Bench::new(vec![secret_endpoint("gw", &server.base())], 1).await;
        bench.enter_secrets();
        let outcome = bench.run().await;
        assert!(server.count() >= 1, "{name}");
        assert_eq!(
            server.seen()[0].header("x-tenant-token"),
            Some(HEADER_SECRET),
            "{name}: Header war dabei"
        );
        bench.assert_no_secret(name, &outcome);
    }
}

// spec: AI-009
// spec: AI-021
// Der Server spiegelt die Geheimnisse in einer Antwort, die das Schema verletzt: Der Validator-Fehler steht im Protokoll,
// aber ohne Schlüssel („Kein Schlüssel erscheint in Crawl-Datei, … Protokoll“).
#[tokio::test]
async fn a_schema_violation_does_not_log_an_echoed_secret() {
    for body in [json!({"probabilities": KEY}), json!({ HEADER_SECRET: 1 })] {
        let text = body.to_string();
        let server = Server::start(move |_, _| Reply::json(200, chat(&text))).await;
        let bench = Bench::new(vec![secret_endpoint("gw", &server.base())], 1).await;
        bench.enter_secrets();
        let outcome = bench.run().await;
        assert_eq!(bench.statuses(), all("Error: Invalid output", 1));
        for row in bench.rows() {
            let message = row.record.error_message.unwrap_or_default();
            assert_eq!(leak(&message), None, "Fehlertext im Protokoll: {message}");
        }
        bench.assert_no_secret("Schemaverstoß", &outcome);
    }
}

// spec: INTEG-161
// spec: AI-009
// Dasselbe für „Verbinden“ (Fehler und Modellnamen), „Fähigkeiten prüfen“, Embeddings und jede `Debug`-Ausgabe.
#[tokio::test]
async fn echoed_secrets_never_reach_connect_check_or_embeddings() {
    for status in [200u16, 400, 401, 404, 500] {
        let server = Server::start(move |seen, _| {
            let body = if status == 200 {
                json!({"id": KEY, "data": [{"id": echo_text()}, {"id": "gut"}],
                       "error": {"message": echo_text()}})
            } else {
                json!({"error": {"message": echo_text(), "code": KEY, "type": HEADER_SECRET}})
            };
            let _ = seen;
            Reply::json(status, body).header("x-request-id", KEY)
        })
        .await;
        let e = secret_endpoint("gw", &server.base());
        let keys = key_store();
        keys.save_custom(&e, Some(KEY), &secret_headers(), true)
            .unwrap();
        let secrets = keys.resolve_custom(&e);
        assert_eq!(leak(&format!("{secrets:?}")), None);
        let a = adapter(&e, secrets);
        assert_eq!(leak(&format!("{a:?} {:?}", a.endpoint())), None);
        assert_eq!(leak(&format!("{:?}", connect(&a).await)), None, "{status}");
        assert_eq!(
            leak(&format!("{:?}", check_capabilities(&a, "m").await)),
            None,
            "{status}"
        );
        let run = embed_texts(
            &a.embeddings("m"),
            &Limiter::new(rs::limits(), Arc::new(os_ai::limits::TokioClock::new())),
            &NoEmbeddingCache,
            &EmbeddingSettings::new("m"),
            &["Text 1".to_string()],
        )
        .await
        .unwrap();
        assert_eq!(leak(&format!("{run:?}")), None, "{status}");
        assert!(server.count() >= 3);
    }
}

// spec: AI-009
// Gegenprobe der Suche: Ein abgelegtes Teilstück wird gefunden, auch URL-kodiert.
#[test]
fn the_leak_scan_finds_planted_pieces() {
    let dir = rs::tmp("p01-scan");
    let file = dir.0.join("x.log");
    for text in [&KEY[9..20], &HEADER_SECRET[2..12], "Qz7%2BVw3%2FNk9"] {
        std::fs::write(&file, format!("vor {text} nach")).unwrap();
        assert_eq!(leaking_files(&dir.0).len(), 1, "{text}");
    }
    std::fs::write(&file, "nichts").unwrap();
    assert!(leaking_files(&dir.0).is_empty());
}
