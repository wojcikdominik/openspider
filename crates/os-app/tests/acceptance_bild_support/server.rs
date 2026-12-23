//! Eigener kleiner Bildserver der unabhängigen Abnahme von AI-026 (nur std, eigene Threads): schreibt jede Anfrage mit
//! Host, Pfad und Kopfzeilen mit, zählt gleichzeitige Anfragen je Host und die geschriebenen Bytes des Körpers. Er dient
//! auch als HTTP-Proxy (absolute Adresse in der Anfragezeile). Jede Antwort schließt die Verbindung.
// acceptance: independent
#![allow(dead_code, clippy::disallowed_types, clippy::disallowed_methods)]

use std::collections::HashMap;
use std::io::{ErrorKind, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Eine angenommene Anfrage.
#[derive(Debug, Clone)]
pub struct Abruf {
    pub methode: String,
    /// Host ohne Port, klein geschrieben.
    pub host: String,
    pub pfad: String,
    pub kopf: Vec<(String, String)>,
    /// Die Anfragezeile nannte eine absolute Adresse (Proxy).
    pub ueber_proxy: bool,
    /// Geschriebene Bytes des Körpers (einschließlich der Bytes in den Socketpuffern).
    pub geschrieben: u64,
}

impl Abruf {
    pub fn kopfzeile(&self, name: &str) -> Option<&str> {
        self.kopf
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, w)| w.as_str())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Art {
    /// Körper mit `Content-Length`.
    Normal,
    /// Körper, danach Nullen bis insgesamt `bytes`, ohne `Content-Length` (Ende = Verbindungsende).
    OhneLaenge { bytes: u64 },
    /// Kündigt `laenge` Bytes an und schickt keines, bis der Client die Verbindung schließt.
    NurAngekuendigt { laenge: u64 },
    /// Antwortet nicht, bis der Client schließt oder die Route ersetzt wird; dann die neue Antwort.
    Haengt,
    /// Schließt die Verbindung ohne Antwort.
    Schliesst,
}

#[derive(Debug, Clone)]
pub struct Antwort {
    pub status: u16,
    pub kopf: Vec<(String, String)>,
    pub koerper: Vec<u8>,
    pub art: Art,
    pub verzoegerung: Duration,
}

impl Antwort {
    pub fn neu(status: u16, medientyp: &str, koerper: impl Into<Vec<u8>>) -> Self {
        Self {
            status,
            kopf: vec![("Content-Type".into(), medientyp.into())],
            koerper: koerper.into(),
            art: Art::Normal,
            verzoegerung: Duration::ZERO,
        }
    }
    pub fn png(koerper: Vec<u8>) -> Self {
        Self::neu(200, "image/png", koerper)
    }
    pub fn html(koerper: impl Into<String>) -> Self {
        Self::neu(200, "text/html; charset=utf-8", koerper.into())
    }
    pub fn text(koerper: &str) -> Self {
        Self::neu(200, "text/plain", koerper)
    }
    pub fn fehler(status: u16) -> Self {
        Self::neu(status, "text/plain", "Fehler")
    }
    pub fn weiter(ziel: &str) -> Self {
        Self::neu(302, "text/plain", "").mit("Location", ziel)
    }
    pub fn mit(mut self, name: &str, wert: &str) -> Self {
        self.kopf.push((name.into(), wert.into()));
        self
    }
    pub fn als(mut self, art: Art) -> Self {
        self.art = art;
        self
    }
    pub fn nach(mut self, dauer: Duration) -> Self {
        self.verzoegerung = dauer;
        self
    }
}

#[derive(Default)]
struct Zustand {
    routen: Mutex<HashMap<(String, String), Antwort>>,
    /// Pfadanfang → verlangte Kopfzeile `Authorization`.
    geschuetzt: Mutex<Vec<(String, String)>>,
    abrufe: Mutex<Vec<Abruf>>,
    /// Host → (jetzt, höchstens) gleichzeitig.
    zugleich: Mutex<HashMap<String, (usize, usize)>>,
    /// Vom Client geschlossene, unbeantwortete Verbindungen.
    abgebrochen: Mutex<Vec<String>>,
    ende: AtomicBool,
}

pub struct Bildserver {
    z: Arc<Zustand>,
    pub port: u16,
    adresse: std::net::SocketAddr,
}

impl Drop for Bildserver {
    fn drop(&mut self) {
        self.z.ende.store(true, Ordering::SeqCst);
        let _ = TcpStream::connect_timeout(&self.adresse, Duration::from_secs(1));
    }
}

impl Bildserver {
    pub fn start() -> Self {
        Self::start_an("127.0.0.1:0")
    }

    pub fn start_an(adresse: &str) -> Self {
        let l = TcpListener::bind(adresse).unwrap_or_else(|e| panic!("Bildserver {adresse}: {e}"));
        let adresse = l.local_addr().unwrap();
        let z = Arc::new(Zustand::default());
        let innen = z.clone();
        std::thread::spawn(move || {
            for s in l.incoming() {
                if innen.ende.load(Ordering::SeqCst) {
                    return;
                }
                let Ok(s) = s else { continue };
                let z = innen.clone();
                std::thread::spawn(move || {
                    let _ = bediene(s, &z);
                });
            }
        });
        Self {
            z,
            port: adresse.port(),
            adresse,
        }
    }

    /// Setzt bzw. ersetzt die Antwort für `http://<host><pfad>`; ohne Antwort gilt 404.
    pub fn setze(&self, host: &str, pfad: &str, antwort: Antwort) {
        self.z
            .routen
            .lock()
            .unwrap()
            .insert((host.into(), pfad.into()), antwort);
    }

    /// Verlangt für alle Pfade, die mit `anfang` beginnen, genau diese Anmeldung (sonst 401).
    pub fn schuetze(&self, anfang: &str, authorization: &str) {
        self.z
            .geschuetzt
            .lock()
            .unwrap()
            .push((anfang.into(), authorization.into()));
    }

    pub fn abrufe(&self) -> Vec<Abruf> {
        self.z.abrufe.lock().unwrap().clone()
    }

    pub fn abrufe_von(&self, host: &str, pfad: &str) -> Vec<Abruf> {
        let mut a = self.abrufe();
        a.retain(|a| a.host == host && a.pfad == pfad);
        a
    }

    pub fn zahl(&self, host: &str, pfad: &str) -> usize {
        self.abrufe_von(host, pfad).len()
    }

    pub fn zahl_host(&self, host: &str) -> usize {
        self.abrufe().iter().filter(|a| a.host == host).count()
    }

    /// Abrufe ohne `/robots.txt`.
    pub fn ohne_robots(&self) -> Vec<String> {
        self.abrufe()
            .into_iter()
            .filter(|a| a.pfad != "/robots.txt")
            .map(|a| format!("{} {}{}", a.methode, a.host, a.pfad))
            .collect()
    }

    pub fn hoechstens_zugleich(&self, host: &str) -> usize {
        self.z.zugleich.lock().unwrap().get(host).map_or(0, |v| v.1)
    }

    pub fn abgebrochen(&self) -> Vec<String> {
        self.z.abgebrochen.lock().unwrap().clone()
    }

    /// Beginnt ein neues Protokoll (nach dem Crawl, vor dem KI-Lauf).
    pub fn neu_protokollieren(&self) {
        self.z.abrufe.lock().unwrap().clear();
        self.z.abgebrochen.lock().unwrap().clear();
        for v in self.z.zugleich.lock().unwrap().values_mut() {
            v.1 = v.0;
        }
    }
}

/// Hat der Client die Verbindung geschlossen? Wartet höchstens 25 ms.
fn geschlossen(s: &mut TcpStream) -> bool {
    let _ = s.set_read_timeout(Some(Duration::from_millis(25)));
    let mut b = [0u8; 64];
    match s.read(&mut b) {
        Ok(n) => n == 0,
        Err(e) => !matches!(
            e.kind(),
            ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted
        ),
    }
}

/// Zählt eine Anfrage je Host als laufend, bis die Antwort fertig ist.
struct Laeuft<'a>(&'a Zustand, String);
impl Drop for Laeuft<'_> {
    fn drop(&mut self) {
        if let Some(v) = self.0.zugleich.lock().unwrap().get_mut(&self.1) {
            v.0 -= 1;
        }
    }
}

fn bediene(mut s: TcpStream, z: &Zustand) -> std::io::Result<()> {
    s.set_read_timeout(Some(Duration::from_secs(30)))?;
    s.set_write_timeout(Some(Duration::from_secs(30)))?;
    let (mut roh, mut b) = (Vec::new(), [0u8; 4096]);
    while !roh.windows(4).any(|w| w == b"\r\n\r\n") {
        let n = s.read(&mut b)?;
        if n == 0 || roh.len() > 65_536 {
            return Ok(());
        }
        roh.extend(&b[..n]);
    }
    let text = String::from_utf8_lossy(&roh).into_owned();
    let mut zeilen = text.split("\r\n");
    let mut erste = zeilen.next().unwrap_or_default().split(' ');
    let methode = erste.next().unwrap_or_default().to_string();
    let ziel = erste.next().unwrap_or_default().to_string();
    let kopf: Vec<(String, String)> = zeilen
        .take_while(|l| !l.is_empty())
        .filter_map(|l| l.split_once(':'))
        .map(|(n, w)| (n.trim().to_string(), w.trim().to_string()))
        .collect();
    let host_kopf = kopf
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case("host"))
        .map(|(_, w)| w.clone())
        .unwrap_or_default();
    let (host, pfad, ueber_proxy) = match ziel.strip_prefix("http://") {
        Some(rest) => {
            let i = rest.find('/').unwrap_or(rest.len());
            let pfad = if i == rest.len() { "/" } else { &rest[i..] };
            (rest[..i].to_string(), pfad.to_string(), true)
        }
        None => (host_kopf, ziel, false),
    };
    let host = match host.rsplit_once(':') {
        Some((h, p)) if p.bytes().all(|c| c.is_ascii_digit()) => h.to_string(),
        _ => host,
    }
    .to_ascii_lowercase();
    let nr = {
        let mut a = z.abrufe.lock().unwrap();
        a.push(Abruf {
            methode: methode.clone(),
            host: host.clone(),
            pfad: pfad.clone(),
            kopf: kopf.clone(),
            ueber_proxy,
            geschrieben: 0,
        });
        a.len() - 1
    };
    {
        let mut g = z.zugleich.lock().unwrap();
        let v = g.entry(host.clone()).or_default();
        v.0 += 1;
        v.1 = v.1.max(v.0);
    }
    let _laeuft = Laeuft(z, host.clone());
    let verlangt = z
        .geschuetzt
        .lock()
        .unwrap()
        .iter()
        .find(|(anfang, _)| pfad.starts_with(anfang))
        .map(|(_, a)| a.clone());
    let hat = kopf
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case("authorization"))
        .map(|(_, w)| w.clone());
    let mut antwort;
    loop {
        antwort = if verlangt.is_some() && hat != verlangt {
            Antwort::fehler(401).mit("WWW-Authenticate", "Basic realm=\"Abnahme\"")
        } else {
            z.routen
                .lock()
                .unwrap()
                .get(&(host.clone(), pfad.clone()))
                .cloned()
                .unwrap_or_else(|| Antwort::fehler(404))
        };
        if antwort.art != Art::Haengt {
            break;
        }
        if z.ende.load(Ordering::SeqCst) || geschlossen(&mut s) {
            z.abgebrochen.lock().unwrap().push(pfad);
            return Ok(());
        }
    }
    if !antwort.verzoegerung.is_zero() {
        std::thread::sleep(antwort.verzoegerung);
    }
    if antwort.art == Art::Schliesst {
        return s.shutdown(std::net::Shutdown::Both);
    }
    let laenge = match antwort.art {
        Art::Normal => Some(antwort.koerper.len() as u64),
        Art::NurAngekuendigt { laenge } => Some(laenge),
        _ => None,
    };
    let mut k = format!(
        "HTTP/1.1 {} Abnahme\r\nConnection: close\r\n",
        antwort.status
    );
    for (n, w) in &antwort.kopf {
        k.push_str(&format!("{n}: {w}\r\n"));
    }
    if let Some(n) = laenge {
        k.push_str(&format!("Content-Length: {n}\r\n"));
    }
    k.push_str("\r\n");
    s.write_all(k.as_bytes())?;
    if methode == "HEAD" {
        return s.shutdown(std::net::Shutdown::Write);
    }
    if let Art::NurAngekuendigt { .. } = antwort.art {
        loop {
            if z.ende.load(Ordering::SeqCst) || geschlossen(&mut s) {
                return Ok(());
            }
        }
    }
    let gesamt = match antwort.art {
        Art::OhneLaenge { bytes } => bytes.max(antwort.koerper.len() as u64),
        _ => antwort.koerper.len() as u64,
    };
    let nullen = [0u8; 16_384];
    let mut fertig = 0u64;
    while fertig < gesamt {
        let i = usize::try_from(fertig).unwrap_or(usize::MAX);
        let block = match antwort.koerper.get(i..) {
            Some(rest) if !rest.is_empty() => &rest[..rest.len().min(16_384)],
            _ => &nullen[..usize::try_from((gesamt - fertig).min(16_384)).unwrap()],
        };
        s.write_all(block)?;
        fertig += block.len() as u64;
        if let Some(a) = z.abrufe.lock().unwrap().get_mut(nr) {
            a.geschrieben = fertig;
        }
    }
    let _ = s.flush();
    let _ = s.shutdown(std::net::Shutdown::Write);
    // Den Client lesen lassen, bevor der Socket verschwindet (sonst RST bei ungelesenen Daten).
    let _ = s.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = s.read(&mut b);
    Ok(())
}
