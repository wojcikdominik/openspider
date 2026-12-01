// Zustand der KI-Läufe auf der Crawl-Datei des Fensters (M4-D02b): `ai.runStatus` – läuft ein KI-Lauf (auch die
// KI-Warteschlange nach dem Crawl-Ende, E14 (2)), wartet die KI-Warteschlange des laufenden Crawls auf die Kostenbestätigung
// (E14 (1)), und welche Anbieter pausieren wegen eines Rate-Limits (08 AI-017, INTEG-007). Abgefragt im Takt der Ticks,
// höchstens alle STATUS_INTERVAL_MS, und solange ein Crawl geöffnet ist zusätzlich jede Sekunde.
import { useEffect, useRef, useState } from "react";
import { ai } from "../../../../ipc/ai";
import { useSession } from "../../../../state/session";

export interface RunPause {
  provider: string;
  /** `rateLimit` bzw. `circuitBreaker`. */
  reason: string;
  /** Ende der Pause (Unix-Millisekunden). */
  untilUnixMillis: number;
}

export interface RunStatus {
  running: boolean;
  awaitingConfirmation: boolean;
  pauses: RunPause[];
}

export const IDLE: RunStatus = { running: false, awaitingConfirmation: false, pauses: [] };

const STATUS_INTERVAL_MS = 1000;

export function runStatus(signal?: AbortSignal): Promise<RunStatus> {
  return ai.runStatus(signal) as unknown as Promise<RunStatus>;
}

/** Stand von `ai.runStatus` (ohne Schalter bzw. ohne Crawl: nichts läuft). */
export function useRunStatus(on: boolean): RunStatus {
  const crawl = useSession((s) => s.crawl?.crawlId ?? null);
  const version = useSession((s) => `${s.countsVersion}:${Object.values(s.ops).map((o) => `${o.opId}:${o.state}`).join("|")}`);
  const [status, setStatus] = useState<RunStatus>(IDLE);
  const [beat, setBeat] = useState(0);
  const last = useRef(0);
  useEffect(() => {
    if (!on || !crawl) return;
    const timer = setInterval(() => setBeat((b) => b + 1), STATUS_INTERVAL_MS);
    return () => clearInterval(timer);
  }, [on, crawl]);
  useEffect(() => {
    if (!on || !crawl) { setStatus(IDLE); return; }
    let live = true;
    const controller = new AbortController();
    const wait = Math.max(0, last.current + STATUS_INTERVAL_MS / 2 - Date.now());
    const timer = setTimeout(() => {
      last.current = Date.now();
      runStatus(controller.signal).then((s) => { if (live) setStatus(s); }, () => { if (live) setStatus(IDLE); });
    }, wait);
    return () => { live = false; clearTimeout(timer); controller.abort(); };
  }, [on, crawl, version, beat]);
  return status;
}
