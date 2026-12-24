import { useEffect, useRef, type ReactNode, type RefObject } from "react";
import { flushSync } from "react-dom";
import { useT } from "../../../i18n";
import { eventCombo, isModalOpen } from "../../../ui/dispatcher";
import { currentPlatform } from "../../../ui/platform";
import { Button, SearchField } from "../../../ui/primitives";
import { combosOf, shortcutById } from "../../../ui/shortcuts";
import { matchParts, useOverviewSearch } from "./search";
import { focusSelectedEntry } from "./selection";

/** A name with its matches highlighted (UI-149: bold and background, not colour alone). */
export function highlighted(text: string, search: string, lang: string): ReactNode {
  if (!search) return text;
  return matchParts(text, search, lang).map((part, i) => part.match ? <mark key={i} className="os-ovc-match">{part.text}</mark> : part.text);
}

/** The same content as {@link highlighted}, written directly into an element without React children. */
export function writeHighlighted(element: HTMLElement, text: string, search: string, lang: string): void {
  if (!search) { element.textContent = text; return; }
  element.replaceChildren(...matchParts(text, search, lang).map(part => {
    if (!part.match) return part.text;
    const mark = document.createElement("mark");
    mark.className = "os-ovc-match";
    mark.textContent = part.text;
    return mark;
  }));
}

/** Back to the tree: the selected entry if it is visible, otherwise the first one. */
function focusTree(tree: HTMLElement | null): void {
  if (tree && !focusSelectedEntry(tree)) tree.querySelector<HTMLElement>("[data-ovc-entry]")?.focus();
}

/**
 * UI-149: search field above the Overview tree. The shortcut dispatcher answers Strg/Cmd+F and Esc in the capture phase of
 * the document for the upper table (`search.focus`, `search.clear`). With the focus in the sidebar, respectively in this
 * field, they belong here: this listener takes them first on the window, so the search of the table stays as it is.
 */
export function OverviewSearch({ tree }: { tree: RefObject<HTMLElement | null> }) {
  const t = useT();
  const text = useOverviewSearch(s => s.text);
  const setText = useOverviewSearch(s => s.setText);
  const root = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const listener = (e: KeyboardEvent) => {
      const input = root.current?.querySelector("input");
      if (!input || e.isComposing || !(e.target instanceof Element)) return;
      const platform = currentPlatform();
      const combo = eventCombo(e, platform);
      if (combo === "Esc" && e.target === input) {
        flushSync(() => setText(""));
        focusTree(tree.current);
      } else if (combosOf(shortcutById("search.focus")!, platform).includes(combo) && e.target.closest(".os-sidebar")?.contains(input) && !isModalOpen()) {
        input.focus();
        input.select();
      } else return;
      e.preventDefault();
      e.stopPropagation();
    };
    window.addEventListener("keydown", listener, true);
    return () => window.removeEventListener("keydown", listener, true);
  }, [setText, tree]);
  return <div ref={root} className="os-ovc-search">
    <SearchField label={t("sidebar-overview-search")} placeholder={t("sidebar-overview-search")} clearLabel={t("sidebar-overview-search-empty-field")} value={text} onChange={setText} />
  </div>;
}

/** Hint without a match; clearing puts the focus back into the field, because the button disappears. */
export function NoMatches() {
  const t = useT();
  const clear = () => {
    const input = document.querySelector<HTMLInputElement>(".os-ovc-search input");
    useOverviewSearch.getState().setText("");
    input?.focus();
  };
  return <div className="os-ovc-no-match"><p>{t("sidebar-overview-search-none")}</p><Button onPress={clear}>{t("sidebar-overview-search-clear")}</Button></div>;
}
