import { create } from "zustand";
import type { AppInfo, CommandRecord, FlowKind, Progress, Settings, UpdateInfo } from "./types";
import type { PrefTab } from "./settings-registry";

export type DiffSource =
  | { kind: "wip"; path: string; oldPath: string | null; staged: boolean; untracked: boolean }
  | { kind: "commit"; sha: string; path: string; oldPath: string | null }
  | { kind: "stash"; sha: string; path: string; oldPath: string | null }
  | { kind: "range"; from: string; to: string; path: string; oldPath: string | null };

export type CenterView =
  | { kind: "graph" }
  | { kind: "diff"; source: DiffSource }
  | { kind: "conflict"; path: string; code: string }
  | { kind: "rebase"; base: string | null }
  | { kind: "compose" }
  | { kind: "predict" }
  | { kind: "history"; path: string }
  | { kind: "blame"; path: string; rev: string | null }
  | { kind: "edit"; path: string };

export interface RepoUi {
  /** "WIP", a commit sha or a stash sha. */
  selected: string;
  selectedKind: "wip" | "commit" | "stash";
  /** A second commit, Ctrl-clicked: the right panel compares the two. */
  compare: string | null;
  center: CenterView;
  graphLimit: number;
  filter: string;
  /** Ask the graph to scroll a row into view. */
  scrollTo: { id: string; nonce: number } | null;
}

export interface RunningOp {
  op: number;
  repo: string;
  label: string;
  progress: Progress | null;
}

export type DialogState =
  | null
  | { kind: "settings"; tab?: PrefTab }
  | { kind: "clone" }
  | { kind: "init" }
  | { kind: "branch"; repo: string; start: string; startLabel: string }
  | { kind: "tag"; repo: string; target: string; targetLabel: string }
  | { kind: "push"; repo: string; branch: string | null }
  | { kind: "reset"; repo: string; target: string; targetLabel: string }
  | { kind: "stash"; repo: string }
  | { kind: "worktrees"; repo: string }
  | { kind: "patch"; repo: string; mode: "export" | "apply"; sha?: string }
  | { kind: "remotes"; repo: string }
  | { kind: "identity"; repo: string }
  | { kind: "gitflow"; repo: string }
  | { kind: "gitflow-start"; repo: string; flow: FlowKind }
  | { kind: "gitflow-finish"; repo: string; flow: FlowKind; name: string }
  | { kind: "lfs"; repo: string }
  | { kind: "submodule-add"; repo: string }
  | { kind: "sparse"; repo: string }
  | { kind: "pull-request"; repo: string; head?: PrHead }
  | { kind: "agent-answer"; title: string; text: string }
  | { kind: "update" };

/** A local branch (pushed first when needed) or a branch already on the service. */
export type PrHead = { local: string } | { remote: string };

export type Home = "start" | "workspaces" | "launchpad";

/** Unsaved text of an Edit here view or a hand-edited conflict output. It outlives the view, so a tab switch keeps it. */
export interface Draft {
  view: "edit" | "conflict";
  path: string;
  text: string;
  /** The file's text when the edit started (Edit here only). */
  saved: string;
}

const holdsDraft = (center: CenterView, d: Draft) => center.kind === d.view && center.path === d.path;

let askLeave: (d: Draft) => Promise<boolean> = async () => true;
/** The confirm dialog lives with the dialog bus, which imports this store. */
export const setLeavePrompt = (ask: (d: Draft) => Promise<boolean>) => {
  askLeave = ask;
};

const defaultUi = (limit: number): RepoUi => ({ selected: "WIP", selectedKind: "wip", compare: null, center: { kind: "graph" }, graphLimit: limit, filter: "", scrollTo: null });

interface Store {
  settings: Settings | null;
  appInfo: AppInfo | null;
  tabs: string[];
  active: string | null;
  home: Home;
  ui: Record<string, RepoUi>;
  ops: RunningOp[];
  oplog: CommandRecord[];
  oplogOpen: boolean;
  /** Repositories whose in-app terminal panel is showing. */
  terminals: Record<string, boolean>;
  /** Commit messages offered from outside (`berserk propose-commit`), by repository, until used or dismissed. */
  proposals: Record<string, string>;
  setProposal: (key: string, message: string | null) => void;
  /** A newer release, once a check found one. */
  update: UpdateInfo | null;
  setUpdate: (u: UpdateInfo | null) => void;
  paletteOpen: boolean;
  dialog: DialogState;
  /** By repository: unsaved edits in its center view. */
  drafts: Record<string, Draft>;
  setDraft: (key: string, d: Draft | null) => void;
  setSettings: (s: Settings) => void;
  toggleTerminal: (key: string) => void;
  setAppInfo: (a: AppInfo) => void;
  openTab: (key: string) => void;
  closeTab: (key: string) => void;
  setActive: (key: string | null) => void;
  setHome: (h: Home) => void;
  updateUi: (key: string, patch: Partial<RepoUi>) => void;
  select: (key: string, id: string, kind: RepoUi["selectedKind"]) => void;
  setCompare: (key: string, sha: string | null) => void;
  jumpTo: (key: string, id: string, kind: RepoUi["selectedKind"]) => void;
  setCenter: (key: string, center: CenterView) => void;
  opStarted: (op: RunningOp) => void;
  opProgress: (op: number, p: Progress) => void;
  opFinished: (op: number) => void;
  pushLog: (r: CommandRecord) => void;
  setOplog: (r: CommandRecord[]) => void;
  setOplogOpen: (v: boolean) => void;
  setPaletteOpen: (v: boolean) => void;
  setDialog: (d: DialogState) => void;
}

export const useStore = create<Store>((set, get) => ({
  settings: null,
  appInfo: null,
  tabs: [],
  active: null,
  home: "start",
  ui: {},
  ops: [],
  oplog: [],
  oplogOpen: false,
  terminals: {},
  proposals: {},
  update: null,
  setUpdate: (update) => set({ update }),
  setProposal: (key, message) =>
    set((s) => {
      const proposals = { ...s.proposals };
      if (message) proposals[key] = message;
      else delete proposals[key];
      return { proposals };
    }),
  paletteOpen: false,
  dialog: null,
  drafts: {},
  setDraft: (key, d) =>
    set((s) => {
      if (!d && !s.drafts[key]) return {};
      const drafts = { ...s.drafts };
      if (d) drafts[key] = d;
      else delete drafts[key];
      return { drafts };
    }),
  setSettings: (settings) => set({ settings }),
  toggleTerminal: (key) => set((s) => ({ terminals: { ...s.terminals, [key]: !s.terminals[key] } })),
  setAppInfo: (appInfo) => set({ appInfo }),
  openTab: (key) =>
    set((s) => ({
      tabs: s.tabs.includes(key) ? s.tabs : [...s.tabs, key],
      active: key,
      ui: s.ui[key] ? s.ui : { ...s.ui, [key]: defaultUi(s.settings?.graphLimit ?? 4000) },
    })),
  closeTab: (key) =>
    set((s) => {
      const tabs = s.tabs.filter((t) => t !== key);
      const idx = s.tabs.indexOf(key);
      const active = s.active === key ? (tabs[Math.max(0, idx - 1)] ?? null) : s.active;
      return { tabs, active };
    }),
  setActive: (active) => set({ active }),
  setHome: (home) => set({ home }),
  updateUi: (key, patch) => set((s) => ({ ui: { ...s.ui, [key]: { ...(s.ui[key] ?? defaultUi(get().settings?.graphLimit ?? 4000)), ...patch } } })),
  select: (key, id, kind) => get().updateUi(key, { selected: id, selectedKind: kind, compare: null }),
  setCompare: (key, compare) => get().updateUi(key, { compare }),
  jumpTo: (key, id, kind) =>
    whenLeft(key, { kind: "graph" }, () => {
      const ui = get().ui[key];
      get().updateUi(key, { selected: id, selectedKind: kind, compare: null, center: { kind: "graph" }, scrollTo: { id, nonce: (ui?.scrollTo?.nonce ?? 0) + 1 } });
    }),
  setCenter: (key, center) => whenLeft(key, center, () => get().updateUi(key, { center })),
  opStarted: (op) => set((s) => ({ ops: [...s.ops.filter((o) => o.op !== op.op), op] })),
  opProgress: (op, progress) => set((s) => ({ ops: s.ops.map((o) => (o.op === op ? { ...o, progress } : o)) })),
  opFinished: (op) => set((s) => ({ ops: s.ops.filter((o) => o.op !== op) })),
  pushLog: (r) => set((s) => ({ oplog: s.oplog.length > 1999 ? [...s.oplog.slice(-1500), r] : [...s.oplog, r] })),
  setOplog: (oplog) => set({ oplog }),
  setOplogOpen: (oplogOpen) => set({ oplogOpen }),
  setPaletteOpen: (paletteOpen) => set({ paletteOpen }),
  setDialog: (dialog) => set({ dialog }),
}));

/** Forgets the repository's draft when it belongs to that view and file. */
export function dropDraft(key: string, view: Draft["view"], path: string) {
  const d = useStore.getState().drafts[key];
  if (d?.view === view && d.path === path) useStore.getState().setDraft(key, null);
}

/** True when the repository has no unsaved edits, or the user chose to drop them. */
export async function leaveDraft(key: string): Promise<boolean> {
  const d = useStore.getState().drafts[key];
  if (!d) return true;
  if (!(await askLeave(d))) return false;
  useStore.getState().setDraft(key, null);
  return true;
}

/** Runs `go` now, or once the user agrees to drop the unsaved edits that moving to `next` would close. */
function whenLeft(key: string, next: CenterView, go: () => void) {
  const d = useStore.getState().drafts[key];
  const now = useStore.getState().ui[key]?.center;
  if (!d || holdsDraft(next, d) || (now && !holdsDraft(now, d))) return go();
  void leaveDraft(key).then((ok) => ok && go());
}

export const useUi = (key: string): RepoUi => useStore((s) => s.ui[key]) ?? defaultUi(4000);
