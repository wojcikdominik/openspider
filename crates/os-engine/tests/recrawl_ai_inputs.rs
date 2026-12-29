//! „Neu crawlen“ und „Entfernen“ mit gespeicherten KI-Eingaben (08 AI-032, „Neu crawlen“, 23.12.2026; CRAWL-131): Der
//! Eintrag der URL wird ersetzt, erstmals angelegt bzw. gelöscht; andere Seiten bleiben, die KI-Warteschlange beginnt nicht.
#[path = "lifecycle_support.rs"]
mod support;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use os_engine::{recrawl_urls, remove_urls, EngineDeps};
use os_model::ai::hook::{AiQueue, AiQueueSession, AiQueueStart};
use os_model::UrlId;
use os_store::ai::inputs::{self, StoredInputs};
use os_store::{CrawlFile, OpenMode};
use support::*;

/// Steht für den eingeschalteten Schalter; eine Sitzung (und damit ein KI-Request) darf nie beginnen.
struct NoSession;

impl AiQueue for NoSession {
    fn begin(&self, _: AiQueueStart) -> Option<Arc<dyn AiQueueSession>> {
        panic!("„Neu crawlen“ beginnt keine Sitzung der KI-Warteschlange");
    }
}

fn page(dir: &Path, name: &str, lang: &str, text: &str) {
    std::fs::write(
        dir.join(name),
        format!(
            "<!doctype html><html lang=\"{lang}\"><head><title>{name}</title></head><body><nav><a href=\"/\">Start</a> \
             <a href=\"/a.html\">A</a> <a href=\"/b.html\">B</a> <a href=\"/c.html\">C</a></nav><main><h1>{name}</h1>\
             <h2>Teil {text}</h2><p>{text}</p></main></body></html>"
        ),
    )
    .unwrap();
}

struct Crawled {
    dir: tempfile::TempDir,
    site: os_testsite::TestSite,
    _work: tempfile::TempDir,
    path: PathBuf,
}

/// Gecrawlte Site aus vier Seiten; `/a.html` und `/b.html` mit gespeicherten Eingaben, `/c.html` ohne.
async fn crawled(store_inputs: bool) -> Crawled {
    let dir = tempfile::tempdir().unwrap();
    for name in ["index.html", "a.html", "b.html", "c.html"] {
        page(dir.path(), name, "de", "alter Text");
    }
    let site = start_site(dir.path()).await;
    let work = tempfile::tempdir().unwrap();
    let path = crawl_file_in(&work, "crawl.ospider");
    let mut cfg = config_for(&site, 2);
    cfg.ai.store_inputs = os_model::config::DefaultOn(store_inputs);
    run_to_end(start(cfg, &path, deps()).await).await;
    let c = Crawled {
        dir,
        site,
        _work: work,
        path,
    };
    let file = CrawlFile::open(&c.path, OpenMode::ReadWrite).unwrap();
    for name in ["/a.html", "/b.html"] {
        let old = StoredInputs {
            page_text: Some("alter Text".into()),
            h2: vec!["Teil alter Text".into()],
            html_lang: Some("de".into()),
            ..StoredInputs::default()
        };
        inputs::write(file.conn(), c.id(name).0, &old).unwrap();
    }
    c
}

impl Crawled {
    fn id(&self, path: &str) -> UrlId {
        let file = CrawlFile::open(&self.path, OpenMode::ReadOnly).unwrap();
        UrlId(
            file.conn()
                .query_row("SELECT id FROM urls WHERE url = ?1", [url(path)], |r| {
                    r.get(0)
                })
                .unwrap_or_else(|e| panic!("{path}: {e}")),
        )
    }

    fn stored(&self) -> BTreeMap<i64, StoredInputs> {
        let file = CrawlFile::open(&self.path, OpenMode::ReadOnly).unwrap();
        inputs::read_all(file.conn()).unwrap()
    }

    async fn recrawl(&self, paths: &[&str], switch: bool) {
        let ids: Vec<UrlId> = paths.iter().map(|p| self.id(p)).collect();
        let d = EngineDeps {
            ai_queue: switch.then(|| Arc::new(NoSession) as Arc<dyn AiQueue>),
            ..deps()
        };
        let cfg = resume_config(&self.path, &self.site, |_| {});
        let fetcher = http_fetcher(&cfg, &d);
        recrawl_urls(fetcher, &self.path, &ids, d).await.unwrap();
    }
}

// spec: AI-032 [M4]
// spec: CRAWL-131
// Geänderter Text und geändertes `<html lang>` → der Eintrag ist ersetzt; eine Seite ohne Eintrag erhält ihren ersten; nicht
// ausgewählte Seiten bleiben unverändert.
#[tokio::test]
async fn recrawl_replaces_and_creates_the_stored_inputs_of_its_urls_only() {
    let c = crawled(true).await;
    let before = c.stored();
    assert_eq!(before.len(), 2);
    for name in ["a.html", "b.html", "c.html"] {
        page(c.dir.path(), name, "en", "new text");
    }
    c.recrawl(&["/a.html", "/c.html"], true).await;
    let after = c.stored();
    for name in ["/a.html", "/c.html"] {
        let s = &after[&c.id(name).0];
        let text = s.page_text.as_deref().unwrap();
        assert!(
            text.contains("new text") && !text.contains("alter"),
            "{text}"
        );
        assert_eq!(s.h2, ["Teil new text"], "{name}");
        assert_eq!(s.html_lang.as_deref(), Some("en"), "{name}");
    }
    let b = c.id("/b.html").0;
    assert_eq!(after[&b], before[&b], "nicht neu gecrawlt");
    assert_eq!(after.len(), 3);
}

// spec: AI-032 [M4]
// Die Seite antwortet jetzt mit 404 bzw. leitet weiter → kein Eintrag mehr.
#[tokio::test]
async fn a_page_that_is_no_longer_html_200_loses_its_stored_inputs() {
    let mut c = crawled(true).await;
    std::fs::remove_file(c.dir.path().join("a.html")).unwrap();
    std::fs::write(
        c.dir.path().join("scenario.toml"),
        "[[route]]\npath = \"/b.html\"\nstatus = 301\nlocation = \"/c.html\"\n",
    )
    .unwrap();
    c.site = start_site(c.dir.path()).await;
    c.recrawl(&["/a.html", "/b.html"], true).await;
    let file = CrawlFile::open(&c.path, OpenMode::ReadOnly).unwrap();
    let status = |id: UrlId| {
        scalar(
            &file,
            &format!("SELECT status_code FROM urls WHERE id = {}", id.0),
        )
    };
    assert_eq!(
        (status(c.id("/a.html")), status(c.id("/b.html"))),
        (404, 301)
    );
    assert_eq!(c.stored(), BTreeMap::new());
}

// spec: AI-032 [M4]
// Schalter bzw. Option aus: Der veraltete Eintrag verschwindet, ein neuer entsteht nicht; andere Seiten behalten ihren.
#[tokio::test]
async fn with_the_switch_or_the_option_off_the_old_entry_is_removed() {
    for (switch, option) in [(false, true), (true, false)] {
        let c = crawled(option).await;
        page(c.dir.path(), "a.html", "en", "new text");
        c.recrawl(&["/a.html", "/c.html"], switch).await;
        assert_eq!(
            c.stored().into_keys().collect::<Vec<_>>(),
            [c.id("/b.html").0],
            "Schalter {switch}, Option {option}"
        );
    }
}

// spec: AI-032 [M4]
// spec: CRAWL-131
#[tokio::test]
async fn remove_deletes_the_stored_inputs_too() {
    let c = crawled(true).await;
    let (a, b) = (c.id("/a.html"), c.id("/b.html"));
    remove_urls(&c.path, &[a]).unwrap();
    assert_eq!(c.stored().into_keys().collect::<Vec<_>>(), [b.0]);
}
