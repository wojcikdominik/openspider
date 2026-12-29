// Host der Ansicht „Audit und Maßnahmenplan“ im Hauptfenster (M4-M01): Menüeintrag im Menü „Ansicht“ und Dialog, nur mit
// Schalter „KI“.
import { useEffect } from "react";
import { create } from "zustand";
import { useT } from "../../../i18n";
import { useAction } from "../../../ui/actions";
import { registerMenuContributions } from "../../../ui/menu/registry";
import type { MenuContribution } from "../../../ui/menu/types";
import { Dialog } from "../../../ui/primitives";
import { useAiPreview } from "../preview";
import { nativeAuditDesktop, type AuditDesktop } from "./api";
import { AuditBody } from "./AuditView";

export const AI_AUDIT_ACTION = "ai.audit.open";
export const AI_AUDIT_MENU_OWNER = "features/ai/audit";
export const AI_AUDIT_MENU: readonly MenuContribution[] = [
  {
    menu: "view",
    group: "ai",
    order: 62,
    items: [{ id: "view.aiAudit", labelKey: "ai-audit-menu", action: AI_AUDIT_ACTION, enabled: (c) => c.hasCrawl === true, disabledReasonKey: "menu-reason-no-crawl" }],
  },
];

export const useAiAudit = create<{ open: boolean }>(() => ({ open: false }));

/** Öffnet die Ansicht (Menü, Tests). */
export function openAiAudit(): void {
  useAiAudit.setState({ open: true });
}

const close = () => useAiAudit.setState({ open: false });

function Inner({ desktop }: { desktop: AuditDesktop }) {
  const t = useT();
  const open = useAiAudit((s) => s.open);
  useAction(AI_AUDIT_ACTION, openAiAudit);
  useEffect(() => {
    const off = registerMenuContributions(AI_AUDIT_MENU_OWNER, AI_AUDIT_MENU);
    return () => {
      off();
      close();
    };
  }, []);
  return (
    <Dialog title={t("ai-audit-title")} description={t("ai-audit-description")} isOpen={open} onOpenChange={(o) => { if (!o) close(); }} size="large">
      {open && <AuditBody desktop={desktop} />}
    </Dialog>
  );
}

export function AiAuditHost({ desktop = nativeAuditDesktop }: { desktop?: AuditDesktop }) {
  const on = useAiPreview();
  return on ? <Inner desktop={desktop} /> : null;
}
