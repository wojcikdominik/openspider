//! Unabhängige Abnahme E01/E02, Teil 1: was für Embeddings hinausgeht – Texte, Schwärzung, Einwilligung, Budget, Empfänger,
//! Aufgabentyp bei Gemini, Suchanfrage.
//!
//! Soll nur aus `docs/spec/04-custom-integrations.md` INTEG-180, INTEG-184, INTEG-185, INTEG-187, INTEG-188 (mit Nachträgen bis
//! 23.12.2026) und `docs/spec/08-ai.md` AI-008, AI-013, AI-014, AI-018, AI-020, AI-024.
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

mod acceptance_e_support;
#[path = "../../os-ai/tests/acceptance_p01_support/mod.rs"]
mod p01;

use acceptance_e_support::*;
use p01::{Reply, Server};
use serde_json::{json, Value};

const PROMPT: &str = "system:page-embedding";

// spec: INTEG-180
// spec: INTEG-181
// spec: INTEG-187
// spec: AI-008
// Nachtrag 22.12.2026, erstes Kriterium: nur Schlüssel, „HTML speichern“ und Hauptschalter → 10 Vektoren unter
// `system:page-embedding`, Version 1; „Semantically Similar“ enthält die drei Laufschuh-Seiten. Gesendet wird genau der
// Seitentext, in einem Bündel, mit dem Modell der Aufgabe `embedding`. Gespeichert wird mit Länge 1 (Server: Länge 3).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_fresh_installation_embeds_the_page_text_and_nothing_else() {
    let server = provider(&book(shoes())).await;
    let pages = shoe_pages();
    let site = Site::new(&pages).await;
    let bench = start(&openai(&server), &["openai"]);
    bench.crawl(&config(&site)).await;
    assert_eq!(requests(&server).len(), 0, "der Crawl allein sendet nichts");
    bench.consent().await;
    let requested_pages = site.site.requests().len();
    bench.run().await;

    let mut expected: Vec<String> = pages.iter().map(|p| p.text.clone()).collect();
    expected.sort();
    assert_eq!(sent(&server), expected);
    let seen = requests(&server);
    assert_eq!(seen.len(), 1, "10 Texte passen in ein Bündel");
    assert_eq!(seen[0].json()["model"], "text-embedding-3-small");
    assert_eq!(
        seen[0].json()["dimensions"],
        Value::Null,
        "Vorgabe des Modells"
    );
    for needle in ["Titel /", "e.test", "schuh-a.html", "<p>"] {
        assert!(!seen[0].body.contains(needle), "{needle} gesendet");
    }
    assert_eq!(
        site.site.requests().len(),
        requested_pages,
        "kein Abruf der Website"
    );

    let sets = bench.sets();
    assert_eq!(sets.len(), 1);
    let (source, vectors) = &sets[0];
    assert_eq!(
        (
            source.prompt_id.as_str(),
            source.prompt_version.as_str(),
            *vectors
        ),
        (PROMPT, "1", 10)
    );
    assert_eq!(
        (source.model.as_str(), source.dimensions as usize),
        ("text-embedding-3-small", DIM)
    );
    let v = os_store::ai::prompt_results::vector(
        bench.file().conn(),
        source,
        bench.id("/schuh-b.html"),
    )
    .unwrap()
    .unwrap();
    let norm: f64 = v
        .iter()
        .map(|x| f64::from(*x) * f64::from(*x))
        .sum::<f64>()
        .sqrt();
    assert!((norm - 1.0).abs() < 1e-6, "Länge {norm}");

    assert_eq!(
        bench.addresses(SIMILAR).await,
        [
            url("/schuh-a.html"),
            url("/schuh-b.html"),
            url("/schuh-c.html")
        ]
    );
    assert_eq!(bench.addresses(LOW).await, [url("/steuer.html")]);
    let scores = bench.scores().await;
    assert_eq!(
        scores[&url("/")].status,
        "Skipped (empty input)",
        "Seite ohne Text"
    );
    assert_eq!(scores[&url("/schuh-a.html")].status, "Success");
}

// spec: AI-024
// spec: INTEG-180
// spec: INTEG-185
// Seitentext und Suchanfrage gehen geschwärzt hinaus; das Protokoll nennt drei Ersetzungen. Eine Artikelnummer im IBAN-Format
// mit falscher Prüfziffer bleibt stehen. Gekürzt wird erst nach dem Schwärzen: Eine Adresse über der Grenze bleibt nicht halb stehen.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn personal_data_never_leaves_in_pages_or_queries() {
    let server = provider(&book(shoes())).await;
    let secret = "max@example.com oder +49 30 1234567, DE89 3704 0044 0532 0130 00";
    // Die Mailadresse beginnt vor dem 5.000. Zeichen und endet danach.
    let long = format!(
        "LAUF1 {}erika.mustermann@example.org Ende",
        "ü ".repeat(2_490)
    );
    let site = Site::new(&[
        page(
            "/kontakt.html",
            &format!("SCHUHA Schreiben Sie an {secret}. Artikel DE00370400440532013000"),
        ),
        page("/lang.html", &long),
    ])
    .await;
    let bench = start(&openai(&server), &["openai"]);
    bench.crawl(&config(&site)).await;
    bench.consent().await;
    bench.run().await;
    let texts = sent(&server);
    let contact = texts.iter().find(|t| t.starts_with("SCHUHA")).unwrap();
    for placeholder in ["[EMAIL]", "[PHONE]", "[IBAN]"] {
        assert!(contact.contains(placeholder), "{placeholder}: {contact}");
    }
    assert!(
        contact.contains("DE00370400440532013000"),
        "keine IBAN: {contact}"
    );
    let cut = texts.iter().find(|t| t.starts_with("LAUF1")).unwrap();
    assert!(
        !cut.contains("erika") && !cut.contains("mustermann"),
        "…{}",
        &cut[cut.len() - 40..]
    );
    assert_eq!(bench.log().iter().map(|r| r.redactions).sum::<i64>(), 4);

    bench.search(&format!("FRAGE1 {secret}"), None).await;
    let all: String = requests(&server).iter().map(|s| s.body.clone()).collect();
    for private in ["max@example.com", "1234567", "0532 0130", "erika"] {
        assert!(!all.contains(private), "{private} gesendet");
    }
    let query = inputs(requests(&server).last().unwrap());
    assert!(query[0].starts_with("FRAGE1 [EMAIL]"), "{query:?}");
    assert_eq!(bench.log().last().unwrap().redactions, 3);
}

// spec: INTEG-180
// `long-12000.html` → genau die ersten 5.000 Codepoints; ein kürzerer Text unverändert.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_bundled_prompt_sends_the_first_5000_codepoints() {
    let server = provider(&book(shoes())).await;
    let long: String = format!("SCHUHA {}", "äöü😀wort ".repeat(1_500));
    let long = long.trim().to_string();
    assert!(long.chars().count() > 12_000);
    let short = format!("SCHUHB {}", "kurz ".repeat(590)).trim().to_string();
    let site = Site::new(&[page("/long.html", &long), page("/short.html", &short)]).await;
    let bench = start(&openai(&server), &["openai"]);
    bench.crawl(&config(&site)).await;
    bench.consent().await;
    bench.run().await;
    let texts = sent(&server);
    let first: String = long.chars().take(5_000).collect();
    assert_eq!(texts, [first, short]);
    // spec: INTEG-183
    // Die Detailansicht zeigt den gesendeten Text byte-gleich und vermerkt die Kürzung nur dort, wo gekürzt wurde.
    for (path, i, cut) in [("/long.html", 0, true), ("/short.html", 1, false)] {
        let d = call(
            &bench.app,
            "detail.duplicates",
            json!({"urlId": bench.id(path), "kind": "semantic"}),
        )
        .await;
        assert_eq!(d["text"], json!(texts[i]), "{path}");
        assert_eq!(
            !d["truncatedChars"].is_null(),
            cut,
            "{path}: {}",
            d["truncatedChars"]
        );
    }
}

// spec: AI-008
// spec: AI-014
// spec: INTEG-180
// Drei Seiten mit gleichem Text: Der Text geht einmal hinaus, jede Seite hat einen Vektor, die übrigen stehen als Cache-Treffer
// ohne Kosten im Protokoll. Eine später gecrawlte vierte Kopie braucht keine Anfrage.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn equal_texts_are_sent_once() {
    let server = provider(&book(shoes())).await;
    let same = "SCHUHA Derselbe Text auf mehreren Seiten";
    let site = Site::new(&[
        page("/1.html", same),
        page("/2.html", same),
        page("/3.html", same),
        page("/4.html", "LAUF1 Noch etwas anderes"),
    ])
    .await;
    let bench = start(&openai(&server), &["openai"]);
    let mut cfg = config(&site);
    // Text aus dem gespeicherten HTML; den Weg über die gespeicherten KI-Eingaben prüft `acceptance_e_stale`.
    cfg.ai.store_inputs.0 = false;
    bench.crawl(&cfg).await;
    bench.consent().await;
    bench.run().await;
    assert_eq!(sent(&server), ["LAUF1 Noch etwas anderes", same]);
    assert_eq!(bench.sets()[0].1, 4);
    let hits: Vec<LogRow> = bench.log().into_iter().filter(|r| r.cache_hit).collect();
    assert_eq!(hits.len(), 2);
    assert!(hits.iter().all(|r| r.cost == 0));
    let scores = bench.scores().await;
    assert_eq!(scores[&url("/1.html")].similar, Some(2));
    assert_eq!(
        scores[&url("/1.html")].closest,
        url("/2.html"),
        "Gleichstand: kleinste Adresse"
    );
    assert!(near(scores[&url("/1.html")].score.unwrap(), 1.0));

    site.write(&page("/4.html", same));
    bench.recrawl("/4.html").await;
    bench.run().await;
    assert_eq!(
        requests(&server).len(),
        1,
        "der Text hat schon einen Vektor"
    );
    let s = bench.scores().await;
    assert_eq!(s[&url("/4.html")].similar, Some(3), "{s:#?}");
}

// spec: AI-018
// spec: INTEG-180
// spec: INTEG-185
// Ohne Einwilligung 0 Verbindungen für Lauf und Suche, Seiten `Pending (consent)`; der Dialog nennt den Seitentext. Nach dem
// Widerruf geht auch keine Suchanfrage mehr hinaus.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn nothing_is_sent_without_consent() {
    let server = provider(&book(shoes())).await;
    let site = Site::new(&shoe_pages()).await;
    let bench = start(&openai(&server), &["openai"]);
    bench.crawl(&config(&site)).await;
    bench.run().await;
    assert_eq!(server.connections(), 0);
    let scores = bench.scores().await;
    assert_eq!(scores[&url("/schuh-a.html")].status, "Pending (consent)");
    let view = bench.consent().await;
    let shown = view.to_string();
    assert!(
        shown.contains("\"embedding\"") && shown.contains("page_text"),
        "{shown}"
    );
    bench.run().await;
    assert_eq!(requests(&server).len(), 1);
    bench.revoke("openai");
    let before = server.connections();
    let e = bench
        .try_search(json!({"query": "FRAGE1", "confirmed": true}))
        .await
        .unwrap_err();
    assert!(e.message_key.contains("consent"), "{e:?}");
    assert_eq!(server.connections(), before);
}

// spec: AI-013
// spec: INTEG-180
// spec: INTEG-185
// Budget 0: weder Lauf noch Suche senden etwas, Seiten `Budget exceeded`. Nach „Budget erhöhen und fortsetzen“ gehen genau diese
// Seiten hinaus; jede gesendete Anfrage steht im Protokoll und im Verbrauch.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_budget_limits_pages_and_queries() {
    let server = provider(&book(shoes())).await;
    let site = Site::new(&shoe_pages()).await;
    let bench = start(&openai(&server), &["openai"]);
    let mut cfg = config(&site);
    budget(&mut cfg, 0);
    bench.crawl(&cfg).await;
    bench.consent().await;
    bench.run().await;
    assert_eq!(server.connections(), 0);
    assert_eq!(
        bench.scores().await[&url("/steuer.html")].status,
        "Budget exceeded"
    );

    bench.edit(|c| budget(c, 1_000_000)).await;
    bench.try_run("budgetExceeded").await.unwrap();
    assert_eq!(sent(&server).len(), 10);
    bench.search("FRAGE1", None).await;
    let rows: Vec<LogRow> = bench.log().into_iter().filter(|r| !r.cache_hit).collect();
    assert_eq!(rows.len(), requests(&server).len());
    let spent = call(&bench.app, "ai.costBudget", Value::Null).await;
    assert_eq!(
        spent["aiMicroUsd"].as_i64(),
        Some(rows.iter().map(|r| r.cost).sum())
    );
    assert_eq!(spent["reservedMicroUsd"], 0);

    bench.edit(|c| budget(c, 0)).await;
    let before = server.connections();
    let e = bench
        .try_search(json!({"query": "FRAGE2", "confirmed": true}))
        .await
        .unwrap_err();
    assert_eq!(server.connections(), before, "{e:?}");
}

// spec: INTEG-180
// spec: INTEG-188
// spec: AI-018
// Mit einem eigenen Endpunkt als Modell geht alles nur dorthin, auch wenn er Fehler liefert und ein zweiter Anbieter mit Schlüssel und
// Einwilligung bereitsteht. Eine Suchanfrage folgt dem gewählten Satz, nicht der Modellwahl.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn there_is_never_a_second_recipient() {
    // Wenige Seiten: Ab zehn Fehlern hielte der Schutzschalter (AI-017) den Lauf fünf Minuten an.
    let pages: Vec<Page> = shoe_pages().into_iter().take(5).collect();
    let b = book(shoes());
    let broken = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
    let (own, other) = {
        let (b2, broken) = (b.clone(), broken.clone());
        let own = Server::start(move |seen, _| {
            if broken.load(std::sync::atomic::Ordering::SeqCst) {
                return p01::error(400, "bad_request", "kaputt");
            }
            answer(&b2, seen)
        })
        .await;
        (own, provider(&b).await)
    };
    let site = Site::new(&pages).await;
    let bench = start(
        &settings(|s| {
            at(s, "openai", other.base());
            s.ai_app.custom_endpoints = vec![custom("test", &own)];
        }),
        &["openai"],
    );
    let mut cfg = config(&site);
    choose(&mut cfg, "custom:test", "e");
    bench.crawl(&cfg).await;
    bench.consent().await;
    bench.grant("openai");
    bench.run().await;
    assert!(!requests(&own).is_empty());
    assert_eq!(
        other.connections(),
        0,
        "kein Ausweichen auf einen anderen Anbieter"
    );
    let status = bench.scores().await[&url("/schuh-a.html")].status.clone();
    assert!(status.starts_with("Error: 400"), "{status}");

    broken.store(false, std::sync::atomic::Ordering::SeqCst);
    bench.try_run("failed").await.unwrap();
    assert_eq!(bench.addresses(SIMILAR).await.len(), 3);
    let n = requests(&own).len();
    bench.search("FRAGE1", None).await;
    assert_eq!((requests(&own).len(), other.connections()), (n + 1, 0));

    // Modellwahl auf OpenAI, eigener Satz: Danach steht der Satz von OpenAI; zurückgewählt wird der des Endpunkts.
    bench
        .edit(|c| choose(c, "openai", "text-embedding-3-small"))
        .await;
    bench.run().await;
    let status = bench.status().await;
    let set = status["sets"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["provider"] == "custom:test")
        .unwrap()
        .clone();
    let analysis = outcome(&bench.app, "ai.semanticSelect", set).await.unwrap();
    assert!(!analysis.is_null());
    let (a, o) = (requests(&own).len(), requests(&other).len());
    bench.search("FRAGE2", None).await;
    assert_eq!((requests(&own).len(), requests(&other).len()), (a + 1, o));
    assert_eq!(bench.log().last().unwrap().provider, "custom:test");
}

// spec: INTEG-180
// spec: INTEG-185
// spec: INTEG-187
// Klarstellung 23.12.2026: `gemini-embedding-001` bekommt den Aufgabentyp als Parameter, `gemini-embedding-2` als Text vor dem
// Inhalt und nie als Parameter; Seite und Suchanfrage jeweils gleich. Das Präfix zählt nicht zur Zeichengrenze.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn gemini_models_get_the_task_in_their_own_way() {
    const PREFIX: &str = "task: sentence similarity | query: ";
    let long = format!("SCHUHA {}", "wort ".repeat(2_000))
        .trim()
        .to_string();
    for model in ["gemini-embedding-001", "gemini-embedding-2"] {
        let server = provider(&book(shoes())).await;
        let site = Site::new(&[page("/a.html", &long), page("/b.html", "SCHUHB Kurz")]).await;
        let base = server.base().replace("/v1", "/v1beta");
        let bench = start(&settings(|s| at(s, "gemini", base)), &["gemini"]);
        let mut cfg = config(&site);
        choose(&mut cfg, "gemini", model);
        bench.crawl(&cfg).await;
        bench.consent().await;
        bench.run().await;
        assert_eq!(bench.sets().iter().map(|s| s.1).sum::<u64>(), 2, "{model}");
        let hits = bench.search("FRAGE1 Schuhe", None).await;
        assert_eq!(hits.len(), 2, "{model}");
        let prefix = if model == "gemini-embedding-2" {
            PREFIX
        } else {
            ""
        };
        let cut: String = long.chars().take(5_000).collect();
        assert_eq!(
            sent(&server),
            [
                format!("{prefix}FRAGE1 Schuhe"),
                format!("{prefix}{cut}"),
                format!("{prefix}SCHUHB Kurz")
            ],
            "{model}"
        );
        for seen in requests(&server) {
            for r in seen.json()["requests"].as_array().unwrap() {
                let kind = [&r["taskType"], &r["embedContentConfig"]["taskType"]]
                    .into_iter()
                    .find(|v| !v.is_null())
                    .cloned();
                let expected =
                    (model == "gemini-embedding-001").then(|| json!("SEMANTIC_SIMILARITY"));
                assert_eq!(kind, expected, "{model}: {r}");
            }
        }
        // Die Detailansicht zeigt den Text der Seite.
        let d = call(
            &bench.app,
            "detail.duplicates",
            json!({"urlId": bench.id("/b.html"), "kind": "semantic"}),
        )
        .await;
        assert!(
            text(&d["text"]).ends_with("SCHUHB Kurz"),
            "{model}: {}",
            d["text"]
        );
    }
}

// spec: INTEG-184
// Eine `noindex`-Seite geht mit Standardeinstellung nicht hinaus und hat keinen Score; mit `only_indexable = false` beides.
// Ausgeschlossene Adressen werden nie gesendet.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn pages_outside_the_comparison_set_are_not_sent() {
    let server = provider(&book(shoes())).await;
    let site = Site::new(&[
        page("/a.html", "SCHUHA eins"),
        page("/b.html", "SCHUHB zwei"),
        page("/noindex.html", "SCHUHC drei").noindex(),
        page("/tag/x.html", "LAUF1 vier"),
    ])
    .await;
    let bench = start(&openai(&server), &["openai"]);
    let mut cfg = config(&site);
    cfg.embeddings.rules = vec![os_model::config::EmbeddingRule {
        mode: os_model::config::EmbeddingRuleMode::Exclude,
        regex: "/tag/".into(),
    }];
    bench.crawl(&cfg).await;
    bench.consent().await;
    bench.run().await;
    assert_eq!(sent(&server), ["SCHUHA eins", "SCHUHB zwei"]);
    let s = bench.scores().await;
    for path in ["/noindex.html", "/tag/x.html"] {
        let s = &s[&url(path)];
        assert_eq!(
            (s.score, s.relevance, s.closest.as_str()),
            (None, None, ""),
            "{path}"
        );
    }
    bench.edit(|c| c.embeddings.only_indexable = false).await;
    bench.run().await;
    assert_eq!(sent(&server), ["SCHUHA eins", "SCHUHB zwei", "SCHUHC drei"]);
    assert!(bench.scores().await[&url("/noindex.html")]
        .relevance
        .is_some());
}

// spec: INTEG-180
// Fehlende Voraussetzungen: ohne gespeicherte Texte, mit unbekanntem Prompt und mit ausgeschalteter Funktion geht nichts hinaus. Die
// Meldung nennt die Kennung des Prompts bzw. die Einstellung; es gibt keinen stillen Wechsel auf den Standard-Prompt.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn missing_prerequisites_send_nothing_and_say_why() {
    let server = provider(&book(shoes())).await;
    let site = Site::new(&shoe_pages()).await;
    let bench = start(&openai(&server), &["openai"]);
    let mut cfg = config(&site);
    cfg.extraction.store_html = false;
    cfg.ai.store_inputs.0 = false;
    bench.crawl(&cfg).await;
    bench.grant("openai");
    let e = bench.try_run("open").await.unwrap_err();
    assert!(format!("{e:?}").contains("store_html"), "{e:?}");
    let filter = bench.filter(SIMILAR).await;
    assert_eq!(filter["state"]["kind"], "needsConfig", "{filter}");

    let bench = start(&openai(&server), &["openai"]);
    let mut cfg = config(&site);
    cfg.embeddings.source_prompt = Some("gibt-es-nicht".into());
    bench.crawl(&cfg).await;
    bench.grant("openai");
    let e = bench.try_run("open").await.unwrap_err();
    assert!(format!("{e:?}").contains("gibt-es-nicht"), "{e:?}");

    let bench = start(&openai(&server), &["openai"]);
    let mut cfg = config(&site);
    cfg.embeddings.enabled = false;
    bench.crawl(&cfg).await;
    bench.grant("openai");
    assert!(bench.try_run("open").await.is_err());
    assert_eq!(server.connections(), 0);
}

// spec: INTEG-180
// spec: AI-008
// Fehler einer Seite: Ein Bündel mit einem zu langen Text scheitert als Ganzes und wird einzeln wiederholt; nur diese Seite hat danach
// einen Fehlerstatus und keinen Vektor. Sie ist nirgends Partner, und der Zentroid ist derselbe wie ohne sie.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn one_failing_page_does_not_harm_the_others() {
    let mut relevance = Vec::new();
    for with_bad in [true, false] {
        let b = book(shoes());
        let server = Server::start(move |seen, _| {
            if inputs(seen).iter().any(|t| t.contains("ZULANG")) {
                return p01::error(400, "context_length_exceeded", "maximum context length");
            }
            answer(&b, seen)
        })
        .await;
        let mut pages = shoe_pages();
        if with_bad {
            pages.push(page("/bad.html", "SCHUHA ZULANG"));
        }
        let site = Site::new(&pages).await;
        let bench = start(&openai(&server), &["openai"]);
        bench.crawl(&config(&site)).await;
        bench.consent().await;
        bench.run().await;
        assert_eq!(bench.sets()[0].1, 10);
        let scores = bench.scores().await;
        let exact = hits(&bench.try_search(json!({"view": "nearest"})).await.unwrap());
        relevance.push(
            exact
                .iter()
                .find(|h| h.0 == url("/schuh-a.html"))
                .unwrap()
                .1,
        );
        if with_bad {
            assert_eq!(requests(&server).len(), 1 + 11);
            let bad = &scores[&url("/bad.html")];
            assert!(bad.status.starts_with("Error: "), "{}", bad.status);
            assert_eq!((bad.score, bad.relevance), (None, None));
            assert!(scores.values().all(|s| s.closest != url("/bad.html")));
            assert!(!bench.addresses(SIMILAR).await.contains(&url("/bad.html")));
            let (_, rows) = bench.bulk("AI:Embeddings").await;
            assert_eq!(rows.len(), 10);
            assert!(rows.iter().all(|r| r[0] != url("/bad.html")));
        }
    }
    assert!((relevance[0] - relevance[1]).abs() < 1e-12, "{relevance:?}");
}

// spec: AI-018
// spec: INTEG-161
// Ein Anbieter, der umleitet, bekommt keinen zweiten Empfänger: Der Text geht nicht an das Ziel der Umleitung.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_redirect_does_not_carry_the_texts_elsewhere() {
    let target = provider(&book(shoes())).await;
    let to = format!("{}/embeddings", target.base());
    let server =
        Server::start(move |_, _| Reply::json(307, json!({})).header("location", &to)).await;
    let site = Site::new(&[page("/a.html", "SCHUHA eins")]).await;
    let bench = start(
        &settings(|s| s.ai_app.custom_endpoints = vec![custom("test", &server)]),
        &[],
    );
    let mut cfg = config(&site);
    choose(&mut cfg, "custom:test", "e");
    bench.crawl(&cfg).await;
    bench.consent().await;
    bench.run().await;
    assert!(server.count() > 0);
    assert_eq!(target.connections(), 0);
}
