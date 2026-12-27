//! Bilder der Alt-Text-Vorschläge (08 AI-073, M4-V02): Einträge aus der Crawl-Datei, Geltungsbereich und „Bild anzeigen“
//! im Prüfbereich (AI-026). Abgerufen wird ausschließlich über den Bildlader der App (`session::protection`).
use std::collections::BTreeSet;

use os_ai::custom::EndpointExt;
use os_ai::run::images::SharedImages;
use os_ai::tasks::suggest::alt::{alt_images, AltImage};

use super::*;

/// Je Bild-ID ein Eintrag.
pub(super) type Images = BTreeMap<i64, AltImage>;

/// Bilder der Crawl-Datei nach AI-026 und AI-073 (kein Abruf).
pub(super) async fn read(
    app: &App,
    key: &crate::pool::CrawlKey,
    path: &std::path::Path,
    cfg: &CrawlConfig,
) -> Result<Images, CmdError> {
    let question = Element::Alt.mismatch_question();
    let true_at = mismatch_true_at(cfg, question);
    let unfit: BTreeSet<(i64, Option<String>)> = app
        .read_pool()
        .run(key.clone(), move |file, _| {
            store::image_answers(file.conn(), question)
        })
        .await?
        .into_iter()
        .filter(|(_, _, p)| *p < true_at)
        .map(|(id, alt, _)| (id, alt))
        .collect();
    let (path, cfg) = (path.to_path_buf(), cfg.clone());
    tokio::task::spawn_blocking(move || {
        let pages = os_engine::ai_input::load_pages(&path, &cfg)?;
        let pairs = os_engine::ai_images::load_images(&path, &pages)?;
        Ok(alt_images(
            &pairs,
            &unfit,
            cfg.image.alt_max_chars,
            cfg.ai.images.include_external,
        ))
    })
    .await
    .map_err(|e| internal("ai suggest images", e.to_string()))?
    .map_err(|e: os_store::StoreError| store_error(&e))
}

/// [`read`] nur, wenn `args` Alt-Texte enthält.
pub(super) async fn read_for(
    app: &App,
    s: &crate::runtime::sessions::SessionInfo,
    args: &PlanArgs,
) -> Result<Images, CmdError> {
    if elements_of(args, &s.config)?.contains(&Element::Alt) {
        read(app, &s.key, &s.path, &s.config).await
    } else {
        Ok(Images::new())
    }
}

/// Bild-IDs des Geltungsbereichs (AI-070, AI-073): Standard = betroffene Bilder, „alle“ = alle Bilder nach AI-026.
pub(super) fn scope_ids(
    images: &Images,
    scope: &Scope,
    segment: SegmentFn<'_>,
) -> Result<Vec<i64>, CmdError> {
    let within = |ids: Vec<i64>| -> Vec<i64> {
        let wanted: BTreeSet<i64> = ids.into_iter().collect();
        images
            .keys()
            .copied()
            .filter(|id| wanted.contains(id))
            .collect()
    };
    Ok(match scope {
        Scope::Default => images
            .iter()
            .filter(|(_, i)| i.affected)
            .map(|(id, _)| *id)
            .collect(),
        Scope::All => images.keys().copied().collect(),
        Scope::Selected { url_ids } => within(url_ids.clone()),
        Scope::Segment { segment_id } => within(segment(*segment_id)?),
    })
}

/// Belegter Bild-Token-Schätzwert des Modells aus der mitgelieferten Preistabelle (AI-010).
pub(super) fn catalog_image_tokens(plan: &TaskPlan) -> Option<os_ai::catalog::ImageTokens> {
    let m = &plan.model_ref;
    PriceTable::bundled()
        .ok()?
        .get(&PriceKey::new(&m.provider, &m.model, m.endpoint))?
        .image_tokens
        .clone()
}

/// Sprachen der Alt-Text-Einträge (Seite der maßgeblichen Einbindung) für die Sprachregel.
pub(super) fn languages(records: &[store::ElementRecord]) -> BTreeMap<i64, Option<String>> {
    records
        .iter()
        .map(|r| {
            let lang = r.subject.as_ref().and_then(|s| s.language.clone());
            (r.url_id, lang)
        })
        .collect()
}

/// Liegt die Einwilligung für Alt-Text-Vorschläge mit fremden Bildern beim Anbieter der Modellwahl vor (AI-018)?
fn external_granted(app: &App, cfg: &CrawlConfig) -> Result<bool, CmdError> {
    let settings = app.settings_snapshot().ai_app;
    let Some((plan, ..)) = element_plan(Element::Alt, cfg, &settings, &known_plans(app, cfg))
    else {
        return Ok(false);
    };
    let mut fields = Element::Alt.fields();
    fields.insert(os_ai::policy::InputField::ExternalImage);
    let key =
        os_ai::policy::ConsentKey::new(&plan.model.provider, Element::Alt.task().as_str(), fields)
            .with_origin(
                os_ai::custom::find(&settings, &plan.model.provider).map(EndpointExt::origin),
            );
    let gate = crate::commands::ai_consent::consent_gate(app)?;
    Ok(gate.check(&key).is_granted())
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ImageArgs {
    url_id: i64,
}

/// `ai.suggestImage`: lädt genau ein Bild auf Klick nach denselben Regeln wie ein KI-Lauf (AI-026, „Vorschau im
/// Prüfbereich“) und liefert es als Data-URL; nichts wird gespeichert. Ist das Bild nicht abrufbar, steht der Status mit
/// Detailgrund im Ergebnis.
pub(super) fn suggest_image<'a>(
    app: &'a App,
    ctx: CallCtx,
    args: Value,
) -> BoxFuture<'a, CmdResult> {
    Box::pin(async move {
        preview_required(app)?;
        let s = session(app, &ctx)?;
        let a: ImageArgs = parse_args(args)?;
        if crate::commands::ai_run::own_crawl_running(&s) {
            // AI-026: nie während des laufenden Crawls.
            return Err(CmdError::new(
                ErrorCode::CrawlRunning,
                "err-ai-run-crawl-running",
            ));
        }
        let (url, is_internal): (String, bool) = app
            .read_pool()
            .run(s.key.clone(), move |file, _| {
                store::image_target(file.conn(), a.url_id)
            })
            .await?;
        // Fremde Hosts, auch als Ziel einer Weiterleitung, nur mit Option und Einwilligung (AI-018, AI-026).
        let option = s.config.ai.images.include_external;
        let foreign = option && external_granted(app, &s.config)?;
        if !is_internal && !foreign {
            let detail = if option {
                "external_consent"
            } else {
                "external"
            };
            return Ok(json!({ "status": "Skipped (scope)", "detail": detail }));
        }
        let (app2, path, cfg) = (app.clone(), s.path.clone(), s.config.clone());
        let loader = tokio::task::spawn_blocking(move || {
            crate::session::protection::image_loader(&app2, &path, &cfg)
        })
        .await
        .map_err(|e| internal("ai suggest image", e.to_string()))??;
        let shown = SharedImages::new(loader)
            .ready(
                &url,
                foreign,
                "openai",
                os_ai::catalog::limits::DEFAULT_MAX_IMAGE_BASE64_BYTES,
            )
            .await;
        Ok(match shown {
            Ok(lease) => json!({
                "dataUrl": format!(
                    "data:{};base64,{}",
                    lease.image.media_type,
                    os_ai::adapters::openai_responses::image::encode_base64(&lease.image.bytes)
                ),
                "width": lease.image.dimensions.0,
                "height": lease.image.dimensions.1,
            }),
            Err(refusal) => {
                let (status, detail) = refusal.status();
                json!({ "status": status.to_string(), "detail": detail })
            }
        })
    })
}
