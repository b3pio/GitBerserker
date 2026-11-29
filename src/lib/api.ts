import { invoke } from "@tauri-apps/api/core";
import type * as T from "./types";

const call = <R>(cmd: string, args?: Record<string, unknown>) => invoke<R>(cmd, args);

export const api = {
  appInfo: () => call<T.AppInfo>("app_info"),
  getSettings: () => call<T.Settings>("get_settings"),
  saveSettings: (settings: T.Settings) => call<void>("save_settings", { settings }),
  /** Merges `patch` into one scope; nested objects merge, `null` resets, lists are replaced. */
  settingsPatch: (scope: T.SettingsScope, patch: Record<string, unknown>, repo: string | null = null) => call<T.Settings>("settings_patch", { scope, repo, patch }),
  profileOp: (op: T.ProfileOp) => call<T.Settings>("profile_op", { op }),
  settingsDefaults: () => call<T.SettingsDefaults>("settings_defaults"),
  toolsDetect: () => call<T.DetectedTools>("tools_detect"),
  notifyDesktop: (title: string, body: string, force = false) => call<void>("notify_desktop", { title, body, force }),
  gitConfigGet: (repo: string | null, keys: string[]) => call<Record<string, T.ConfigEntry[]>>("git_config_get", { repo, keys }),
  gitConfigSet: (repo: string | null, scope: T.ConfigScope, key: string, value: string | null) => call<void>("git_config_set", { repo, scope, key, value }),
  oplog: () => call<T.CommandRecord[]>("oplog"),
  oplogClear: () => call<void>("oplog_clear"),
  /** `rel` is a repository path inside `path`; the backend joins it with the system's separators. */
  revealPath: (path: string, rel?: string) => call<void>("reveal_path", { path, rel: rel ?? null }),
  openTerminal: (path: string) => call<void>("open_terminal", { path }),
  openInEditor: (repo: string, path?: string) => call<void>("open_in_editor", { repo, path: path ?? null }),
  /** Resolves once the merge tool has closed. */
  externalMerge: (repo: string, path: string) => call<T.MergeOutcome>("external_merge", { repo, path }),
  externalDiff: (repo: string, path: string, oldPath: string | null, left: T.CompareSide, right: T.CompareSide) => call<void>("external_diff", { repo, path, oldPath, left, right }),

  themesList: () => call<T.ThemeInfo[]>("themes_list"),
  themeResolve: (id: string) => call<T.ResolvedTheme>("theme_resolve", { id }),
  themesImport: (paths: string[]) => call<T.ThemeImportReport>("themes_import", { paths }),
  themesFolderOpen: () => call<void>("themes_folder_open"),

  repoOpen: (path: string) => call<T.OpenedRepo>("repo_open", { path }),
  repoClose: (key: string) => call<void>("repo_close", { key }),
  setActiveTab: (key: string | null) => call<void>("set_active_tab", { key }),
  repoInfo: (repo: string) => call<T.RepoInfo>("repo_info", { repo }),
  repoInit: (path: string, branch = "main") => call<T.OpenedRepo>("repo_init", { path, branch }),
  /** With `account`, git signs in with that connection of the active profile. */
  cloneRepo: (url: string, dest: string, account: T.Provider | null = null) => call<T.OpenedRepo>("clone_repo", { url, dest, account }),

  status: (repo: string) => call<T.Status>("get_status", { repo }),
  refs: (repo: string) => call<T.RefsPayload>("get_refs", { repo }),
  graph: (repo: string, o: { limit: number; wip: boolean; remotes: boolean; tags: boolean; stashes: boolean; hidden: string[]; solo: string[] }) =>
    call<T.GraphPayload>("get_graph", { repo, ...o }),
  search: (repo: string, query: string, kind: string, limit = 500) => call<T.Commit[]>("search_commits", { repo, query, kind, limit }),
  commitDetail: (repo: string, sha: string) => call<T.CommitDetail>("commit_detail", { repo, sha }),
  commitFiles: (repo: string, sha: string) => call<T.ChangedFile[]>("commit_files", { repo, sha }),
  commitFileDiff: (repo: string, sha: string, path: string, oldPath: string | null, context: number, ignoreWhitespace = false) =>
    call<T.FileDiff | null>("commit_file_diff", { repo, sha, path, oldPath, context, ignoreWhitespace }),
  rangeFiles: (repo: string, from: string, to: string) => call<T.ChangedFile[]>("range_files", { repo, from, to }),
  rangeFileDiff: (repo: string, from: string, to: string, path: string, oldPath: string | null, context: number, ignoreWhitespace = false) =>
    call<T.FileDiff | null>("range_file_diff", { repo, from, to, path, oldPath, context, ignoreWhitespace }),
  wipFileDiff: (repo: string, path: string, oldPath: string | null, staged: boolean, untracked: boolean, context: number, ignoreWhitespace = false) =>
    call<T.FileDiff | null>("wip_file_diff", { repo, path, oldPath, staged, untracked, context, ignoreWhitespace }),
  /** `at`: "worktree", "index" or a revision. Null when the file is not there. */
  fileDataUrl: (repo: string, at: string, path: string) => call<string | null>("file_data_url", { repo, at, path }),
  worktreeText: (repo: string, path: string) => call<T.TextFile>("worktree_text", { repo, path }),
  worktreeSave: (repo: string, path: string, text: string, crlf: boolean, encoding: string, bom: boolean) => call<void>("worktree_save", { repo, path, text, crlf, encoding, bom }),
  applyZoom: () => call<void>("apply_zoom"),
  ptyOpen: (cwd: string, cols: number, rows: number, shellChoice: string | null = null) => call<number>("pty_open", { cwd, shellChoice, cols, rows }),
  ptyWrite: (id: number, data: string) => call<void>("pty_write", { id, data }),
  ptyResize: (id: number, cols: number, rows: number) => call<void>("pty_resize", { id, cols, rows }),
  ptyClose: (id: number) => call<void>("pty_close", { id }),
  agentInfo: () => call<T.AgentInfo>("agent_info"),
  /** The models the configured Ollama has pulled. */
  agentModels: () => call<string[]>("agent_models"),
  /** Asks the chosen agent for one word, to show that it answers. */
  agentTest: () => call<string>("agent_test"),
  updateCheck: () => call<T.UpdateInfo>("update_check"),
  /**
   * Downloads and checks the update. The Windows installer and an AppImage close GitBerserker and bring it
   * back updated (empty answer); a .deb or .rpm opens in the software installer and the answer says so.
   */
  updateInstall: () => call<string>("update_install"),
  /** The request GitBerserker was started with, once. */
  takeOpenRequest: () => call<T.OpenRequest | null>("take_open_request"),
  /** One answer from the agent the user chose; `agentStop(request)`, or `cancelOp` on its op, stops it. */
  agentAsk: (repo: string, task: T.AgentTask, request: string) => call<string>("agent_ask", { repo, task, request }),
  agentStop: (request: string) => call<void>("agent_stop", { request }),
  integrationsStatus: () => call<T.Connection[]>("integrations_status"),
  integrationConnect: (provider: T.Provider, host: string, token: string, login: string | null = null) => call<T.Connection>("integration_connect", { provider, host, token, login }),
  integrationDisconnect: (provider: T.Provider) => call<void>("integration_disconnect", { provider }),
  deviceSignInStart: (provider: T.Provider, host: string) => call<T.DeviceStart>("device_sign_in_start", { provider, host }),
  deviceSignInPoll: (provider: T.Provider, host: string, deviceCode: string, interval: number) => call<T.DevicePoll>("device_sign_in_poll", { provider, host, deviceCode, interval }),
  repoHosting: (repo: string) => call<T.RepoHosting | null>("repo_hosting", { repo }),
  hostingLink: (repo: string, link: T.HostingLink) => call<string>("hosting_link", { repo, link }),
  repoPullRequests: (repo: string) => call<T.HostingItem[]>("repo_pull_requests", { repo }),
  launchpad: () => call<T.Launchpad>("launchpad"),
  pullRequestCreate: (repo: string, o: { title: string; body: string; head: string; base: string; draft: boolean }) => call<T.HostingItem>("pull_request_create", { repo, ...o }),
  /** Returns the local branch it fetched into, `pr/<number>`. */
  pullRequestFetch: (repo: string, number: number, head: string | null = null, headUrl: string | null = null) => call<string>("pull_request_fetch", { repo, number, head, headUrl }),
  /** The repositories the connected account can clone (up to 1000). */
  accountRepos: (provider: T.Provider) => call<T.AccountRepo[]>("account_repos", { provider }),
  openUrl: (url: string) => call<void>("open_url", { url }),
  fileHistory: (repo: string, path: string, limit = 300) => call<T.FileRevision[]>("file_history", { repo, path, limit }),
  blame: (repo: string, path: string, rev: string | null) => call<T.Blame>("blame", { repo, path, rev }),
  fileAt: (repo: string, rev: string, path: string) => call<string>("file_at", { repo, rev, path }),

  stagePaths: (repo: string, paths: string[]) => call<void>("stage_paths", { repo, paths }),
  unstagePaths: (repo: string, paths: string[]) => call<void>("unstage_paths", { repo, paths }),
  stageAll: (repo: string) => call<void>("stage_all", { repo }),
  /** Ignored files; a wholly ignored folder is one entry ending in `/`. */
  ignoredFiles: (repo: string) => call<string[]>("ignored_files", { repo }),
  stageIgnored: (repo: string, paths: string[]) => call<void>("stage_ignored", { repo, paths }),
  unstageAll: (repo: string) => call<void>("unstage_all", { repo }),
  applyLines: (repo: string, path: string, action: T.LineAction, hunkId: string, selected: number[] | null, context: number) =>
    call<void>("apply_lines", { repo, path, action, hunkId, selected, context }),
  discard: (repo: string, tracked: string[], untracked: string[]) => call<void>("discard", { repo, tracked, untracked }),
  /** Returns the untracked folders kept because they hold another repository. */
  discardAll: (repo: string) => call<string[]>("discard_all", { repo }),
  commit: (repo: string, options: { message: string; amend?: boolean; signOff?: boolean; noVerify?: boolean; allowEmpty?: boolean; stripComments?: boolean }) =>
    call<string>("commit", { repo, options }),
  commitTemplateGet: (repo: string) => call<string | null>("commit_template_get", { repo }),
  commitTemplateSet: (repo: string, text: string) => call<void>("commit_template_set", { repo, text }),
  gpgKeys: () => call<T.GpgKey[]>("gpg_keys"),
  gpgPublicKey: (key: string) => call<string>("gpg_public_key", { key }),
  gpgGenerate: () => call<T.GpgKey>("gpg_generate"),
  sshKeygen: (path: string, comment: string, passphrase: string) => call<{ path: string; publicKey: string }>("ssh_keygen", { path, comment, passphrase }),
  sshPublicKey: (path: string) => call<string>("ssh_public_key", { path }),
  headMessage: (repo: string) => call<string>("head_message", { repo }),
  pendingMessage: (repo: string) => call<string | null>("pending_message", { repo }),

  createBranch: (repo: string, name: string, start: string, checkout: boolean) => call<void>("create_branch", { repo, name, start, checkout }),
  deleteBranch: (repo: string, name: string, force: boolean) => call<void>("delete_branch", { repo, name, force }),
  renameBranch: (repo: string, old: string, newName: string) => call<void>("rename_branch", { repo, old, new: newName }),
  setUpstream: (repo: string, branch: string, upstream: string | null) => call<void>("set_upstream", { repo, branch, upstream }),
  checkout: (repo: string, target: T.CheckoutTarget) => call<void>("checkout", { repo, target }),
  merge: (repo: string, target: string, mode: T.FfMode) => call<T.OpOutcome>("merge", { repo, target, mode }),
  rebase: (repo: string, onto: string, autostash: boolean) => call<T.OpOutcome>("rebase", { repo, onto, autostash }),
  sequencer: (repo: string, which: "merge" | "rebase" | "cherryPick" | "revert", action: "continue" | "abort" | "skip") =>
    call<T.OpOutcome>("sequencer", { repo, which, action }),
  cherryPick: (repo: string, shas: string[], noCommit = false) => call<T.OpOutcome>("cherry_pick", { repo, shas, noCommit }),
  revert: (repo: string, sha: string, noCommit = false) => call<T.OpOutcome>("revert", { repo, sha, noCommit }),
  reset: (repo: string, target: string, mode: T.ResetMode) => call<void>("reset", { repo, target, mode }),
  stashPush: (repo: string, options: { message?: string; includeUntracked?: boolean; keepIndex?: boolean; paths?: string[] }) =>
    call<void>("stash_push", { repo, options }),
  stashApply: (repo: string, name: string, pop: boolean, restoreIndex = false) => call<T.OpOutcome>("stash_apply", { repo, name, pop, restoreIndex }),
  stashDrop: (repo: string, name: string) => call<void>("stash_drop", { repo, name }),
  createTag: (repo: string, name: string, target: string, message: string | null) => call<void>("create_tag", { repo, name, target, message }),
  deleteTag: (repo: string, name: string) => call<void>("delete_tag", { repo, name }),
  undoState: (repo: string) => call<T.UndoState>("undo_state", { repo }),
  undo: (repo: string, id: string) => call<string>("undo_action", { repo, id }),
  identity: (repo: string) => call<T.Identity>("identity", { repo }),
  setIdentity: (repo: string, identity: T.Identity) => call<void>("set_identity", { repo, identity }),
  remoteAdd: (repo: string, name: string, url: string) => call<void>("remote_add", { repo, name, url }),
  remoteRemove: (repo: string, name: string) => call<void>("remote_remove", { repo, name }),
  remoteSetUrl: (repo: string, name: string, url: string, push: boolean) => call<void>("remote_set_url", { repo, name, url, push }),

  fetch: (repo: string, options: { remote?: string | null; all?: boolean; prune?: boolean; tags?: boolean }, label = "Fetch") =>
    call<{ op: number }>("run_net_op", { repo, op: { kind: "fetch", options }, label }),
  pull: (repo: string, mode: T.PullMode, autostash: boolean, label = "Pull") =>
    call<{ op: number; outcome: T.OpOutcome | null }>("run_net_op", { repo, op: { kind: "pull", mode, autostash }, label }),
  push: (
    repo: string,
    options: { remote: string; source: string; target?: string | null; setUpstream?: boolean; forceWithLease?: boolean; tags?: boolean; delete?: boolean },
    label = "Push",
  ) => call<{ op: number }>("run_net_op", { repo, op: { kind: "push", options }, label }),
  cancelOp: (op: number) => call<void>("cancel_op", { op }),

  conflictLoad: (repo: string, path: string, code: string) => call<T.ConflictFile>("conflict_load", { repo, path, code }),
  conflictResolveText: (repo: string, path: string, text: string, eol: string, finalNewline: boolean) =>
    call<void>("conflict_resolve_text", { repo, path, text, eol, finalNewline }),
  conflictResolveWhole: (repo: string, path: string, choice: "ours" | "theirs" | "keep" | "delete") =>
    call<void>("conflict_resolve_whole", { repo, path, choice }),

  rebasePlan: (repo: string, base: string | null) => call<T.RebasePlan>("rebase_plan", { repo, base }),
  rebaseRun: (repo: string, base: string | null, steps: T.RebaseStep[]) => call<T.OpOutcome>("rebase_run", { repo, base, steps }),

  composeSnapshot: (repo: string, includeUntracked: boolean) => call<T.ComposeSnapshot>("compose_snapshot", { repo, includeUntracked }),
  composeApply: (repo: string, plan: T.ComposePlan) => call<{ commits: string[]; leftoverUnits: number }>("compose_apply", { repo, plan }),

  predict: (repo: string, options: { includeWip?: boolean; targets?: string[]; recentDays?: number; maxTargets?: number }) =>
    call<T.PredictReport>("predict_conflicts", { repo, options }),

  worktreeAdd: (repo: string, path: string, start: string, newBranch: string | null, detach: boolean) =>
    call<void>("worktree_add", { repo, path, start, newBranch, detach }),
  worktreeRemove: (repo: string, path: string, force: boolean) => call<void>("worktree_remove", { repo, path, force }),
  worktreeLock: (repo: string, path: string, lock: boolean, reason: string | null = null) => call<void>("worktree_lock", { repo, path, reason, lock }),
  worktreePrune: (repo: string) => call<string>("worktree_prune", { repo }),

  gitflowStatus: (repo: string) => call<T.FlowStatus>("gitflow_status", { repo }),
  gitflowInit: (repo: string, config: T.FlowConfig, checkout = true) => call<void>("gitflow_init", { repo, config, checkout }),
  gitflowConfigure: (repo: string, config: T.FlowConfig) => call<void>("gitflow_configure", { repo, config }),
  gitflowStart: (repo: string, kind: T.FlowKind, name: string, base: string | null = null) => call<string>("gitflow_start", { repo, kind, name, base }),
  gitflowFinish: (repo: string, kind: T.FlowKind, name: string, options: T.FlowFinishOptions) => call<T.OpOutcome>("gitflow_finish", { repo, kind, name, options }),
  gitflowPublish: (repo: string, kind: T.FlowKind, name: string, remote: string | null = null) => call<void>("gitflow_publish", { repo, kind, name, remote }),

  lfsInfo: (repo: string) => call<T.LfsInfo>("lfs_info", { repo }),
  lfsInstall: (repo: string) => call<void>("lfs_install", { repo }),
  lfsPatterns: (repo: string) => call<T.LfsPattern[]>("lfs_patterns", { repo }),
  lfsTrack: (repo: string, patterns: string[], options: { literal: boolean; lockable: boolean }) => call<void>("lfs_track", { repo, patterns, options }),
  lfsUntrack: (repo: string, pattern: string, source: string) => call<void>("lfs_untrack", { repo, pattern, source }),
  lfsFiles: (repo: string) => call<T.LfsFile[]>("lfs_files", { repo }),
  lfsFetch: (repo: string, options: { remote?: string | null; all?: boolean; recent?: boolean } = {}) => call<string>("lfs_fetch", { repo, options }),
  lfsPull: (repo: string) => call<string>("lfs_pull", { repo }),
  lfsCheckout: (repo: string) => call<string>("lfs_checkout", { repo }),
  lfsPrune: (repo: string, options: { dryRun: boolean; verifyRemote: boolean }) => call<string>("lfs_prune", { repo, options }),
  lfsLocks: (repo: string) => call<T.LfsLock[]>("lfs_locks", { repo }),
  lfsLock: (repo: string, path: string) => call<void>("lfs_lock", { repo, path }),
  lfsUnlock: (repo: string, target: { path?: string; id?: string }, force = false) => call<void>("lfs_unlock", { repo, path: target.path ?? null, id: target.id ?? null, force }),

  submodulesList: (repo: string) => call<T.Submodule[]>("submodules_list", { repo }),
  submoduleAdd: (repo: string, url: string, path: string, branch: string | null = null) => call<void>("submodule_add", { repo, url, path, branch }),
  submoduleInit: (repo: string, paths: string[] = []) => call<void>("submodule_init", { repo, paths }),
  submoduleUpdate: (repo: string, paths: string[], options: T.SubmoduleUpdateOptions) => call<void>("submodule_update", { repo, paths, options }),
  submoduleSync: (repo: string, paths: string[] = [], recursive = true) => call<void>("submodule_sync", { repo, paths, recursive }),
  submoduleDeinit: (repo: string, paths: string[], force: boolean) => call<void>("submodule_deinit", { repo, paths, force }),
  submoduleSetUrl: (repo: string, path: string, url: string) => call<void>("submodule_set_url", { repo, path, url }),
  submoduleSetBranch: (repo: string, path: string, branch: string | null) => call<void>("submodule_set_branch", { repo, path, branch }),

  sparseStatus: (repo: string) => call<T.SparseStatus>("sparse_status", { repo }),
  sparseSet: (repo: string, patterns: string[], cone: boolean) => call<void>("sparse_set", { repo, patterns, cone }),
  sparseAdd: (repo: string, patterns: string[]) => call<void>("sparse_add", { repo, patterns }),
  sparseDisable: (repo: string) => call<void>("sparse_disable", { repo }),
  sparseReapply: (repo: string) => call<void>("sparse_reapply", { repo }),

  patchExport: (repo: string, source: PatchSource, dest: string) => call<number>("patch_export", { repo, source, dest }),
  patchText: (repo: string, source: PatchSource) => call<string>("patch_text", { repo, source }),
  patchCheck: (repo: string, file: string | null, text: string | null) => call<T.PatchCheck>("patch_check", { repo, file, text }),
  patchApply: (repo: string, file: string | null, text: string | null, mode: "worktree" | "index" | "commits", threeWay: boolean) =>
    call<T.OpOutcome>("patch_apply", { repo, file, text, mode, threeWay }),

  workspacesGet: () => call<{ workspaces: T.Workspace[] }>("workspaces_get"),
  workspacesSave: (store: { workspaces: T.Workspace[] }) => call<void>("workspaces_save", { store }),
  workspaceSummaries: (paths: string[]) => call<T.RepoSummary[]>("workspace_summaries", { paths }),
  workspaceBulk: (paths: string[], action: "fetch" | "pullFfOnly") => call<T.BulkResult[]>("workspace_bulk", { paths, action }),
};

export type PatchSource = { kind: "wip" } | { kind: "staged" } | { kind: "commit"; sha: string } | { kind: "range"; from: string; to: string };

export function errorMessage(e: unknown): string {
  if (typeof e === "string") return e;
  if (e && typeof e === "object" && "message" in e) return String((e as { message: unknown }).message);
  return String(e);
}
