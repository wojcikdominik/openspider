//! Unabhängige Abnahme fix-segment-busy, zweite Runde (os-analyze): CRAWL-134, Nachtrag 29.11.2026, Regel (1) „… verwendet
//! die zum Aufruf in der Crawl-Datei gespeicherten Segmentregeln; eine ältere Regel wird nie in die Konfiguration
//! zurückgeschrieben“ zusammen mit Regel (2) „wartet die Zuordnung auf die Sperre“: Schreibt eine zweite Verbindung,
//! während die Zuordnung an ihrer Schreibsperre wartet, eine neue Regel fest, verwendet die Zuordnung diese Regel, und
//! die Konfiguration enthält danach die neue Regel. Auslegung des Orchestrators (Auftrag zweite Runde, 30.11.2026).
//!
//! Nur öffentliche Funktionen, die es schon vor der Nacharbeit gab (`refresh_current`, `save`, `observe`), damit die
//! Gegenprobe gegen `9312ae5a` kompiliert; die neuen Funktionen prüft `acceptance_fix_segment_busy_rules_current.rs`.
//! Fixture: `tests/fixtures/acceptance-fix-segment-busy/shop.sql`.
//!
//! Steuerung: Der Busy-Handler der wartenden Verbindung meldet das Warten und versucht die Sperre erst wieder, wenn die
//! zweite Verbindung alle ihre Schreibschritte festgeschrieben hat. Wartet der Aufruf gar nicht, gibt die zweite
//! Verbindung nach seinem Ende frei. Ausnahme: die headless Live-Zuordnung (eigene Verbindung), siehe dort.
// acceptance: independent
mod acceptance_fix_segment_busy_rules_support;

use std::time::{Duration, Instant};

use acceptance_fix_segment_busy_rules_support::*;
use os_analyze::segments;
use os_model::CancelToken;

/// Ausgangslage: Segment „Shop“ = Adresse enthält `/produkt/`, aktuell zugeordnet.
fn fresh_produkt(file: &os_store::CrawlFile) {
    write_rules(file, vec![segment("Shop", "/produkt/")]);
    segments::refresh_current(file, &CancelToken::new()).unwrap();
}

// spec: CRAWL-134
#[test]
fn refresh_current_uses_the_rule_committed_while_it_waited_fresh_at_call() {
    let dir = tempfile::tempdir().unwrap();
    let (path, file) = shop(dir.path());
    fresh_produkt(&file);
    assert_rules(&path, &[("Shop", "/produkt/")], "Ausgangslage");

    let gate = install_gate(file.conn());
    let holder = hold(
        &path,
        Writer::in_lock(|f| write_rules(f, vec![segment("Shop", "/blog/")])),
        gate.clone(),
    );
    let result = segments::refresh_current(&file, &CancelToken::new());
    gate.finish();
    let waited = holder.join().unwrap();
    result.unwrap();
    assert_rules(&path, &[("Shop", "/blog/")], "nach dem Warten");
    assert!(waited, "die Zuordnung hat an der Sperre gewartet");
}

// spec: CRAWL-134
#[test]
fn refresh_current_uses_the_rule_committed_while_it_waited_stale_at_call() {
    let dir = tempfile::tempdir().unwrap();
    let (path, file) = shop(dir.path());
    fresh_produkt(&file);
    // Zum Aufruf veraltet: Regel B festgeschrieben, Zuordnung noch nach A; während des Wartens wird C festgeschrieben.
    write_rules(&file, vec![segment("Shop", "/kategorie/")]);

    let gate = install_gate(file.conn());
    let holder = hold(
        &path,
        Writer::in_lock(|f| write_rules(f, vec![segment("Shop", "/blog/")])),
        gate.clone(),
    );
    let result = segments::refresh_current(&file, &CancelToken::new());
    gate.finish();
    holder.join().unwrap();
    result.unwrap();
    assert_rules(&path, &[("Shop", "/blog/")], "C, nie B");
}

// spec: CRAWL-134
#[test]
fn refresh_current_after_the_rule_was_removed_while_it_waited() {
    let dir = tempfile::tempdir().unwrap();
    let (path, file) = shop(dir.path());
    fresh_produkt(&file);

    let gate = install_gate(file.conn());
    let holder = hold(
        &path,
        Writer::in_lock(|f| write_rules(f, Vec::new())),
        gate.clone(),
    );
    let result = segments::refresh_current(&file, &CancelToken::new());
    gate.finish();
    holder.join().unwrap();
    result.unwrap();
    assert_rules(&path, &[], "Regel entfernt");
}

// spec: CRAWL-134
#[test]
fn refresh_current_after_two_changes_while_it_waited_uses_the_last() {
    let dir = tempfile::tempdir().unwrap();
    let (path, file) = shop(dir.path());
    fresh_produkt(&file);

    // A → B (in der gehaltenen Sperre) → C (eigene Transaktion danach), der Wartende steht die ganze Zeit an.
    let gate = install_gate(file.conn());
    let holder = hold(
        &path,
        Writer {
            before: Box::new(|_| {}),
            in_lock: Box::new(|f| write_rules(f, vec![segment("Shop", "/kategorie/")])),
            after: Box::new(|f| write_rules(f, vec![segment("Shop", "/blog/")])),
        },
        gate.clone(),
    );
    let result = segments::refresh_current(&file, &CancelToken::new());
    gate.finish();
    holder.join().unwrap();
    result.unwrap();
    assert_rules(&path, &[("Shop", "/blog/")], "am Ende C, nie A oder B");
}

// spec: CRAWL-134
#[test]
fn save_with_the_users_rule_while_another_rule_is_committed_is_consistent() {
    let dir = tempfile::tempdir().unwrap();
    let (path, file) = shop(dir.path());
    fresh_produkt(&file);

    // `segment.save` übergibt die Regel des Nutzers. Die Spec sagt nicht, welche Regel gilt, wenn zwei Speicherungen
    // zusammentreffen (Bericht, Unklarheit); geprüft wird: die Speicherung gelingt nach dem Warten, Konfiguration,
    // Definitionen und Zuordnung gehören zur selben Regel, und es ist die zuletzt festgeschriebene (die des Nutzers).
    let gate = install_gate(file.conn());
    let holder = hold(
        &path,
        Writer::in_lock(|f| write_rules(f, vec![segment("Shop", "/blog/")])),
        gate.clone(),
    );
    let users = with_rules(&file, vec![segment("Shop", "/kategorie/")]);
    let result = segments::save(&file, &users, "[]", &CancelToken::new());
    gate.finish();
    holder.join().unwrap();
    result.unwrap();
    assert_rules(&path, &[("Shop", "/kategorie/")], "Speicherung des Nutzers");
}

// spec: CRAWL-134
#[test]
fn headless_live_assignment_uses_the_rule_committed_while_it_waited() {
    let dir = tempfile::tempdir().unwrap();
    let (path, file) = shop(dir.path());
    fresh_produkt(&file);
    drop(file);
    let cancel = CancelToken::new();
    let observer = segments::observe(path.clone(), cancel.clone()).unwrap();

    // B wird festgeschrieben (die Live-Zuordnung ist damit veraltet), unmittelbar danach hält die zweite Verbindung
    // die Sperre und schreibt C. Die Live-Zuordnung hat eine eigene Verbindung (kein Busy-Handler des Tests); die
    // Sperre bleibt 1,5 s gehalten (Takt der Live-Zuordnung 250 ms, Wartezeit 5 s).
    let gate = std::sync::Arc::new(Gate::default());
    let holder = hold_timed(
        &path,
        Writer {
            before: Box::new(|f| write_rules(f, vec![segment("Shop", "/kategorie/")])),
            in_lock: Box::new(|f| write_rules(f, vec![segment("Shop", "/blog/")])),
            after: Box::new(|_| {}),
        },
        Duration::from_millis(1500),
        gate.clone(),
    );
    holder.join().unwrap();

    // Ende abwarten: Zuordnung nach der Regel der Konfiguration (Hängeschutz 20 s; das Ende ist ein Zustand, kein Takt).
    let start = Instant::now();
    loop {
        let s = snapshot(&path);
        if s.definitions == s.config && s.assignment == s.expected {
            break;
        }
        assert!(
            start.elapsed() < Duration::from_secs(20),
            "Live-Zuordnung kommt nicht zur Ruhe"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
    // Zwei weitere Takte: es wird nichts mehr umgeschrieben.
    std::thread::sleep(Duration::from_millis(600));
    drop(observer);
    assert_rules(
        &path,
        &[("Shop", "/blog/")],
        "Live-Zuordnung nach dem Warten",
    );
}

// spec: CRAWL-134
/// Messung zu Punkt 4 des Auftrags (keine Erwartung aus der Spec, daher `#[ignore]`): Ist die Zuordnung aktuell, wie
/// verhält sich `refresh_current` an einer fremden Sperre, die länger als die Wartezeit (hier 150 ms) gehalten wird?
#[test]
#[ignore = "Benchmark: Messung der Wartezeit unter fremder Schreibsperre, keine Spec-Erwartung"]
fn probe_refresh_current_with_nothing_to_do_under_a_long_foreign_lock() {
    let dir = tempfile::tempdir().unwrap();
    let (path, file) = shop(dir.path());
    fresh_produkt(&file);
    file.conn()
        .busy_timeout(Duration::from_millis(150))
        .unwrap();
    let gate = std::sync::Arc::new(Gate::default());
    let holder = hold_timed(
        &path,
        Writer::in_lock(|f| {
            f.set_meta("acceptance.fix_segment_busy", "gehalten")
                .unwrap()
        }),
        Duration::from_secs(30),
        gate.clone(),
    );
    let started = Instant::now();
    let result = segments::refresh_current(&file, &CancelToken::new());
    let elapsed = started.elapsed();
    gate.finish();
    holder.join().unwrap();
    println!("PROBE refresh_current (aktuell, fremde Sperre > Wartezeit 150 ms): {result:?} nach {elapsed:?}");
}
