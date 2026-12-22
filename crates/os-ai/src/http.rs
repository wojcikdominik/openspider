//! HTTP-Client der KI-Anbieter. Jeder Client, der Schlüssel oder Seiteninhalte an einen KI-Anbieter sendet, entsteht hier
//! (Wächter: `tests/redirects.rs`).

/// Meldung zu einer 3xx-Antwort (04 INTEG-161): `Error: <Code> Weiterleitung nicht erlaubt`.
pub const REDIRECT_MESSAGE: &str = "Weiterleitung nicht erlaubt";

/// Client für alle KI-Anbieter, ohne Proxy. Er folgt keiner Weiterleitung: `reqwest` entfernt bei einem fremden Host nur
/// `Authorization` und Cookies, nicht `x-api-key`, und sendet bei 307/308 den Inhalt der Anfrage erneut.
pub fn client() -> reqwest::Client {
    build(builder())
}

/// Wie [`client`]; Namen löst nur `resolver` auf, verbunden wird nur mit den Adressen, die er liefert (eigene Endpunkte,
/// 04 INTEG-161 (5)).
pub(crate) fn client_with_resolver(
    resolver: std::sync::Arc<dyn reqwest::dns::Resolve>,
) -> reqwest::Client {
    build(builder().dns_resolver(resolver))
}

fn builder() -> reqwest::ClientBuilder {
    reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
}

fn build(builder: reqwest::ClientBuilder) -> reqwest::Client {
    builder
        .build()
        // Wie `reqwest::Client::new`; ein Ersatzclient ohne diese Regel darf nicht entstehen.
        .expect("HTTP-Client der KI-Anbieter")
}
