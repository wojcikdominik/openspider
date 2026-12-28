//! Abruf-Schnittstelle: `Fetch`-Trait, Anfrage und Ergebnis, dazu Hilfen für Statustexte und
//! Statusklassen (CRAWL-012, ONPAGE-065).

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use bytes::Bytes;
use os_model::{NoResponseReason, Timestamp};

use crate::cookies::CookieJar;

/// URL type used by optional fetcher policy hooks.
pub use url::Url as FetchUrl;

/// Abruf eines einzelnen URL-Objekts. Redirects verfolgt der Aufrufer (die Engine), nicht der Fetcher.
pub trait Fetch: Send + Sync + 'static {
    /// Frozen HTTP identity/network snapshot for browser subrequests (M2-E05, K2-61).
    fn render_config(&self) -> Option<crate::FetchConfig> {
        None
    }

    /// Cookie store actually used by this transport for browser synchronization.
    fn render_cookie_jar(&self, session: Option<Arc<CookieJar>>) -> Option<Arc<CookieJar>> {
        session
    }

    /// Network snapshot shared with crawl-bound API clients (INTEG-017).
    fn network_settings(&self) -> Option<os_model::settings::NetworkSettings> {
        None
    }

    /// Optional policy denial before and after robots checks (AGENT-020).
    /// Default leaves existing fetchers unchanged. A denial contains no network response.
    fn target_denial<'a>(
        &'a self,
        _url: &'a url::Url,
    ) -> Pin<Box<dyn Future<Output = Option<FetchResult>> + Send + 'a>> {
        Box::pin(async { None })
    }

    /// Whether and how this fetcher applies the target protection (OUT-275, AGENT-020). Wrappers forward
    /// it; the engine reads it to refuse running a protected crawl unprotected. Default: no protection.
    fn target_protection(&self) -> crate::guard::TargetProtection {
        crate::guard::TargetProtection::Unprotected
    }

    /// The protection the browser must share when this fetcher's crawl renders pages (OUT-275, AGENT-020):
    /// the engine's rendering session routes every browser connection through the gateway of exactly this
    /// guard (allow list, precheck, 2-s reuse, test network). Wrappers forward it together with
    /// [`Fetch::target_protection`]. A fetcher that reports protection but returns `None` here gets no
    /// browser at all. Default: `None`.
    fn target_guard(&self) -> Option<Arc<crate::guard::TargetGuard>> {
        None
    }

    /// Time until the transport's shared rate limit admits the next request start (CRAWL-113).
    /// Callers may wait for it where pause and stop can still cancel the wait (CRAWL-126);
    /// `fetch` itself waits for the slot without cancellation. Default: no limit.
    fn start_delay(&self) -> std::time::Duration {
        std::time::Duration::ZERO
    }

    /// Ob dieser Abrufer die robots.txt `url` aus einem gespeicherten Stand beantwortet, also ohne Anfrage (Fortsetzen).
    fn has_stored_robots(&self, _url: &url::Url) -> bool {
        false
    }

    /// Ruft die URL ab.
    fn fetch(&self, req: FetchRequest) -> Pin<Box<dyn Future<Output = FetchResult> + Send + '_>>;

    /// Wie [`Fetch::fetch`], aber ohne eigene Header und ohne `Accept-Language`: für Hosts außerhalb der Crawl-Domain
    /// (CRAWL-115). Zweck, Grenzen, Anmeldung und Cookies bleiben unverändert. Ein Abrufer, der einen anderen umhüllt,
    /// muss die Methode weiterreichen; der Standard gilt für Abrufer ohne eigene Header.
    fn fetch_foreign(
        &self,
        req: FetchRequest,
    ) -> Pin<Box<dyn Future<Output = FetchResult> + Send + '_>> {
        self.fetch(req)
    }

    /// [`Fetch::fetch_foreign`], wenn `foreign` gesetzt ist, sonst [`Fetch::fetch`]. Ob ein Host fremd ist, entscheidet der
    /// Aufrufer, je Sprung einer Weiterleitung neu.
    fn fetch_scoped(
        &self,
        req: FetchRequest,
        foreign: bool,
    ) -> Pin<Box<dyn Future<Output = FetchResult> + Send + '_>> {
        if foreign {
            self.fetch_foreign(req)
        } else {
            self.fetch(req)
        }
    }
}

pub use os_model::FetchPurpose;

/// Anfrage.
#[derive(Debug, Clone)]
pub struct FetchRequest {
    pub attempt: u32,
    pub body_limit: BodyLimit,
    /// Abzurufende URL.
    pub url: url::Url,
    /// Zweck.
    pub purpose: FetchPurpose,
    /// Cookie-Speicher der Crawl-Sitzung (je nach `advanced.cookies`).
    pub cookies: Option<Arc<CookieJar>>,
    /// Höchstzahl gelesener Body-Bytes (dekomprimiert).
    pub max_body_bytes: u64,
}

/// Ergebnis eines Abrufs.
#[derive(Debug, Clone)]
pub struct FetchResult {
    /// Abgerufene URL.
    pub url: url::Url,
    /// Startzeitpunkt (Uhr des Fetchers).
    pub started_at: Timestamp,
    /// Antwort oder Fehler.
    pub outcome: FetchOutcome,
}

/// Antwort oder Fehlschlag.
#[derive(Debug, Clone)]
// Keep the additive response contract compatible with existing Fetch implementations.
#[allow(clippy::large_enum_variant)]
pub enum FetchOutcome {
    /// HTTP-Antwort.
    Response(HttpResponse),
    /// Keine Antwort (Status 0).
    NoResponse {
        /// Grund.
        reason: NoResponseReason,
        /// Technische Einzelheit für das Protokoll.
        detail: String,
        /// Verstrichene Zeit bis zum Fehlschlag.
        elapsed_ms: u32,
    },
}

/// HTTP-Antwort.
#[derive(Clone)]
pub struct HttpResponse {
    pub request_headers: Vec<(String, String)>,
    pub set_cookies: Vec<String>,
    pub content_length: Option<u64>,
    /// Full decoded size when known; None for a truncated compressed stream.
    pub untruncated_bytes: Option<u64>,
    pub synthetic: Option<SyntheticResponse>,
    pub attempts: u32,
    /// Statuscode.
    pub status: u16,
    /// Reason-Phrase der Antwort, nur gesetzt, wenn die gesendete Phrase vom IANA-Standardtext des Statuscodes
    /// abweicht. Nicht-ASCII-Phrasen liefern hyper/httparse nicht; dann ist der Wert `None`. Quelle für die
    /// Anzeige bleibt [`status_text`].
    pub reason_phrase: Option<String>,
    /// Anzeigetext (Reason-Phrase oder IANA-Standardtext).
    pub status_text: String,
    /// HTTP-Version, z. B. `HTTP/1.1`.
    pub http_version: String,
    /// Header in Antwortreihenfolge (Namen klein). Werte sensibler Header (`Set-Cookie`,
    /// `Authorization` …) sind bereits durch `<redacted>` ersetzt (K-13, OUT-243).
    pub headers: Vec<(String, String)>,
    /// Body (dekomprimiert, ggf. gekürzt).
    pub body: Bytes,
    /// Größe des dekomprimierten Bodys in Bytes; bei unbekannter Gesamtgröße
    /// die gespeicherte Teilgröße (siehe `truncated` und `untruncated_bytes`).
    pub size_bytes: u64,
    /// Übertragene Bytes (K-02, CRAWL-022): die über die Leitung empfangenen Body-Bytes –
    /// komprimiert, ohne Statuszeile, Header, Chunk-Rahmen und 1xx-Zwischenantworten; Antworten
    /// ohne Body (HEAD, 204, 304) → 0. Die Größe des Kopfs wird nicht gespeichert.
    pub transferred_bytes: u64,
    /// Antwortzeit in Millisekunden.
    pub response_time_ms: u32,
    /// Body wegen `max_body_bytes` gekürzt.
    pub truncated: bool,
    /// Defekte Kompression (CRAWL-011): Detailtext des Fehlers. Der empfangene `status` bleibt
    /// erhalten, `status_text` ist dann „Connection Error“; `body` enthält höchstens den bis zum
    /// Fehler dekodierten Anfang.
    pub decode_error: Option<String>,
    /// MD5 des Bodys (hex).
    pub md5_hex: String,
}

// Roh-Cookies bleiben für den Transport verfügbar, erscheinen aber nie in Diagnoseausgaben.
impl std::fmt::Debug for HttpResponse {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HttpResponse")
            .field("status", &self.status)
            .field("attempts", &self.attempts)
            .field("content_length", &self.content_length)
            .field("size_bytes", &self.size_bytes)
            .field("truncated", &self.truncated)
            .field("synthetic", &self.synthetic)
            .field("set_cookies", &"<redacted>")
            .finish_non_exhaustive()
    }
}

/// Anzeigetext zum Statuscode: die gesendete Reason-Phrase, sonst der IANA-Standardtext, für
/// unbekannte Codes leer (CRAWL-012).
pub fn status_text(status: u16, reason_phrase: Option<&str>) -> String {
    match reason_phrase.map(str::trim).filter(|r| !r.is_empty()) {
        Some(reason) => reason.to_string(),
        None => iana_reason(status).unwrap_or("").to_string(),
    }
}

/// Standardtext laut IANA-Registry „HTTP Status Codes“; `None` für nicht registrierte, nicht
/// zugewiesene und „(Unused)“-Codes (z. B. 218, 306, 418, 499, 520).
pub fn iana_reason(status: u16) -> Option<&'static str> {
    Some(match status {
        100 => "Continue",
        101 => "Switching Protocols",
        102 => "Processing",
        103 => "Early Hints",
        200 => "OK",
        201 => "Created",
        202 => "Accepted",
        203 => "Non-Authoritative Information",
        204 => "No Content",
        205 => "Reset Content",
        206 => "Partial Content",
        207 => "Multi-Status",
        208 => "Already Reported",
        226 => "IM Used",
        300 => "Multiple Choices",
        301 => "Moved Permanently",
        302 => "Found",
        303 => "See Other",
        304 => "Not Modified",
        305 => "Use Proxy",
        307 => "Temporary Redirect",
        308 => "Permanent Redirect",
        400 => "Bad Request",
        401 => "Unauthorized",
        402 => "Payment Required",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        406 => "Not Acceptable",
        407 => "Proxy Authentication Required",
        408 => "Request Timeout",
        409 => "Conflict",
        410 => "Gone",
        411 => "Length Required",
        412 => "Precondition Failed",
        413 => "Content Too Large",
        414 => "URI Too Long",
        415 => "Unsupported Media Type",
        416 => "Range Not Satisfiable",
        417 => "Expectation Failed",
        421 => "Misdirected Request",
        422 => "Unprocessable Content",
        423 => "Locked",
        424 => "Failed Dependency",
        425 => "Too Early",
        426 => "Upgrade Required",
        428 => "Precondition Required",
        429 => "Too Many Requests",
        431 => "Request Header Fields Too Large",
        451 => "Unavailable For Legal Reasons",
        500 => "Internal Server Error",
        501 => "Not Implemented",
        502 => "Bad Gateway",
        503 => "Service Unavailable",
        504 => "Gateway Timeout",
        505 => "HTTP Version Not Supported",
        506 => "Variant Also Negotiates",
        507 => "Insufficient Storage",
        508 => "Loop Detected",
        510 => "Not Extended (OBSOLETED)",
        511 => "Network Authentication Required",
        _ => return None,
    })
}

/// Klasse eines Statuscodes für die Filter des Tabs „Response Codes“ (CRAWL-012).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StatusClass {
    /// Keine Antwort (Statuscode 0).
    NoResponse,
    /// 1xx (nur als Endstatus, z. B. 101; Zwischenantworten werden übersprungen).
    Informational,
    /// 2xx.
    Success,
    /// 3xx.
    Redirection,
    /// 4xx.
    ClientError,
    /// 5xx.
    ServerError,
    /// OS-Erweiterung „Sonstige“: Codes außerhalb von 100–599.
    Other,
}

impl StatusClass {
    /// Klasse zum Statuscode; jeder Code gehört genau zu einer Klasse.
    pub fn of(status: u16) -> Self {
        match status {
            0 => StatusClass::NoResponse,
            100..=199 => StatusClass::Informational,
            200..=299 => StatusClass::Success,
            300..=399 => StatusClass::Redirection,
            400..=499 => StatusClass::ClientError,
            500..=599 => StatusClass::ServerError,
            _ => StatusClass::Other,
        }
    }
}

/// HTTP-Version als Anzeigetext (`HTTP/1.1`, `HTTP/2`).
pub(crate) fn version_label(v: reqwest::Version) -> String {
    match v {
        reqwest::Version::HTTP_09 => "HTTP/0.9".to_string(),
        reqwest::Version::HTTP_10 => "HTTP/1.0".to_string(),
        reqwest::Version::HTTP_11 => "HTTP/1.1".to_string(),
        reqwest::Version::HTTP_2 => "HTTP/2".to_string(),
        reqwest::Version::HTTP_3 => "HTTP/3".to_string(),
        other => format!("{other:?}"),
    }
}

/// Länge von Statuszeile und Header-Block, wie sie über die Leitung gingen (`HTTP/1.1 200 OK\r\n`,
/// je Header `name: wert\r\n`, abschließend `\r\n`). Seit K-02 (N08) nicht mehr Teil von
/// `Übertragen` (`transferred_bytes` zählt nur den Body); nur noch als Messhilfe getestet.
#[allow(dead_code)]
pub(crate) fn head_len(
    version: &str,
    status: u16,
    status_text: &str,
    headers: &[(String, String)],
) -> u64 {
    let mut line = format!("{version} {status}");
    // HTTP/1.x: `HTTP-version SP status-code SP [reason-phrase]` – das zweite Leerzeichen steht immer.
    if version.starts_with("HTTP/1") || !status_text.is_empty() {
        line.push(' ');
        line.push_str(status_text);
    }
    let mut n = line.len() + 2;
    for (name, value) in headers {
        n += name.len() + 2 + value.len() + 2;
    }
    (n + 2) as u64
}

impl HttpResponse {
    /// Erster Wert eines Antwort-Headers, unabhängig von der Schreibweise.
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // spec: CRAWL-012, ONPAGE-065
    #[test]
    fn reason_phrase_wins_otherwise_iana_otherwise_empty() {
        assert_eq!(status_text(200, Some("Alles Gut")), "Alles Gut");
        assert_eq!(status_text(200, Some("  ")), "OK");
        assert_eq!(status_text(200, None), "OK");
        assert_eq!(status_text(404, None), "Not Found");
        assert_eq!(status_text(413, None), "Content Too Large");
        for unknown in [218, 299, 418, 499, 520, 530, 600, 999, 306, 509] {
            assert_eq!(status_text(unknown, None), "", "{unknown}");
        }
        // gesendeter Text hat auch bei unbekanntem Code Vorrang
        assert_eq!(status_text(218, Some("This is fine")), "This is fine");
    }

    // spec: CRAWL-012
    #[test]
    fn every_listed_fixture_code_has_exactly_one_class() {
        let cases = [
            (0, StatusClass::NoResponse),
            (103, StatusClass::Informational),
            (200, StatusClass::Success),
            (204, StatusClass::Success),
            (218, StatusClass::Success),
            (299, StatusClass::Success),
            (301, StatusClass::Redirection),
            (304, StatusClass::Redirection),
            (308, StatusClass::Redirection),
            (400, StatusClass::ClientError),
            (418, StatusClass::ClientError),
            (451, StatusClass::ClientError),
            (499, StatusClass::ClientError),
            (500, StatusClass::ServerError),
            (520, StatusClass::ServerError),
            (599, StatusClass::ServerError),
            (600, StatusClass::Other),
            (999, StatusClass::Other),
        ];
        for (code, class) in cases {
            assert_eq!(StatusClass::of(code), class, "{code}");
        }
    }

    // spec: CRAWL-011
    #[test]
    fn head_length_counts_status_line_headers_and_blank_line() {
        let headers = vec![
            ("content-type".to_string(), "text/html".to_string()),
            ("content-length".to_string(), "5".to_string()),
        ];
        let wire = "HTTP/1.1 200 OK\r\ncontent-type: text/html\r\ncontent-length: 5\r\n\r\n";
        assert_eq!(head_len("HTTP/1.1", 200, "OK", &headers), wire.len() as u64);
        // HTTP/1.x: auch ohne Reason-Phrase steht das Leerzeichen nach dem Code
        assert_eq!(
            head_len("HTTP/1.1", 218, "", &[]),
            "HTTP/1.1 218 \r\n\r\n".len() as u64
        );
        assert_eq!(
            head_len("HTTP/2", 218, "", &[]),
            "HTTP/2 218\r\n\r\n".len() as u64
        );
    }
}

/// Empfangsgrenzen (CRAWL-042/075); Durchsetzung durch M2-E03.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct BodyLimit {
    pub max_decoded_bytes: u64,
    pub abort_media_after: Option<u64>,
}
/// Synthetische Antwort des Transports (CRAWL-029).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyntheticResponse {
    Hsts,
}
