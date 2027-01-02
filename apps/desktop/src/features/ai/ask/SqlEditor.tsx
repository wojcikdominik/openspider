// SQL-Editor auf CodeMirror 6 (AI-103): Hervorhebung, Vorschläge für `q_`-Sichten und Spalten, Strg/Cmd+Eingabe führt aus.
import { useEffect, useId, useRef, useState } from "react";
import { defaultKeymap, history, historyKeymap } from "@codemirror/commands";
import { EditorState, Prec, StateEffect, StateField, type Range } from "@codemirror/state";
import { Decoration, EditorView, keymap, type DecorationSet } from "@codemirror/view";
import { useT } from "../../../i18n";
import type { Views } from "./api";
import { completeSql, tokenizeSql, type Completion } from "./sql";

const marks = Object.fromEntries((["keyword", "string", "number", "comment", "view"] as const).map((c) => [c, Decoration.mark({ class: `os-ask-tok-${c}` })]));
function highlight(state: EditorState): DecorationSet {
  const ranges: Range<Decoration>[] = tokenizeSql(state.doc.toString()).map((tok) => marks[tok.cls]!.range(tok.from, tok.to));
  return Decoration.set(ranges);
}
const highlighting = StateField.define<DecorationSet>({
  create: highlight,
  update: (value, tr) => (tr.docChanged ? highlight(tr.state) : value),
  provide: (field) => EditorView.decorations.from(field),
});

type Popup = (Completion & { active: number }) | null;
const setActive = StateEffect.define<number | null>();

/** `label` ist zugleich der Name für Screenreader. */
export function SqlEditor({ label, value, onChange, views, onRun, readOnly = false }: { label: string; value: string; onChange: (sql: string) => void; views: Views; onRun: () => void; readOnly?: boolean }) {
  const t = useT();
  const host = useRef<HTMLDivElement>(null);
  const view = useRef<EditorView | null>(null);
  const accept = useRef<(option: number) => void>(() => undefined);
  const live = useRef({ onChange, onRun, views });
  live.current = { onChange, onRun, views };
  const initial = useRef(value);
  initial.current = value;
  const list = useId();
  const [popup, setPopup] = useState<Popup>(null);
  useEffect(() => {
    const field = StateField.define<Popup>({
      create: () => null,
      update(now, tr) {
        for (const e of tr.effects) if (e.is(setActive)) return e.value === null || !now ? null : { ...now, active: e.value };
        if (tr.docChanged) {
          const typed = tr.isUserEvent("input.type") || tr.isUserEvent("delete");
          const found = typed ? completeSql(tr.state.doc.toString(), tr.state.selection.main.head, live.current.views) : null;
          return found && { ...found, active: 0 };
        }
        return tr.selection ? null : now;
      },
    });
    const move = (step: number) => (v: EditorView) => {
      const now = v.state.field(field);
      if (!now) return false;
      v.dispatch({ effects: setActive.of((now.active + step + now.options.length) % now.options.length) });
      return true;
    };
    const take = (v: EditorView, option?: number) => {
      const now = v.state.field(field);
      if (!now) return false;
      const insert = now.options[option ?? now.active]!;
      v.dispatch({ changes: { from: now.from, to: v.state.selection.main.head, insert }, selection: { anchor: now.from + insert.length }, effects: setActive.of(null), userEvent: "input.complete" });
      return true;
    };
    const editor = new EditorView({
      parent: host.current!,
      state: EditorState.create({ doc: initial.current, extensions: [
        field, highlighting, history(), EditorView.lineWrapping, EditorState.readOnly.of(readOnly),
        Prec.highest(keymap.of([
          { key: "Mod-Enter", run: () => { live.current.onRun(); return true; } },
          { key: "ArrowDown", run: move(1) }, { key: "ArrowUp", run: move(-1) },
          { key: "Enter", run: (v) => take(v) }, { key: "Tab", run: (v) => take(v) },
          { key: "Escape", run: (v) => { if (!v.state.field(field)) return false; v.dispatch({ effects: setActive.of(null) }); return true; } },
        ])),
        keymap.of([...defaultKeymap, ...historyKeymap]),
        EditorView.contentAttributes.compute([field], (state): Record<string, string> => {
          const now = state.field(field);
          return { "aria-label": label, "aria-autocomplete": "list", spellcheck: "false", ...(now ? { "aria-controls": list, "aria-activedescendant": `${list}-${now.active}` } : {}) };
        }),
        EditorView.updateListener.of((u) => {
          if (u.docChanged) live.current.onChange(u.state.doc.toString());
          if (u.state.field(field) !== u.startState.field(field)) setPopup(u.state.field(field));
        }),
        EditorView.domEventHandlers({ blur: (_, v) => { if (v.state.field(field)) v.dispatch({ effects: setActive.of(null) }); return false; } }),
      ] }),
    });
    accept.current = (option) => { take(editor, option); editor.focus(); };
    view.current = editor;
    return () => { editor.destroy(); view.current = null; setPopup(null); };
  }, [label, list, readOnly]);
  // Neue Abfrage von außen (Antwort, Verlauf); eigene Eingaben stehen schon im Editor.
  useEffect(() => {
    const v = view.current;
    if (v && v.state.doc.toString() !== value) v.dispatch({ changes: { from: 0, to: v.state.doc.length, insert: value } });
  }, [value]);
  return <div className="os-ask-editor">
    <div ref={host} data-testid="ask-sql" />
    {popup && <ul role="listbox" id={list} aria-label={t("ask-completions")} className="os-ask-completions">
      {popup.options.map((option, i) => <li key={option} id={`${list}-${i}`} role="option" aria-selected={i === popup.active}
        onMouseDown={(e) => { e.preventDefault(); accept.current(i); }}>{option}</li>)}
    </ul>}
  </div>;
}
