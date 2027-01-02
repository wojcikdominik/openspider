// Start und Ende der E2E-Bridge `os-app-bridge` (docs/plan/M2.md 3.6): gibt auf stdout eine Zeile {"port":n,"token":"hex"} aus.
import { spawn, type ChildProcess } from "node:child_process";
import { existsSync, mkdtempSync, readdirSync, readFileSync, rmSync, statSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

export interface Bridge {
  /** `ws://127.0.0.1:<port>/?token=<hex>` */
  url: string;
  stderr?(): string;
  /** Home-Verzeichnis dieser Bridge (`--home`); nur für Fehlerdiagnosen, siehe {@link bridgeHomeReport}. */
  home?: string;
  stop(): Promise<void>;
}

/**
 * Nur für Fehlerdiagnosen (fix-win-start-diag): Dateien unter `<home>/crawls` mit Größe und Begleitdateien `-wal`/`-shm`
 * sowie die letzten `tailLines` Zeilen jeder Datei unter `<home>/logs`. Namen relativ zum jeweiligen Ordner, nie volle
 * Pfade. Wirft nie; ein fehlender Ordner steht als Hinweis im Text.
 */
export function bridgeHomeReport(home: string, tailLines = 200): { crawls: string; logs: string } {
  const files = (dir: string, prefix = ""): { name: string; size: number }[] => {
    let entries: string[];
    try {
      entries = readdirSync(join(dir, prefix)).sort();
    } catch {
      return [];
    }
    return entries.flatMap((entry) => {
      const name = prefix ? `${prefix}/${entry}` : entry;
      try {
        const st = statSync(join(dir, name));
        return st.isDirectory() ? files(dir, name) : [{ name, size: st.size }];
      } catch {
        return [{ name, size: -1 }];
      }
    });
  };
  const crawlsDir = join(home, "crawls");
  let crawls: string;
  if (!existsSync(crawlsDir)) crawls = "(kein Ordner crawls)";
  else {
    const all = files(crawlsDir);
    const sizes = new Map(all.map((f) => [f.name, f.size]));
    const companion = (name: string, suffix: string) => (sizes.has(name + suffix) ? `${suffix.slice(1)}=${sizes.get(name + suffix)}` : `${suffix.slice(1)}=none`);
    const lines = all
      .filter((f) => !(/-(wal|shm)$/.test(f.name) && sizes.has(f.name.replace(/-(wal|shm)$/, ""))))
      .map((f) => (/-(wal|shm)$/.test(f.name) ? `${f.name} size=${f.size} (ohne Hauptdatei)` : `${f.name} size=${f.size} ${companion(f.name, "-wal")} ${companion(f.name, "-shm")}`));
    crawls = lines.length ? lines.join("\n") : "(Ordner crawls leer)";
  }
  const logsDir = join(home, "logs");
  let logs: string;
  if (!existsSync(logsDir)) logs = "(kein Ordner logs)";
  else {
    const parts = files(logsDir).map((f) => {
      let text: string;
      try {
        const all = readFileSync(join(logsDir, f.name), "utf8").split(/\r?\n/);
        if (all.length && all[all.length - 1] === "") all.pop();
        text = all.slice(-tailLines).join("\n");
      } catch (e) {
        text = `(nicht lesbar: ${String(e).slice(0, 200)})`;
      }
      return `=== logs/${f.name} (${f.size} bytes, last ${tailLines} lines) ===\n${text}`;
    });
    logs = parts.length ? parts.join("\n") : "(Ordner logs leer)";
  }
  return { crawls, logs };
}

/** Pfad der Bridge-Binärdatei: `OS_APP_BRIDGE_BIN`, sonst `<target>/debug/os-app-bridge`. */
export function bridgeBinary(): string {
  if (process.env.OS_APP_BRIDGE_BIN) return process.env.OS_APP_BRIDGE_BIN;
  const target = process.env.CARGO_TARGET_DIR ?? resolve(import.meta.dirname, "..", "..", "..", "..", "target");
  return join(target, "debug", process.platform === "win32" ? "os-app-bridge.exe" : "os-app-bridge");
}

export function bridgeAvailable(): boolean {
  return existsSync(bridgeBinary());
}

/**
 * Startet die Bridge mit leerem Home und (optional) Fixture; `null`, wenn sie nicht startet (z. B. Stub ohne Laufzeit).
 * Testumgebung (05 UI-004, Nachtrag K4-19): Der Schalter „KI“ ist aus, solange `settings.toml` ihn nicht nennt; `aiDefault`
 * startet die Bridge wie eine neue Installation (Standard der Einstellung: an). `home` startet einen zweiten Prozess auf
 * demselben Datenordner; diesen Ordner räumt nur die erste Bridge auf.
 */
export async function startBridge(opts: { fixture?: string; timeoutMs?: number; aiDefault?: boolean; home?: string } = {}): Promise<Bridge | null> {
  if (!bridgeAvailable()) return null;
  const home = opts.home ?? mkdtempSync(join(tmpdir(), "os-bridge-"));
  const args = ["--home", home, ...(opts.fixture ? ["--fixture", opts.fixture] : []), ...(opts.aiDefault ? ["--ai-default"] : [])];
  const child: ChildProcess = spawn(bridgeBinary(), args, { stdio: ["ignore", "pipe", "pipe"] });
  let stderr = "";
  child.stderr?.on("data", (d: Buffer) => { stderr = (stderr + d.toString()).slice(-100_000); process.stderr.write(d); });
  // Windows hält Dateien des beendeten Prozesses kurz gesperrt (EBUSY): erneut versuchen, Aufräumen ist nur Best Effort.
  const cleanup = () => {
    if (opts.home) return;
    try {
      rmSync(home, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 });
    } catch {
      /* Temp-Verzeichnis bleibt liegen */
    }
  };

  const line = await new Promise<string | null>((resolveLine) => {
    let buf = "";
    const timer = setTimeout(() => resolveLine(null), opts.timeoutMs ?? 20_000);
    child.stdout?.on("data", (d: Buffer) => {
      buf += d.toString();
      const nl = buf.indexOf("\n");
      if (nl >= 0) {
        clearTimeout(timer);
        resolveLine(buf.slice(0, nl));
      }
    });
    child.on("exit", () => {
      clearTimeout(timer);
      resolveLine(null);
    });
  });

  let info: { port: number; token: string } | null = null;
  try {
    info = line ? (JSON.parse(line) as { port: number; token: string }) : null;
  } catch {
    info = null;
  }
  if (!info) {
    child.kill();
    cleanup();
    return null;
  }
  return {
    url: `ws://127.0.0.1:${info.port}/?token=${info.token}`,
    stderr: () => stderr,
    home,
    async stop() {
      child.kill();
      await new Promise((r) => setTimeout(r, 50));
      cleanup();
    },
  };
}
