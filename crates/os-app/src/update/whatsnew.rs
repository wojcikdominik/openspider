//! OUT-257 „Neuigkeiten nach einem Update“: decides at the desktop start whether this is the first start of a newer
//! version. The decision only compares versions and local files – no network. Notes, language and display belong to the
//! frontend (`features/update/WhatsNew.tsx`); it learns the result through `app.info` (`whatsNew`) and stores the shown
//! version with `settings.set` (`updates.lastStartedVersion`).
use std::path::Path;
use std::sync::OnceLock;

use os_model::settings::AppSettings;
use semver::Version;

use crate::dto::WhatsNewInfo;
use crate::runtime::App;

/// Management databases of the crawls (`os-store`); they stay in the app folder even when crawl files are relocated.
const MANAGEMENT_FILES: [&str; 2] = [".registry.sqlite", ".index.sqlite"];

#[derive(Default)]
struct Installation {
    /// Data of an earlier installation existed before this start wrote anything.
    existed: OnceLock<bool>,
    /// Running version; set only by the desktop start ([`on_startup`]), so bridge and test apps announce nothing.
    current: OnceLock<Version>,
}

/// What the start of `current` means for the stored version (OUT-257).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decision {
    /// Same version as last time.
    Nothing,
    /// No dialog, but the stored version changes: first installation, an older version than last time, or an unreadable
    /// stored version.
    Store,
    /// First start of a newer version. `None`: the last version is unknown (update from a version without this
    /// function), so only the notes of the current version are shown.
    Announce(Option<Version>),
}

/// Pure decision by SemVer precedence, pre-releases included (`1.0.0-beta.3 < 1.0.0-beta.10 < 1.0.0-rc.1 < 1.0.0`);
/// build metadata does not matter. After an older version the next update announces again. An unreadable stored value counts
/// as unknown: nothing is shown, the running version is stored (Nachtrag 22.12.2026).
pub fn decide(current: &Version, stored: Option<&str>, installed_before: bool) -> Decision {
    use std::cmp::Ordering;
    match stored.map(|raw| Version::parse(raw.trim())) {
        Some(Ok(previous)) => match previous.cmp_precedence(current) {
            Ordering::Less => Decision::Announce(Some(previous)),
            Ordering::Equal => Decision::Nothing,
            Ordering::Greater => Decision::Store,
        },
        Some(Err(_)) => Decision::Store,
        None if installed_before => Decision::Announce(None),
        None => Decision::Store,
    }
}

/// True if `settings_dir` or `crawls_dir` holds settings or crawl management data. Reads presence only.
pub fn installed_before(settings_dir: &Path, crawls_dir: &Path) -> bool {
    AppSettings::path_in(settings_dir).exists()
        || AppSettings::broken_aside(settings_dir)
        || MANAGEMENT_FILES
            .iter()
            .any(|name| crawls_dir.join(name).exists())
}

/// Remembers the state found before the startup services may create settings or management data.
pub(crate) fn remember_installation(app: &App, existed: bool) {
    let _ = app.ext::<Installation>().existed.set(existed);
}

fn decision(app: &App, installation: &Installation, current: &Version) -> Decision {
    decide(
        current,
        app.settings_snapshot()
            .updates
            .last_started_version
            .as_deref(),
        installation.existed.get().copied().unwrap_or(false),
    )
}

/// Desktop start of `current`: stores the version at once if there is nothing to announce. An announced version is
/// stored only when the dialog is shown, so a start that ends before that does not swallow it.
pub fn on_startup(app: &App, current: &Version) {
    let installation = app.ext::<Installation>();
    let _ = installation.current.set(current.clone());
    if decision(app, &installation, current) != Decision::Store {
        return;
    }
    let version = super::policy::display_version(current);
    if app
        .settings()
        .apply_patch(&serde_json::json!({"updates":{"lastStartedVersion":version}}))
        .is_err()
    {
        tracing::warn!("Zuletzt gestartete Version konnte nicht gespeichert werden");
    }
}

/// `whatsNew` of `app.info`: present until the running version is stored as shown.
pub fn pending(app: &App) -> Option<WhatsNewInfo> {
    let installation = app.ext::<Installation>();
    let current = installation.current.get()?;
    match decision(app, &installation, current) {
        Decision::Announce(previous) => Some(WhatsNewInfo {
            previous: previous.as_ref().map(super::policy::display_version),
        }),
        Decision::Nothing | Decision::Store => None,
    }
}
