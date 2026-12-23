//! Schnittstelle der KI-Warteschlange im Crawl (08 AI-020 [M4], Nachtrag K4-13; Klärung K4-25 Variante A, M4-D05).
//!
//! Die Engine hängt nicht an `os-ai`. Sie kennt nur diese Typen: Je gecrawlter interner Seite übergibt sie die
//! Eingabefelder nach AI-032 ([`PageAiFields`]) an eine Sitzung der KI-Warteschlange ([`AiQueueSession::page`]); am
//! Ende des Laufs meldet sie, wie der Crawl endete ([`AiQueueEnd`]), und wartet bei einem Ende ohne Stoppen, bis die
//! Warteschlange leer ist (erst danach `on_finished`). Die Umsetzung liegt in `os_ai::run`; die Anwendung (App, CLI,
//! MCP STDIO) übergibt sie in `EngineDeps`. Ohne Schalter „KI (Vorschau)“ gibt es keine Warteschlange in den
//! `EngineDeps` (Verhalten von 1.0).
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Arc;

use super::sizes;
use crate::CrawlConfig;

/// Höchstlänge von `image_context` (AI-032).
pub const IMAGE_CONTEXT_MAX_CHARS: usize = 300;
/// Speichergrenze des Inhaltsbereich-Texts in den gespeicherten KI-Eingaben (08 AI-032, Nachtrag K4-24,
/// bestätigt 26.11.2026).
pub const STORED_PAGE_TEXT_MAX_CHARS: usize = 20_000;

/// Bildkontext eines Bildes der Seite (AI-032 `image_context`).
#[derive(Clone, Default, PartialEq, Eq)]
pub struct ImageAiContext {
    /// Aufgelöste Bildadresse (sonst der Rohwert von `src`).
    pub src: String,
    /// Alt-Text, falls vorhanden.
    pub alt: Option<String>,
    /// Bildunterschrift bzw. umgebender Text, höchstens [`IMAGE_CONTEXT_MAX_CHARS`] Zeichen.
    pub context: Option<String>,
}

/// Nur Art und Größe (AI-026).
impl std::fmt::Debug for ImageAiContext {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ImageAiContext")
            .field("src", &sizes::text(&self.src))
            .field("alt", &sizes::optional(&self.alt))
            .field("context", &sizes::optional(&self.context))
            .finish()
    }
}

/// Woher die Felder kommen, die 1.0 nicht in eigenen Spalten speichert (Text des Inhaltsbereichs, alle H2,
/// `html_lang`, Bildkontext; 08 AI-032, Nachtrag „Quelle der Eingabefelder“).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum InputSource {
    /// Aus der gerade geparsten Seite (während des Crawls).
    #[default]
    Parsed,
    /// Aus den gespeicherten KI-Eingaben der Crawl-Datei (Punkt 1).
    Stored,
    /// Aus gespeichertem HTML (`page_html`) neu abgeleitet (Punkt 2; nichts wird nachträglich gespeichert).
    Derived,
    /// Weder gespeichert noch ableitbar (Punkt 3): Fragen mit diesen Feldern erhalten `Skipped (input unavailable)`.
    Unavailable,
}

/// Eingabefelder einer Seiten-URL der Grundmenge G (AI-032) samt den Angaben für den Geltungsbereich.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct PageAiFields {
    /// Kennung in `urls`.
    pub url_id: i64,
    /// Adresse.
    pub url: String,
    /// Inhaltsklasse in Kleinschreibung (`html`, …); leer bei Antworten ohne verwertbaren Inhalt.
    pub content_class: String,
    pub status_code: Option<u16>,
    pub indexable: bool,
    pub title: Option<String>,
    pub meta_description: Option<String>,
    /// Alle H1 in Reihenfolge (aus der Seite bzw. den Spalten `h1_1`, `h1_2`).
    pub h1: Vec<String>,
    /// Alle H2 in Dokumentreihenfolge.
    pub h2: Vec<String>,
    /// Text des Inhaltsbereichs (ONPAGE-140; im Rendering-Modus aus dem gerenderten HTML).
    pub page_text: Option<String>,
    pub word_count: Option<u64>,
    /// Rohwert von `<html lang>`, ohne `lang` `xml:lang` (wie ONPAGE-153).
    pub html_lang: Option<String>,
    /// Sprachcodes der selbstreferenzierenden hreflang-Angaben.
    pub hreflang_self: Vec<String>,
    /// Typen der extrahierten strukturierten Daten; `None` = Extraktion war aus (nicht vorhanden), leere Liste =
    /// extrahiert, nichts gefunden (K4-26).
    pub structured_data_types: Option<Vec<String>>,
    /// Bildkontext je Bild der Seite.
    pub images: Vec<ImageAiContext>,
    /// Quelle der Felder ohne eigene Spalte.
    pub source: InputSource,
}

/// Nur Art und Größe (AI-026).
impl std::fmt::Debug for PageAiFields {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PageAiFields")
            .field("url_id", &self.url_id)
            .field("url", &sizes::text(&self.url))
            .field("content_class", &self.content_class)
            .field("status_code", &self.status_code)
            .field("indexable", &self.indexable)
            .field("title", &sizes::optional(&self.title))
            .field("meta_description", &sizes::optional(&self.meta_description))
            .field("h1", &sizes::texts(&self.h1))
            .field("h2", &sizes::texts(&self.h2))
            .field("page_text", &sizes::optional(&self.page_text))
            .field("word_count", &self.word_count)
            .field("html_lang", &sizes::optional(&self.html_lang))
            .field("hreflang_self", &sizes::texts(&self.hreflang_self))
            .field(
                "structured_data_types",
                &self.structured_data_types.as_deref().map(sizes::texts),
            )
            .field("images", &self.images)
            .field("source", &self.source)
            .finish()
    }
}

impl PageAiFields {
    /// Interne HTML-Seite mit Status 200: nur für sie werden KI-Eingaben gespeichert (AI-032, Punkt 1).
    pub fn is_html_200(&self) -> bool {
        self.content_class == "html" && self.status_code == Some(200)
    }

    /// Ob Text des Inhaltsbereichs, H2, `html_lang` und Bildkontext vorliegen (Quelle nicht [`InputSource::Unavailable`]).
    pub fn has_page_inputs(&self) -> bool {
        self.source != InputSource::Unavailable
    }
}

/// Liest die Eingabefelder aller Seiten-URLs einer Crawl-Datei (für das Fortsetzen; Umsetzung in der Engine).
pub type PageLoader =
    Arc<dyn Fn(&Path, &CrawlConfig) -> Result<Vec<PageAiFields>, String> + Send + Sync>;

/// Höchste Dateigröße eines Bildes für einen KI-Lauf (AI-026): 20 MiB.
pub const IMAGE_MAX_BYTES: u64 = 20 * 1024 * 1024;

/// Bytes eines Bildes, das für einen KI-Lauf geladen wurde (AI-026). Nur im Arbeitsspeicher; `Debug` zeigt nie Inhalt.
#[derive(Clone, PartialEq, Eq)]
pub struct ImageBytes(pub Vec<u8>);

impl std::fmt::Debug for ImageBytes {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "ImageBytes({} bytes)", self.0.len())
    }
}

/// Warum ein Bild für einen KI-Lauf nicht geladen wurde (AI-026; Detailgründe aus AI-020, Nachtrag 22.12.2026).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageLoadError {
    /// Über [`IMAGE_MAX_BYTES`] → `Skipped (image too large)`.
    TooLarge,
    /// robots.txt sperrt das Bild inzwischen.
    Robots,
    /// Zielschutz (OUT-275).
    PrivateTarget,
    /// Anmeldung des Crawls fehlt oder wurde abgelehnt (401, 407).
    Auth,
    /// Zu viele Weiterleitungen bzw. Weiterleitung auf einen fremden Host ohne „Externe Bilder einbeziehen“.
    Redirects,
    Timeout,
    Connection,
    /// Andere Antwort als 2xx.
    Http(u16),
}

impl ImageLoadError {
    /// Detailgrund für `status_detail`; `None` bei [`ImageLoadError::TooLarge`] (eigener Statuswert).
    pub fn detail(self) -> Option<String> {
        Some(match self {
            Self::TooLarge => return None,
            Self::Robots => "robots".into(),
            Self::PrivateTarget => "private_target".into(),
            Self::Auth => "auth".into(),
            Self::Redirects => "redirects".into(),
            Self::Timeout => "timeout".into(),
            Self::Connection => "connection".into(),
            Self::Http(code) => format!("http_{code}"),
        })
    }
}

/// Zukunft eines Bildabrufs; Verwerfen bricht Abruf und Wartezeiten sofort ab.
pub type ImageLoad<'a> =
    Pin<Box<dyn Future<Output = Result<ImageBytes, ImageLoadError>> + Send + 'a>>;

/// Lädt Bilder für einen KI-Lauf nach den Regeln des Crawls (AI-026: robots.txt, Zielschutz, Anmeldung, Proxy, Tempo,
/// Größe, Weiterleitungen). Umsetzung: `os_engine::ai_images`. `os-ai` ruft selbst keine Website ab. Eine Instanz gilt für
/// genau einen KI-Lauf (robots.txt je Ursprung einmal frisch).
pub trait ImageLoader: Send + Sync {
    /// Lädt `url`. Ein internes Bild folgt keiner Weiterleitung auf einen fremden Host ([`ImageLoadError::Redirects`]);
    /// ein von vornherein externes Bild lädt nur, wer dafür Option und Einwilligung geprüft hat.
    fn load<'a>(&'a self, url: &'a str) -> ImageLoad<'a>;

    /// Wie [`Self::load`]; mit `foreign_redirects` darf auch ein internes Bild auf fremde Hosts weiterleiten. Der Aufrufer
    /// setzt es nur, wenn „Externe Bilder einbeziehen“ an ist und die Einwilligung `external_image` abdeckt (AI-018,
    /// AI-026). Wer einen anderen Lader umhüllt, reicht den Wert durch; ohne Umsetzung gilt die strengere Regel.
    fn load_following<'a>(&'a self, url: &'a str, foreign_redirects: bool) -> ImageLoad<'a> {
        let _ = foreign_redirects;
        self.load(url)
    }

    /// Bild mit seinem Platz im Arbeitsspeicher. Ein Lader, den sich mehrere Verbraucher teilen
    /// (`os_ai::run::images::SharedImages`), gibt hier dasselbe Bild mehrfach heraus und zählt es, solange ein
    /// [`ImageLease::hold`] lebt; sonst ist es ein Abruf ohne gemeinsamen Platz.
    fn lease<'a>(&'a self, url: &'a str, foreign_redirects: bool) -> ImageLeaseFuture<'a> {
        Box::pin(async move {
            Ok(ImageLease {
                bytes: Arc::new(self.load_following(url, foreign_redirects).await?),
                hold: None,
            })
        })
    }
}

/// Geladenes Bild und sein Platz im Arbeitsspeicher (AI-026: höchstens vier Bilder zugleich).
#[derive(Clone)]
pub struct ImageLease {
    pub bytes: Arc<ImageBytes>,
    /// Belegt den Platz, solange der Verbraucher das Bild (auch in aufbereiteter Form) hält.
    pub hold: Option<Arc<dyn std::any::Any + Send + Sync>>,
}

/// Zukunft von [`ImageLoader::lease`]; Verwerfen gibt den Platz frei.
pub type ImageLeaseFuture<'a> =
    Pin<Box<dyn Future<Output = Result<ImageLease, ImageLoadError>> + Send + 'a>>;

/// Ein Eintrag je eindeutigem Paar (Bild-URL, Alt-Text) aus der Crawl-Datei (AI-026, AI-030, AI-056).
#[derive(Clone, Default, PartialEq, Eq)]
pub struct ImageAiFields {
    /// Kennung des Bildes in `urls`.
    pub url_id: i64,
    pub url: String,
    pub internal: bool,
    pub status_code: Option<u16>,
    /// `Content-Type` laut Crawl (Kleinschreibung).
    pub content_type: Option<String>,
    /// Größe laut Crawl (Körper, sonst `Content-Length`).
    pub size_bytes: Option<u64>,
    /// Maße laut Crawl, falls bekannt.
    pub dimensions: Option<(u32, u32)>,
    /// Normalisierter Alt-Text (N(x), ONPAGE-175); `None` = kein Attribut.
    pub alt: Option<String>,
    /// Bildkontext der maßgeblichen Seite, höchstens [`IMAGE_CONTEXT_MAX_CHARS`] Zeichen.
    pub context: Option<String>,
    /// Maßgebliche Seite: die alphabetisch kleinste Adresse unter den passenden Einbindungen.
    pub page_url: String,
    pub page_title: Option<String>,
    pub page_lang: Option<String>,
    /// Zahl der Seiten mit diesem Paar.
    pub pages: u64,
    /// Kennungen dieser Seiten (Zählung über mehrere Alt-Texte eines Bildes, AI-073).
    pub page_ids: Vec<i64>,
}

/// Nur Art und Größe (AI-026).
impl std::fmt::Debug for ImageAiFields {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ImageAiFields")
            .field("url_id", &self.url_id)
            .field("url", &sizes::text(&self.url))
            .field("internal", &self.internal)
            .field("status_code", &self.status_code)
            .field("content_type", &self.content_type)
            .field("size_bytes", &self.size_bytes)
            .field("dimensions", &self.dimensions)
            .field("alt", &sizes::optional(&self.alt))
            .field("context", &sizes::optional(&self.context))
            .field("page_url", &sizes::text(&self.page_url))
            .field("page_title", &sizes::optional(&self.page_title))
            .field("page_lang", &sizes::optional(&self.page_lang))
            .field("pages", &self.pages)
            .finish()
    }
}

impl ImageAiFields {
    /// SVG laut Crawl (`Content-Type`, ohne Angabe die Endung): wird ohne Abruf übersprungen (AI-012, AI-026).
    pub fn is_svg(&self) -> bool {
        match self.content_type.as_deref() {
            Some(t) if !t.trim().is_empty() => t.trim_start().starts_with("image/svg"),
            _ => self
                .url
                .split(['?', '#'])
                .next()
                .is_some_and(|p| p.to_ascii_lowercase().ends_with(".svg")),
        }
    }

    /// Host (mit Port) für „von <h> Hosts“ (AI-012, AI-018).
    pub fn host(&self) -> &str {
        self.url
            .split_once("://")
            .map_or("", |(_, r)| r)
            .split(['/', '?', '#'])
            .next()
            .unwrap_or("")
    }
}

/// Bilder eines KI-Laufs: Einträge der Crawl-Datei, Einstellung und Lader. Ohne Lader (Voranschlag) wird nichts geladen.
#[derive(Clone, Default)]
pub struct RunImages {
    pub entries: Vec<ImageAiFields>,
    /// „Externe Bilder einbeziehen“ (`ai.images.include_external`).
    pub include_external: bool,
    pub loader: Option<Arc<dyn ImageLoader>>,
}

impl std::fmt::Debug for RunImages {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RunImages")
            .field("entries", &self.entries.len())
            .field("include_external", &self.include_external)
            .field("loader", &self.loader.is_some())
            .finish()
    }
}

/// Liest den Text des Inhaltsbereichs einzelner Seiten aus der Crawl-Datei (Embeddings, 04 INTEG-180), ohne alle Seiten auf einmal
/// im Speicher zu halten. Je angefragter Kennung ein Eintrag; `None` = Text weder gespeichert noch ableitbar.
pub type PageTextReader = Arc<
    dyn Fn(&Path, &CrawlConfig, &[i64]) -> Result<Vec<(i64, Option<String>)>, String> + Send + Sync,
>;

/// Beginn einer Sitzung der KI-Warteschlange (Start bzw. Fortsetzen eines Crawls).
#[derive(Clone)]
pub struct AiQueueStart {
    /// Crawl-Datei.
    pub crawl_file: PathBuf,
    /// Wirksame Konfiguration des Laufs.
    pub config: CrawlConfig,
    /// Fortsetzen (CRAWL-126) statt neuer Crawl: dieselbe Laufzeile, offene Einträge der bereits gecrawlten URLs.
    pub resumed: bool,
    /// `owner_kind` des Prozesses (`app`, `cli`, `mcp-stdio`).
    pub owner_kind: &'static str,
    /// Leser der bereits gecrawlten Seiten (nur beim Fortsetzen gesetzt).
    pub existing: Option<PageLoader>,
}

impl std::fmt::Debug for AiQueueStart {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AiQueueStart")
            .field("crawl_file", &self.crawl_file)
            .field("resumed", &self.resumed)
            .field("owner_kind", &self.owner_kind)
            .finish_non_exhaustive()
    }
}

/// Wie der Crawl endete (08 AI-020, Nachtrag K4-13).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AiQueueEnd {
    /// Pause (CRAWL-126): kein neuer Request, laufende werden zu Ende geführt.
    Paused,
    /// „Gestoppt (endgültig)“ (CRAWL-128): kein weiterer Request, laufende werden zu Ende geführt.
    Stopped,
    /// Ende ohne Stoppen (`queue_empty`, `limit_reached`): die Warteschlange läuft, bis sie leer ist.
    Drain,
    /// Fehler, geordnetes Beenden, Schließen der Crawl-Datei: laufende Requests werden abgebrochen.
    Abort,
}

/// Wird fertig, wenn die Warteschlange das Ende umgesetzt hat (bei [`AiQueueEnd::Drain`]: leer).
pub type AiQueueDone = Pin<Box<dyn Future<Output = ()> + Send>>;

/// KI-Warteschlange einer Anwendung (Umsetzung `os_ai::run`).
pub trait AiQueue: Send + Sync {
    /// Beginnt eine Sitzung für einen Crawl-Lauf; `None` = nichts zu tun (keine aktiven Fragen, keine Speicherung).
    fn begin(&self, start: AiQueueStart) -> Option<Arc<dyn AiQueueSession>>;
}

/// Sitzung der KI-Warteschlange für einen Crawl-Lauf.
pub trait AiQueueSession: Send + Sync {
    /// Eine gecrawlte interne Seiten-URL (blockiert nicht).
    fn page(&self, page: PageAiFields);
    /// Übergibt den Leser der Seitentexte (gleich nach dem Beginn); die Sitzung braucht ihn erst nach dem Crawl.
    fn page_texts(&self, _reader: PageTextReader) {}
    /// Übergibt den Leser der Seitenangaben für eigene Prompts (04 INTEG-163), gleich nach dem Beginn.
    fn prompt_pages(&self, _reader: super::prompts::PromptPageReader) {}
    /// Ende des Crawl-Laufs; bei [`AiQueueEnd::Drain`] wird die Zukunft erst mit leerer Warteschlange fertig.
    fn end(&self, end: AiQueueEnd) -> AiQueueDone;
    /// Fertig, sobald die gespeicherten KI-Eingaben (08 AI-032 Punkt 1) aller bisher übergebenen Seiten in der
    /// Crawl-Datei stehen. Reine lokale Schreibarbeit: wartet nie auf KI-Requests. Die Engine ruft es nach der letzten
    /// Seite und vor dem Schreiben des Endzustands – die Eingaben gehören zu „während des Crawls“, Sitzung und
    /// Oberfläche melden den Endzustand erst danach (08 AI-020, Nachtrag 28.11.2026). Ohne Speicherung sofort fertig.
    fn inputs_stored(&self) -> AiQueueDone {
        Box::pin(std::future::ready(()))
    }
}
