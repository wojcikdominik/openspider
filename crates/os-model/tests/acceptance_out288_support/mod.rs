//! Erzeugt Konfigurationen allein aus `docs/spec/schemas/osconfig.schema.json`: Jedes dort beschriebene Feld kommt vor, auch
//! solche, die später dazukommen.
#![allow(dead_code)]

use os_model::CrawlConfig;
use serde_json::{json, Map, Value};

/// Texte und Schlüssel, die ein Format leicht verfälscht.
pub const TEXTS: [&str; 20] = [
    "",
    " ",
    "wert",
    "äöü ß €",
    "😀🏳️‍🌈",
    "a\"b'c",
    "C:\\ordner\\neu",
    "\\u0041",
    "zeile1\nzeile2",
    "zeile1\r\nzeile2\r\n",
    "\ttab\u{8}\u{c}",
    "\u{0}\u{1f}\u{7f}",
    "\u{2028}\u{2029}\u{85}",
    "\u{feff}bom",
    "'''\"\"\"",
    "# kein Kommentar",
    "// auch keiner",
    "{\"json\": null}",
    "null",
    "$schema",
];

pub const KEYS: [&str; 7] = ["a", "a.b", "mit leer", "\"q\"", "ä😀", "$schema", "x\ny"];

pub fn schema() -> &'static Value {
    static SCHEMA: std::sync::OnceLock<Value> = std::sync::OnceLock::new();
    SCHEMA.get_or_init(|| {
        serde_json::from_str(include_str!(
            "../../../../docs/spec/schemas/osconfig.schema.json"
        ))
        .unwrap()
    })
}

pub struct Gen {
    state: u64,
    /// Jedes Feld setzen, Listen und Tabellen nie leer, Werte verschieden vom Standard, Gleitkommazahlen handlich.
    full: bool,
}

impl Gen {
    pub fn full() -> Gen {
        Gen {
            state: 288,
            full: true,
        }
    }

    pub fn random(seed: u64) -> Gen {
        Gen {
            state: seed,
            full: false,
        }
    }

    /// splitmix64
    fn next(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn below(&mut self, n: usize) -> usize {
        usize::try_from(self.next() % n as u64).unwrap()
    }

    /// Ein ganzes Profil als JSON; `schema_version` und `generator` wie beim Schreiben, damit Konfigurationen vergleichbar sind.
    pub fn profile(&mut self) -> Value {
        let mut out = self.value(schema(), None, 0);
        let own = CrawlConfig::default();
        out["schema_version"] = json!(own.schema_version);
        out["generator"] = json!(own.generator);
        out
    }

    fn text(&mut self) -> String {
        if self.full {
            return format!("wert-{}", self.below(1000));
        }
        match self.below(4) {
            0 => (0..self.below(12))
                .filter_map(|_| char::from_u32(u32::try_from(self.next() % 0x11_0000).unwrap()))
                .collect(),
            _ => TEXTS[self.below(TEXTS.len())].to_string(),
        }
    }

    fn float(&mut self, min: f64, max: f64) -> f64 {
        if !self.full && self.below(2) == 0 {
            let any = f64::from_bits(self.next());
            if any.is_finite() && any > min && any < max {
                return any;
            }
        }
        // Achtel sind binär exakt; ganze Zahlen (`2.0`) kommen damit auch vor.
        let low = if min.is_finite() { min } else { 0.0 };
        let span = (max - low).min(64.0);
        let step = f64::from(u32::try_from(self.next() % 7 + 1).unwrap()) / 8.0;
        low + (span * step * 8.0).floor() / 8.0
    }

    /// Freie JSON-Dokumente (Fragen und Prompts, AI-030).
    fn document(&mut self) -> Value {
        json!({
            "id": self.text(),
            "ganz": 1,
            "gleitkomma": 1.0,
            "wahr": true,
            "leer": {},
            "ohne": [],
            "gemischt": [1, "zwei", [3.5, { "vier": 4 }]],
            "tief": { "a.b": { "c": [{ "d": self.text() }] } }
        })
    }

    fn value(&mut self, node: &Value, default: Option<&Value>, depth: usize) -> Value {
        assert!(depth < 24, "Schema verweist im Kreis");
        let default = default.or_else(|| node.get("default"));
        let mut s = node;
        while let Some(target) = s.get("$ref").and_then(Value::as_str) {
            s = schema()
                .pointer(target.trim_start_matches('#'))
                .unwrap_or_else(|| panic!("{target} fehlt im Schema"));
        }
        if let Some(c) = s.get("const") {
            return c.clone();
        }
        if let Some(list) = s.get("enum").and_then(Value::as_array) {
            let other: Vec<&Value> = list
                .iter()
                .filter(|v| !v.is_null() && !(self.full && Some(*v) == default))
                .collect();
            let i = self.below(other.len());
            return other[i].clone();
        }
        for key in ["anyOf", "oneOf"] {
            if let Some(list) = s.get(key).and_then(Value::as_array) {
                let real: Vec<&Value> = list
                    .iter()
                    .filter(|v| v.get("type") != Some(&json!("null")))
                    .filter(|v| !(self.full && default.is_some() && v.get("const") == default))
                    .collect();
                let i = self.below(real.len());
                return self.value(real[i], default, depth + 1);
            }
        }
        let kind = match s.get("type") {
            Some(Value::String(t)) => t.as_str(),
            Some(Value::Array(ts)) => ts
                .iter()
                .filter_map(Value::as_str)
                .find(|t| *t != "null")
                .unwrap(),
            _ => return self.document(),
        };
        let bound = |k: &str| s.get(k).and_then(Value::as_f64);
        match kind {
            "boolean" => match default.and_then(Value::as_bool) {
                Some(d) if self.full => json!(!d),
                _ => json!(self.below(2) == 0),
            },
            "string" => json!(self.text()),
            "integer" => json!(self.integer(s, default)),
            "number" => {
                let min = bound("exclusiveMinimum")
                    .or_else(|| bound("minimum"))
                    .unwrap_or(f64::NEG_INFINITY);
                let max = bound("maximum").unwrap_or(f64::INFINITY);
                if s.get("multipleOf").is_some() {
                    // Ganze Zahlen sind Vielfache jeder vorkommenden Schrittweite (0,1).
                    return json!(f64::from(u32::try_from(self.next() % 5).unwrap()) + 10.0);
                }
                json!(self.float(min, max))
            }
            "array" => {
                let count = |k: &str| s.get(k).and_then(Value::as_u64).map(|n| n as usize);
                let least = count("minItems").unwrap_or(usize::from(self.full));
                let most = count("maxItems").unwrap_or(least + 2).max(least);
                let n = least + self.below(most - least + 1);
                let items = s.get("items").cloned().unwrap_or(Value::Bool(true));
                (0..n)
                    .map(|_| self.value(&items, None, depth + 1))
                    .collect()
            }
            "object" => self.object(s, default, depth),
            other => panic!("unbekannter Typ {other}"),
        }
    }

    fn integer(&mut self, s: &Value, default: Option<&Value>) -> i64 {
        let limit = |k: &str| s.get(k).and_then(Value::as_i64);
        let min = limit("minimum").unwrap_or(0);
        // TOML kennt höchstens i64.
        let width = match s.get("format").and_then(Value::as_str) {
            Some("uint8") => i64::from(u8::MAX),
            Some("uint32") => i64::from(u32::MAX),
            _ => i64::MAX,
        };
        let max = limit("maximum").unwrap_or(width).min(width);
        let step = limit("multipleOf").unwrap_or(1);
        let steps = (max - min) / step;
        let pick = match self.below(4) {
            0 => 0,
            1 => steps,
            2 => i64::try_from(self.next() >> 1).unwrap() % steps.saturating_add(1).max(1),
            _ => steps.min(3),
        };
        let v = min + pick * step;
        if self.full && default.and_then(Value::as_i64) == Some(v) {
            return if v + step <= max { v + step } else { v - step };
        }
        v
    }

    fn object(&mut self, s: &Value, default: Option<&Value>, depth: usize) -> Value {
        let mut out = Map::new();
        if let Some(props) = s.get("properties").and_then(Value::as_object) {
            let required: Vec<&str> = s
                .get("required")
                .and_then(Value::as_array)
                .map(|r| r.iter().filter_map(Value::as_str).collect())
                .unwrap_or_default();
            for (key, child) in props {
                if self.full || required.contains(&key.as_str()) || self.below(5) > 0 {
                    let inherited = default.and_then(|d| d.get(key));
                    out.insert(key.clone(), self.value(child, inherited, depth + 1));
                }
            }
        } else if let Some(child) = s.get("additionalProperties") {
            let n = if self.full { 2 } else { self.below(3) };
            for _ in 0..n {
                let key = KEYS[self.below(KEYS.len())];
                out.insert(key.to_string(), self.value(child, None, depth + 1));
            }
        }
        Value::Object(out)
    }
}
