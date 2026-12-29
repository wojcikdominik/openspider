// „Issue abschalten“ und „Issue einschalten“ im Kontextmenü des Issues-Tabs (UI-151): schreibt den Eintrag ohne den Dialog in die Konfiguration.
import { config } from "../../../../ipc/config";
import { useTabs } from "../../../../state/tabs";
import { getPath, setPath, type ConfigJson } from "../../frame/model";
import { change, OVERRIDES_PATH, rowId, type IssueOverride } from "./model";

export async function setIssueEnabled(row: string, enabled: boolean): Promise<void> {
  const [dto, catalog] = await Promise.all([config.get(), config.issueCatalog()]);
  const entry = catalog.find((e) => rowId(e) === row);
  if (!entry) return;
  const cfg = dto.config as ConfigJson;
  const next = change(entry, getPath(cfg, OVERRIDES_PATH) as IssueOverride[] | undefined, { enabled });
  await config.set({ ...dto, config: setPath(cfg, OVERRIDES_PATH, next) as typeof dto.config });
  // Die Typ-Symbole der Filterleiste stehen im Tab-Katalog.
  await useTabs.getState().load();
}
