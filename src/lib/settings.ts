import { toast } from "sonner";
import { api, errorMessage } from "./api";
import { useStore } from "./store";
import type { Profile, ProfileOp, RepoSettings, Settings, SettingsScope } from "./types";

export const DEFAULT_REPO_SETTINGS: RepoSettings = {
  commit: { pushAfter: false, skipHooks: false },
  merge: { squash: false },
  predict: { enabled: true },
  template: { apply: true, stripComments: false },
  submodules: { autoUpdate: "default" },
  graph: { hidden: [], solo: [], columnWidths: {} },
  encoding: { defaultEncoding: "utf-8" },
};

const norm = (p: string) => p.replace(/[\\/]+$/, "").replace(/\//g, "\\").toLowerCase();

export function activeProfile(s: Settings | null | undefined): Profile | null {
  if (!s) return null;
  return s.profiles.find((p) => p.id === s.activeProfile) ?? s.profiles[0] ?? null;
}

/** The repository's settings, matched the way the backend matches folders (case and slashes ignored). */
export function repoSettings(s: Settings | null | undefined, repo: string | null | undefined): RepoSettings {
  if (!s || !repo) return DEFAULT_REPO_SETTINGS;
  const key = Object.keys(s.repoSettings).find((k) => norm(k) === norm(repo));
  return key ? s.repoSettings[key] : DEFAULT_REPO_SETTINGS;
}

export const useProfile = () => useStore((st) => activeProfile(st.settings));
export const useRepoSettings = (repo: string | null | undefined) => useStore((st) => repoSettings(st.settings, repo));

/** The object a scope's key paths start from. */
export function scopeRoot(s: Settings, scope: SettingsScope, repo: string | null): unknown {
  if (scope === "app") return s;
  if (scope === "profile") return activeProfile(s);
  return repoSettings(s, repo);
}

export function getPath(obj: unknown, path: string): unknown {
  return path.split(".").reduce<unknown>((o, k) => (o && typeof o === "object" ? (o as Record<string, unknown>)[k] : undefined), obj);
}

/** `{ a: { b: value } }` for `a.b`. */
export function patchFor(path: string, value: unknown): Record<string, unknown> {
  return path
    .split(".")
    .reverse()
    .reduce<unknown>((inner, k) => ({ [k]: inner }), value) as Record<string, unknown>;
}

/** Saves a change to one scope; the backend validates it and the store takes the result. */
export async function patchSettings(scope: SettingsScope, patch: Record<string, unknown>, repo: string | null = null): Promise<boolean> {
  try {
    useStore.getState().setSettings(await api.settingsPatch(scope, patch, repo));
    return true;
  } catch (e) {
    toast.error("The setting was not saved", { description: errorMessage(e) });
    return false;
  }
}

export const setSetting = (scope: SettingsScope, path: string, value: unknown, repo: string | null = null) => patchSettings(scope, patchFor(path, value), repo);

/** A new profile with the settings of the one in use and, optionally, an author identity. Returns its id. */
export async function createProfile(name: string, identity?: { userName: string; userEmail: string; signingKey: string }): Promise<string | null> {
  if (!(await profileOp({ kind: "create", name, copySettings: true }))) return null;
  const profiles = useStore.getState().settings?.profiles ?? [];
  const id = profiles[profiles.length - 1]?.id ?? null;
  if (id && identity) await profileOp({ kind: "update", id, ...identity });
  return id;
}

export async function profileOp(op: ProfileOp): Promise<boolean> {
  try {
    useStore.getState().setSettings(await api.profileOp(op));
    return true;
  } catch (e) {
    toast.error("The profile was not changed", { description: errorMessage(e) });
    return false;
  }
}
