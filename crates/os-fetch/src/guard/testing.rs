//! Testschnittstelle für Namensauflösung und Verbindungsaufbau (OUT-275 „Testfixture“).
//!
//! Nur über die Rust-API erreichbar: ein [`TestNetwork`] wird ausschließlich per Konstruktor an einen
//! Schutz gehängt ([`super::TargetGuard::with_test_network`],
//! [`super::ProtectedFetcher::with_test_network`]). Es gibt keinen Weg über CLI, Umgebung oder
//! Konfigurationsdatei.
//!
//! * **Einspeisbare Auflösung:** [`TestNetwork::answer`] legt für einen Hostnamen die nächste Antwort ab;
//!   mehrere Aufrufe bilden eine Folge (wechselnde Antworten), die letzte Antwort gilt danach weiter.
//!   [`TestNetwork::fail`] legt einen Fehlschlag ab. Ein Hostname ohne Eintrag ist mit angehängtem
//!   Testnetz nicht auflösbar („DNS Lookup Failed“), damit kein Test die Systemauflösung erreicht.
//!   Regeln aus `network.resolve` (CRAWL-123) und die reservierte TLD `.invalid` gehen wie sonst vor.
//! * **Simulierte Uhr:** Die Wiederverwendung einer geprüften Antwort (höchstens 2 s) misst über die `Clock`
//!   der Abrufkonfiguration (`FetchConfig::clock`, z. B. `os_model::ManualClock`).
//! * **Zähler der Verbindungsversuche:** [`TestNetwork::connection_attempts`] steigt unmittelbar vor jedem
//!   Verbindungsaufbau des geschützten Abrufs und des Gateways.
//! * **„Gilt als öffentlich“:** [`TestNetwork::treat_as_public`] stuft eine Loopback-Adresse im Test als
//!   öffentlich ein. Andere Adressen lassen sich so nicht freigeben.

use std::collections::{HashMap, VecDeque};
use std::net::IpAddr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

/// Antwort der eingespeisten Namensauflösung.
pub(crate) type TestAnswer = Result<Vec<IpAddr>, String>;

#[derive(Default)]
struct Inner {
    answers: Mutex<HashMap<String, VecDeque<TestAnswer>>>,
    public: Mutex<Vec<IpAddr>>,
    lookups: AtomicUsize,
    connections: AtomicUsize,
}

/// Testnetz des Zielschutzes; Klone teilen Antworten und Zähler.
#[derive(Clone, Default)]
pub struct TestNetwork {
    inner: Arc<Inner>,
}

impl std::fmt::Debug for TestNetwork {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TestNetwork")
            .field("lookups", &self.lookups())
            .field("connection_attempts", &self.connection_attempts())
            .finish_non_exhaustive()
    }
}

fn key(host: &str) -> String {
    host.trim_matches(['[', ']'])
        .trim_end_matches('.')
        .to_ascii_lowercase()
}

impl TestNetwork {
    /// Leeres Testnetz: keine Antworten, Zähler 0.
    pub fn new() -> Self {
        Self::default()
    }

    /// Legt die nächste Antwort der Namensauflösung für `host` ab (Folge in Aufrufreihenfolge; die letzte
    /// Antwort gilt weiter, bis eine neue abgelegt wird).
    pub fn answer(&self, host: &str, addresses: impl IntoIterator<Item = IpAddr>) -> &Self {
        self.push(host, Ok(addresses.into_iter().collect()))
    }

    /// Legt als nächste Antwort für `host` einen Fehlschlag der Namensauflösung ab.
    pub fn fail(&self, host: &str, detail: &str) -> &Self {
        self.push(host, Err(detail.to_string()))
    }

    fn push(&self, host: &str, answer: TestAnswer) -> &Self {
        self.inner
            .answers
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .entry(key(host))
            .or_default()
            .push_back(answer);
        self
    }

    /// Stuft die Loopback-Adresse `ip` im Test als öffentlich ein.
    ///
    /// # Panics
    /// Wenn `ip` keine Loopback-Adresse ist (`127.0.0.0/8`, `::1`): Nur Fixture-Server auf Loopback dürfen
    /// so erreichbar werden.
    pub fn treat_as_public(&self, ip: IpAddr) -> &Self {
        assert!(
            ip.is_loopback(),
            "TestNetwork::treat_as_public: {ip} ist keine Loopback-Adresse"
        );
        let mut public = self.inner.public.lock().unwrap_or_else(|p| p.into_inner());
        if !public.contains(&ip) {
            public.push(ip);
        }
        self
    }

    /// Zahl der Verbindungsversuche (geschützter Abruf und Gateway).
    pub fn connection_attempts(&self) -> usize {
        self.inner.connections.load(Ordering::SeqCst)
    }

    /// Zahl der Anfragen an die eingespeiste Namensauflösung (auch für Hostnamen ohne Eintrag).
    pub fn lookups(&self) -> usize {
        self.inner.lookups.load(Ordering::SeqCst)
    }

    pub(crate) fn note_connection_attempt(&self) {
        self.inner.connections.fetch_add(1, Ordering::SeqCst);
    }

    pub(crate) fn is_public(&self, ip: IpAddr) -> bool {
        self.inner
            .public
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .contains(&ip)
    }

    /// Nächste Antwort für `host`; `None`, wenn keine abgelegt ist.
    pub(crate) fn resolve(&self, host: &str) -> Option<TestAnswer> {
        self.inner.lookups.fetch_add(1, Ordering::SeqCst);
        let mut answers = self.inner.answers.lock().unwrap_or_else(|p| p.into_inner());
        let queue = answers.get_mut(&key(host))?;
        if queue.len() > 1 {
            queue.pop_front()
        } else {
            queue.front().cloned()
        }
    }
}
