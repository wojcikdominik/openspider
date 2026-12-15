//! Fehlertyp von `os-engine`.

use os_model::ModelError;
use os_store::StoreError;

/// Fehler der Engine.
#[derive(Debug, thiserror::Error)]
pub enum EngineError {
    /// Fehler der Crawl-Datei.
    #[error(transparent)]
    Store(#[from] StoreError),
    /// Modellfehler (Konfiguration, Zeitstempel).
    #[error(transparent)]
    Model(#[from] ModelError),
    /// Dateisystemfehler.
    #[error("Dateifehler: {0}")]
    Io(#[from] std::io::Error),
    /// Ungültige Eingabe (Start-URL, Konfiguration).
    #[error("ungültige Eingabe: {0}")]
    Invalid(String),
    /// Neuberechnung wurde abgebrochen.
    #[error("Neuberechnung abgebrochen")]
    Cancelled,
    /// Ein Hintergrund-Task ist abgebrochen oder in Panik geraten.
    #[error("interner Fehler: {0}")]
    Join(String),
    /// Ein mit Zielschutz (`block`) begonnener Crawl soll mit einem Abrufer ohne diesen Schutz weiterlaufen
    /// (06 OUT-275, Klärung 7): Fortsetzen, URLs hinzufügen und Neu crawlen werden abgewiesen, bevor etwas geschrieben
    /// oder abgerufen wird.
    #[error(
        "Der Crawl wurde mit Zielschutz begonnen (private_targets = block) und lässt sich nur mit Zielschutz \
         weiterführen"
    )]
    PrivateTargetsRequired,
    /// Noch nicht umgesetzt (Stub, `STUB(M1-Pxx)`).
    #[error("nicht implementiert: {0}")]
    NotImplemented(&'static str),
}
