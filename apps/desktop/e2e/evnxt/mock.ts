// evnxt-Mock für Playwright: bildet den Vertrag aus `docs/spec/12-evnxt.md`, Abschnitt F, auf Loopback nach (F1 bis F7), so weit ihn die
// Oberfläche braucht. Der Mock in `os-testsite` (Rust) lässt sich von hier nicht starten; Antwortformen sind dieselben.
import { createHash } from "node:crypto";
import { createServer, type IncomingMessage, type ServerResponse } from "node:http";
import type { AddressInfo } from "node:net";

export const KEY_GOOD = "evx-mock-good-4f1d9c7a2b";
export const KEY_GOOD_NEW = "evx-mock-gneu-8e2a6d3c5f";
export const KEY_BAD = "evx-mock-badd-9a3c5e7f1d";

interface Upload { id: string; website: string; idempotency: string; request: Record<string, unknown>; state: string; parts: Map<number, Buffer> }

export interface EvnxtMock {
  base: string;
  /** Alle Anfragen als `METHODE Pfad`, ohne Schlüssel. */
  requests: string[];
  uploads: Upload[];
  /** Übertragene Bytes an Crawl-Daten. */
  crawlBytes(): number;
  /** Nach so vielen Teilen wartet jede weitere Teilanfrage, bis `release()` kommt. */
  holdAfter(parts: number): void;
  release(): void;
  revoke(key: string): void;
  setState(state: string): void;
  used: number;
  stop(): Promise<void>;
}

const PART = 4096;

export async function startEvnxtMock(): Promise<EvnxtMock> {
  const revoked = new Set<string>();
  let hold = Infinity;
  let waiting: (() => void)[] = [];
  const json = (res: ServerResponse, status: number, body: unknown) => {
    res.writeHead(status, { "content-type": "application/json" });
    res.end(JSON.stringify(body));
  };
  const fail = (res: ServerResponse, status: number, code: string, fields: unknown = {}) => json(res, status, { error: { code, message: `Mock: ${code}`, fields } });
  const read = async (req: IncomingMessage) => {
    const chunks: Buffer[] = [];
    for await (const c of req) chunks.push(c as Buffer);
    return Buffer.concat(chunks);
  };
  const total = (u: Upload) => Math.max(1, Math.ceil(Number(u.request.size_bytes) / PART));
  const view = (u: Upload) => {
    const open = u.state === "announced";
    const next = Array.from({ length: total(u) }, (_, i) => i + 1).find((n) => !u.parts.has(n)) ?? null;
    return { data: {
      upload_id: u.id, website_id: Number(u.website), state: u.state, part_bytes: PART, parts: total(u), confirmed_parts: open ? [...u.parts.keys()] : [], next_part: open ? next : null,
      expires_at: open ? "2099-01-01T00:00:00+00:00" : null, reason: null, message: null, report_url: u.state === "ready" ? `https://127.0.0.1/audits/${u.id}` : null,
    } };
  };
  const mock: EvnxtMock = {
    base: "", requests: [], uploads: [], used: 3,
    crawlBytes: () => mock.uploads.reduce((n, u) => n + [...u.parts.values()].reduce((m, p) => m + p.length, 0), 0),
    holdAfter: (parts) => { hold = parts; },
    release: () => { hold = Infinity; for (const go of waiting) go(); waiting = []; },
    revoke: (key) => { revoked.add(key); },
    setState: (state) => { for (const u of mock.uploads) u.state = state; },
    stop: () => new Promise((ok) => { mock.release(); server.closeAllConnections(); server.close(() => ok()); }),
  };
  const server = createServer((req, res) => void (async () => {
    const path = (req.url ?? "").replace(/^.*\/api\/v1/, "");
    mock.requests.push(`${req.method} ${path}`);
    const body = await read(req);
    const key = (req.headers.authorization ?? "").replace("Bearer ", "");
    if (req.method === "PUT" && mock.uploads.some((u) => u.parts.size >= hold)) await new Promise<void>((go) => waiting.push(go));
    if (revoked.has(key)) return fail(res, 401, "key_revoked");
    if (key !== KEY_GOOD && key !== KEY_GOOD_NEW) return fail(res, 401, "unauthenticated");
    if (path === "/account") {
      const quota = { used: mock.used, limit: 100, unit: "uploads_per_month", renews_at: "2099-01-01T00:00:00+00:00" };
      return json(res, 200, { data: {
        account: { id: 17, name: "Muster GmbH" }, scopes: ["crawl:read", "crawl:write"],
        websites: [{ id: 35, name: "Beispiel", domain: "example.org", uploads_allowed: true, quota }, { id: 37, name: "Lokale Testseite", domain: "127.0.0.1", uploads_allowed: true, quota }],
        uploads: { max_bytes: 2_000_000_000, max_unpacked_bytes: 20_000_000_000, part_bytes: PART },
      } });
    }
    const announce = /^\/websites\/(\d+)\/crawl-uploads$/.exec(path);
    if (announce && req.method === "POST") {
      const request = JSON.parse(body.toString()) as Record<string, unknown>;
      const idempotency = String(req.headers["idempotency-key"]);
      const again = mock.uploads.find((u) => u.idempotency === idempotency);
      if (again) return json(res, 201, view(again));
      const same = mock.uploads.find((u) => u.website === announce[1] && ["received", "processing", "ready"].includes(u.state) && u.request.content_sha256 === request.content_sha256);
      if (same) return fail(res, 409, "already_exists", { upload_id: same.id, state: same.state, report_url: null });
      const upload: Upload = { id: `00000000-0000-4000-8000-${String(mock.uploads.length + 1).padStart(12, "0")}`, website: announce[1]!, idempotency, request, state: "announced", parts: new Map() };
      mock.uploads.push(upload);
      return json(res, 201, view(upload));
    }
    const target = /^\/crawl-uploads\/([^/]+)(?:\/(complete|parts\/(\d+)))?$/.exec(path);
    const upload = mock.uploads.find((u) => u.id === target?.[1]);
    if (!target || !upload) return fail(res, 404, "not_found");
    if (req.method === "PUT") {
      if (upload.state !== "announced") return fail(res, 409, "invalid_state", { state: upload.state });
      if (createHash("sha256").update(body).digest("hex") !== req.headers["x-part-sha256"]) return fail(res, 422, "part_checksum_mismatch");
      upload.parts.set(Number(target[3]), body);
      return json(res, 200, view(upload));
    }
    if (req.method === "DELETE") {
      if (upload.state !== "announced") return fail(res, 409, "already_completed");
      upload.state = "aborted";
      return json(res, 200, view(upload));
    }
    if (req.method === "POST" && upload.state === "announced") {
      const file = Buffer.concat([...upload.parts].sort(([a], [b]) => a - b).map(([, p]) => p));
      if (createHash("sha256").update(file).digest("hex") !== upload.request.sha256) return fail(res, 422, "checksum_mismatch");
      upload.state = "received";
      mock.used++;
    }
    return json(res, 200, view(upload));
  })().catch(() => res.destroy()));
  await new Promise<void>((ok) => server.listen(0, "127.0.0.1", ok));
  mock.base = `http://127.0.0.1:${(server.address() as AddressInfo).port}/evnxt`;
  return mock;
}
