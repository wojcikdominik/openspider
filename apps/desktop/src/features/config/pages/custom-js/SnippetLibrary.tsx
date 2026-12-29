// Mitgelieferte Vorlagen für Snippets (04 INTEG-069): Auswahl und Vorschau; „Hinzufügen“ legt das Snippet in den Entwurf.
// Der Code liegt bei os-render, dort prüfen ihn die Tests im Browser. Bisher gibt es nur die KI-Vorlagen.
import { useState } from "react";
import { useT } from "../../../../i18n";
import { Button, Dialog } from "../../../../ui/primitives";
import "./snippet-library.css";

const FILES = import.meta.glob<string>("../../../../../../../crates/os-render/src/snippets/library/*.js", { query: "?raw", import: "default", eager: true });

export interface SnippetTemplate {
  id: string;
  code: string;
}

export const TEMPLATES: readonly SnippetTemplate[] = Object.entries(FILES)
  .map(([path, code]) => ({ id: path.slice(path.lastIndexOf("/") + 1, -".js".length), code }))
  .sort((a, b) => a.id.localeCompare(b.id, "en"));

/** Zeit für die Antworten des Anbieters; das Zeitlimit beim Rendern reicht dafür oft nicht. */
const TIMEOUT_S = 60;

export function SnippetLibrary({ taken, disabled, onAdd }: { taken: readonly string[]; disabled: boolean; onAdd: (snippet: { name: string; kind: string; code: string; content_types: string[]; timeout_s: number }) => void }) {
  const t = useT();
  const [open, setOpen] = useState(false);
  const add = (template: SnippetTemplate) => {
    const used = new Set(taken.map((n) => n.toLowerCase()));
    const base = t(`snippet-lib-${template.id}`);
    let name = base;
    for (let n = 2; used.has(name.toLowerCase()); n++) name = `${base} ${n}`;
    onAdd({ name, kind: "extraction", code: template.code, content_types: ["text/html"], timeout_s: TIMEOUT_S });
    setOpen(false);
  };
  return (
    <>
      <Button isDisabled={disabled} onPress={() => setOpen(true)}>{t("snippet-lib-open")}</Button>
      <Dialog title={t("snippet-lib-title")} isOpen={open} onOpenChange={setOpen} size="large"
        footer={(close) => <Button onPress={() => { close(); setOpen(false); }}>{t("snippet-lib-close")}</Button>}>
        <p className="os-hint">{t("snippet-lib-hint")}</p>
        {TEMPLATES.map((template) => {
          const name = t(`snippet-lib-${template.id}`);
          return (
            <section key={template.id} className="os-cfg-group" aria-label={name} data-template={template.id}>
              <h3 className="os-label">{name}</h3>
              <p className="os-hint">{t(`snippet-lib-${template.id}-hint`)}</p>
              <details><summary>{t("snippet-lib-code")}</summary><pre className="os-snippet-code" tabIndex={0}>{template.code}</pre></details>
              <Button aria-label={t("snippet-lib-add-named", { name })} onPress={() => add(template)}>{t("snippet-lib-add")}</Button>
            </section>
          );
        })}
      </Dialog>
    </>
  );
}
