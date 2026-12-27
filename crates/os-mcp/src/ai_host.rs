//! Umgebung der KI-Werkzeuge (10 AGENT-030): Einstellungen, Schlüssel, Einwilligung, Modelllisten und Bilder kommen vom
//! Prozess, in dem der Server läuft. Die App reicht ihre eigene Umgebung über [`crate::ToolContext::ai_host`]; ohne sie gilt
//! [`Standalone`] (STDIO, Besitzerart `mcp-stdio`).
use std::any::Any;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use os_ai::keys::AiKeyStore;
use os_ai::policy::ConsentGate;
use os_ai::run::images::SharedImages;
use os_ai::run::{
    FileConsentStore, ModelListCache, ModelListLoader, RunEnv, CONSENT_FILE, LIST_TIMEOUT,
};
use os_model::config::AiAppSettings;
use os_model::settings::AppSettings;
use os_model::{Clock, CrawlConfig};

use crate::permissions::DomainPolicy;
use crate::ToolContext;

/// Belegt die Crawl-Datei im Prozess, bis der Wert fällt.
pub type AiLease = Box<dyn Any + Send>;

/// Was die KI-Werkzeuge vom Prozess brauchen. Fehlertexte nennen nie einen Schlüssel.
pub trait AiHost: Send + Sync {
    /// App-Einstellungen (Endpunkte, Schwärzung).
    fn settings(&self) -> Result<AiAppSettings, String>;
    /// Umgebung eines Laufs für die Konfiguration des Crawls.
    fn env(&self, cfg: &CrawlConfig) -> Result<RunEnv, String>;
    /// Lädt fehlende Modelllisten vor einem Lauf (AI-011).
    fn lists(&self) -> Result<ModelListLoader, String>;
    /// Bilder der Crawl-Datei für Bildfragen (AI-026).
    fn images(&self, path: &Path, cfg: &CrawlConfig) -> Result<Arc<SharedImages>, String>;
    /// Ist die Datei frei? `Err` nennt, was sie belegt (`busy`).
    fn check(&self, _path: &Path) -> Result<(), String> {
        Ok(())
    }
    /// Prüft wie [`AiHost::check`] und belegt die Datei für den Lauf von `tool`.
    fn begin(&self, path: &Path, _tool: &'static str) -> Result<AiLease, String> {
        self.check(path)?;
        Ok(Box::new(()))
    }
}

/// Umgebung ohne App: Einstellungen und Einwilligungen aus dem Einstellungsordner, Schlüssel aus
/// `OPENSPIDER_AI_KEY_<ANBIETER>` bzw. dem Schlüsselbund (AI-009).
pub struct Standalone {
    settings_dir: PathBuf,
    keys: Arc<AiKeyStore>,
    clock: Arc<dyn Clock>,
    targets: DomainPolicy,
}

impl Standalone {
    pub fn new(settings_dir: PathBuf, clock: Arc<dyn Clock>, targets: DomainPolicy) -> Self {
        Self {
            settings_dir,
            keys: Arc::new(AiKeyStore::new(os_fetch::secrets::secret_store_from_env())),
            clock,
            targets,
        }
    }

    /// Mit eigener Schlüsselquelle statt Umgebung und Schlüsselbund.
    pub fn with_keys(mut self, keys: Arc<AiKeyStore>) -> Self {
        self.keys = keys;
        self
    }
}

impl AiHost for Standalone {
    fn settings(&self) -> Result<AiAppSettings, String> {
        AppSettings::load(&self.settings_dir)
            .map(|s| s.ai_app)
            .map_err(|e| e.to_string())
    }

    fn env(&self, cfg: &CrawlConfig) -> Result<RunEnv, String> {
        let consent = ConsentGate::with_store(Arc::new(FileConsentStore::new(
            self.settings_dir.join(CONSENT_FILE),
        )))?;
        RunEnv::from_settings(
            &self.settings()?,
            cfg,
            &self.keys,
            consent,
            self.clock.clone(),
            "mcp-stdio",
        )
    }

    fn lists(&self) -> Result<ModelListLoader, String> {
        static LISTS: OnceLock<Arc<ModelListCache>> = OnceLock::new();
        Ok(ModelListLoader::new(
            LISTS.get_or_init(Default::default).clone(),
            LIST_TIMEOUT,
        ))
    }

    fn images(&self, path: &Path, cfg: &CrawlConfig) -> Result<Arc<SharedImages>, String> {
        use os_engine::ai_images::{needs_protection, CrawlImageLoader, ImageFetchPlan};
        use os_fetch::{guard, Fetch, FetchConfig, HttpFetcher};
        let secrets = os_fetch::secrets::secret_store_from_env();
        let plan =
            ImageFetchPlan::new(cfg, &*secrets, self.clock.clone()).map_err(|e| e.to_string())?;
        // Wie beim Fortsetzen (OUT-275): Ein geschützt begonnener Crawl lädt auch seine Bilder geschützt.
        let policy = if needs_protection(path).map_err(|e| e.to_string())? {
            self.targets.protecting_private_targets()
        } else {
            self.targets.clone()
        };
        let build = |cfg: &FetchConfig| -> Result<Arc<dyn Fetch>, String> {
            let inner = HttpFetcher::new(cfg.clone())
                .map_err(|e| e.to_string())?
                .refusing_declared_oversize();
            let rule = crate::target::guard_rule(policy.clone(), policy.allows_private_targets());
            guard::ProtectedFetcher::from_fetcher(inner, rule)
                .map(|f| Arc::new(f) as Arc<dyn Fetch>)
                .map_err(|e| e.to_string())
        };
        let (internal, external) = (build(&plan.internal)?, build(&plan.external)?);
        let loader = CrawlImageLoader::new(path, cfg, plan, internal, external, self.clock.clone())
            .map_err(|e| e.to_string())?;
        Ok(Arc::new(SharedImages::new(Arc::new(loader))))
    }
}

/// Gastgeber des Aufrufs: der des Servers, sonst [`Standalone`].
pub(crate) fn of(ctx: &ToolContext) -> Arc<dyn AiHost> {
    ctx.ai_host.clone().unwrap_or_else(|| {
        Arc::new(Standalone::new(
            ctx.settings_dir.clone(),
            ctx.clock.clone(),
            ctx.target_policy.clone(),
        ))
    })
}
