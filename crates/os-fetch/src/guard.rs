//! Zielschutz (OUT-275, AGENT-020): Crawl-Ziele, die auf gesperrte Adressen auflösen, werden abgelehnt.
//!
//! Gemeinsamer Schutz für MCP-Crawls (AGENT-020) und – ab S1b – CLI-Crawls. Bausteine:
//!
//! * [`address`] – Adressprüfung mit drei Klassen (öffentlich, privat, immer gesperrt).
//! * [`allowlist`] – Positivliste (`host` oder `host:port`).
//! * [`GuardRule`] – die Schutzregel: Modus [`PrivateTargets`], Positivliste und eine optional eingehängte
//!   URL-Vorprüfung (z. B. die Domainliste von MCP, AGENT-003).
//! * [`TargetGuard`] – Prüfung bei jeder Verbindung: Namensauflösung, Prüfung der ganzen Antwort,
//!   Wiederverwendung einer geprüften Antwort höchstens 2 s (Uhr der Abrufkonfiguration), Schlüssel
//!   (Host, Port).
//! * [`ProtectedFetcher`] – geschützter Abruf: verbindet nur mit den geprüften Adressen und verhält sich
//!   sonst wie der normale Abruf ([`crate::HttpFetcher`]).
//! * [`gateway`] – SOCKS5-Gateway auf Loopback, über das der Browser beim Rendering verbindet.
//! * [`TestNetwork`] – Testschnittstelle für Namensauflösung und Verbindungsaufbau (nur Rust-API).

pub mod address;
pub mod allowlist;
mod fetcher;
pub mod gateway;
mod testing;

use std::collections::VecDeque;
use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use os_model::{Clock, NoResponseReason};

use crate::resolve::{HostResolver, ResolveError};

pub use address::{classify, is_blocked, AddressClass};
pub use allowlist::{AllowEntry, AllowList, AllowListError};
pub use fetcher::ProtectedFetcher;
pub use testing::TestNetwork;

/// Wie lange eine geprüfte Antwort der Namensauflösung höchstens wiederverwendet wird (OUT-275).
pub const ANSWER_TTL: Duration = Duration::from_secs(2);
/// Höchstzahl zwischengespeicherter Antworten je Schutz.
const CACHE_CAPACITY: usize = 64;

/// Modus des Zielschutzes (`--private-targets block|allow`, OUT-275).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub enum PrivateTargets {
    /// Private Ziele erlaubt: keine Adressprüfung (die eingehängte Vorprüfung gilt weiter).
    #[default]
    Allow,
    /// Private Ziele gesperrt.
    Block,
}

/// Umgebungsvariable des Zielschutzes für CLI und `openspider mcp` (OUT-275): `block` oder `allow`.
pub const PRIVATE_TARGETS_ENV: &str = "OPENSPIDER_PRIVATE_TARGETS";
/// Umgebungsvariable der Positivliste für das CLI (OUT-275): Einträge `host` oder `host:port`, kommagetrennt.
pub const ALLOW_PRIVATE_HOSTS_ENV: &str = "OPENSPIDER_ALLOW_PRIVATE_HOSTS";

impl PrivateTargets {
    /// Wert wie in Schalter, Umgebung und Manifest (`block`, `allow`).
    pub fn as_str(self) -> &'static str {
        match self {
            PrivateTargets::Allow => "allow",
            PrivateTargets::Block => "block",
        }
    }

    /// Liest einen Wert aus Schalter oder Umgebung. Gültig sind nur `block` und `allow` in genau dieser
    /// Schreibweise; alles andere (`Block`, `1`, `on`, leer …) ist `None` und für den Aufrufer ein Fehler, damit
    /// ein Schreibfehler den Schutz nie stillschweigend abschaltet (OUT-275).
    pub fn parse_exact(value: &str) -> Option<Self> {
        match value {
            "block" => Some(PrivateTargets::Block),
            "allow" => Some(PrivateTargets::Allow),
            _ => None,
        }
    }
}

/// Wie ein Abrufer geschützt ist; gemeldet über [`crate::Fetch::target_protection`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TargetProtection {
    /// Kein Zielschutz (normaler Abruf).
    #[default]
    Unprotected,
    /// Abruf über [`ProtectedFetcher`].
    Guarded {
        /// Modus der Schutzregel.
        private_targets: PrivateTargets,
        /// Eine nicht leere Positivliste gilt.
        exceptions: bool,
    },
}

impl TargetProtection {
    /// Ob private Ziele abgelehnt werden.
    pub fn blocks_private_targets(self) -> bool {
        matches!(
            self,
            TargetProtection::Guarded {
                private_targets: PrivateTargets::Block,
                ..
            }
        )
    }
}

/// Zusätzliche Vorprüfung einer Ziel-URL (Text der URL); ein Fehler lehnt das Ziel als
/// „Blocked (private target)“ ab.
pub type UrlPrecheck = Arc<dyn Fn(&str) -> Result<(), String> + Send + Sync + 'static>;

/// Schutzregel: Modus, Positivliste und optionale URL-Vorprüfung.
#[derive(Clone, Default)]
pub struct GuardRule {
    private_targets: PrivateTargets,
    allow_list: AllowList,
    precheck: Option<UrlPrecheck>,
}

impl std::fmt::Debug for GuardRule {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GuardRule")
            .field("private_targets", &self.private_targets)
            .field("allow_list", &self.allow_list.entries().len())
            .field("precheck", &self.precheck.is_some())
            .finish()
    }
}

impl GuardRule {
    /// Regel im Modus `private_targets`, ohne Positivliste und ohne Vorprüfung.
    pub fn new(private_targets: PrivateTargets) -> Self {
        GuardRule {
            private_targets,
            ..GuardRule::default()
        }
    }

    /// Setzt die Positivliste.
    pub fn with_allow_list(mut self, allow_list: AllowList) -> Self {
        self.allow_list = allow_list;
        self
    }

    /// Hängt eine URL-Vorprüfung ein; sie läuft vor jeder Namensauflösung (auch im Gateway).
    pub fn with_precheck(mut self, precheck: UrlPrecheck) -> Self {
        self.precheck = Some(precheck);
        self
    }

    /// Modus.
    pub fn private_targets(&self) -> PrivateTargets {
        self.private_targets
    }

    /// Positivliste.
    pub fn allow_list(&self) -> &AllowList {
        &self.allow_list
    }

    /// Meldung des Schutzes für die Engine.
    pub fn protection(&self) -> TargetProtection {
        TargetProtection::Guarded {
            private_targets: self.private_targets,
            exceptions: !self.allow_list.is_empty(),
        }
    }

    /// Ob `ip` für `host` auf `port` erreichbar ist (reine Funktion; ohne Testnetz).
    pub fn admits(&self, host: &str, port: u16, ip: IpAddr) -> bool {
        self.private_targets == PrivateTargets::Allow
            || classify(ip).admits(self.allow_list.allows(host, port))
    }
}

/// Ablehnung oder Fehlschlag vor dem Verbindungsaufbau.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Denial {
    /// Grund (`BlockedPrivateTarget` für den Zielschutz, sonst Fehler der Namensauflösung).
    pub reason: NoResponseReason,
    /// Einzelheit für das Protokoll.
    pub detail: String,
}

impl Denial {
    fn blocked(detail: String) -> Self {
        Denial {
            reason: NoResponseReason::BlockedPrivateTarget,
            detail,
        }
    }

    fn resolve(e: ResolveError) -> Self {
        Denial {
            reason: match e {
                ResolveError::Timeout { .. } => NoResponseReason::ConnectionTimeout,
                ResolveError::Failed { .. } => NoResponseReason::DnsLookupFailed,
            },
            detail: e.to_string(),
        }
    }
}

struct Cached {
    host: String,
    port: u16,
    explicit_port: bool,
    at: Duration,
    result: Result<Vec<SocketAddr>, Denial>,
}

/// Prüfung bei jeder Verbindung (OUT-275 „Prüfregel“, AGENT-020).
pub struct TargetGuard {
    rule: GuardRule,
    resolver: HostResolver,
    clock: Arc<dyn Clock>,
    test: Option<TestNetwork>,
    cache: Mutex<VecDeque<Cached>>,
}

impl std::fmt::Debug for TargetGuard {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TargetGuard")
            .field("rule", &self.rule)
            .field("test", &self.test.is_some())
            .finish_non_exhaustive()
    }
}

impl TargetGuard {
    /// Baut den Schutz. `resolve_rules` sind die Host-Auflösungen der Crawl-Konfiguration (CRAWL-123),
    /// `timeout` begrenzt die Systemauflösung, `clock` misst die Wiederverwendung geprüfter Antworten.
    ///
    /// # Errors
    /// Ungültige Auflösungsregel.
    pub fn new(
        rule: GuardRule,
        resolve_rules: &[String],
        timeout: Duration,
        clock: Arc<dyn Clock>,
    ) -> Result<Self, String> {
        Ok(TargetGuard {
            rule,
            resolver: HostResolver::new(resolve_rules, timeout)?,
            clock,
            test: None,
            cache: Mutex::default(),
        })
    }

    /// Testschnittstelle (OUT-275 „Testfixture“): eingespeiste Namensauflösung, Zähler der
    /// Verbindungsversuche und „Loopback gilt als öffentlich“. Nur über diesen Konstruktor erreichbar.
    pub fn with_test_network(mut self, test: TestNetwork) -> Self {
        self.test = Some(test);
        self
    }

    /// Die Schutzregel.
    pub fn rule(&self) -> &GuardRule {
        &self.rule
    }

    /// Meldung des Schutzes für die Engine.
    pub fn protection(&self) -> TargetProtection {
        self.rule.protection()
    }

    /// Angehängtes Testnetz.
    pub fn test_network(&self) -> Option<&TestNetwork> {
        self.test.as_ref()
    }

    /// Wird unmittelbar vor jedem Verbindungsaufbau gerufen (zählt im Testnetz).
    pub(crate) fn note_connection_attempt(&self) {
        if let Some(test) = &self.test {
            test.note_connection_attempt();
        }
    }

    /// Eingehängte Vorprüfung für den Text einer Ziel-URL.
    ///
    /// # Errors
    /// [`Denial`] mit `BlockedPrivateTarget` und der Meldung der Vorprüfung.
    pub fn precheck(&self, target: &str) -> Result<(), Denial> {
        match &self.rule.precheck {
            Some(check) => check(target).map_err(Denial::blocked),
            None => Ok(()),
        }
    }

    /// Vorprüfung und geprüfte Adressen für eine `http`/`https`-URL.
    ///
    /// # Errors
    /// [`Denial`]: Ziel abgelehnt oder Namensauflösung fehlgeschlagen.
    pub async fn approve_url(&self, url: &url::Url) -> Result<Vec<SocketAddr>, Denial> {
        self.precheck(url.as_str())?;
        let host = url.host_str().ok_or_else(|| Denial {
            reason: NoResponseReason::Malformed,
            detail: "Adresse ohne Host".into(),
        })?;
        let port = url.port_or_known_default().unwrap_or(80);
        self.approve(host, port, url.port().is_some()).await
    }

    /// Geprüfte Adressen für (`host`, `port`); `explicit_port` = der Port steht in der URL (er gewinnt dann
    /// gegen einen Port aus einer Host-Auflösung, CRAWL-123). Eine geprüfte Antwort wird höchstens
    /// [`ANSWER_TTL`] wiederverwendet; enthält sie auch nur eine gesperrte Adresse, ist sie als Ganzes
    /// gesperrt.
    ///
    /// # Errors
    /// [`Denial`]: Ziel abgelehnt oder Namensauflösung fehlgeschlagen.
    pub async fn approve(
        &self,
        host: &str,
        port: u16,
        explicit_port: bool,
    ) -> Result<Vec<SocketAddr>, Denial> {
        let host = host
            .trim_matches(['[', ']'])
            .trim_end_matches('.')
            .to_ascii_lowercase();
        let matches =
            |e: &Cached| e.host == host && e.port == port && e.explicit_port == explicit_port;
        {
            let now = self.clock.monotonic();
            let mut cache = self.cache.lock().unwrap_or_else(|p| p.into_inner());
            cache.retain(|e| now.saturating_sub(e.at) < ANSWER_TTL);
            if let Some(index) = cache.iter().position(matches) {
                let entry = cache.remove(index).expect("Index aus position");
                let result = entry.result.clone();
                cache.push_back(entry);
                return result;
            }
        }
        let result = self.resolve_and_check(&host, port, explicit_port).await;
        let now = self.clock.monotonic();
        let mut cache = self.cache.lock().unwrap_or_else(|p| p.into_inner());
        cache.retain(|e| !matches(e) && now.saturating_sub(e.at) < ANSWER_TTL);
        if cache.len() >= CACHE_CAPACITY {
            cache.pop_front();
        }
        cache.push_back(Cached {
            host,
            port,
            explicit_port,
            at: now,
            result: result.clone(),
        });
        result
    }

    async fn lookup(
        &self,
        host: &str,
        port: u16,
        explicit_port: bool,
    ) -> Result<Vec<SocketAddr>, Denial> {
        if let Ok(ip) = host.parse::<IpAddr>() {
            return Ok(vec![SocketAddr::new(ip, port)]);
        }
        if let Some(addresses) = self.resolver.lookup_override(host) {
            return Ok(addresses
                .into_iter()
                .map(|a| {
                    let p = if explicit_port || a.port() == 0 {
                        port
                    } else {
                        a.port()
                    };
                    SocketAddr::new(a.ip(), p)
                })
                .collect());
        }
        if crate::resolve::is_reserved_invalid(host) {
            return Err(Denial::resolve(ResolveError::Failed {
                host: host.to_string(),
                detail: "reservierte TLD .invalid (RFC 6761)".to_string(),
            }));
        }
        let found = if let Some(test) = &self.test {
            match test.resolve(host) {
                Some(Ok(ips)) => ips.into_iter().map(|ip| SocketAddr::new(ip, 0)).collect(),
                Some(Err(detail)) => {
                    return Err(Denial::resolve(ResolveError::Failed {
                        host: host.to_string(),
                        detail,
                    }))
                }
                None => {
                    return Err(Denial::resolve(ResolveError::Failed {
                        host: host.to_string(),
                        detail: "kein Eintrag im Testnetz".to_string(),
                    }))
                }
            }
        } else {
            crate::resolve::system_lookup(host.to_string(), self.resolver.timeout())
                .await
                .map_err(Denial::resolve)?
        };
        Ok(found
            .into_iter()
            .map(|a| SocketAddr::new(a.ip(), port))
            .collect())
    }

    async fn resolve_and_check(
        &self,
        host: &str,
        port: u16,
        explicit_port: bool,
    ) -> Result<Vec<SocketAddr>, Denial> {
        if self.rule.private_targets == PrivateTargets::Block
            && (host == "localhost" || host.ends_with(".localhost"))
        {
            // RFC 6761: `localhost` ist immer Loopback und lässt sich nicht listen (OUT-275); keine Auflösung.
            tracing::warn!(host = %host, reason = "localhost", "Blocked (private target)");
            return Err(Denial::blocked(format!(
                "Blocked (private target): {host} ist Loopback (localhost)"
            )));
        }
        let addresses = self.lookup(host, port, explicit_port).await?;
        if addresses.is_empty() {
            return Err(Denial::resolve(ResolveError::Failed {
                host: host.to_string(),
                detail: "keine Adresse".to_string(),
            }));
        }
        if self.rule.private_targets == PrivateTargets::Block {
            for address in &addresses {
                let ip = address.ip();
                let class = if self.test.as_ref().is_some_and(|t| t.is_public(ip)) {
                    AddressClass::Public
                } else {
                    classify(ip)
                };
                // Maßgeblich ist der Port, mit dem tatsächlich verbunden würde.
                let listed = self.rule.allow_list.allows(host, address.port());
                if !class.admits(listed) {
                    let why = match (class, listed) {
                        (AddressClass::Blocked, true) => {
                            "gesperrte Adresse, auch für gelistete Hostnamen"
                        }
                        (AddressClass::Blocked, false) => "gesperrte Adresse",
                        _ => "private Adresse, Hostname nicht in der Positivliste",
                    };
                    tracing::warn!(host = %host, address = %ip, reason = why, "Blocked (private target)");
                    return Err(Denial::blocked(format!(
                        "Blocked (private target): {host} löst auf {ip} auf ({why})"
                    )));
                }
            }
        }
        Ok(addresses)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // spec: OUT-275
    // Nur `block` und `allow` in genau dieser Schreibweise; jeder andere Wert ist für Schalter und Umgebung ein Fehler.
    #[test]
    fn private_targets_values_are_exact() {
        assert_eq!(
            PrivateTargets::parse_exact("block"),
            Some(PrivateTargets::Block)
        );
        assert_eq!(
            PrivateTargets::parse_exact("allow"),
            Some(PrivateTargets::Allow)
        );
        for wrong in [
            "Block", "BLOCK", "1", "on", "", " block", "block ", "blok", "true",
        ] {
            assert_eq!(PrivateTargets::parse_exact(wrong), None, "{wrong:?}");
        }
        for value in [PrivateTargets::Block, PrivateTargets::Allow] {
            assert_eq!(PrivateTargets::parse_exact(value.as_str()), Some(value));
        }
    }
}
