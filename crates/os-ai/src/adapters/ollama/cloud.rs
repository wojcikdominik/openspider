//! Ollama-Modelle, die in Ollamas Cloud rechnen (AI-006, Nachtrag 28.12.2026).
//!
//! Ein Cloud-Modell wird über denselben lokalen Server angesprochen, die Eingaben verlassen den Rechner aber. **Nur dieses
//! Modul** entscheidet, was als Cloud-Modell gilt:
//! * die Modellliste nennt ein nicht leeres `remote_host` oder `remote_model`
//!   ([`CapabilitySource::OllamaCloud`] am [`Model`]), oder
//! * der Tag des Namens ist `cloud` oder endet auf `-cloud`. Diese Regel braucht keine Modellliste.
//!
//! Folgen: nicht lokal (Richtlinien, AI-019), eigener Empfänger der Einwilligung (AI-018), Preis unbekannt (AI-013).
use super::PROVIDER_ID;
use crate::cost::{PriceSource, Rates};
use crate::provider::{CapabilitySource, Model};

/// Host der Cloud, solange der Server keinen anderen nennt.
pub const DEFAULT_HOST: &str = "ollama.com";
/// Beginn des Einwilligungs-Ursprungs eines Cloud-Modells ([`OllamaCloud::origin`]).
const ORIGIN: &str = "ollama-cloud";
/// Vermerk an der Server-URL eines Datenflusses ([`OllamaCloud::mark`]); er wird nie gesendet.
const MARK: &str = "#ollama-cloud=";

/// Empfänger eines Cloud-Modells.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OllamaCloud {
    /// Host laut Modellliste (`remote_host`), falls gemeldet.
    pub remote_host: Option<String>,
}

/// Namensregel: Tag `cloud` oder Tag mit der Endung `-cloud`, ohne Rücksicht auf Groß- und Kleinschreibung.
fn is_cloud_name(model: &str) -> bool {
    let name = model.trim().rsplit('/').next().unwrap_or_default();
    let name = name.split('@').next().unwrap_or_default();
    name.rsplit_once(':').is_some_and(|(_, tag)| {
        let tag = tag.trim().to_ascii_lowercase();
        tag == "cloud" || tag.ends_with("-cloud")
    })
}

/// `remote_host` als Host (mit abweichendem Port); der Server meldet eine Adresse wie `https://ollama.com:443`.
fn host(remote_host: &str) -> Option<String> {
    let text = remote_host.trim();
    if text.is_empty() {
        return None;
    }
    let url = match text.contains("://") {
        true => text.to_string(),
        false => format!("https://{text}"),
    };
    Some(crate::policy::dataflow::host_of(&url).to_ascii_lowercase())
}

impl OllamaCloud {
    /// Aus den Angaben der Modellliste und dem Namen; `None` = lokales Modell.
    pub fn listed(
        name: &str,
        remote_host: Option<&str>,
        remote_model: Option<&str>,
    ) -> Option<Self> {
        let remote_host = remote_host.and_then(host);
        let remote_model = remote_model.is_some_and(|m| !m.trim().is_empty());
        (remote_host.is_some() || remote_model || is_cloud_name(name))
            .then_some(Self { remote_host })
    }

    /// Nur aus Anbieter und Name, also ohne Modellliste.
    pub fn named(provider: &str, model: &str) -> Option<Self> {
        (provider == PROVIDER_ID && is_cloud_name(model)).then_some(Self { remote_host: None })
    }

    /// Cloud-Angaben eines Modells; `None` bei lokalen Modellen und anderen Anbietern.
    pub fn of(model: &Model) -> Option<Self> {
        match &model.capability_source {
            CapabilitySource::OllamaCloud { remote_host } if model.provider == PROVIDER_ID => {
                Some(Self {
                    remote_host: remote_host.clone(),
                })
            }
            _ => Self::named(&model.provider, &model.id),
        }
    }

    /// Host, an den die Eingaben gehen.
    pub fn host(&self) -> &str {
        self.remote_host.as_deref().unwrap_or(DEFAULT_HOST)
    }

    /// Ursprung im Einwilligungsschlüssel (AI-018): Eine Einwilligung für das lokale Ollama gilt nicht für die Cloud, und eine
    /// für `ollama.com` nicht für einen anderen Host.
    pub fn origin(&self) -> String {
        match self.host() {
            DEFAULT_HOST => ORIGIN.to_string(),
            host => format!("{ORIGIN}:{host}"),
        }
    }

    /// Kanonischer Name des Empfängers: `Ollama Cloud (via localhost:11434)`, mit gemeldetem Host
    /// `Ollama Cloud (ollama.com via localhost:11434)`.
    pub fn label(&self, server: &str) -> String {
        match &self.remote_host {
            Some(host) => format!("Ollama Cloud ({host} via {server})"),
            None => format!("Ollama Cloud (via {server})"),
        }
    }

    /// Vermerkt den Empfänger an der Server-URL eines Datenflusses ([`crate::policy::TaskDataFlow::endpoint`]).
    pub fn mark(&self, server_url: &str) -> String {
        let host = self.remote_host.as_deref().unwrap_or_default();
        let server_url = server_url.split(MARK).next().unwrap_or_default();
        format!("{server_url}{MARK}{host}")
    }

    /// Empfänger eines Datenflusses: laut Vermerk, sonst nach der Namensregel.
    pub fn of_flow(provider: &str, model: &str, endpoint: &str) -> Option<Self> {
        if provider != PROVIDER_ID {
            return None;
        }
        match endpoint.split_once(MARK) {
            Some((_, remote)) => Some(Self {
                remote_host: host(remote),
            }),
            None => Self::named(provider, model),
        }
    }
}

/// Ursprung der Einwilligung eines Modells, falls es in der Cloud rechnet.
pub fn origin_of(model: &Model) -> Option<String> {
    OllamaCloud::of(model).map(|c| c.origin())
}

/// Preissätze eines Ollama-Modells: lokal 0, in der Cloud unbekannt; abgerechnet wird dort über das Ollama-Konto.
pub fn rates(model: &Model) -> Rates {
    match OllamaCloud::of(model) {
        Some(_) => unpriced(),
        None => super::rates(),
    }
}

/// Sätze ohne bekannten Preis (AI-013, Nachtrag 22.12.2026): kein Verbrauch in USD, mit Budget 0 kein Lauf.
pub fn unpriced() -> Rates {
    Rates::free(PriceSource::Unpriced)
}

#[cfg(test)]
mod tests {
    use super::*;

    // spec: AI-006
    #[test]
    fn only_the_tag_makes_a_name_a_cloud_model() {
        for name in [
            "gemma4:cloud",
            "gpt-oss:120b-cloud",
            "Team/Model:CLOUD",
            "registry.example.com:5000/team/model:20b-cloud",
            "gemma4:cloud@sha256:00ff",
        ] {
            assert!(is_cloud_name(name), "{name}");
        }
        for name in [
            "llama3.2:latest",
            "cloud",
            "my-cloud",
            "cloud:7b",
            "gemma4:cloudy",
            "gemma4:cloud-7b",
            "registry.example.com:5000/my-cloud",
            "",
        ] {
            assert!(!is_cloud_name(name), "{name}");
        }
        assert_eq!(OllamaCloud::named("openrouter", "gemma4:cloud"), None);
    }

    // spec: AI-006
    #[test]
    fn listed_fields_count_even_without_a_cloud_name() {
        let listed = |host, model| OllamaCloud::listed("alias:latest", host, model);
        let host = |c: Option<OllamaCloud>| c.map(|c| c.remote_host);
        assert_eq!(listed(None, None), None);
        assert_eq!(listed(Some(" "), Some("")), None);
        assert_eq!(host(listed(None, Some("gemma4"))), Some(None));
        assert_eq!(
            host(listed(Some("https://ollama.com:443"), None)),
            Some(Some("ollama.com".into()))
        );
        assert_eq!(
            host(listed(Some("gpu.example.com:8443"), None)),
            Some(Some("gpu.example.com:8443".into()))
        );
    }

    // spec: AI-018
    #[test]
    fn mark_and_origin_name_the_same_recipient() {
        let url = "http://localhost:11434";
        let plain = OllamaCloud { remote_host: None };
        let other = OllamaCloud {
            remote_host: Some("gpu.example.com".into()),
        };
        for cloud in [&plain, &other] {
            let flow = OllamaCloud::of_flow("ollama", "alias", &cloud.mark(url));
            assert_eq!(flow.as_ref(), Some(cloud));
        }
        assert_eq!(OllamaCloud::of_flow("ollama", "alias", url), None);
        assert_eq!(plain.origin(), "ollama-cloud");
        assert_eq!(other.origin(), "ollama-cloud:gpu.example.com");
        assert_eq!(
            plain.label("localhost:11434"),
            "Ollama Cloud (via localhost:11434)"
        );
        assert_eq!(
            other.label("localhost:11434"),
            "Ollama Cloud (gpu.example.com via localhost:11434)"
        );
    }
}
