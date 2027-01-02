import { UpdateHost } from "./features/update/UpdateHost";
import { WhatsNewHost } from "./features/update/WhatsNew";
import { CrashHost } from "./features/crash/CrashHost";
import { CrawlsHost } from "./features/crawls";
import { ConfigHost } from "./features/config/frame";
import { ExportHost } from "./features/export";
import { McpHost } from "./features/mcp";
import { Shell } from "./features/shell/Shell";
import { Header } from "./features/header/Header";
import { Statusbar } from "./features/statusbar/Statusbar";
import { Notifications } from "./features/notifications/Notifications";
import { SidebarMount } from "./features/sidebar/frame/SidebarMount";
import { IntegrationsHeaderSlot, IntegrationsHost } from "./features/integrations";
import { TasksHost } from "./features/tasks";
import { AiLinksHost } from "./features/ai/links/LinksHost";
import { AiAuditHost } from "./features/ai/audit/AuditHost";
import { AiLogHost } from "./features/ai/log";
import { AiRedirectsHost } from "./features/ai/redirects/RedirectsHost";
import { MenuAvailability } from "./features/help/MenuAvailability";
import { HelpDialogs } from "./features/help/HelpDialogs";
import { VizHost } from "./features/viz";
import { useEffect, useState } from "react";
import { EvnxtHost } from "./features/evnxt";
import { RecheckHost } from "./features/recheck";
import { SegmentsDialogHost } from "./features/segments-dialog";
import { RegionBoundary } from "./app/ErrorBoundary";
import { useWindowTitle } from "./app/windowTitle";
import { mainRegions, registerMainRegions, registerTabPanel } from "./app/mainRegions";
import { Providers } from "./app/Providers";
import { useT } from "./i18n";
import { app as appApi } from "./ipc/app";
import { EmptyState } from "./ui/primitives/EmptyState";

export { registerMainRegions, registerTabPanel };

/**
 * Hauptfenster (Gerüst, M2-F04): Landmarks nach M2-ui-concept 1.2 mit leeren Regionen. Die Fachpakete (U01 Layout,
 * U03 Kopf-/Statusleiste, U10 Tabelle, U11 Details, U12 Seitenleiste) füllen sie.
 */
export function App() {
  const TabsRegion = mainRegions.tabs;
  const TableRegion = mainRegions.table;
  const t = useT();
  const [version, setVersion] = useState<string | null>(null);

  useWindowTitle(t("app-title"));

  useEffect(() => {
    let live = true;
    appApi
      .info()
      .then((info) => live && setVersion(info.version))
      .catch(() => undefined);
    return () => {
      live = false;
    };
  }, []);

  return (
    <Providers>
      <ExportHost />
      <ConfigHost />
      <McpHost />
      <IntegrationsHost />
      <TasksHost />
      <AiLogHost />
      <AiLinksHost />
      <AiRedirectsHost />
      <AiAuditHost />
      <HelpDialogs />
      <UpdateHost />
      <WhatsNewHost />
      <CrashHost />
      <CrawlsHost />
      <EvnxtHost />
      <RecheckHost />
      <VizHost />
      <SegmentsDialogHost />
      <div className="os-app">
        <Shell />
        <header className="os-app-header" role="banner" aria-label={t("app-region-header")}>
          <Header />
          <IntegrationsHeaderSlot />
        </header>
        <nav className="os-app-tabs" aria-label={t("app-region-tabs")}>{TabsRegion && <TabsRegion />}</nav>
        <main className="os-app-main" data-region="table" aria-label={t("app-region-table")}>
          <RegionBoundary name="table">
            {TableRegion ? <TableRegion /> : <EmptyState state={{ code: "NO_DATA_YET" }} />}
          </RegionBoundary>
        </main>
        <aside className="os-app-sidebar" aria-label={t("app-region-sidebar")} />
        <footer className="os-app-status" role="contentinfo" aria-label={t("app-region-status")}>
          <Statusbar />
          <MenuAvailability />
          {version !== null && <span data-testid="version">{t("app-version", { version })}</span>}
        </footer>
        <Notifications />
      </div>
      <SidebarMount />
    </Providers>
  );
}
