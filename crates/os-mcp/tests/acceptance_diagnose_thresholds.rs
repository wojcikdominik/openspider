//! Unabhängige Abnahme AGENT-022: jeder der 13 Befunde an seiner Schwelle (knapp darunter, genau erreicht; Anteil und
//! absolute Zahl), die Schwere an 5 % und 20 % und die Rundreise über `query_urls`, `sql_query` und `export`.
//!
//! Klarstellung 29.12.2026: Prozentschwellen gelten für die internen URLs, absolute Schwellen für alle URLs des Crawls.
// acceptance: independent

#[path = "acceptance_diagnose_support.rs"]
mod support;

use serde_json::json;
use support::*;

/// `n` interne URLs dieser Art in einem Crawl mit `total` internen URLs.
fn among(n: usize, total: usize, kind: Kind) -> Diag {
    probe(|s| {
        s.many(n, HOST, "x", kind);
        s.fill(total);
    })
}

/// Prüft Anteil (in 100 URLs) und absolute Zahl (in 1.000 URLs) je knapp darunter und genau erreicht.
fn both_thresholds(code: &str, percent: usize, absolute: usize, kind: Kind) {
    for (n, total, expected) in [
        (percent - 1, 100, false),
        (percent, 100, true),
        (absolute - 1, 1_000, false),
        (absolute, 1_000, true),
    ] {
        let diag = among(n, total, kind);
        assert_eq!(diag.has(code), expected, "{code}: {n} von {total} {kind:?}");
        if expected {
            assert_eq!(diag.urls(code), n as u64);
            assert_eq!(diag.examples(code).len(), n.min(3));
        }
    }
}

// spec: AGENT-022
// acceptance: independent
#[test]
fn start_url_failed_for_every_failure_and_always_high() {
    for kind in [
        Kind::Code(404),
        Kind::Code(403),
        Kind::Code(500),
        Kind::Code(503),
        Kind::Refused,
        Kind::ConnectionError,
        Kind::Dns,
        Kind::ConnectTimeout,
        Kind::ResponseTimeout,
        Kind::Tls,
        Kind::Robots,
        Kind::RobotsUnreachable,
    ] {
        let diag = probe_from(Site::starting(kind), |s| s.fill(1_000));
        assert!(diag.has("start_url_failed"), "{kind:?}");
        assert_eq!(diag.severity("start_url_failed"), "high", "{kind:?}");
        assert_eq!(diag.urls("start_url_failed"), 1, "{kind:?}");
        assert_eq!(
            diag.examples("start_url_failed"),
            [format!("http://{HOST}/")]
        );
    }
    let ok = probe(|s| s.fill(100));
    assert_eq!(ok.codes(), Vec::<&str>::new());
    // Eine Weiterleitung ist eine Antwort und kein Fehler.
    let redirected = probe(|s| {
        s.fill(100);
        s.redirect(1, 2);
    });
    assert!(!redirected.has("start_url_failed"));
}

// spec: AGENT-022
// acceptance: independent
#[test]
fn robots_blocked_from_5_percent_or_20_urls() {
    both_thresholds("robots_blocked", 5, 20, Kind::Robots);
}

// spec: AGENT-022
// spec: CRAWL-100
// acceptance: independent
#[test]
fn robots_unreachable_needs_a_blocked_host() {
    let diag = probe(|s| {
        s.robots_file("http://tot.diag.test", "unreachable", 503);
        s.many(1, "tot.diag.test", "zu", Kind::RobotsUnreachable);
        s.fill(1_000);
    });
    assert!(diag.has("robots_unreachable"));
    assert_eq!(diag.urls("robots_unreachable"), 1);
    // `robots.unreachable_policy = "allow_all"`: nicht erreichbar, aber ohne Regeln gecrawlt, also nicht gesperrt.
    let allowed = probe(|s| {
        s.cfg.robots.unreachable_policy = os_model::RobotsUnreachablePolicy::AllowAll;
        s.robots_file("http://tot.diag.test", "unreachable", 503);
        s.many(5, "tot.diag.test", "offen", Kind::Ok);
        s.fill(100);
    });
    assert!(!allowed.has("robots_unreachable"));
    // Gewöhnliche Regeln sind kein robots.txt-Fehler.
    assert!(!among(30, 100, Kind::Robots).has("robots_unreachable"));
}

// spec: AGENT-022
// acceptance: independent
#[test]
fn connection_errors_from_2_percent_or_10_urls() {
    for kind in [Kind::Refused, Kind::ConnectionError, Kind::Dns] {
        both_thresholds("connection_errors", 2, 10, kind);
    }
    // Die drei Statustexte zählen zusammen.
    let mixed = probe(|s| {
        s.many(4, HOST, "r", Kind::Refused);
        s.many(3, HOST, "e", Kind::ConnectionError);
        s.many(3, HOST, "d", Kind::Dns);
        s.fill(1_000);
    });
    assert_eq!(mixed.urls("connection_errors"), 10);
    // Andere Fehler ohne Antwort gehören nicht dazu.
    for kind in [Kind::Tls, Kind::ConnectTimeout, Kind::Robots] {
        assert!(
            !among(15, 100, kind).has("connection_errors"),
            "{kind:?} ist kein Verbindungsfehler"
        );
    }
}

// spec: AGENT-022
// acceptance: independent
#[test]
fn timeouts_from_2_percent_or_10_urls() {
    // Beide Gründe erscheinen als „Connection Timeout“.
    both_thresholds("timeouts", 2, 10, Kind::ConnectTimeout);
    both_thresholds("timeouts", 2, 10, Kind::ResponseTimeout);
    let diag = probe(|s| {
        s.many(3, HOST, "langsam", Kind::ConnectTimeout);
        s.many(1, HOST, "zu", Kind::Refused);
        s.many(9, HOST, "tls", Kind::Tls);
        s.fill(100);
    });
    // Der Filter „No Response“ enthält mehr als die Ursache: genaue Zahl in `metrics.urls`, SQL für die Liste.
    assert_eq!(diag.urls("timeouts"), 3);
    let query = &diag.finding("timeouts")["query"];
    assert_eq!(query["exact"], false);
    assert_eq!(query["total"], 13);
}

// spec: AGENT-022
// acceptance: independent
#[test]
fn host_error_rate_needs_20_fetches_and_10_percent() {
    let host = "fehler.diag.test";
    let run = |errors: usize, fetches: usize, kind: Kind| {
        probe(|s| {
            s.many(errors, host, "kaputt", kind);
            s.many(fetches - errors, host, "gut", Kind::Ok);
            s.fill(1_000);
        })
    };
    for kind in [
        Kind::Code(404),
        Kind::Code(500),
        Kind::Refused,
        Kind::ConnectTimeout,
    ] {
        for (errors, fetches, expected) in [
            (2, 20, true),
            (1, 20, false),
            (2, 19, false),
            (19, 19, false),
            (5, 50, true),
            (4, 50, false),
        ] {
            let diag = run(errors, fetches, kind);
            assert_eq!(
                diag.has("host_error_rate"),
                expected,
                "{errors} von {fetches} {kind:?}"
            );
            if expected {
                assert_eq!(diag.urls("host_error_rate"), errors as u64);
                let data = diag.data_of("host_error_rate").unwrap();
                assert_eq!(data["hosts"][0]["host"], host);
            }
        }
    }
    // Per robots.txt gesperrte URLs wurden nicht abgerufen und sind keine Fehler des Hosts.
    let blocked = probe(|s| {
        s.many(30, host, "intern", Kind::Robots);
        s.many(20, host, "gut", Kind::Ok);
        s.fill(1_000);
    });
    assert!(!blocked.has("host_error_rate"));
}

// spec: AGENT-022
// acceptance: independent
#[test]
fn host_error_rate_joins_schemes_and_counts_only_the_bad_hosts() {
    // Zwei Schemata desselben Hosts sind ein Host: je 10 Abrufe reichen einzeln nicht.
    let schemes = probe(|s| {
        for scheme in ["http", "https"] {
            for i in 0..10 {
                let kind = if i == 0 { Kind::Code(500) } else { Kind::Ok };
                s.add(&format!("{scheme}://zwei.diag.test/{i}"), kind);
            }
        }
        s.fill(1_000);
    });
    assert!(schemes.has("host_error_rate"));
    assert_eq!(schemes.urls("host_error_rate"), 2);
    // Fehler auf Hosts unter der Schwelle zählen in diesem Befund nicht mit.
    let hosts = probe(|s| {
        s.many(6, "schlecht.diag.test", "x", Kind::Code(500));
        s.many(14, "schlecht.diag.test", "ok", Kind::Ok);
        s.many(3, "klein.diag.test", "x", Kind::Code(500));
        s.many(1, HOST, "x", Kind::Code(500));
        s.fill(1_000);
    });
    assert_eq!(hosts.urls("host_error_rate"), 6);
    assert_eq!(hosts.finding("host_error_rate")["metrics"]["hosts"], 1);
}

// spec: AGENT-022
// spec: CRAWL-097
// spec: CRAWL-149
// acceptance: independent
#[test]
fn throttled_by_a_single_429_503_or_a_host_pause() {
    for code in [429, 503] {
        let diag = among(1, 1_000, Kind::Code(code));
        assert!(diag.has("throttled"), "{code}");
        assert_eq!(diag.urls("throttled"), 1);
        assert_eq!(diag.severity("throttled"), "low");
    }
    for code in [500, 502, 404, 403] {
        assert!(!among(9, 1_000, Kind::Code(code)).has("throttled"));
    }
    // 429 und 503 stehen in zwei Filtern, die beide mehr enthalten.
    let mixed = probe(|s| {
        s.many(2, HOST, "zuviel", Kind::Code(429));
        s.many(3, HOST, "voll", Kind::Code(503));
        s.many(4, HOST, "weg", Kind::Code(404));
        s.many(1, HOST, "kaputt", Kind::Code(500));
        s.fill(1_000);
    });
    assert_eq!(mixed.urls("throttled"), 5);
    assert_eq!(mixed.finding("throttled")["query"]["exact"], false);

    // Host-Pause ohne einzige 429/503-Antwort: für den ganzen Crawl, mit `host` nicht.
    let mut site = Site::new();
    site.host_paused("tot.diag.test");
    site.many(3, "tot.diag.test", "x", Kind::Ok);
    site.fill(100);
    let env = Env::new();
    let id = env.write(site, 1);
    let whole = env.all(&id);
    assert!(whole.has("throttled"));
    env.check(&id, &whole, false);
    let only = env.diagnose(&id, json!({"host": "tot.diag.test"}));
    assert!(!only.has("throttled"));
}

// Klarstellung: Die gedrosselte Gesamtdauer steht nicht in der Datei; `throttled_s` ist `null`, die Erklärung sagt das.
// spec: AGENT-022
// acceptance: independent
#[test]
fn throttled_says_that_the_duration_is_unknown() {
    let env = Env::new();
    let mut site = Site::new();
    site.many(1, HOST, "x", Kind::Code(429));
    let id = env.write(site, 1);
    for (lang, words) in [("de", ["dauer", "nicht"]), ("en", ["duration", "not"])] {
        let diag = env.diagnose(&id, json!({"lang": lang}));
        let f = diag.finding("throttled");
        let metrics = f["metrics"].as_object().unwrap();
        assert!(metrics.contains_key("throttled_s") && metrics["throttled_s"].is_null());
        let text = f["explanation"].as_str().unwrap().to_lowercase();
        for w in words {
            assert!(text.contains(w), "{lang}: {w:?} fehlt: {text}");
        }
    }
}

// spec: AGENT-022
// acceptance: independent
#[test]
fn auth_required_from_5_percent_or_10_urls() {
    both_thresholds("auth_required", 5, 10, Kind::Code(401));
    both_thresholds("auth_required", 5, 10, Kind::Code(403));
    let mixed = probe(|s| {
        s.many(5, HOST, "login", Kind::Code(401));
        s.many(5, HOST, "verboten", Kind::Code(403));
        s.many(7, HOST, "weg", Kind::Code(404));
        s.fill(1_000);
    });
    assert_eq!(mixed.urls("auth_required"), 10);
    assert_eq!(mixed.finding("auth_required")["query"]["exact"], false);
    assert!(!among(30, 100, Kind::Code(404)).has("auth_required"));
}

// spec: AGENT-022
// acceptance: independent
#[test]
fn redirect_chains_from_10_chains_or_one_loop() {
    let chains = |n: usize| {
        probe(|s| {
            for i in 0..n {
                s.chain(HOST, &format!("kette{i}"));
            }
            s.fill(1_000);
        })
    };
    assert!(!chains(9).has("redirect_chains"));
    let ten = chains(10);
    assert_eq!(ten.urls("redirect_chains"), 10);
    // Einzelne Weiterleitungen sind keine Kette, auch viele nicht.
    let single = probe(|s| {
        for i in 0..50 {
            let from = s.add(&format!("http://{HOST}/alt/{i}"), Kind::Ok);
            let to = s.add(&format!("http://{HOST}/neu/{i}"), Kind::Ok);
            s.redirect(from, to);
        }
        s.fill(1_000);
    });
    assert!(!single.has("redirect_chains"));
}

// spec: AGENT-022
// acceptance: independent
#[test]
fn one_redirect_loop_is_enough_even_a_self_redirect() {
    for size in [1, 2, 3] {
        let diag = probe(|s| {
            let ids = s.many(size, HOST, "schleife", Kind::Ok);
            s.cycle(&ids);
            s.fill(1_000);
        });
        assert!(diag.has("redirect_chains"), "Schleife aus {size} URLs");
        assert_eq!(diag.urls("redirect_chains"), size as u64);
    }
    // Ketten und eine Selbst-Weiterleitung zugleich: Die eine steht nur im Filter der Ketten, die andere nur in dem der
    // Schleifen; die gemeldete Zahl muss trotzdem abrufbar sein (Rundreise in `probe`).
    let both = probe(|s| {
        for i in 0..10 {
            s.chain(HOST, &format!("kette{i}"));
        }
        let ids = s.many(1, HOST, "selbst", Kind::Ok);
        s.cycle(&ids);
        s.fill(1_000);
    });
    assert!(both.has("redirect_chains"));
}

// spec: AGENT-022
// spec: CRAWL-150
// acceptance: independent
#[test]
fn render_failures_from_1_percent_or_5_pages() {
    type Mark = fn(&mut Site, i64);
    let marks: [(&str, Mark); 4] = [
        ("fehlgeschlagen", |s, id| s.rendered(id, "failed")),
        ("abgestürzt", |s, id| s.rendered(id, "crashed")),
        ("load nie ausgelöst", |s, id| s.rendered(id, "timeout")),
        ("Wartegrenze", Site::wait_limit),
    ];
    for (name, mark) in marks {
        for (n, total, expected) in [
            (1, 200, false),
            (2, 200, true),
            (4, 1_000, false),
            (5, 1_000, true),
        ] {
            let diag = probe(|s| {
                s.rendering();
                for id in s.many(n, HOST, "js", Kind::Ok) {
                    mark(s, id);
                }
                for id in s.many(20, HOST, "gerendert", Kind::Ok) {
                    s.rendered(id, "ok");
                }
                s.fill(total);
            });
            assert_eq!(
                diag.has("render_failures"),
                expected,
                "{name}: {n} von {total}"
            );
            if expected {
                assert_eq!(diag.urls("render_failures"), n as u64, "{name}");
            }
        }
    }
    // Die drei Auslöser zählen zusammen.
    let mixed = probe(|s| {
        let ids = s.many(5, HOST, "js", Kind::Ok);
        s.rendered(ids[0], "failed");
        s.rendered(ids[1], "crashed");
        s.rendered(ids[2], "timeout");
        s.wait_limit(ids[3]);
        s.wait_limit(ids[4]);
        s.fill(1_000);
    });
    assert_eq!(mixed.urls("render_failures"), 5);
}

// spec: AGENT-022
// spec: TECH-102
// acceptance: independent
#[test]
fn blocked_resources_from_one_page() {
    let run = |reason: &str| {
        probe(|s| {
            let id = s.many(1, HOST, "js", Kind::Ok)[0];
            s.blocked_resource(id, reason);
            s.fill(1_000);
        })
    };
    let diag = run("robots");
    assert_eq!(diag.urls("blocked_resources"), 1);
    assert_eq!(diag.severity("blocked_resources"), "low");
    // TECH-102 zählt nur Sperren durch robots.txt.
    assert!(!run("error").has("blocked_resources"));
    let none = probe(|s| {
        let id = s.many(1, HOST, "js", Kind::Ok)[0];
        s.rendered(id, "ok");
        s.fill(100);
    });
    assert!(!none.has("blocked_resources"));
}

// spec: AGENT-022
// acceptance: independent
#[test]
fn limit_reached_only_for_a_limit_and_with_the_queue_size() {
    let run = |reason: &'static str| {
        probe(|s| {
            s.many(7, HOST, "wartet", Kind::Queued);
            s.fill(100);
            s.end_reason = reason;
        })
    };
    // Die Rundreise prüft, dass der Report „Queued URLs“ so viele Zeilen hat wie gemeldet.
    let diag = run("limit_reached");
    let metrics = &diag.finding("limit_reached")["metrics"];
    assert!(
        metrics
            .as_object()
            .unwrap()
            .values()
            .any(|v| *v == json!(7)),
        "Restwarteschlange 7 fehlt: {metrics}"
    );
    assert!(!run("stopped").has("limit_reached"));
    let finished = probe(|s| s.fill(100));
    assert!(!finished.has("limit_reached"));
}

// spec: AGENT-022
// spec: INTEG-085
// acceptance: independent
#[test]
fn scope_excluded_from_20_percent_of_the_found_targets() {
    // 500 gefundene Ziele samt Start-URL; 99 bleiben mit und ohne Start-URL im Nenner unter 20 %.
    let run = |n: usize, reason: &'static str| {
        probe(|s| {
            s.many(n, HOST, "aus", Kind::Skipped(reason));
            s.fill(500);
        })
    };
    for reason in ["excluded", "not_included", "outside_scope", "position_rule"] {
        assert!(!run(99, reason).has("scope_excluded"), "99: {reason}");
        let diag = run(100, reason);
        assert!(diag.has("scope_excluded"), "100: {reason}");
        assert_eq!(diag.urls("scope_excluded"), 100, "{reason}");
    }
    // Nicht durch Include/Exclude, Positionsregeln oder Bereichsgrenzen übersprungen.
    for reason in ["nofollow", "crawl_disabled", "depth_limit"] {
        assert!(!run(200, reason).has("scope_excluded"), "{reason}");
    }
    let mixed = probe(|s| {
        s.many(40, HOST, "a", Kind::Skipped("excluded"));
        s.many(30, HOST, "b", Kind::Skipped("position_rule"));
        s.many(30, HOST, "c", Kind::Skipped("outside_scope"));
        s.fill(500);
    });
    assert_eq!(mixed.urls("scope_excluded"), 100);
}

// spec: AGENT-022
// acceptance: independent
#[test]
fn severity_changes_at_5_and_20_percent_and_the_start_url_is_always_high() {
    for (n, expected) in [(4, "low"), (5, "medium"), (19, "medium"), (20, "high")] {
        for (code, kind) in [
            ("connection_errors", Kind::Refused),
            ("timeouts", Kind::ConnectTimeout),
            ("throttled", Kind::Code(429)),
        ] {
            let diag = among(n, 100, kind);
            assert_eq!(diag.severity(code), expected, "{code}: {n} von 100");
        }
    }
    assert_eq!(
        among(19, 100, Kind::Robots).severity("robots_blocked"),
        "medium"
    );
    assert_eq!(
        among(20, 100, Kind::Robots).severity("robots_blocked"),
        "high"
    );
    // Betroffen ist die Start-URL selbst: `high`, obwohl der Anteil unter 5 % liegt.
    for (code, kind) in [
        ("connection_errors", Kind::Refused),
        ("timeouts", Kind::ConnectTimeout),
        ("throttled", Kind::Code(503)),
    ] {
        let diag = probe_from(Site::starting(kind), |s| {
            s.many(1, HOST, "x", kind);
            s.fill(100);
        });
        assert_eq!(diag.urls(code), 2, "{code}");
        assert_eq!(diag.severity(code), "high", "{code}");
    }
    let share = among(20, 100, Kind::Refused);
    let percent = &share.finding("connection_errors")["metrics"]["share_percent"];
    assert_eq!(percent.as_f64(), Some(20.0));
}

// spec: AGENT-022
// acceptance: independent
#[test]
fn percentages_use_internal_urls_absolute_numbers_use_all() {
    let external = |n: usize, code: &str, kind: Kind| {
        let diag = probe(|s| {
            for i in 0..n {
                s.external(&format!("http://extern{i}.test/"), kind);
            }
            s.fill(100);
        });
        diag.has(code)
    };
    for (code, kind) in [
        ("connection_errors", Kind::Dns),
        ("timeouts", Kind::ConnectTimeout),
        ("auth_required", Kind::Code(403)),
    ] {
        // 9 externe Fehler: keine interne URL betroffen und absolut unter 10.
        assert!(!external(9, code, kind), "9 externe: {code}");
        assert!(external(10, code, kind), "10 externe: {code}");
    }
    // Externe URLs vergrößern den Nenner nicht: 5 von 100 internen bleiben 5 %.
    let diag = probe(|s| {
        s.many(5, HOST, "zu", Kind::Robots);
        s.fill(100);
        for i in 0..200 {
            s.external(&format!("http://extern.test/{i}"), Kind::Ok);
        }
    });
    assert!(diag.has("robots_blocked"));
    assert_eq!(diag.severity("robots_blocked"), "medium");
}
