// Schalter der Markdown-Ansicht (OUT-289), gemerkt im UI-Zustand (UI-125).
import { useEffect, useRef, useState } from "react";
import { z } from "zod";
import { uistate } from "../../../ipc/uistate";
import type { SourceMarkdown } from "../../../ipc/gen/SourceMarkdown";
import { scheduleDetailState } from "../frame/persistence";

export const MARKDOWN_STATE_KEY = "sourceMarkdown";
export const MARKDOWN_DEFAULTS: SourceMarkdown = { contentArea: true, frontMatter: false };
const schema = z.object({ contentArea: z.boolean().catch(MARKDOWN_DEFAULTS.contentArea), frontMatter: z.boolean().catch(MARKDOWN_DEFAULTS.frontMatter) });
export function normalizeMarkdownView(value: unknown): SourceMarkdown {
  const parsed = schema.safeParse(value);
  return parsed.success ? parsed.data : MARKDOWN_DEFAULTS;
}
export function useMarkdownView(onError: (error: unknown) => void) {
  const [view, setView] = useState(MARKDOWN_DEFAULTS); const changed = useRef(false);
  useEffect(() => {
    let active = true;
    void uistate.load().then(dto => {
      // Eine Änderung vor dem Ende des Ladens gilt; der gespeicherte Stand überschreibt sie nicht.
      if (active && !changed.current && dto.state && typeof dto.state === "object" && !Array.isArray(dto.state)) setView(normalizeMarkdownView(dto.state[MARKDOWN_STATE_KEY]));
    }).catch(error => { if (active) onError(error); });
    return () => { active = false; };
    // Der gespeicherte Stand wird je Fenster einmal gelesen.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);
  const update = (patch: Partial<SourceMarkdown>) => {
    const next = { ...view, ...patch }; changed.current = true; setView(next);
    scheduleDetailState(MARKDOWN_STATE_KEY, state => ({ ...state, [MARKDOWN_STATE_KEY]: { ...next } }), onError);
  };
  return [view, update] as const;
}
