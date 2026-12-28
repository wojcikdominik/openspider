//! Crawls und Projekte verwalten (OUT-287): Löschen, Umbenennen, Verschieben, Projekte. Die Regeln stehen in
//! `os_store::registry::manage` und gelten ebenso für die App; hier liegen nur Rückfrage, Ausgabe und Exit-Code.

use std::io::{BufRead, IsTerminal, Write};
use std::path::Path;

use os_model::time::{IdSource, RandomIds};
use os_model::{Clock, SystemClock};
use os_store::registry::manage::{
    refusals, validate_name, Checked, CrawlAction, ItemResult, Outcome, Reason, Target,
};
use os_store::registry::Manager;
use os_store::StoreError;
use serde_json::{json, Map, Value};

use crate::args::RunArgs;
use crate::exit::{CliError, Exit};

/// Ob der Aufruf ein Verwaltungsbefehl ist.
pub fn requested(args: &RunArgs) -> bool {
    !args.delete_crawl.is_empty()
        || args.rename_crawl.is_some()
        || !args.move_crawl.is_empty()
        || args.create_project.is_some()
        || args.rename_project.is_some()
        || args.delete_project.is_some()
        || args.list_projects
}

/// Führt den Befehl aus; Ergebnis nach stdout, Meldungen nach stderr.
pub fn run(args: &RunArgs, crawls: &Path) -> Result<(String, Exit), CliError> {
    for name in [
        args.rename_crawl.as_ref().map(|v| &v[1]),
        args.create_project.as_ref(),
        args.rename_project.as_ref().map(|v| &v[1]),
    ]
    .into_iter()
    .flatten()
    {
        validate_name(name).map_err(|e| CliError::usage(e.to_string()))?;
    }
    if args.list_projects {
        return list_projects(args, crawls);
    }
    let (action, results) = match execute(args, crawls) {
        Ok(done) => done,
        // Schon der Verwaltungsordner ist nicht nutzbar (z. B. schreibgeschützt): nichts geändert, jedes Objekt nennt
        // den Fehler.
        Err((action, targets, e)) if is_io(&e) => (
            action,
            targets
                .into_iter()
                .map(|t| ItemResult::failed(t, &e))
                .collect(),
        ),
        Err((_, _, e)) => return Err(CliError::internal(e.to_string())),
    };
    let exit = if results.iter().any(|r| r.outcome == Outcome::Failed) {
        Exit::CrawlFailed
    } else if results.iter().any(|r| r.outcome == Outcome::Refused) {
        Exit::Usage
    } else {
        Exit::Ok
    };
    for r in &results {
        if let Some(detail) = &r.detail {
            eprintln!("Fehler: {}: {detail}", target_text(&r.target));
        }
    }
    crate::print_stdout(&if args.json {
        json_report(action, exit == Exit::Ok, &results)
    } else {
        text_report(action, &results)
    });
    let done = results
        .iter()
        .filter(|r| r.outcome == Outcome::Done)
        .count();
    let summary = match exit {
        Exit::Ok => format!("{done} Objekt(e) geändert"),
        Exit::Usage if done == 0 => "abgelehnt, nichts geändert".to_string(),
        _ => format!("{done} Objekt(e) geändert, der Rest nicht"),
    };
    Ok((summary, exit))
}

/// Dateisystemfehler im Sinn von Exit 3; SQLite meldet einen schreibgeschützten Ordner als eigenen Fehler.
fn is_io(e: &StoreError) -> bool {
    matches!(e, StoreError::Io { .. } | StoreError::Sqlite(_))
}

type Failure = (&'static str, Vec<Target>, StoreError);

fn execute(args: &RunArgs, crawls: &Path) -> Result<(&'static str, Vec<ItemResult>), Failure> {
    let crawl_targets = |ids: &[String]| ids.iter().cloned().map(Target::Crawl).collect::<Vec<_>>();
    if !args.delete_crawl.is_empty() {
        let action = "delete-crawl";
        return delete_crawls(args, crawls)
            .map(|r| (action, r))
            .map_err(|e| (action, crawl_targets(&args.delete_crawl), e));
    }
    if let Some([id, name]) = args.rename_crawl.as_deref() {
        let action = "rename-crawl";
        return Manager::open(crawls)
            .and_then(|mut m| m.rename_checked(id, name, SystemClock.now()))
            .map(|r| (action, r))
            .map_err(|e| (action, crawl_targets(std::slice::from_ref(id)), e));
    }
    if !args.move_crawl.is_empty() {
        let action = "move-crawl";
        let project = args.to_project.as_deref().unwrap_or_default();
        return Manager::open(crawls)
            .and_then(|mut m| m.move_checked(&args.move_crawl, project, SystemClock.now()))
            .map(|r| (action, r))
            .map_err(|e| (action, crawl_targets(&args.move_crawl), e));
    }
    if let Some(name) = &args.create_project {
        let action = "create-project";
        let id = RandomIds.new_crawl_id(SystemClock.now()).to_string();
        return Manager::open(crawls)
            .and_then(|mut m| m.create_project_checked(&id, name))
            .map(|r| (action, vec![r]))
            .map_err(|e| (action, vec![Target::Project(name.clone())], e));
    }
    if let Some([old, new]) = args.rename_project.as_deref() {
        let action = "rename-project";
        return Manager::open(crawls)
            .and_then(|mut m| m.rename_project_checked(old, new, SystemClock.now()))
            .map(|r| (action, r))
            .map_err(|e| (action, vec![Target::Project(old.clone())], e));
    }
    let name = args.delete_project.clone().unwrap_or_default();
    let action = "delete-project";
    delete_project(args, crawls, &name)
        .map(|r| (action, r))
        .map_err(|e| (action, vec![Target::Project(name)], e))
}

fn delete_crawls(args: &RunArgs, crawls: &Path) -> Result<Vec<ItemResult>, StoreError> {
    let mut m = Manager::open(crawls)?;
    let checked = m.check(&args.delete_crawl, CrawlAction::Delete, SystemClock.now())?;
    let refused = refusals(&checked);
    if !refused.is_empty() {
        return Ok(refused);
    }
    if !confirmed(args, &m, &checked)? {
        return Ok(checked
            .into_iter()
            .map(|c| ItemResult::refused(Target::Crawl(c.id), Reason::ConfirmationRequired))
            .collect());
    }
    Ok(m.delete_checked(&checked, SystemClock.now()))
}

fn delete_project(
    args: &RunArgs,
    crawls: &Path,
    name: &str,
) -> Result<Vec<ItemResult>, StoreError> {
    let target = || Target::Project(name.to_string());
    let mut m = Manager::open(crawls)?;
    let Some(project) = m.project_named(name)? else {
        return Ok(vec![ItemResult::refused(target(), Reason::ProjectNotFound)]);
    };
    let (checked, refused) =
        m.check_project_delete(&project, args.with_crawls, SystemClock.now())?;
    if !refused.is_empty() {
        return Ok(refused);
    }
    if !checked.is_empty() && !confirmed(args, &m, &checked)? {
        return Ok(vec![ItemResult::refused(
            target(),
            Reason::ConfirmationRequired,
        )]);
    }
    Ok(m.delete_project_checked(&project, &checked, SystemClock.now()))
}

/// Ausdrückliche Bestätigung: `--yes` oder die Rückfrage am Terminal. Ohne Terminal gilt nichts als bestätigt.
fn confirmed(args: &RunArgs, m: &Manager, checked: &[Checked]) -> Result<bool, StoreError> {
    if args.yes {
        return Ok(true);
    }
    if !std::io::stdin().is_terminal() || !std::io::stderr().is_terminal() {
        eprintln!("Löschen braucht eine Bestätigung: --yes angeben");
        return Ok(false);
    }
    let listings: Vec<_> = checked.iter().filter_map(|c| c.listing.as_ref()).collect();
    let bytes = listings.iter().map(|l| l.file_bytes).sum();
    let mut names = Vec::new();
    for l in &listings {
        names.extend(
            m.comparisons_of(&l.meta.crawl_id)?
                .into_iter()
                .map(|c| c.name),
        );
    }
    names.sort();
    names.dedup();
    let mut err = std::io::stderr().lock();
    for name in names {
        let _ = writeln!(err, "Nicht mehr verfügbar wird der Vergleich: {name}");
    }
    let _ = write!(
        err,
        "{} Crawl(s) endgültig löschen und {} freigeben? [j/N] ",
        listings.len(),
        size(bytes)
    );
    let _ = err.flush();
    drop(err);
    let mut answer = String::new();
    let _ = std::io::stdin().lock().read_line(&mut answer);
    Ok(is_yes(&answer))
}

fn is_yes(answer: &str) -> bool {
    matches!(
        answer.trim().to_lowercase().as_str(),
        "j" | "ja" | "y" | "yes"
    )
}

fn target_text(target: &Target) -> &str {
    match target {
        Target::Crawl(id) => id,
        Target::Project(name) => name,
    }
}

fn text_report(action: &str, results: &[ItemResult]) -> String {
    let done = match action {
        "delete-crawl" | "delete-project" => "deleted",
        "rename-crawl" | "rename-project" => "renamed",
        "move-crawl" => "moved",
        _ => "created",
    };
    let mut out = String::new();
    for r in results {
        let object = target_text(&r.target);
        let reason = r.reason.map(Reason::as_str).unwrap_or_default();
        match r.outcome {
            Outcome::Refused => out.push_str(&format!("refused {object}: {reason}\n")),
            Outcome::Failed => out.push_str(&format!("failed {object}: {reason}\n")),
            Outcome::Done => {
                out.push_str(&format!("{done} {object}"));
                if !r.name.is_empty() && r.name != object {
                    out.push_str(&format!(" {}", r.name));
                }
                if let Some(bytes) = r.freed_bytes {
                    out.push_str(&format!(" ({})", size(bytes)));
                }
                out.push('\n');
            }
        }
        for name in &r.comparisons {
            out.push_str(&format!("unavailable comparison {name}\n"));
        }
    }
    out
}

fn json_report(action: &str, ok: bool, results: &[ItemResult]) -> String {
    let results: Vec<Value> = results
        .iter()
        .map(|r| {
            let mut item = Map::new();
            match &r.target {
                Target::Crawl(id) => item.insert("id".into(), json!(id)),
                Target::Project(name) => item.insert("project".into(), json!(name)),
            };
            item.insert(
                "result".into(),
                json!(match r.outcome {
                    Outcome::Done => "done",
                    Outcome::Refused => "refused",
                    Outcome::Failed => "failed",
                }),
            );
            item.insert("reason".into(), json!(r.reason.map(Reason::as_str)));
            if let Some(bytes) = r.freed_bytes {
                item.insert("freed_bytes".into(), json!(bytes));
            }
            if !r.comparisons.is_empty() {
                item.insert("comparisons".into(), json!(r.comparisons));
            }
            Value::Object(item)
        })
        .collect();
    format!(
        "{:#}\n",
        json!({"action": action, "ok": ok, "results": results})
    )
}

fn list_projects(args: &RunArgs, crawls: &Path) -> Result<(String, Exit), CliError> {
    let read = || -> Result<_, StoreError> {
        let mut m = Manager::open(crawls)?;
        let projects = m.projects()?;
        Ok((projects, m.list()?.crawls))
    };
    let (projects, crawls) = read().map_err(|e| {
        if is_io(&e) {
            CliError::crawl(format!("Crawl-Ordner nicht nutzbar: {e}"))
        } else {
            CliError::internal(e.to_string())
        }
    })?;
    let rows: Vec<_> = projects
        .into_iter()
        .map(|p| {
            let bytes: u64 = crawls
                .iter()
                .filter(|l| l.meta.project == p.name)
                .map(|l| l.file_bytes)
                .sum();
            (p, bytes)
        })
        .collect();
    crate::print_stdout(&if args.json {
        let rows: Vec<Value> = rows
            .iter()
            .map(|(p, bytes)| {
                json!({"name": p.name, "crawls": p.crawls, "size_bytes": bytes, "locked": p.locked})
            })
            .collect();
        format!("{:#}\n", Value::Array(rows))
    } else {
        let mut lines = vec![["Name", "Crawls", "Size", "Locked"].map(String::from)];
        lines.extend(rows.iter().map(|(p, bytes)| {
            [
                p.name.clone(),
                p.crawls.to_string(),
                size(*bytes),
                if p.locked { "yes" } else { "no" }.to_string(),
            ]
        }));
        crate::listing::align(&lines)
    });
    Ok((format!("{} Projekt(e) aufgelistet", rows.len()), Exit::Ok))
}

/// Größe für Menschen, wie in der Crawl-Verwaltung der App in Schritten von 1000.
fn size(bytes: u64) -> String {
    let mut value = bytes as f64;
    for unit in ["B", "KB", "MB", "GB"] {
        if value < 1000.0 || unit == "GB" {
            return if unit == "B" {
                format!("{bytes} B")
            } else {
                format!("{value:.1} {unit}")
            };
        }
        value /= 1000.0;
    }
    unreachable!("GB ist die letzte Einheit")
}

#[cfg(test)]
mod tests {
    use super::*;

    // spec: OUT-287
    #[test]
    fn only_an_explicit_yes_confirms() {
        for yes in ["j\n", "Ja", " y ", "YES\r\n"] {
            assert!(is_yes(yes), "{yes:?}");
        }
        for no in ["", "\n", "n", "nein", "jein", "ok"] {
            assert!(!is_yes(no), "{no:?}");
        }
    }

    // spec: OUT-287
    #[test]
    fn sizes_are_readable() {
        assert_eq!(size(0), "0 B");
        assert_eq!(size(999), "999 B");
        assert_eq!(size(1500), "1.5 KB");
        assert_eq!(size(5_000_000_000_000), "5000.0 GB");
    }
}
