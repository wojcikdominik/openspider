import { useEffect, useRef, useState } from "react";
import { useLanguageStore, useT } from "../../i18n";
import { app } from "../../ipc/app";
import { diag } from "../../ipc/diag";
import { settings } from "../../ipc/settings";
import { registerAction } from "../../ui/actions";
import { Button, Dialog } from "../../ui/primitives";
import { NoteMarkdown, notesForLanguage } from "./notes";
import { releaseNotes, type ReleaseNote } from "./releaseNotes";
import { revealMainWindow } from "./UpdateHost";
import "./update.css";

interface News { version: string; notes: ReleaseNote[]; automatic: boolean }

/** OUT-257: dialog „Neu in OpenSpider <Version>“; one section with version heading per release, newest first. */
export function WhatsNewDialog({ version, notes, close }: { version: string; notes: readonly ReleaseNote[]; close(): void }) {
  const t = useT();
  const lang = useLanguageStore(s => s.lang);
  return <Dialog title={t("whatsnew-title", { version })} isOpen onOpenChange={open => { if (!open) close(); }} size="large"
    footer={<div className="os-dialog-footer"><div className="os-dialog-footer-actions"><Button variant="primary" autoFocus onPress={close}>{t("whatsnew-ok")}</Button></div></div>}>
    {/* Focusable so that the notes can be scrolled with the keyboard (UI-126). */}
    <section className="os-update-notes os-whatsnew-notes" tabIndex={0} aria-label={t("update-notes")}>
      {notes.length === 0 && <p>{t("update-no-notes")}</p>}
      {notes.map(note => <article key={note.version}>
        <h3>{t("update-notes-heading", { version: note.version })}</h3>
        <NoteMarkdown source={notesForLanguage(note.source, lang)} />
      </article>)}
    </section>
  </Dialog>;
}

/** The app is ready and no dialog is open (one may ask for a decision, e.g. the recovery after a crash). */
function readyForNews(): boolean {
  return !!document.querySelector('[data-shell-ready="true"]') && !document.querySelector('[role="dialog"], [role="alertdialog"]');
}

/** Stores the running version as started, so its news are not announced again. */
function storeStarted(version: string): void {
  void Promise.resolve().then(() => settings.set({ patch: { updates: { lastStartedVersion: version } } })).catch(() => { /* The next start announces again. */ });
}

/**
 * OUT-257: shows the news once after an update and on Hilfe → „Neuigkeiten“. The core decides at the start whether this
 * is the first start of a newer version (`app.info`, `whatsNew`); the notes are part of the build. The version counts as
 * shown when the dialog appears.
 */
export function WhatsNewHost() {
  const [pending, setPending] = useState<News | null>(null);
  const [shown, setShown] = useState<News | null>(null);
  const stored = useRef(false);

  useEffect(() => {
    let live = true;
    void (async () => {
      const info = await app.info();
      if (!info.whatsNew) return;
      const notes = await releaseNotes(info.version, info.whatsNew.previous);
      if (!live) return;
      if (notes.length > 0) { setPending({ version: info.version, notes, automatic: true }); return; }
      void diag.logFrontend({ level: "info", message: `OUT-257: no embedded release notes for version ${info.version}` }).catch(() => undefined);
      storeStarted(info.version);
    })().catch(() => { /* Without an answer there is no announcement; the next start asks again. */ });
    return () => { live = false; };
  }, []);

  // Observes the page only while news wait for the shell or for an open dialog.
  useEffect(() => {
    if (!pending) return;
    let done = false;
    const check = () => {
      if (done || !readyForNews()) return;
      done = true;
      observer.disconnect();
      setShown(pending);
      setPending(null);
    };
    const observer = new MutationObserver(check);
    observer.observe(document.body, { childList: true, subtree: true, attributes: true, attributeFilter: ["data-shell-ready", "role"] });
    check();
    return () => { done = true; observer.disconnect(); };
  }, [pending]);

  useEffect(() => {
    if (!shown?.automatic || stored.current) return;
    stored.current = true;
    storeStarted(shown.version);
  }, [shown]);

  useEffect(() => registerAction("help.whatsNew", () => {
    void revealMainWindow();
    void (async () => {
      const { version } = await app.info();
      const notes = await releaseNotes(version, null);
      // News of an update that are already on screen contain the current version.
      setShown(current => current ?? { version, notes, automatic: false });
    })().catch(() => undefined);
  }), []);

  if (!shown) return null;
  return <WhatsNewDialog version={shown.version} notes={shown.notes} close={() => setShown(null)} />;
}
