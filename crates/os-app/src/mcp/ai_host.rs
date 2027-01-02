//! Umgebung der KI-Werkzeuge im MCP-Server der App (10 AGENT-030): dieselben Schlüssel, Einwilligungen, Preise und
//! Modelllisten wie die Läufe der Oberfläche. Ein Lauf erscheint als Operation der App und lässt sich dort abbrechen.
use std::path::Path;
use std::sync::Arc;

use os_ai::run::images::SharedImages;
use os_ai::run::{controls, ModelListLoader, RunEnv};
use os_mcp::ai_host::{AiHost, AiLease};
use os_model::config::AiAppSettings;
use os_model::CrawlConfig;

use crate::commands::{ai_links, ai_models, ai_redirects, ai_run, ai_suggest};
use crate::runtime::WeakApp;
use crate::session::{control, SessionService};
use crate::{App, CmdError};

pub struct Host(pub WeakApp);

fn text(e: CmdError) -> String {
    e.detail.unwrap_or(e.message_key)
}

impl Host {
    fn app(&self) -> Result<App, String> {
        self.0.upgrade().ok_or_else(|| "App closed".into())
    }

    /// Frei, wenn weder ein eigener Crawl auf der Datei läuft noch die App etwas anderes tut (AGENT-020).
    fn idle(app: &App, path: &Path) -> Result<(), String> {
        let service = app.ext::<SessionService>();
        let quitting = service.quitting.load(std::sync::atomic::Ordering::SeqCst);
        let sessions = app.sessions().all();
        if sessions
            .iter()
            .any(|s| s.path == path && ai_run::own_crawl_running(s))
        {
            return Err("the crawl is running in the app; retry when it has ended".into());
        }
        if quitting || control::busy_operations(app) {
            return Err("the app is busy with another operation; retry when it has ended".into());
        }
        Ok(())
    }
}

impl AiHost for Host {
    fn settings(&self) -> Result<AiAppSettings, String> {
        Ok(self.app()?.settings_snapshot().ai_app)
    }

    fn env(&self, cfg: &CrawlConfig) -> Result<RunEnv, String> {
        ai_run::run_env(&self.app()?, cfg)
    }

    fn lists(&self) -> Result<ModelListLoader, String> {
        Ok(ai_models::loader(&self.app()?))
    }

    fn images(&self, path: &Path, cfg: &CrawlConfig) -> Result<Arc<SharedImages>, String> {
        crate::session::protection::shared_images(&self.app()?, path, cfg).map_err(text)
    }

    fn check(&self, path: &Path) -> Result<(), String> {
        Self::idle(&self.app()?, path)
    }

    fn begin(&self, path: &Path, tool: &'static str) -> Result<AiLease, String> {
        let app = self.app()?;
        let label = match tool {
            "redirect_mapping" => ai_redirects::OP_LABEL,
            "internal_link_suggestions" => ai_links::OP_LABEL,
            "suggest_metadata" => ai_suggest::OP_LABEL,
            _ => ai_run::OP_LABEL,
        };
        let service = app.ext::<SessionService>();
        // Unter derselben Sperre wie Start und Fortsetzen eines Crawls.
        let _guard = app.handle().block_on(service.mutation.lock());
        Self::idle(&app, path)?;
        let (lease, done) = tokio::sync::oneshot::channel::<()>();
        let path = path.to_path_buf();
        app.ops().spawn(label, true, move |token, _| {
            Box::pin(async move {
                let _cancel = token.on_cancel(move || controls().abort(&path));
                // Endet mit dem Aufruf des Werkzeugs: Dann fällt der Sender.
                let _ = done.await;
                Ok(serde_json::Value::Null)
            })
        });
        Ok(Box::new(lease))
    }
}
