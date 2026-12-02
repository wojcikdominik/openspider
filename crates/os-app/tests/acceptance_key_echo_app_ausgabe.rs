//! Unabhängige Abnahme `fix/ai-key-echo` (App): Volltextsuche nach dem Testschlüssel über alles, was ein KI-Lauf schreibt
//! (K4-102, AI-009, AI-014, INTEG-002, OUT-243/OUT-244). Eigener Prozess, damit das Log-Abonnement der App (Stufe `trace`)
//! sicher gesetzt ist. Nur Testschlüssel, Mock-Schlüsselbund, nur Loopback.
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

#[path = "ai_accounts_support.rs"]
mod base;
#[path = "../../os-ai/tests/acceptance_key_echo_support/mod.rs"]
mod echo;
#[path = "acceptance_key_echo_app_support/mod.rs"]
mod h;
#[path = "ai_run_support.rs"]
mod run;
#[path = "acceptance_u03_support/run.rs"]
mod runu;
#[path = "suggest_support.rs"]
mod sug;
#[path = "acceptance_u03_support/mod.rs"]
mod u03;

use h::*;

// spec: AI-020 [M4]
// spec: AI-009 [M4]
// spec: AI-014 [M4]
// K4-102, Kriterium: „Mock spiegelt den Schlüssel bei 401, 403, 429 und 500 in jeder der genannten Formen zurück,
// Decisions- und Vorschlagslauf je Anbieter → Volltextsuche über Crawl-Datei samt -wal/-shm, Profil,
// Einstellungsordner, Logs, die Exporte „AI:Request Log“ und „AI Decisions: All Answers“ und das Diagnosepaket findet den
// Schlüssel in keiner Form.“ Verschlankt 02.12.2026: ein gemeinsamer Crawl, je Weg ein Lauf mit einer Folge gestörter
// Antworten (Refusal, Antwort-`id`, 403, 429, 500, 502-HTML, 401) mit allen Formen in Fehlertext, Fehlercode und Headern;
// Modelllisten mit dem Schlüssel als Modell-ID; „Verbinden“ mit gespiegeltem Schlüssel. Durchsucht: alle Tabellen der
// Crawl-Dateien (auch `ai_cache`), Crawl-Datei samt `-wal`/`-shm` vor und nach Checkpoint, Exporte CSV und XLSX
// (`AI:Request Log`, `AI Decisions:All Answers`, `AI Suggestions:All Suggestions`), Logs (`trace`), Einstellungsordner,
// Diagnosepaket, Command-Antworten. Dazu Ollama-URL mit Zugangsdaten: nur in der Einstellungsdatei (KEY-N5).
#[tokio::test]
async fn k4_102_kein_ausgabeweg_der_app_enthaelt_den_schluessel() {
    let t0 = std::time::Instant::now();
    let s = setup(1, true).await;
    let app = &s.app;
    eprintln!("KEY-ECHO-APP-PHASE setup {:?}", t0.elapsed());
    let mut failures: Vec<String> = Vec::new();
    let mut texts: Vec<(String, String)> = Vec::new();
    let mut paths: Vec<PathBuf> = Vec::new();

    // „Verbinden“ mit gespiegeltem Schlüssel (401 und 500, alle Formen), danach Modelllisten mit dem Schlüssel als ID.
    for (provider, key, flavor) in [
        ("openai", KEY_OPENAI, Flavor::OpenAi),
        ("anthropic", KEY_ANTHROPIC, Flavor::Anthropic),
        ("openrouter", KEY_OPENROUTER, Flavor::OpenRouter),
    ] {
        for status in [401u16, 500] {
            let (full, header) = all_forms(key);
            set_handler(&s.echo, &s.mock, move |seen| {
                (seen.method == "GET" && seen.path.starts_with(prefix_of(provider))).then(|| {
                    error_reply(flavor, status, &full).with_headers(reflect_headers(&header))
                })
            });
            // „Verbinden“ ist nur aus „Nicht verbunden“ bzw. „Fehler“ möglich: vorher trennen.
            disconnect(app, provider).await;
            let gets = |e: &Echo| {
                e.seen()
                    .iter()
                    .filter(|x| x.method == "GET" && x.path.starts_with(prefix_of(provider)))
                    .count()
            };
            let before = gets(&s.echo);
            // Ergebnis ohne das Eingabefeld `serverUrl` (Ollama-URL, vom Orchestrator ausgenommen).
            let r = match base::act(app, json!({"action": "connect", "provider": provider})).await {
                Ok(v) => without_server_url(v),
                Err(e) => format!("{e:?}"),
            };
            if gets(&s.echo) == before {
                failures.push(format!(
                    "ai.accountsTest {provider} {status}: keine Anfrage gesendet"
                ));
            }
            texts.push((format!("ai.accountsTest {provider} {status}"), r));
        }
        set_handler(&s.echo, &s.mock, move |seen| {
            (seen.method == "GET"
                && seen.path.starts_with(prefix_of(provider))
                && seen.path.contains("/models"))
            .then(|| models_with_key(provider, key))
        });
        disconnect(app, provider).await;
        let view = base::act(app, json!({"action": "connect", "provider": provider}))
            .await
            .unwrap();
        assert_eq!(
            base::account(&view, provider)["state"],
            json!("connected"),
            "{provider}"
        );
        texts.push((
            format!("ai.accountsTest {provider} Modellliste"),
            without_server_url(view),
        ));
    }
    // Ollama „Verbinden“ (Modellliste vom ai-mock über die URL mit Zugangsdaten).
    set_handler(&s.echo, &s.mock, |_| None);
    let ollama = base::act(app, json!({"action": "connect", "provider": "ollama"})).await;
    texts.push((
        "ai.accountsTest ollama".into(),
        match ollama {
            Ok(v) => without_server_url(v),
            Err(e) => format!("{e:?}"),
        },
    ));

    eprintln!("KEY-ECHO-APP-PHASE verbinden {:?}", t0.elapsed());
    // Ein gemeinsamer Crawl der KI-Fixture-Site; je Weg eine Kopie mit der Aufgabenwahl des Wegs.
    let base_dir = s.dir.path().join("base");
    std::fs::create_dir_all(&base_dir).unwrap();
    let base = run::crawled(&base_dir, &runu::cfg()).await;
    for route in APP_ROUTES {
        let case_dir = s.dir.path().join(format!("case-{}", route.label));
        std::fs::create_dir_all(&case_dir).unwrap();
        let path = case_dir.join("crawl.ospider");
        std::fs::copy(&base, &path).unwrap();
        {
            let f = os_store::CrawlFile::open(&path, os_store::OpenMode::ReadWrite).unwrap();
            f.set_config(&route_cfg(route)).unwrap();
            f.checkpoint_and_truncate().unwrap();
        }
        open_case(app, &path);
        let seq = reflect_sequence(route.flavor, route.endpoint, route.key);
        let fwd = s.mock.url("");
        let n = Arc::new(AtomicUsize::new(0));
        let post = route.post;
        s.echo.set(move |seen, _| {
            if let Some(r) = redirect_loop(seen) {
                return r;
            }
            if seen.is_post() && seen.path.starts_with(post) {
                return seq(seen, n.fetch_add(1, Ordering::SeqCst));
            }
            if seen.method == "GET" && seen.path.starts_with("/openai/v1/models") {
                return openai_models();
            }
            Reply::Forward(fwd.clone())
        });
        let before = s.echo.posts(route.post);
        let started = std::time::Instant::now();
        let op = run_decisions(app).await;
        let sent = s.echo.posts(route.post) - before;
        let st = statuses(&path);
        eprintln!(
            "KEY-ECHO-APP-FALL {}: {sent} Requests, {:?}, {} Statuswerte",
            route.label,
            started.elapsed(),
            st.len()
        );
        if sent < 20 {
            failures.push(format!(
                "{}: nur {sent} Requests (Folge nicht ganz gesendet)",
                route.label
            ));
        }
        if !st.keys().any(|k| k.starts_with("Error: 401")) {
            failures.push(format!(
                "{}: kein `Error: 401` am Ende der Folge",
                route.label
            ));
        }
        texts.push((
            format!("ai.decisionsRun {}", route.label),
            format!("{op:?}"),
        ));
        for k in st.keys() {
            texts.push((format!("Status {}", route.label), k.clone()));
        }
        record(&mut failures, route.label, scan_db(&path));
        for t in exports(
            app,
            &["AI:Request Log", "AI Decisions:All Answers"],
            &case_dir.join("export"),
        )
        .await
        {
            texts.push((format!("export {}", route.label), t));
        }
        paths.push(path);
    }

    eprintln!("KEY-ECHO-APP-PHASE decisions {:?}", t0.elapsed());
    // Vorschlagslauf (OpenAI Responses) mit derselben Folge.
    let case_dir = s.dir.path().join("case-vorschlag");
    std::fs::create_dir_all(&case_dir).unwrap();
    let path = case_dir.join("suggest.ospider");
    sug::crawl(&path, sug::Inputs::Stored);
    open_case(app, &path);
    sug::grant(app, &Element::ALL);
    // Kürzere Folge (Refusal, Antwort-`id`, 403, 401): Fehlertexte von 429/500/502 desselben Responses-Adapters prüft der
    // Lauf `openai-responses` oben; der Vorschlagslauf wartet bei 429/500 trotz `retry-after: 0` den Backoff ab
    // (je Eintrag rund 30 s, Beobachtung im Bericht).
    let seq = reflect_sequence_short(Flavor::OpenAi, Endpoint::Responses, KEY_OPENAI);
    let fwd = s.mock.url("");
    let n = Arc::new(AtomicUsize::new(0));
    s.echo.set(move |seen, _| {
        if seen.is_post() && seen.path.starts_with("/openai/v1/responses") {
            return seq(seen, n.fetch_add(1, Ordering::SeqCst));
        }
        Reply::Forward(fwd.clone())
    });
    let before = s.echo.posts("/openai/v1/responses");
    let r = command(
        app,
        "ai.suggestRun",
        json!({"tasks": ["suggest-title", "suggest-meta"], "confirmed": true}),
    )
    .await;
    let sent = s.echo.posts("/openai/v1/responses") - before;
    eprintln!("KEY-ECHO-APP-FALL vorschlag: {sent} Requests");
    if sent < 4 {
        failures.push(format!(
            "vorschlag: nur {sent} Requests (Folge nicht ganz gesendet)"
        ));
    }
    texts.push(("ai.suggestRun".into(), r));
    record(&mut failures, "vorschlag", scan_db(&path));
    for t in exports(
        app,
        &["AI:Request Log", "AI Suggestions:All Suggestions"],
        &case_dir.join("export"),
    )
    .await
    {
        texts.push(("export vorschlag".into(), t));
    }
    paths.push(path);

    eprintln!("KEY-ECHO-APP-PHASE vorschlag {:?}", t0.elapsed());
    // Command-Antworten.
    for (name, args) in [
        (
            "ai.costEstimate",
            json!({"tasks": [], "sample": null, "budgetMicroUsd": null}),
        ),
        ("ai.costBudget", Value::Null),
        ("api.status", Value::Null),
    ] {
        texts.push((name.into(), command(app, name, args).await));
    }
    let list = run::call(app, "ai.accountsList", Value::Null)
        .await
        .unwrap_or(Value::Null);
    texts.push(("ai.accountsList".into(), without_server_url(list)));

    eprintln!("KEY-ECHO-APP-PHASE commands {:?}", t0.elapsed());
    // Diagnosepaket.
    let zip = s.dir.path().join("diag").join("openspider-diagnostics.zip");
    std::fs::create_dir_all(zip.parent().unwrap()).unwrap();
    let r = command(app, "diag.bundle", json!({"dest": zip})).await;
    if !zip.is_file() {
        failures.push(format!("Diagnosepaket nicht erzeugt: {r}"));
    }
    texts.push(("diag.bundle".into(), r));

    eprintln!("KEY-ECHO-APP-PHASE diagnosepaket {:?}", t0.elapsed());
    // Texte der Command-Antworten und Statuswerte.
    for (what, text) in &texts {
        if let Some(h) = hit(text) {
            failures.push(format!("{what}: {h}"));
        }
        if ollama_creds_in(text) {
            failures.push(format!("{what}: Ollama-Zugangsdaten"));
        }
    }
    // Dateien im laufenden Betrieb (Crawl-Dateien mit -wal/-shm, Exporte, Logs, Einstellungen, Diagnosepaket).
    record(&mut failures, "laufend", scan_dir(s.dir.path()));
    let settings_file = s.home.join(os_model::settings::SETTINGS_FILE);
    record(
        &mut failures,
        "laufend",
        scan_dir_ollama(s.dir.path(), &settings_file),
    );
    // Logs der App (Ort laut AppConfig); liegen sie unter dem Testordner, sind sie oben schon durchsucht.
    let logs_dir = app.config().paths.logs.clone();
    let logs_inside = logs_dir.starts_with(s.dir.path());
    if !logs_inside {
        record(&mut failures, "Logs", scan_dir(&logs_dir));
    }
    eprintln!("KEY-ECHO-APP-PHASE scan {:?}", t0.elapsed());
    // Nach Checkpoint und Schließen.
    drop(s.app);
    for p in &paths {
        if let Ok(f) = os_store::CrawlFile::open(p, os_store::OpenMode::ReadWrite) {
            let _ = f.checkpoint_and_truncate();
        }
    }
    // Nach dem Checkpoint ändern sich nur die Crawl-Dateien (samt `-wal`/`-shm`); die übrigen Dateien sind oben durchsucht.
    for p in &paths {
        for suffix in ["", "-wal", "-shm"] {
            let f = PathBuf::from(format!("{}{suffix}", p.display()));
            if let Ok(bytes) = std::fs::read(&f) {
                if let Some(h) = hit_bytes(&bytes) {
                    failures.push(format!("nach Checkpoint {}: {h}", f.display()));
                }
                if ollama_bytes(&bytes) {
                    failures.push(format!(
                        "nach Checkpoint {}: Ollama-Zugangsdaten",
                        f.display()
                    ));
                }
            }
        }
    }
    if !logs_inside {
        record(
            &mut failures,
            "Logs nach dem Schließen",
            scan_dir(&logs_dir),
        );
    }
    let logs = std::fs::read_dir(&logs_dir).map(|d| d.count()).unwrap_or(0);
    eprintln!(
        "KEY-ECHO-APP: {} Texte, {} Crawl-Dateien, {logs} Logdateien, {} Funde",
        texts.len(),
        paths.len(),
        failures.len()
    );
    failures.sort();
    failures.dedup();
    for f in &failures {
        eprintln!("KEY-ECHO-APP-FUND {f}");
    }
    assert!(
        failures.is_empty(),
        "Schlüssel bzw. Zugangsdaten in Ausgabewegen der App ({} Funde):\n{}",
        failures.len(),
        failures
            .iter()
            .take(80)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
    assert!(logs > 0, "keine Logdatei unter {}", logs_dir.display());
}
