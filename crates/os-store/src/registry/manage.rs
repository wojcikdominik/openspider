//! Regeln und Ausführung der Verwaltungsaktionen (OUT-228, OUT-287): eine Quelle für App und Kommandozeile.
//!
//! **Prüfen, dann ändern:** Jede Aktion prüft zuerst alle betroffenen Crawls ([`Manager::check`]). Ist einer
//! abgewiesen, ändert sie nichts. Erst danach wird ausgeführt; scheitert dabei das Dateisystem, bleibt Erledigtes
//! bestehen und steht im Ergebnis.
//!
//! **Nur Dateien der Verwaltung:** Aktionen nehmen Kennungen, nie Pfade. Eine Crawl-Datei, die nur ein symbolischer
//! Link ist, zählt nicht als verwaltete Datei: Sie wird weder gelöscht noch beschrieben ([`Reason::NotFound`]).
use super::*;
use std::collections::{BTreeMap, HashSet};

/// Grund einer Abweisung oder eines Fehlschlags; [`Reason::as_str`] ist der stabile Schlüssel (OUT-287).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Reason {
    NotFound,
    Locked,
    ProjectLocked,
    Running,
    OwnerWaiting,
    NameExists,
    ProjectNotFound,
    ProjectNotEmpty,
    ConfirmationRequired,
    IoError,
}

impl Reason {
    /// Schlüssel in der Ausgabe der Kommandozeile.
    pub fn as_str(self) -> &'static str {
        match self {
            Reason::NotFound => "not_found",
            Reason::Locked => "locked",
            Reason::ProjectLocked => "project_locked",
            Reason::Running => "running",
            Reason::OwnerWaiting => "owner_waiting",
            Reason::NameExists => "name_exists",
            Reason::ProjectNotFound => "project_not_found",
            Reason::ProjectNotEmpty => "project_not_empty",
            Reason::ConfirmationRequired => "confirmation_required",
            Reason::IoError => "io_error",
        }
    }
}

/// Aktion auf einen Crawl, für die eigene Regeln gelten.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CrawlAction {
    Delete,
    Move,
    Rename,
}

/// Regel für einen Crawl (OUT-228, OUT-287): laufend oder von einem Besitzer geführt → nicht löschen, nicht
/// verschieben; ein laufender Crawl darf umbenannt werden (nur Metadaten). Gesperrt (selbst oder über das Projekt) →
/// nicht löschen, nicht umbenennen. `own_lock` ist die Sperre des Crawls selbst, `l.locked` schließt das Projekt ein.
fn refusal(
    l: &CrawlListing,
    own_lock: bool,
    action: CrawlAction,
    now: Timestamp,
) -> Option<Reason> {
    let state = l.effective_state(now);
    // Umbenennen bleibt erlaubt, solange der Crawl läuft oder sein Besitzer auf das Fortsetzen wartet (OUT-286).
    let renamable = state == CrawlState::Running || l.waits_for_resume(now);
    if l.occupied(now) && !(action == CrawlAction::Rename && renamable) {
        return Some(if state == CrawlState::Paused {
            Reason::OwnerWaiting
        } else {
            Reason::Running
        });
    }
    if action != CrawlAction::Move && l.locked {
        return Some(if own_lock {
            Reason::Locked
        } else {
            Reason::ProjectLocked
        });
    }
    None
}

/// Geprüfter Crawl: Eintrag (sofern bekannt) und Grund der Abweisung.
#[derive(Debug, Clone)]
pub struct Checked {
    /// Kennung wie angegeben.
    pub id: String,
    /// Eintrag der Verwaltung.
    pub listing: Option<CrawlListing>,
    /// Grund der Abweisung; `None` = zulässig.
    pub reason: Option<Reason>,
}

/// Gespeicherter Vergleich (OUT-150), in dem ein Crawl verwendet wird.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedComparison {
    /// Datei (`.oscompare`).
    pub path: PathBuf,
    /// Name des Vergleichs.
    pub name: String,
}

/// Betroffenes Objekt eines Ergebnisses.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    /// Crawl (Kennung wie angegeben).
    Crawl(String),
    /// Projekt (Name).
    Project(String),
}

/// Ausgang je Objekt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Done,
    /// Bei der Prüfung abgewiesen, nichts geändert.
    Refused,
    /// Bei der Ausführung gescheitert.
    Failed,
}

/// Ergebnis je Objekt.
#[derive(Debug, Clone)]
pub struct ItemResult {
    pub target: Target,
    pub outcome: Outcome,
    pub reason: Option<Reason>,
    /// Ursache für Menschen (Dateisystemfehler).
    pub detail: Option<String>,
    /// Name des Crawls bzw. neuer Name nach dem Umbenennen.
    pub name: String,
    /// Freigegebene Bytes (Löschen).
    pub freed_bytes: Option<u64>,
    /// Vergleiche, die durch das Löschen nicht mehr verfügbar sind.
    pub comparisons: Vec<String>,
}

impl ItemResult {
    fn new(target: Target, outcome: Outcome) -> Self {
        ItemResult {
            target,
            outcome,
            reason: None,
            detail: None,
            name: String::new(),
            freed_bytes: None,
            comparisons: Vec::new(),
        }
    }

    /// Abgewiesen mit Grund.
    pub fn refused(target: Target, reason: Reason) -> Self {
        ItemResult {
            reason: Some(reason),
            ..ItemResult::new(target, Outcome::Refused)
        }
    }

    /// An einem Fehler gescheitert.
    pub fn failed(target: Target, error: &StoreError) -> Self {
        ItemResult {
            reason: Some(Reason::IoError),
            detail: Some(error.to_string()),
            ..ItemResult::new(target, Outcome::Failed)
        }
    }

    fn done(target: Target, name: &str) -> Self {
        ItemResult {
            name: name.to_string(),
            ..ItemResult::new(target, Outcome::Done)
        }
    }
}

/// Die Abweisungen einer Prüfung; leer, wenn alles zulässig ist.
pub fn refusals(checked: &[Checked]) -> Vec<ItemResult> {
    checked
        .iter()
        .filter_map(|c| {
            c.reason
                .map(|r| ItemResult::refused(Target::Crawl(c.id.clone()), r))
        })
        .collect()
}

impl Manager {
    /// Prüft Crawls für eine Aktion, ohne etwas zu ändern. Doppelte Kennungen zählen einmal; eine unlesbare Kennung
    /// (auch ein Pfad) ist unbekannt.
    pub fn check(
        &mut self,
        ids: &[String],
        action: CrawlAction,
        now: Timestamp,
    ) -> Result<Vec<Checked>, StoreError> {
        let mut seen = HashSet::new();
        let mut checked = Vec::new();
        for id in ids {
            let unknown = || Checked {
                id: id.clone(),
                listing: None,
                reason: Some(Reason::NotFound),
            };
            let Ok(parsed) = id.trim().parse::<CrawlId>() else {
                checked.push(unknown());
                continue;
            };
            if !seen.insert(parsed) {
                continue;
            }
            match self.get(&parsed) {
                Ok(l) => {
                    let reason = if is_link(&l.path)? {
                        Some(Reason::NotFound)
                    } else {
                        let own_lock = self.index.read(&l.path)?.locked;
                        refusal(&l, own_lock, action, now)
                    };
                    checked.push(Checked {
                        id: parsed.to_string(),
                        listing: Some(l),
                        reason,
                    });
                }
                Err(StoreError::NotFound(_)) => checked.push(unknown()),
                // Einen symbolischen Link öffnet schon das Einlesen nicht.
                Err(StoreError::Io { path, .. }) if is_link(&path).unwrap_or(false) => {
                    checked.push(unknown());
                }
                Err(e) => return Err(e),
            }
        }
        Ok(checked)
    }

    /// Prüft das Löschen eines Projekts: Gründe am Projekt und an seinen Crawls. Zulässig ist es nur, wenn das zweite
    /// Ergebnis leer ist.
    pub fn check_project_delete(
        &mut self,
        project: &Project,
        with_crawls: bool,
        now: Timestamp,
    ) -> Result<(Vec<Checked>, Vec<ItemResult>), StoreError> {
        let target = || Target::Project(project.name.clone());
        if project.locked {
            return Ok((
                Vec::new(),
                vec![ItemResult::refused(target(), Reason::ProjectLocked)],
            ));
        }
        let ids: Vec<String> = self
            .list()?
            .crawls
            .into_iter()
            .filter(|l| l.meta.project == project.name)
            .map(|l| l.meta.crawl_id.to_string())
            .collect();
        if !ids.is_empty() && !with_crawls {
            return Ok((
                Vec::new(),
                vec![ItemResult::refused(target(), Reason::ProjectNotEmpty)],
            ));
        }
        let checked = self.check(&ids, CrawlAction::Delete, now)?;
        let refused = refusals(&checked);
        Ok((checked, refused))
    }

    /// Projekt mit genau diesem Namen. Anders als bei den Aktionen der App zählt die Kennung nicht: Nach einem
    /// Umbenennen kann sie wie der Name eines anderen Projekts lauten.
    pub fn project_named(&mut self, name: &str) -> Result<Option<Project>, StoreError> {
        Ok(self.projects()?.into_iter().find(|p| p.name == name))
    }

    /// Ob ein anderes Projekt diesen Namen trägt (ohne Groß-/Kleinschreibung).
    pub fn project_name_taken(
        &mut self,
        name: &str,
        except_id: Option<&str>,
    ) -> Result<bool, StoreError> {
        let wanted = name.to_lowercase();
        Ok(self
            .projects()?
            .iter()
            .any(|p| Some(p.id.as_str()) != except_id && p.name.to_lowercase() == wanted))
    }

    /// Löscht geprüfte Crawls nacheinander. Jeder wird unmittelbar vorher noch einmal geprüft: Zwischen Prüfung,
    /// Rückfrage und Löschen kann ein anderer Prozess ihn fortgesetzt oder gesperrt haben.
    pub fn delete_checked(&mut self, checked: &[Checked], now: Timestamp) -> Vec<ItemResult> {
        checked
            .iter()
            .map(|c| {
                let target = Target::Crawl(c.id.clone());
                match self.delete_one(&c.id, now) {
                    Ok(result) => result,
                    Err(e) => ItemResult::failed(target, &e),
                }
            })
            .collect()
    }

    /// Löscht ein geprüftes Projekt samt seinen Crawls. Der Eintrag verschwindet nur, wenn alle Crawls gelöscht sind.
    pub fn delete_project_checked(
        &mut self,
        project: &Project,
        checked: &[Checked],
        now: Timestamp,
    ) -> Vec<ItemResult> {
        let target = Target::Project(project.name.clone());
        let mut results = self.delete_checked(checked, now);
        let last = match results.iter().find(|r| r.outcome != Outcome::Done) {
            Some(r) => ItemResult {
                target,
                comparisons: Vec::new(),
                ..r.clone()
            },
            None => match self.remove_project(&project.id) {
                Ok(()) => ItemResult::done(target, &project.name),
                // Ein Crawl ist während des Löschens dazugekommen.
                Err(StoreError::InvalidInput(_)) => {
                    ItemResult::refused(target, Reason::ProjectNotEmpty)
                }
                Err(e) => ItemResult::failed(target, &e),
            },
        };
        results.push(last);
        results
    }

    fn delete_one(&mut self, id: &str, now: Timestamp) -> Result<ItemResult, StoreError> {
        let target = Target::Crawl(id.to_string());
        let checked = self.check(&[id.to_string()], CrawlAction::Delete, now)?;
        let Some(Checked {
            listing: Some(l),
            reason: None,
            ..
        }) = checked.first()
        else {
            let reason = checked
                .first()
                .and_then(|c| c.reason)
                .unwrap_or(Reason::NotFound);
            return Ok(ItemResult::refused(target, reason));
        };
        let comparisons = self.comparisons_of(&l.meta.crawl_id)?;
        self.delete(&l.meta.crawl_id, now)?;
        Ok(ItemResult {
            freed_bytes: Some(l.file_bytes),
            comparisons: comparisons.into_iter().map(|c| c.name).collect(),
            ..ItemResult::done(target, &l.meta.name)
        })
    }

    /// Benennt einen Crawl um (OUT-287); anders als [`Manager::rename`] auch einen laufenden.
    pub fn rename_checked(
        &mut self,
        id: &str,
        name: &str,
        now: Timestamp,
    ) -> Result<Vec<ItemResult>, StoreError> {
        validate_name(name)?;
        let checked = self.check(&[id.to_string()], CrawlAction::Rename, now)?;
        let refused = refusals(&checked);
        if !refused.is_empty() {
            return Ok(refused);
        }
        Ok(self.write_all(&checked, "name", name, name))
    }

    /// Ordnet Crawls einem vorhandenen Projekt zu; ein leerer Name entfernt die Zuordnung.
    pub fn move_checked(
        &mut self,
        ids: &[String],
        project: &str,
        now: Timestamp,
    ) -> Result<Vec<ItemResult>, StoreError> {
        if !project.is_empty() && self.project_named(project)?.is_none() {
            return Ok(vec![ItemResult::refused(
                Target::Project(project.to_string()),
                Reason::ProjectNotFound,
            )]);
        }
        let checked = self.check(ids, CrawlAction::Move, now)?;
        let refused = refusals(&checked);
        if !refused.is_empty() {
            return Ok(refused);
        }
        Ok(self.write_all(&checked, "project", project, project))
    }

    fn write_all(
        &mut self,
        checked: &[Checked],
        key: &str,
        value: &str,
        name: &str,
    ) -> Vec<ItemResult> {
        checked
            .iter()
            .filter_map(|c| {
                let target = Target::Crawl(c.id.clone());
                let l = c.listing.as_ref()?;
                Some(match self.put(&l.path, key, value) {
                    Ok(()) => ItemResult::done(target, name),
                    Err(e) => ItemResult::failed(target, &e),
                })
            })
            .collect()
    }

    /// Legt ein Projekt an, sofern der Name frei ist.
    pub fn create_project_checked(
        &mut self,
        id: &str,
        name: &str,
    ) -> Result<ItemResult, StoreError> {
        validate_name(name)?;
        let target = Target::Project(name.to_string());
        if self.project_name_taken(name, None)? {
            return Ok(ItemResult::refused(target, Reason::NameExists));
        }
        self.create_project(id, name)?;
        Ok(ItemResult::done(target, name))
    }

    /// Benennt ein Projekt samt der Zuordnung seiner Crawls um. Scheitert ein Crawl am Dateisystem, stehen die schon
    /// geänderten mit im Ergebnis.
    pub fn rename_project_checked(
        &mut self,
        old: &str,
        new: &str,
        now: Timestamp,
    ) -> Result<Vec<ItemResult>, StoreError> {
        validate_name(new)?;
        let target = Target::Project(old.to_string());
        let Some(p) = self.project_named(old)? else {
            return Ok(vec![ItemResult::refused(target, Reason::ProjectNotFound)]);
        };
        if p.locked {
            return Ok(vec![ItemResult::refused(target, Reason::ProjectLocked)]);
        }
        if self.project_name_taken(new, Some(&p.id))? {
            return Ok(vec![ItemResult::refused(target, Reason::NameExists)]);
        }
        let ids: Vec<String> = self
            .list()?
            .crawls
            .into_iter()
            .filter(|l| l.meta.project == p.name)
            .map(|l| l.meta.crawl_id.to_string())
            .collect();
        let checked = self.check(&ids, CrawlAction::Move, now)?;
        let refused = refusals(&checked);
        if !refused.is_empty() {
            return Ok(refused);
        }
        let mut results = self.write_all(&checked, "project", new, new);
        if let Some(e) = results.iter().find(|r| r.outcome == Outcome::Failed) {
            let failed = ItemResult {
                target,
                ..e.clone()
            };
            results.push(failed);
            return Ok(results);
        }
        self.set_project_name(&p.id, new)?;
        Ok(vec![ItemResult::done(target, new)])
    }

    /// Entfernt den Eintrag eines Projekts, dem kein Crawl mehr zugeordnet ist.
    pub fn remove_project(&mut self, id: &str) -> Result<(), StoreError> {
        let Some(p) = self.projects()?.into_iter().find(|p| p.id == id) else {
            return Ok(());
        };
        if p.locked || p.crawls > 0 {
            return Err(StoreError::InvalidInput(
                "Projekt ist gesperrt oder nicht leer".into(),
            ));
        }
        self.forget_project(id)
    }

    /// Gespeicherte Vergleiche, in denen der Crawl vorkommt (OUT-150), nach Name sortiert. Sie liegen im Unterordner
    /// `comparisons` jedes bekannten Speicherorts; der Dateiname trägt beide Kennungen.
    pub fn comparisons_of(&self, id: &CrawlId) -> Result<Vec<SavedComparison>, StoreError> {
        let id = id.to_string();
        let mut found = BTreeMap::new();
        for dir in self.locations()? {
            let entries = match std::fs::read_dir(dir.join("comparisons")) {
                Ok(entries) => entries,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
                Err(e) => return Err(StoreError::io(&dir, e)),
            };
            for entry in entries.flatten() {
                let path = entry.path();
                let file = entry.file_name().to_string_lossy().into_owned();
                // `file_type` folgt keinem symbolischen Link.
                if !file.ends_with(".oscompare")
                    || !file.contains(&id)
                    || !entry.file_type().is_ok_and(|t| t.is_file())
                {
                    continue;
                }
                let name = comparison_name(&path).unwrap_or(file);
                found.insert((name.clone(), path.clone()), SavedComparison { path, name });
            }
        }
        Ok(found.into_values().collect())
    }
}

/// Vermerkt in einem Vergleich, dass einer seiner Crawls gelöscht ist. Der Vergleich ließe sich ohnehin nicht mehr
/// öffnen; ein Fehler hält das Löschen deshalb nicht auf.
pub(super) fn mark_unavailable(comparisons: &[SavedComparison]) {
    for c in comparisons {
        let _ = crate::open::open_sqlite(
            &c.path,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
        .and_then(|db| {
            db.execute(
                "INSERT INTO metadata(key,value) VALUES('status','unavailable') \
                 ON CONFLICT(key) DO UPDATE SET value=excluded.value",
                [],
            )
        });
    }
}

fn comparison_name(path: &Path) -> Option<String> {
    let db = crate::open::open_sqlite(
        path,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .ok()?;
    db.query_row("SELECT value FROM metadata WHERE key='name'", [], |r| {
        r.get(0)
    })
    .ok()
}

fn is_link(path: &Path) -> Result<bool, StoreError> {
    match std::fs::symlink_metadata(path) {
        Ok(m) => Ok(m.file_type().is_symlink()),
        Err(e) => Err(StoreError::io(path, e)),
    }
}

/// Namen von Crawls und Projekten: nicht leer, keine Steuerzeichen.
pub fn validate_name(name: &str) -> Result<(), StoreError> {
    if name.trim().is_empty() || name.chars().any(char::is_control) {
        return Err(StoreError::InvalidInput(
            "Name darf nicht leer sein oder Steuerzeichen enthalten".into(),
        ));
    }
    Ok(())
}
