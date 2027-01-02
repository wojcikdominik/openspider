//! Quelle und Ziel des Mappings aus älteren Crawl-Dateien (AI-080, CRAWL-127).
//!
//! Der Crawl der alten Website ist oft Monate alt. Hat eine Datei eine ältere Schemaversion, liest das Mapping wie der
//! Crawl-Vergleich (OUT-140) eine migrierte Kopie aus dem Arbeitsordner; das Original bleibt Byte für Byte unverändert.
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime};

use os_store::ai::redirect_map::read_error;
use os_store::{CrawlFile, OpenMode, StoreError};

/// Höchstzahl der Kopien, die zugleich aufgehoben werden (Quelle und Ziel zweier Fenster).
const MAX_COPIES: usize = 4;
/// Kopien, die ein beendetes Programm hinterlassen hat, gelten nach dieser Zeit als verwaist.
const LEFTOVER_AFTER: Duration = Duration::from_secs(24 * 60 * 60);
const MARKER: &str = ".redirects-";

/// Größe und Änderungszeit von Datei und `-wal`; ändert sich etwas, ist die Kopie veraltet.
type Stamp = [Option<(u64, Option<SystemTime>)>; 2];

struct Copy {
    source: PathBuf,
    stamp: Stamp,
    path: PathBuf,
}

/// Migrierte Kopien älterer Crawl-Dateien; jede Datei wird je Sitzung nur einmal migriert.
pub struct Copies {
    dir: PathBuf,
    entries: Mutex<(u64, Vec<Copy>)>,
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    name.into()
}

fn stamp(path: &Path) -> Stamp {
    [path.to_path_buf(), with_suffix(path, "-wal")].map(|p| {
        let meta = std::fs::metadata(p).ok()?;
        Some((meta.len(), meta.modified().ok()))
    })
}

fn remove(path: &Path) {
    for suffix in ["", "-wal", "-shm"] {
        let _ = std::fs::remove_file(with_suffix(path, suffix));
    }
}

impl Copies {
    /// Arbeitsordner für die Kopien; er entsteht erst mit der ersten Kopie.
    pub fn new(dir: PathBuf) -> Self {
        for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let ours = entry.file_name().to_string_lossy().contains(MARKER);
            let age = entry.metadata().and_then(|m| m.modified());
            let old = age.is_ok_and(|t| t.elapsed().is_ok_and(|age| age > LEFTOVER_AFTER));
            if ours && old {
                let _ = std::fs::remove_file(entry.path());
            }
        }
        Self {
            dir,
            entries: Mutex::new((0, Vec::new())),
        }
    }

    /// Pfad, unter dem sich `path` im aktuellen Schema lesen lässt: die Datei selbst oder ihre migrierte Kopie.
    pub fn readable(&self, path: &Path) -> Result<PathBuf, StoreError> {
        match CrawlFile::open(path, OpenMode::ReadOnly) {
            Ok(_) => Ok(path.to_path_buf()),
            Err(StoreError::MigrationRequired { .. }) => self.copy_of(path),
            Err(e) => Err(read_error(path, e)),
        }
    }

    /// Öffnet `path` nur lesend, bei älterem Schema seine Kopie.
    pub fn open(&self, path: &Path) -> Result<CrawlFile, StoreError> {
        CrawlFile::open(&self.readable(path)?, OpenMode::ReadOnly).map_err(|e| read_error(path, e))
    }

    fn copy_of(&self, path: &Path) -> Result<PathBuf, StoreError> {
        // Gesperrt bis zum Ende: Zwei Aufrufe migrieren dieselbe Datei nicht doppelt.
        let mut entries = self.entries.lock().unwrap_or_else(|p| p.into_inner());
        let (next, entries) = &mut *entries;
        let stamp = stamp(path);
        if let Some(i) = entries.iter().position(|c| c.source == path) {
            if entries[i].stamp == stamp && entries[i].path.exists() {
                return Ok(entries[i].path.clone());
            }
            remove(&entries.remove(i).path);
        }
        let stem = path
            .file_stem()
            .map_or_else(|| "crawl".into(), |s| s.to_string_lossy().into_owned());
        let copy = loop {
            let name = format!("{stem}{MARKER}{}-{next}.ospider", std::process::id());
            *next += 1;
            let candidate = self.dir.join(name);
            if !candidate.exists() {
                break candidate;
            }
        };
        let file = CrawlFile::migrate_copy(path, &copy).map_err(|e| read_error(path, e))?;
        drop(file);
        while entries.len() >= MAX_COPIES {
            remove(&entries.remove(0).path);
        }
        entries.push(Copy {
            source: path.to_path_buf(),
            stamp,
            path: copy.clone(),
        });
        Ok(copy)
    }
}

impl Drop for Copies {
    fn drop(&mut self) {
        let entries = self.entries.get_mut().unwrap_or_else(|p| p.into_inner());
        for copy in &entries.1 {
            remove(&copy.path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Dir(PathBuf);
    impl Dir {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("os-ai-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
        fn path(&self) -> &Path {
            &self.0
        }
    }
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn archive(version: u32, dir: &Path) -> PathBuf {
        let from = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures/migrations")
            .join(format!("schema-v{version}"))
            .join("crawl.ospider");
        let to = dir.join(format!("v{version}.ospider"));
        std::fs::copy(from, &to).unwrap();
        to
    }

    fn names(dir: &Path) -> usize {
        std::fs::read_dir(dir).map_or(0, |d| d.count())
    }

    // spec: AI-080, CRAWL-127
    #[test]
    fn an_older_file_is_copied_once_and_stays_unchanged() {
        let dir = Dir::new("redirect-copies");
        let work = dir.path().join("work");
        let copies = Copies::new(work.clone());
        for version in [5, 6, 9] {
            let path = archive(version, dir.path());
            let before = std::fs::read(&path).unwrap();
            let copy = copies.readable(&path).unwrap();
            assert!(copy.starts_with(&work), "{version}");
            assert_eq!(copies.readable(&path).unwrap(), copy);
            copies.open(&path).unwrap();
            assert_eq!(std::fs::read(&path).unwrap(), before, "{version}");
        }
        // Eine geänderte Datei bekommt eine neue Kopie, die alte verschwindet.
        let path = dir.path().join("v5.ospider");
        let first = copies.readable(&path).unwrap();
        std::fs::copy(dir.path().join("v6.ospider"), &path).unwrap();
        assert_ne!(copies.readable(&path).unwrap(), first);
        assert!(!first.exists());
        drop(copies);
        assert_eq!(names(&work), 0);
    }

    // spec: AI-080, CRAWL-127
    #[test]
    fn a_current_file_is_read_in_place_and_a_damaged_one_is_named() {
        let dir = Dir::new("redirect-damaged");
        let copies = Copies::new(dir.path().join("work"));
        let current = archive(os_store::SCHEMA_VERSION, dir.path());
        assert_eq!(copies.readable(&current).unwrap(), current);
        let damaged = archive(5, dir.path());
        let bytes = std::fs::read(&damaged).unwrap();
        // Kopf unversehrt, Seiten dahinter überschrieben.
        let mut broken = bytes.clone();
        broken[4096..].fill(0xA5);
        for content in [&broken[..], &bytes[..bytes.len() / 2]] {
            std::fs::write(&damaged, content).unwrap();
            let e = copies.readable(&damaged).unwrap_err();
            assert!(
                matches!(&e, StoreError::Corrupt { path, .. } if *path == damaged),
                "{e:?}"
            );
        }
        assert_eq!(names(&dir.path().join("work")), 0);
    }
}
