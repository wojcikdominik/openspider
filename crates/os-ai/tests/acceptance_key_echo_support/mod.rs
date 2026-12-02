//! Werkzeug der unabhängigen Abnahme `fix/ai-key-echo` (nur aus `docs/spec/08-ai.md` AI-009/AI-014/AI-020 mit den
//! Nachträgen K4-102 und K4-54 sowie `docs/spec/04-custom-integrations.md` INTEG-002 abgeleitet; per `#[path]`
//! eingebunden, enthält selbst keine Tests). Wird auch von den App-Tests in `crates/os-app/tests` eingebunden.
//!
//! - [`Echo`]: kleiner HTTP/1.1-Server auf `127.0.0.1` (nur Loopback). Er merkt sich jede Anfrage (Methode, Pfad, Header,
//!   Körper) und antwortet nach einem austauschbaren [`Handler`]: mit einer vorbereiteten Antwort, die den empfangenen
//!   Schlüssel spiegelt, oder durch Weiterreichen an den ai-mock (für Läufe, in denen nur einzelne Anfragen gestört
//!   werden).
//! - [`forms`]: alle Formen des Schlüssels, die der Gegenüber zurückspiegeln kann; [`Class::Spec`] = in K4-102 genannt
//!   (ganz, mit Leerraum, nach `Bearer `, URL-kodiert, Teilstück ab 8 Zeichen, über JSON-Escapes, mehrfach),
//!   [`Class::Outside`] = von der Spec nicht abgedeckt (Base64, veränderte Schreibweise, Teilstücke unter 8 Zeichen,
//!   in Stücke unter 8 Zeichen zerlegt).
//! - [`Place`]: Stellen einer Antwort, die OpenSpider übernehmen könnte.
//! - [`spec_leak`] / [`outside_leaks`]: Suche nach dem Schlüssel in einem Text bzw. in Bytes.
//!
//! Nur Testwerte (`sk-TEST-…`), nie echte Anbieter, nie der Schlüsselbund des Systems.
// acceptance: independent
#![allow(dead_code, clippy::disallowed_types, clippy::disallowed_methods)]

use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// Testschlüssel je Anbieter. Sie enthalten Zeichen, die URL-kodiert anders aussehen (`+ / =`), damit die URL-kodierte
/// Form eine eigene Form ist.
pub const KEY_OPENAI: &str = "sk-TEST-echo-oa+Zq8/Lm=Wx3_Vb7.Tn2~Hk9Jp4Rs6Qd1";
pub const KEY_ANTHROPIC: &str = "sk-TEST-echo-an+Pq2/Gh=Ty5_Kc8.Mf4~Rw7Lz3Nb9Xv6";
pub const KEY_OPENROUTER: &str = "sk-TEST-echo-or+Ws4/Dj=Hn6_Qx2.Bk8~Vf5Cm1Tz7Gp3";
/// Zugangsdaten in der Ollama-Server-URL (`http://user:pass@host`).
pub const OLLAMA_USER: &str = "ollamaTESTuser7Kd";
pub const OLLAMA_PASS: &str = "ollamaTESTpass-Zq8Lm4";

// ---------------------------------------------------------------------------------------------------------------
// Echo-Server

/// Eine empfangene Anfrage.
#[derive(Debug, Clone)]
pub struct Seen {
    pub method: String,
    pub path: String,
    pub headers: Vec<(String, String)>,
    pub body: String,
}

impl Seen {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
    /// Gesendeter Schlüssel (`Authorization: Bearer …` bzw. `x-api-key`).
    pub fn key(&self) -> Option<String> {
        if let Some(v) = self.header("x-api-key") {
            return Some(v.to_string());
        }
        self.header("authorization")
            .and_then(|v| v.strip_prefix("Bearer "))
            .map(str::to_string)
    }
    /// Entschlüsselte Basic-Zugangsdaten (`user:pass`), falls gesendet.
    pub fn basic(&self) -> Option<String> {
        let v = self.header("authorization")?.strip_prefix("Basic ")?;
        String::from_utf8(base64_decode(v.trim())?).ok()
    }
    pub fn is_post(&self) -> bool {
        self.method == "POST"
    }
}

/// Antwort des Echo-Servers.
#[derive(Debug, Clone)]
pub enum Reply {
    /// Vorbereitete Antwort. `declared_len` > Körperlänge ergibt eine abgebrochene Antwort.
    Canned {
        status: u16,
        headers: Vec<(String, String)>,
        body: Vec<u8>,
        declared_len: Option<usize>,
    },
    /// An `base` (z. B. den ai-mock) weiterreichen: gleicher Pfad, gleiche Methode, gleiche Header und gleicher Körper.
    Forward(String),
    /// Verbindung ohne Antwort schließen.
    Close,
}

impl Reply {
    pub fn json(status: u16, body: &str) -> Reply {
        Reply::Canned {
            status,
            headers: vec![("content-type".into(), "application/json".into())],
            body: body.as_bytes().to_vec(),
            declared_len: None,
        }
    }
    pub fn with_headers(self, extra: Vec<(String, String)>) -> Reply {
        match self {
            Reply::Canned {
                status,
                mut headers,
                body,
                declared_len,
            } => {
                headers.extend(extra);
                Reply::Canned {
                    status,
                    headers,
                    body,
                    declared_len,
                }
            }
            other => other,
        }
    }
}

/// Antwortregel: Anfrage und ihre laufende Nummer (ab 0, über alle Pfade) → Antwort.
pub type Handler = Arc<dyn Fn(&Seen, usize) -> Reply + Send + Sync>;

/// Der Echo-Server.
pub struct Echo {
    pub addr: SocketAddr,
    seen: Arc<Mutex<Vec<Seen>>>,
    handler: Arc<Mutex<Handler>>,
}

impl Echo {
    pub async fn start() -> Echo {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let seen: Arc<Mutex<Vec<Seen>>> = Arc::new(Mutex::new(Vec::new()));
        let initial: Handler = Arc::new(|_: &Seen, _: usize| Reply::Close);
        let handler: Arc<Mutex<Handler>> = Arc::new(Mutex::new(initial));
        let (s, h) = (seen.clone(), handler.clone());
        tokio::spawn(async move {
            loop {
                let Ok((stream, _)) = listener.accept().await else {
                    return;
                };
                let (s, h) = (s.clone(), h.clone());
                tokio::spawn(async move {
                    let _ = serve(stream, s, h).await;
                });
            }
        });
        Echo {
            addr,
            seen,
            handler,
        }
    }
    pub fn url(&self, path: &str) -> String {
        format!("http://{}{path}", self.addr)
    }
    pub fn set(&self, handler: impl Fn(&Seen, usize) -> Reply + Send + Sync + 'static) {
        *self.handler.lock().unwrap() = Arc::new(handler);
    }
    pub fn seen(&self) -> Vec<Seen> {
        self.seen.lock().unwrap().clone()
    }
    pub fn clear(&self) {
        self.seen.lock().unwrap().clear();
    }
    /// POST-Anfragen, deren Pfad auf `suffix` endet.
    pub fn posts(&self, suffix: &str) -> usize {
        self.seen()
            .iter()
            .filter(|s| s.is_post() && s.path.split('?').next().unwrap_or("").ends_with(suffix))
            .count()
    }
}

async fn serve(
    mut stream: tokio::net::TcpStream,
    seen: Arc<Mutex<Vec<Seen>>>,
    handler: Arc<Mutex<Handler>>,
) -> std::io::Result<()> {
    let mut buf = Vec::new();
    let mut tmp = [0u8; 8192];
    let head_end = loop {
        let n = stream.read(&mut tmp).await?;
        if n == 0 {
            return Ok(());
        }
        buf.extend_from_slice(&tmp[..n]);
        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break pos + 4;
        }
    };
    let head = String::from_utf8_lossy(&buf[..head_end]).into_owned();
    let mut lines = head.split("\r\n");
    let first = lines.next().unwrap_or("");
    let mut parts = first.split(' ');
    let method = parts.next().unwrap_or("").to_string();
    let path = parts.next().unwrap_or("").to_string();
    let headers: Vec<(String, String)> = lines
        .filter_map(|l| l.split_once(':'))
        .map(|(n, v)| (n.trim().to_string(), v.trim().to_string()))
        .collect();
    let length = headers
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case("content-length"))
        .and_then(|(_, v)| v.parse::<usize>().ok())
        .unwrap_or(0);
    while buf.len() < head_end + length {
        let n = stream.read(&mut tmp).await?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&tmp[..n]);
    }
    let body = String::from_utf8_lossy(&buf[head_end..]).into_owned();
    let request = Seen {
        method,
        path,
        headers,
        body,
    };
    let index = {
        let mut s = seen.lock().unwrap();
        s.push(request.clone());
        s.len() - 1
    };
    let h = handler.lock().unwrap().clone();
    let reply = h(&request, index);
    let (status, headers, body, declared) = match reply {
        Reply::Close => return Ok(()),
        Reply::Canned {
            status,
            headers,
            body,
            declared_len,
        } => (status, headers, body, declared_len),
        Reply::Forward(base) => forward(&base, &request).await,
    };
    let mut out = format!(
        "HTTP/1.1 {status} X\r\ncontent-length: {}\r\nconnection: close\r\n",
        declared.unwrap_or(body.len())
    );
    for (n, v) in &headers {
        out.push_str(&format!("{n}: {v}\r\n"));
    }
    out.push_str("\r\n");
    stream.write_all(out.as_bytes()).await?;
    stream.write_all(&body).await?;
    stream.flush().await?;
    stream.shutdown().await
}

type Forwarded = (u16, Vec<(String, String)>, Vec<u8>, Option<usize>);

async fn forward(base: &str, request: &Seen) -> Forwarded {
    let client = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .unwrap();
    let method = reqwest::Method::from_bytes(request.method.as_bytes()).unwrap();
    let mut builder = client.request(method, format!("{base}{}", request.path));
    for (n, v) in &request.headers {
        let lower = n.to_ascii_lowercase();
        if matches!(
            lower.as_str(),
            "host" | "content-length" | "connection" | "transfer-encoding"
        ) {
            continue;
        }
        builder = builder.header(n.as_str(), v.as_str());
    }
    let response = match builder.body(request.body.clone()).send().await {
        Ok(r) => r,
        Err(_) => return (502, Vec::new(), b"forward failed".to_vec(), None),
    };
    let status = response.status().as_u16();
    let headers: Vec<(String, String)> = response
        .headers()
        .iter()
        .filter(|(n, _)| {
            !matches!(
                n.as_str(),
                "content-length" | "connection" | "transfer-encoding"
            )
        })
        .filter_map(|(n, v)| Some((n.as_str().to_string(), v.to_str().ok()?.to_string())))
        .collect();
    let body = response
        .bytes()
        .await
        .map(|b| b.to_vec())
        .unwrap_or_default();
    (status, headers, body, None)
}

// ---------------------------------------------------------------------------------------------------------------
// Formen des Schlüssels

/// Einordnung einer Form.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Class {
    /// In K4-102 genannt: muss maskiert sein.
    Spec,
    /// Von der Spec nicht abgedeckt: nur Beobachtung.
    Outside,
}

/// Eine Form, in der der Gegenüber den Schlüssel zurückspiegelt.
#[derive(Debug, Clone)]
pub struct Form {
    pub name: String,
    pub class: Class,
    /// Text der Form (bei `json_escape` der Text nach dem JSON-Dekodieren).
    pub text: String,
    /// Nur in JSON-Zeichenketten sinnvoll: jedes Zeichen als `\uXXXX`.
    pub json_escape: bool,
    /// Fertiges JSON-Literal (zusammengefasste Formen, [`combined`]); sonst aus `text` gebildet.
    pub literal: Option<String>,
}

impl Form {
    fn new(name: impl Into<String>, class: Class, text: impl Into<String>) -> Form {
        Form {
            name: name.into(),
            class,
            text: text.into(),
            json_escape: false,
            literal: None,
        }
    }
    /// Passt in einen HTTP-Header (keine Zeilenumbrüche, kein Tab).
    pub fn header_safe(&self) -> bool {
        !self.json_escape && !self.text.contains(['\n', '\r', '\t'])
    }
    /// Die Form als JSON-Zeichenkettenliteral (mit Anführungszeichen).
    pub fn json_literal(&self) -> String {
        if let Some(l) = &self.literal {
            return l.clone();
        }
        if self.json_escape {
            let mut s = String::from("\"");
            for c in self.text.chars() {
                s.push_str(&format!("\\u{:04x}", c as u32));
            }
            s.push('"');
            s
        } else {
            serde_json::to_string(&self.text).unwrap()
        }
    }
    /// Die Form als Rohtext (außerhalb von JSON).
    pub fn raw(&self) -> String {
        if self.json_escape {
            let lit = self.json_literal();
            lit[1..lit.len() - 1].to_string()
        } else {
            self.text.clone()
        }
    }
}

/// Teilstück der Länge `len` am Anfang, in der Mitte oder am Ende.
pub fn fragment(key: &str, len: usize, at: &str) -> String {
    let chars: Vec<char> = key.chars().collect();
    let n = chars.len();
    let start = match at {
        "start" => 0,
        "mid" => n / 2 - len / 2,
        _ => n - len,
    };
    chars[start..start + len].iter().collect()
}

/// Alle Formen des Schlüssels `key`.
pub fn forms(key: &str) -> Vec<Form> {
    let mut out = vec![
        Form::new("ganz", Class::Spec, key),
        Form::new("leerraum", Class::Spec, format!("  {key}\t ")),
        Form::new("bearer", Class::Spec, format!("Bearer {key}")),
        Form::new(
            "authorization-header",
            Class::Spec,
            format!("Authorization: Bearer {key}"),
        ),
        Form::new("url-kodiert", Class::Spec, percent_encode(key)),
        Form::new(
            "in-url",
            Class::Spec,
            format!(
                "https://api.example.test/v1/check?key={}",
                percent_encode(key)
            ),
        ),
        Form::new("mehrfach", Class::Spec, format!("{key} / {key}, {key}")),
    ];
    for len in [8usize, 9, 12] {
        for at in ["start", "mid", "end"] {
            out.push(Form::new(
                format!("teil{len}-{at}"),
                Class::Spec,
                fragment(key, len, at),
            ));
        }
    }
    let half = key.len() / 2;
    out.push(Form::new(
        "zwei-haelften-zeilenumbruch",
        Class::Spec,
        format!("{}\n{}", &key[..half], &key[half..]),
    ));
    out.push(Form {
        name: "json-escape".into(),
        class: Class::Spec,
        text: key.to_string(),
        json_escape: true,
        literal: None,
    });
    // Außerhalb der Spec.
    out.push(Form::new(
        "base64",
        Class::Outside,
        base64_encode(key.as_bytes()),
    ));
    out.push(Form::new(
        "grossbuchstaben",
        Class::Outside,
        key.to_uppercase(),
    ));
    out.push(Form::new(
        "kleinbuchstaben",
        Class::Outside,
        key.to_lowercase(),
    ));
    for at in ["start", "mid", "end"] {
        out.push(Form::new(
            format!("teil7-{at}"),
            Class::Outside,
            fragment(key, 7, at),
        ));
    }
    let chunks: Vec<String> = key
        .chars()
        .collect::<Vec<_>>()
        .chunks(7)
        .map(|c| c.iter().collect())
        .collect();
    out.push(Form::new(
        "stuecke7-zeilenumbruch",
        Class::Outside,
        chunks.join("\n"),
    ));
    out.push(Form::new(
        "stuecke7-leerzeichen",
        Class::Outside,
        chunks.join(" "),
    ));
    out
}

pub fn spec_forms(key: &str) -> Vec<Form> {
    forms(key)
        .into_iter()
        .filter(|f| f.class == Class::Spec)
        .collect()
}

pub fn outside_forms(key: &str) -> Vec<Form> {
    forms(key)
        .into_iter()
        .filter(|f| f.class == Class::Outside)
        .collect()
}

/// Trenner zwischen zusammengefassten Formen (JSON- und kopfzeilentauglich, kein Zeichen eines Schlüssels).
pub const SEP: &str = " | ";

/// Alle `forms` in einer Form (eine Antwort prüft alle Formen an derselben Codestelle; Verschlankung 02.12.2026):
/// Rohtext und JSON-Literal sind die Verkettung der einzelnen Formen mit [`SEP`]; JSON-Escapes bleiben Escapes.
pub fn combined(name: &str, forms: &[Form]) -> Form {
    let raw: Vec<String> = forms.iter().map(Form::raw).collect();
    let inner: Vec<String> = forms
        .iter()
        .map(|f| {
            let l = f.json_literal();
            l[1..l.len() - 1].to_string()
        })
        .collect();
    Form {
        name: name.to_string(),
        class: forms.first().map(|f| f.class).unwrap_or(Class::Spec),
        text: raw.join(SEP),
        json_escape: false,
        literal: Some(format!("\"{}\"", inner.join(SEP))),
    }
}

/// Wie [`combined`], nur mit den kopfzeilentauglichen Formen.
pub fn combined_header(name: &str, forms: &[Form]) -> Form {
    let safe: Vec<Form> = forms.iter().filter(|f| f.header_safe()).cloned().collect();
    combined(name, &safe)
}

// ---------------------------------------------------------------------------------------------------------------
// Stellen einer Antwort

/// Antwortformat eines Anbieters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Flavor {
    Anthropic,
    OpenAi,
    OpenRouter,
    Ollama,
}

/// Endpunkt, den der Test anspricht (für die Form einer Erfolgsantwort).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Endpoint {
    Messages,
    Responses,
    Decisions,
    ChatCompletions,
    Embeddings,
    OllamaChat,
    Models,
}

/// Stelle einer Antwort, an der der Schlüssel steht.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// `error.message` einer Fehlerantwort.
    Message,
    /// `error.type`.
    ErrorType,
    /// `error.code` (Anthropic: `error.details.error_code`).
    ErrorCode,
    /// `request_id`/`id` im Fehlerkörper.
    BodyRequestId,
    /// Header `request-id`, `x-request-id`, `x-generation-id`.
    RequestIdHeader,
    /// Andere Antwort-Header (`www-authenticate`, `x-error`).
    OtherHeaders,
    /// `Retry-After` mit Text.
    RetryAfter,
    /// Körper ist kein JSON.
    PlainBody,
    /// Abgeschnittenes JSON.
    TruncatedJson,
    /// Körper kürzer als angekündigt (Verbindung bricht ab).
    AbortedBody,
    /// HTML-Fehlerseite eines Proxys.
    Html,
    /// Riesiger Körper (1 MB), Schlüssel am Anfang und am Ende.
    Huge,
    /// Weiterleitung mit dem Schlüssel im Ziel (`Location`), als Schleife.
    Redirect,
    /// Kontingentantwort (OpenAI 429 `insufficient_quota`, Anthropic/OpenRouter 402) mit Schlüssel in Meldung und Code.
    Quota,
    /// 200: `id` der Antwort ohne Request-ID-Header.
    BodyId,
    /// 200: Refusal-Text.
    Refusal,
    /// 200: Stopp-/Abbruchgrund.
    StopReason,
    /// 200: regulärer Antworttext des Modells (außerhalb der Spec).
    Answer,
    /// 200: Modellliste mit dem Schlüssel als Modell-ID/-Name (außerhalb der Spec, U-1).
    ModelId,
}

impl Place {
    /// Stellen einer Fehlerantwort (für jeden Status).
    pub const ERRORS: [Place; 12] = [
        Place::Message,
        Place::ErrorType,
        Place::ErrorCode,
        Place::BodyRequestId,
        Place::RequestIdHeader,
        Place::OtherHeaders,
        Place::RetryAfter,
        Place::PlainBody,
        Place::TruncatedJson,
        Place::AbortedBody,
        Place::Html,
        Place::Huge,
    ];
    /// Stellen einer Antwort mit 200 und kaputtem Inhalt.
    pub const BROKEN_200: [Place; 6] = [
        Place::PlainBody,
        Place::TruncatedJson,
        Place::AbortedBody,
        Place::Html,
        Place::Huge,
        Place::RequestIdHeader,
    ];
}

/// Statuswerte der Matrix (Auftrag).
pub const STATUSES: [u16; 10] = [400, 401, 402, 403, 404, 408, 429, 500, 502, 529];

const PH: &str = "\"@@FORM@@\"";

fn fill(template: Value, form: &Form) -> String {
    template.to_string().replace(PH, &form.json_literal())
}

fn ph() -> Value {
    Value::String("@@FORM@@".into())
}

fn request_id_headers(value: &str) -> Vec<(String, String)> {
    vec![
        ("request-id".into(), value.into()),
        ("x-request-id".into(), value.into()),
        ("x-generation-id".into(), value.into()),
    ]
}

/// Fehlerkörper des Anbieters mit `message`, `kind`, `code` (je JSON-Wert).
fn error_body(flavor: Flavor, message: Value, kind: Value, code: Value) -> Value {
    match flavor {
        Flavor::Anthropic => json!({"type": "error", "error": {"type": kind, "message": message,
            "details": {"error_code": code}}}),
        Flavor::OpenAi => {
            json!({"error": {"message": message, "type": kind, "code": code, "param": null}})
        }
        Flavor::OpenRouter => json!({"error": {"code": code, "message": message, "type": kind,
            "metadata": {"raw": message}}}),
        Flavor::Ollama => json!({"error": message}),
    }
}

/// Unverdächtiger Fehlerkörper.
fn plain_error(flavor: Flavor) -> Value {
    error_body(
        flavor,
        json!("Request failed"),
        json!("invalid_request_error"),
        json!("bad_request"),
    )
}

fn canned(status: u16, content_type: &str, body: Vec<u8>, headers: Vec<(String, String)>) -> Reply {
    let mut h = vec![("content-type".to_string(), content_type.to_string())];
    h.extend(headers);
    Reply::Canned {
        status,
        headers: h,
        body,
        declared_len: None,
    }
}

/// Antwort mit `form` an `place` (Fehlerstellen mit `status`; Erfolgsstellen mit 200).
pub fn reply_for(
    flavor: Flavor,
    endpoint: Endpoint,
    status: u16,
    place: Place,
    form: &Form,
) -> Reply {
    let json_ct = "application/json";
    match place {
        Place::Message => canned(
            status,
            json_ct,
            fill(
                error_body(flavor, ph(), json!("invalid_request_error"), json!("x")),
                form,
            )
            .into_bytes(),
            vec![],
        ),
        Place::ErrorType => canned(
            status,
            json_ct,
            fill(error_body(flavor, json!("Request failed"), ph(), json!("x")), form).into_bytes(),
            vec![],
        ),
        Place::ErrorCode => canned(
            status,
            json_ct,
            fill(
                error_body(flavor, json!("Request failed"), json!("invalid_request_error"), ph()),
                form,
            )
            .into_bytes(),
            vec![],
        ),
        Place::BodyRequestId => {
            let mut body = plain_error(flavor);
            if let Some(o) = body.as_object_mut() {
                o.insert("request_id".into(), ph());
                o.insert("id".into(), ph());
            }
            canned(status, json_ct, fill(body, form).into_bytes(), vec![])
        }
        Place::RequestIdHeader => {
            let base = if status == 200 {
                success_body(endpoint, &Form::new("x", Class::Spec, "ok"), Place::Message)
            } else {
                plain_error(flavor).to_string()
            };
            canned(status, json_ct, base.into_bytes(), request_id_headers(&form.raw()))
        }
        Place::OtherHeaders => canned(
            status,
            json_ct,
            plain_error(flavor).to_string().into_bytes(),
            vec![
                (
                    "www-authenticate".into(),
                    format!("Bearer realm=\"api\", error=\"invalid_token\", error_description=\"{}\"", form.raw()),
                ),
                ("x-error".into(), form.raw()),
                ("x-ratelimit-reset-requests".into(), form.raw()),
            ],
        ),
        Place::RetryAfter => canned(
            status,
            json_ct,
            plain_error(flavor).to_string().into_bytes(),
            vec![("retry-after".into(), form.raw())],
        ),
        Place::PlainBody => canned(
            status,
            "text/plain",
            format!("Unauthorized: invalid key {}", form.raw()).into_bytes(),
            vec![],
        ),
        Place::TruncatedJson => canned(
            status,
            json_ct,
            format!(
                "{{\"error\":{{\"message\":\"Incorrect API key provided: {}",
                form.raw()
            )
            .into_bytes(),
            vec![],
        ),
        Place::AbortedBody => {
            let body = format!(
                "{{\"error\":{{\"message\":\"Incorrect API key provided: {}\",\"type\":\"auth",
                form.raw()
            )
            .into_bytes();
            let declared = body.len() + 4096;
            Reply::Canned {
                status,
                headers: vec![("content-type".into(), json_ct.into())],
                body,
                declared_len: Some(declared),
            }
        }
        Place::Html => canned(
            status,
            "text/html",
            format!(
                "<html><head><title>{status} Bad Gateway</title></head><body><h1>Proxy error</h1>\
                 <p>Upstream rejected credentials {}</p><hr><address>proxy/1.0</address></body></html>",
                form.raw()
            )
            .into_bytes(),
            vec![],
        ),
        Place::Huge => {
            let filler = "x".repeat(1_000_000);
            let message = Value::String(format!("@@A@@{filler}@@A@@"));
            let body = error_body(flavor, message, json!("invalid_request_error"), json!("x"))
                .to_string();
            let lit = form.json_literal();
            let inner = &lit[1..lit.len() - 1];
            canned(
                status,
                json_ct,
                body.replace("@@A@@", inner).into_bytes(),
                vec![],
            )
        }
        Place::Redirect => Reply::Canned {
            status: 307,
            headers: vec![(
                "location".into(),
                format!("/redirect/{}", percent_encode(&form.raw())),
            )],
            body: Vec::new(),
            declared_len: None,
        },
        Place::Quota => {
            let (code, body) = match flavor {
                Flavor::OpenAi => (
                    429,
                    json!({"error": {"type": "insufficient_quota", "code": ph(), "message": ph()}}),
                ),
                Flavor::Anthropic => (
                    402,
                    json!({"type": "error", "error": {"type": "billing_error", "message": ph()}}),
                ),
                _ => (402, json!({"error": {"code": 402, "message": ph()}})),
            };
            canned(code, json_ct, fill(body, form).into_bytes(), vec![])
        }
        Place::BodyId | Place::Refusal | Place::StopReason | Place::Answer | Place::ModelId => {
            canned(200, json_ct, success_body(endpoint, form, place).into_bytes(), vec![])
        }
    }
}

/// Antwort auf eine Anfrage an `/redirect/…`: weiter im Kreis (der Client bricht nach seiner Grenze ab).
pub fn redirect_loop(seen: &Seen) -> Option<Reply> {
    seen.path.starts_with("/redirect/").then(|| Reply::Canned {
        status: 307,
        headers: vec![("location".into(), format!("{}/r", seen.path))],
        body: Vec::new(),
        declared_len: None,
    })
}

/// Erfolgskörper eines Endpunkts mit `form` an `place` (sonst unverdächtig).
pub fn success_body(endpoint: Endpoint, form: &Form, place: Place) -> String {
    let at = |p: Place| if p == place { ph() } else { Value::Null };
    let id = if place == Place::BodyId {
        ph()
    } else {
        json!("resp_echo_1")
    };
    let text = if place == Place::Answer {
        ph()
    } else {
        json!("{\"ok\": true}")
    };
    let body = match endpoint {
        Endpoint::Messages => {
            let stop = if place == Place::Refusal {
                json!("refusal")
            } else if place == Place::StopReason {
                ph()
            } else {
                json!("end_turn")
            };
            json!({"id": id, "type": "message", "role": "assistant", "model": "mock-claude",
                "content": [{"type": "text", "text": text}], "stop_reason": stop,
                "stop_details": at(Place::Refusal), "request_id": if place == Place::BodyId { ph() } else { Value::Null },
                "usage": {"input_tokens": 10, "output_tokens": 5}})
        }
        Endpoint::Responses => {
            let content = if place == Place::Refusal {
                json!([{"type": "refusal", "refusal": ph()}])
            } else {
                json!([{"type": "output_text", "text": text}])
            };
            let (status, details) = if place == Place::StopReason {
                (json!("incomplete"), json!({"reason": ph()}))
            } else {
                (json!("completed"), Value::Null)
            };
            json!({"id": id, "object": "response", "status": status, "incomplete_details": details,
                "output": [{"type": "message", "role": "assistant", "content": content}],
                "usage": {"input_tokens": 10, "output_tokens": 5, "total_tokens": 15}})
        }
        Endpoint::Decisions => {
            let answer = match place {
                Place::Refusal => json!({"name": "q1", "type": "refusal", "refusal": ph()}),
                Place::Answer => json!({"name": "q1", "type": "choice", "choice": ph(),
                    "probabilities": [{"value": "a", "probability": 1.0}], "confidence": 1.0}),
                _ => json!({"name": "q1", "type": "choice", "choice": "a",
                    "probabilities": [{"value": "a", "probability": 0.9}, {"value": "b", "probability": 0.1}],
                    "confidence": 0.9}),
            };
            json!({"id": id, "answers": [answer], "usage": {"input_tokens": 10, "output_tokens": 0}})
        }
        Endpoint::ChatCompletions => {
            let finish = if place == Place::StopReason {
                ph()
            } else {
                json!("stop")
            };
            json!({"id": id, "model": "echo/text", "choices": [{"index": 0, "finish_reason": finish,
                "message": {"role": "assistant", "content": text, "refusal": at(Place::Refusal)}}],
                "usage": {"prompt_tokens": 10, "completion_tokens": 5, "total_tokens": 15}})
        }
        Endpoint::Embeddings => {
            json!({"object": "list", "id": id, "model": "text-embedding-3-small",
            "data": [{"object": "embedding", "index": 0, "embedding": [0.6, 0.8]}],
            "usage": {"prompt_tokens": 3, "total_tokens": 3}})
        }
        Endpoint::OllamaChat => {
            let reason = if place == Place::StopReason {
                ph()
            } else {
                json!("stop")
            };
            json!({"model": "llama", "message": {"role": "assistant", "content": text}, "done": true,
                "done_reason": reason, "prompt_eval_count": 10, "eval_count": 5})
        }
        Endpoint::Models => json!({"data": [{"id": ph(), "display_name": ph(), "name": ph(),
            "type": "model", "object": "model", "owned_by": "openai", "context_length": 1000,
            "max_input_tokens": 1000, "max_tokens": 100,
            "capabilities": {"structured_outputs": {"supported": true}}}], "has_more": false,
            "models": [{"name": ph(), "model": ph()}]}),
    };
    fill(body, form)
}

/// Unverdächtige Modellliste je Format (für Adapter, die vor dem Request die Liste laden).
pub fn models_ok(flavor: Flavor) -> Reply {
    let body = match flavor {
        Flavor::Anthropic => {
            json!({"data": [{"id": "mock-claude", "display_name": "Mock", "type": "model",
            "max_input_tokens": 200000, "max_tokens": 8192,
            "capabilities": {"structured_outputs": {"supported": true}, "image_input": {"supported": true},
            "batch": {"supported": false}}}], "has_more": false})
        }
        Flavor::OpenRouter => {
            json!({"data": [{"id": "echo/text", "name": "Echo", "context_length": 1000,
            "supported_parameters": ["response_format", "structured_outputs"],
            "pricing": {"prompt": "0.000001", "completion": "0.000002"}}]})
        }
        Flavor::OpenAi => json!({"object": "list", "data": [{"id": "gpt-6-luna", "object": "model",
            "owned_by": "openai"}]}),
        Flavor::Ollama => json!({"models": [{"name": "llama", "model": "llama"}]}),
    };
    Reply::json(200, &body.to_string())
}

// ---------------------------------------------------------------------------------------------------------------
// Suche

/// Alle Teilfenster der Länge `len` (Zeichen) eines Texts.
fn windows(text: &str, len: usize) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() < len {
        return Vec::new();
    }
    (0..=chars.len() - len)
        .map(|i| chars[i..i + len].iter().collect())
        .collect()
}

/// Treffer im Sinne von K4-102: ein Teilstück ab 8 Zeichen des Schlüssels oder seiner URL-kodierten Form (das umfasst
/// den ganzen Schlüssel, mit Leerraum, nach `Bearer`, mehrfach). Liefert das erste gefundene Teilstück.
pub fn spec_leak(text: &str, key: &str) -> Option<String> {
    if text.is_empty() {
        return None;
    }
    for form in [key.to_string(), percent_encode(key)] {
        for w in windows(&form, 8) {
            if text.contains(&w) {
                return Some(w);
            }
        }
    }
    None
}

/// Wie [`spec_leak`] auf Bytes (Dateien).
pub fn spec_leak_bytes(bytes: &[u8], key: &str) -> Option<String> {
    // Ein Durchlauf über die Bytes mit allen 8-Zeichen-Fenstern in einer Tabelle (Dateien sind mehrere MB groß).
    let mut table: std::collections::HashMap<Vec<u8>, String> = std::collections::HashMap::new();
    for form in [key.to_string(), percent_encode(key)] {
        for w in windows(&form, 8) {
            table.insert(w.as_bytes().to_vec(), w);
        }
    }
    let n = table.keys().map(Vec::len).min()?;
    if bytes.len() < n {
        return None;
    }
    bytes.windows(n).find_map(|w| table.get(w).cloned())
}

pub fn contains(hay: &[u8], needle: &[u8]) -> bool {
    !needle.is_empty()
        && hay.len() >= needle.len()
        && hay.windows(needle.len()).any(|w| w == needle)
}

/// Treffer außerhalb der Spec: Base64, andere Schreibweise, Teilstück von 7 Zeichen, wieder zusammengesetzte Stücke
/// (Leerraum entfernt), JSON-Escapes. Liefert die Namen der Arten.
pub fn outside_leaks(text: &str, key: &str) -> Vec<String> {
    let mut out = Vec::new();
    let b64 = base64_encode(key.as_bytes());
    if windows(&b64, 12).iter().any(|w| text.contains(w.as_str())) {
        out.push("base64".to_string());
    }
    let lower = text.to_lowercase();
    if windows(&key.to_lowercase(), 8)
        .iter()
        .any(|w| lower.contains(w.as_str()))
        && spec_leak(text, key).is_none()
    {
        out.push("schreibweise".to_string());
    }
    if windows(key, 7).iter().any(|w| text.contains(w.as_str())) && spec_leak(text, key).is_none() {
        out.push("teil7".to_string());
    }
    let squeezed: String = text
        .replace("\\n", "")
        .replace("\\t", "")
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    if spec_leak(&squeezed, key).is_some() && spec_leak(text, key).is_none() {
        out.push("zusammengesetzt".to_string());
    }
    let unescaped = json_unescape(text);
    if unescaped != text && spec_leak(&unescaped, key).is_some() && spec_leak(text, key).is_none() {
        out.push("json-escape".to_string());
    }
    out
}

/// `\uXXXX` (auch doppelt maskiert als `\\uXXXX` in `Debug`) dekodieren.
pub fn json_unescape(text: &str) -> String {
    let t = text.replace("\\\\u", "\\u");
    let chars: Vec<char> = t.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '\\' && i + 5 < chars.len() && chars.get(i + 1) == Some(&'u') {
            let hex: String = chars[i + 2..(i + 6).min(chars.len())].iter().collect();
            if hex.len() == 4 {
                if let Some(c) = u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32) {
                    out.push(c);
                    i += 6;
                    continue;
                }
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

// ---------------------------------------------------------------------------------------------------------------
// Kodierungen

/// Prozentkodierung (RFC 3986, alles außer `A-Z a-z 0-9 - . _ ~`).
pub fn percent_encode(text: &str) -> String {
    let mut out = String::new();
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            out.push(char::from(b));
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub fn base64_encode(bytes: &[u8]) -> String {
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(char::from(B64[((n >> (18 - 6 * i)) & 63) as usize]));
            } else {
                out.push('=');
            }
        }
    }
    out
}

pub fn base64_decode(text: &str) -> Option<Vec<u8>> {
    let mut bits = 0u32;
    let mut count = 0;
    let mut out = Vec::new();
    for c in text.bytes() {
        if c == b'=' {
            break;
        }
        let v = B64.iter().position(|&x| x == c)? as u32;
        bits = (bits << 6) | v;
        count += 6;
        if count >= 8 {
            count -= 8;
            out.push(((bits >> count) & 0xFF) as u8);
        }
    }
    Some(out)
}

// ---------------------------------------------------------------------------------------------------------------
// Antworten für Läufe (App-Tests)

/// Fehlerantwort für Läufe: der Schlüssel in `form` steht in Meldung und Fehlercode, bei kopfzeilentauglicher Form auch
/// in den Request-ID-Headern und in `www-authenticate`; `retry-after: 0`, damit Wiederholungen nach INTEG-005 nicht
/// warten.
pub fn error_reply(flavor: Flavor, status: u16, form: &Form) -> Reply {
    let body = fill(
        error_body(flavor, ph(), json!("invalid_request_error"), ph()),
        form,
    );
    let mut headers = vec![
        ("content-type".to_string(), "application/json".to_string()),
        ("retry-after".to_string(), "0".to_string()),
    ];
    if form.header_safe() {
        headers.extend(request_id_headers(&form.raw()));
        headers.push((
            "www-authenticate".into(),
            format!(
                "Bearer error=\"invalid_token\", error_description=\"{}\"",
                form.raw()
            ),
        ));
    }
    Reply::Canned {
        status,
        headers,
        body: body.into_bytes(),
        declared_len: None,
    }
}

/// Erfolgsantwort der Decisions API für die Fragen der Anfrage `seen` (Namen aus dem Körper): `Refusal` → jede Frage
/// verweigert mit dem Text `form`; `BodyId` → gültige Antwort (erste Auswahl), `id` = `form`, ohne Request-ID-Header.
pub fn decisions_reply(seen: &Seen, place: Place, form: &Form) -> Reply {
    let body: Value = serde_json::from_str(&seen.body).unwrap_or(Value::Null);
    let answers: Vec<Value> = body["questions"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|q| {
            let name = q["name"].clone();
            if place == Place::Refusal {
                json!({"name": name, "type": "refusal", "refusal": ph()})
            } else {
                let first = q["choices"][0]["value"].clone();
                json!({"name": name, "type": "choice", "choice": first,
                    "probabilities": [{"value": first, "probability": 1.0}], "confidence": 1.0})
            }
        })
        .collect();
    let id = if place == Place::BodyId {
        ph()
    } else {
        json!("dec_echo")
    };
    let text = fill(
        json!({"id": id, "answers": answers, "usage": {"input_tokens": 10, "output_tokens": 0}}),
        form,
    );
    Reply::json(200, &text)
}
