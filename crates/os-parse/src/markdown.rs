//! Umwandlung einer gespeicherten Seite in Markdown (OUT-289): CommonMark mit GFM-Tabellen.
//!
//! [`convert`] ist eine reine Funktion: kein Netz, keine Uhr, keine Umgebung. Dasselbe HTML ergibt überall dieselben
//! Bytes (UTF-8 ohne BOM, LF, Zeilenumbruch am Ende).
//!
//! **Aufbau:** Ein Durchlauf über den Baum ohne Rekursion ([`Converter::run`]). Fließtext sammelt [`Inline`];
//! Auszeichnungen und Links beginnen dort erst mit dem ersten sichtbaren Zeichen und enden vor dem Leerraum danach, damit
//! nie `** x **` oder ein leeres `****` entsteht. Was ein Leser an seiner Stelle nicht als Auszeichnung erkennt, lässt
//! [`Emphasis`] am Blockende weg. Fertige Blöcke schreibt [`Blocks`] mit den Zeilenanfängen der offenen
//! Listenpunkte und Zitate.
//!
//! **Grenzen für bösartige Seiten:** Die Laufzeit ist linear zur Seite. Was sich aus wenigen Zeichen vervielfachen ließe,
//! ist gedeckelt: Einrückungstiefe ([`MAX_NESTING`]), Leerzellen aus `colspan`/`rowspan` ([`MAX_FILL_CELLS`]) und die
//! Ausgabe insgesamt ([`MAX_OUTPUT_BYTES`], danach steht [`TRUNCATED`]).

use std::collections::HashSet;
use std::ops::Range;

use ego_tree::iter::Edge;
use ego_tree::NodeId;
use os_model::ContentAreaConfig;
use scraper::node::Element;
use scraper::Node;
use url::Url;

use crate::base::{clean_url_text, is_data_uri, resolve_base};
use crate::content::{body_of, Rules};
use crate::dom::{is_block, Document};

mod emphasis;

use emphasis::{Emphasis, Style};

/// Höchste Zahl ineinander geschachtelter Listenpunkte und Zitate mit eigener Einrückung; tiefere Inhalte bleiben als Absätze.
pub const MAX_NESTING: usize = 64;
/// Leere Zellen, die eine Seite über `colspan`, `rowspan` und kürzere Zeilen insgesamt erzeugen kann.
pub const MAX_FILL_CELLS: usize = 1_000_000;
/// Obergrenze der Ausgabe; sie wird um höchstens einen Block überschritten.
pub const MAX_OUTPUT_BYTES: usize = 64 * 1024 * 1024;
/// Letzter Absatz einer an [`MAX_OUTPUT_BYTES`] abgebrochenen Ausgabe; ohne Maskierung. Ein
/// Verweis kann daraus nicht werden: Klammern aus dem Text der Seite sind immer maskiert.
pub const TRUNCATED: &str = "[Ausgabe gekürzt]";
/// Größte Zahl eines Listenzeichens (CommonMark: neun Ziffern).
const MAX_LIST_NUMBER: u32 = 999_999_999;

/// Wandelt den `<body>` in Markdown um. `url` ist die Adresse der Seite (Auflösung nach TECH-002), `area` der Inhaltsbereich
/// (ONPAGE-140); `None` nimmt den ganzen `<body>`.
pub fn convert(doc: &Document, url: &Url, area: Option<&ContentAreaConfig>) -> String {
    let rules = area.map_or_else(Rules::whole_body, Rules::for_area);
    let mut converter = Converter {
        page_key: page_key(url),
        base: resolve_base(doc, url),
        tables: data_tables(doc, &rules),
        rules,
        blocks: Blocks::default(),
        inline: Inline::default(),
        mode: Mode::Flow,
        lists: Vec::new(),
        table: None,
        cell_bytes: 0,
        fill_cells: MAX_FILL_CELLS,
    };
    converter.run(doc);
    let mut out = converter.blocks.out;
    out.push('\n');
    out
}

fn page_key(url: &Url) -> Option<String> {
    os_url::compare::compare_key(url.as_str())
}

/// Elemente, die samt Inhalt entfallen.
fn removed(el: &Element, rules: &Rules) -> bool {
    matches!(
        el.name(),
        "script"
            | "style"
            | "noscript"
            | "template"
            | "iframe"
            | "object"
            | "embed"
            | "canvas"
            | "svg"
            | "input"
            | "select"
            | "button"
            | "textarea"
            | "datalist"
    ) || el.attr("hidden").is_some()
        || rules.excluded(el)
}

fn block(name: &str) -> bool {
    is_block(name) || matches!(name, "center" | "dir" | "legend" | "menu" | "search")
}

/// Tabellen, die als GFM-Tabelle ausgegeben werden: mindestens zwei Zellen in einer Zeile und keine Tabelle darin.
/// Alle übrigen sind Layout-Tabellen. Ein Durchlauf für die ganze Seite, auch bei Verschachtelung.
fn data_tables(doc: &Document, rules: &Rules) -> HashSet<NodeId> {
    struct Open {
        layout: bool,
        /// Zellen der laufenden Zeile.
        cells: usize,
        /// Eine Zeile hat mindestens zwei Zellen.
        wide: bool,
    }
    let mut found = HashSet::new();
    let mut open: Vec<Open> = Vec::new();
    let mut skip = 0usize;
    let mut include = 0usize;
    let Some(body) = body_of(doc) else {
        return found;
    };
    for edge in body.traverse() {
        match edge {
            Edge::Open(node) => {
                let Some(el) = node.value().as_element() else {
                    continue;
                };
                if skip > 0 || removed(el, rules) {
                    skip += 1;
                    continue;
                }
                if include > 0 || (rules.has_include() && rules.included(el)) {
                    include += 1;
                }
                match el.name() {
                    "table" => {
                        if let Some(outer) = open.last_mut() {
                            outer.layout = true;
                        }
                        open.push(Open {
                            // Liegt die Tabelle selbst außerhalb des Inhaltsbereichs, zählen nur Teile davon.
                            layout: rules.has_include() && include == 0,
                            cells: 0,
                            wide: false,
                        });
                    }
                    "tr" => {
                        if let Some(table) = open.last_mut() {
                            table.cells = 0;
                        }
                    }
                    "td" | "th" => {
                        if let Some(table) = open.last_mut() {
                            table.cells += 1;
                            table.wide |= table.cells > 1;
                        }
                    }
                    _ => {}
                }
            }
            Edge::Close(node) => {
                let Some(el) = node.value().as_element() else {
                    continue;
                };
                if skip > 0 {
                    skip -= 1;
                    continue;
                }
                include = include.saturating_sub(1);
                if el.name() == "table" && open.pop().is_some_and(|t| t.wide && !t.layout) {
                    found.insert(node.id());
                }
            }
        }
    }
    found
}

// --- Blöcke -------------------------------------------------------------------------------------------------------------

/// Offener Listenpunkt oder offenes Zitat.
struct Container {
    /// Anfang der ersten Zeile (`- `, `1. `, `> `).
    first: String,
    /// Anfang aller weiteren Zeilen.
    rest: String,
    /// Der Anfang der ersten Zeile ist geschrieben.
    used: bool,
    kind: ContainerKind,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ContainerKind {
    Quote,
    /// `tight`: folgt ohne Leerzeile auf das Vorige.
    Item {
        tight: bool,
        bullet: bool,
    },
}

#[derive(Default)]
struct Blocks {
    out: String,
    containers: Vec<Container>,
}

impl Blocks {
    /// Schreibt einen Block; `text` ist nicht leer und endet ohne Zeilenumbruch.
    fn emit(&mut self, text: &str) {
        let fresh = self
            .containers
            .iter()
            .position(|c| !c.used)
            .unwrap_or(self.containers.len());
        if !self.out.is_empty() {
            self.out.push('\n');
            let tight = matches!(
                self.containers.get(fresh).map(|c| c.kind),
                Some(ContainerKind::Item { tight: true, .. })
            );
            if !tight {
                self.prefix(fresh, true);
                self.out.push('\n');
            }
        }
        for (i, line) in text.split('\n').enumerate() {
            if i > 0 {
                self.out.push('\n');
            }
            self.prefix(self.containers.len(), line.is_empty());
            self.out.push_str(line);
            if i == 0 {
                self.containers.iter_mut().for_each(|c| c.used = true);
            }
        }
    }

    /// Zeilenanfang der ersten `count` Behälter; in Leerzeilen ohne Leerraum am Ende.
    fn prefix(&mut self, count: usize, blank: bool) {
        let start = self.out.len();
        for c in &self.containers[..count] {
            self.out.push_str(if c.used { &c.rest } else { &c.first });
        }
        if blank {
            let kept = self.out[start..].trim_end_matches(' ').len();
            self.out.truncate(start + kept);
        }
    }

    /// Beginnt der nächste Block direkt hinter einem Aufzählungszeichen?
    fn after_bullet(&self) -> bool {
        self.containers
            .last()
            .is_some_and(|c| !c.used && matches!(c.kind, ContainerKind::Item { bullet: true, .. }))
    }
}

// --- Fließtext ----------------------------------------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mark {
    Strong,
    Em,
    Del,
    Link,
    Code,
}

struct Link {
    /// Ziel in der Ausgabe (bei Verweisen auf dieselbe Seite nur das Fragment).
    target: String,
    absolute: String,
    title: Option<String>,
    /// Der Link steht bereits (ganz oder teilweise) in der Ausgabe.
    written: bool,
}

#[derive(Default)]
struct Inline {
    buf: String,
    /// Gewünschte Auszeichnungen, jede höchstens einmal.
    marks: Vec<Mark>,
    /// Verschachtelungstiefe je Auszeichnung.
    depth: [usize; 5],
    link: Option<Link>,
    /// Geschriebene, noch offene Auszeichnungen: bei Codespannen mit ihrer Anfangsstelle, bei Hervorhebungen mit ihrer
    /// Nummer in `emphasis`.
    open: Vec<(Mark, usize)>,
    /// Hervorhebungen; sie kommen erst am Blockende in den Text.
    emphasis: Emphasis,
    /// Seit dem letzten Zeichen beendete Auszeichnungen; nach Leerraum beginnen sie neu, sonst laufen sie weiter.
    ended: [bool; 5],
    /// Zurückgehaltener Leerraum: zusammengefasste Leerzeichen, geschützte Leerzeichen und harte Umbrüche (`\` und LF).
    space: String,
    /// Stelle des letzten `&` aus dem Text der Seite, das noch nicht maskiert ist.
    ampersand: Option<usize>,
    /// `marks` und `open` können voneinander abweichen.
    dirty: bool,
}

impl Inline {
    fn enter(&mut self, mark: Mark) {
        let depth = &mut self.depth[mark as usize];
        *depth += 1;
        if *depth == 1 {
            self.marks.push(mark);
            self.dirty = true;
        }
    }

    fn leave(&mut self, mark: Mark) {
        let depth = &mut self.depth[mark as usize];
        *depth -= 1;
        if *depth == 0 {
            self.marks.retain(|m| *m != mark);
            self.ended[mark as usize] = true;
            self.dirty = true;
        }
    }

    fn enter_link(&mut self, link: Link) {
        self.link = Some(link);
        self.enter(Mark::Link);
    }

    /// Ende des `<a>`; ohne Linktext und ohne Bild steht die Adresse selbst da.
    fn leave_link(&mut self) {
        let written = self.link.as_ref().is_some_and(|l| l.written);
        self.leave(Mark::Link);
        if written {
            // Der Text steht noch offen im Puffer; hier endet er, damit der nächste Link sein eigenes Ziel bekommt.
            if let Some(at) = self.open.iter().position(|(m, _)| *m == Mark::Link) {
                self.close_to(at);
            }
        } else if let Some(link) = self.link.take() {
            self.sync(false);
            if link.absolute.contains([' ', '<', '>']) {
                self.buf.push('[');
                escape_into(&link.absolute, &mut self.buf);
                self.buf.push(']');
                push_destination(&link.target, None, &mut self.buf);
            } else {
                self.buf.push('<');
                self.buf.push_str(&link.absolute);
                self.buf.push('>');
            }
        }
        self.link = None;
    }

    /// Schließt offene Auszeichnungen bis auf die ersten `keep`.
    fn close_to(&mut self, keep: usize) {
        while self.open.len() > keep {
            let (mark, start) = self.open.pop().expect("Länge geprüft");
            match mark {
                Mark::Strong | Mark::Em | Mark::Del => self.emphasis.close(self.buf.len(), start),
                Mark::Code => {
                    let raw = self.buf.split_off(start);
                    push_code(&raw, &mut self.buf);
                    self.emphasis.code(start..self.buf.len(), raw);
                }
                Mark::Link => {
                    self.emphasis.link_end(self.buf.len());
                    self.buf.push(']');
                    if let Some(link) = &self.link {
                        push_destination(&link.target, link.title.as_deref(), &mut self.buf);
                    }
                }
            }
        }
        self.dirty = true;
    }

    /// Bringt die offenen Auszeichnungen auf den gewünschten Stand und schreibt zurückgehaltenen Leerraum.
    /// `code`: der folgende Inhalt darf in einer Codespanne stehen (Text ja, Bilder und Adressen nein).
    fn sync(&mut self, code: bool) {
        if !self.dirty && self.space.is_empty() && code {
            return;
        }
        // Ein Link, der in einem früheren Block schon steht, beginnt nicht noch einmal.
        let link_open = self.open.iter().any(|(m, _)| *m == Mark::Link);
        let link_done = !link_open && self.link.as_ref().is_some_and(|l| l.written);
        let wanted = |m: Mark| match m {
            Mark::Link => !link_done,
            Mark::Code => false,
            _ => true,
        };
        let mut target: Vec<Mark> = self.marks.iter().copied().filter(|m| wanted(*m)).collect();
        if code && self.depth[Mark::Code as usize] > 0 {
            target.push(Mark::Code);
        }
        let mut keep = self
            .open
            .iter()
            .zip(&target)
            .take_while(|((a, _), b)| a == *b)
            .count();
        if !self.space.is_empty() {
            let ended = self.open.iter().position(|(m, _)| self.ended[*m as usize]);
            keep = keep.min(ended.unwrap_or(keep));
        }
        self.ended = [false; 5];
        if self.space.contains('\n') && keep > 0 && self.open[keep - 1].0 == Mark::Code {
            keep -= 1;
        }
        self.close_to(keep);
        if self.buf.is_empty() {
            // Leerraum am Blockanfang entfällt, geschützte Leerzeichen bleiben.
            self.buf.push_str(self.space.trim_start_matches(' '));
        } else {
            self.buf.push_str(&self.space);
        }
        self.space.clear();
        for mark in &target[keep..] {
            if *mark == Mark::Link {
                // `!` direkt vor `[` würde ein Bild daraus machen.
                if self.buf.ends_with('!') {
                    self.emphasis.shift_end(self.buf.len());
                    self.buf.pop();
                    self.buf.push_str("\\!");
                }
                if let Some(link) = &mut self.link {
                    link.written = true;
                }
            }
            let at = self.buf.len();
            let start = match mark {
                Mark::Strong => self.emphasis.open(at, Style::Strong),
                Mark::Em => self.emphasis.open(at, Style::Em),
                Mark::Del => self.emphasis.open(at, Style::Del),
                Mark::Link => {
                    self.buf.push('[');
                    self.emphasis.link_start(self.buf.len());
                    at
                }
                Mark::Code => at,
            };
            self.open.push((*mark, start));
        }
        self.dirty = !code;
    }

    fn text(&mut self, text: &str) {
        for (i, c) in text.char_indices() {
            if is_html_space(c) {
                self.boundary();
            } else if c.is_whitespace() {
                self.space.push(c);
            } else if c == '\u{feff}' && self.buf.is_empty() {
                // Das unsichtbare Zeichen stünde am Anfang der Ausgabe als BOM; vor einem Block entfällt es deshalb, bevor
                // der Zeilenanfang maskiert wird.
            } else {
                self.sync(true);
                if self.depth[Mark::Code as usize] == 0 {
                    self.end_reference(c);
                    if c == '&' && !is_reference(&text[i + 1..]) {
                        self.ampersand = Some(self.buf.len());
                    }
                    push_escaped(c, &text[i + c.len_utf8()..], &mut self.buf);
                } else {
                    self.buf.push(c);
                }
            }
        }
    }

    /// Wird ein früheres `&` mit dem Zeichen `c` zu einer Zeichenreferenz, die über Elementgrenzen verteilt war
    /// (`&amp;<span>lt;</span>`), so wird es nachträglich maskiert.
    fn end_reference(&mut self, c: char) {
        let Some(at) = self.ampersand else {
            return;
        };
        // Länger als `is_reference` schaut, ist keine Referenz; das hält auch das Einfügen kurz.
        let pending = self.buf.len() - at <= 40;
        if c == ';' && pending && is_reference(&format!("{};", &self.buf[at + 1..])) {
            self.buf.insert(at, '\\');
            self.emphasis.shift_after(at);
        }
        if c == ';' || !pending {
            self.ampersand = None;
        }
    }

    /// Ein Leerzeichen, außer nach einem Leerzeichen oder am Zeilenanfang.
    fn boundary(&mut self) {
        if !self.space.ends_with([' ', '\n']) {
            self.space.push(' ');
        }
    }

    fn line_break(&mut self) {
        self.space.truncate(self.space.trim_end_matches(' ').len());
        // Am Blockanfang entfällt der Umbruch.
        if !self.buf.is_empty() || !self.space.is_empty() {
            self.space.push_str("\\\n");
        }
    }

    fn image(&mut self, alt: &str, target: &str) {
        self.sync(false);
        self.buf.push_str("![");
        escape_into(alt, &mut self.buf);
        self.buf.push(']');
        push_destination(target, None, &mut self.buf);
    }

    /// Beendet den Block und gibt seinen Text heraus; ohne sichtbaren Inhalt ist er leer.
    fn finish(&mut self) -> String {
        self.close_to(0);
        if !self.buf.is_empty() {
            // Umbrüche und Leerzeichen am Blockende entfallen, geschützte Leerzeichen bleiben.
            let kept = self.space.trim_end_matches([' ', '\\', '\n']);
            self.buf.push_str(kept);
        }
        self.space.clear();
        self.ampersand = None;
        std::mem::take(&mut self.emphasis).apply(std::mem::take(&mut self.buf))
    }
}

/// Leerraum nach dem HTML-Standard; geschützte Leerzeichen gehören nicht dazu.
fn is_html_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\r' | '\u{c}')
}

/// Zusammengefasster Attributtext ohne Leerraum an den Rändern.
fn collapse(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for word in text.split(is_html_space).filter(|w| !w.is_empty()) {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(word);
    }
    out
}

/// Beginnt `rest` (hinter `&`) wie eine Zeichenreferenz, die Markdown auflösen würde?
fn is_reference(rest: &str) -> bool {
    rest.bytes()
        .take(40)
        .position(|b| !(b.is_ascii_alphanumeric() || b == b'#'))
        .is_some_and(|end| end > 0 && rest.as_bytes()[end] == b';')
}

/// Schreibt ein Textzeichen und maskiert es, wenn Markdown es sonst deuten würde. Zeilenanfänge behandelt [`escape_lines`].
fn push_escaped(c: char, rest: &str, out: &mut String) {
    let special = match c {
        '\\' | '*' | '_' | '[' | ']' | '`' | '~' => true,
        // Text wie `&lt;script&gt;` darf im Markdown nicht zu HTML werden.
        '<' => rest
            .chars()
            .next()
            .is_none_or(|n| n.is_ascii_alphabetic() || matches!(n, '/' | '!' | '?')),
        '&' => is_reference(rest),
        _ => false,
    };
    if special {
        out.push('\\');
    }
    out.push(c);
}

fn escape_into(text: &str, out: &mut String) {
    for (i, c) in text.char_indices() {
        push_escaped(c, &text[i + c.len_utf8()..], out);
    }
}

/// `(Ziel "Titel")`.
fn push_destination(target: &str, title: Option<&str>, out: &mut String) {
    out.push('(');
    for (i, c) in target.char_indices() {
        match c {
            ' ' => out.push_str("%20"),
            '(' | ')' | '<' | '>' | '\\' => {
                out.push('\\');
                out.push(c);
            }
            '&' if is_reference(&target[i + 1..]) => out.push_str("\\&"),
            _ => out.push(c),
        }
    }
    if let Some(title) = title {
        out.push_str(" \"");
        for (i, c) in title.char_indices() {
            if matches!(c, '"' | '\\') || (c == '&' && is_reference(&title[i + 1..])) {
                out.push('\\');
            }
            out.push(c);
        }
        out.push('"');
    }
    out.push(')');
}

fn longest_backtick_run(text: &str) -> usize {
    let (mut longest, mut run) = (0, 0);
    for b in text.bytes() {
        run = if b == b'`' { run + 1 } else { 0 };
        longest = longest.max(run);
    }
    longest
}

/// Schreibt eine Codespanne, mit längerer Begrenzung als jede Backtick-Folge darin.
fn push_code(code: &str, out: &mut String) {
    let fence = "`".repeat(longest_backtick_run(code) + 1);
    let pad = if code.starts_with('`') || code.ends_with('`') {
        " "
    } else {
        ""
    };
    for part in [&fence, pad, code, pad, &fence] {
        out.push_str(part);
    }
}

/// Maskiert Zeichen, die am Zeilenanfang einen Block eröffnen würden. Der eigene Aufbau beginnt nie mit einem davon.
fn escape_lines(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    for (i, line) in text.split('\n').enumerate() {
        if i > 0 {
            out.push('\n');
        }
        let digits = line.bytes().take_while(u8::is_ascii_digit).count();
        let rest = &line[digits..];
        if digits > 0 {
            out.push_str(&line[..digits]);
            if rest.starts_with('.') || rest == ")" || rest.starts_with(") ") {
                out.push('\\');
            }
        } else if line.starts_with(['#', '>', '-', '+'])
            // Zweite Zeile einer Überschrift bzw. Tabelle.
            || (i > 0 && line.starts_with(['=', '|', ':']))
        {
            out.push('\\');
        }
        out.push_str(rest);
    }
    out
}

// --- Durchlauf ----------------------------------------------------------------------------------------------------------

/// Wohin Text gerade gehört.
enum Mode {
    Flow,
    Heading(usize),
    Cell,
    Pre { text: String, language: String },
}

struct List {
    ordered: bool,
    next: u32,
    /// Der letzte Block der Liste war ein Punkt dieser Liste.
    continues: bool,
    /// Breite des letzten Listenzeichens.
    width: usize,
}

struct Cell {
    text: String,
    header: bool,
    colspan: usize,
    /// `0` reicht bis zum Ende der Tabelle.
    rowspan: usize,
}

/// Was beim Schließen eines Elements zu tun ist.
enum Close {
    Nothing,
    Block,
    Mark(Mark),
    /// Blockgrenze und Auszeichnung (`dt`, `pre` in Überschriften und Zellen).
    BlockMark(Mark),
    Link,
    Heading,
    Pre,
    List {
        indented: bool,
    },
    Item {
        indented: bool,
        /// Stand von [`List::continues`] vor dem Punkt; er gilt weiter, wenn der Punkt leer bleibt.
        continues: bool,
    },
    Quote,
    Table,
    Cell,
}

struct Converter {
    rules: Rules,
    base: Url,
    page_key: Option<String>,
    tables: HashSet<NodeId>,
    blocks: Blocks,
    inline: Inline,
    mode: Mode,
    lists: Vec<List>,
    /// Zeilen der offenen GFM-Tabelle; sie enthält nie eine weitere.
    table: Option<Vec<Vec<Cell>>>,
    /// Bytes der noch nicht ausgegebenen Zellen.
    cell_bytes: usize,
    fill_cells: usize,
}

impl Converter {
    fn run(&mut self, doc: &Document) {
        let Some(body) = body_of(doc) else {
            return;
        };
        let has_include = self.rules.has_include();
        let mut skip = 0usize;
        let mut include = 0usize;
        let mut open: Vec<Close> = Vec::new();
        let mut truncated = false;
        for edge in body.traverse() {
            // Schließende Elemente geben nur noch Gesammeltes aus; gekürzt ist erst, wenn danach noch etwas käme.
            let full =
                self.blocks.out.len() + self.inline.buf.len() + self.cell_bytes > MAX_OUTPUT_BYTES;
            if full && skip == 0 {
                truncated = match &edge {
                    Edge::Open(node) => match node.value() {
                        Node::Element(el) => !removed(el, &self.rules),
                        Node::Text(text) => !text.trim().is_empty(),
                        _ => false,
                    },
                    Edge::Close(_) => false,
                };
                if truncated {
                    break;
                }
            }
            match edge {
                Edge::Open(node) => match node.value() {
                    Node::Element(el) => {
                        if skip > 0 {
                            skip += 1;
                            continue;
                        }
                        if removed(el, &self.rules) {
                            skip = 1;
                            if block(el.name()) {
                                self.boundary();
                            }
                            continue;
                        }
                        if include > 0 || (has_include && self.rules.included(el)) {
                            include += 1;
                        }
                        open.push(if !has_include || include > 0 {
                            self.open(el, node.id())
                        } else if block(el.name()) {
                            self.boundary();
                            Close::Block
                        } else {
                            Close::Nothing
                        });
                    }
                    Node::Text(text) if skip == 0 && (!has_include || include > 0) => {
                        match &mut self.mode {
                            Mode::Pre { text: code, .. } => {
                                code.extend(text.chars().map(|c| if c == '\r' { '\n' } else { c }));
                            }
                            _ => self.inline.text(text),
                        }
                    }
                    _ => {}
                },
                Edge::Close(node) => {
                    let Some(el) = node.value().as_element() else {
                        continue;
                    };
                    if skip > 0 {
                        skip -= 1;
                        if skip == 0 && block(el.name()) {
                            self.boundary();
                        }
                        continue;
                    }
                    if let Some(close) = open.pop() {
                        self.close(close);
                    }
                    include = include.saturating_sub(1);
                }
            }
        }
        // Nur nach einem Abbruch ist hier noch etwas offen.
        self.mode = Mode::Flow;
        self.flush();
        self.end_table();
        if truncated {
            // Eigener Absatz, nicht Teil eines offenen Listenpunkts oder Zitats.
            self.blocks.containers.clear();
            self.emit(TRUNCATED);
        }
    }

    /// Blockgrenze: neuer Absatz im Fließtext, Leerzeichen in einzeiligen Inhalten, neue Zeile im Codeblock.
    fn boundary(&mut self) {
        match &mut self.mode {
            Mode::Flow => self.flush(),
            Mode::Heading(_) | Mode::Cell => self.inline.boundary(),
            Mode::Pre { text, .. } => {
                if !text.is_empty() && !text.ends_with('\n') {
                    text.push('\n');
                }
            }
        }
    }

    fn flush(&mut self) {
        let text = self.inline.finish();
        if !text.is_empty() {
            self.emit(&escape_lines(&text));
        }
    }

    fn emit(&mut self, text: &str) {
        self.blocks.emit(text);
        // Inhalt direkt in der Liste, außerhalb eines Punkts: der nächste Punkt beginnt nach einer Leerzeile.
        if let Some(list) = self.lists.last_mut() {
            list.continues = false;
        }
    }

    fn open(&mut self, el: &Element, id: NodeId) -> Close {
        let name = el.name();
        if let Mode::Pre { language, .. } = &mut self.mode {
            if name == "code" && language.is_empty() {
                *language = code_language(el);
            }
            if name == "br" {
                if let Mode::Pre { text, .. } = &mut self.mode {
                    text.push('\n');
                }
                return Close::Nothing;
            }
            if name == "img" {
                if let Mode::Pre { text, .. } = &mut self.mode {
                    text.push_str(&el.attr("alt").map(collapse).unwrap_or_default());
                }
                return Close::Nothing;
            }
            if block(name) {
                self.boundary();
                return Close::Block;
            }
            return Close::Nothing;
        }
        let flow = matches!(self.mode, Mode::Flow);
        match name {
            "strong" | "b" => return self.mark(Mark::Strong),
            "em" | "i" => return self.mark(Mark::Em),
            "del" | "s" => return self.mark(Mark::Del),
            "code" => return self.mark(Mark::Code),
            "a" => {
                // Markdown kennt keinen Link im Link; der innere bleibt Text.
                return match self.link(el) {
                    Some(link) if self.inline.link.is_none() => {
                        self.inline.enter_link(link);
                        Close::Link
                    }
                    _ => Close::Nothing,
                };
            }
            "img" => {
                self.image(el);
                return Close::Nothing;
            }
            "br" => {
                if flow {
                    self.inline.line_break();
                } else {
                    self.inline.boundary();
                }
                return Close::Nothing;
            }
            _ if !block(name) => return Close::Nothing,
            _ => {}
        }
        self.boundary();
        if !flow {
            if name == "pre" {
                self.inline.enter(Mark::Code);
                return Close::BlockMark(Mark::Code);
            }
            return Close::Block;
        }
        match name {
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                self.mode = Mode::Heading(usize::from(name.as_bytes()[1] - b'0'));
                Close::Heading
            }
            "hr" => {
                // `- ---` wäre selbst eine Trennlinie statt eines Listenpunkts.
                let rule = if self.blocks.after_bullet() {
                    "***"
                } else {
                    "---"
                };
                self.emit(rule);
                Close::Nothing
            }
            "pre" => {
                self.mode = Mode::Pre {
                    text: String::new(),
                    language: code_language(el),
                };
                Close::Pre
            }
            "ul" | "ol" | "menu" | "dir" => self.open_list(el),
            "li" => self.open_item(),
            "blockquote" if self.blocks.containers.len() < MAX_NESTING => {
                self.blocks.containers.push(Container {
                    first: "> ".into(),
                    rest: "> ".into(),
                    used: false,
                    kind: ContainerKind::Quote,
                });
                Close::Quote
            }
            "dt" => {
                self.inline.enter(Mark::Strong);
                Close::BlockMark(Mark::Strong)
            }
            "table" if self.table.is_none() && self.tables.contains(&id) => {
                self.table = Some(Vec::new());
                Close::Table
            }
            "tr" => {
                if let Some(rows) = &mut self.table {
                    rows.push(Vec::new());
                }
                Close::Block
            }
            "td" | "th" if self.table.is_some() => {
                let span = |attr: &str, default: usize| {
                    el.attr(attr)
                        .and_then(|v| v.trim().parse::<usize>().ok())
                        .unwrap_or(default)
                };
                if let Some(rows) = &mut self.table {
                    if rows.is_empty() {
                        rows.push(Vec::new());
                    }
                    rows.last_mut().expect("Zeile vorhanden").push(Cell {
                        text: String::new(),
                        header: name == "th",
                        colspan: span("colspan", 1).clamp(1, 1000),
                        rowspan: span("rowspan", 1),
                    });
                }
                self.mode = Mode::Cell;
                Close::Cell
            }
            _ => Close::Block,
        }
    }

    fn close(&mut self, close: Close) {
        match close {
            Close::Nothing => {}
            Close::Block => self.boundary(),
            Close::Mark(mark) => self.inline.leave(mark),
            Close::BlockMark(mark) => {
                self.boundary();
                self.inline.leave(mark);
            }
            Close::Link => self.inline.leave_link(),
            Close::Heading => {
                let mut text = self.inline.finish();
                let level = match std::mem::replace(&mut self.mode, Mode::Flow) {
                    Mode::Heading(level) => level,
                    _ => 1,
                };
                if text.is_empty() {
                    return;
                }
                // Eine schließende `#`-Folge gehörte sonst zur Auszeichnung.
                let hashes = text.len() - text.trim_end_matches('#').len();
                let at = text.len() - hashes;
                if hashes > 0 && (at == 0 || text[..at].ends_with(' ')) {
                    text.insert(at, '\\');
                }
                self.emit(&format!("{} {text}", "#".repeat(level)));
            }
            Close::Pre => {
                if let Mode::Pre { text, language } = std::mem::replace(&mut self.mode, Mode::Flow)
                {
                    // Der letzte Umbruch beendet nur die Zeile; Leerzeilen davor gehören zum Inhalt.
                    let code = text.strip_suffix('\n').unwrap_or(&text);
                    if !code.trim().is_empty() {
                        let fence = "`".repeat((longest_backtick_run(code) + 1).max(3));
                        self.emit(&format!("{fence}{language}\n{code}\n{fence}"));
                    }
                }
            }
            Close::List { indented } => {
                self.flush();
                self.lists.pop();
                if indented {
                    self.blocks.containers.pop();
                    if let Some(list) = self.lists.last_mut() {
                        list.continues = true;
                    }
                }
            }
            Close::Item {
                indented,
                continues,
            } => {
                self.flush();
                let used = !indented || self.blocks.containers.pop().is_some_and(|c| c.used);
                if let Some(list) = self.lists.last_mut() {
                    list.continues = used || continues;
                }
            }
            Close::Quote => {
                self.flush();
                self.blocks.containers.pop();
            }
            Close::Table => {
                self.flush();
                self.end_table();
            }
            Close::Cell => {
                let text = self.inline.finish();
                self.cell_bytes += text.len();
                if let Some(cell) = self
                    .table
                    .as_mut()
                    .and_then(|rows| rows.last_mut()?.last_mut())
                {
                    cell.text = text;
                }
                self.mode = Mode::Flow;
            }
        }
    }

    fn mark(&mut self, mark: Mark) -> Close {
        self.inline.enter(mark);
        Close::Mark(mark)
    }

    fn open_list(&mut self, el: &Element) -> Close {
        // Eine Liste direkt in einer Liste (ohne `<li>`) gehört zum Punkt davor.
        let direct = self.lists.last().filter(|list| list.continues);
        let indented = match direct {
            Some(list) if self.blocks.containers.len() < MAX_NESTING => {
                self.blocks.containers.push(Container {
                    first: String::new(),
                    rest: " ".repeat(list.width),
                    used: true,
                    kind: ContainerKind::Item {
                        tight: false,
                        bullet: false,
                    },
                });
                true
            }
            _ => false,
        };
        let start = el
            .attr("start")
            .and_then(|v| v.trim().parse::<u32>().ok())
            .filter(|n| *n <= MAX_LIST_NUMBER);
        self.lists.push(List {
            ordered: el.name() == "ol",
            next: start.unwrap_or(1),
            continues: false,
            width: 2,
        });
        Close::List { indented }
    }

    fn open_item(&mut self) -> Close {
        // Innerhalb eines Punkts folgt die Unterliste ohne Leerzeile; eine Nummer außer 1 bräuchte sie aber.
        let nested = matches!(
            self.blocks.containers.last(),
            Some(Container {
                used: true,
                kind: ContainerKind::Item { .. },
                ..
            })
        );
        let (marker, tight) = match self.lists.last_mut() {
            Some(list) if list.ordered => {
                let number = list.next;
                list.next = (number + 1).min(MAX_LIST_NUMBER);
                (
                    format!("{number}. "),
                    list.continues || (nested && number == 1),
                )
            }
            Some(list) => ("- ".to_string(), list.continues || nested),
            None => ("- ".to_string(), false),
        };
        let continues = self
            .lists
            .last_mut()
            .is_some_and(|list| std::mem::take(&mut list.continues));
        if self.blocks.containers.len() >= MAX_NESTING {
            return Close::Item {
                indented: false,
                continues,
            };
        }
        if let Some(list) = self.lists.last_mut() {
            list.width = marker.len();
        }
        self.blocks.containers.push(Container {
            rest: " ".repeat(marker.len()),
            used: false,
            kind: ContainerKind::Item {
                tight,
                bullet: marker == "- ",
            },
            first: marker,
        });
        Close::Item {
            indented: true,
            continues,
        }
    }

    /// Link eines `<a>`; ohne `href`, mit `javascript:`, `data:` oder nicht auflösbarer Adresse bleibt nur der Text.
    fn link(&self, el: &Element) -> Option<Link> {
        let url = self.base.join(&clean_url_text(el.attr("href")?)).ok()?;
        if matches!(url.scheme(), "javascript" | "data") {
            return None;
        }
        let target = match url.fragment() {
            Some(fragment) if self.page_key.is_some() && page_key(&url) == self.page_key => {
                format!("#{fragment}")
            }
            _ => url.to_string(),
        };
        Some(Link {
            target,
            absolute: url.into(),
            title: el.attr("title").map(collapse).filter(|t| !t.is_empty()),
            written: false,
        })
    }

    fn image(&mut self, el: &Element) {
        let alt = el.attr("alt").map(collapse).unwrap_or_default();
        let target = el
            .attr("src")
            .map(clean_url_text)
            .filter(|src| !src.is_empty() && !is_data_uri(src))
            .and_then(|src| self.base.join(&src).ok());
        match target {
            Some(url) => self.inline.image(&alt, url.as_str()),
            None => self.inline.text(&alt),
        }
    }

    fn end_table(&mut self) {
        let Some(mut rows) = self.table.take() else {
            return;
        };
        self.cell_bytes = 0;
        rows.retain(|row| !row.is_empty());
        if rows.iter().flatten().all(|cell| cell.text.is_empty()) {
            return;
        }
        // Vor der Kopfzeile kennt GFM keine Zeilen; sie stehen als Absätze davor, damit die Reihenfolge stimmt.
        let head = rows
            .iter()
            .position(|row| row.iter().any(|cell| cell.header))
            .unwrap_or(0);
        for cell in rows.drain(..head).flatten() {
            if !cell.text.is_empty() {
                self.emit(&escape_lines(&cell.text));
            }
        }
        let grid = lay_out(rows, &mut self.fill_cells);
        let width = grid.iter().map(Vec::len).max().unwrap_or(0);
        let mut out = String::new();
        for (i, row) in grid.iter().enumerate() {
            if i > 0 {
                out.push('\n');
            }
            for cell in row {
                out.push_str("| ");
                out.push_str(&cell.replace('|', "\\|"));
                out.push(' ');
            }
            // Die Kopfzeile braucht alle Spalten; kürzere Zeilen darunter sind auch ohne Leerzellen gültig.
            let missing = width - row.len();
            let fill = if i == 0 {
                missing
            } else {
                take(&mut self.fill_cells, missing)
            };
            out.push_str(&"|  ".repeat(fill));
            out.push('|');
            if i == 0 {
                out.push('\n');
                out.push_str(&"| --- ".repeat(width));
                out.push('|');
            }
        }
        self.emit(&out);
    }
}

/// Entnimmt höchstens `wanted` aus dem Vorrat an Leerzellen; reicht er nicht, nichts.
fn take(left: &mut usize, wanted: usize) -> usize {
    if wanted > *left {
        return 0;
    }
    *left -= wanted;
    wanted
}

/// Löst `colspan` und `rowspan` in leere Zellen auf.
fn lay_out(rows: Vec<Vec<Cell>>, fill: &mut usize) -> Vec<Vec<String>> {
    let count = rows.len();
    // Je Spalte: wie viele weitere Zeilen eine Zelle von oben belegt.
    let mut taken: Vec<usize> = Vec::new();
    let mut grid = Vec::with_capacity(count);
    for (r, row) in rows.into_iter().enumerate() {
        let mut out: Vec<String> = Vec::with_capacity(row.len());
        let mut cells = row.into_iter();
        let mut next = cells.next();
        while next.is_some() || out.len() < taken.len() {
            let column = out.len();
            if taken.get(column).is_some_and(|n| *n > 0) || next.is_none() {
                if take(fill, 1) == 0 {
                    // Vorrat verbraucht: ab hier zählen keine Verbünde mehr.
                    taken.clear();
                    continue;
                }
                taken[column] = taken[column].saturating_sub(1);
                out.push(String::new());
                continue;
            }
            let cell = next.take().expect("oben geprüft");
            next = cells.next();
            let extra = take(fill, cell.colspan - 1);
            let below = match cell.rowspan {
                0 => count,
                n => n - 1,
            }
            .min(count - r - 1);
            let columns: Range<usize> = column..column + extra + 1;
            let covered = columns.end.min(taken.len());
            if let Some(old) = taken.get_mut(column..covered) {
                old.fill(0);
            }
            if below > 0 {
                if taken.len() < columns.end {
                    taken.resize(columns.end, 0);
                }
                taken[columns].fill(below);
            }
            out.push(cell.text);
            out.extend(std::iter::repeat_n(String::new(), extra));
        }
        while taken.last() == Some(&0) {
            taken.pop();
        }
        grid.push(out);
    }
    grid
}

/// Sprache eines Codeblocks aus der Klasse `language-<x>` bzw. `lang-<x>`.
fn code_language(el: &Element) -> String {
    el.attr("class")
        .unwrap_or_default()
        .split_ascii_whitespace()
        .find_map(|class| {
            class
                .strip_prefix("language-")
                .or_else(|| class.strip_prefix("lang-"))
        })
        .filter(|lang| {
            lang.chars()
                .all(|c| c.is_alphanumeric() || matches!(c, '+' | '-' | '#' | '.' | '_'))
        })
        .unwrap_or_default()
        .to_string()
}
