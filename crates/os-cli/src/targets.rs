//! Zielschutz für CLI-Crawls (OUT-275): Schalter und Umgebung, Positivliste, Prüfungen vor dem Crawl.
//!
//! Der Schutz selbst ist [`os_fetch::guard`]; hier entsteht nur seine Regel aus dem einzelnen Aufruf:
//!
//! * `--private-targets block|allow` und `OPENSPIDER_PRIVATE_TARGETS` – verlangt eine Quelle `block`, gilt `block`.
//!   Ein anderer Wert der Variable (auch leer) ist ein Aufruffehler (Exit-Code 2).
//! * `--allow-private-host` (mehrfach) und `OPENSPIDER_ALLOW_PRIVATE_HOSTS` (kommagetrennt) – vereinigt.
//! * Mit `block` vor dem Crawl: keine Host-Auflösung mit Port, keine eigenen Header `Host`/`X-Forwarded-Host`, kein
//!   wirksamer Proxy (Exit-Code 2).
//!
//! Die Umgebung wird beim Aufbau des Crawl-Plans gelesen, damit sie auch für geplante Läufe gilt (`--run-task`,
//! Nutzerentscheidung 14.12.2026 Punkt 6). Für Tests ist sie über [`TargetEnv::from_pairs`] einspeisbar, ohne die
//! Prozessumgebung zu ändern. Zielschutz und Positivliste sind kein Teil der Crawl-Konfiguration: Kein Schlüssel in
//! `.osconfig` oder `--set` erreicht sie.

use std::collections::BTreeMap;
use std::ffi::OsString;

use os_fetch::guard::{
    AllowEntry, AllowList, GuardRule, PrivateTargets, ALLOW_PRIVATE_HOSTS_ENV, PRIVATE_TARGETS_ENV,
};
use os_model::CrawlConfig;

use crate::args::RunArgs;
use crate::exit::CliError;
use crate::reporter::Reporter;

/// Umgebungsvariablen eines Proxys, die ein Abruf im Modus „System“ benutzt (OUT-275 „Proxy“).
pub const PROXY_VARIABLES: [&str; 6] = [
    "HTTP_PROXY",
    "http_proxy",
    "HTTPS_PROXY",
    "https_proxy",
    "ALL_PROXY",
    "all_proxy",
];

/// Request-Header, die mit `block` vor dem Crawl abgelehnt werden (OUT-275, CRAWL-115).
const FORBIDDEN_HEADERS: [&str; 2] = ["host", "x-forwarded-host"];

/// Die für den Zielschutz gelesene Umgebung: Variablen des Schutzes und der Proxys sowie der Proxy der
/// Systemeinstellung.
#[derive(Clone)]
pub struct TargetEnv {
    vars: BTreeMap<String, OsString>,
    platform_proxy: fn() -> Option<String>,
}

impl std::fmt::Debug for TargetEnv {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Werte (Proxy-Adressen mit Zugangsdaten) gehören nicht in Debug-Ausgaben.
        f.debug_struct("TargetEnv")
            .field("vars", &self.vars.keys().collect::<Vec<_>>())
            .finish_non_exhaustive()
    }
}

fn no_platform_proxy() -> Option<String> {
    None
}

impl TargetEnv {
    fn names() -> impl Iterator<Item = &'static str> {
        [PRIVATE_TARGETS_ENV, ALLOW_PRIVATE_HOSTS_ENV]
            .into_iter()
            .chain(PROXY_VARIABLES)
    }

    /// Die Umgebung des Prozesses; der Proxy der Systemeinstellung wird erst bei Bedarf gelesen.
    pub fn process() -> Self {
        TargetEnv {
            vars: Self::names()
                .filter_map(|name| std::env::var_os(name).map(|value| (name.to_string(), value)))
                .collect(),
            platform_proxy: os_fetch::net::platform_proxy,
        }
    }

    /// Eingespeiste Umgebung (Tests): nur die genannten Variablen, kein Proxy aus der Systemeinstellung.
    pub fn from_pairs<K: AsRef<str>, V: Into<OsString>>(
        pairs: impl IntoIterator<Item = (K, V)>,
    ) -> Self {
        TargetEnv {
            vars: pairs
                .into_iter()
                .map(|(k, v)| (k.as_ref().to_string(), v.into()))
                .collect(),
            platform_proxy: no_platform_proxy,
        }
    }

    /// Setzt den Proxy der Systemeinstellung (Tests).
    pub fn with_platform_proxy(mut self, proxy: fn() -> Option<String>) -> Self {
        self.platform_proxy = proxy;
        self
    }

    fn get(&self, name: &str) -> Option<&OsString> {
        self.vars.get(name)
    }
}

/// Der Zielschutz eines Aufrufs.
#[derive(Debug, Clone, Default)]
pub struct Protection {
    /// Modus (Standard `allow`).
    pub mode: PrivateTargets,
    /// Positivliste aus Schalter und Umgebung (vereinigt).
    pub allow_list: AllowList,
}

impl Protection {
    /// Ob private Ziele abgelehnt werden.
    pub fn blocks(&self) -> bool {
        self.mode == PrivateTargets::Block
    }

    /// Die Schutzregel für den geschützten Abruf und das Gateway des Browsers.
    pub fn rule(&self) -> GuardRule {
        GuardRule::new(self.mode).with_allow_list(self.allow_list.clone())
    }
}

/// Liest Modus und Positivliste aus Schalter und Umgebung (OUT-275, Klärung 4). Hinweise gehen nach stderr.
///
/// # Errors
/// Aufruffehler (Exit-Code 2): ungültiger Wert von `OPENSPIDER_PRIVATE_TARGETS`, ungültiger Eintrag der
/// Positivliste (die Meldung nennt den Eintrag).
pub fn from_invocation(
    args: &RunArgs,
    env: &TargetEnv,
    rep: &Reporter,
) -> Result<Protection, CliError> {
    let flag = match args.private_targets.as_deref() {
        None => None,
        Some(value) => Some(PrivateTargets::parse_exact(value).ok_or_else(|| {
            CliError::usage(format!(
                "--private-targets {value:?} ist ungültig – erlaubt sind block und allow"
            ))
        })?),
    };
    let from_env = match env.get(PRIVATE_TARGETS_ENV) {
        None => None,
        Some(raw) => Some(
            raw.to_str()
                .and_then(PrivateTargets::parse_exact)
                .ok_or_else(|| {
                    CliError::usage(format!(
                        "{PRIVATE_TARGETS_ENV}={:?} ist ungültig – erlaubt sind nur block und allow \
                         (ein falscher Wert schaltet den Zielschutz nicht ab)",
                        raw.to_string_lossy()
                    ))
                })?,
        ),
    };
    let mode = if flag == Some(PrivateTargets::Block) || from_env == Some(PrivateTargets::Block) {
        PrivateTargets::Block
    } else {
        PrivateTargets::Allow
    };
    match (flag, from_env) {
        (Some(PrivateTargets::Allow), Some(PrivateTargets::Block)) => rep.info(format!(
            "Hinweis: --private-targets allow wird nicht beachtet, weil {PRIVATE_TARGETS_ENV}=block gesetzt ist \
             (die strengere Angabe gilt); abschalten lässt sich der Zielschutz nur mit \
             {PRIVATE_TARGETS_ENV}=allow"
        )),
        (Some(PrivateTargets::Block), Some(PrivateTargets::Allow)) => rep.info(format!(
            "Hinweis: --private-targets block gilt trotz {PRIVATE_TARGETS_ENV}=allow (die strengere Angabe gilt)"
        )),
        _ => {}
    }

    let mut allow_list = AllowList::new();
    for entry in &args.allow_private_host {
        allow_list.push(
            AllowEntry::parse(entry)
                .map_err(|e| CliError::usage(format!("--allow-private-host: {e}")))?,
        );
    }
    if let Some(raw) = env.get(ALLOW_PRIVATE_HOSTS_ENV) {
        let text = raw.to_str().ok_or_else(|| {
            CliError::usage(format!(
                "{ALLOW_PRIVATE_HOSTS_ENV}: kein gültiger Text (UTF-8 erwartet)"
            ))
        })?;
        // Gesetzt und leer heißt „keine Einträge“; ein leeres Element (`a,,b`) ist ein Fehler (Klärung 4).
        if !text.is_empty() {
            for entry in text.split(',') {
                allow_list.push(
                    AllowEntry::parse(entry)
                        .map_err(|e| CliError::usage(format!("{ALLOW_PRIVATE_HOSTS_ENV}: {e}")))?,
                );
            }
        }
    }
    if mode == PrivateTargets::Allow && !allow_list.is_empty() {
        rep.info(
            "Hinweis: Die Positivliste (--allow-private-host, OPENSPIDER_ALLOW_PRIVATE_HOSTS) wirkt nur mit \
             --private-targets block",
        );
    }
    Ok(Protection { mode, allow_list })
}

/// Prüfungen vor einem Crawl mit `block` (OUT-275 „Umwege über die Konfiguration“, „Proxy“; Klärungen 5, 6, 9).
/// Ohne `block` prüft sie nichts.
///
/// # Errors
/// Aufruffehler (Exit-Code 2): Host-Auflösung mit Port, eigener Header `Host`/`X-Forwarded-Host`, wirksamer
/// Proxy.
pub fn check_before_crawl(
    protection: &Protection,
    cfg: &CrawlConfig,
    env: &TargetEnv,
) -> Result<(), CliError> {
    if !protection.blocks() {
        return Ok(());
    }
    for rule in &cfg.network.resolve {
        let parsed = os_fetch::resolve::ResolveRule::parse(rule).map_err(CliError::usage)?;
        if parsed.port.is_some() {
            return Err(CliError::usage(format!(
                "Zielschutz (--private-targets block): Die Host-Auflösung '{rule}' legt einen Port fest; mit \
                 Zielschutz sind nur Auflösungen ohne Port erlaubt (host=ip)"
            )));
        }
    }
    for header in &cfg.http.headers {
        let name = header.name.trim();
        if FORBIDDEN_HEADERS
            .iter()
            .any(|forbidden| name.eq_ignore_ascii_case(forbidden))
        {
            return Err(CliError::usage(format!(
                "Zielschutz (--private-targets block): Der eigene Request-Header '{name}' ist mit Zielschutz \
                 nicht erlaubt"
            )));
        }
    }
    if let Some(source) = effective_proxy(env) {
        return Err(CliError::usage(format!(
            "Zielschutz (--private-targets block) und Proxy schließen sich aus: {source}. Über einen Proxy \
             löst der Proxy die Namen auf, und OpenSpider kann die Adressen nicht prüfen. Den Proxy für \
             diesen Aufruf entfernen oder ohne Zielschutz crawlen"
        )));
    }
    Ok(())
}

/// Fortsetzen eines Crawls (OUT-275, Klärung 7): Stand jeder bisherige Lauf unter Zielschutz (`private_targets =
/// block` in der Datei), setzt das CLI ihn nur mit `block` fort. Die Positivliste gilt aus dem aktuellen Aufruf, die
/// Prüfungen von [`check_before_crawl`] (Proxy-Regel) gelten wie beim Start. Eine Datei, die sich nicht lesen lässt oder
/// eine ältere Schemaversion hat (sie kennt den Schutz nicht), lehnt diese Prüfung nicht ab; das übernimmt die übliche
/// Prüfung des Fortsetzens.
///
/// # Errors
/// Aufruffehler (Exit-Code 2) vor jedem Request, wenn der Crawl mit `block` begonnen wurde und dieser Aufruf `allow` hat.
pub fn check_resume(protection: &Protection, path: &std::path::Path) -> Result<(), CliError> {
    if protection.blocks() {
        return Ok(());
    }
    let protected = os_store::CrawlFile::open(path, os_store::OpenMode::ReadOnly)
        .and_then(|file| file.started_protected())
        .unwrap_or(false);
    if protected {
        return Err(CliError::usage(format!(
            "Der Crawl wurde mit Zielschutz begonnen (--private-targets block) und lässt sich nur mit Zielschutz \
             fortsetzen: --private-targets block angeben oder {PRIVATE_TARGETS_ENV}=block setzen"
        )));
    }
    Ok(())
}

/// Die Quelle eines Proxys, den ein CLI-Crawl ohne Zielschutz benutzen würde, oder `None`.
///
/// Ein CLI-Crawl nutzt die Netzeinstellungen im Modus „System“ (ein in den Einstellungen manuell eingetragener
/// Proxy wird vom CLI nicht ausgewertet, Klärung 9): wirksam sind eine gesetzte, nicht leere Variable
/// `HTTP_PROXY`, `HTTPS_PROXY` oder `ALL_PROXY` (auch kleingeschrieben; `NO_PROXY` ändert nichts) und ein Proxy
/// der Systemeinstellung (macOS, Windows). Der Wert wird nicht genannt (er kann Zugangsdaten enthalten).
pub fn effective_proxy(env: &TargetEnv) -> Option<String> {
    for name in PROXY_VARIABLES {
        if env
            .get(name)
            .is_some_and(|value| !value.to_string_lossy().trim().is_empty())
        {
            return Some(format!("die Umgebungsvariable {name} ist gesetzt"));
        }
    }
    (env.platform_proxy)().map(|_| "in der Systemeinstellung ist ein Proxy eingetragen".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rep() -> std::sync::Arc<Reporter> {
        Reporter::new(false)
    }

    fn args(list: &[&str]) -> RunArgs {
        use clap::Parser;
        let mut full = vec!["openspider"];
        full.extend_from_slice(list);
        crate::args::Cli::try_parse_from(full).unwrap().run
    }

    fn env(pairs: &[(&str, &str)]) -> TargetEnv {
        TargetEnv::from_pairs(pairs.iter().map(|(k, v)| (*k, *v)))
    }

    // spec: OUT-275
    // Ohne Schalter und Variable: `allow`, keine Positivliste.
    #[test]
    fn default_is_allow_without_exceptions() {
        let p = from_invocation(&args(&[]), &env(&[]), &rep()).unwrap();
        assert_eq!(p.mode, PrivateTargets::Allow);
        assert!(p.allow_list.is_empty());
        assert!(!p.blocks());
    }

    // spec: OUT-275
    // Die strengere Quelle gewinnt; jede der beiden Quellen kann `block` verlangen.
    #[test]
    fn the_stricter_source_wins() {
        let cases = [
            (Some("block"), None, PrivateTargets::Block),
            (Some("allow"), None, PrivateTargets::Allow),
            (None, Some("block"), PrivateTargets::Block),
            (None, Some("allow"), PrivateTargets::Allow),
            (Some("allow"), Some("block"), PrivateTargets::Block),
            (Some("block"), Some("allow"), PrivateTargets::Block),
            (Some("allow"), Some("allow"), PrivateTargets::Allow),
        ];
        for (flag, var, expected) in cases {
            let mut argv = Vec::new();
            if let Some(flag) = flag {
                argv.extend(["--private-targets", flag]);
            }
            let pairs: Vec<(&str, &str)> = var
                .map(|v| vec![("OPENSPIDER_PRIVATE_TARGETS", v)])
                .unwrap_or_default();
            let p = from_invocation(&args(&argv), &env(&pairs), &rep()).unwrap();
            assert_eq!(p.mode, expected, "{flag:?} {var:?}");
        }
    }

    // spec: OUT-275
    // Klärung 4: jeder andere Wert der Variable ist ein Aufruffehler, auch leer.
    #[test]
    fn invalid_environment_values_are_usage_errors() {
        for wrong in ["Block", "1", "on", "", "BLOCK", "blok", " block"] {
            let err = from_invocation(
                &args(&[]),
                &env(&[("OPENSPIDER_PRIVATE_TARGETS", wrong)]),
                &rep(),
            )
            .unwrap_err();
            assert_eq!(err.exit.code(), 2, "{wrong:?}");
            assert!(
                err.message.contains("OPENSPIDER_PRIVATE_TARGETS"),
                "{}",
                err.message
            );
        }
    }

    // spec: OUT-275
    // Positivliste: Schalter und Variable vereinigt; Variable leer = keine Einträge; leeres Element = Fehler;
    // ungültige Einträge nennen den Eintrag.
    #[test]
    fn allow_list_from_flags_and_environment() {
        let p = from_invocation(
            &args(&[
                "--private-targets",
                "block",
                "--allow-private-host",
                "eigen.test:8080",
                "--allow-private-host",
                "Bücher.test.",
            ]),
            &env(&[("OPENSPIDER_ALLOW_PRIVATE_HOSTS", "a.test,b.test:81")]),
            &rep(),
        )
        .unwrap();
        let hosts: Vec<(String, Option<u16>)> = p
            .allow_list
            .entries()
            .iter()
            .map(|e| (e.host().to_string(), e.port()))
            .collect();
        assert_eq!(
            hosts,
            [
                ("eigen.test".to_string(), Some(8080)),
                ("xn--bcher-kva.test".to_string(), None),
                ("a.test".to_string(), None),
                ("b.test".to_string(), Some(81)),
            ]
        );

        let empty = from_invocation(
            &args(&["--private-targets", "block"]),
            &env(&[("OPENSPIDER_ALLOW_PRIVATE_HOSTS", "")]),
            &rep(),
        )
        .unwrap();
        assert!(empty.allow_list.is_empty());

        for (value, needle) in [
            ("a.test,,b.test", "OPENSPIDER_ALLOW_PRIVATE_HOSTS"),
            ("a.test,", "OPENSPIDER_ALLOW_PRIVATE_HOSTS"),
            ("10.0.0.5", "10.0.0.5"),
            ("*.eigen.test", "*.eigen.test"),
            ("eigen.test:0", "eigen.test:0"),
            ("eigen.test:65536", "eigen.test:65536"),
            ("localhost", "localhost"),
            ("x.localhost", "x.localhost"),
        ] {
            let err = from_invocation(
                &args(&["--private-targets", "block"]),
                &env(&[("OPENSPIDER_ALLOW_PRIVATE_HOSTS", value)]),
                &rep(),
            )
            .unwrap_err();
            assert_eq!(err.exit.code(), 2, "{value}");
            assert!(err.message.contains(needle), "{value}: {}", err.message);
        }
        for value in [
            "",
            "127.0.0.1",
            "[::1]",
            "*.x.test",
            "x.test:99999",
            "localhost",
            "a.localhost",
        ] {
            let err = from_invocation(
                &args(&["--private-targets", "block", "--allow-private-host", value]),
                &env(&[]),
                &rep(),
            )
            .unwrap_err();
            assert_eq!(err.exit.code(), 2, "{value}");
            assert!(
                err.message.contains("--allow-private-host"),
                "{}",
                err.message
            );
            if !value.is_empty() {
                assert!(err.message.contains(value), "{value}: {}", err.message);
            }
        }
    }

    // spec: OUT-275
    // Mit `block`: Host-Auflösung mit Port und eigene Header `Host`/`X-Forwarded-Host` vor dem Crawl abgelehnt;
    // ohne `block` keine Prüfung.
    #[test]
    fn configuration_detours_are_rejected_with_block_only() {
        let block = Protection {
            mode: PrivateTargets::Block,
            ..Protection::default()
        };
        let allow = Protection::default();
        let none = env(&[]);

        let mut cfg = CrawlConfig::default();
        cfg.network.resolve = vec!["fremd.test=127.0.0.1".into(), "*.x.test=10.0.0.5".into()];
        assert!(check_before_crawl(&block, &cfg, &none).is_ok());
        cfg.network.resolve.push("fremd.test=127.0.0.1:8080".into());
        let err = check_before_crawl(&block, &cfg, &none).unwrap_err();
        assert_eq!(err.exit.code(), 2);
        assert!(
            err.message.contains("fremd.test=127.0.0.1:8080"),
            "{}",
            err.message
        );
        assert!(check_before_crawl(&allow, &cfg, &none).is_ok());

        for name in ["Host", "host", "X-Forwarded-Host", " x-forwarded-host "] {
            let mut cfg = CrawlConfig::default();
            cfg.http.headers.push(os_model::config::HeaderEntry {
                name: name.into(),
                value: "intern.test".into(),
                host: None,
            });
            let err = check_before_crawl(&block, &cfg, &none).unwrap_err();
            assert_eq!(err.exit.code(), 2, "{name}");
            assert!(err.message.contains(name.trim()), "{}", err.message);
            assert!(check_before_crawl(&allow, &cfg, &none).is_ok());
        }
        let mut cfg = CrawlConfig::default();
        cfg.http.headers.push(os_model::config::HeaderEntry {
            name: "X-Forwarded-For".into(),
            value: "1.2.3.4".into(),
            host: None,
        });
        assert!(check_before_crawl(&block, &cfg, &none).is_ok());
    }

    // spec: OUT-275
    // Proxy-Regel: jede gesetzte, nicht leere Proxy-Variable (auch mit `NO_PROXY=*`) und ein Proxy der
    // Systemeinstellung sind wirksam; der Wert erscheint nicht in der Meldung.
    #[test]
    fn effective_proxy_sources() {
        let block = Protection {
            mode: PrivateTargets::Block,
            ..Protection::default()
        };
        let cfg = CrawlConfig::default();
        for name in PROXY_VARIABLES {
            let err = check_before_crawl(
                &block,
                &cfg,
                &env(&[
                    (name, "http://user:geheim@proxy.test:3128"),
                    ("NO_PROXY", "*"),
                ]),
            )
            .unwrap_err();
            assert_eq!(err.exit.code(), 2, "{name}");
            assert!(err.message.contains(name), "{}", err.message);
            assert!(!err.message.contains("geheim"), "{}", err.message);
            assert!(check_before_crawl(
                &Protection::default(),
                &cfg,
                &env(&[(name, "http://p.test:1")])
            )
            .is_ok());
        }
        assert!(check_before_crawl(&block, &cfg, &env(&[("HTTPS_PROXY", "")])).is_ok());
        assert!(check_before_crawl(&block, &cfg, &env(&[("NO_PROXY", "*")])).is_ok());
        fn system() -> Option<String> {
            Some("http://proxy.test:8080".into())
        }
        let err =
            check_before_crawl(&block, &cfg, &env(&[]).with_platform_proxy(system)).unwrap_err();
        assert!(err.message.contains("Systemeinstellung"), "{}", err.message);
        assert!(!err.message.contains("proxy.test"), "{}", err.message);
    }
}
