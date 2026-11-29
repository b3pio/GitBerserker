import { create } from "zustand";
import { api } from "./api";
import type { ResolvedTheme, ThemeScheme } from "./types";

export const DEFAULT_THEME = "berserker-dark";

type Applied = Pick<ResolvedTheme, "id" | "name" | "scheme" | "vars">;

const CACHE_KEY = "gb.theme";

/** The theme that is on screen; CodeMirror and the toaster follow its scheme. */
export const useActiveTheme = create<{ id: string; scheme: ThemeScheme }>(() => ({ id: DEFAULT_THEME, scheme: "dark" }));

let applied: string[] = [];

export function applyTheme(t: Applied) {
  const root = document.documentElement;
  for (const k of applied) if (!(k in t.vars)) root.style.removeProperty(k);
  for (const [k, v] of Object.entries(t.vars)) root.style.setProperty(k, v);
  applied = Object.keys(t.vars);
  root.classList.toggle("dark", t.scheme === "dark");
  root.style.colorScheme = t.scheme;
  useActiveTheme.setState({ id: t.id, scheme: t.scheme });
  try {
    localStorage.setItem(CACHE_KEY, JSON.stringify({ id: t.id, name: t.name, scheme: t.scheme, vars: t.vars }));
  } catch {
    // storage can be unavailable; the theme is re-resolved at startup anyway
  }
}

/** Paints the last theme before React mounts so a light theme does not flash dark. */
export function applyCachedTheme() {
  try {
    const t = JSON.parse(localStorage.getItem(CACHE_KEY) ?? "null") as Applied | null;
    if (t && typeof t.vars === "object" && (t.scheme === "dark" || t.scheme === "light")) applyTheme(t);
  } catch {
    // nothing cached yet
  }
}

export async function loadTheme(id: string): Promise<ResolvedTheme> {
  const t = await api.themeResolve(id);
  applyTheme(t);
  return t;
}
