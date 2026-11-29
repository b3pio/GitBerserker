import { QueryClient, useQuery, keepPreviousData } from "@tanstack/react-query";
import { listen } from "@tauri-apps/api/event";
import { api } from "./api";
import { useStore } from "./store";
import { repoSettings } from "./settings";
import type { CommandRecord, OpenRequest, Progress, Settings, Status } from "./types";
import { handleOpenRequest } from "./bridge";

export const qc = new QueryClient({
  defaultOptions: { queries: { staleTime: 4000, refetchOnWindowFocus: false, retry: false } },
});

export type Part = "status" | "refs" | "graph" | "undo" | "commit" | "diff" | "conflict" | "identity" | "predict" | "gitflow" | "lfs" | "submodules" | "sparse";

export function invalidate(repo: string, parts?: Part[]) {
  return qc.invalidateQueries({
    predicate: (q) => q.queryKey[1] === repo && (!parts || parts.includes(q.queryKey[0] as Part)),
  });
}

export const isClean = (s: Status | undefined) =>
  !s || (s.staged.length === 0 && s.unstaged.length === 0 && s.untracked.length === 0 && s.conflicted.length === 0);

export const useStatus = (repo: string) => useQuery({ queryKey: ["status", repo], queryFn: () => api.status(repo) });
export const useRefs = (repo: string) => useQuery({ queryKey: ["refs", repo], queryFn: () => api.refs(repo) });
export const useUndo = (repo: string) => useQuery({ queryKey: ["undo", repo], queryFn: () => api.undoState(repo) });
export const useIdentity = (repo: string) => useQuery({ queryKey: ["identity", repo], queryFn: () => api.identity(repo) });
export const useGitflow = (repo: string) => useQuery({ queryKey: ["gitflow", repo], queryFn: () => api.gitflowStatus(repo) });
export const useLfsInfo = (repo: string) => useQuery({ queryKey: ["lfs", repo, "info"], queryFn: () => api.lfsInfo(repo) });
export const useLfsPatterns = (repo: string, enabled = true) => useQuery({ queryKey: ["lfs", repo, "patterns"], queryFn: () => api.lfsPatterns(repo), enabled });
export const useLfsFiles = (repo: string, enabled = true) => useQuery({ queryKey: ["lfs", repo, "files"], queryFn: () => api.lfsFiles(repo), enabled });
/** Asks the lock server, so it never refetches by itself: call `refetch()` when the user asks. */
export const useLfsLocks = (repo: string) => useQuery({ queryKey: ["lfs-locks", repo], queryFn: () => api.lfsLocks(repo), enabled: false });
export const useSubmodules = (repo: string) => useQuery({ queryKey: ["submodules", repo], queryFn: () => api.submodulesList(repo) });
export const useSparse = (repo: string) => useQuery({ queryKey: ["sparse", repo], queryFn: () => api.sparseStatus(repo) });

/** "Show all commits" loads the whole history; no repository comes near this. */
export const ALL_COMMITS = 50_000_000;

export function useGraph(repo: string, limit: number, wip: boolean) {
  const s = useStore((st) => st.settings);
  const filters = repoSettings(s, repo).graph;
  const opts = {
    limit: s?.graph.showAll ? ALL_COMMITS : limit,
    wip,
    remotes: s?.showRemoteBranches ?? true,
    tags: s?.showTags ?? true,
    stashes: s?.showStashes ?? true,
    hidden: filters.hidden,
    solo: filters.solo,
  };
  return useQuery({
    queryKey: ["graph", repo, opts],
    queryFn: () => api.graph(repo, opts),
    placeholderData: keepPreviousData,
  });
}

export const useCommitDetail = (repo: string, sha: string | null) =>
  useQuery({ queryKey: ["commit", repo, "detail", sha], queryFn: () => api.commitDetail(repo, sha!), enabled: !!sha, staleTime: Infinity });

export const useCommitFiles = (repo: string, sha: string | null) =>
  useQuery({ queryKey: ["commit", repo, "files", sha], queryFn: () => api.commitFiles(repo, sha!), enabled: !!sha, staleTime: Infinity });

let wired = false;

/** Subscribes once to backend events. */
export async function wireEvents() {
  if (wired) return;
  wired = true;
  const st = useStore.getState;
  await listen<{ repo: string; worktree: boolean; index: boolean; refs: boolean }>("repo-changed", (e) => {
    const { repo, worktree, index, refs } = e.payload;
    const parts: Part[] = [];
    if (worktree || index) parts.push("status", "diff", "conflict", "lfs");
    if (refs) parts.push("refs", "graph", "undo", "status", "predict", "gitflow", "lfs", "submodules", "sparse");
    if (index) parts.push("undo");
    invalidate(repo, parts);
  });
  await listen<CommandRecord>("oplog", (e) => st().pushLog(e.payload));
  await listen<Settings>("settings-changed", (e) => st().setSettings(e.payload));
  await listen<{ op: number; repo: string; label: string }>("op-started", (e) => st().opStarted({ ...e.payload, progress: null }));
  await listen<{ op: number; repo: string; progress: Progress }>("op-progress", (e) => st().opProgress(e.payload.op, e.payload.progress));
  await listen<{ op: number; repo: string; ok: boolean }>("op-finished", (e) => {
    st().opFinished(e.payload.op);
    if (e.payload.repo) invalidate(e.payload.repo);
  });
  await listen<{ repo: string }>("auto-fetched", (e) => invalidate(e.payload.repo, ["refs", "graph", "status", "predict", "gitflow"]));
  await listen<OpenRequest>("open-request", (e) => void handleOpenRequest(e.payload));
  window.addEventListener("focus", () => {
    const active = st().active;
    if (active) invalidate(active, ["status", "refs"]);
  });
}
