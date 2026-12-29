// acceptance: independent
//! Unabhängige Abnahme S1b (Zielschutz im CLI, OUT-275): Schalter `--private-targets`, Umgebungsvariable
//! `OPENSPIDER_PRIVATE_TARGETS`, Fall „Start-URL betroffen“, Schreibweisen der Start-URL, Positivliste über
//! `--allow-private-host` und `OPENSPIDER_ALLOW_PRIVATE_HOSTS`.
//!
//! Erwartungen ausschließlich aus `docs/spec/06-output-ops.md` OUT-275 (Beschreibung, Eingaben, Ausgabe,
//! Akzeptanzkriterien, Klärungen 1–14). Geprüft wird von außen über das Binary: Exit-Code, stderr, `q_urls`/`q_manifest`
//! der Crawl-Datei und das Request-Log des Fixture-Servers.
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

mod acceptance_s1b_support;
mod common;

use acceptance_s1b_support::{
    args, assert_blocked, assert_ok, manifest, only_file, plain_site, q_urls, row, run,
};
use common::Env;

/// Aufruf „Crawl mit Zielschutz“ auf eine URL.
fn block_crawl(url: &str, extra: &[String]) -> Vec<String> {
    let mut a = args(&["--private-targets", "block", "--crawl", url]);
    a.extend(extra.iter().cloned());
    a
}

fn resolve(host: &str) -> Vec<String> {
    vec!["--resolve".into(), format!("{host}=127.0.0.1")]
}

fn allow(entry: &str) -> Vec<String> {
    vec!["--allow-private-host".into(), entry.to_string()]
}

/// Nennt die Meldung den Eintrag? (Groß-/Kleinschreibung der Meldung ist nicht festgelegt.)
fn names(r: &common::Run, entry: &str) -> bool {
    r.stderr.to_lowercase().contains(&entry.to_lowercase())
}

// ---------------------------------------------------------------------------------------------------------------
// Ohne Schalter: wie bisher
// ---------------------------------------------------------------------------------------------------------------

// spec: OUT-275
// Fundstelle: „Ohne Schalter ändert sich nichts: App und CLI verhalten sich wie bisher“; Standard `allow`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn without_switch_and_variable_a_loopback_crawl_runs_as_before() {
    let site = plain_site().await;
    let env = Env::new();
    let url = format!("http://127.0.0.1:{}/", site.port());
    let r = run(&env, &args(&["--crawl", &url]), &[]).await;
    assert_eq!(r.code, 0, "{}", r.dump());
    let rows = q_urls(&only_file(&env));
    assert_ok(row(&rows, &url));
    assert_ok(row(
        &rows,
        &format!("http://127.0.0.1:{}/seite.html", site.port()),
    ));
    assert!(site.total() >= 2, "{:?}", site.log());
}

// spec: OUT-275
// Fundstelle: Eingaben – `OPENSPIDER_PRIVATE_TARGETS` „mit denselben Werten“; `allow` ist ein gültiger Wert.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn variable_allow_and_switch_allow_change_nothing() {
    let site = plain_site().await;
    let url = format!("http://127.0.0.1:{}/", site.port());

    let env = Env::new();
    let r = run(
        &env,
        &args(&["--crawl", &url]),
        &[("OPENSPIDER_PRIVATE_TARGETS", "allow")],
    )
    .await;
    assert_eq!(r.code, 0, "{}", r.dump());
    assert_ok(row(&q_urls(&only_file(&env)), &url));

    let env = Env::new();
    let r = run(
        &env,
        &args(&["--private-targets", "allow", "--crawl", &url]),
        &[],
    )
    .await;
    assert_eq!(r.code, 0, "{}", r.dump());
    assert_ok(row(&q_urls(&only_file(&env)), &url));
}

// ---------------------------------------------------------------------------------------------------------------
// Start-URL betroffen
// ---------------------------------------------------------------------------------------------------------------

// spec: OUT-275
// Fundstelle: Akzeptanzkriterium 2 („`--private-targets block --crawl http://127.0.0.1:<port>/` → 0 Requests, genau
// eine URL mit Statuscode 0 und Status Blocked (private target), Zustand Abgeschlossen, Exit-Code 0 mit Warnung“) und
// Ausgabe „Start-URL betroffen … Warnung auf stderr mit Hostname und Grund“.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn blocked_start_url_ends_regularly_with_one_blocked_url_and_a_warning() {
    let site = plain_site().await;
    let env = Env::new();
    let url = format!("http://127.0.0.1:{}/", site.port());
    let r = run(&env, &block_crawl(&url, &[]), &[]).await;
    assert_eq!(r.code, 0, "{}", r.dump());
    assert_eq!(site.total(), 0, "{:?}", site.log());
    assert_eq!(site.connections(), 0);

    let file = only_file(&env);
    let rows = q_urls(&file);
    assert_eq!(rows.len(), 1, "{rows:#?}");
    assert_blocked(&rows[0]);
    let m = manifest(&file);
    assert_eq!(m["state"].as_deref(), Some("Completed"), "{m:?}");

    // Warnung mit Hostname und Grund (Annahme: der Grund enthält „privat“/„private“).
    let warn = r
        .stderr
        .lines()
        .find(|l| l.contains("127.0.0.1") && l.to_lowercase().contains("privat"));
    assert!(
        warn.is_some(),
        "keine Warnung mit Host und Grund:\n{}",
        r.dump()
    );
}

// spec: OUT-275
// Fundstelle: Akzeptanzkriterium 2 „mit `--fail-on-start-error` ebenfalls Exit-Code 0“; Ausgabe „Exit-Code 0 auch mit
// `--fail-on-start-error`“.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn blocked_start_url_with_fail_on_start_error_still_exits_0() {
    let site = plain_site().await;
    let env = Env::new();
    let url = format!("http://127.0.0.1:{}/", site.port());
    let r = run(
        &env,
        &block_crawl(&url, &args(&["--fail-on-start-error"])),
        &[],
    )
    .await;
    assert_eq!(r.code, 0, "{}", r.dump());
    assert_eq!(site.total(), 0, "{:?}", site.log());
    let file = only_file(&env);
    let rows = q_urls(&file);
    assert_eq!(rows.len(), 1, "{rows:#?}");
    assert_blocked(&rows[0]);
    assert_eq!(manifest(&file)["state"].as_deref(), Some("Completed"));
}

// spec: OUT-275
// Fundstelle: Akzeptanzkriterium „Schreibweisen im Crawl: `http://127.0.0.1/`, `http://[::1]/`,
// `http://[::ffff:127.0.0.1]/`, `http://2130706433/`, `http://0x7f.0.0.1/` → jeweils Blocked (private target)“ und
// „Gesperrte Adressen“ (IPv4-mapped, Loopback). Hier mit dem Port des Fixture-Servers, damit sich Requests zählen lassen.
// Zusätzlich Oktal- und Kurzform, Hex-Form des IPv4-mapped und `localhost` (löst auf Loopback auf).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn every_spelling_of_loopback_in_the_start_url_is_blocked() {
    let site = plain_site().await;
    let p = site.port();
    let forms = [
        format!("http://127.0.0.1:{p}/"),
        format!("http://[::1]:{p}/"),
        format!("http://[::ffff:127.0.0.1]:{p}/"),
        format!("http://2130706433:{p}/"),
        format!("http://0x7f.0.0.1:{p}/"),
        format!("http://0177.0.0.1:{p}/"),
        format!("http://127.1:{p}/"),
        format!("http://[::ffff:7f00:1]:{p}/"),
        format!("http://localhost:{p}/"),
        format!("http://LOCALHOST:{p}/"),
    ];
    let mut failures = Vec::new();
    for url in &forms {
        let env = Env::new();
        let r = run(&env, &block_crawl(url, &[]), &[]).await;
        let rows = if r.code == 0 {
            q_urls(&only_file(&env))
        } else {
            Vec::new()
        };
        let ok = r.code == 0
            && rows.len() == 1
            && rows[0].status_code == Some(0)
            && rows[0].status.as_deref() == Some(acceptance_s1b_support::BLOCKED);
        if !ok {
            failures.push(format!("{url}: exit {} rows {rows:?}", r.code));
        }
    }
    assert_eq!(
        site.total(),
        0,
        "Requests am Fixture-Server: {:?}",
        site.log()
    );
    assert_eq!(site.connections(), 0);
    assert!(failures.is_empty(), "nicht gesperrt: {failures:#?}");
}

// spec: OUT-275
// Fundstelle: Klärung 6 („Die URL eines nicht gelisteten Hostnamens endet dann als Blocked (private target)“) und
// Prüfregel („geprüft wird nach der Namensauflösung“): ein Hostname, der per `--resolve` auf Loopback zeigt.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_hostname_resolving_to_loopback_is_blocked_without_a_list_entry() {
    let site = plain_site().await;
    let env = Env::new();
    let url = format!("http://fremd.test:{}/", site.port());
    let r = run(&env, &block_crawl(&url, &resolve("fremd.test")), &[]).await;
    assert_eq!(r.code, 0, "{}", r.dump());
    assert_eq!(site.total(), 0, "{:?}", site.log());
    let rows = q_urls(&only_file(&env));
    assert_eq!(rows.len(), 1, "{rows:#?}");
    assert_blocked(&rows[0]);
}

// ---------------------------------------------------------------------------------------------------------------
// Vorrang Schalter / Umgebung, ungültige Werte
// ---------------------------------------------------------------------------------------------------------------

// spec: OUT-275
// Fundstelle: Eingaben „Verlangt eine der beiden Quellen `block`, gilt `block` … widerspricht der Schalter der Umgebung,
// steht ein Hinweis auf stderr“; Akzeptanzkriterium „`OPENSPIDER_PRIVATE_TARGETS=block` zusammen mit
// `--private-targets allow` → es gilt `block`, Hinweis auf stderr“; Docker-Abschnitt: der Hinweis nennt die Variable.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn variable_block_wins_over_switch_allow_with_a_hint() {
    let site = plain_site().await;
    let env = Env::new();
    let url = format!("http://127.0.0.1:{}/", site.port());
    let r = run(
        &env,
        &args(&["--private-targets", "allow", "--crawl", &url]),
        &[("OPENSPIDER_PRIVATE_TARGETS", "block")],
    )
    .await;
    assert_eq!(r.code, 0, "{}", r.dump());
    assert_eq!(site.total(), 0, "{:?}", site.log());
    let rows = q_urls(&only_file(&env));
    assert_eq!(rows.len(), 1, "{rows:#?}");
    assert_blocked(&rows[0]);
    assert!(
        r.stderr.contains("OPENSPIDER_PRIVATE_TARGETS"),
        "Hinweis nennt die Variable nicht:\n{}",
        r.dump()
    );
}

// spec: OUT-275
// Fundstelle: Eingaben „Verlangt eine der beiden Quellen `block`, gilt `block` (die strengere gewinnt; widerspricht der
// Schalter der Umgebung, steht ein Hinweis auf stderr)“ – hier Variable `allow`, Schalter `block`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn switch_block_wins_over_variable_allow_with_a_hint() {
    let site = plain_site().await;
    let url = format!("http://127.0.0.1:{}/", site.port());

    // Vergleichslauf ohne Widerspruch (nur Schalter), um den zusätzlichen Hinweis zu erkennen.
    let base_env = Env::new();
    let base = run(&base_env, &block_crawl(&url, &[]), &[]).await;
    assert_eq!(base.code, 0, "{}", base.dump());

    let env = Env::new();
    let r = run(
        &env,
        &block_crawl(&url, &[]),
        &[("OPENSPIDER_PRIVATE_TARGETS", "allow")],
    )
    .await;
    assert_eq!(r.code, 0, "{}", r.dump());
    assert_eq!(site.total(), 0, "{:?}", site.log());
    let rows = q_urls(&only_file(&env));
    assert_eq!(rows.len(), 1, "{rows:#?}");
    assert_blocked(&rows[0]);
    assert!(
        r.stderr.lines().count() > base.stderr.lines().count(),
        "kein zusätzlicher Hinweis bei widersprechender Umgebung.\nmit Widerspruch:\n{}\nohne:\n{}",
        r.dump(),
        base.dump()
    );
}

// spec: OUT-275
// Fundstelle: „Ein anderer Wert der Variable (`Block`, `1`, `on`, leer, Tippfehler) ist ein Fehler: Exit-Code 2 vor dem
// Crawl“; Akzeptanzkriterium „`=Block`, `=1`, `=on` und leer → jeweils Exit-Code 2 vor dem Crawl, 0 Requests“;
// Klärung 4 („gesetzt und leer ist ein Fehler“). Werte sind exakt `block|allow`.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn invalid_values_of_the_variable_exit_2_before_the_crawl() {
    let site = plain_site().await;
    let url = format!("http://127.0.0.1:{}/", site.port());
    let mut failures = Vec::new();
    for value in [
        "Block", "BLOCK", "1", "on", "", "blok", " block", "block ", "Allow", "0", "off", "true",
    ] {
        for with_switch in [false, true] {
            let env = Env::new();
            let a = if with_switch {
                block_crawl(&url, &[])
            } else {
                args(&["--crawl", &url])
            };
            let r = run(&env, &a, &[("OPENSPIDER_PRIVATE_TARGETS", value)]).await;
            if r.code != 2 || !env.crawl_files().is_empty() {
                failures.push(format!(
                    "{value:?} (Schalter block: {with_switch}): exit {}, Dateien {:?}\n{}",
                    r.code,
                    env.crawl_files(),
                    r.stderr
                ));
            }
        }
    }
    assert_eq!(site.total(), 0, "{:?}", site.log());
    assert!(failures.is_empty(), "{failures:#?}");
}

// spec: OUT-275
// Fundstelle: Eingaben „`--private-targets block|allow` … Die Optionen sind OS-Erweiterungen und werden nach OUT-203
// validiert“ (ungültiger Wert → Exit-Code 2).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn invalid_values_of_the_switch_exit_2() {
    let site = plain_site().await;
    let url = format!("http://127.0.0.1:{}/", site.port());
    for value in ["Block", "on", "", "1"] {
        let env = Env::new();
        let r = run(
            &env,
            &args(&["--private-targets", value, "--crawl", &url]),
            &[],
        )
        .await;
        assert_eq!(r.code, 2, "{value:?}: {}", r.dump());
    }
    assert_eq!(site.total(), 0, "{:?}", site.log());
}

// ---------------------------------------------------------------------------------------------------------------
// Positivliste
// ---------------------------------------------------------------------------------------------------------------

/// Crawl von `http://<host>:<port>/` mit Zielschutz, Auflösung von `resolve_host` auf Loopback und den Einträgen.
async fn listed_crawl(
    site: &acceptance_s1b_support::Site,
    url_host: &str,
    resolve_host: &str,
    entries: &[String],
    envs: &[(&str, &str)],
) -> (common::Run, Env, String) {
    let env = Env::new();
    let url = format!("http://{url_host}:{}/", site.port());
    let mut extra = resolve(resolve_host);
    for e in entries {
        extra.extend(allow(e));
    }
    let r = run(&env, &block_crawl(&url, &extra), envs).await;
    (r, env, url)
}

// spec: OUT-275
// Fundstelle: Akzeptanzkriterium „`block` mit `--allow-private-host eigen.test:<port>` (Name … auf Loopback gelegt):
// Der Crawl von `http://eigen.test:<port>/` läuft vollständig“.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_listed_host_with_port_is_crawled_completely() {
    let site = plain_site().await;
    let p = site.port();
    let (r, env, url) = listed_crawl(
        &site,
        "eigen.test",
        "eigen.test",
        &[format!("eigen.test:{p}")],
        &[],
    )
    .await;
    assert_eq!(r.code, 0, "{}", r.dump());
    let rows = q_urls(&only_file(&env));
    assert_ok(row(&rows, &url));
    assert_ok(row(&rows, &format!("http://eigen.test:{p}/seite.html")));
    assert!(site.for_host("eigen.test") >= 2, "{:?}", site.log());
}

// spec: OUT-275
// Fundstelle: Akzeptanzkriterium Port-Grenze „Mit dem Eintrag `eigen.test` (ohne Port) wird `http://eigen.test:<port>/`
// abgelehnt (0 Requests)“; Eingaben „Ein Eintrag ohne Port erlaubt die Ports 80 und 443 … jeder andere Port braucht
// einen eigenen Eintrag“.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_entry_without_port_does_not_open_other_ports() {
    let site = plain_site().await;
    let (r, env, _) = listed_crawl(
        &site,
        "eigen.test",
        "eigen.test",
        &["eigen.test".into()],
        &[],
    )
    .await;
    assert_eq!(r.code, 0, "{}", r.dump());
    assert_eq!(site.total(), 0, "{:?}", site.log());
    let rows = q_urls(&only_file(&env));
    assert_eq!(rows.len(), 1, "{rows:#?}");
    assert_blocked(&rows[0]);
}

// spec: OUT-275
// Fundstelle: Akzeptanzkriterium Port-Grenze „mit `eigen.test:<port>` wird … `http://eigen.test:<port2>/` abgelehnt“ –
// hier als Start-URL auf dem Port eines anderen Eintrags.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_entry_with_port_does_not_open_another_port() {
    let site = plain_site().await;
    let other = plain_site().await;
    let env = Env::new();
    let url = format!("http://eigen.test:{}/", site.port());
    let mut extra = resolve("eigen.test");
    extra.extend(allow(&format!("eigen.test:{}", other.port())));
    let r = run(&env, &block_crawl(&url, &extra), &[]).await;
    assert_eq!(r.code, 0, "{}", r.dump());
    assert_eq!(site.total(), 0, "{:?}", site.log());
    assert_eq!(other.total(), 0, "{:?}", other.log());
    assert_blocked(&q_urls(&only_file(&env))[0]);
}

// spec: OUT-275
// Fundstelle: Eingaben „Verglichen wird exakt … ohne Groß-/Kleinschreibung“; Akzeptanzkriterium „`EIGEN.test:<port>`
// trifft“; Klärung 4 „Ein Punkt am Ende eines Hostnamens wird vor dem Vergleich entfernt“.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn list_entries_match_without_case_and_without_trailing_dot() {
    let site = plain_site().await;
    let p = site.port();
    for entry in [
        format!("EIGEN.test:{p}"),
        format!("EIGEN.TEST:{p}"),
        format!("eigen.test.:{p}"),
    ] {
        let (r, env, url) = listed_crawl(
            &site,
            "eigen.test",
            "eigen.test",
            std::slice::from_ref(&entry),
            &[],
        )
        .await;
        assert_eq!(r.code, 0, "{entry}: {}", r.dump());
        assert_ok(row(&q_urls(&only_file(&env)), &url));
    }
    // Groß geschriebener Host in der URL gegen klein geschriebenen Eintrag.
    let (r, env, _) = listed_crawl(
        &site,
        "EIGEN.Test",
        "eigen.test",
        &[format!("eigen.test:{p}")],
        &[],
    )
    .await;
    assert_eq!(r.code, 0, "{}", r.dump());
    assert_ok(row(
        &q_urls(&only_file(&env)),
        &format!("http://eigen.test:{p}/"),
    ));
}

// spec: OUT-275
// Fundstelle: Eingaben „Verglichen wird exakt (kein Treffer für Subdomains)“; Akzeptanzkriterium „`sub.eigen.test:<port>`
// trifft nicht“.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_subdomain_of_a_listed_host_is_not_listed() {
    let site = plain_site().await;
    let p = site.port();
    let (r, env, _) = listed_crawl(
        &site,
        "sub.eigen.test",
        "sub.eigen.test",
        &[format!("eigen.test:{p}")],
        &[],
    )
    .await;
    assert_eq!(r.code, 0, "{}", r.dump());
    assert_eq!(site.total(), 0, "{:?}", site.log());
    assert_blocked(&q_urls(&only_file(&env))[0]);
}

// spec: OUT-275
// Fundstelle: Eingaben „in der Punycode-Form; ein Eintrag in Unicode-Schreibweise wird dafür umgewandelt“;
// Akzeptanzkriterium „ein IDN-Name trifft in Unicode- und in Punycode-Schreibweise des Eintrags“.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn idn_entries_match_in_unicode_and_punycode() {
    let site = plain_site().await;
    let p = site.port();
    // bücher.test = xn--bcher-kva.test
    for (entry, url_host) in [
        (format!("bücher.test:{p}"), "xn--bcher-kva.test"),
        (format!("xn--bcher-kva.test:{p}"), "xn--bcher-kva.test"),
        (format!("bücher.test:{p}"), "bücher.test"),
        (format!("xn--bcher-kva.test:{p}"), "bücher.test"),
    ] {
        let before = site.for_host("xn--bcher-kva.test");
        let (r, env, _) = listed_crawl(
            &site,
            url_host,
            "xn--bcher-kva.test",
            std::slice::from_ref(&entry),
            &[],
        )
        .await;
        assert_eq!(r.code, 0, "{entry} / {url_host}: {}", r.dump());
        // Die Anzeigeform der Adresse (Unicode oder Punycode) legt dieser Eintrag nicht fest: geprüft wird, dass alle
        // Zeilen abgerufen wurden und der Server Requests für den Namen gesehen hat.
        let rows = q_urls(&only_file(&env));
        assert!(rows.len() >= 2, "{rows:#?}");
        for r in &rows {
            assert_ok(r);
        }
        assert!(
            site.for_host("xn--bcher-kva.test") > before,
            "{entry} / {url_host}: {:?}",
            site.log()
        );
    }
    // Gegenprobe: ein anderer IDN-Name trifft nicht.
    let before = site.total();
    let (r, env, _) = listed_crawl(
        &site,
        "xn--bcher-kva.test",
        "xn--bcher-kva.test",
        &[format!("büchér.test:{p}")],
        &[],
    )
    .await;
    assert_eq!(r.code, 0, "{}", r.dump());
    assert_eq!(site.total(), before, "{:?}", site.log());
    assert_blocked(&q_urls(&only_file(&env))[0]);
}

// spec: OUT-275
// Fundstelle: Eingaben „`--allow-private-host` … und `OPENSPIDER_ALLOW_PRIVATE_HOSTS` (kommagetrennt); beide Quellen
// werden vereinigt“.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_variable_lists_hosts_like_the_switch_and_both_are_united() {
    let site = plain_site().await;
    let p = site.port();
    let listed = format!("eigen.test:{p}");

    // Nur Variable, auch in einer Liste mit weiteren Einträgen.
    for value in [
        listed.clone(),
        format!("andere.test,{listed}"),
        format!("{listed},andere.test:8080"),
    ] {
        let (r, env, url) = listed_crawl(
            &site,
            "eigen.test",
            "eigen.test",
            &[],
            &[("OPENSPIDER_ALLOW_PRIVATE_HOSTS", value.as_str())],
        )
        .await;
        assert_eq!(r.code, 0, "{value}: {}", r.dump());
        assert_ok(row(&q_urls(&only_file(&env)), &url));
    }

    // Vereinigung: Variable nennt einen anderen Host, der Schalter den gecrawlten – und umgekehrt.
    let (r, env, url) = listed_crawl(
        &site,
        "eigen.test",
        "eigen.test",
        std::slice::from_ref(&listed),
        &[("OPENSPIDER_ALLOW_PRIVATE_HOSTS", "andere.test")],
    )
    .await;
    assert_eq!(r.code, 0, "{}", r.dump());
    assert_ok(row(&q_urls(&only_file(&env)), &url));

    let (r, env, url) = listed_crawl(
        &site,
        "eigen.test",
        "eigen.test",
        &["andere.test".into()],
        &[("OPENSPIDER_ALLOW_PRIVATE_HOSTS", listed.as_str())],
    )
    .await;
    assert_eq!(r.code, 0, "{}", r.dump());
    assert_ok(row(&q_urls(&only_file(&env)), &url));
}

// spec: OUT-275
// Fundstelle: Klärung 4 „`OPENSPIDER_ALLOW_PRIVATE_HOSTS` gesetzt und leer heißt keine Einträge“.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_empty_list_variable_means_no_entries_and_no_error() {
    let site = plain_site().await;
    let (r, env, _) = listed_crawl(
        &site,
        "eigen.test",
        "eigen.test",
        &[],
        &[("OPENSPIDER_ALLOW_PRIVATE_HOSTS", "")],
    )
    .await;
    assert_eq!(r.code, 0, "{}", r.dump());
    assert_eq!(site.total(), 0, "{:?}", site.log());
    assert_blocked(&q_urls(&only_file(&env))[0]);

    // Ohne Zielschutz ebenfalls kein Fehler.
    let env = Env::new();
    let url = format!("http://127.0.0.1:{}/", site.port());
    let r = run(
        &env,
        &args(&["--crawl", &url]),
        &[("OPENSPIDER_ALLOW_PRIVATE_HOSTS", "")],
    )
    .await;
    assert_eq!(r.code, 0, "{}", r.dump());
    assert_ok(row(&q_urls(&only_file(&env)), &url));
}

// spec: OUT-275
// Fundstelle: Akzeptanzkriterium „Ungültiger Eintrag der Positivliste (IP-Adresse, Platzhalter, Port außerhalb 1–65535,
// leer, `localhost`, `x.localhost`) → Exit-Code 2 vor dem Crawl mit dem fehlerhaften Eintrag in der Meldung“; Eingaben
// „ohne Platzhalter und ohne IP-Adresse … `localhost` und Namen unter `.localhost` lassen sich nicht listen“; Klärung 12
// (Zahlenschreibweisen sind IP-Adressen).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn invalid_list_entries_exit_2_before_the_crawl_and_name_the_entry() {
    let site = plain_site().await;
    let p = site.port();
    let entries = [
        "127.0.0.1".to_string(),
        format!("127.0.0.1:{p}"),
        "10.0.0.5".into(),
        "::1".into(),
        "[::1]".into(),
        format!("[::1]:{p}"),
        "2130706433".into(),
        "0x7f.0.0.1".into(),
        "localhost".into(),
        format!("localhost:{p}"),
        "LOCALHOST".into(),
        "x.localhost".into(),
        "*.eigen.test".into(),
        "*".into(),
        "eigen.*".into(),
        "eigen.test:0".into(),
        "eigen.test:65536".into(),
        "eigen.test:99999".into(),
    ];
    let mut failures = Vec::new();
    for entry in &entries {
        let (r, env, _) = listed_crawl(
            &site,
            "eigen.test",
            "eigen.test",
            std::slice::from_ref(entry),
            &[],
        )
        .await;
        if r.code != 2 || !env.crawl_files().is_empty() || !names(&r, entry) {
            failures.push(format!("Schalter {entry:?}: exit {}\n{}", r.code, r.stderr));
        }
        let (r, env, _) = listed_crawl(
            &site,
            "eigen.test",
            "eigen.test",
            &[],
            &[("OPENSPIDER_ALLOW_PRIVATE_HOSTS", entry.as_str())],
        )
        .await;
        if r.code != 2 || !env.crawl_files().is_empty() || !names(&r, entry) {
            failures.push(format!("Variable {entry:?}: exit {}\n{}", r.code, r.stderr));
        }
    }
    // Leerer Eintrag über den Schalter.
    let (r, env, _) = listed_crawl(&site, "eigen.test", "eigen.test", &[String::new()], &[]).await;
    if r.code != 2 || !env.crawl_files().is_empty() {
        failures.push(format!("Schalter \"\": exit {}\n{}", r.code, r.stderr));
    }
    assert_eq!(site.total(), 0, "{:?}", site.log());
    assert!(failures.is_empty(), "{failures:#?}");
}

// spec: OUT-275
// Fundstelle: Klärung 4 „ein leeres Element (`a,,b`) ist ein Fehler (Exit-Code 2)“.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_empty_element_in_the_list_variable_exits_2() {
    let site = plain_site().await;
    let p = site.port();
    for value in [
        format!("andere.test,,eigen.test:{p}"),
        format!("eigen.test:{p},"),
        format!(",eigen.test:{p}"),
    ] {
        let (r, env, _) = listed_crawl(
            &site,
            "eigen.test",
            "eigen.test",
            &[],
            &[("OPENSPIDER_ALLOW_PRIVATE_HOSTS", value.as_str())],
        )
        .await;
        assert_eq!(r.code, 2, "{value:?}: {}", r.dump());
        assert!(env.crawl_files().is_empty());
    }
    assert_eq!(site.total(), 0, "{:?}", site.log());
}

// spec: OUT-275
// Fundstelle: Klärung 14 „`--allow-private-host` ohne `block`: Die Einträge werden trotzdem geprüft (ungültiger Eintrag →
// Exit-Code 2); gültige Einträge bleiben ohne Wirkung, ein Hinweis steht auf stderr“.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn list_entries_without_block_are_validated_but_have_no_effect() {
    let site = plain_site().await;
    let url = format!("http://127.0.0.1:{}/", site.port());

    for entry in ["localhost", "127.0.0.1", "*.eigen.test"] {
        let env = Env::new();
        let r = run(
            &env,
            &args(&["--allow-private-host", entry, "--crawl", &url]),
            &[],
        )
        .await;
        assert_eq!(r.code, 2, "{entry}: {}", r.dump());
        let env = Env::new();
        let r = run(
            &env,
            &args(&["--crawl", &url]),
            &[("OPENSPIDER_ALLOW_PRIVATE_HOSTS", entry)],
        )
        .await;
        assert_eq!(r.code, 2, "Variable {entry}: {}", r.dump());
    }
    assert_eq!(site.total(), 0, "{:?}", site.log());

    // Gültiger Eintrag ohne `block`: Crawl wie bisher, zusätzlicher Hinweis auf stderr.
    let base_env = Env::new();
    let base = run(&base_env, &args(&["--crawl", &url]), &[]).await;
    assert_eq!(base.code, 0, "{}", base.dump());
    let env = Env::new();
    let r = run(
        &env,
        &args(&["--allow-private-host", "eigen.test", "--crawl", &url]),
        &[],
    )
    .await;
    assert_eq!(r.code, 0, "{}", r.dump());
    assert_ok(row(&q_urls(&only_file(&env)), &url));
    assert!(
        r.stderr.lines().count() > base.stderr.lines().count(),
        "kein Hinweis zur wirkungslosen Positivliste:\n{}",
        r.dump()
    );
}

// spec: OUT-275
// Fundstelle: Eingaben „Auch für gelistete Hostnamen gesperrt bleiben Link-local-Adressen …“; Akzeptanzkriterium „Löst
// ein gelisteter Hostname auf eine Link-local-Adresse … auf, wird er trotz Listeneintrag abgelehnt“; Klärung 1.
// (Kein Server lauscht dort; geprüft wird der Status, nicht ein Zähler.)
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_listed_host_resolving_to_link_local_stays_blocked() {
    let env = Env::new();
    let r = run(
        &env,
        &args(&[
            "--private-targets",
            "block",
            "--allow-private-host",
            "meta.test",
            "--resolve",
            "meta.test=169.254.169.254",
            "--crawl",
            "http://meta.test/latest/",
        ]),
        &[],
    )
    .await;
    assert_eq!(r.code, 0, "{}", r.dump());
    let rows = q_urls(&only_file(&env));
    assert_eq!(rows.len(), 1, "{rows:#?}");
    assert_blocked(&rows[0]);
}
