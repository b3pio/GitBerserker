import { useEffect, useRef } from "react";
import { Compartment, EditorState, type Extension } from "@codemirror/state";
import { EditorView, keymap, lineNumbers, highlightActiveLine, highlightActiveLineGutter, drawSelection } from "@codemirror/view";
import { defaultKeymap, history, historyKeymap, indentWithTab } from "@codemirror/commands";
import { indentUnit, syntaxHighlighting } from "@codemirror/language";
import { classHighlighter } from "@lezer/highlight";
import { useActiveTheme } from "@/lib/theme";
import { languageFor } from "@/lib/highlight";
import { useProfile } from "@/lib/settings";

const makeTheme = (dark: boolean) =>
  EditorView.theme(
    {
      "&": { backgroundColor: "var(--app-bg)", color: "var(--text)", height: "100%" },
      ".cm-gutters": { backgroundColor: "var(--app-bg)", color: "var(--text-faint)", border: "none" },
      ".cm-activeLine": { backgroundColor: "var(--row-hover)" },
      ".cm-activeLineGutter": { backgroundColor: "transparent", color: "var(--accent)" },
      ".cm-cursor": { borderLeftColor: "var(--accent)" },
      "&.cm-focused .cm-selectionBackground, .cm-selectionBackground": { backgroundColor: "var(--row-selected) !important" },
    },
    { dark },
  );

const themes = { dark: makeTheme(true), light: makeTheme(false) };

interface Prefs {
  fontFamily: string;
  fontSize: number;
  tabSize: number;
  syntaxHighlighting: boolean;
  showLineNumbers: boolean;
  wordWrap: boolean;
}

const DEFAULT_PREFS: Prefs = { fontFamily: "", fontSize: 12, tabSize: 4, syntaxHighlighting: true, showLineNumbers: true, wordWrap: false };

function prefExtensions(p: Prefs): Extension {
  const row = Math.max(18, Math.round(p.fontSize * 1.66));
  return [
    p.showLineNumbers ? [lineNumbers(), highlightActiveLineGutter()] : [],
    p.wordWrap ? EditorView.lineWrapping : [],
    EditorState.tabSize.of(p.tabSize),
    indentUnit.of(" ".repeat(p.tabSize)),
    EditorView.theme({
      ".cm-scroller": { lineHeight: `${row}px`, fontSize: `${p.fontSize}px`, fontFamily: p.fontFamily ? `"${p.fontFamily}", var(--font-mono)` : "var(--font-mono)" },
    }),
  ];
}

/**
 * Uncontrolled editor: `value` replaces the document only when `version` changes. Follows the profile's
 * Editor preferences; `path` picks the language, `onSave` gets Ctrl+S.
 */
export function CodeEditor({ value, version, onChange, path, onSave, readOnly }: { value: string; version: number; onChange: (v: string) => void; path?: string; onSave?: () => void; readOnly?: boolean }) {
  const host = useRef<HTMLDivElement>(null);
  const view = useRef<EditorView | null>(null);
  const onChangeRef = useRef(onChange);
  onChangeRef.current = onChange;
  const onSaveRef = useRef(onSave);
  onSaveRef.current = onSave;
  const applying = useRef(false);
  const scheme = useActiveTheme((s) => s.scheme);
  const prefs = useProfile()?.editor ?? DEFAULT_PREFS;
  const slots = useRef({ theme: new Compartment(), prefs: new Compartment(), lang: new Compartment(), ro: new Compartment() });

  useEffect(() => {
    const s = slots.current;
    const v = new EditorView({
      parent: host.current!,
      state: EditorState.create({
        doc: value,
        extensions: [
          highlightActiveLine(),
          drawSelection(),
          history(),
          keymap.of([{ key: "Mod-s", preventDefault: true, run: () => (onSaveRef.current?.(), true) }, indentWithTab, ...defaultKeymap, ...historyKeymap]),
          s.theme.of(themes[useActiveTheme.getState().scheme]),
          s.prefs.of(prefExtensions(prefs)),
          s.lang.of([]),
          s.ro.of(EditorState.readOnly.of(!!readOnly)),
          EditorView.updateListener.of((u) => {
            if (u.docChanged && !applying.current) onChangeRef.current(u.state.doc.toString());
          }),
        ],
      }),
    });
    view.current = v;
    return () => v.destroy();
  }, []);

  useEffect(() => {
    view.current?.dispatch({ effects: slots.current.theme.reconfigure(themes[scheme]) });
  }, [scheme]);

  useEffect(() => {
    view.current?.dispatch({ effects: slots.current.prefs.reconfigure(prefExtensions(prefs)) });
  }, [prefs.fontFamily, prefs.fontSize, prefs.tabSize, prefs.showLineNumbers, prefs.wordWrap]);

  useEffect(() => {
    view.current?.dispatch({ effects: slots.current.ro.reconfigure(EditorState.readOnly.of(!!readOnly)) });
  }, [readOnly]);

  useEffect(() => {
    let live = true;
    if (!path || !prefs.syntaxHighlighting) {
      view.current?.dispatch({ effects: slots.current.lang.reconfigure([]) });
      return;
    }
    languageFor(path).then((lang) => {
      if (live && lang) view.current?.dispatch({ effects: slots.current.lang.reconfigure([lang, syntaxHighlighting(classHighlighter)]) });
    });
    return () => {
      live = false;
    };
  }, [path, prefs.syntaxHighlighting]);

  useEffect(() => {
    const v = view.current;
    if (!v) return;
    if (v.state.doc.toString() === value) return;
    applying.current = true;
    v.dispatch({ changes: { from: 0, to: v.state.doc.length, insert: value } });
    applying.current = false;
  }, [version]);

  return <div ref={host} className="h-full min-h-0" />;
}
