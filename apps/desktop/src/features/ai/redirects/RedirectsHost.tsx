// Host der Ansicht „Redirect-Mapping“ im Hauptfenster (M4-R01): Menüeintrag im Menü „Ansicht“ und Dialog, nur mit Schalter „KI“.
import { useEffect } from "react";
import { create } from "zustand";
import { useT } from "../../../i18n";
import { useAction } from "../../../ui/actions";
import { registerMenuContributions } from "../../../ui/menu/registry";
import type { MenuContribution } from "../../../ui/menu/types";
import { Dialog } from "../../../ui/primitives";
import { useAiPreview } from "../preview";
import { nativeRedirectsDesktop, type RedirectsDesktop } from "./api";
import { RedirectsBody } from "./RedirectsView";

export const AI_REDIRECTS_ACTION = "ai.redirects.open";
export const AI_REDIRECTS_MENU_OWNER = "features/ai/redirects";
export const AI_REDIRECTS_MENU: readonly MenuContribution[] = [
  {
    menu: "view",
    group: "ai",
    order: 61,
    items: [{ id: "view.aiRedirects", labelKey: "ai-redirects-menu", action: AI_REDIRECTS_ACTION, enabled: (c) => c.hasCrawl === true, disabledReasonKey: "menu-reason-no-crawl" }],
  },
];

export const useAiRedirects = create<{ open: boolean }>(() => ({ open: false }));

/** Öffnet die Ansicht (Menü, Tests). */
export function openAiRedirects(): void {
  useAiRedirects.setState({ open: true });
}

const close = () => useAiRedirects.setState({ open: false });

function Inner({ desktop }: { desktop: RedirectsDesktop }) {
  const t = useT();
  const open = useAiRedirects((s) => s.open);
  useAction(AI_REDIRECTS_ACTION, openAiRedirects);
  useEffect(() => {
    const off = registerMenuContributions(AI_REDIRECTS_MENU_OWNER, AI_REDIRECTS_MENU);
    return () => {
      off();
      close();
    };
  }, []);
  return (
    <Dialog title={t("ai-redirects-title")} description={t("ai-redirects-description")} isOpen={open} onOpenChange={(o) => { if (!o) close(); }} size="large">
      {open && <RedirectsBody desktop={desktop} />}
    </Dialog>
  );
}

export function AiRedirectsHost({ desktop = nativeRedirectsDesktop }: { desktop?: RedirectsDesktop }) {
  const on = useAiPreview();
  return on ? <Inner desktop={desktop} /> : null;
}
