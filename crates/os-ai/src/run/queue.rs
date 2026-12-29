//! KI-Warteschlange während des Crawls (08 AI-039, Nutzerentscheidung E-6 a; AI-020 [M4], Nachtrag K4-13; AI-032,
//! Nachtrag K4-24; M4-D05): Umsetzung von [`os_model::ai::hook::AiQueue`] für die Decision-Fragen.
//!
//! Je Crawl-Lauf eine Sitzung auf einem eigenen Thread mit eigener (einfädiger) tokio-Laufzeit und eigener Verbindung
//! zur Crawl-Datei:
//! * **Gespeicherte KI-Eingaben:** Mit der Profil-Option „KI-Eingaben speichern“ (Standard an) schreibt die Sitzung je
//!   interner HTML-Seite mit Status 200 die aufbereiteten Eingaben (`os_store::ai::inputs`) – auch ohne aktive Fragen.
//!   Die Sitzung öffnet die Datei vor dem Lauf-Schloss ([`file_lock`]) und schreibt die Eingaben auch, während sie auf
//!   das Schloss wartet; [`AiQueueSession::inputs_stored`] wird fertig, sobald alles vorher Übergebene geschrieben ist
//!   (nur lokale Arbeit, nie ein KI-Request). Die Engine ruft es vor dem Schreiben des Endzustands.
//! * **Automatische Ausführung:** Sind Fragen aktiv und ist die Option „automatische Ausführung“ an (Standard), laufen die
//!   Fragen für jede gecrawlte Seite; Ergebnisse stehen während des Crawls in der Datei. Jeder Teil-Lauf ist ein
//!   `DecisionRun` über die seit dem letzten Teil gekommenen Seiten (`Selection::Open`), mit dem Besitz als
//!   `OwnerLease` (passiv, solange die eigene Engine den Crawl führt; Übernahme nach ihrem Ende, K11).
//! * **Lebenszyklus:** Pause bzw. Stopp senden keinen neuen Request, laufende werden übernommen; Ende ohne Stoppen
//!   (`queue_empty`, `limit_reached`): die Warteschlange läuft, bis sie leer ist, erst dann wird die Zukunft von
//!   [`AiQueueSession::end`] fertig (die Engine ruft danach `on_finished`); Abbruch verwirft laufende Requests.
//! * **Fortsetzen:** dieselbe Laufzeile (`ai_runs`, K4-27) mit ihrer Bestätigung; die bereits gecrawlten Seiten kommen
//!   aus der Crawl-Datei (Leser der Engine), gesendet werden genau die offenen Einträge.
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use os_model::ai::hook::{
    AiQueue, AiQueueDone, AiQueueEnd, AiQueueSession, AiQueueStart, InputSource, PageAiFields,
    PageTextReader,
};
use os_model::ai::prompts::{PromptDef, PromptPageReader};
use os_model::budget::MicroUsd;
use os_model::CrawlConfig;
use os_store::ai::inputs::{self, StoredInputs};
use os_store::{CrawlFile, OpenMode};
use tokio::sync::{mpsc, watch};

use super::env::RunEnv;
use super::items;
use super::job::{self, Tools};
use super::lists::{self, ModelListLoader, ModelNeed};
use crate::decisions::exec::{
    ActiveQuestion, Confirmation, ControlState, RunControl, RunEnd, RunItem, Selection,
};
use crate::tasks::prompts::{self, run as prompt_run};

/// Pause vor dem nächsten Blick auf Seiten, deren Zeile der Crawl noch nicht geschrieben hat.
const UNWRITTEN_WAIT: std::time::Duration = std::time::Duration::from_millis(250);

/// Baut die Umgebung eines Laufs aus der Konfiguration des Crawls und der Besitzerart.
pub type EnvFactory =
    Arc<dyn Fn(&CrawlConfig, &'static str) -> Result<RunEnv, String> + Send + Sync>;

/// KI-Warteschlange einer Anwendung.
#[derive(Clone)]
pub struct DecisionQueue {
    env: EnvFactory,
    lists: Option<ModelListLoader>,
}

impl std::fmt::Debug for DecisionQueue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DecisionQueue").finish_non_exhaustive()
    }
}

impl DecisionQueue {
    pub fn new(env: EnvFactory) -> Self {
        Self { env, lists: None }
    }

    /// Lädt fehlende Modelllisten auf dem Thread der Sitzung, bevor die ersten Einträge hinausgehen (AI-011, Klarstellung
    /// 27.12.2026). Der Crawl wartet nicht darauf.
    pub fn with_lists(mut self, lists: ModelListLoader) -> Self {
        self.lists = Some(lists);
        self
    }
}

/// Gespeicherte KI-Eingaben aus den Feldern einer geparsten Seite.
pub fn stored_inputs(page: &PageAiFields) -> StoredInputs {
    page.into()
}

/// Je Crawl-Datei höchstens ein sendender KI-Lauf über die Decision-Fragen (eine Sitzung nach dem Fortsetzen bzw. ein
/// Lauf aus der Pause wartet, bis der vorige seine laufenden Requests übernommen hat – sonst ginge ein laufender Eintrag
/// zweimal hinaus).
pub(crate) fn file_lock(path: &Path) -> Arc<tokio::sync::Mutex<()>> {
    static LOCKS: OnceLock<Mutex<HashMap<PathBuf, Arc<tokio::sync::Mutex<()>>>>> = OnceLock::new();
    let key = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    LOCKS
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .entry(key)
        .or_default()
        .clone()
}

enum Msg {
    Page(Box<PageAiFields>),
    End(AiQueueEnd),
    /// „Starten“ im Kostenvoranschlag während des Crawls (AI-012): die wartenden Einträge gehen hinaus.
    Confirm,
    /// Antwortet, sobald die gespeicherten KI-Eingaben aller vorher übergebenen Seiten geschrieben sind.
    Stored(tokio::sync::oneshot::Sender<()>),
    /// Leser der Seitentexte für den Embedding-Lauf nach dem Crawl (04 INTEG-180).
    Texts(PageTextReader),
    /// Leser der Seitenangaben für eigene Prompts (04 INTEG-163).
    PromptPages(PromptPageReader),
}

/// Sitzung im Register: Kennung, Kanal und „wartet auf die Kostenbestätigung“.
type Registered = (u64, mpsc::UnboundedSender<Msg>, Arc<AtomicBool>);
type Senders = Mutex<HashMap<PathBuf, Registered>>;

/// Sitzungen dieses Prozesses je Crawl-Datei (für die Kostenbestätigung während des Crawls).
fn senders() -> &'static Senders {
    static SENDERS: OnceLock<Senders> = OnceLock::new();
    SENDERS.get_or_init(Default::default)
}

fn canonical(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// Kostenbestätigung („Starten“, AI-012) für die laufende KI-Warteschlange des Crawls `path`: Die Laufzeile erhält
/// `confirmed_at` (K4-27), die Einträge mit `Pending (confirmation)` und alle folgenden gehen ohne neuen Voranschlag
/// hinaus. Nur, wenn die Warteschlange gerade auf die Bestätigung wartet (08 AI-020, Nachtrag 28.11.2026, einzige
/// Ausnahme von der Abweisung bei laufendem Crawl); sonst `false` – keine Sitzung, automatische Ausführung aus oder
/// nichts wartet.
pub fn confirm_running(path: &Path) -> bool {
    senders()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .get(&canonical(path))
        .is_some_and(|(_, tx, awaiting)| {
            awaiting.load(Ordering::SeqCst) && tx.send(Msg::Confirm).is_ok()
        })
}

/// Wartet die KI-Warteschlange des laufenden Crawls `path` auf die Kostenbestätigung (AI-012; Einträge
/// `Pending (confirmation)`)? Für die Oberfläche (M4-D02b, E14 (1): Bestätigung während des Crawls über
/// [`confirm_running`]).
pub fn awaiting_confirmation(path: &Path) -> bool {
    senders()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .get(&canonical(path))
        .is_some_and(|(_, _, awaiting)| awaiting.load(Ordering::SeqCst))
}

struct Session {
    tx: mpsc::UnboundedSender<Msg>,
    /// Option „KI-Eingaben speichern“.
    store: bool,
    control: RunControl,
    done: watch::Receiver<bool>,
}

impl AiQueueSession for Session {
    fn page(&self, page: PageAiFields) {
        let _ = self.tx.send(Msg::Page(Box::new(page)));
    }

    fn prompt_pages(&self, reader: PromptPageReader) {
        let _ = self.tx.send(Msg::PromptPages(reader));
    }

    fn inputs_stored(&self) -> AiQueueDone {
        if !self.store {
            return Box::pin(std::future::ready(()));
        }
        let (reply, written) = tokio::sync::oneshot::channel();
        let sent = self.tx.send(Msg::Stored(reply)).is_ok();
        // Ist die Sitzung schon beendet (Kanal zu bzw. Antwort verworfen), gibt es nichts mehr abzuwarten.
        Box::pin(async move {
            if sent {
                let _ = written.await;
            }
        })
    }

    fn page_texts(&self, reader: PageTextReader) {
        let _ = self.tx.send(Msg::Texts(reader));
    }

    fn end(&self, end: AiQueueEnd) -> AiQueueDone {
        // Sofort wirksam (auch wenn die Zukunft nie abgewartet wird): kein neuer Request ab jetzt.
        match end {
            AiQueueEnd::Paused => self.control.pause(),
            AiQueueEnd::Stopped => self.control.stop(),
            AiQueueEnd::Abort => self.control.abort(),
            AiQueueEnd::Drain => {}
        }
        let _ = self.tx.send(Msg::End(end));
        let mut done = self.done.clone();
        // Fertig, wenn die Sitzung das Ende umgesetzt hat: laufende Requests übernommen (Pause, Stopp) bzw.
        // abgebrochen, offene Einträge als `Pending` geschrieben, bei `Drain` die Warteschlange leer.
        Box::pin(async move {
            let _ = done.wait_for(|d| *d).await;
        })
    }
}

impl AiQueue for DecisionQueue {
    fn begin(&self, start: AiQueueStart) -> Option<Arc<dyn AiQueueSession>> {
        let cfg = &start.config;
        let resolved = items::resolve_active_questions(cfg, &[]);
        let mut questions = resolved.questions;
        for e in &resolved.errors {
            super::note(format!("KI-Frage nicht ausführbar: {}", e));
        }
        // Profileintrag mit der `id` einer Systemfrage: Die Frage läuft (als Systemfrage), daher ohne „nicht
        // ausführbar“ (08 AI-031, Nachtrag 29.11.2026, K4-63).
        for question in resolved.shadowed {
            super::note(super::job::RunNotice::ProfileEntryShadowed { question }.diagnostic_de());
        }
        // Fragen mit Segment-Bereich haben während des Crawls keine Einträge und keinen Request; sie laufen erst in
        // einem KI-Lauf nach dem Crawl (08 AI-020, Nachtrag 28.11.2026, N01 E19).
        questions.retain(|q| {
            let segment = q.def.scope().segment;
            if segment.is_some() {
                super::note(format!(
                    "KI-Frage {} läuft erst nach dem Crawl: {}",
                    q.def.id,
                    super::job::SEGMENT_AFTER_CRAWL_DE
                ));
            }
            segment.is_none()
        });
        let mut active = prompts::active_prompts(cfg, &[]);
        active.hold_images(cfg);
        active.hold_segments(cfg, &active.segments());
        for notice in &active.notices {
            super::note(format!("KI-Prompt {}", notice.message_de()));
        }
        // AI-026, „Wann“: Bilder werden nie während des laufenden Crawls geladen.
        questions.retain(|q| {
            let image = q.def.subject == crate::decisions::format::Subject::Image;
            if image {
                super::note(format!(
                    "KI-Frage {} läuft erst nach dem Crawl: {}",
                    q.def.id,
                    items::IMAGE_AFTER_CRAWL_DE
                ));
            }
            !image
        });
        let auto = cfg.ai.auto_run.get() && !(questions.is_empty() && active.prompts.is_empty());
        let store = cfg.ai.store_inputs.get();
        // Seitenvektoren entstehen nach dem Crawl in einem Zug (04 INTEG-180): Erst dann stehen Indexierbarkeit und Texte fest.
        let embeddings = cfg.ai.auto_run.get()
            && match crate::embeddings::run::check(cfg) {
                Ok(_) => true,
                Err(crate::embeddings::run::EmbeddingJobError::Disabled) => false,
                Err(e) => {
                    super::note(format!("Keine Embeddings: {e}"));
                    false
                }
            };
        if !auto && !store && !embeddings {
            return None;
        }
        let env = if auto || embeddings {
            match (self.env)(cfg, start.owner_kind) {
                Ok(env) => Some(env),
                Err(e) => {
                    super::note(format!(
                        "KI-Umgebung nicht verfügbar; nur Speicherung der KI-Eingaben: {}",
                        e
                    ));
                    None
                }
            }
        } else {
            None
        };
        let (tx, rx) = mpsc::unbounded_channel();
        let (done_tx, done) = watch::channel(false);
        let control = RunControl::new();
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let id = NEXT.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let awaiting = Arc::new(AtomicBool::new(false));
        senders().lock().unwrap_or_else(|p| p.into_inner()).insert(
            canonical(&start.crawl_file),
            (id, tx.clone(), awaiting.clone()),
        );
        let worker = Worker {
            lists: self.lists.clone(),
            awaiting,
            embeddings: env.clone().filter(|_| embeddings),
            env: env.filter(|_| auto),
            questions,
            prompts: active.prompts,
            store,
            start,
            control: control.clone(),
            id,
        };
        let spawned = std::thread::Builder::new()
            .name("os-ai-queue".into())
            .spawn(move || {
                match tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                {
                    Ok(rt) => rt.block_on(worker.run(rx)),
                    Err(e) => super::note(format!("KI-Warteschlange ohne Laufzeit: {}", e)),
                }
                let _ = done_tx.send(true);
            });
        if let Err(e) = spawned {
            super::note(format!("KI-Warteschlange nicht gestartet: {}", e));
            return None;
        }
        Some(Arc::new(Session {
            tx,
            store,
            control,
            done,
        }))
    }
}

struct Worker {
    lists: Option<ModelListLoader>,
    env: Option<RunEnv>,
    /// Umgebung des Embedding-Laufs nach dem Crawl; leer = keiner.
    embeddings: Option<RunEnv>,
    /// Wartet auf die Kostenbestätigung (für [`confirm_running`]).
    awaiting: Arc<AtomicBool>,
    questions: Vec<ActiveQuestion>,
    /// Eigene Prompts (04 INTEG-162).
    prompts: Vec<PromptDef>,
    store: bool,
    start: AiQueueStart,
    control: RunControl,
    /// Kennung im Register der Sitzungen.
    id: u64,
}

impl Drop for Worker {
    fn drop(&mut self) {
        let mut senders = senders().lock().unwrap_or_else(|p| p.into_inner());
        let key = canonical(&self.start.crawl_file);
        if senders.get(&key).is_some_and(|(id, _, _)| *id == self.id) {
            senders.remove(&key);
        }
    }
}

/// Seiten aus der Datei (`existing`) und frisch gemeldete Seiten (`fresh`) zusammenführen: je `url_id` eine Seite, die
/// frisch gemeldete (die letzte) gewinnt; Reihenfolge der Datei zuerst, dann die frischen.
fn merge_pages(existing: Vec<PageAiFields>, fresh: Vec<PageAiFields>) -> Vec<PageAiFields> {
    let mut last: HashMap<i64, usize> = HashMap::new();
    for (i, p) in fresh.iter().enumerate() {
        last.insert(p.url_id, i);
    }
    let mut out: Vec<PageAiFields> = existing
        .into_iter()
        .filter(|p| !last.contains_key(&p.url_id))
        .collect();
    out.extend(
        fresh
            .into_iter()
            .enumerate()
            .filter(|(i, p)| last.get(&p.url_id) == Some(i))
            .map(|(_, p)| p),
    );
    out
}

/// Zustand einer Sitzung zwischen den Nachrichten.
#[derive(Default)]
struct Inbox {
    pending: Vec<PageAiFields>,
    /// Seiten, deren Einträge auf die Kostenbestätigung warten (`Pending (confirmation)`).
    waiting: Vec<PageAiFields>,
    to_store: Vec<(i64, StoredInputs)>,
    /// Warten auf das Schreiben der gespeicherten KI-Eingaben ([`Msg::Stored`]).
    stored: Vec<tokio::sync::oneshot::Sender<()>>,
    texts: Option<PageTextReader>,
    end: Option<AiQueueEnd>,
    confirm: bool,
    prompt_pages: Option<PromptPageReader>,
    /// HTML-Seiten, für die die eigenen Prompts noch laufen.
    prompt_ids: Vec<i64>,
    /// Davon wartend auf die Kostenbestätigung.
    prompt_waiting: Vec<i64>,
}

impl Inbox {
    fn take(&mut self, msg: Msg, store: bool, ki: bool) {
        match msg {
            Msg::Page(page) => {
                if store && page.is_html_200() && page.source == InputSource::Parsed {
                    self.to_store.push((page.url_id, stored_inputs(&page)));
                }
                if ki {
                    self.pending.push(*page);
                }
            }
            Msg::End(end) => {
                // Ein Abbruch überholt alles; sonst gilt das erste Ende.
                if self.end.is_none() || end == AiQueueEnd::Abort {
                    self.end = Some(end);
                }
            }
            Msg::Confirm => self.confirm = true,
            Msg::Stored(reply) => self.stored.push(reply),
            Msg::Texts(reader) => self.texts = Some(reader),
            Msg::PromptPages(reader) => self.prompt_pages = Some(reader),
        }
    }
}

impl Worker {
    async fn run(mut self, mut rx: mpsc::UnboundedReceiver<Msg>) {
        let path = self.start.crawl_file.clone();
        let _registered = super::controls().register(&path, self.control.clone());
        let mut inbox = Inbox::default();
        // Die Datei vor dem Lauf-Schloss öffnen: Das Schloss gilt nur dem Senden; die gespeicherten KI-Eingaben werden
        // auch geschrieben, während eine frühere Sitzung bzw. ein KI-Lauf derselben Datei es noch hält.
        let file = match CrawlFile::open(&path, OpenMode::ReadWrite) {
            Ok(f) => f,
            Err(e) => {
                super::note(format!(
                    "KI-Warteschlange: Crawl-Datei nicht geöffnet: {}",
                    e
                ));
                while let Some(msg) = rx.recv().await {
                    if matches!(msg, Msg::End(_)) {
                        break;
                    }
                }
                return;
            }
        };
        let conn = file.conn();
        let lock = file_lock(&path);
        let _turn = {
            let acquire = lock.lock();
            tokio::pin!(acquire);
            loop {
                tokio::select! {
                    turn = &mut acquire => break turn,
                    Some(msg) = rx.recv() => {
                        inbox.take(msg, self.store, self.env.is_some());
                        self.flush(conn, &mut inbox);
                    }
                }
            }
        };
        self.load_lists(conn, &mut rx, &mut inbox).await;
        let ki = self.env.is_some();
        let mut run = None;
        if let Some(env) = &self.env {
            match self.prepare(env, conn) {
                Ok(state) => run = Some(state),
                Err(e) => super::note(format!("KI-Lauf nicht vorbereitet: {}", e)),
            }
            if let (Some(_), Some(loader)) = (&run, &self.start.existing) {
                match loader(&path, &self.start.config) {
                    Ok(pages) => {
                        // Bereits gecrawlte Seiten vor denen, die während des Wartens auf das Schloss kamen; jede URL
                        // nur einmal, die frisch gemeldete Seite gewinnt (08 AI-020, Nachtrag 28.11.2026: „Fortsetzen
                        // legt ihn an und sendet ihn genau einmal“).
                        let later = std::mem::take(&mut inbox.pending);
                        inbox.pending = merge_pages(pages, later);
                    }
                    Err(e) => super::note(format!("Seiten zum Fortsetzen nicht gelesen: {}", e)),
                }
            }
        }
        let ki = ki && run.is_some();
        // Adapter-Instanzen je KI-Lauf (E8): ein Satz für alle Teil-Läufe dieser Sitzung, damit eine Kontingentsperre
        // für den ganzen Lauf gilt (AI-020, Nachtrag 26.11.2026).
        let tools = self.env.as_ref().map(Tools::new);
        // M4-D02b: Pausen der Anbieter für den Hinweis in der API-Fortschrittsanzeige (08 AI-017).
        let _limiter = tools
            .as_ref()
            .map(|t| super::controls().register_limiter(&path, t.limiter.clone()));
        let save_failed = || tools.as_ref().is_some_and(|t| t.limiter.saves_exhausted());
        let prompt_env = self.env.as_ref().filter(|_| !self.prompts.is_empty());
        let mut session: Option<prompt_run::Session<'_>> = None;
        let mut completed = false;
        loop {
            while let Ok(msg) = rx.try_recv() {
                inbox.take(msg, self.store, ki);
            }
            self.flush(conn, &mut inbox);
            if let (Some(env), Some(state), true) = (&self.env, run.as_mut(), inbox.confirm) {
                inbox.confirm = false;
                if let Err(e) = os_store::ai::answers::set_confirmed_at(
                    conn,
                    state.run_id,
                    &env.clock.now().to_db(),
                ) {
                    super::note(format!("Kostenbestätigung nicht gespeichert: {}", e));
                }
                state.confirmed = true;
                state.awaiting_confirmation = false;
                self.awaiting.store(false, Ordering::SeqCst);
                let waiting = std::mem::take(&mut inbox.waiting);
                inbox.pending.extend(waiting);
                let waiting = std::mem::take(&mut inbox.prompt_waiting);
                inbox.prompt_ids.extend(waiting);
            }
            // Nach wiederholt gescheitertem Speichern geht im ganzen Crawl nichts mehr hinaus (AI-020, Klarstellung 23.12.2026).
            let sending = self.control.state() == ControlState::Running && !save_failed();
            if let (Some(state), true, false) = (run.as_mut(), sending, inbox.pending.is_empty()) {
                let env = self.env.as_ref().expect("KI-Umgebung");
                let tools = tools.as_ref().expect("Werkzeuge des KI-Laufs");
                let chunk = std::mem::take(&mut inbox.pending);
                if prompt_env.is_some() {
                    let html = chunk.iter().filter(|p| p.is_html_200());
                    inbox.prompt_ids.extend(html.map(|p| p.url_id));
                }
                if self.questions.is_empty() {
                    continue;
                }
                let end = self
                    .dispatch(env, tools, state, conn, &chunk, &mut rx, &mut inbox, ki)
                    .await;
                if end == Some(RunEnd::NeedsConfirmation) {
                    state.awaiting_confirmation = true;
                    self.awaiting.store(true, Ordering::SeqCst);
                    inbox.waiting.extend(chunk);
                }
                continue;
            }
            let ready = sending && !inbox.prompt_ids.is_empty();
            if let (Some(env), Some(tools), Some(state), true) =
                (prompt_env, tools.as_ref(), run.as_mut(), ready)
            {
                if session.is_none() {
                    session = inbox.prompt_pages.clone().map(|reader| {
                        let cfg = &self.start.config;
                        prompt_run::Session::new(env, tools, &path, cfg, reader, &self.prompts)
                    });
                }
                let Some(session) = &session else {
                    super::note("KI-Prompts ohne Leser der Seiten".to_string());
                    inbox.prompt_ids.clear();
                    continue;
                };
                // Vor dem Ende des Crawls kann die Zeile einer gemeldeten Seite noch fehlen; danach steht alles in der Datei.
                let crawling = inbox.end.is_none();
                let ids = std::mem::take(&mut inbox.prompt_ids);
                let (unwritten, ids): (Vec<i64>, Vec<i64>) = ids.into_iter().partition(|id| {
                    crawling
                        && matches!(os_store::ai::prompt_results::in_scope(conn, *id), Ok(None))
                });
                inbox.prompt_ids = unwritten;
                if !ids.is_empty() {
                    self.run_prompts(env, session, state, conn, ids, &mut rx, &mut inbox, ki)
                        .await;
                } else if let Ok(Some(msg)) = tokio::time::timeout(UNWRITTEN_WAIT, rx.recv()).await
                {
                    inbox.take(msg, self.store, ki);
                }
                continue;
            }
            match inbox.end {
                // Ende ohne Stoppen: leer = fertig; sonst wurde inzwischen pausiert bzw. gestoppt (nichts mehr senden).
                Some(AiQueueEnd::Drain) => {
                    completed =
                        (inbox.pending.is_empty() && inbox.prompt_ids.is_empty()) || run.is_none();
                    break;
                }
                Some(_) => break,
                None => {}
            }
            match rx.recv().await {
                Some(msg) => inbox.take(msg, self.store, ki),
                None => break,
            }
        }
        self.awaiting.store(false, Ordering::SeqCst);
        while let Ok(msg) = rx.try_recv() {
            inbox.take(msg, self.store, ki);
        }
        self.flush(conn, &mut inbox);
        // „Ein offener Eintrag ist eine Zeile“ (08 AI-020, Nachtrag 28.11.2026): Seiten, die nach Pause, Stopp, Abbruch
        // bzw. SIGINT nicht mehr gesendet wurden, erhalten ihre Zeile (`Pending`, außerhalb des Geltungsbereichs
        // `Skipped (scope)`), ohne Request und ohne Reservierung – gemeinsam für App, CLI und MCP.
        if let (Some(env), Some(tools), true) = (prompt_env, tools.as_ref(), run.is_some()) {
            let html = inbox.pending.iter().filter(|p| p.is_html_200());
            let mut ids: Vec<i64> = html.map(|p| p.url_id).collect();
            ids.append(&mut inbox.prompt_ids);
            if let (false, Some(reader)) = (ids.is_empty(), inbox.prompt_pages.clone()) {
                let cfg = &self.start.config;
                let session =
                    prompt_run::Session::new(env, tools, &path, cfg, reader, &self.prompts);
                if let Err(e) = session.mark_open(conn, &ids) {
                    super::note(format!("Offene KI-Prompts nicht geschrieben: {e}"));
                }
            }
        }
        if run.is_some() && !inbox.pending.is_empty() {
            if let Err(e) = items::mark_open(conn, &self.questions, &inbox.pending) {
                super::note(format!("Offene KI-Einträge nicht geschrieben: {}", e));
            }
        }
        // K4-54 (a): Kontoablehnung je Anbieter dieser Sitzung als Diagnosemeldung (nennt den Anbieter, nie den
        // Schlüssel); die Einträge tragen den Status der Ablehnung.
        for (provider, rejection) in tools.iter().flat_map(|t| t.adapters.rejections()) {
            super::note(
                super::job::RunNotice::ProviderRejected {
                    provider: provider.to_string(),
                    http_status: rejection.http_status,
                }
                .diagnostic_de(),
            );
        }
        let save_failed = save_failed();
        if save_failed {
            super::note(super::job::RunNotice::SaveFailed.diagnostic_de());
        }
        if let (Some(env), Some(state)) = (&self.env, &run) {
            let stopped = self.control.state() == ControlState::Stopped;
            if completed || stopped || save_failed {
                if let Err(e) =
                    os_store::ai::answers::finish_run(conn, state.run_id, &env.clock.now().to_db())
                {
                    super::note(format!("Laufzeile nicht abgeschlossen: {}", e));
                }
            }
        }
        // Die Schwelle gilt für die Summe des Crawls (AI-012), nach „Starten“ nur noch für die Embeddings.
        let confirmation = match &run {
            Some(state) if state.confirmed => job::JobConfirmation::Unconfirmed,
            state => job::JobConfirmation::UnconfirmedInCrawl {
                earlier: state.as_ref().map_or(MicroUsd(0), |s| s.expected.get()),
            },
        };
        // Der Embedding-Lauf nimmt das Lauf-Schloss selbst. Das Budget des Crawls bleibt offen, damit auch nicht gespeicherte
        // Kosten weiter zählen (AI-013, Klarstellung 23.12.2026).
        let _ledger = run.map(|state| state.ledger);
        drop(_turn);
        if inbox.end == Some(AiQueueEnd::Drain)
            && self.control.state() == ControlState::Running
            && !save_failed
        {
            if let (Some(env), Some(texts)) = (&self.embeddings, inbox.texts.take()) {
                self.embed(env, texts, inbox.prompt_pages.take(), confirmation)
                    .await;
            }
        }
    }

    /// Lädt die Modelllisten, die den Fragen, Prompts und Embeddings dieser Sitzung fehlen, und nimmt währenddessen weitere
    /// Nachrichten an. Pause, Stopp und Abbruch beenden das Warten; dann geht ohnehin nichts mehr hinaus.
    async fn load_lists(
        &mut self,
        conn: &os_store::ai::cache::Connection,
        rx: &mut mpsc::UnboundedReceiver<Msg>,
        inbox: &mut Inbox,
    ) {
        let Some(loader) = self.lists.take() else {
            return;
        };
        let Some(env) = self.env.as_ref().or(self.embeddings.as_ref()).cloned() else {
            return;
        };
        let mut needs: Vec<ModelNeed> = Vec::new();
        if self.env.is_some() {
            needs.extend(lists::question_needs(&env, &self.questions));
            needs.extend(self.prompts.iter().filter_map(prompts::model_need));
        }
        if self.embeddings.is_some() {
            needs.extend(crate::embeddings::run::model_need(&env, &self.start.config));
        }
        let ki = self.env.is_some();
        let mut state = self.control.subscribe();
        let env = {
            let prepare = loader.prepare(env, &needs);
            tokio::pin!(prepare);
            loop {
                tokio::select! {
                    prepared = &mut prepare => break prepared.env,
                    Some(msg) = rx.recv() => {
                        inbox.take(msg, self.store, ki);
                        self.flush(conn, inbox);
                    }
                    _ = state.wait_for(|s| *s != ControlState::Running) => return,
                }
            }
        };
        for slot in [&mut self.env, &mut self.embeddings] {
            if slot.is_some() {
                *slot = Some(env.clone());
            }
        }
    }

    /// Fordert die Seitenvektoren an, bevor die Crawl-Analyse beginnt (04 INTEG-180). Ohne Kostenbestätigung bleiben die
    /// Seiten über der Schwelle offen (`Pending (confirmation)`).
    async fn embed(
        &self,
        env: &RunEnv,
        texts: PageTextReader,
        pages: Option<PromptPageReader>,
        confirmation: job::JobConfirmation,
    ) {
        let job = crate::embeddings::run::EmbeddingJob {
            crawl_path: self.start.crawl_file.clone(),
            config: self.start.config.clone(),
            texts,
            pages,
            confirmation,
            selection: Selection::Open,
        };
        match crate::embeddings::run::run_embeddings(env, &job, self.control.clone()).await {
            Ok(outcome) => {
                for e in &outcome.commit_errors {
                    super::note(format!(
                        "Embeddings nicht übernommen: {}",
                        e.diagnostic_de()
                    ));
                }
                for n in &outcome.notices {
                    super::note(n.diagnostic_de());
                }
            }
            Err(e) => super::note(format!("Embedding-Lauf nicht möglich: {e}")),
        }
    }

    fn prepare(
        &self,
        env: &RunEnv,
        conn: &os_store::ai::cache::Connection,
    ) -> Result<RunState, os_store::StoreError> {
        let ledger =
            job::shared_ledger(&self.start.crawl_file, conn, &self.start.config.ai.budget)?;
        let run_id = match (self.start.resumed, job::open_run(conn)?) {
            (true, Some(id)) => id,
            _ => job::begin_run(conn, env, &self.start.config, &*ledger)?,
        };
        let confirmed = os_store::ai::answers::confirmed_at(conn, run_id)?.is_some();
        Ok(RunState {
            ledger,
            run_id,
            confirmed,
            awaiting_confirmation: false,
            expected: std::cell::Cell::new(MicroUsd(0)),
        })
    }

    fn flush(&self, conn: &os_store::ai::cache::Connection, inbox: &mut Inbox) {
        if !inbox.to_store.is_empty() {
            let rows = std::mem::take(&mut inbox.to_store);
            if let Err(e) = inputs::write_all(conn, &rows) {
                super::note(format!("KI-Eingaben nicht gespeichert: {}", e));
            }
        }
        for reply in inbox.stored.drain(..) {
            let _ = reply.send(());
        }
    }

    /// Eigene Prompts über die Seiten `ids`; nimmt währenddessen weitere Nachrichten an.
    #[allow(clippy::too_many_arguments)]
    async fn run_prompts(
        &self,
        env: &RunEnv,
        session: &prompt_run::Session<'_>,
        state: &mut RunState,
        conn: &os_store::ai::cache::Connection,
        ids: Vec<i64>,
        rx: &mut mpsc::UnboundedReceiver<Msg>,
        inbox: &mut Inbox,
        ki: bool,
    ) {
        let confirmation = if state.confirmed {
            Confirmation::Granted
        } else if state.awaiting_confirmation {
            Confirmation::AskAbove(MicroUsd(0))
        } else {
            state.ask_above(env.threshold)
        };
        // Wie bei den Fragen: Besitzerangaben erst nach dem Ende der Engine.
        let mut owner = None;
        if inbox.end == Some(AiQueueEnd::Drain) {
            let file = self.start.crawl_file.clone();
            let start = job::owner_start(file, self.start.owner_kind, env.clock.clone());
            match start() {
                Ok(lease) => owner = Some(lease),
                Err(e) => {
                    super::note(format!("KI-Prompts nicht ausgeführt: {e}"));
                    return;
                }
            }
        }
        let run = prompt_run::Run::new(
            conn,
            &*state.ledger,
            state.run_id,
            self.control.clone(),
            Selection::Open,
        );
        let result = {
            let fut = async {
                let work = session.work(conn, &ids, Selection::Open)?;
                session.run(&run, work, confirmation).await
            };
            tokio::pin!(fut);
            loop {
                tokio::select! {
                    result = &mut fut => break result,
                    Some(msg) = rx.recv() => {
                        inbox.take(msg, self.store, ki);
                        self.flush(conn, inbox);
                    }
                }
            }
        };
        state.count(run.expected.get());
        for e in run.errors.take() {
            super::note(format!("Antwort nicht übernommen: {e}"));
        }
        if let Some(Err(e)) = owner.map(|o| o.finish()) {
            super::note(format!("Besitz des KI-Laufs nicht freigegeben: {e}"));
        }
        match result {
            Ok(RunEnd::NeedsConfirmation) => {
                state.awaiting_confirmation = true;
                self.awaiting.store(true, Ordering::SeqCst);
                inbox.prompt_waiting.extend(ids);
            }
            Ok(_) => {}
            Err(e) => super::note(format!("KI-Prompts fehlgeschlagen: {e}")),
        }
    }

    /// Ein Teil-Lauf über `chunk`; nimmt währenddessen weitere Nachrichten an.
    #[allow(clippy::too_many_arguments)]
    async fn dispatch(
        &self,
        env: &RunEnv,
        tools: &Tools,
        state: &mut RunState,
        conn: &os_store::ai::cache::Connection,
        chunk: &[PageAiFields],
        rx: &mut mpsc::UnboundedReceiver<Msg>,
        inbox: &mut Inbox,
        ki: bool,
    ) -> Option<RunEnd> {
        if let Err(e) = items::mark_unavailable(conn, &self.questions, chunk) {
            super::note(format!(
                "Skipped (input unavailable) nicht geschrieben: {}",
                e
            ));
        }
        let run_items: Vec<RunItem> = chunk.iter().map(items::run_item).collect();
        let confirmation = if state.confirmed {
            Confirmation::Granted
        } else if state.awaiting_confirmation {
            // Nach einem Voranschlag über der Schwelle warten auch die Einträge späterer Seiten auf „Starten“.
            Confirmation::AskAbove(MicroUsd(0))
        } else {
            state.ask_above(env.threshold)
        };
        // Während des eigenen Crawls schreibt allein die Engine die Besitzerangaben (08 AI-020, „Wer schreibt“); erst
        // nach ihrem Ende (Warteschlange läuft leer) trägt sich der KI-Lauf selbst ein.
        let owner = (inbox.end == Some(AiQueueEnd::Drain)).then(|| {
            job::owner_start(
                self.start.crawl_file.clone(),
                self.start.owner_kind,
                env.clock.clone(),
            )
        });
        let fut = job::run_chunk(
            env,
            tools,
            conn,
            &*state.ledger,
            state.run_id,
            &self.questions,
            &run_items,
            Selection::Open,
            confirmation,
            self.control.clone(),
            owner,
            // Kontingentsperre je KI-Lauf, über alle Seitenblöcke dieser Sitzung (AI-020, Nachtrag 26.11.2026).
            true,
            None,
        );
        tokio::pin!(fut);
        let result = loop {
            tokio::select! {
                result = &mut fut => break result,
                Some(msg) = rx.recv() => {
                    inbox.take(msg, self.store, ki);
                    self.flush(conn, inbox);
                }
            }
        };
        match result {
            Ok(report) => {
                for e in &report.commit_errors {
                    super::note(format!("Antwort nicht übernommen: {}", e));
                }
                if let Some(estimate) = &report.estimate {
                    state.count(estimate.totals.expected);
                }
                Some(report.end)
            }
            Err(e) => {
                super::note(format!("KI-Teil-Lauf fehlgeschlagen: {}", e));
                None
            }
        }
    }
}

struct RunState {
    ledger: super::control::LedgerGuard,
    run_id: i64,
    confirmed: bool,
    awaiting_confirmation: bool,
    /// Erwartete Kosten aller Teil-Läufe dieser Sitzung (AI-012: Die Schwelle gilt für die Summe).
    expected: std::cell::Cell<MicroUsd>,
}

impl RunState {
    fn ask_above(&self, threshold: MicroUsd) -> Confirmation {
        Confirmation::AskAboveInCrawl {
            threshold,
            earlier: self.expected.get(),
        }
    }

    fn count(&self, expected: MicroUsd) {
        let sum = self.expected.get().0.saturating_add(expected.0);
        self.expected.set(MicroUsd(sum));
    }
}

#[cfg(test)]
mod merge_tests {
    use super::*;

    fn page(url_id: i64, title: &str) -> PageAiFields {
        PageAiFields {
            url_id,
            title: Some(title.to_string()),
            ..Default::default()
        }
    }

    // spec: AI-020 [M4]
    // Fortsetzen (Nachtrag 28.11.2026): Seiten aus der Datei und frisch gemeldete Seiten ergeben je URL eine Seite; die
    // frisch gemeldete gewinnt.
    #[test]
    fn resumed_pages_keep_one_page_per_url_and_the_fresh_one_wins() {
        let merged = merge_pages(
            vec![page(1, "file 1"), page(2, "file 2"), page(3, "file 3")],
            vec![page(2, "fresh 2a"), page(4, "fresh 4"), page(2, "fresh 2b")],
        );
        let got: Vec<_> = merged
            .iter()
            .map(|p| (p.url_id, p.title.clone().unwrap_or_default()))
            .collect();
        assert_eq!(
            got,
            [
                (1, "file 1".to_string()),
                (3, "file 3".to_string()),
                (4, "fresh 4".to_string()),
                (2, "fresh 2b".to_string()),
            ]
        );
    }
}
