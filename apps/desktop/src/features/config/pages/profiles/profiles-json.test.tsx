// Profile als JSON (OUT-288): Formatwahl beim Exportieren, Menüpunkt, Hinweis auf verlorene Kommentare.
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { setLanguage } from "../../../../i18n";
import { createClient, setClient } from "../../../../ipc/client";
import { MockCore } from "../../../../ipc/transport/mock";
import { useSession } from "../../../../state/session";
import { hasAction, runAction } from "../../../../ui/actions";
import { mainMenuContributions } from "../../../../ui/menu/contributions/main";
import { ConfigHost, PROFILE_ACTION_ANCHORS } from "../../frame/ConfigHost";
import { closeConfig } from "../../frame/store";
import { installConfigCore, withConfig } from "../../frame/testing";
import { formatOfPath, withFormat } from "./format";

afterEach(() => {
  act(() => closeConfig());
  cleanup();
});

describe("Endung und Format", () => {
  // spec: OUT-288
  it("die Endung folgt dem Format, ohne sich zu verdoppeln", () => {
    expect(formatOfPath("/a/b.osconfig")).toBe("toml");
    expect(formatOfPath(" /a/b.OSCONFIG.JSON ")).toBe("json");
    expect(withFormat("/a/b.osconfig", "json")).toBe("/a/b.osconfig.json");
    expect(withFormat("/a/b", "json")).toBe("/a/b.osconfig.json");
    expect(withFormat("/a/b.json", "json")).toBe("/a/b.json");
    expect(withFormat("/a/b.osconfig.json", "toml")).toBe("/a/b.osconfig");
    expect(withFormat("/a/b.json", "toml")).toBe("/a/b.osconfig");
    expect(withFormat("  ", "json")).toBe("");
  });
});

describe("Exportieren als JSON", () => {
  // spec: OUT-288
  it("bietet beide Formate an (Standard TOML) und schreibt mit der passenden Endung", async () => {
    const core = new MockCore();
    const fake = installConfigCore(core);
    core.handlers.set("profile.export", () => null);
    setClient(createClient(core.transport("main")));
    await setLanguage("en");
    useSession.setState({ crawl: null });
    fake.profiles.set("shop", withConfig({}));
    render(<ConfigHost />);
    act(() => {
      runAction("profile.exportJson");
    });
    const dialog = await screen.findByRole("dialog", { name: "Crawl configuration" });

    fireEvent.click(await within(dialog).findByRole("button", { name: "Export profile shop" }));
    expect(within(dialog).getByRole("radio", { name: /TOML/ })).toBeChecked();
    expect(within(dialog).queryByTestId("profiles-json-hint")).toBeNull();

    fireEvent.click(within(dialog).getByRole("button", { name: "Export profile shop as JSON" }));
    expect(within(dialog).getByRole("radio", { name: /JSON/ })).toBeChecked();
    expect(within(dialog).getByTestId("profiles-json-hint")).toHaveTextContent("Comments");
    const path = within(dialog).getByRole("textbox", { name: "Target path" });
    fireEvent.change(path, { target: { value: "/out/shop" } });
    const exportButton = within(dialog).getAllByRole("button", { name: "Export" }).at(-1)!;
    fireEvent.click(exportButton);
    await waitFor(() => expect(core.calls.filter((c) => c.cmd === "profile.export").map((c) => c.args)).toEqual([{ name: "shop", path: "/out/shop.osconfig.json" }]));

    // Eine getippte Endung stellt die Auswahl um, die Auswahl stellt die Endung um.
    fireEvent.change(path, { target: { value: "/out/shop.osconfig" } });
    expect(within(dialog).getByRole("radio", { name: /TOML/ })).toBeChecked();
    fireEvent.click(within(dialog).getByRole("radio", { name: /JSON/ }));
    expect(path).toHaveValue("/out/shop.osconfig.json");
  });

  // spec: OUT-288
  // spec: OUT-220
  it("speichert die aktuellen Einstellungen ohne gespeichertes Profil, Standard TOML", async () => {
    const core = new MockCore();
    installConfigCore(core);
    core.handlers.set("profile.export", () => null);
    setClient(createClient(core.transport("main")));
    await setLanguage("en");
    useSession.setState({ crawl: null });
    render(<ConfigHost />);
    act(() => {
      runAction("profile.exportJson");
    });
    const dialog = await screen.findByRole("dialog", { name: "Crawl configuration" });
    fireEvent.click(await within(dialog).findByRole("button", { name: "Save as… (TOML or JSON)" }));
    expect(within(dialog).getByRole("radio", { name: /TOML/ })).toBeChecked();
    fireEvent.click(within(dialog).getByRole("radio", { name: /JSON/ }));
    fireEvent.change(within(dialog).getByRole("textbox", { name: "Target path" }), { target: { value: "/out/now" } });
    fireEvent.click(within(dialog).getByRole("button", { name: "Export" }));
    await waitFor(() =>
      expect(core.calls.filter((c) => c.cmd === "profile.export").map((c) => c.args)).toEqual([{ name: "", path: "/out/now.osconfig.json", config: expect.any(Object) }]),
    );
    expect(await within(dialog).findByText("Current settings saved: /out/now.osconfig.json")).toBeInTheDocument();
  });

  // spec: OUT-288
  it("steht im Menü Konfiguration → Profile", () => {
    const profiles = mainMenuContributions({ recent: [], mode: "spider", mcpRunning: false, mcpAutostart: false })
      .filter((c) => c.menu === "config")
      .flatMap((c) => c.items)
      .find((i) => i.id === "config.profiles");
    expect(profiles?.items?.map((i) => i.action)).toContain("profile.exportJson");
  });

  // spec: UI-002
  // spec: OUT-220
  it("jeder Eintrag des Untermenüs Profile führt an seine Stelle der Profilseite", async () => {
    const core = new MockCore();
    installConfigCore(core);
    setClient(createClient(core.transport("main")));
    await setLanguage("en");
    useSession.setState({ crawl: null });
    render(<ConfigHost />);
    const items = mainMenuContributions({ recent: [], mode: "spider", mcpRunning: false, mcpAutostart: false })
      .flatMap((c) => c.items)
      .find((i) => i.id === "config.profiles")?.items;
    expect(items?.length).toBeGreaterThan(0);
    for (const item of items ?? []) {
      const id = item.action ?? "";
      expect(hasAction(id), id).toBe(true);
      act(() => {
        runAction(id);
      });
      const place = await waitFor(() => {
        const el = document.querySelector<HTMLElement>(`[data-setting-anchor="${PROFILE_ACTION_ANCHORS[id]}"]`);
        expect(el, id).not.toBeNull();
        return el as HTMLElement;
      });
      await waitFor(() => expect(place.contains(document.activeElement), id).toBe(true));
      act(() => closeConfig());
    }
  });
});
