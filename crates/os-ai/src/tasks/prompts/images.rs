//! Prompts mit der Eingabe „Bild“ (04 INTEG-163; 08 AI-018, AI-026): Einträge sind die Bild-URLs des Crawls, nicht die Seiten.
//!
//! `os-ai` ruft keine Website ab; Bytes liefert der Lader in [`RunImages::loader`]. Je Bild gibt es einen Eintrag in der
//! Warteschlange mit allen Prompts, die es brauchen. Reihenfolge je Prompt: Ausschlüsse aus dem Crawl, Modell, Einwilligung,
//! Budget, erst dann Abruf und Aufbereitung, danach Cache, Reservierung und Request ([`Session::entry`]).
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

use os_model::ai::hook::{
    ImageAiFields, ImageLease, ImageLoadError, ImageLoader, RunImages, IMAGE_MAX_BYTES,
};
use os_model::ai::prompts::{PromptPage, UrlDetail};
use os_model::ai::AiStatus;
use os_store::ai::cache::Connection;
use os_store::ai::prompt_results as store;
use os_store::StoreError;
use tokio::sync::Semaphore;

use super::input::{self, Composed};
use super::run::{Planned, Run, Session, Work};
use crate::adapters::openai_responses::image::encode_base64;
use crate::catalog::limits::{ProviderLimitsFile, DEFAULT_MAX_IMAGE_BASE64_BYTES};
use crate::decisions::exec::{
    ControlState, ImageReload, ImageStats, RunControl, Selection, MAX_LIVE_IMAGES,
};
use crate::policy::InputField;
use crate::provider::Input;
use crate::run::images::prepared;
use crate::tasks::suggest::alt;

/// Bilder eines Laufs.
pub(super) struct Pictures {
    /// Je Bild-URL eine Einbindung; Prompts verwenden davon nur Adresse und Angaben zum Bild.
    entries: BTreeMap<i64, ImageAiFields>,
    include_external: bool,
    loader: Option<Arc<dyn ImageLoader>>,
    /// Höchstens so viele Bilder stehen gleichzeitig im Speicher.
    slots: Semaphore,
    decoding: Arc<Mutex<()>>,
    stats: Cell<ImageStats>,
    skipped: RefCell<BTreeSet<i64>>,
}

impl Pictures {
    pub(super) fn new(images: &RunImages) -> Self {
        let mut entries = BTreeMap::new();
        for e in images.entries.iter().filter(|e| e.status_code == Some(200)) {
            entries.entry(e.url_id).or_insert_with(|| e.clone());
        }
        Self {
            entries,
            include_external: images.include_external,
            loader: images.loader.clone(),
            slots: Semaphore::new(MAX_LIVE_IMAGES),
            decoding: Arc::default(),
            stats: Cell::default(),
            skipped: RefCell::default(),
        }
    }

    pub(super) fn stats(&self) -> ImageStats {
        ImageStats {
            skipped: self.skipped.borrow().len() as u64,
            ..self.stats.get()
        }
    }

    /// Ausschluss, der schon aus dem Crawl feststeht (AI-012): wird weder gezählt noch geladen.
    fn excluded(&self, picture: &ImageAiFields) -> Option<AiStatus> {
        if !picture.internal && !self.include_external {
            Some(AiStatus::SkippedScope)
        } else if picture.is_svg() {
            Some(AiStatus::SkippedUnsupportedFormat)
        } else if picture.size_bytes.is_some_and(|b| b > IMAGE_MAX_BYTES) {
            Some(AiStatus::SkippedImageTooLarge)
        } else {
            None
        }
    }

    fn count(&self, loaded: &Result<ImageLease, ImageLoadError>) {
        let mut stats = self.stats.get();
        match loaded {
            Ok(lease) => {
                stats.loaded += 1;
                stats.bytes = stats.bytes.saturating_add(lease.bytes.0.len() as u64);
            }
            Err(ImageLoadError::TooLarge) => {}
            Err(_) => stats.unavailable += 1,
        }
        self.stats.set(stats);
    }
}

/// Endet, sobald der Lauf pausiert, gestoppt oder abgebrochen wird.
async fn interrupted(control: &RunControl) {
    let mut state = control.subscribe();
    let _ = state.wait_for(|s| *s != ControlState::Running).await;
}

impl Session<'_> {
    /// Ergänzt die Einträge der Prompts mit Bild-Eingabe.
    pub(super) fn image_work(
        &self,
        conn: &Connection,
        selection: Selection,
        out: &mut Work,
    ) -> Result<(), StoreError> {
        let Some(pictures) = &self.pictures else {
            return Ok(());
        };
        let scope = AiStatus::SkippedScope.to_string();
        for (id, picture) in &pictures.entries {
            let mut wanted = Vec::new();
            for (i, p) in self.prompts.iter().enumerate() {
                if !p.takes_image() {
                    continue;
                }
                let row = store::get(conn, *id, &p.def.id, &p.version)?;
                let status = row.as_ref().map(|r| r.status.as_str());
                // Inzwischen im Geltungsbereich, z. B. nach „Externe Bilder einbeziehen“ (AI-026, Klarstellung 5).
                let reopened = selection.sends_open()
                    && (self.reopened(i, *id, status)
                        || status == Some(scope.as_str()) && pictures.excluded(picture).is_none());
                if reopened || selection.selects(status) {
                    wanted.push(i);
                }
            }
            if !wanted.is_empty() {
                out.push((*id, wanted));
            }
        }
        Ok(())
    }

    /// Eingabe ohne das Bild oder der Status, mit dem nichts geladen wird. Von den Platzhaltern hat eine Bild-URL nur die Adresse.
    pub(super) fn compose_image(&self, p: &Planned, url_id: i64) -> Result<Composed, AiStatus> {
        let pictures = self
            .pictures
            .as_ref()
            .ok_or(AiStatus::SkippedInputUnavailable)?;
        let picture = pictures
            .entries
            .get(&url_id)
            .ok_or(AiStatus::SkippedInputUnavailable)?;
        if let Some(status) = pictures.excluded(picture) {
            return Err(status);
        }
        let page = PromptPage {
            url_id,
            details: BTreeMap::from([(UrlDetail::Address, picture.url.clone())]),
            ..PromptPage::default()
        };
        input::compose_with(&p.def, &page, &self.tools.redactor, p.send_empty)
    }

    /// Tokens eines Bildes und ob der Wert für das Modell belegt ist (AI-010, AI-012).
    fn tokens_of(&self, p: &Planned, dimensions: Option<(u32, u32)>) -> (u64, bool) {
        let table = p.model.as_ref().ok().and_then(|m| {
            let m = &m.model;
            self.env
                .prices
                .image_tokens(&m.provider, &m.id, &m.endpoint)
        });
        (
            alt::image_tokens(table.as_ref(), dimensions),
            table.is_some(),
        )
    }

    /// [`Self::tokens_of`] nach den Maßen aus dem Crawl, für den Voranschlag.
    pub(super) fn image_tokens(&self, p: &Planned, url_id: i64) -> (u64, bool) {
        let pictures = self.pictures.as_ref();
        let picture = pictures.and_then(|x| x.entries.get(&url_id));
        self.tokens_of(p, picture.and_then(|x| x.dimensions))
    }

    /// Zeile „Bilder werden neu geladen“ über die offenen Einträge je Prompt; `None` ohne Bild.
    pub(super) fn reload(&self, open: &[(&Planned, &[i64])]) -> Option<ImageReload> {
        let pictures = self.pictures.as_ref()?;
        let mut out = ImageReload::default();
        let mut images = BTreeSet::new();
        let mut hosts = BTreeSet::new();
        for (p, ids) in open {
            if !p.takes_image() || p.model.is_err() {
                continue;
            }
            for id in *ids {
                out.rough_tokens |= !self.image_tokens(p, *id).1;
                if let Some(picture) = pictures.entries.get(id).filter(|_| images.insert(*id)) {
                    out.bytes = out.bytes.saturating_add(picture.size_bytes.unwrap_or(0));
                    hosts.insert(picture.host());
                }
            }
        }
        out.images = images.len() as u64;
        out.hosts = hosts.len() as u64;
        (out.images > 0).then_some(out)
    }

    /// Merkt sich übersprungene Bilder für die Zusammenfassung (AI-026, Klarstellung 13).
    pub(super) fn note_skipped(&self, p: &Planned, status: &str, ids: &[i64]) {
        let Some(pictures) = self.pictures.as_ref().filter(|_| p.takes_image()) else {
            return;
        };
        if status.starts_with("Skipped (")
            && status != AiStatus::SkippedImageUnavailable.to_string()
        {
            pictures.skipped.borrow_mut().extend(ids);
        }
    }

    fn skip_image(
        &self,
        run: &Run<'_>,
        p: &Planned,
        url_id: i64,
        status: &AiStatus,
    ) -> Result<(), StoreError> {
        self.note_skipped(p, &status.to_string(), &[url_id]);
        self.decide(run, p, url_id, status)
    }

    /// Ein Bild mit den Prompts, die es brauchen: höchstens ein Abruf, die Bytes bleiben bis zum letzten Request.
    pub(super) async fn image(
        &self,
        run: &Run<'_>,
        url_id: i64,
        entries: Vec<(usize, Composed)>,
    ) -> Result<(), StoreError> {
        let Some((pictures, picture)) = self
            .pictures
            .as_ref()
            .and_then(|x| Some((x, x.entries.get(&url_id)?)))
        else {
            return Ok(());
        };
        let Ok(_slot) = pictures.slots.acquire().await else {
            return Ok(());
        };
        let limits = ProviderLimitsFile::bundled().ok();
        let mut loaded: Option<(bool, Result<ImageLease, ImageLoadError>)> = None;
        for (index, mut input) in entries {
            if !self.may_send(run) {
                return Ok(());
            }
            let p = &self.prompts[index];
            if let Some(status) = self.standing(p) {
                self.skip_image(run, p, url_id, &status)?;
                continue;
            }
            // Fremde Hosts, auch als Ziel einer Weiterleitung, nur mit Option und Einwilligung (AI-018, AI-026).
            let foreign = pictures.include_external && {
                let mut fields = p.fields.clone();
                fields.insert(InputField::ExternalImage);
                self.consented_to(p, fields)
            };
            if !picture.internal && !foreign {
                self.decide(run, p, url_id, &AiStatus::PendingConsent)?;
                continue;
            }
            // Untergrenze der Reservierung (ohne Bild-Tokens): Passt sie nicht, geht der Request nie hinaus.
            if let Err(status) = self.reserve(run.ledger, p, input.tokens()) {
                self.skip_image(run, p, url_id, &status)?;
                continue;
            }
            let usable = |(with_foreign, result): &(bool, Result<ImageLease, ImageLoadError>)| {
                // Ohne fremde Hosts geladen gilt für alle; umgekehrt nur mit deren Einwilligung.
                *with_foreign == foreign || (!with_foreign && result.is_ok())
            };
            if !loaded.as_ref().is_some_and(usable) {
                // Das vorige Bild zuerst freigeben: je Bild-URL nur ein Platz im Speicher.
                loaded = None;
                let Some(loader) = &pictures.loader else {
                    self.decide(run, p, url_id, &AiStatus::SkippedImageUnavailable)?;
                    continue;
                };
                let result = tokio::select! {
                    result = loader.lease(&picture.url, foreign) => result,
                    () = interrupted(&run.control) => return Ok(()),
                };
                pictures.count(&result);
                loaded = Some((foreign, result));
            }
            let lease = match &loaded {
                Some((_, Ok(lease))) => lease,
                Some((_, Err(ImageLoadError::TooLarge))) => {
                    self.skip_image(run, p, url_id, &AiStatus::SkippedImageTooLarge)?;
                    continue;
                }
                _ => {
                    self.decide(run, p, url_id, &AiStatus::SkippedImageUnavailable)?;
                    continue;
                }
            };
            let provider = p.def.provider.as_str();
            let max = limits.as_ref().map_or(DEFAULT_MAX_IMAGE_BASE64_BYTES, |l| {
                l.max_image_base64(provider)
            });
            let ready = match prepared(lease, &pictures.decoding, provider, max).await {
                Ok(ready) => ready,
                Err(status) => {
                    self.skip_image(run, p, url_id, &status)?;
                    continue;
                }
            };
            let image = Input::Image {
                media_type: ready.media_type.to_string(),
                base64: encode_base64(&ready.bytes),
            };
            input.image = Some((image, self.tokens_of(p, Some(ready.dimensions)).0));
            if let Err(e) = self.entry(run, index, url_id, input).await {
                run.errors.borrow_mut().push(e.to_string());
            }
        }
        Ok(())
    }
}
