// M4-E02 gegen die echte Bridge: Site `integ-embed/cluster` crawlen, Embeddings über einen lokalen Endpunkt mit den Vektoren aus
// `integ-embed/site/vectors.json`, Cluster-Diagramm öffnen (INTEG-186, INTEG-189, UI-101) und die Suche als Excel-Datei exportieren
// (INTEG-185, OUT-025).
import { readFileSync } from "node:fs";
import { createServer, type Server } from "node:http";
import { join, resolve } from "node:path";
import { expect, test } from "../alpha/fixture";
import { startSite, type Site } from "../alpha/support";

const fixture = JSON.parse(readFileSync(resolve(import.meta.dirname, "../../../../tests/fixtures/integ-embed/site/vectors.json"), "utf8")) as { pages: { address: string; vector: number[] }[] };
const byMark = fixture.pages.map((p) => ({ mark: `Marke ${p.address.split("/").pop()}.`, vector: p.vector }));

let server: Server;
let cluster: Site;
test.beforeAll(async () => {
  server = createServer((req, res) => {
    let body = "";
    req.on("data", (c: Buffer) => (body += c.toString()));
    req.on("end", () => {
      const input = (body ? (JSON.parse(body) as { input?: string[] }).input : undefined) ?? [];
      const data = input.map((text, index) => ({ object: "embedding", index, embedding: (byMark.find((m) => text.includes(m.mark)) ?? byMark[0]!).vector }));
      res.setHeader("content-type", "application/json");
      res.end(JSON.stringify({ object: "list", data, model: "text-embedding-3-small", usage: { prompt_tokens: 7, total_tokens: 7 } }));
    });
  });
  await new Promise<void>((done) => server.listen(0, "127.0.0.1", done));
  process.env.OPENSPIDER_AI_KEY_OPENAI = "sk-TEST-E02-E2E";
  process.env.OPENSPIDER_API_BASE_OPENAI = `http://127.0.0.1:${(server.address() as { port: number }).port}/v1`;
  cluster = await startSite("integ-embed/cluster");
});
test.afterAll(async () => {
  delete process.env.OPENSPIDER_AI_KEY_OPENAI;
  delete process.env.OPENSPIDER_API_BASE_OPENAI;
  await cluster.stop();
  await new Promise<void>((done) => server.close(() => done()));
});

// spec: INTEG-185, INTEG-186, INTEG-189, UI-101, OUT-025
test("vom Crawl zum Diagramm: Laufschuhe in einem Cluster, vier Inlinks, Segment, CSV; Suche als Excel-Datei", async ({ alpha, context }) => {
  test.setTimeout(120_000);
  const { page } = alpha;
  await alpha.open();
  await alpha.invoke("settings.set", { patch: { aiApp: { previewEnabled: true, confirmationThreshold: 1_000_000_000 } } });
  await alpha.useProfile("e02", {
    embeddings: { enabled: true },
    ai: { auto_run: false },
    segments: { list: [{ name: "Blog", color: "#3366cc", groups: [{ conditions: [{ field: "Address", op: "contains", value: "/blog/" }] }] }] },
  });
  await alpha.startFromHeader(`${cluster.base}/`);
  await alpha.waitCompleted();
  const consent = await alpha.invoke<{ requests: { row: { key: unknown } }[] }>("ai.consentStatus");
  await alpha.invoke("ai.consentGrant", { grant: consent.requests.map((r) => r.row.key) });
  await alpha.invoke("ai.semanticRun", { tasks: ["embedding"], confirmed: true });
  await expect.poll(async () => (await alpha.invoke<{ sets: { vectors: number }[] }>("ai.semanticStatus")).sets[0]?.vectors ?? 0, { timeout: 30_000 }).toBe(10);
  await alpha.selectTab("Content");

  const [diagram] = await Promise.all([context.waitForEvent("page"), page.getByRole("button", { name: "Show content clusters" }).click()]);
  alpha.track(diagram);
  await diagram.waitForFunction(() => window.__osVizCluster?.points === 10, undefined, { timeout: 30_000 });
  await diagram.getByRole("button", { name: "Settings …" }).click();
  await diagram.getByText("Choose the number of clusters automatically").click();
  await diagram.getByRole("button", { name: "Recalculate" }).click();
  await expect(diagram.getByRole("button", { name: /^Cluster 1/ })).toContainText("3");
  const shoes = await diagram.evaluate(() => {
    const r = window.__osVizCluster!.result!;
    return r.addresses.filter((_, i) => r.cluster[i] === 1).map((a) => a.split("/").pop());
  });
  expect(shoes).toEqual(["laufschuhe-a.html", "laufschuhe-b.html", "laufschuhe-c.html"]);
  await diagram.getByRole("searchbox", { name: "Search URL" }).fill("laufschuhe-a");
  await diagram.getByRole("img", { name: /Content clusters/ }).focus();
  await diagram.keyboard.press("Shift+F10");
  await diagram.getByRole("menuitem", { name: "Show Inlinks Within Cluster" }).click();
  await expect(diagram.getByTestId("cluster-links")).toHaveText("Show Inlinks Within Cluster: 2");
  await diagram.getByLabel("Segment", { exact: true }).selectOption({ label: "Blog" });
  await expect(diagram.getByTestId("cluster-count")).toHaveText("3 pages");
  const [download] = await Promise.all([diagram.waitForEvent("download"), diagram.getByRole("button", { name: "CSV", exact: true }).click()]);
  const csv = readFileSync(await download.path(), "utf8").trim().split("\r\n");
  expect([csv[0]!.startsWith("# Method=UMAP;"), csv[1], csv.length]).toEqual([true, "Address,x,y,Cluster", 5]);

  // Ohne Abfrage kein Export; danach dieselbe Liste als Arbeitsmappe.
  const path = join(alpha.bridge.home, "suche.xlsx");
  await expect(alpha.invoke("export.sidebar", { which: "semanticSearch", path, format: "xlsx" })).rejects.toBeTruthy();
  await alpha.invoke("ai.semanticSearch", { query: "Laufschuhe für Marathon", minScore: 0.5 });
  await alpha.invoke("export.sidebar", { which: "semanticSearch", path, format: "xlsx" });
  await expect.poll(() => { try { return readFileSync(path).subarray(0, 2).toString(); } catch { return ""; } }).toBe("PK");
  expect(alpha.consoleErrors).toEqual([]);
});
