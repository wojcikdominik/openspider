//! M4-F02b (Klärung K4-89): Schalter „KI (Vorschau)“ der App-Einstellungen auf den Ausgabewegen der Kommandozeile
//! (05 UI-004, Nachtrag 29.11.2026). Schalter aus: `--save-report "Crawl Overview"`, `--bulk-export "Issues:All
//! Issues"`, Stapel/Preset (`--export-preset`) und der Vergleich (`--crawl-comparison`) nennen keinen KI-Tab und kein
//! KI-Issue, auch wenn die Crawl-Datei Ergebnisse einer früheren KI-Auswertung trägt; Schalter an: „AI Search“ und das
//! Issue `Invalid llms.txt` sind enthalten.
//!
//! Fixture: `out-basic-site` (lokale Testsite, `site.test`), gecrawlt mit Schalter aus; danach trägt die Crawl-Datei
//! die Marke `Invalid llms.txt` einer llms.txt-Prüfung (gespeichert mit `os_analyze::ai_search::llms_txt::save` wie
//! die Prüfung der App bei Schalter an). Kein KI-Anbieter, kein Netz außer der Testsite.
#[path = "ai_preview_exports_support.rs"]
mod support;

use std::path::Path;

use support::common::{column, file_names, read_csv, Env};
use support::{assert_no_ai, crawl, mark_invalid_llms, set_switch, site, texts_under, AI_TABS};

/// Abschnitte des Crawl Overview.
fn sections(path: &Path) -> Vec<String> {
    column(&read_csv(path), "Section")
}

fn export_args(path: &Path, out: &Path, extra: &[&str]) -> Vec<String> {
    let mut v = vec![
        "--load-crawl".to_string(),
        path.to_string_lossy().into_owned(),
        "--output-folder".to_string(),
        out.to_string_lossy().into_owned(),
        "--overwrite".to_string(),
    ];
    v.extend(extra.iter().map(|s| s.to_string()));
    v
}

// spec: UI-004 [M4]
// spec: UI-064
// Nachtrag 29.11.2026 (K4-89), erstes [M4]-Kriterium: Schalter aus → `--save-report "Crawl Overview"` und
// `--bulk-export "Issues:All Issues"` ohne KI-Tab und KI-Issue; Schalter an → „AI Search“ und `Invalid llms.txt`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn save_report_and_issues_export_hide_ai_tabs_while_the_switch_is_off() {
    let site = site("out-basic-site").await;
    let env = Env::new();
    let path = crawl(&env, &site, &[]).await;
    mark_invalid_llms(&path);
    let flags = [
        "--save-report",
        "Crawl Overview",
        "--bulk-export",
        "Issues:All Issues",
    ];

    let off = env.work.path().join("off");
    let run = env.run_async(export_args(&path, &off, &flags)).await;
    assert_eq!(run.code, 0, "{}", run.dump());
    let s = sections(&off.join("crawl_overview.csv"));
    assert!(s.iter().any(|s| s == "Internal"), "{s:?}");
    for tab in AI_TABS {
        assert!(
            !s.iter().any(|x| x == tab),
            "{tab} im Crawl Overview: {s:?}"
        );
    }
    assert!(file_names(&off.join("issues")).contains(&"issues_overview.csv".to_string()));
    assert_no_ai(&texts_under(&off));

    set_switch(&env, true);
    let on = env.work.path().join("on");
    let run = env.run_async(export_args(&path, &on, &flags)).await;
    assert_eq!(run.code, 0, "{}", run.dump());
    let rows = read_csv(&on.join("crawl_overview.csv"));
    assert!(
        rows.iter()
            .any(|r| r[0] == "AI Search" && r[1] == "Invalid llms.txt" && r[2] == "1"),
        "{rows:?}"
    );
    let issues = file_names(&on.join("issues"));
    assert!(
        issues
            .iter()
            .any(|n| n.contains("ai_search_invalid_llms_txt")),
        "{issues:?}"
    );
    let names = column(
        &read_csv(&on.join("issues").join("issues_overview.csv")),
        "Issue Name",
    );
    assert!(names.iter().any(|n| n.contains("llms.txt")), "{names:?}");
}

// spec: UI-004 [M4]
// spec: OUT-203
// Nachtrag 29.11.2026 (K4-89): Stapel und Presets – dieselben Einträge über `--export-preset` (Stapel gegen einen
// Lesestand, OUT-075/OUT-007) ohne KI-Tab bei Schalter aus, mit „AI Search“ bei Schalter an.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_export_preset_hides_ai_tabs_while_the_switch_is_off() {
    let site = site("out-basic-site").await;
    let env = Env::new();
    let path = crawl(&env, &site, &[]).await;
    mark_invalid_llms(&path);
    let preset = env.work.path().join("f02b.ospreset");
    std::fs::write(
        &preset,
        "name = \"f02b\"\n\n[[items]]\nkind = \"report\"\nname = \"Crawl Overview\"\n\n\
         [[items]]\nkind = \"bulk\"\nname = \"Issues:All Issues\"\n",
    )
    .unwrap();
    let flags = ["--export-preset", preset.to_str().unwrap()];

    let off = env.work.path().join("off");
    let run = env.run_async(export_args(&path, &off, &flags)).await;
    assert_eq!(run.code, 0, "{}", run.dump());
    let text = texts_under(&off);
    assert!(text.contains("Internal"), "{text}");
    assert_no_ai(&text);

    set_switch(&env, true);
    let on = env.work.path().join("on");
    let run = env.run_async(export_args(&path, &on, &flags)).await;
    assert_eq!(run.code, 0, "{}", run.dump());
    let text = texts_under(&on);
    assert!(text.contains("AI Search"), "{text}");
    assert!(text.contains("Invalid llms.txt"), "{text}");
}

// spec: UI-004 [M4]
// spec: OUT-142
// Nachtrag 29.11.2026 (K4-89): Vergleich auf der Kommandozeile (`--crawl-comparison`, Crawl Overview im
// Vergleichsmodus) ohne KI-Tab bei Schalter aus, mit „AI Search“ bei Schalter an.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_crawl_comparison_hides_ai_tabs_while_the_switch_is_off() {
    let site = site("out-basic-site").await;
    let env = Env::new();
    let first = crawl(&env, &site, &[]).await;
    let second = crawl(&env, &site, &[]).await;
    mark_invalid_llms(&first);
    mark_invalid_llms(&second);
    let args = |out: &Path| -> Vec<String> {
        vec![
            "--crawl-comparison".to_string(),
            first.to_string_lossy().into_owned(),
            second.to_string_lossy().into_owned(),
            "--save-report".to_string(),
            "Crawl Overview".to_string(),
            "--output-folder".to_string(),
            out.to_string_lossy().into_owned(),
            "--overwrite".to_string(),
        ]
    };

    let off = env.work.path().join("off");
    let run = env.run_async(args(&off)).await;
    assert_eq!(run.code, 0, "{}", run.dump());
    let text = texts_under(&off);
    assert!(text.contains("Internal"), "{text}");
    assert_no_ai(&text);

    set_switch(&env, true);
    let on = env.work.path().join("on");
    let run = env.run_async(args(&on)).await;
    assert_eq!(run.code, 0, "{}", run.dump());
    let text = texts_under(&on);
    assert!(text.contains("AI Search"), "{text}");
    assert!(text.contains("Invalid llms.txt"), "{text}");
}
