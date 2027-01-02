//! Auszeichnungen (`**`, `*`, `~~`) nur dort, wo ein CommonMark-Leser sie auch als solche liest (OUT-289).
//!
//! `<b>Preis:</b>10` ergäbe `**Preis:**10`; das zweite `**` steht zwischen Satzzeichen und Ziffer und beendet nach den
//! Regeln für „left-/right-flanking delimiter runs“ nichts, die Sternchen blieben sichtbar. [`Emphasis`] merkt sich
//! deshalb nur die Stellen und schreibt sie erst am Blockende: Es spielt nach, was ein Leser mit den Zeichen macht, und
//! lässt jedes Paar weg, das dabei nicht wieder herauskommt.
//!
//! Laufzeit: eine feste Zahl von Durchläufen, jeder linear zu den Stellen des Blocks.

use std::collections::HashSet;
use std::ops::Range;
use std::sync::LazyLock;

use fancy_regex::Regex;

/// So oft wird nach weggelassenen Paaren neu geprüft; danach entfallen alle Auszeichnungen des Blocks.
const MAX_ROUNDS: usize = 8;
/// Nie sind mehr als drei Auszeichnungen zugleich offen; tiefer zu suchen, hieße nur, dass schon etwas nicht aufgeht.
const MAX_SEARCH: usize = 8;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Style {
    Strong,
    Em,
    Del,
}

impl Style {
    fn marker(self) -> &'static str {
        match self {
            Style::Strong => "**",
            Style::Em => "*",
            Style::Del => "~~",
        }
    }

    fn char(self) -> char {
        if self == Style::Del {
            '~'
        } else {
            '*'
        }
    }
}

#[derive(Clone, Copy)]
enum Kind {
    Open(usize),
    Close(usize),
    /// Linktext wertet ein Leser für sich aus.
    LinkStart,
    LinkEnd,
}

/// Die Auszeichnungen eines Blocks als Stellen in seinem Text.
#[derive(Default)]
pub(super) struct Emphasis {
    events: Vec<(usize, Kind)>,
    pairs: Vec<Style>,
    /// Codespannen: Bereich im Text und Rohinhalt.
    codes: Vec<(Range<usize>, String)>,
}

/// Zusammenhängende gleiche Zeichen.
struct Run {
    char: char,
    len: usize,
    before: char,
    after: char,
}

#[derive(Clone, Copy, Default)]
struct Pair {
    open: usize,
    close: usize,
}

enum Step {
    Run(usize),
    LinkStart,
    LinkEnd,
}

/// Leser unterscheiden sich darin, ob Symbole (`€`, `→`) als Satzzeichen zählen (CommonMark 0.31) oder nicht (davor).
/// Eine Auszeichnung muss mit beiden lesbar sein.
#[derive(Clone, Copy)]
enum Reader {
    Current,
    Older,
}

#[derive(PartialEq, Eq)]
enum Class {
    Space,
    Punctuation,
    Other,
}

impl Reader {
    fn class(self, c: char) -> Class {
        static PUNCTUATION: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"\p{P}").expect("fester Ausdruck"));
        static SYMBOL: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"\p{S}").expect("fester Ausdruck"));
        let matches = |regex: &Regex| {
            regex
                .is_match(c.encode_utf8(&mut [0; 4]))
                .unwrap_or_default()
        };
        if c.is_alphanumeric() {
            Class::Other
        } else if c.is_whitespace() {
            Class::Space
        } else if c.is_ascii_punctuation()
            || (!c.is_ascii()
                && (matches(&PUNCTUATION) || (matches!(self, Reader::Current) && matches(&SYMBOL))))
        {
            Class::Punctuation
        } else {
            Class::Other
        }
    }

    /// Kann die Zeichenfolge eine Auszeichnung beginnen, kann sie eine beenden?
    fn flanking(self, run: &Run) -> (bool, bool) {
        let (before, after) = (self.class(run.before), self.class(run.after));
        let left = after != Class::Space && (after != Class::Punctuation || before != Class::Other);
        let right =
            before != Class::Space && (before != Class::Punctuation || after != Class::Other);
        (left, right)
    }
}

impl Emphasis {
    /// Beginn an der Stelle `at`; der Rückgabewert gehört an das passende [`Emphasis::close`].
    pub(super) fn open(&mut self, at: usize, style: Style) -> usize {
        self.pairs.push(style);
        self.events.push((at, Kind::Open(self.pairs.len() - 1)));
        self.pairs.len() - 1
    }

    pub(super) fn close(&mut self, at: usize, pair: usize) {
        self.events.push((at, Kind::Close(pair)));
    }

    pub(super) fn link_start(&mut self, at: usize) {
        self.events.push((at, Kind::LinkStart));
    }

    pub(super) fn link_end(&mut self, at: usize) {
        self.events.push((at, Kind::LinkEnd));
    }

    pub(super) fn code(&mut self, place: Range<usize>, raw: String) {
        self.codes.push((place, raw));
    }

    /// Das letzte Zeichen vor `end` wird maskiert: Was dahinter steht, rückt um eine Stelle weiter.
    pub(super) fn shift_end(&mut self, end: usize) {
        for (at, _) in self
            .events
            .iter_mut()
            .rev()
            .take_while(|(at, _)| *at == end)
        {
            *at += 1;
        }
    }

    /// An der Stelle `place` kommt ein Zeichen dazu: Alles dahinter rückt um eine Stelle weiter.
    pub(super) fn shift_after(&mut self, place: usize) {
        for (at, _) in self
            .events
            .iter_mut()
            .rev()
            .take_while(|(at, _)| *at > place)
        {
            *at += 1;
        }
    }

    /// Setzt die lesbaren Auszeichnungen in `text` ein. Alle Paare sind geschlossen.
    pub(super) fn apply(self, text: String) -> String {
        if self.pairs.is_empty() {
            return text;
        }
        let mut kept = vec![true; self.pairs.len()];
        let mut settled = false;
        for _ in 0..MAX_ROUNDS {
            let failed = self.unreadable(&text, &kept);
            if failed.is_empty() {
                settled = true;
                break;
            }
            for pair in failed {
                kept[pair] = false;
            }
        }
        if !settled {
            kept.fill(false);
        }
        let mut out = String::with_capacity(text.len() + 4 * self.pairs.len());
        let mut done = 0;
        let mut codes = self.codes.into_iter().peekable();
        let markers = self.events.iter().filter_map(|(at, kind)| match kind {
            Kind::Open(pair) | Kind::Close(pair) if kept[*pair] => {
                Some((*at, self.pairs[*pair].marker()))
            }
            _ => None,
        });
        for (at, marker) in markers.chain([(text.len(), "")]) {
            // Codespannen, zwischen denen nichts mehr steht, werden eine: `` `a``b` `` läse sich als eine Spanne mit Backticks.
            while let Some((place, mut raw)) = codes.next_if(|(place, _)| place.end <= at) {
                let mut end = place.end;
                let mut merged = false;
                while let Some((next, more)) =
                    codes.next_if(|(next, _)| next.start == end && next.end <= at)
                {
                    raw.push_str(&more);
                    end = next.end;
                    merged = true;
                }
                if merged {
                    out.push_str(&text[done..place.start]);
                    super::push_code(&raw, &mut out);
                    done = end;
                }
            }
            out.push_str(&text[done..at]);
            out.push_str(marker);
            done = at;
        }
        out
    }

    /// Paare aus `kept`, die ein Leser nicht als solche erkennt. Zuerst nur jene, deren Zeichen selbst nicht öffnen bzw.
    /// schließen können; erst wenn es davon keine mehr gibt, jene, die an ihren Nachbarn scheitern.
    fn unreadable(&self, text: &str, kept: &[bool]) -> Vec<usize> {
        let (runs, steps, places) = self.runs(text, kept);
        let readers = [Reader::Current, Reader::Older].map(|reader| {
            runs.iter()
                .map(|run| reader.flanking(run))
                .collect::<Vec<_>>()
        });
        let pairs = || (0..kept.len()).filter(|pair| kept[*pair]);
        let failed: Vec<usize> = pairs()
            .filter(|pair| {
                let Pair { open, close } = places[*pair];
                let split = self.pairs[*pair] == Style::Del
                    && (runs[open].len != 2 || runs[close].len != 2);
                split || readers.iter().any(|f| !f[open].0 || !f[close].1)
            })
            .collect();
        if !failed.is_empty() {
            return failed;
        }
        let read = readers.map(|flanking| read(&runs, &steps, &flanking));
        pairs()
            .filter(|pair| {
                let Pair { open, close } = places[*pair];
                let key = (open, close, self.pairs[*pair]);
                read.iter().any(|found| !found.contains(&key))
            })
            .collect()
    }

    fn runs(&self, text: &str, kept: &[bool]) -> (Vec<Run>, Vec<Step>, Vec<Pair>) {
        let mut runs: Vec<Run> = Vec::new();
        let mut steps = Vec::new();
        let mut places = vec![Pair::default(); kept.len()];
        // Stelle der letzten Zeichenfolge.
        let mut last = None;
        for (at, kind) in &self.events {
            let pair = match kind {
                Kind::LinkStart => {
                    steps.push(Step::LinkStart);
                    continue;
                }
                Kind::LinkEnd => {
                    steps.push(Step::LinkEnd);
                    continue;
                }
                Kind::Open(pair) | Kind::Close(pair) => *pair,
            };
            if !kept[pair] {
                continue;
            }
            let style = self.pairs[pair];
            let adjacent = last == Some(*at);
            match runs.last_mut() {
                Some(run) if adjacent && run.char == style.char() => {
                    run.len += style.marker().len()
                }
                previous => {
                    let before = match previous {
                        Some(run) if adjacent => {
                            run.after = style.char();
                            run.char
                        }
                        // Der Blockanfang zählt wie Leerraum, ebenso das Ende.
                        _ => text[..*at].chars().next_back().unwrap_or(' '),
                    };
                    steps.push(Step::Run(runs.len()));
                    runs.push(Run {
                        char: style.char(),
                        len: style.marker().len(),
                        before,
                        after: text[*at..].chars().next().unwrap_or(' '),
                    });
                }
            }
            last = Some(*at);
            let run = runs.len() - 1;
            match kind {
                Kind::Open(_) => places[pair].open = run,
                _ => places[pair].close = run,
            }
        }
        (runs, steps, places)
    }
}

/// Auswertung nach CommonMark („process emphasis“): welche Zeichenfolgen sich zu welcher Auszeichnung verbinden.
fn read(runs: &[Run], steps: &[Step], flanking: &[(bool, bool)]) -> HashSet<(usize, usize, Style)> {
    let mut found = HashSet::new();
    // Zeichenfolgen, die noch öffnen können, mit ihrer Restlänge.
    let mut stack: Vec<(usize, usize)> = Vec::new();
    let mut bottom = 0;
    for step in steps {
        let index = match step {
            Step::LinkStart => {
                bottom = stack.len();
                continue;
            }
            Step::LinkEnd => {
                stack.truncate(bottom);
                bottom = 0;
                continue;
            }
            Step::Run(index) => *index,
        };
        let run = &runs[index];
        let (can_open, can_close) = flanking[index];
        let mut left = run.len;
        while can_close && left > 0 {
            let lowest = bottom.max(stack.len().saturating_sub(MAX_SEARCH));
            let Some(at) = (lowest..stack.len()).rev().find(|at| {
                let (other, rest) = stack[*at];
                let opener = &runs[other];
                if opener.char != run.char {
                    return false;
                }
                if run.char == '~' {
                    return rest == left;
                }
                let both = can_open || flanking[other].1;
                !both
                    || !(opener.len + run.len).is_multiple_of(3)
                    || (opener.len.is_multiple_of(3) && run.len.is_multiple_of(3))
            }) else {
                break;
            };
            stack.truncate(at + 1);
            let (other, rest) = &mut stack[at];
            let (style, used) = match run.char {
                '~' => (Style::Del, left),
                _ if *rest >= 2 && left >= 2 => (Style::Strong, 2),
                _ => (Style::Em, 1),
            };
            found.insert((*other, index, style));
            *rest -= used;
            left -= used;
            if *rest == 0 {
                stack.pop();
            }
        }
        if can_open && left > 0 {
            stack.push((index, left));
        }
    }
    found
}
