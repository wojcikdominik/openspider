//! Unabhängige Abnahme E01/E02, Teil 2: veraltete Vektoren – geänderter Text, Modell, Dimension, Adresse eines Endpunkts, Übernahme
//! aus einer anderen Datei, Pause, Abbruch, Fortsetzen ohne doppelte Anfragen.
//!
//! Soll nur aus `docs/spec/04-custom-integrations.md` INTEG-180, INTEG-181 (Nachtrag Punkt 6), INTEG-187, INTEG-188 und
//! `docs/spec/08-ai.md` AI-008, AI-015, AI-020 (K4-13).
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

mod acceptance_e_support;
#[path = "../../os-ai/tests/acceptance_p01_support/mod.rs"]
mod p01;

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use acceptance_e_support::*;
use p01::Server;
use serde_json::{json, Value};

/// Eine Seite ist überall ohne Vektor: Tab, Partner anderer, Suche, Diagramm und Export.
async fn assert_without_vector(bench: &Bench, path: &str, what: &str) {
    let address = url(path);
    let scores = bench.scores().await;
    let s = &scores[&address];
    assert_eq!(
        (s.score, s.relevance, s.closest.as_str()),
        (None, None, ""),
        "{what}: Tab"
    );
    assert!(
        scores.values().all(|s| s.closest != address),
        "{what}: Partner einer anderen Seite"
    );
    assert!(
        !bench.addresses(SIMILAR).await.contains(&address),
        "{what}: Filter"
    );
    assert!(
        !bench.addresses(LOW).await.contains(&address),
        "{what}: Filter"
    );
    let found = bench.search("FRAGE1", Some(0.0)).await;
    assert!(found.iter().all(|h| h.0 != address), "{what}: Suche");
    let (_, rows) = bench.bulk("AI:Embeddings").await;
    assert!(
        rows.iter().all(|r| r[0] != address),
        "{what}: Vektor-Export"
    );
    let (_, rows) = bench.bulk("Content:Semantically Similar").await;
    assert!(
        rows.iter().all(|r| r[0] != address && r[1] != address),
        "{what}: Paare"
    );
    assert!(!diagram(bench).await.contains(&address), "{what}: Diagramm");
}

/// Adressen des Cluster-Diagramms.
async fn diagram(bench: &Bench) -> BTreeSet<String> {
    let id = call(
        &bench.app,
        "viz.open",
        json!({"kind": "contentCluster", "rootUrlId": null}),
    )
    .await["snapshotId"]
        .clone();
    outcome(&bench.app, "viz.cluster", json!({"snapshotId": id}))
        .await
        .unwrap_or_else(|e| panic!("viz.cluster: {e:?}"));
    let r = call(&bench.app, "viz.clusterResult", json!({"snapshotId": id})).await;
    r["addresses"]
        .as_array()
        .unwrap()
        .iter()
        .map(text)
        .collect()
}

// spec: INTEG-181
// spec: INTEG-180
// Nachtrag 22.12.2026, Punkt 6: Text geändert und neu gecrawlt → nach der Analyse ist die Seite überall ohne Vektor, B nennt sie nicht
// mehr. Ein Lauf sendet nur den neuen Text; danach gelten die neuen Werte. Ein neuer Abruf mit gleichem Text kostet nichts.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_changed_text_makes_only_its_own_vector_stale() {
    changed_text(true).await;
}

// spec: INTEG-181
// spec: INTEG-180
// Dasselbe mit „KI-Eingaben speichern“ aus: Der Text kommt aus dem gespeicherten HTML.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_changed_text_from_stored_html_makes_only_its_own_vector_stale() {
    changed_text(false).await;
}

async fn changed_text(store_inputs: bool) {
    let server = provider(&book(shoes())).await;
    let site = Site::new(&shoe_pages()).await;
    let bench = start(&openai(&server), &["openai"]);
    let mut cfg = config(&site);
    cfg.ai.store_inputs.0 = store_inputs;
    bench.crawl(&cfg).await;
    bench.consent().await;
    bench.run().await;
    assert_eq!(
        bench.scores().await[&url("/schuh-b.html")].closest,
        url("/schuh-a.html")
    );

    site.write(&page("/schuh-a.html", "STEUER Jetzt über Abgaben"));
    bench.recrawl("/schuh-a.html").await;
    bench.analyse().await;
    let n = requests(&server).len();
    assert_without_vector(&bench, "/schuh-a.html", "neuer Text").await;
    assert_eq!(
        bench.scores().await[&url("/schuh-b.html")].closest,
        url("/schuh-c.html")
    );
    let d = call(
        &bench.app,
        "detail.duplicates",
        json!({"urlId": bench.id("/schuh-a.html"), "kind": "semantic"}),
    )
    .await;
    assert_eq!(d["partners"], json!([]));
    assert!(
        !text(&d["text"]).contains("Abgaben"),
        "nicht gesendeter Text: {}",
        d["text"]
    );

    let queries = requests(&server).len();
    assert_eq!(queries, n + 1, "nur die Suchanfrage der Prüfung");
    bench.run().await;
    let new: Vec<String> = requests(&server)[queries..]
        .iter()
        .flat_map(inputs)
        .collect();
    assert_eq!(new, ["STEUER Jetzt über Abgaben"]);
    let scores = bench.scores().await;
    assert_eq!(scores[&url("/schuh-a.html")].closest, url("/steuer.html"));

    // Neuer Abruf ohne Änderung am Text, aber mit neuem Title.
    site.write(&page("/schuh-b.html", "SCHUHB Laufschuhe mit viel Dämpfung").title("Neu"));
    bench.recrawl("/schuh-b.html").await;
    let before = requests(&server).len();
    bench.run().await;
    assert_eq!(requests(&server).len(), before);
    assert_eq!(
        bench.scores().await[&url("/schuh-b.html")].closest,
        url("/schuh-c.html")
    );
}

// spec: INTEG-180
// spec: INTEG-188
// Zweiter Lauf und neue Analyse: 0 Anfragen. Modellwechsel → neue Vektoren, eigene Werte; zurück ohne Anfrage → Werte des früheren
// Satzes. Beide Sätze bleiben gespeichert und werden nie vermischt, auch nicht bei gleicher Dimension.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn switching_the_model_keeps_both_sets_apart() {
    let first = provider(&book(shoes())).await;
    // Beim zweiten Modell sind A und die Steuerseite gleich, alles andere weit weg.
    let mut other = shoes();
    let a = other["SCHUHA"].clone();
    other.insert("STEUER".into(), a);
    for (i, w) in ["SCHUHB", "SCHUHC"].iter().enumerate() {
        let mut v = vec![0.0; DIM];
        v[9 + i] = 1.0;
        other.insert(w.to_string(), v);
    }
    let second = provider(&book(other)).await;
    let site = Site::new(&shoe_pages()).await;
    let bench = start(
        &settings(|s| {
            at(s, "openai", first.base());
            s.ai_app.custom_endpoints = vec![custom("test", &second)];
        }),
        &["openai"],
    );
    bench.crawl(&config(&site)).await;
    bench.consent().await;
    bench.run().await;
    let before = bench.scores().await;
    bench.run().await;
    bench.analyse().await;
    assert_eq!(
        requests(&first).len(),
        1,
        "nichts geändert, nichts gesendet"
    );

    bench.edit(|c| choose(c, "custom:test", "e")).await;
    // Vor dem Lauf gibt es für dieses Modell keinen Vektor; Werte des anderen Satzes dürfen nicht als seine erscheinen.
    bench.analyse().await;
    assert_eq!(
        bench.scores().await[&url("/schuh-a.html")].score,
        None,
        "fremder Satz"
    );
    bench.consent().await;
    bench.run().await;
    let own = bench.scores().await;
    assert_eq!(own[&url("/schuh-a.html")].closest, url("/steuer.html"));
    assert_eq!(
        bench.addresses(SIMILAR).await,
        [url("/schuh-a.html"), url("/steuer.html")]
    );
    assert_eq!(bench.sets().len(), 2);

    let (n1, n2) = (requests(&first).len(), requests(&second).len());
    bench
        .edit(|c| choose(c, "openai", "text-embedding-3-small"))
        .await;
    bench.run().await;
    let back = bench.scores().await;
    assert_eq!(
        (requests(&first).len(), requests(&second).len()),
        (n1, n2),
        "zurück ohne Anfrage"
    );
    for path in ["/schuh-a.html", "/schuh-b.html", "/steuer.html"] {
        let (b, a) = (&back[&url(path)], &before[&url(path)]);
        assert_eq!(
            (b.closest.as_str(), b.score, b.relevance),
            (a.closest.as_str(), a.score, a.relevance),
            "{path}"
        );
    }
}

// spec: INTEG-180
// spec: INTEG-185
// Klarstellung 23.12.2026 (1): Nach einer Adressänderung des eigenen Endpunkts gelten seine Vektoren als veraltet. Keine Suche mischt
// Anfrage und Seiten zweier Adressen; ein Lauf rechnet alle Seiten bei der neuen Adresse neu.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_new_address_of_the_endpoint_makes_its_vectors_stale() {
    let (old, new) = (
        provider(&book(shoes())).await,
        provider(&book(shoes())).await,
    );
    let site = Site::new(&shoe_pages()).await;
    let bench = start(
        &settings(|s| s.ai_app.custom_endpoints = vec![custom("test", &old)]),
        &[],
    );
    let mut cfg = config(&site);
    choose(&mut cfg, "custom:test", "e");
    bench.crawl(&cfg).await;
    bench.consent().await;
    bench.run().await;
    assert_eq!(bench.status().await["addressChanged"], false);

    set_endpoint(&bench.app, "test", &new.base()).await;
    assert_eq!(bench.status().await["addressChanged"], true);
    let used = old.connections();
    let e = bench
        .try_search(json!({"query": "FRAGE1", "confirmed": true}))
        .await
        .unwrap_err();
    assert_eq!((old.connections(), new.connections()), (used, 0), "{e:?}");
    bench.run().await;
    assert_eq!(
        new.connections(),
        0,
        "die Einwilligung galt der alten Adresse"
    );
    bench.consent().await;
    // Auch mit neuer Einwilligung wird keine Seite mit einem Vektor der alten Adresse verglichen.
    if let Ok(r) = bench
        .try_search(json!({"query": "FRAGE1", "minScore": 0.0, "confirmed": true}))
        .await
    {
        assert_eq!(hits(&r), [], "Vektoren zweier Adressen verglichen");
    }

    bench.run().await;
    let texts: Vec<String> = sent(&new)
        .into_iter()
        .filter(|t| !t.starts_with("FRAGE"))
        .collect();
    assert_eq!(texts.len(), 10, "alle Seiten neu");
    assert_eq!(old.connections(), used);
    assert_eq!(bench.status().await["addressChanged"], false);
    let found = bench.search("FRAGE1", None).await;
    assert!(found[0].0.contains("/schuh-"), "{found:?}");

    // Nur der Pfad ändert sich, der Ursprung (Schema, Host, Port) nicht: Die Vektoren gelten weiter.
    let n = requests(&new).len();
    set_endpoint(&bench.app, "test", &new.base().replace("/v1", "/v2")).await;
    assert_eq!(bench.status().await["addressChanged"], false);
    bench.run().await;
    assert_eq!(requests(&new).len(), n);
}

fn own_prompt(dimensions: Option<u64>, prompt: &str) -> Value {
    let mut p = json!({
        "id": "eigener", "name": "Eigener Prompt", "provider": "openai", "category": "embeddings",
        "model": "text-embedding-3-small", "input": {"type": "pageText"}, "prompt": prompt,
    });
    if let Some(d) = dimensions {
        p["parameters"] = json!([{"name": "dimensions", "value": d}]);
    }
    p
}

// spec: INTEG-180
// spec: INTEG-187
// spec: INTEG-188
// spec: INTEG-172
// Eigener Prompt als Quelle: `dimensions` steht in der Anfrage und in der Datei; ein anderer Wert ergibt neue Vektoren, zurück ohne
// Anfrage. Der Text ist ohne Begrenzung ungekürzt. Die Werte des Standard-Prompts bleiben daneben erhalten.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_own_prompt_brings_its_own_dimensions_and_text() {
    let server = provider(&book(shoes())).await;
    let mut pages = shoe_pages();
    let long = format!("LAUF0 {}", "wort ".repeat(2_400))
        .trim()
        .to_string();
    pages.push(page("/lang.html", &long));
    let site = Site::new(&pages).await;
    let bench = start(&openai(&server), &["openai"]);
    bench.crawl(&config(&site)).await;
    bench.consent().await;
    bench.run().await;
    let standard = bench.scores().await;

    let use_prompt = |d: Option<u64>| {
        move |c: &mut os_model::CrawlConfig| {
            c.ai.prompts = vec![own_prompt(d, "")];
            c.embeddings.source_prompt = Some("eigener".into());
        }
    };
    bench.edit(use_prompt(Some(4))).await;
    let n = requests(&server).len();
    bench.run().await;
    let new = requests(&server)[n..].to_vec();
    assert!(!new.is_empty());
    for r in &new {
        assert_eq!(r.json()["dimensions"], 4);
    }
    assert!(
        new.iter().flat_map(inputs).any(|t| t == long),
        "ohne Begrenzung ungekürzt"
    );
    let four = bench
        .sets()
        .into_iter()
        .find(|s| s.0.prompt_id == "eigener")
        .unwrap();
    assert_eq!((four.0.dimensions, four.1), (4, 11));
    let (_, rows) = bench.bulk("AI:Embeddings").await;
    assert_eq!(rows.len(), 11);
    assert!(
        rows.iter().all(|r| r[1] == "Eigener Prompt" && r[3] == "4"),
        "{:?}",
        rows[0]
    );
    let short = bench.scores().await;

    let n = requests(&server).len();
    bench.edit(use_prompt(Some(6))).await;
    bench.run().await;
    assert!(
        requests(&server).len() > n,
        "andere Dimension, neue Vektoren"
    );
    assert!(requests(&server)[n..]
        .iter()
        .all(|r| r.json()["dimensions"] == 6));
    let n = requests(&server).len();
    bench.edit(use_prompt(Some(4))).await;
    bench.run().await;
    let again = bench.scores().await;
    assert_eq!(
        again[&url("/schuh-a.html")].score,
        short[&url("/schuh-a.html")].score
    );
    bench.edit(|c| c.embeddings.source_prompt = None).await;
    bench.run().await;
    assert_eq!(
        requests(&server).len(),
        n,
        "beide früheren Sätze ohne Anfrage"
    );
    let s = bench.scores().await;
    assert_eq!(
        s[&url("/steuer.html")].relevance,
        standard[&url("/steuer.html")].relevance
    );
}

// spec: AI-015
// spec: INTEG-181
// „KI-Cache aus anderer Crawl-Datei übernehmen“: Vor dem Lauf zählt kein übernommener Vektor ungeprüft; der Lauf sendet nur den Text, der
// sich geändert hat. Die Quelle bleibt byte-gleich.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn vectors_from_another_file_count_only_for_the_same_text() {
    let server = provider(&book(shoes())).await;
    let site = Site::new(&shoe_pages()).await;
    let first = start(&openai(&server), &["openai"]);
    first.crawl(&config(&site)).await;
    first.consent().await;
    first.run().await;
    let expected = first.scores().await;
    let copies = tempfile::tempdir().unwrap();
    let source = copies.path().join("quelle.ospider");
    outcome(&first.app, "crawl.saveAs", json!({"dest": source}))
        .await
        .unwrap();
    drop(first);
    let bytes = std::fs::read(&source).unwrap();

    site.write(&page("/schuh-c.html", "STEUER Neuer Inhalt über Fristen"));
    let bench = start(&openai(&server), &["openai"]);
    bench.crawl(&config(&site)).await;
    let r = call(&bench.app, "ai.cacheImport", json!({"path": source})).await;
    assert_eq!(r["imported"], 10, "{r}");
    assert_eq!(std::fs::read(&source).unwrap(), bytes, "Quelle unverändert");
    bench.consent().await;
    let n = requests(&server).len();
    bench.run().await;
    let new: Vec<String> = requests(&server)[n..].iter().flat_map(inputs).collect();
    assert_eq!(new, ["STEUER Neuer Inhalt über Fristen"]);
    let scores = bench.scores().await;
    assert_eq!(scores[&url("/schuh-c.html")].closest, url("/steuer.html"));
    assert_eq!(
        scores[&url("/schuh-a.html")].score,
        expected[&url("/schuh-a.html")].score
    );
    assert_eq!(scores[&url("/schuh-a.html")].similar, Some(1));
}

// spec: AI-015
// spec: INTEG-181
// Dieselbe Übernahme, aber ohne Lauf (kein Schlüssel): Die Seite mit geändertem Text darf mit dem fremden Vektor nirgends erscheinen.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_import_alone_never_shows_a_stale_page() {
    let server = provider(&book(shoes())).await;
    let site = Site::new(&shoe_pages()).await;
    let first = start(&openai(&server), &["openai"]);
    first.crawl(&config(&site)).await;
    first.consent().await;
    first.run().await;
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("quelle.ospider");
    outcome(&first.app, "crawl.saveAs", json!({"dest": source}))
        .await
        .unwrap();
    drop(first);
    site.write(&page("/schuh-c.html", "STEUER Neuer Inhalt über Fristen"));
    let bench = start(&openai(&server), &[]);
    bench.crawl(&config(&site)).await;
    call(&bench.app, "ai.cacheImport", json!({"path": source})).await;
    bench.analyse().await;
    let scores = bench.scores().await;
    assert_eq!(scores[&url("/schuh-c.html")].score, None);
    assert!(scores.values().all(|s| s.closest != url("/schuh-c.html")));
    let (_, rows) = bench.bulk("AI:Embeddings").await;
    assert!(rows.iter().all(|r| r[0] != url("/schuh-c.html")));
}

/// 130 Seiten: drei Bündel; der Server hält das zweite, bis `gate` offen ist.
async fn held(gate: Arc<AtomicBool>) -> (Server, Site) {
    let b = book(shoes());
    let server = Server::start(move |seen, i| {
        let mut reply = answer(&b, seen);
        if i == 1 && !gate.load(Ordering::SeqCst) {
            reply.delay = Duration::from_millis(1_500);
        }
        reply
    })
    .await;
    let pages: Vec<Page> = (0..130)
        .map(|i| {
            page(
                &format!("/p{i:03}.html"),
                &format!("LAUF{} Seite Nummer {i}", i % 6),
            )
        })
        .collect();
    (server, Site::new(&pages).await)
}

async fn until(what: &str, server: &Server, n: usize) {
    for _ in 0..3_000 {
        if requests(server).len() >= n {
            return;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    panic!("{what}: nur {} Anfragen", requests(server).len());
}

fn duplicates(texts: &[String]) -> usize {
    texts.len() - texts.iter().collect::<BTreeSet<_>>().len()
}

// spec: AI-020
// spec: AI-008
// Pause während des zweiten Bündels: Es wird noch übernommen, das dritte geht nicht hinaus, seine Seiten bleiben `Pending`, keine
// Reservierung bleibt offen. Fortsetzen sendet genau diese zwei Texte, keinen doppelt.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn pausing_and_resuming_sends_every_text_once() {
    let (server, site) = held(Arc::new(AtomicBool::new(false))).await;
    let bench = start(&openai(&server), &["openai"]);
    bench.crawl(&config(&site)).await;
    bench.consent().await;
    let op = call(
        &bench.app,
        "ai.semanticRun",
        json!({"tasks": ["embedding"], "confirmed": true}),
    )
    .await;
    until("Lauf", &server, 2).await;
    os_ai::run::controls().pause(&bench.path());
    let r = wait_op(&bench.app, op["opId"].as_str().unwrap())
        .await
        .unwrap();
    assert_eq!(r["end"], "Paused", "{r}");
    assert_eq!(
        requests(&server)
            .iter()
            .map(|s| inputs(s).len())
            .collect::<Vec<_>>(),
        [64, 64]
    );
    assert_eq!(bench.sets()[0].1, 128);
    let status = bench.status().await;
    assert_eq!(
        (
            &status["statuses"]["Success"],
            &status["statuses"]["Pending"]
        ),
        (&json!(128), &json!(2))
    );
    assert_eq!(
        call(&bench.app, "ai.costBudget", Value::Null).await["reservedMicroUsd"],
        0
    );
    bench.run().await;
    let texts = sent(&server);
    assert_eq!((texts.len(), duplicates(&texts)), (130, 0));
    assert_eq!(bench.sets()[0].1, 130);
    assert_eq!(bench.log().iter().filter(|r| !r.cache_hit).count(), 3);
}

// spec: AI-020
// spec: INTEG-180
// Abbruch während des zweiten Bündels: Das erste ist vollständig gespeichert, vom zweiten nichts (keine Protokollzeile, keine Kosten,
// keine Reservierung). Der nächste Lauf sendet genau die 66 fehlenden Texte.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn cancelling_keeps_finished_bundles_and_nothing_half() {
    let gate = Arc::new(AtomicBool::new(false));
    let (server, site) = held(gate.clone()).await;
    let bench = start(&openai(&server), &["openai"]);
    bench.crawl(&config(&site)).await;
    bench.consent().await;
    let op = call(
        &bench.app,
        "ai.semanticRun",
        json!({"tasks": ["embedding"], "confirmed": true}),
    )
    .await;
    until("Lauf", &server, 2).await;
    call(&bench.app, "op.cancel", json!({"opId": op["opId"]})).await;
    let _ = tokio::time::timeout(
        Duration::from_secs(60),
        bench.app.ops().wait(op["opId"].as_str().unwrap()),
    )
    .await
    .expect("Abbruch hängt");
    assert!(
        os_ai::run::controls()
            .wait_idle(Duration::from_secs(30))
            .await
    );
    assert_eq!(bench.sets()[0].1, 64);
    assert_eq!(bench.log().len(), 1);
    let cost = call(&bench.app, "ai.costBudget", Value::Null).await;
    assert_eq!(cost["reservedMicroUsd"], 0);
    assert_eq!(cost["aiMicroUsd"].as_i64(), Some(bench.log()[0].cost));

    gate.store(true, Ordering::SeqCst);
    let done: BTreeSet<String> = inputs(&requests(&server)[0]).into_iter().collect();
    bench.run().await;
    let later: Vec<String> = requests(&server)[2..].iter().flat_map(inputs).collect();
    assert_eq!((later.len(), duplicates(&later)), (66, 0));
    assert!(
        later.iter().all(|t| !done.contains(t)),
        "gespeicherte Seite noch einmal gesendet"
    );
    assert_eq!(bench.sets()[0].1, 130);
}
