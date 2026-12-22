//! Netzregel der eigenen Endpunkte (04 INTEG-161 (5), 08 AI-019): `http` nur zu Loopback und privaten Netzen, geprüft bei
//! jeder Verbindung nach der Namensauflösung. Enthält die Antwort auch nur eine unzulässige Adresse, wird nichts
//! gesendet; verbunden wird nur mit den geprüften Adressen.
use std::net::{IpAddr, SocketAddr, ToSocketAddrs};
use std::sync::Arc;

use reqwest::Url;

use crate::limits::{AttemptFailure, TransportCause};
use crate::provider::ProviderError;

/// Namensauflösung (blockierend; in Tests ersetzbar, nie gegen echte Hosts).
pub trait HostResolver: Send + Sync {
    fn resolve(&self, host: &str) -> std::io::Result<Vec<IpAddr>>;
}

/// Auflösung des Betriebssystems.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemResolver;

impl HostResolver for SystemResolver {
    fn resolve(&self, host: &str) -> std::io::Result<Vec<IpAddr>> {
        Ok((host, 0u16).to_socket_addrs()?.map(|a| a.ip()).collect())
    }
}

/// Welche Adressen zulässig sind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reach {
    /// `https`: jede.
    Anywhere,
    /// `http`: Loopback und private Netze.
    LocalNetwork,
    /// „Nur lokal“: Loopback.
    Loopback,
}

/// Meldung zu einer unzulässigen Adresse.
pub const NOT_LOCAL_MESSAGE: &str =
    "http nur zu Loopback oder privaten Netzen; der Name zeigt auf eine andere Adresse";

/// `::ffff:a.b.c.d` zählt wie `a.b.c.d`.
fn canonical(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V6(v6) => v6.to_ipv4_mapped().map_or(ip, IpAddr::V4),
        v4 => v4,
    }
}

/// Loopback (`127.0.0.0/8`, `::1`).
pub fn is_loopback(ip: IpAddr) -> bool {
    canonical(ip).is_loopback()
}

/// Loopback oder privates Netz (`10/8`, `172.16/12`, `192.168/16`, `fc00::/7`). `100.64/10` und Link-Local gehören nicht
/// dazu.
pub fn is_local_network(ip: IpAddr) -> bool {
    is_loopback(ip)
        || match canonical(ip) {
            IpAddr::V4(v4) => v4.is_private(),
            IpAddr::V6(v6) => v6.segments()[0] & 0xfe00 == 0xfc00,
        }
}

impl Reach {
    fn allows(self, ip: IpAddr) -> bool {
        match self {
            Self::Anywhere => true,
            Self::LocalNetwork => is_local_network(ip),
            Self::Loopback => is_loopback(ip),
        }
    }
}

/// IP-Adresse im Host der URL (ohne Namensauflösung).
fn literal(url: &Url) -> Option<IpAddr> {
    url.host_str()?
        .trim_start_matches('[')
        .trim_end_matches(']')
        .parse()
        .ok()
}

/// Zeigt die Adresse ohne Namensauflösung erkennbar auf diesen Rechner (`localhost`, `*.localhost`, Loopback-IP)?
/// Grundlage der Vorgaben (kostenlos, eine gleichzeitige Anfrage, Region `local`); beim Senden zählt die Auflösung.
pub fn names_loopback(url: &Url) -> bool {
    match literal(url) {
        Some(ip) => is_loopback(ip),
        None => url
            .host_str()
            .is_some_and(|h| h == "localhost" || h.ends_with(".localhost")),
    }
}

/// Löst der Host der URL ausschließlich auf Loopback auf (blockierend)?
pub fn resolves_to_loopback(url: &str, resolver: &dyn HostResolver) -> bool {
    let Ok(url) = Url::parse(url) else {
        return false;
    };
    if let Some(ip) = literal(&url) {
        return is_loopback(ip);
    }
    url.host_str()
        .and_then(|h| resolver.resolve(h).ok())
        .is_some_and(|ips| !ips.is_empty() && ips.into_iter().all(is_loopback))
}

/// Netzregel eines Endpunkts: prüft vor jedem Senden und löst für den HTTP-Client auf.
#[derive(Clone)]
pub struct NetGuard {
    resolver: Arc<dyn HostResolver>,
    reach: Reach,
}

impl std::fmt::Debug for NetGuard {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("NetGuard").field(&self.reach).finish()
    }
}

impl NetGuard {
    /// Regel für `url`; mit `local_only` nur Loopback, gleich welches Schema.
    pub fn for_url(url: &Url, local_only: bool, resolver: Arc<dyn HostResolver>) -> Self {
        let reach = match (local_only, url.scheme()) {
            (true, _) => Reach::Loopback,
            (false, "https") => Reach::Anywhere,
            _ => Reach::LocalNetwork,
        };
        Self { resolver, reach }
    }

    pub fn reach(&self) -> Reach {
        self.reach
    }

    /// HTTP-Client, der nur mit zulässigen Adressen verbindet.
    pub fn client(&self) -> reqwest::Client {
        crate::http::client_with_resolver(Arc::new(self.clone()))
    }

    fn blocked(&self) -> AttemptFailure {
        match self.reach {
            // „Nur lokal“: `Skipped (policy)`.
            Reach::Loopback => AttemptFailure::from(ProviderError::Policy),
            _ => AttemptFailure::transport(TransportCause::Connect, NOT_LOCAL_MESSAGE),
        }
    }

    /// Prüfung vor dem Senden. IP-Adressen erreichen den Namensauflöser des Clients nicht und werden nur hier geprüft.
    pub async fn check(&self, url: &Url) -> Result<(), AttemptFailure> {
        if self.reach == Reach::Anywhere {
            return Ok(());
        }
        let addresses = match literal(url) {
            Some(ip) => vec![ip],
            None => {
                let host = url.host_str().unwrap_or_default().to_string();
                lookup(self.resolver.clone(), host)
                    .await
                    .map_err(|e| AttemptFailure::transport(TransportCause::Dns, e.to_string()))?
            }
        };
        if !addresses.is_empty() && addresses.into_iter().all(|ip| self.reach.allows(ip)) {
            Ok(())
        } else {
            Err(self.blocked())
        }
    }
}

async fn lookup(resolver: Arc<dyn HostResolver>, host: String) -> std::io::Result<Vec<IpAddr>> {
    tokio::task::spawn_blocking(move || resolver.resolve(&host))
        .await
        .map_err(std::io::Error::other)?
}

impl reqwest::dns::Resolve for NetGuard {
    fn resolve(&self, name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        let guard = self.clone();
        Box::pin(async move {
            let addresses = lookup(guard.resolver.clone(), name.as_str().to_string()).await?;
            if !addresses.iter().all(|ip| guard.reach.allows(*ip)) {
                return Err(NOT_LOCAL_MESSAGE.into());
            }
            let list: Vec<SocketAddr> = addresses
                .into_iter()
                .map(|ip| SocketAddr::new(ip, 0))
                .collect();
            Ok(Box::new(list.into_iter()) as reqwest::dns::Addrs)
        })
    }
}
