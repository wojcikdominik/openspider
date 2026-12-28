//! Maßnahmenplan auf der Kommandozeile in vier Formaten (08 AI-107, 06 OUT-194): `--export-format md|html|pdf|docx` gilt nur
//! für `AI:Action Plan`. Der Plan stammt aus `tests/fixtures/ai/audit/plan.json`; kein Test stellt eine KI-Anfrage.
mod common;

use std::io::Read;
use std::path::PathBuf;

use common::{file_names, resolve, site, Env, Run};
use os_store::{CrawlFile, OpenMode};
use os_testsite::TestSite;

const PLAN: &str = "AI:Action Plan";
const FAST: &str = "robots.retries=0";

fn repo(rel: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(rel);
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    text.replace("\r\n", "\n")
}

/// Datenordner mit einem gespeicherten Crawl; der Schalter „KI“ ist an.
struct Setup {
    env: Env,
    site: TestSite,
    crawl: PathBuf,
}

impl Setup {
    async fn new(with_plan: bool) -> Setup {
        let env = Env::new();
        let mut settings = os_model::settings::AppSettings::load(env.home.path()).unwrap();
        settings.ai_app.preview_enabled = true;
        settings.save(env.home.path()).unwrap();
        let site = site("out-basic-site").await;
        let args = [
            "--crawl",
            "http://site.test/",
            "--resolve",
            &resolve(&site),
            "--set",
            FAST,
        ];
        let run = env
            .run_async(args.iter().map(|a| a.to_string()).collect())
            .await;
        assert_eq!(run.code, 0, "{}", run.dump());
        let crawl = env.crawl_files().pop().expect("Crawl-Datei");
        if with_plan {
            let file = CrawlFile::open(&crawl, OpenMode::ReadWrite).unwrap();
            let plan = repo("tests/fixtures/ai/audit/plan.json");
            file.set_meta(os_model::ai::audit::PLAN_META_KEY, &plan)
                .unwrap();
        }
        Setup { env, site, crawl }
    }

    /// Lädt den Crawl und schreibt nach `folder`; `chromium` ersetzt den Browser.
    fn load(&self, folder: &str, args: &[&str], chromium: Option<&str>) -> (Run, PathBuf) {
        let out = self.env.work.path().join(folder);
        let mut cmd = self.env.command();
        cmd.arg("--load-crawl").arg(&self.crawl);
        cmd.arg("--output-folder").arg(&out).args(args);
        if let Some(path) = chromium {
            cmd.env("OPENSPIDER_CHROMIUM", path);
        }
        (Run::from_output(cmd.output().unwrap()), out)
    }

    fn save(&self, folder: &str, args: &[&str]) -> (Run, PathBuf) {
        self.load(folder, &[&["--save-report", PLAN], args].concat(), None)
    }

    fn missing_browser(&self) -> String {
        let path = self.env.work.path().join("kein-chromium");
        path.display().to_string()
    }
}

/// Text ohne Auszeichnung, Zeichenverweise und Leerraum.
fn plain(markup: &str) -> String {
    let mut text = String::new();
    let mut in_tag = false;
    for c in markup.chars() {
        match c {
            '<' => in_tag = true,
            '>' => in_tag = false,
            c if !in_tag && !c.is_whitespace() => text.push(c),
            _ => {}
        }
    }
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&#39;", "'")
        .replace("&quot;", "\"")
        .replace("&amp;", "&")
}

fn body(html: &str) -> &str {
    let start = html.find("<body").expect("body");
    &html[start..]
}

fn document_xml(path: &std::path::Path) -> String {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    let mut xml = String::new();
    let mut part = zip.by_name("word/document.xml").unwrap();
    part.read_to_string(&mut xml).unwrap();
    xml
}

// spec: AI-107 [M4]
// spec: OUT-194 [M4]
// Markdown (Standard und ausdrücklich), HTML und DOCX enthalten dieselben Maßnahmen in derselben Reihenfolge mit denselben Zahlen.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn every_format_has_the_same_actions_in_the_same_order() {
    let s = Setup::new(true).await;
    let golden = repo("tests/golden/ai/action-plan.md");
    // Formate für Tabellen lassen den Plan bei Markdown.
    for (folder, args) in [
        ("standard", &[][..]),
        ("md", &["--export-format", "MD"][..]),
        ("csv", &["--export-format", "csv"][..]),
        ("xlsx", &["--export-format", "xlsx"][..]),
        ("xls", &["--export-format", "xls"][..]),
    ] {
        let (run, out) = s.save(folder, args);
        assert_eq!(run.code, 0, "{folder}: {}", run.dump());
        assert_eq!(file_names(&out), ["ai_action_plan.md"], "{folder}");
        let saved = std::fs::read_to_string(out.join("ai_action_plan.md")).unwrap();
        assert_eq!(saved, golden, "{folder}");
    }

    let (run, out) = s.save("html", &["--export-format", "html"]);
    assert_eq!(run.code, 0, "{}", run.dump());
    assert_eq!(file_names(&out), ["ai_action_plan.html"]);
    let html = std::fs::read_to_string(out.join("ai_action_plan.html")).unwrap();
    // Ohne Logo und Farbe; die Golden-Datei zeigt beides und gehört zu `os-export`.
    let plan = serde_json::from_str(&repo("tests/fixtures/ai/audit/plan.json")).unwrap();
    let expected = os_export::ai_report::to_html(&plan, &Default::default());
    assert_eq!(html, expected);

    let (run, out) = s.save("docx", &["--export-format", "docx"]);
    assert_eq!(run.code, 0, "{}", run.dump());
    assert_eq!(file_names(&out), ["ai_action_plan.docx"]);
    let docx = plain(&document_xml(&out.join("ai_action_plan.docx")));

    // Markdown maskiert Sonderzeichen mit `\`.
    let texts = [
        (
            "md",
            plain(&golden.replace("\\<", "&lt;").replace("\\>", "&gt;")),
        ),
        ("html", plain(body(&html))),
        ("docx", docx),
    ];
    for (format, text) in &texts {
        let mut from = 0;
        for mark in [
            "Kurzfazit",
            "Kennzahlen",
            "Titel<script>alert(1)</script>ergänzen",
            "Titelschreiben",
            "H1:Missing",
            "H1ergänzen.",
            "Anhang",
        ] {
            let at = text[from..].find(mark);
            from +=
                at.unwrap_or_else(|| panic!("{format}: {mark} fehlt oder steht falsch: {text}"));
        }
        // Zahl aus dem Platzhalter `{{count:page-titles-missing}}`.
        assert!(text.contains("1.237Titelschreiben"), "{format}: {text}");
    }
}

// Echte Browsertests sind Pflicht; ohne Chromium schlägt der Test fehl.
// spec: AI-107 [M4]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn requires_chromium_writes_the_plan_as_pdf() {
    let s = Setup::new(true).await;
    let (run, out) = s.save("pdf", &["--export-format", "pdf"]);
    assert_eq!(run.code, 0, "{}", run.dump());
    assert_eq!(file_names(&out), ["ai_action_plan.pdf"]);
    let pdf = std::fs::read(out.join("ai_action_plan.pdf")).unwrap();
    assert!(pdf.starts_with(b"%PDF-"));
    // Lesezeichen in der Reihenfolge des Plans; Chromium schreibt ASCII-Titel im Klartext.
    let find = |needle: &str| {
        pdf.windows(needle.len())
            .position(|w| w == needle.as_bytes())
            .unwrap_or_else(|| panic!("{needle} fehlt"))
    };
    find("/Outlines");
    find("/Font");
    let places = ["Kurzfazit", "Kennzahlen", "2. H1: Missing", "Anhang"]
        .map(|title| find(&format!("/Title ({title})")));
    assert!(places.is_sorted(), "{places:?}");
}

// spec: AI-107 [M4]
// Ohne Chromium: klare Meldung und keine Datei; die übrigen Formate brauchen keinen Browser.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_missing_chromium_is_named() {
    let s = Setup::new(true).await;
    let browser = s.missing_browser();
    let report = ["--save-report", PLAN, "--export-format"];
    let (run, out) = s.load("pdf", &[&report[..], &["pdf"]].concat(), Some(&browser));
    assert_eq!(run.code, 4, "{}", run.dump());
    for part in [PLAN, "Chromium fehlt", "--install-browser"] {
        assert!(run.stderr.contains(part), "{part}: {}", run.dump());
    }
    assert!(file_names(&out).is_empty());
    let (run, out) = s.load("docx", &[&report[..], &["docx"]].concat(), Some(&browser));
    assert_eq!(run.code, 0, "{}", run.dump());
    assert_eq!(file_names(&out), ["ai_action_plan.docx"]);
}

// spec: AI-107 [M4]
// Soll der Aufruf den Plan erst erstellen, endet er ohne Chromium vor dem ersten Abruf.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_missing_chromium_stops_the_run_before_it_costs_anything() {
    let s = Setup::new(false).await;
    let before = s.site.total_requests();
    let mut cmd = s.env.command();
    cmd.args(["--crawl", "http://site.test/", "--resolve"]);
    cmd.arg(resolve(&s.site)).args(["--set", "ai.enabled=true"]);
    cmd.args(["--ai-tasks", "audit-summary", "--ai-consent"]);
    cmd.args(["--api-budget", "1", "--save-report", PLAN]);
    cmd.args(["--export-format", "pdf", "--output-folder"]);
    cmd.arg(s.env.out());
    cmd.env("OPENSPIDER_CHROMIUM", s.missing_browser());
    let run = Run::from_output(cmd.output().unwrap());
    assert_eq!(run.code, 2, "{}", run.dump());
    let message = "PDF des Maßnahmenplans: err-chromium-missing";
    assert!(run.stderr.contains(message), "{}", run.dump());
    assert_eq!(s.site.total_requests(), before);
    assert!(!s.env.out().exists());
}

// spec: OUT-194 [M4]
// Ein Crawl ohne Plan ergibt in jedem Format dieselbe Warnung, keinen Abbruch und keine Datei; `--strict` → 4.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_crawl_without_a_plan_warns_in_every_format() {
    let s = Setup::new(false).await;
    let browser = s.missing_browser();
    for format in ["md", "html", "pdf", "docx"] {
        for (strict, code) in [(false, 0), (true, 4)] {
            let mut args = vec!["--save-report", PLAN, "--export-format", format];
            args.extend(strict.then_some("--strict"));
            let folder = format!("{format}-{strict}");
            let (run, out) = s.load(&folder, &args, Some(&browser));
            assert_eq!(run.code, code, "{folder}: {}", run.dump());
            let warning = "report 'AI:Action Plan' requires an AI audit summary";
            assert!(run.stderr.contains(warning), "{folder}: {}", run.dump());
            assert!(file_names(&out).is_empty(), "{folder}");
        }
    }
}

// spec: OUT-194 [M4]
// spec: OUT-195
// Ein Format des Plans verändert die übrigen Dateien nicht: Sie sind dieselben CSV-Dateien wie ohne Angabe.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn other_exports_stay_csv_next_to_the_plan() {
    let s = Setup::new(true).await;
    let tabs = ["--export-tabs", "Internal:All"];
    let (run, plain) = s.load("ohne", &tabs, None);
    assert_eq!(run.code, 0, "{}", run.dump());
    let (run, mixed) = s.save("mit", &[&tabs[..], &["--export-format", "html"]].concat());
    assert_eq!(run.code, 0, "{}", run.dump());
    assert_eq!(
        file_names(&mixed),
        ["ai_action_plan.html", "internal_all.csv"]
    );
    let read = |dir: &PathBuf| std::fs::read(dir.join("internal_all.csv")).unwrap();
    assert_eq!(read(&mixed), read(&plain));
    let hint = "--export-format html gilt nur für 'AI:Action Plan'";
    assert!(run.dump().contains(hint), "{}", run.dump());
}

// spec: OUT-194 [M4]
// spec: OUT-195
// Unbekannte Formate und Planformate ohne den Report enden vor der Arbeit mit Exit-Code 2 und den gültigen Werten.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn unknown_and_misplaced_formats_are_refused() {
    let s = Setup::new(true).await;
    let tabs = ["--export-tabs", "Internal:All", "--export-format"];
    for (args, parts) in [
        (
            ["--save-report", PLAN, "--export-format", "odt"].to_vec(),
            ["'odt'", "csv, xls, xlsx, gsheet", "md, html, pdf, docx"],
        ),
        (
            [&tabs[..], &["docx"]].concat(),
            ["docx gilt nur für", PLAN, "csv, xls, xlsx, gsheet"],
        ),
    ] {
        let (run, out) = s.load("falsch", &args, None);
        assert_eq!(run.code, 2, "{}", run.dump());
        for part in parts {
            assert!(run.stderr.contains(part), "{part}: {}", run.dump());
        }
        assert!(!out.exists());
    }
}
