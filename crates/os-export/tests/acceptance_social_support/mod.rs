//! Gemeinsame Hilfen der unabhängigen Abnahme „Tab Social und vier neue Prüfungen“ (enthält selbst keine Tests): kleine
//! Websites in einem temporären Verzeichnis, Bilder mit frei wählbaren Kopfdaten, Zugriff auf Ansichten und Exporte.
#![allow(dead_code)]

use std::collections::BTreeSet;
use std::path::Path;

use os_analyze::views::{
    filter_counts, query_view, state_of, ColumnSelection, FilterCount, ViewQuery,
};
use os_engine::testing::{crawl_dir_with, test_deps, FixtureCrawl};
use os_export::{export_bulk, Format};
use os_model::{CrawlConfig, FilterState, Value};
use os_store::CrawlFile;

/// Alle `*.test`-Namen zeigen auf die Testsite; `site.test` ist der gecrawlte Host.
pub const HOME: &str = "http://site.test/";

/// Eine Website im Aufbau. Die Startseite verlinkt jede mit [`Site::page`] angelegte Seite.
pub struct Site {
    pub dir: tempfile::TempDir,
    pages: Vec<String>,
    routes: String,
    start_head: String,
    start_body: String,
}

impl Site {
    pub fn new() -> Self {
        Site {
            dir: tempfile::tempdir().unwrap(),
            pages: Vec::new(),
            routes: String::new(),
            start_head: String::new(),
            start_body: String::new(),
        }
    }

    /// Kopf- und Rumpfinhalt der Startseite.
    pub fn start(&mut self, head: &str, body: &str) -> &mut Self {
        self.start_head = head.into();
        self.start_body = body.into();
        self
    }

    /// HTML-Seite `/name.html`, von der Startseite verlinkt.
    pub fn page(&mut self, name: &str, head: &str, body: &str) -> &mut Self {
        self.raw_page(
            name,
            &format!(
                "<!doctype html><html lang=\"de\"><head><title>{name}</title>{head}</head>\
                 <body><p>{name}</p>{body}</body></html>"
            ),
        )
    }

    /// Wie [`Site::page`], aber mit vollständigem Quelltext.
    pub fn raw_page(&mut self, name: &str, html: &str) -> &mut Self {
        self.file(&format!("{name}.html"), html.as_bytes());
        self.pages.push(name.into());
        self
    }

    /// Datei ohne Link von der Startseite.
    pub fn file(&mut self, name: &str, bytes: &[u8]) -> &mut Self {
        let path = self.dir.path().join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
        self
    }

    /// Route der `scenario.toml` (Inhalt unterhalb von `[[route]]`).
    pub fn route(&mut self, toml: &str) -> &mut Self {
        self.routes.push_str(&format!("[[route]]\n{toml}\n\n"));
        self
    }

    /// Schreibt Startseite und Szenario.
    pub fn write(&self) -> &Path {
        let links: String = self
            .pages
            .iter()
            .map(|p| format!("<li><a href=\"/{p}.html\">Seite {p}</a></li>"))
            .collect();
        let html = format!(
            "<!doctype html><html lang=\"de\"><head><title>Start</title>{}</head><body>{}<ul>{links}</ul></body></html>",
            self.start_head, self.start_body
        );
        std::fs::write(self.dir.path().join("index.html"), html).unwrap();
        std::fs::write(self.dir.path().join("scenario.toml"), &self.routes).unwrap();
        self.dir.path()
    }

    pub async fn crawl(&self, cfg: &CrawlConfig) -> Crawled {
        let fx = crawl_dir_with(self.write(), HOME, cfg.clone(), test_deps()).await;
        Crawled {
            fx,
            cfg: cfg.clone(),
        }
    }
}

/// Ein beendeter Crawl mit seiner Konfiguration.
pub struct Crawled {
    pub fx: FixtureCrawl,
    pub cfg: CrawlConfig,
}

impl Crawled {
    pub fn file(&self) -> &CrawlFile {
        &self.fx.file
    }

    /// Pfade (ohne Host und `.html`) der Treffer eines Filters.
    pub fn hits(&self, tab: &str, filter: &str) -> BTreeSet<String> {
        hits(&self.fx.file, &self.cfg, tab, filter)
    }

    /// Treffer eines Filters ohne die Startseite.
    pub fn pages(&self, tab: &str, filter: &str) -> BTreeSet<String> {
        let mut h = self.hits(tab, filter);
        h.remove("/");
        h
    }

    pub fn text(&self, tab: &str, page: &str, column: &str) -> String {
        cell(&self.fx.file, &self.cfg, tab, page, column)
    }

    pub fn state(&self, tab: &str, filter: &str) -> FilterState {
        state_of(&self.fx.file, &self.cfg, tab, filter).unwrap()
    }

    /// Abrufe eines Pfads am Server, unabhängig von der Methode.
    pub fn requests(&self, host: &str, path: &str) -> usize {
        self.fx.site.count(host, path)
    }

    pub fn bulk(&self, name: &str) -> Vec<Vec<String>> {
        bulk(&self.fx.file, &self.cfg, name)
    }
}

fn short(address: &str) -> String {
    let rest = address.strip_prefix("http://site.test/").unwrap_or(address);
    match rest {
        "" => "/".into(),
        r => r.strip_suffix(".html").unwrap_or(r).into(),
    }
}

/// Der Filter mit dem angezeigten Namen `label` (Schwellen eingesetzt).
pub fn count_of(file: &CrawlFile, cfg: &CrawlConfig, tab: &str, label: &str) -> FilterCount {
    let all = filter_counts(file, cfg).unwrap();
    let names: Vec<&str> = all
        .iter()
        .filter(|c| c.tab == tab)
        .map(|c| c.label.as_str())
        .collect();
    all.iter()
        .find(|c| c.tab == tab && c.label == label)
        .unwrap_or_else(|| panic!("Filter {label:?} fehlt im Tab {tab}: {names:?}"))
        .clone()
}

pub fn hits(file: &CrawlFile, cfg: &CrawlConfig, tab: &str, label: &str) -> BTreeSet<String> {
    let count = count_of(file, cfg, tab, label);
    let mut q = ViewQuery::new(tab, count.filter.clone());
    q.limit = 500;
    q.columns = ColumnSelection::Named(vec!["Address".into()]);
    let page = query_view(file, cfg, &q).unwrap();
    // spec: UI-006 – die Anzahl am Filter ist die Zeilenzahl der Ansicht.
    if let Some(n) = count.count {
        assert_eq!(n, page.total, "Anzahl von {tab}:{label}");
    }
    page.rows
        .iter()
        .map(|r| short(&display(&r[0])))
        .collect::<BTreeSet<_>>()
}

pub fn display(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::Text(s) => s.clone(),
        Value::Int(i) => i.to_string(),
        other => format!("{other:?}"),
    }
}

/// Zellwert als Text; `page` wie von [`hits`] geliefert.
pub fn cell(file: &CrawlFile, cfg: &CrawlConfig, tab: &str, page: &str, column: &str) -> String {
    let mut q = ViewQuery::new(tab, "All");
    q.limit = 500;
    q.columns = ColumnSelection::Named(vec!["Address".into(), column.into()]);
    let view = query_view(file, cfg, &q).unwrap();
    let row = view
        .rows
        .iter()
        .find(|r| short(&display(&r[0])) == page)
        .unwrap_or_else(|| panic!("{page} fehlt im Tab {tab}"));
    display(&row[1])
}

/// Bulk-Export als CSV: Kopfzeile und Zeilen.
pub fn bulk(file: &CrawlFile, cfg: &CrawlConfig, name: &str) -> Vec<Vec<String>> {
    let out = tempfile::tempdir().unwrap();
    let files = export_bulk(file, cfg, name, out.path(), Format::Csv).unwrap();
    csv_records(
        &files
            .last()
            .unwrap_or_else(|| panic!("{name}: keine Datei"))
            .path,
    )
}

pub fn csv_records(path: &Path) -> Vec<Vec<String>> {
    let text = std::fs::read_to_string(path).unwrap();
    csv::ReaderBuilder::new()
        .has_headers(false)
        .from_reader(text.trim_start_matches('\u{feff}').as_bytes())
        .records()
        .map(|r| r.unwrap().iter().map(str::to_owned).collect())
        .collect()
}

pub fn set(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|n| (*n).to_string()).collect()
}

pub fn og(property: &str, content: &str) -> String {
    format!("<meta property=\"og:{property}\" content=\"{content}\">")
}

pub fn card(name: &str, content: &str) -> String {
    format!("<meta name=\"twitter:{name}\" content=\"{content}\">")
}

/// Die vier Pflichtangaben mit absoluten Adressen.
pub fn og_full(image: &str) -> String {
    og("title", "Titel") + &og("type", "website") + &og("url", HOME) + &og("image", image)
}

// ---------------------------------------------------------------------------------------------------
// Bilder: gültige Kopfdaten mit beliebigen Maßen, danach Füllbytes bis zur gewünschten Dateigröße

fn crc32(data: &[u8]) -> u32 {
    let mut crc = u32::MAX;
    for byte in data {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            crc = if crc & 1 == 1 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

fn chunk(kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
    let mut body = kind.to_vec();
    body.extend_from_slice(data);
    let mut out = u32::try_from(data.len()).unwrap().to_be_bytes().to_vec();
    out.extend_from_slice(&body);
    out.extend_from_slice(&crc32(&body).to_be_bytes());
    out
}

pub fn png(width: u32, height: u32) -> Vec<u8> {
    let mut ihdr = width.to_be_bytes().to_vec();
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.extend_from_slice(&[8, 2, 0, 0, 0]);
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    out.extend(chunk(b"IHDR", &ihdr));
    out.extend(chunk(b"IEND", &[]));
    out
}

/// PNG mit genau `len` Bytes.
pub fn png_len(width: u32, height: u32, len: usize) -> Vec<u8> {
    let mut out = png(width, height);
    assert!(len >= out.len());
    out.resize(len, 0);
    out
}

pub fn gif(width: u16, height: u16) -> Vec<u8> {
    let mut out = b"GIF89a".to_vec();
    out.extend_from_slice(&width.to_le_bytes());
    out.extend_from_slice(&height.to_le_bytes());
    out.extend_from_slice(&[0, 0, 0, 0x3b]);
    out
}

pub fn jpeg(width: u16, height: u16) -> Vec<u8> {
    let mut out = vec![0xff, 0xd8, 0xff, 0xe0, 0, 16];
    out.extend_from_slice(b"JFIF\0");
    out.extend_from_slice(&[1, 1, 0, 0, 1, 0, 1, 0, 0]);
    out.extend_from_slice(&[0xff, 0xc0, 0, 17, 8]);
    out.extend_from_slice(&height.to_be_bytes());
    out.extend_from_slice(&width.to_be_bytes());
    out.extend_from_slice(&[3, 1, 0x11, 0, 2, 0x11, 0, 3, 0x11, 0]);
    out.extend_from_slice(&[0xff, 0xd9]);
    out
}

/// Erweitertes WebP (`VP8X`).
pub fn webp(width: u32, height: u32) -> Vec<u8> {
    let mut data = b"WEBPVP8X".to_vec();
    data.extend_from_slice(&10_u32.to_le_bytes());
    data.extend_from_slice(&[0, 0, 0, 0]);
    data.extend_from_slice(&(width - 1).to_le_bytes()[..3]);
    data.extend_from_slice(&(height - 1).to_le_bytes()[..3]);
    let mut out = b"RIFF".to_vec();
    out.extend_from_slice(&u32::try_from(data.len()).unwrap().to_le_bytes());
    out.extend_from_slice(&data);
    out
}
