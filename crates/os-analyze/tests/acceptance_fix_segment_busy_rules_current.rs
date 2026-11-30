//! Unabhängige Abnahme fix-segment-busy, zweite Runde (os-analyze): die mit der Nacharbeit neuen öffentlichen Funktionen
//! `reassign_current`, `reassign_current_if_stale` und `reassign_urls_current` (CRAWL-134, Nachtrag 29.11.2026, Regel (1)
//! und (2)): Die wartende Zuordnung verwendet die inzwischen festgeschriebene Regel und schreibt keine ältere zurück.
//! Kompiliert gegen den Stand vor der Nacharbeit nicht (die Funktionen gab es dort nicht).
// acceptance: independent
mod acceptance_fix_segment_busy_rules_support;

use acceptance_fix_segment_busy_rules_support::*;
use os_analyze::segments;
use os_model::{CancelToken, UrlId};

fn fresh_produkt(file: &os_store::CrawlFile) {
    write_rules(file, vec![segment("Shop", "/produkt/")]);
    segments::refresh_current(file, &CancelToken::new()).unwrap();
}

/// Führt `call` aus, während die zweite Verbindung die Sperre hält und darin `/blog/` festschreibt.
fn under_new_rule<T: std::fmt::Debug>(
    call: impl FnOnce(&os_store::CrawlFile) -> Result<T, segments::SegmentError>,
) {
    let dir = tempfile::tempdir().unwrap();
    let (path, file) = shop(dir.path());
    fresh_produkt(&file);
    let gate = install_gate(file.conn());
    let holder = hold(
        &path,
        Writer::in_lock(|f| write_rules(f, vec![segment("Shop", "/blog/")])),
        gate.clone(),
    );
    let result = call(&file);
    gate.finish();
    holder.join().unwrap();
    result.unwrap();
    assert_rules(&path, &[("Shop", "/blog/")], "nach dem Warten");
}

// spec: CRAWL-134
#[test]
fn reassign_current_uses_the_rule_committed_while_it_waited() {
    under_new_rule(|f| segments::reassign_current(f, &CancelToken::new()));
}

// spec: CRAWL-134
#[test]
fn reassign_current_if_stale_uses_the_rule_committed_while_it_waited() {
    under_new_rule(|f| {
        let n = segments::reassign_current_if_stale(f, &CancelToken::new())?;
        assert_eq!(n, INTERNAL);
        Ok(n)
    });
}

// spec: CRAWL-134
#[test]
fn reassign_urls_current_uses_the_rule_committed_while_it_waited() {
    under_new_rule(|f| {
        segments::reassign_urls_current(f, &[UrlId(2), UrlId(52)], &CancelToken::new())
    });
}
