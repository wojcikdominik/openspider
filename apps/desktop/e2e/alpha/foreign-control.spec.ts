// Ein CLI-Crawl wird aus der App pausiert und fortgesetzt (OUT-286). Der eigene Prozess behält den Crawl und beendet ihn.
import { expect, test } from "./fixture";
import { spawnCli } from "./support";

// spec: OUT-286
// spec: OUT-228
// spec: UI-003
test("a CLI crawl is paused in the management and resumed from the header, and then ends with its export", async ({ alpha }) => {
  test.setTimeout(120_000);
  const { page } = alpha;
  await alpha.open();
  const cli = spawnCli(
    ["--crawl", alpha.startUrl, "--set", "speed.max_urls_per_sec=3", "--set", "speed.threads=1", "--save-crawl", "--export-tabs", "Internal:All", "--output-folder", `${alpha.bridge.home}/cli-output`],
    { home: alpha.bridge.home },
  );
  let ended = false;
  void cli.done.then(() => { ended = true; }, () => { ended = true; });
  try {
    type Row = { crawl: { phase: string; owner: { pid?: number | null; reachable?: boolean | null } } };
    await expect.poll(async () => (await alpha.invoke<Row[]>("crawls.list", { show: "all" }))[0]?.crawl.owner.reachable, { timeout: 20_000 }).toBe(true);
    await page.evaluate(async () => {
      const path = "/src/ui/actions.ts";
      const { runAction } = await import(/* @vite-ignore */ path);
      runAction("crawls.manage", { source: "menu" });
    });
    const management = page.getByRole("dialog", { name: "Manage crawls" });
    const row = management.getByRole("table", { name: "Saved crawls" }).getByRole("row").nth(1);
    await expect(row).toContainText("Running");
    await row.getByRole("checkbox").check();
    await management.getByRole("button", { name: "Pause", exact: true }).click();
    await expect(row).toContainText(/Paused – waiting to resume \(.*cli.*, PID .*\d+.*\)/);
    expect(ended, "Der Prozess wartet").toBe(false);

    await row.dblclick();
    await expect(page.getByTestId("crawl-phase")).toHaveText("Paused");
    await expect(page.getByRole("button", { name: "Stop", exact: true })).toBeDisabled();
    await page.getByRole("button", { name: "Resume", exact: true }).click();
    await expect(page.getByTestId("crawl-phase")).toHaveText("Running");
    const result = await cli.done;
    expect(result.code, result.stderr).toBe(0);
    await alpha.waitCompleted(30_000);
  } finally {
    cli.child.kill();
  }
});
