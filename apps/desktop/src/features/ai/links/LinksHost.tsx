// Host der Ansicht „Interne Linkvorschläge“ im Hauptfenster (M4-L01): Menüeintrag im Menü „Ansicht“ und Dialog, nur mit Schalter „KI“.
import { useEffect } from "react";
import { create } from "zustand";
import { useT } from "../../../i18n";
import { useAction } from "../../../ui/actions";
import { registerMenuContributions } from "../../../ui/menu/registry";
import type { MenuContribution } from "../../../ui/menu/types";
import { Dialog } from "../../../ui/primitives";
import { useAiPreview } from "../preview";
import { nativeFolder, type ChooseFolder } from "./api";
import { LinksBody } from "./LinksView";

export const AI_LINKS_ACTION = "ai.links.open";
export const AI_LINKS_MENU_OWNER = "features/ai/links";
export const AI_LINKS_MENU: readonly MenuContribution[] = [
  {
    menu: "view",
    group: "ai",
    order: 62,
    items: [{ id: "view.aiLinks", labelKey: "ai-links-menu", action: AI_LINKS_ACTION, enabled: (c) => c.hasCrawl === true, disabledReasonKey: "menu-reason-no-crawl" }],
  },
];

export const useAiLinks = create<{ open: boolean }>(() => ({ open: false }));

/** Öffnet die Ansicht (Menü, Tests). */
export function openAiLinks(): void {
  useAiLinks.setState({ open: true });
}

const close = () => useAiLinks.setState({ open: false });

function Inner({ chooseFolder }: { chooseFolder: ChooseFolder }) {
  const t = useT();
  const open = useAiLinks((s) => s.open);
  useAction(AI_LINKS_ACTION, openAiLinks);
  useEffect(() => {
    const off = registerMenuContributions(AI_LINKS_MENU_OWNER, AI_LINKS_MENU);
    return () => {
      off();
      close();
    };
  }, []);
  return (
    <Dialog title={t("ai-links-title")} description={t("ai-links-description")} isOpen={open} onOpenChange={(o) => { if (!o) close(); }} size="large">
      {open && <LinksBody chooseFolder={chooseFolder} />}
    </Dialog>
  );
}

export function AiLinksHost({ chooseFolder = nativeFolder }: { chooseFolder?: ChooseFolder }) {
  const on = useAiPreview();
  return on ? <Inner chooseFolder={chooseFolder} /> : null;
}
