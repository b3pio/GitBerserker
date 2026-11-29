import { useStore } from "./store";
import { activateTab, closeTab, fetchAll, openRepo, pull, push, redo, refresh, stashQuick, undo, popStash, newBranch } from "./repo-actions";
import { setSetting } from "./settings";

export interface KeyAction {
  id: string;
  label: string;
  group: string;
  keys: string;
  /** Runs while a text field or editor has focus (otherwise their own keys win). */
  whileTyping?: boolean;
  needsRepo?: boolean;
  run: (repo: string | null) => void;
}

const zoomBy = (delta: number | null) => {
  const z = useStore.getState().settings?.ui.zoom ?? 1;
  const next = delta === null ? 1 : Math.min(2, Math.max(0.5, Math.round((z + delta) * 20) / 20));
  if (next !== z) void setSetting("app", "ui.zoom", next);
};

const cycleTab = (back: boolean) => {
  const s = useStore.getState();
  if (s.tabs.length < 2 || !s.active) return;
  const i = s.tabs.indexOf(s.active);
  activateTab(s.tabs[(i + (back ? s.tabs.length - 1 : 1)) % s.tabs.length]);
};

export const ACTIONS: KeyAction[] = [
  { id: "palette", label: "Command palette", group: "General", keys: "Ctrl+K", whileTyping: true, run: () => useStore.getState().setPaletteOpen(!useStore.getState().paletteOpen) },
  { id: "preferences", label: "Preferences", group: "General", keys: "Ctrl+,", whileTyping: true, run: () => useStore.getState().setDialog({ kind: "settings" }) },
  { id: "openRepo", label: "Open a repository", group: "General", keys: "Ctrl+O", whileTyping: true, run: () => openRepo() },
  { id: "nextTab", label: "Next tab", group: "General", keys: "Ctrl+Tab", whileTyping: true, run: () => cycleTab(false) },
  { id: "prevTab", label: "Previous tab", group: "General", keys: "Ctrl+Shift+Tab", whileTyping: true, run: () => cycleTab(true) },
  { id: "closeTab", label: "Close tab", group: "General", keys: "Ctrl+W", whileTyping: true, needsRepo: true, run: (r) => r && closeTab(r) },
  { id: "zoomIn", label: "Zoom in", group: "View", keys: "Ctrl+=", whileTyping: true, run: () => zoomBy(0.1) },
  { id: "zoomOut", label: "Zoom out", group: "View", keys: "Ctrl+-", whileTyping: true, run: () => zoomBy(-0.1) },
  { id: "zoomReset", label: "Reset zoom", group: "View", keys: "Ctrl+0", whileTyping: true, run: () => zoomBy(null) },
  { id: "terminal", label: "Show or hide the terminal", group: "View", keys: "Ctrl+`", whileTyping: true, needsRepo: true, run: (r) => r && useStore.getState().toggleTerminal(r) },
  { id: "commandLog", label: "Show or hide the command log", group: "View", keys: "Ctrl+Shift+L", whileTyping: true, run: () => useStore.getState().setOplogOpen(!useStore.getState().oplogOpen) },
  { id: "refresh", label: "Refresh", group: "Repository", keys: "F5", whileTyping: true, needsRepo: true, run: (r) => r && refresh(r) },
  { id: "fetch", label: "Fetch all remotes", group: "Repository", keys: "Ctrl+Shift+F", whileTyping: true, needsRepo: true, run: (r) => r && fetchAll(r) },
  { id: "pull", label: "Pull", group: "Repository", keys: "Ctrl+Shift+ArrowDown", needsRepo: true, run: (r) => r && pull(r) },
  { id: "push", label: "Push", group: "Repository", keys: "Ctrl+Shift+ArrowUp", needsRepo: true, run: (r) => r && push(r) },
  { id: "branch", label: "New branch", group: "Repository", keys: "Ctrl+B", needsRepo: true, run: (r) => r && newBranch(r) },
  { id: "stash", label: "Stash everything", group: "Repository", keys: "Ctrl+Shift+S", needsRepo: true, run: (r) => r && stashQuick(r) },
  { id: "pop", label: "Pop the newest stash", group: "Repository", keys: "Ctrl+Shift+O", needsRepo: true, run: (r) => r && popStash(r) },
  { id: "undo", label: "Undo", group: "Repository", keys: "Ctrl+Z", needsRepo: true, run: (r) => r && undo(r) },
  { id: "redo", label: "Redo", group: "Repository", keys: "Ctrl+Y", needsRepo: true, run: (r) => r && redo(r) },
  { id: "redoAlt", label: "Redo (second key)", group: "Repository", keys: "Ctrl+Shift+Z", needsRepo: true, run: (r) => r && redo(r) },
];

const MODS = ["Ctrl", "Alt", "Shift"] as const;

/** The binding string for a key event, or null for a lone modifier. */
export function comboFor(e: KeyboardEvent): string | null {
  if (["Control", "Shift", "Alt", "Meta", "AltGraph"].includes(e.key)) return null;
  const named: Record<string, string> = { " ": "Space", Esc: "Escape", "+": "=" };
  let key = named[e.key] ?? e.key;
  if (key.length === 1) key = key.toUpperCase();
  // Shift that only produced the symbol (Shift+= gives +) is part of the key, not a modifier.
  const symbol = key.length === 1 && !/[A-Z0-9]/.test(key);
  const parts: string[] = [];
  if (e.ctrlKey || e.metaKey) parts.push("Ctrl");
  if (e.altKey) parts.push("Alt");
  if (e.shiftKey && !symbol) parts.push("Shift");
  return [...parts, key].join("+");
}

export const normalizeCombo = (s: string) =>
  s
    .split("+")
    .map((p) => p.trim())
    .filter(Boolean)
    .sort((a, b) => {
      const ia = MODS.indexOf(a as (typeof MODS)[number]);
      const ib = MODS.indexOf(b as (typeof MODS)[number]);
      return (ia < 0 ? 9 : ia) - (ib < 0 ? 9 : ib);
    })
    .map((p) => (p.length === 1 ? p.toUpperCase() : p))
    .join("+");

/** Each action's binding after the user's overrides; an empty string means no key. */
export function bindings(overrides: Record<string, string> | undefined): Map<string, string> {
  return new Map(ACTIONS.map((a) => [a.id, normalizeCombo(overrides?.[a.id] ?? a.keys)]));
}

/** Actions that share a key with another, by id. */
export function conflicts(b: Map<string, string>): Set<string> {
  const seen = new Map<string, string[]>();
  for (const [id, k] of b) if (k) seen.set(k, [...(seen.get(k) ?? []), id]);
  return new Set([...seen.values()].filter((ids) => ids.length > 1).flat());
}

/** Ctrl+Shift+ArrowUp as people read it. */
export const prettyCombo = (s: string) => s.replace(/ArrowUp/g, "↑").replace(/ArrowDown/g, "↓").replace(/ArrowLeft/g, "←").replace(/ArrowRight/g, "→").replace(/\+/g, " + ");
