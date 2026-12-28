//! Modelllisten vor einem KI-Lauf der App (08 AI-011, Klarstellung 27.12.2026): Verbindet `os_ai::run::lists` mit den
//! Listen dieser App. Beim Programmstart wird nichts geladen (04 INTEG-011), der Verbindungsstatus eines Kontos
//! (INTEG-001) ändert sich nicht.
use os_ai::run::{ModelListLoader, ModelNeed, PreparedEnv, RunEnv};
use os_model::CrawlConfig;

use crate::dto::{CmdError, ErrorCode};
use crate::App;

/// Lädt in die Listen, die auch „Verbinden“ füllt, mit derselben Frist.
pub(crate) fn loader(app: &App) -> ModelListLoader {
    ModelListLoader::new(
        super::ai_settings::live_models(app),
        super::ai_accounts::TEST_TIMEOUT,
    )
}

/// Lädt vor einem Lauf über die Crawl-Datei `path` die fehlenden Listen. Stoppen, Pause und Schließen der Datei brechen
/// währenddessen ab, bevor etwas gesendet oder geschrieben ist.
pub(super) async fn prepare(
    app: &App,
    env: RunEnv,
    needs: &[ModelNeed],
    path: &std::path::Path,
) -> Result<PreparedEnv, CmdError> {
    loader(app)
        .prepare_for(env, needs, path)
        .await
        .ok_or_else(|| CmdError::new(ErrorCode::Cancelled, "err-cancelled"))
}

/// Umgebung eines Voranschlags: Er sendet nichts (AI-012), auch keinen Abruf einer Modellliste.
pub(super) fn estimate_env(
    app: &App,
    cfg: &CrawlConfig,
    needs: impl FnOnce(&RunEnv) -> Vec<ModelNeed>,
) -> Result<RunEnv, String> {
    let env = super::ai_run::run_env(app, cfg)?;
    let needs = needs(&env);
    Ok(loader(app).assume(env, &needs))
}
