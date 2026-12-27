//! 05 UI-145: Kosten der gemeinsamen Zählung (Overview, Issues, Filterzähler) je Tab an einer großen Crawl-Datei.
//!
//! `OS_COUNT_FILE=<datei> cargo test --release -p os-analyze --test overview_count_costs -- --ignored --nocapture`
//! nennt je Tab die Dauer, für Tabs ab 200 ms auch je Filter; `OS_COUNT_OUT=<json>` schreibt zusätzlich alle Zahlen (Vergleich zweier Stände).
use os_analyze::{tabs, views};
use os_store::{CrawlFile, OpenMode};
use std::time::Instant;

// spec: UI-145
#[test]
#[ignore = "Benchmark: Dauer der gemeinsamen Zählung je Tab, braucht OS_COUNT_FILE"]
fn count_costs_per_tab() {
    let path = std::env::var("OS_COUNT_FILE").expect("OS_COUNT_FILE");
    let file = CrawlFile::open(path.as_ref(), OpenMode::ReadOnly).unwrap();
    let cfg = file.config().unwrap();
    let registry = tabs::configured_for_file(&cfg, &file);
    let started = Instant::now();
    let summary = os_store::queries::app_support::overview_summary(file.conn()).unwrap();
    let mut costs = vec![(started.elapsed().as_millis(), "(summary)")];
    let mut counts = Vec::new();
    for tab in &registry {
        let started = Instant::now();
        counts.extend(views::filter_counts_in(std::slice::from_ref(tab), &file, &cfg).unwrap());
        let took = started.elapsed().as_millis();
        costs.push((took, tab.id));
        if took < 200 {
            continue;
        }
        for filter in &tab.filters {
            let mut single = tabs::configured_for_file(&cfg, &file)
                .into_iter()
                .find(|t| t.id == tab.id)
                .unwrap();
            single.filters.retain(|f| f.id == filter.id);
            let started = Instant::now();
            views::filter_counts_in(std::slice::from_ref(&single), &file, &cfg).unwrap();
            println!(
                "{:>7} ms  {} / {}",
                started.elapsed().as_millis(),
                tab.id,
                filter.id
            );
        }
    }
    costs.sort_unstable_by(|a, b| b.cmp(a));
    println!("Summe: {} ms", costs.iter().map(|c| c.0).sum::<u128>());
    for (ms, tab) in costs {
        println!("{ms:>7} ms  {tab}");
    }
    if let Ok(out) = std::env::var("OS_COUNT_OUT") {
        std::fs::write(out, serde_json::to_vec_pretty(&(summary, counts)).unwrap()).unwrap();
    }
}
