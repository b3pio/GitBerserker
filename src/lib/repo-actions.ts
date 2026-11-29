import { open } from "@tauri-apps/plugin-dialog";
import { toast } from "sonner";
import { api, errorMessage } from "./api";
import { confirmAction, promptText, run } from "./actions";
import { invalidate, qc } from "./queries";
import { leaveDraft, useStore, type DiffSource } from "./store";
import type { CompareSide, RefsPayload, Status } from "./types";
import { short } from "./format";
import { activeProfile, repoSettings, setSetting } from "./settings";

const st = useStore.getState;

export const openInEditor = (repo: string, path?: string) => api.openInEditor(repo, path).catch((e) => toast.error("Could not open the editor", { description: errorMessage(e) }));
/** Shows a folder, or a repository path inside it, in the file manager. */
export const revealPath = (dir: string, rel?: string) => api.revealPath(dir, rel).catch((e) => toast.error("Could not show it in the file manager", { description: errorMessage(e) }));
export const openTerminal =(dir: string) => api.openTerminal(dir).catch((e) => toast.error("Could not open a terminal", { description: errorMessage(e) }));

function compareSides(source: DiffSource): [CompareSide, CompareSide] {
  const rev = (r: string): CompareSide => ({ kind: "rev", rev: r });
  switch (source.kind) {
    case "wip":
      if (source.untracked) return [{ kind: "empty" }, { kind: "worktree" }];
      return source.staged ? [rev("HEAD"), { kind: "index" }] : [{ kind: "index" }, { kind: "worktree" }];
    case "commit":
    case "stash":
      return [rev(`${source.sha}^`), rev(source.sha)];
    case "range":
      return [rev(source.from), rev(source.to)];
  }
}

export const openDiffTool = (repo: string, source: DiffSource) => {
  const [left, right] = compareSides(source);
  return api.externalDiff(repo, source.path, source.oldPath, left, right).catch((e) => toast.error("Could not open the diff tool", { description: errorMessage(e) }));
};

/** Waits for the merge tool to close; true when the file came back resolved and staged. */
export async function openMergeTool(repo: string, path: string): Promise<boolean> {
  const waiting = toast.loading(`Waiting for the merge tool to close ${path}…`);
  try {
    const outcome = await api.externalMerge(repo, path);
    if (outcome.resolved) toast.success(outcome.message, { id: waiting });
    else toast.warning(outcome.message, { id: waiting, description: "Resolve it in the tool again, or here." });
    return outcome.resolved;
  } catch (e) {
    toast.error("Could not open the merge tool", { id: waiting, description: errorMessage(e) });
    return false;
  } finally {
    await invalidate(repo);
  }
}

export const parentFolder =(p: string) => p.replace(/[\\/]+$/, "").replace(/[\\/][^\\/]*$/, "");

export async function openRepo(path?: string) {
  const last = activeProfile(st().settings)?.repoInit.lastOpenPath || undefined;
  const dir = path ?? ((await open({ directory: true, multiple: false, title: "Open a repository", defaultPath: last })) as string | null);
  if (!dir) return;
  try {
    const opened = await api.repoOpen(dir);
    st().openTab(opened.key);
    await api.setActiveTab(opened.key);
    if (!path) await setSetting("profile", "repoInit.lastOpenPath", parentFolder(dir));
  } catch (e) {
    toast.error("Could not open repository", { description: errorMessage(e) });
  }
}

export async function closeTab(key: string) {
  if (!(await leaveDraft(key))) return;
  await api.repoClose(key).catch(() => {});
  st().closeTab(key);
  qc.removeQueries({ predicate: (q) => q.queryKey[1] === key });
  await api.setActiveTab(useStore.getState().active);
}

export async function activateTab(key: string | null) {
  st().setActive(key);
  await api.setActiveTab(key).catch(() => {});
}

function cachedStatus(repo: string) {
  return qc.getQueryData<Status>(["status", repo]);
}

function cachedRefs(repo: string) {
  return qc.getQueryData<RefsPayload>(["refs", repo]);
}

export async function fetchAll(repo: string) {
  const prune = st().settings?.fetchPrune ?? true;
  await run(repo, "Fetch", () => api.fetch(repo, { all: true, prune }, "Fetch all remotes"), { success: "Fetched" });
}

export async function pull(repo: string, mode = st().settings?.pullMode ?? "ffOnly") {
  if (mode === "fetch") return fetchAll(repo);
  await run(repo, "Pull", () => api.pull(repo, mode, true, "Pull"), {
    success: (r) => ((r as { outcome?: { message: string } })?.outcome?.message ?? "Pulled"),
  });
}

/** After a checkout or merge: brings submodules to the commits the new HEAD records, when the settings ask for it. */
async function followSubmodules(repo: string) {
  const s = st().settings;
  const here = repoSettings(s, repo).submodules.autoUpdate;
  const on = here === "on" || (here === "default" && !!activeProfile(s)?.submodules.autoUpdate);
  if (!on || !qc.getQueryData<unknown[]>(["submodules", repo])?.length) return;
  await run(repo, "Update submodules", () => api.submoduleUpdate(repo, [], { init: true, recursive: true, remote: false }), { quiet: true });
}

export async function push(repo: string, force = false) {
  const refs = cachedRefs(repo) ?? (await api.refs(repo));
  const head = refs.head;
  if (!head.branch) {
    toast.error("Push needs a checked-out branch");
    return;
  }
  const local = refs.refs.find((r) => r.kind === "local" && r.short === head.branch);
  if (!local?.upstream) {
    st().setDialog({ kind: "push", repo, branch: head.branch });
    return;
  }
  const [remote, ...rest] = local.upstream.split("/");
  const target = rest.join("/");
  if (force) {
    const c = await confirmAction({
      title: `Force push ${head.branch}?`,
      body: `Replaces ${local.upstream} with your local branch (with lease: refused if someone else pushed since your last fetch).`,
      confirm: "Force push",
      destructive: true,
    });
    if (!c.ok) return;
  }
  await run(repo, "Push", () => api.push(repo, { remote, source: head.branch!, target, forceWithLease: force }, `Push ${head.branch}`), {
    success: `Pushed ${head.branch} to ${local.upstream}`,
  });
}

export async function undo(repo: string) {
  const s = await api.undoState(repo);
  if (!s.undoId) {
    toast.info("Nothing to undo");
    return;
  }
  await run(repo, "Undo", () => api.undo(repo, s.undoId!), { success: `Undid: ${s.undo}` });
}

export async function redo(repo: string) {
  const s = await api.undoState(repo);
  if (!s.redoId) {
    toast.info("Nothing to redo");
    return;
  }
  await run(repo, "Redo", () => api.undo(repo, s.redoId!), { success: `Redid: ${s.redo}` });
}

export async function stashQuick(repo: string) {
  const status = cachedStatus(repo);
  if (status && status.staged.length + status.unstaged.length + status.untracked.length === 0) {
    toast.info("Nothing to stash");
    return;
  }
  await run(repo, "Stash", () => api.stashPush(repo, { includeUntracked: true }), { success: "Stashed your changes" });
}

export async function popStash(repo: string) {
  const refs = cachedRefs(repo) ?? (await api.refs(repo));
  const top = refs.stashes[0];
  if (!top) {
    toast.info("No stashes");
    return;
  }
  await run(repo, "Pop stash", () => api.stashApply(repo, top.name, true), { success: `Popped ${top.message}` });
}

export async function newBranch(repo: string, start = "HEAD", startLabel = "HEAD") {
  st().setDialog({ kind: "branch", repo, start, startLabel });
}

export async function checkoutBranch(repo: string, name: string, remote = false) {
  const status = cachedStatus(repo);
  const dirty = status && status.staged.length + status.unstaged.length > 0;
  const target = remote ? ({ kind: "remote", name } as const) : ({ kind: "branch", name } as const);
  const ok = await run(repo, "Checkout", () => api.checkout(repo, target), { success: dirty ? `Checked out ${name}; your changes came along` : null });
  if (ok !== undefined) await followSubmodules(repo);
  return ok !== undefined;
}

export async function deleteBranch(repo: string, name: string) {
  const c = await confirmAction({
    title: `Delete branch ${name}?`,
    body: "Undo brings it back.",
    confirm: "Delete",
    destructive: true,
    checkbox: "Delete even if it is not merged",
  });
  if (!c.ok) return;
  await run(repo, "Delete branch", () => api.deleteBranch(repo, name, c.checked), { success: `Deleted ${name}` });
}

export async function renameBranch(repo: string, name: string) {
  const next = await promptText({ title: `Rename ${name}`, label: "New name", initial: name, confirm: "Rename" });
  if (!next || next === name) return;
  await run(repo, "Rename branch", () => api.renameBranch(repo, name, next), { success: `Renamed to ${next}` });
}

export async function mergeInto(repo: string, target: string, current: string | null) {
  if (repoSettings(useStore.getState().settings, repo).merge.squash) {
    await run(repo, "Squash merge", () => api.merge(repo, target, "squash"), { success: `Staged the changes of ${target} as one; commit them to finish` });
    return;
  }
  const r = await run(repo, "Merge", () => api.merge(repo, target, "auto"), { success: (r) => (r as { message: string })?.message ?? `Merged ${target} into ${current ?? "HEAD"}` });
  if (r && !r.conflicts) await followSubmodules(repo);
}

export async function rebaseOnto(repo: string, onto: string, current: string | null) {
  const c = await confirmAction({
    title: `Rebase ${current ?? "HEAD"} onto ${onto}?`,
    body: "Your commits are replayed on top of it. Undo restores the branch.",
    confirm: "Rebase",
  });
  if (!c.ok) return;
  await run(repo, "Rebase", () => api.rebase(repo, onto, true), { success: `Rebased onto ${onto}` });
}

export async function discardAll(repo: string) {
  const c = await confirmAction({
    title: "Discard all changes?",
    body: "Staged and unstaged changes and untracked files are removed. Undo can bring them back.",
    confirm: "Discard all",
    destructive: true,
  });
  if (!c.ok) return;
  const kept = await run(repo, "Discard", () => api.discardAll(repo), { success: (r) => ((r as string[]).length ? null : "Discarded all changes") });
  if (kept?.length) {
    toast.warning("Discarded all changes, except folders that hold another repository", {
      description: `Kept: ${kept.join(", ")}. Undo could not bring them back, so delete them outside the app if you mean to.`,
      duration: 9000,
    });
  }
}

export async function cherryPick(repo: string, sha: string) {
  await run(repo, "Cherry-pick", () => api.cherryPick(repo, [sha]), { success: `Cherry-picked ${short(sha)}` });
}

export async function revertCommit(repo: string, sha: string) {
  await run(repo, "Revert", () => api.revert(repo, sha), { success: `Reverted ${short(sha)}` });
}

export function refresh(repo: string) {
  invalidate(repo);
}
