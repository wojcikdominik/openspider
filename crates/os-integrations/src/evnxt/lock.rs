//! Sperren über Prozessgrenzen (CLOUD-012): eine Übertragung je Crawl, eine gleichzeitig je Konto.
//!
//! Das Betriebssystem gibt eine Dateisperre mit dem Ende des Prozesses frei. Anlegen und Löschen der Sperrdateien laufen unter
//! einer eigenen, kurz gehaltenen Sperre; sonst könnte ein Prozess eine gerade gelöschte Datei sperren.
use std::fs::{File, OpenOptions, TryLockError};
use std::io;
use std::path::{Path, PathBuf};

const EXTENSION: &str = "sperre";

#[derive(Debug, Clone)]
pub(super) struct Locks {
    dir: PathBuf,
}

/// Gehaltene Sperre; der Drop gibt sie frei und entfernt die Datei.
#[derive(Debug)]
pub(super) struct Held {
    locks: Locks,
    path: PathBuf,
    file: Option<File>,
}

impl Locks {
    pub(super) fn new(dir: PathBuf) -> Self {
        Self { dir }
    }

    /// `None`, wenn ein anderer Vorgang sie hält. `name` darf nur Zeichen enthalten, die in Dateinamen erlaubt sind.
    pub(super) fn try_acquire(&self, name: &str) -> io::Result<Option<Held>> {
        let _guard = self.guard()?;
        self.try_path(self.dir.join(format!("{name}.{EXTENSION}")))
    }

    /// Entfernt Sperrdateien beendeter Prozesse.
    pub(super) fn remove_stale(&self) -> io::Result<()> {
        let stale: Vec<Held> = {
            let _guard = self.guard()?;
            let mut held = Vec::new();
            for entry in std::fs::read_dir(&self.dir)? {
                let path = entry?.path();
                if path.extension().is_some_and(|e| e == EXTENSION) {
                    held.extend(self.try_path(path)?);
                }
            }
            held
        };
        drop(stale);
        Ok(())
    }

    fn try_path(&self, path: PathBuf) -> io::Result<Option<Held>> {
        let file = open(&path)?;
        match file.try_lock() {
            Ok(()) => Ok(Some(Held {
                locks: self.clone(),
                path,
                file: Some(file),
            })),
            Err(TryLockError::WouldBlock) => Ok(None),
            Err(TryLockError::Error(e)) => Err(e),
        }
    }

    fn guard(&self) -> io::Result<File> {
        std::fs::create_dir_all(&self.dir)?;
        let file = open(&self.dir.join("sperren"))?;
        file.lock()?;
        Ok(file)
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        let guard = self.locks.guard();
        // Erst schließen: Windows löscht keine offene Datei.
        self.file = None;
        if guard.is_ok() {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

fn open(path: &Path) -> io::Result<File> {
    OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    // spec: CLOUD-012
    #[test]
    fn a_lock_is_exclusive_and_leaves_no_file() {
        let dir = tempfile::tempdir().unwrap();
        let locks = Locks::new(dir.path().join("a"));
        let held = locks.try_acquire("crawl").unwrap().unwrap();
        // Ein zweiter Zugriff öffnet die Datei neu und steht damit für einen anderen Prozess.
        assert!(Locks::new(dir.path().join("a"))
            .try_acquire("crawl")
            .unwrap()
            .is_none());
        assert!(locks.try_acquire("anderer").unwrap().is_some());
        drop(held);
        assert!(!dir.path().join("a").join("crawl.sperre").exists());
        assert!(locks.try_acquire("crawl").unwrap().is_some());
    }

    // spec: CLOUD-012
    #[test]
    fn the_lock_file_of_an_ended_process_does_not_block() {
        let dir = tempfile::tempdir().unwrap();
        let locks = Locks::new(dir.path().into());
        std::fs::write(dir.path().join("crawl.sperre"), "").unwrap();
        let held = locks.try_acquire("laufend").unwrap().unwrap();
        locks.remove_stale().unwrap();
        assert!(!dir.path().join("crawl.sperre").exists());
        assert!(dir.path().join("laufend.sperre").exists());
        drop(held);
    }

    // spec: CLOUD-012
    #[test]
    fn many_threads_never_hold_the_same_lock_twice() {
        use std::sync::atomic::{AtomicU32, Ordering};
        let dir = tempfile::tempdir().unwrap();
        let locks = Locks::new(dir.path().into());
        let inside = AtomicU32::new(0);
        std::thread::scope(|s| {
            for _ in 0..4 {
                s.spawn(|| {
                    for _ in 0..50 {
                        if let Some(held) = locks.try_acquire("crawl").unwrap() {
                            assert_eq!(inside.fetch_add(1, Ordering::SeqCst), 0);
                            std::thread::yield_now();
                            inside.fetch_sub(1, Ordering::SeqCst);
                            drop(held);
                        }
                    }
                });
            }
        });
    }
}
