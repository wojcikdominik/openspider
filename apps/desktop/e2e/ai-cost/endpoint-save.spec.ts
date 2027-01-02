// fix-ai-endpunkt: „Erweitert“ in den KI-Einstellungen gegen die echte Bridge. Ab Werk nennt `settings.toml` nur Ollama; die
// gleichzeitigen Anfragen der übrigen Anbieter müssen trotzdem gespeichert werden und ein Neuladen überstehen.
import { expect, test } from "../fixtures/app";

test.use({ freshState: true });

// spec: INTEG-005 [M4]
test("gleichzeitige Anfragen bleiben für jeden KI-Anbieter nach dem Neuladen gespeichert", async ({ app, page }) => {
  await app.open(page, "settings");
  await page.evaluate(async (path) => {
    const prefs = await import(/* @vite-ignore */ path);
    await prefs.usePrefs.getState().patch({ aiApp: { previewEnabled: true } });
  }, "/src/state/prefs.ts");
  const advanced = async () => {
    await page.getByRole("tablist", { name: "Settings sections" }).getByRole("tab", { name: "AI", exact: true }).click();
    await page.getByRole("tab", { name: "Advanced", exact: true }).click();
  };
  const values = [["Anthropic", "6"], ["OpenAI", "7"], ["OpenRouter", "8"], ["Ollama", "2"]] as const;
  await advanced();
  for (const [provider, value] of values) {
    const field = page.getByRole("textbox", { name: `Concurrent requests to ${provider}` });
    const row = page.locator("[data-ai-advanced-row]").filter({ has: field });
    await field.fill(value);
    await row.getByRole("button", { name: "Apply" }).click();
    const stored = () =>
      page.evaluate(async ([path, id]) => {
        const api = await import(/* @vite-ignore */ path!);
        return (await api.settings.get()).aiApp.providerEndpoints[id!]?.concurrentRequests;
      }, ["/src/ipc/settings.ts", provider.toLowerCase()]);
    await expect.poll(stored, { message: provider }).toBe(Number(value));
    await expect(row.getByText("The setting could not be saved.")).toHaveCount(0);
  }
  await page.reload();
  await advanced();
  for (const [provider, value] of values) {
    await expect(page.getByRole("textbox", { name: `Concurrent requests to ${provider}` })).toHaveValue(value);
  }
});
