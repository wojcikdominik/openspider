// Fensterweiter Zustand zu evnxt (12-evnxt.md): Verbindung, Einwilligung, Verlauf und laufende Vorgänge kommen vom Kern; hier
// stehen dazu nur die offenen Dialoge. Der Schlüssel steht nie in diesem Zustand.
import { create } from "zustand";
import { evnxt } from "../../ipc/evnxt";
import { eventBus } from "../../ipc/events";
import type { EvnxtConsentStatus } from "../../ipc/gen/EvnxtConsentStatus";
import type { EvnxtSendDto } from "../../ipc/gen/EvnxtSendDto";
import type { EvnxtStatus } from "../../ipc/gen/EvnxtStatus";
import type { EvnxtTick } from "../../ipc/gen/EvnxtTick";
import type { EvnxtUploadDto } from "../../ipc/gen/EvnxtUploadDto";
import type { StartScope } from "../../ipc/gen/StartScope";

/** Der Name ist in beiden Sprachen gleich (Nutzer, 22.12.2026) und wird wie andere Eigennamen nicht übersetzt. */
export const CLOUD_CRAWL = "Cloud Crawl";

/** Offener Sendedialog: Formular oder Fortschritt eines Vorgangs. */
export interface SendRequest {
  crawlId: string;
  view: "form" | "progress";
  /** Vorgabe für die Auswahl (z. B. „Erneut senden…“ einer bestimmten Website). */
  websiteId?: string;
}

/** Offener Startdialog des Cloud Crawls. */
export type CloudStartRequest = { url: string; scope: StartScope } | { configFromCrawl: string };

/** Meldung über einen beendeten Vorgang oder einen fertigen Cloud Crawl. */
export type EvnxtToast =
  | { id: string; kind: "ended"; send: EvnxtSendDto }
  | { id: string; kind: "crawlReady"; crawlId: string }
  | { id: string; kind: "alreadyTransferred"; crawlId: string };

export interface EvnxtState {
  status: EvnxtStatus | null;
  consent: EvnxtConsentStatus | null;
  uploads: EvnxtUploadDto[];
  sends: EvnxtSendDto[];
  version: number;
  /** Bekannte Namen von Crawls (Kennung → Name); die Vorgänge nennen nur die Kennung. */
  names: Record<string, string>;
  send: SendRequest | null;
  start: CloudStartRequest | null;
  /** Auswahl „Cloud Crawl“ in der Kopfzeile; gilt nur für den nächsten Start. */
  cloudCrawl: boolean;
  /** In dieser Sitzung gestartete Cloud Crawls, die noch nicht fertig sind. */
  cloudCrawls: string[];
  toasts: EvnxtToast[];
}

const EMPTY: EvnxtState = {
  status: null, consent: null, uploads: [], sends: [], version: -1, names: {}, send: null, start: null, cloudCrawl: false, cloudCrawls: [], toasts: [],
};

export const useEvnxt = create<EvnxtState>(() => EMPTY);

export function resetEvnxt(): void {
  request++;
  useEvnxt.setState(EMPTY, true);
}

/** Ohne verbundenes Konto ist außer dem Eintrag unter „API-Zugriff“ nichts zu sehen (CLOUD-002). */
export const isConnected = (s: Pick<EvnxtState, "status">): boolean => !!s.status?.account;
export const useConnected = (): boolean => useEvnxt(isConnected);

let request = 0;

/** Liest Verbindung, Einwilligung und Verlauf neu; keine Anfrage an den Dienst. */
export async function reloadEvnxt(): Promise<void> {
  const mine = ++request;
  try {
    const status = await evnxt.status();
    if (mine !== request) return;
    if (!status.account) {
      useEvnxt.setState({ status, consent: null, uploads: [], send: null, start: null, cloudCrawl: false, cloudCrawls: [], toasts: [] });
      return;
    }
    useEvnxt.setState({ status });
    // Unabhängig voneinander: Ein nicht lesbarer Verlauf verdeckt die Einwilligung nicht.
    const [consent, uploads] = await Promise.allSettled([evnxt.consentStatus(), evnxt.uploads()]);
    if (mine !== request) return;
    useEvnxt.setState((s) => ({
      consent: consent.status === "fulfilled" ? consent.value : s.consent,
      uploads: uploads.status === "fulfilled" ? uploads.value : s.uploads,
    }));
  } catch {
    // Kein Hinweis ohne Aktion des Nutzers (CLOUD-002); der Eintrag „evnxt“ zeigt den letzten bekannten Stand.
  }
}

const sameSend = (a: EvnxtSendDto) => (b: EvnxtSendDto) => a.crawlId === b.crawlId && a.websiteId === b.websiteId;

/** Übernimmt die Vorgänge und meldet, was gerade zu Ende ging. Abgebrochen hat der Nutzer selbst; das braucht keine Meldung. */
export function applySends(sends: EvnxtSendDto[]): void {
  useEvnxt.setState((s) => {
    const ended = sends.filter((send) => send.state !== "running" && send.state !== "cancelled"
      && s.sends.find(sameSend(send))?.state === "running"
      && !(s.send?.view === "progress" && s.send.crawlId === send.crawlId));
    const fresh = ended.map((send): EvnxtToast => ({ id: `ended:${send.crawlId}:${send.websiteId}`, kind: "ended", send }));
    const running = new Set(sends.filter((x) => x.state === "running").map((x) => x.crawlId));
    const kept = s.toasts.filter((toast) => !fresh.some((f) => f.id === toast.id) && !(toast.kind === "ended" && running.has(toast.send.crawlId)));
    return { sends, toasts: isConnected(s) ? [...kept, ...fresh] : [] };
  });
}

export function applyEvnxtTick(tick: EvnxtTick | null | undefined): void {
  if (!tick) return;
  applySends(tick.sends);
  if (tick.version !== useEvnxt.getState().version) {
    useEvnxt.setState({ version: tick.version });
    void reloadEvnxt();
  }
}

/** Verbindet das Fenster mit dem Kern; liefert die Abmeldung. */
export function attachEvnxt(): () => void {
  let live = true;
  let ticked = false;
  const off = eventBus.on("tick", (tick) => {
    if (tick.evnxt) ticked = true;
    applyEvnxtTick(tick.evnxt);
  });
  void reloadEvnxt().then(async () => {
    if (!live || !isConnected(useEvnxt.getState())) return;
    const sends = await evnxt.sends();
    if (live && !ticked) applySends(sends);
  }).catch(() => undefined);
  return () => {
    live = false;
    off();
  };
}

export const rememberName = (crawlId: string, name: string): void => {
  if (name) useEvnxt.setState((s) => (s.names[crawlId] === name ? s : { names: { ...s.names, [crawlId]: name } }));
};

/** „Verwerfen“ kam zu spät: Der Dienst hatte den Abschluss schon bestätigt (CLOUD-012). */
export const noteAlreadyTransferred = (crawlId: string): void =>
  useEvnxt.setState((s) => ({ toasts: [...s.toasts.filter((t) => t.id !== `transferred:${crawlId}`), { id: `transferred:${crawlId}`, kind: "alreadyTransferred", crawlId }] }));

export const dismissToast = (id: string): void => useEvnxt.setState((s) => ({ toasts: s.toasts.filter((t) => t.id !== id) }));

/** Öffnet den Sendedialog; läuft für den Crawl schon ein Vorgang, zeigt er dessen Fortschritt. */
export function openSend(crawlId: string, websiteId?: string): void {
  const busy = useEvnxt.getState().sends.some((s) => s.crawlId === crawlId && (s.state === "running" || s.state === "halted"));
  useEvnxt.setState({ send: { crawlId, view: busy ? "progress" : "form", ...(websiteId ? { websiteId } : {}) } });
}

export function openProgress(crawlId: string): void {
  useEvnxt.setState((s) => ({ send: { crawlId, view: "progress" }, toasts: s.toasts.filter((t) => !(t.kind === "ended" && t.send.crawlId === crawlId)) }));
}

export const closeSend = (): void => useEvnxt.setState({ send: null });
export const openCloudStart = (start: CloudStartRequest): void => useEvnxt.setState({ start });
export const closeCloudStart = (): void => useEvnxt.setState({ start: null });
