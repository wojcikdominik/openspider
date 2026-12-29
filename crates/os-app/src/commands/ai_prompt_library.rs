//! Prompt-Bibliothek und Prompt-Tester in der App (04 INTEG-168, INTEG-169, INTEG-170, INTEG-190).
//!
//! * `ai.promptsLibrary` (`{"op": …}`): `list` → `{system, user}` (Prompts im Dateiformat); `take` (`source`, `provider`, `id`, `taken`)
//!   → `{prompt, available, models}`: Prompt mit freier Kennung und ob der verbundene Anbieter sein Modell nennt; `save` (`prompt`),
//!   `remove` (`provider`, `id`), `import` (`text` oder `path`), `export` (`path`, sonst Text in der Antwort).
//! * `ai.promptsTest` (Operation [`OP_LABEL`]): ein Entwurf für eine URL des geöffneten Crawls; siehe
//!   `os_ai::tasks::prompts::tester`. Das Testbudget der Sitzung ist dasselbe wie im Fragentester (08 AI-042).
//!
//! Die Benutzerbibliothek liegt je Installation in [`USER_FILE`] im Einstellungsordner, im selben Format wie eine Exportdatei.
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use futures_util::future::BoxFuture;
use os_ai::catalog::Endpoint;
use os_ai::decisions::exec::RunControl;
use os_ai::tasks::prompts::library::{instantiate, LibraryError, PromptLibrary, ProviderPart};
use os_ai::tasks::prompts::model_need;
use os_ai::tasks::prompts::tester::{run_blocking, PromptTest, PromptTestResult};
use os_model::ai::prompts::{read_prompts, PromptCategory, PromptDef, PromptIssue};
use os_model::budget::MicroUsd;
use os_model::config::PromptProvider;
use os_model::CrawlConfig;
use os_store::ai::requests::{PriceSource, RequestRecord};
use os_store::meta::OPENSPIDER_VERSION;
use serde::Deserialize;
use serde_json::{json, Value};

use super::ai_prompts::{flows, IssueView};
use super::ai_tester::{Budget, BUDGET_EXCEEDED};
use crate::dto::{CmdError, ErrorCode};
use crate::registry::{CmdResult, CommandMeta, Handler, Registry};
use crate::runtime::error::{internal, parse_args, store_error, to_json};
use crate::{App, CallCtx, WindowId};

pub const OP_LABEL: &str = "op-ai-prompts-test";
/// Benutzerbibliothek im Einstellungsordner.
pub const USER_FILE: &str = "ai-prompt-library.json";

/// Trägt die Commands ein.
pub fn register(r: &mut Registry) {
    let mut add = |name, long_running, handler: Handler| {
        r.register(
            CommandMeta {
                name,
                args: "JsonValue",
                ret: "JsonValue",
                long_running,
            },
            handler,
        );
    };
    add("ai.promptsLibrary", false, library);
    add("ai.promptsTest", true, test);
}

fn library_error(e: &LibraryError) -> CmdError {
    CmdError::new(ErrorCode::InvalidInput, "err-ai-prompts-library")
        .with_arg("de", e.message_de())
        .with_arg("en", e.message_en())
        .with_detail(e.message_de())
}

/// Schreibzugriffe auf die Benutzerbibliothek nacheinander.
#[derive(Default)]
struct UserFile(Mutex<()>);

fn user_path(app: &App) -> PathBuf {
    app.config().paths.settings.join(USER_FILE)
}

fn load_user(app: &App) -> Result<PromptLibrary, CmdError> {
    match std::fs::read_to_string(user_path(app)) {
        Ok(text) => PromptLibrary::parse(&text, OPENSPIDER_VERSION).map_err(|e| library_error(&e)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(PromptLibrary::default()),
        Err(e) => {
            Err(CmdError::new(ErrorCode::Io, "err-ai-prompts-file").with_detail(e.to_string()))
        }
    }
}

fn store_user(app: &App, library: &PromptLibrary) -> Result<(), CmdError> {
    let path = user_path(app);
    let write = || {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, library.to_json())?;
        std::fs::rename(&tmp, &path)
    };
    write().map_err(|e: std::io::Error| {
        CmdError::new(ErrorCode::Io, "err-ai-prompts-file").with_detail(e.to_string())
    })
}

/// Ändert die Benutzerbibliothek und speichert sie.
fn change_user<T>(
    app: &App,
    change: impl FnOnce(&mut PromptLibrary) -> Result<T, CmdError>,
) -> Result<T, CmdError> {
    let lock = app.ext::<UserFile>();
    let _one = lock.0.lock().unwrap_or_else(|p| p.into_inner());
    let mut library = load_user(app)?;
    let out = change(&mut library)?;
    store_user(app, &library)?;
    Ok(out)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Source {
    System,
    User,
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "camelCase", deny_unknown_fields)]
enum LibraryArgs {
    List,
    Take {
        source: Source,
        provider: String,
        id: String,
        /// Kennungen, die im Entwurf schon vergeben sind.
        #[serde(default)]
        taken: BTreeSet<String>,
    },
    Save {
        prompt: Value,
    },
    Remove {
        provider: String,
        id: String,
    },
    Import {
        #[serde(default)]
        text: Option<String>,
        #[serde(default)]
        path: Option<PathBuf>,
    },
    Export {
        #[serde(default)]
        path: Option<PathBuf>,
        /// Angaben der Anbieter aus dem Entwurf des Profils (INTEG-190).
        #[serde(default)]
        providers: BTreeMap<String, ProviderPart>,
    },
}

/// Modelle, die der verbundene Anbieter für diesen Prompt nennt: `None` ohne geladene Liste, sonst ob es das gewählte gibt und die
/// passenden zur Auswahl.
fn offered(
    app: &App,
    def: &PromptDef,
    category: PromptCategory,
) -> Option<(bool, BTreeSet<String>)> {
    // Die Moderation hat ein festes Modell und steht in keiner Liste.
    if category == PromptCategory::Moderation {
        return None;
    }
    let live = super::ai_settings::live_models(app).all();
    let live = live.get(&def.provider).filter(|l| !l.is_empty())?;
    let ids: BTreeSet<&str> = live.iter().map(|m| m.model.id.as_str()).collect();
    // OpenAI nennt in seiner Liste keine Endpunkte; welche Modelle Vektoren liefern, weiß der Katalog.
    let lists = super::ai_settings::lists_for(app).ok()?;
    let fits = lists
        .by_provider
        .get(&def.provider)
        .into_iter()
        .flatten()
        .filter(|(m, _)| ids.contains(m.model.id.as_str()))
        .filter(|(m, _)| match Endpoint::parse(&m.model.endpoint) {
            Some(Endpoint::Embeddings) => category == PromptCategory::Embeddings,
            Some(Endpoint::Decisions) | None => false,
            Some(_) => category == PromptCategory::Chat,
        })
        .filter(|(m, _)| !def.takes_image() || m.model.capabilities.vision)
        .map(|(m, _)| m.model.id.clone())
        .collect();
    Some((ids.contains(def.model.as_str()), fits))
}

/// Hinweis, wenn der verbundene Anbieter das Modell eines Prompts nicht nennt (INTEG-168 „beim Verbinden nachgeprüft“). Er hält den
/// Prompt nicht auf: Ein Lauf prüft das Modell selbst (08 AI-011).
pub(super) fn model_issue(app: &App, def: &PromptDef) -> Option<IssueView> {
    let (available, _) = offered(app, def, def.category()?)?;
    (!available && !def.model.trim().is_empty()).then(|| IssueView {
        code: "modelUnavailable",
        field: "model",
        value: def.model.clone(),
        blocking: false,
        de: format!(
            "Modell beim verbundenen Anbieter nicht verfügbar: {}",
            def.model
        ),
        en: format!(
            "Model is not available from the connected provider: {}",
            def.model
        ),
    })
}

/// Lädt die Modellliste des Anbieters, wenn er einen Schlüssel hat und sie fehlt; ein Fehler heißt „ohne Prüfung“.
async fn load_models(app: &App, def: &PromptDef) {
    let cfg = CrawlConfig::default();
    let (Some(need), Ok(env)) = (model_need(def), super::ai_run::run_env(app, &cfg)) else {
        return;
    };
    super::ai_models::loader(app).prepare(env, &[need]).await;
}

fn library<'a>(app: &'a App, _: CallCtx, args: Value) -> BoxFuture<'a, CmdResult> {
    Box::pin(async move {
        super::ai_run::preview_required(app)?;
        let system = || PromptLibrary::bundled().map_err(|e| library_error(&e));
        match parse_args(args)? {
            LibraryArgs::List => {
                Ok(json!({"system": system()?.prompts, "user": load_user(app)?.prompts}))
            }
            LibraryArgs::Take {
                source,
                provider,
                id,
                taken,
            } => {
                let library = match source {
                    Source::System => system()?,
                    Source::User => load_user(app)?,
                };
                let def = library
                    .find(&provider, &id)
                    .ok_or_else(|| CmdError::invalid_input("err-ai-prompts-none", "id"))?;
                let prompt = instantiate(def, &taken);
                load_models(app, &prompt).await;
                let offered = prompt.category().and_then(|c| offered(app, &prompt, c));
                Ok(json!({
                    "prompt": prompt,
                    "available": offered.as_ref().map(|(available, _)| available),
                    "models": offered.map(|(_, models)| models).unwrap_or_default(),
                }))
            }
            LibraryArgs::Save { prompt } => {
                let def: PromptDef = serde_json::from_value(prompt).map_err(|e| {
                    CmdError::invalid_input("err-invalid-args", "prompt").with_detail(e.to_string())
                })?;
                // Dieselben Regeln wie für eine Datei: Was gespeichert ist, muss sich wieder lesen lassen.
                let one = PromptLibrary {
                    prompts: vec![def.clone()],
                    ..PromptLibrary::default()
                };
                PromptLibrary::parse(&one.to_json(), OPENSPIDER_VERSION)
                    .map_err(|e| library_error(&e))?;
                let (id, added) = change_user(app, |l| Ok(l.add(&def)))?;
                Ok(json!({"id": id, "added": added}))
            }
            LibraryArgs::Remove { provider, id } => {
                let removed = change_user(app, |l| Ok(l.remove(&provider, &id)))?;
                Ok(json!({ "removed": removed }))
            }
            LibraryArgs::Import { text, path } => {
                let text = match (text, path) {
                    (Some(text), _) => text,
                    (None, Some(path)) => std::fs::read_to_string(&path).map_err(|e| {
                        CmdError::new(ErrorCode::Io, "err-ai-prompts-file")
                            .with_detail(e.to_string())
                    })?,
                    (None, None) => {
                        return Err(CmdError::invalid_input("err-ai-prompts-library", "text"))
                    }
                };
                let file = PromptLibrary::parse(&text, OPENSPIDER_VERSION)
                    .map_err(|e| library_error(&e))?;
                let added = change_user(app, |l| {
                    for (provider, part) in &file.providers {
                        l.providers.insert(provider.clone(), part.clone());
                    }
                    Ok(file.prompts.iter().filter(|p| l.add(p).1).count())
                })?;
                Ok(json!({
                    "added": added,
                    "known": file.prompts.len() - added,
                    "providers": file.providers,
                }))
            }
            LibraryArgs::Export { path, providers } => {
                let mut library = load_user(app)?;
                for (provider, part) in providers {
                    let known = library.providers.entry(provider).or_default();
                    known.provider_send_empty_input = part.provider_send_empty_input;
                    if part.provider_system_prompt.is_some() {
                        known.provider_system_prompt = part.provider_system_prompt;
                    }
                }
                let used: BTreeSet<&str> = library
                    .prompts
                    .iter()
                    .map(|p| p.provider.as_str())
                    .collect();
                library.providers.retain(|provider, part| {
                    used.contains(provider.as_str()) && *part != ProviderPart::default()
                });
                let text = library.to_json();
                if let Some(path) = &path {
                    std::fs::write(path, &text).map_err(|e| {
                        CmdError::new(ErrorCode::Io, "err-ai-prompts-file")
                            .with_detail(e.to_string())
                    })?;
                }
                Ok(json!({"text": text, "path": path, "prompts": library.prompts.len()}))
            }
        }
    })
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
struct TestArgs {
    /// Prompt im Entwurf; ohne ihn liefert die Operation nur den Stand des Testbudgets.
    prompt: Option<Value>,
    url: String,
    /// Einstellungen der Anbieter im Entwurf (INTEG-190); ohne Angabe die des Crawls.
    providers: Option<BTreeMap<String, PromptProvider>>,
    /// Nur für die Einwilligung vormerken (08 AI-018), nichts senden.
    prepare: bool,
    budget_micro_usd: Option<u64>,
}

/// Prompts, für die ein Fenster gerade die Einwilligung einholt.
#[derive(Default)]
struct Planned(Mutex<HashMap<WindowId, CrawlConfig>>);

fn plan(app: &App, window: &WindowId, cfg: Option<CrawlConfig>) {
    #[derive(Default)]
    struct Registered(std::sync::OnceLock<()>);
    app.ext::<Registered>().0.get_or_init(|| {
        super::ai_consent::register_window_recipient_source(
            app,
            Arc::new(|app: &App, window: &WindowId| {
                let plans = app.ext::<Planned>();
                let plans = plans.0.lock().unwrap_or_else(|p| p.into_inner());
                let settings = app.settings_snapshot().ai_app;
                // Ein Plan enthält genau einen Prompt. Ob dessen Ollama-Modell in der Cloud rechnet, vermerkt
                // `ai_consent` mit der geladenen Modellliste an jeder Zeile der Fensterquellen (AI-006).
                plans
                    .get(window)
                    .map(|cfg| flows(cfg, &settings, &[]))
                    .unwrap_or_default()
            }),
        );
    });
    let plans = app.ext::<Planned>();
    let mut plans = plans.0.lock().unwrap_or_else(|p| p.into_inner());
    match cfg {
        Some(cfg) => plans.insert(window.clone(), cfg),
        None => plans.remove(window),
    };
}

fn invalid(key: &str) -> CmdError {
    CmdError::new(ErrorCode::InvalidInput, key)
}

fn result_json(url: &str, r: PromptTestResult) -> Value {
    let sum = |f: fn(&RequestRecord) -> Option<u64>| {
        let known: Vec<u64> = r.requests.iter().filter_map(|q| f(&q.record)).collect();
        (!known.is_empty()).then(|| known.iter().sum::<u64>())
    };
    let sent = !r.exchanges.is_empty();
    json!({
        "url": url,
        "status": r.status,
        "input": r.input,
        "empty": r.empty.map(|e| json!({"sends": e.sends, "byPrompt": e.by_prompt})),
        "system": r.system,
        "truncated": r.truncated,
        "answer": r.answer,
        "exchanges": r.exchanges.iter().map(|e| json!({"body": e.body, "reply": e.reply})).collect::<Vec<_>>(),
        "sent": sent,
        "cacheHit": !r.requests.is_empty() && r.requests.iter().all(|q| q.record.cache_hit),
        "inputTokens": sum(|q| q.input_tokens),
        "outputTokens": sum(|q| q.output_tokens),
        "durationMs": sum(|q| Some(q.duration_ms)).filter(|_| sent),
        "costMicroUsd": sum(|q| Some(q.cost.0)),
        "priceUnknown": r.requests.iter().any(|q| q.record.price_source == PriceSource::Unpriced),
    })
}

/// `ai.promptsTest` → Operation; Ergebnis `{result, budget}`, ohne Prompt oder mit `prepare` ist `result` leer.
fn test<'a>(app: &'a App, ctx: CallCtx, args: Value) -> BoxFuture<'a, CmdResult> {
    Box::pin(async move {
        super::ai_run::preview_required(app)?;
        let args: TestArgs = parse_args(args)?;
        let budget = app.ext::<Budget>();
        if let Some(limit) = args.budget_micro_usd {
            budget.set_limit(MicroUsd(limit));
        }
        plan(app, &ctx.window, None);
        let report = |budget: Arc<Budget>| {
            let handle = app.ops().spawn(OP_LABEL, false, move |_, _| {
                Box::pin(async move { Ok(json!({"result": null, "budget": budget.json()})) })
            });
            to_json(&handle)
        };
        let Some(prompt) = args.prompt else {
            return report(budget);
        };
        let s = app
            .sessions()
            .current(&ctx.window)
            .ok_or_else(|| CmdError::new(ErrorCode::NoCrawl, "err-no-crawl"))?;
        super::ai_run::guard_ai_action(app, &s).await?;
        if !s.writable {
            return Err(CmdError::new(ErrorCode::Permission, "err-crawl-readonly"));
        }
        // Seitenangaben und Extraktoren gibt es nur so, wie dieser Crawl sie gespeichert hat.
        let mut cfg = (*s.config).clone();
        cfg.ai.enabled = true;
        cfg.ai.prompts = vec![prompt];
        if let Some(providers) = args.providers {
            cfg.ai.prompt_providers = providers;
        }
        cfg.embeddings.enabled = false;
        let entry = read_prompts(&cfg, &cfg.ai.prompts).remove(0);
        if let Some(issue) = entry.issues.iter().find(|i| i.blocks()) {
            return Err(prompt_error(issue));
        }
        let Some(mut def) = entry.def else {
            return Err(invalid("err-ai-prompts-none"));
        };
        // Ein ausgeschalteter Prompt lässt sich testen.
        def.enabled = true;
        cfg.ai.prompts = vec![to_json(&def)?];
        if args.prepare {
            plan(app, &ctx.window, Some(cfg));
            return report(budget);
        }
        let url = args.url.trim().to_string();
        let env = super::ai_run::run_env(app, &cfg).map_err(|e| internal("ai run env", e))?;
        let owned = app.clone();
        let handle = app.ops().spawn(OP_LABEL, true, move |token, _| {
            Box::pin(async move {
                let _one = budget.running.lock().await;
                if budget.is_exhausted() {
                    return Err(invalid("err-ai-tester-budget"));
                }
                let control = RunControl::new();
                let abort = control.clone();
                let cancelled = Arc::new(tokio::sync::Notify::new());
                let notify = cancelled.clone();
                let _cancel = token.on_cancel(move || {
                    abort.abort();
                    notify.notify_one();
                });
                // Erst die Adresse: Ein ungültiger Test sendet nichts, auch keinen Abruf einer Modellliste.
                let address = url.clone();
                let url_id = owned
                    .read_pool()
                    .run(s.key.clone(), move |file, _| {
                        os_store::ai::suggestions::url_id_of(file.conn(), &address)
                    })
                    .await?
                    .ok_or_else(|| {
                        invalid("err-ai-tester-url").with_detail(os_fetch::redact::url(&url))
                    })?;
                let needs: Vec<_> = model_need(&def).into_iter().collect();
                let prepared = tokio::select! {
                    prepared = super::ai_models::prepare(&owned, env, &needs, &s.path) => prepared?,
                    _ = cancelled.notified() => {
                        return Err(CmdError::new(ErrorCode::Cancelled, "err-cancelled"));
                    }
                };
                let ledger = budget.clone();
                let result = tokio::task::spawn_blocking(move || {
                    let mut images = def
                        .takes_image()
                        .then(|| os_engine::ai_images::run_images(&s.path, &cfg, &[]))
                        .transpose()
                        .map_err(|e| store_error(&e))?;
                    if let Some(images) = &mut images {
                        images.entries.retain(|e| e.url_id == url_id);
                        images.loader = Some(crate::session::protection::shared_images(
                            &owned, &s.path, &cfg,
                        )?);
                    }
                    run_blocking(&PromptTest {
                        env: &prepared.env,
                        ledger: &ledger.ledger,
                        crawl_path: &s.path,
                        config: &cfg,
                        prompt: &def,
                        pages: os_engine::prompt_input::reader(),
                        images: images.as_ref(),
                        url_id,
                        control: &control,
                    })
                    .map_err(super::ai_run::job_error)
                })
                .await
                .map_err(|e| internal("ai prompts test", e.to_string()))??;
                if result.status == BUDGET_EXCEEDED {
                    budget.set_exhausted(true);
                }
                Ok(json!({"result": result_json(&url, result), "budget": budget.json()}))
            })
        });
        to_json(&handle)
    })
}

/// Der erste Befund, der den Prompt aufhält, in beiden Sprachen.
fn prompt_error(issue: &PromptIssue) -> CmdError {
    invalid("err-ai-prompts-library")
        .with_arg("de", issue.message_de())
        .with_arg("en", issue.message_en())
        .with_detail(issue.message_de())
}
