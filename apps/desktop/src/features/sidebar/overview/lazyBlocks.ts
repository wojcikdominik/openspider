// UI-149: a broad search shows hundreds of rows at once. The browser lays out only the blocks near the view
// (`content-visibility: auto`); this module keeps the reserved height of the others right, so scrollbar and scroll position
// behave as if everything were laid out.
import { useEffect, useLayoutEffect, useRef, type RefObject } from "react";

/** Visible rows of a block: `rows` in total, `twoLine` of them with a second line (badge or status). */
export interface BlockSize { rows: number; twoLine: number; collapsed: boolean }

interface Heights { header: number; titles: number; row: number; line: number }
/** Until the first block is measured; font, density and browser change the real values by a few pixels. */
const DEFAULT: Heights = { header: 34, titles: 27, row: 30, line: 18 };

export function blockHeight(size: BlockSize, h: Heights = DEFAULT): number {
  return Math.round(h.header + (size.collapsed ? 0 : h.titles + size.rows * h.row + size.twoLine * h.line));
}

/** Real heights from the first block with an open table; `null` without layout (tests) or without such a block. */
function measure(tree: HTMLElement): Heights | null {
  const block = [...tree.querySelectorAll<HTMLElement>(":scope > section:not([hidden])")].find(el => el.querySelector("table:not([hidden]) tbody tr:not([hidden])"));
  if (!block) return null;
  const height = (selector: string) => block.querySelector(selector)?.getBoundingClientRect().height ?? 0;
  const style = getComputedStyle(block.querySelector(".os-sidebar-group")!);
  const header = height(".os-ovc-group-row");
  const line = header - parseFloat(style.paddingTop) - parseFloat(style.paddingBottom);
  const first = block.querySelector("tbody tr:not([hidden])")!;
  const twoLine = first.querySelector("th")!.childElementCount > 1;
  const row = first.getBoundingClientRect().height - (twoLine ? line : 0);
  return header > 0 && row > 0 && line > 0 ? { header, titles: height("thead"), row, line } : null;
}

/**
 * Reserves the height of every block (`sizes` in the order of the blocks). The browser remembers the real height of a block
 * it has laid out once (`auto`). When the visible rows of a block change, that height is out of date: the estimate alone
 * applies for two frames, which makes the browser forget it, then `auto` returns.
 */
export function useLazyBlocks(tree: RefObject<HTMLElement | null>, sizes: readonly BlockSize[]): void {
  const heights = useRef(DEFAULT);
  const applied = useRef(new WeakMap<Element, string>());
  const frame = useRef(0);
  useEffect(() => () => cancelAnimationFrame(frame.current), []);
  useLayoutEffect(() => {
    if (!tree.current) return;
    const blocks = [...tree.current.querySelectorAll<HTMLElement>(":scope > section")];
    const reserve = (auto: boolean, only?: ReadonlySet<Element>) => blocks.forEach((block, i) => {
      if (sizes[i] && (!only || only.has(block))) block.style.setProperty("contain-intrinsic-block-size", `${auto ? "auto " : ""}${blockHeight(sizes[i], heights.current)}px`);
    });
    const changed = new Set<Element>(blocks.filter((block, i) => {
      const key = JSON.stringify(sizes[i]);
      if (applied.current.get(block) === key) return false;
      applied.current.set(block, key);
      return true;
    }));
    if (changed.size === 0) return;
    reserve(false, changed);
    cancelAnimationFrame(frame.current);
    frame.current = requestAnimationFrame(() => {
      frame.current = requestAnimationFrame(() => {
        heights.current = (tree.current && measure(tree.current)) ?? heights.current;
        reserve(true);
      });
    });
  });
}
