//! „Verbinden“ und „Fähigkeiten prüfen“ für eigene Endpunkte (04 INTEG-161 (11), (12)). Beides startet nur auf Klick, mit
//! fest eingebauten Eingaben und nie mit Crawl-Daten.
use os_model::config::{CustomCapabilities, CustomLimitParam, StructuredMode};
use serde_json::{json, Value};

use crate::adapters::custom::{indexed, strip_fence, CustomAdapter, Reply};
use crate::adapters::shared::{base64_encode, screen_models};
use crate::custom::EndpointExt;
use crate::limits::AttemptFailure;
use crate::provider::ProviderError;
use crate::schema::ResponseSchema;

/// Höchstzahl der Requests je geprüftem Modell.
pub const MAX_CHECK_REQUESTS: u32 = 6;
/// Ausgabegrenze der eingebauten Chat-Anfragen; knapp genug für geringe Kosten, genug für ein Modell mit Denkschritten.
const PROBE_TOKENS: u64 = 1_024;

/// Fehlschlag von „Verbinden“.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConnectError {
    /// Schlüssel fehlt.
    MissingKey,
    /// Der gespeicherte Schlüssel gehört zu einer anderen Adresse.
    OriginChanged,
    /// Kein Pfad der Modellliste und kein Modell eingetragen.
    NoModel,
    /// 2xx ohne lesbares Format.
    NotCompatible,
    /// 404 der Modellliste: Pfad leeren und Modelle von Hand eintragen.
    ModelsNotFound {
        message: String,
    },
    Failed(Box<AttemptFailure>),
}

/// Ergebnis von „Verbinden“: die Modelle der Liste, `None` ohne Pfad der Modellliste.
pub type Connected = Option<Vec<String>>;

fn failed(adapter: &CustomAdapter, failure: AttemptFailure) -> ConnectError {
    ConnectError::Failed(Box::new(adapter.clean(failure)))
}

fn text_of(body: &Value) -> Option<String> {
    match body.pointer("/choices/0/message/content")? {
        Value::String(s) => Some(s.clone()),
        Value::Array(parts) => Some(
            parts
                .iter()
                .filter_map(|p| p.get("text").and_then(Value::as_str))
                .collect(),
        ),
        _ => None,
    }
}

fn has_vector(body: &Value) -> bool {
    indexed(body, 1)
        && crate::embeddings::openai::parse_response(body)
            .is_some_and(|(v, _)| v.len() == 1 && !v[0].is_empty())
}

fn chat_body(model: &str, content: Value, limit: CustomLimitParam, format: Option<Value>) -> Value {
    let mut body = json!({
        "model": model,
        "messages": [{"role": "user", "content": content}],
    });
    body[limit.as_str()] = json!(PROBE_TOKENS);
    if let Some(format) = format {
        body["response_format"] = format;
    }
    body
}

async fn chat(adapter: &CustomAdapter, model: &str, body: &Value) -> Result<Reply, AttemptFailure> {
    let e = adapter.endpoint();
    let url = e
        .path_url(&e.chat_path, model)
        .ok_or_else(|| AttemptFailure::from(ProviderError::InvalidOutput))?;
    adapter.exchange(url, Some(body), None).await
}

async fn embed(adapter: &CustomAdapter, model: &str) -> Result<Reply, AttemptFailure> {
    let e = adapter.endpoint();
    let url = e
        .path_url(&e.embeddings_path, model)
        .ok_or_else(|| AttemptFailure::from(ProviderError::InvalidOutput))?;
    let body = crate::embeddings::openai::request_body(model, &["test".to_string()], None);
    adapter.exchange(url, Some(&body), None).await
}

/// Genau ein Test-Request (INTEG-001): die Modellliste, ohne deren Pfad ein kurzer Request mit dem ersten Modell.
pub async fn connect(adapter: &CustomAdapter) -> Result<Connected, ConnectError> {
    use crate::keys::custom::CustomSecrets;
    match adapter.secrets() {
        CustomSecrets::Ready { .. } => {}
        CustomSecrets::OriginChanged => return Err(ConnectError::OriginChanged),
        CustomSecrets::Missing => return Err(ConnectError::MissingKey),
        CustomSecrets::KeychainUnavailable(m) => {
            return Err(failed(
                adapter,
                ProviderError::Transport { message: m.clone() }.into(),
            ))
        }
    }
    let e = adapter.endpoint();
    if e.models_path.trim().is_empty() {
        let model = e.models.first().ok_or(ConnectError::NoModel)?;
        let caps = model.effective();
        let embedding = caps.embeddings && !caps.text;
        let reply = if embedding {
            embed(adapter, &model.name).await
        } else {
            let body = chat_body(
                &model.name,
                json!("Reply with the word OK."),
                model.limit_param,
                None,
            );
            chat(adapter, &model.name, &body).await
        }
        .map_err(|f| failed(adapter, f))?;
        if !reply.status.is_success() {
            return Err(failed(adapter, adapter.failure(&reply, false)));
        }
        let ok = reply.body.as_ref().is_some_and(|b| {
            if embedding {
                has_vector(b)
            } else {
                b.pointer("/choices/0/message").is_some()
            }
        });
        return if ok {
            Ok(None)
        } else {
            Err(ConnectError::NotCompatible)
        };
    }
    let url = e
        .path_url(&e.models_path, "")
        .ok_or(ConnectError::NotCompatible)?;
    let reply = adapter
        .exchange(url, None, None)
        .await
        .map_err(|f| failed(adapter, f))?;
    if !reply.status.is_success() {
        let failure = adapter.clean(adapter.failure(&reply, false));
        return Err(match &failure.error {
            ProviderError::Http {
                status: 404,
                message,
            } => ConnectError::ModelsNotFound {
                message: message.clone(),
            },
            _ => ConnectError::Failed(Box::new(failure)),
        });
    }
    let list = reply
        .body
        .as_ref()
        .and_then(|b| b.get("data"))
        .and_then(Value::as_array)
        .ok_or(ConnectError::NotCompatible)?;
    let mut models: Vec<String> = list
        .iter()
        .filter_map(|m| m.get("id").and_then(Value::as_str))
        .map(str::to_string)
        .collect();
    if models.is_empty() && !list.is_empty() {
        return Err(ConnectError::NotCompatible);
    }
    for secret in adapter.secrets().values() {
        models = screen_models(adapter.id(), &secret, models, |m| m.as_str(), |_| None);
    }
    models.sort();
    models.dedup();
    Ok(Some(models))
}

/// Ergebnis von „Fähigkeiten prüfen“.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CheckResult {
    pub capabilities: CustomCapabilities,
    /// Grenzparameter, mit dem die Textanfrage gelang.
    pub limit_param: CustomLimitParam,
    pub requests: u32,
}

/// Eingebautes Bild: 32 × 32 Pixel, einfarbig rot (PNG).
pub fn probe_image() -> Vec<u8> {
    let image = image::RgbImage::from_pixel(32, 32, image::Rgb([220, 20, 20]));
    let mut out = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgb8(image)
        .write_to(&mut out, image::ImageFormat::Png)
        .expect("PNG im Speicher");
    out.into_inner()
}

/// Farbwörter, nach denen die Vision-Prüfung sucht (INTEG-161 (16)).
const COLORS: [&str; 25] = [
    "red",
    "orange",
    "yellow",
    "green",
    "blue",
    "purple",
    "violet",
    "pink",
    "brown",
    "black",
    "white",
    "gray",
    "grey",
    "cyan",
    "magenta",
    "teal",
    "turquoise",
    "indigo",
    "maroon",
    "beige",
    "gold",
    "silver",
    "lime",
    "navy",
    "olive",
];

/// Nennt die Antwort `color` als ganzes Wort, kein anderes Farbwort und keine Verneinung (INTEG-161 (16))?
fn names_only_color(text: &str, color: &str) -> bool {
    let text = text.to_lowercase().replace('’', "'");
    let mut found = false;
    for word in text.split(|c: char| !c.is_alphanumeric() && c != '\'') {
        let word = word.trim_matches('\'');
        if matches!(word, "not" | "cannot" | "unable" | "no") || word.ends_with("n't") {
            return false;
        }
        if word == color {
            found = true;
        } else if COLORS.contains(&word) {
            return false;
        }
    }
    found
}

struct Checker<'a> {
    adapter: &'a CustomAdapter,
    model: &'a str,
    requests: u32,
}

impl Checker<'_> {
    /// Antwortkörper bei 2xx; `None`, wenn der Server die Anfrage ablehnt (4xx außer Konto und Tempo). Alles andere ist
    /// keine Aussage über die Fähigkeit und beendet die Prüfung.
    fn judge(&self, reply: Result<Reply, AttemptFailure>) -> Result<Option<Value>, AttemptFailure> {
        let reply = reply.map_err(|f| self.adapter.clean(f))?;
        if reply.status.is_success() {
            return Ok(reply.body);
        }
        match reply.status.as_u16() {
            400 | 404 | 405 | 406 | 413 | 415 | 422 | 501 => Ok(None),
            _ => Err(self.adapter.clean(self.adapter.failure(&reply, false))),
        }
    }

    async fn chat(
        &mut self,
        content: Value,
        limit: CustomLimitParam,
        format: Option<Value>,
    ) -> Result<Option<Value>, AttemptFailure> {
        self.requests += 1;
        let body = chat_body(self.model, content, limit, format);
        self.judge(chat(self.adapter, self.model, &body).await)
    }
}

/// Prüft ein Modell mit höchstens [`MAX_CHECK_REQUESTS`] Requests. Eine Fähigkeit gilt nur, wenn die Antwort 2xx ist
/// **und** inhaltlich stimmt. Ohne Text entfallen Schema- und Bildprobe. `Err` = Konto-, Tempo-, Server- oder
/// Verbindungsfehler; dann bleibt die bisherige Angabe am Modell unverändert.
pub async fn check_capabilities(
    adapter: &CustomAdapter,
    model: &str,
) -> Result<CheckResult, AttemptFailure> {
    let mut c = Checker {
        adapter,
        model,
        requests: 0,
    };
    let mut limit = adapter
        .endpoint()
        .model(model)
        .map(|m| m.limit_param)
        .unwrap_or_default();
    let has_text = |b: &Option<Value>| {
        b.as_ref()
            .and_then(text_of)
            .is_some_and(|t| !t.trim().is_empty())
    };
    let hello = json!("Reply with the word OK.");
    let first = c.chat(hello.clone(), limit, None).await?;
    let mut text = has_text(&first);
    if first.is_none() {
        let second = c.chat(hello, limit.other(), None).await?;
        text = has_text(&second);
        if text {
            limit = limit.other();
        }
    }
    let mut structured = StructuredMode::None;
    let mut vision = false;
    if text {
        // Der Schlüsselname steht nur im Schema: Ein Server, der `response_format` übergeht, besteht nicht.
        let schema = json!({
            "type": "object",
            "properties": {"probe_7f3a": {"type": "boolean"}},
            "required": ["probe_7f3a"],
            "additionalProperties": false,
        });
        let format = json!({
            "type": "json_schema",
            "json_schema": {"name": "probe", "strict": true, "schema": schema},
        });
        let answer = c
            .chat(json!("Is two plus two equal to four?"), limit, Some(format))
            .await?;
        let checker = ResponseSchema::new(schema).expect("festes Schema");
        let valid = answer
            .as_ref()
            .and_then(text_of)
            .and_then(|t| serde_json::from_str::<Value>(t.trim()).ok())
            .is_some_and(|v| checker.validate(&v).is_ok());
        if valid {
            structured = StructuredMode::Schema;
        } else {
            let answer = c
                .chat(
                    json!("Return a JSON object with the key \"ok\" and the value true."),
                    limit,
                    Some(json!({"type": "json_object"})),
                )
                .await?;
            let valid = answer
                .as_ref()
                .and_then(text_of)
                .and_then(|t| serde_json::from_str::<Value>(strip_fence(&t)).ok())
                .is_some_and(|v| v.get("ok") == Some(&Value::Bool(true)));
            if valid {
                structured = StructuredMode::Json;
            }
        }
        let image = format!("data:image/png;base64,{}", base64_encode(&probe_image()));
        let answer = c
            .chat(
                json!([
                    {"type": "text", "text": "Which single color fills this image? Answer with one English word."},
                    {"type": "image_url", "image_url": {"url": image}},
                ]),
                limit,
                None,
            )
            .await?;
        vision = answer
            .as_ref()
            .and_then(text_of)
            .is_some_and(|t| names_only_color(&t, "red"));
    }
    c.requests += 1;
    let answer = c.judge(embed(adapter, model).await)?;
    let embeddings = answer.as_ref().is_some_and(has_vector);
    Ok(CheckResult {
        capabilities: CustomCapabilities {
            text: Some(text),
            structured: Some(structured),
            vision: Some(vision),
            embeddings: Some(embeddings),
        },
        limit_param: limit,
        requests: c.requests,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    // spec: INTEG-161
    #[test]
    fn the_color_counts_as_a_whole_word_without_other_colors_or_negation() {
        for (text, expected) in [
            ("red", true),
            ("Red.", true),
            ("The image is **RED**.", true),
            ("It's 'red'", true),
            ("", false),
            ("Blue", false),
            ("The image could not be rendered.", false),
            ("Red or blue", false),
            ("red-orange", false),
            ("I cannot see red", false),
            ("I can’t tell, maybe red", false),
            ("It isn't red", false),
            ("No red", false),
            ("Unable to say: red", false),
        ] {
            assert_eq!(names_only_color(text, "red"), expected, "{text:?}");
        }
    }
}
