// Unabhängige Abnahme OUT-286/OUT-287 an der Oberfläche: Crawl-Verwaltung der App gegen einen echten CLI-Prozess im selben
// Datenordner. Erwartungen nur aus docs/spec/06-output-ops.md. Alle Fristen sind Wartepunkte, keine Budgets.
import type { Page } from "@playwright/test";
import { expect, test, type Alpha } from "./fixture";
import { spawnCli } from "./support";

interface Row {
  crawl: { crawlId: string; name: string; phase: string };
}
const rows = (alpha: Alpha) => alpha.invoke<Row[]>("crawls.list", { show: "all" });
const table = (page: Page) => page.getByRole("table", { name: "Saved crawls" });

async function manage(page: Page): Promise<void> {
  await page.evaluate(async () => {
    const path = "/src/ui/actions.ts";
    const { runAction } = await import(/* @vite-ignore */ path);
    runAction("crawls.manage", { source: "menu" });
  });
  await expect(table(page)).toBeVisible();
}

function slowCli(alpha: Alpha) {
  return spawnCli(
    ["--crawl", alpha.startUrl, "--set", "speed.max_urls_per_sec=3", "--set", "speed.threads=1", "--save-crawl", "--output-folder", `${alpha.bridge.home}/cli-output`],
    { home: alpha.bridge.home },
  );
}

// spec: OUT-286
// acceptance: independent
test("a CLI crawl is paused and resumed from the crawl management and then ends normally", async ({ alpha }) => {
  test.setTimeout(150_000);
  const { page } = alpha;
  await alpha.open();
  const cli = slowCli(alpha);
  try {
    await expect.poll(async () => (await rows(alpha)).length, { timeout: 30_000 }).toBe(1);
    await manage(page);
    const row = table(page).getByRole("row").nth(1);
    await expect(row).toContainText("Running");
    const dialog = page.getByRole("dialog", { name: "Manage crawls…" });
    await row.getByRole("checkbox").check();
    await dialog.getByRole("button", { name: "Pause", exact: true }).click();
    // Zusatz „wartet auf Fortsetzen (cli, PID n)“
    await expect(row).toContainText(new RegExp(`Paused.*waiting to resume \\(cli, PID ${cli.child.pid}\\)`, "i"));
    // solange der Besitzer wartet, bleibt der Crawl geschützt
    await expect(dialog.getByRole("button", { name: "Delete", exact: true })).toBeDisabled();
    expect(cli.child.exitCode, "der Prozess wartet, statt zu enden").toBeNull();

    await dialog.getByRole("button", { name: "Resume", exact: true }).click();
    await expect(row).not.toContainText("waiting to resume");
    const result = await cli.done;
    expect(result.code, result.stderr).toBe(0);
    await expect(row).toContainText("Completed");
  } finally {
    cli.child.kill();
  }
});

// spec: OUT-286
// acceptance: independent
test("a crawl whose owner is gone cannot be controlled and says why", async ({ alpha }) => {
  test.setTimeout(150_000);
  const { page } = alpha;
  await alpha.open();
  const cli = slowCli(alpha);
  await expect.poll(async () => (await rows(alpha))[0]?.crawl.phase, { timeout: 30_000 }).toBe("running");
  await manage(page);
  const row = table(page).getByRole("row").nth(1);
  await row.getByRole("checkbox").check();
  cli.child.kill("SIGKILL");
  await cli.done;
  const pause = page.getByRole("dialog", { name: "Manage crawls…" }).getByRole("button", { name: "Pause", exact: true });
  await expect(pause).toBeDisabled();
});

// spec: OUT-287
// acceptance: independent
test("renaming and deleting on the command line appear in an open management window", async ({ alpha }) => {
  test.setTimeout(150_000);
  const { page } = alpha;
  await alpha.open();
  const crawl = await spawnCli(["--crawl", alpha.startUrl, "--save-crawl", "--output-folder", `${alpha.bridge.home}/cli-output`], { home: alpha.bridge.home }).done;
  expect(crawl.code, crawl.stderr).toBe(0);
  const id = (await rows(alpha))[0]!.crawl.crawlId;
  await manage(page);
  await expect(table(page).getByRole("row")).toHaveCount(2);

  const renamed = await spawnCli(["--rename-crawl", id, "Von außen"], { home: alpha.bridge.home }).done;
  expect(renamed.code, renamed.stderr).toBe(0);
  await expect(table(page)).toContainText("Von außen");
  const deleted = await spawnCli(["--delete-crawl", id, "--yes"], { home: alpha.bridge.home }).done;
  expect(deleted.code, deleted.stderr).toBe(0);
  await expect(table(page)).not.toContainText("Von außen");
});

// spec: OUT-287
// spec: OUT-228
// acceptance: independent
test("the management offers deleting a project and asks first", async ({ alpha }) => {
  const { page } = alpha;
  await alpha.open();
  await alpha.invoke("projects.create", { name: "Kunde Ä" });
  await manage(page);
  await page.getByRole("treegrid", { name: "Projects" }).getByRole("gridcell", { name: /^Kunde Ä/ }).click();
  const remove = page.getByRole("button", { name: "Delete project", exact: true });
  await remove.click();
  const confirm = page.getByRole("dialog", { name: "Delete project", exact: true });
  await expect(confirm).toContainText("Kunde Ä");
  await confirm.getByRole("button", { name: "Cancel", exact: true }).click();
  expect(await alpha.invoke<unknown[]>("projects.list")).toHaveLength(1);
  await remove.click();
  await confirm.getByRole("button", { name: "Delete project", exact: true }).click();
  await expect.poll(async () => (await alpha.invoke<unknown[]>("projects.list")).length).toBe(0);
});
