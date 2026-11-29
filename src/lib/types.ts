// Mirrors the serde output of src-tauri (camelCase).

export interface GitInfo {
  path: string;
  version: string;
  versionTuple: [number, number, number];
  source: string;
  meetsMinimum: boolean;
}

export interface AppInfo {
  git: GitInfo | null;
  gitError: string | null;
  version: string;
  configDir: string;
}

export type ThemeScheme = "dark" | "light";
export type ThemeSource = "builtin" | "imported";

export interface ThemeInfo {
  id: string;
  name: string;
  scheme: ThemeScheme;
  source: ThemeSource;
  path: string | null;
}

export interface ThemeImportReport {
  imported: ThemeInfo[];
  /** One line per picked file that gave no theme. */
  errors: string[];
}

export interface ResolvedTheme extends ThemeInfo {
  /** CSS custom properties, names include the leading `--`. */
  vars: Record<string, string>;
  warnings: string[];
}

export type ToastPosition = "bottom-left" | "bottom-right" | "top-left" | "top-right";
export type ToolKind = "none" | "detected" | "custom";

export interface EditorTool {
  kind: ToolKind;
  /** Id of a known editor when `kind` is `detected`. */
  name: string;
  path: string;
  /** `$REPO_PATH` and `$FILE_PATH` are replaced; blank = the editor's default. */
  fileArgs: string;
  repoArgs: string;
}

/** `gitConfig`: git's merge.tool / diff.tool. `mergeTool` (diff tool only): whatever the merge tool is. */
export type CompareToolKind = "none" | "gitConfig" | "mergeTool" | "detected" | "custom";

export interface CompareTool {
  kind: CompareToolKind;
  /** Id of a known tool when `kind` is `detected`. */
  name: string;
  path: string;
  /** Blank = the tool's own. Merges replace `$BASE`, `$LOCAL`, `$REMOTE` and `$MERGED`; diffs `$LOCAL` and `$REMOTE`. */
  args: string;
}

export interface TerminalTool {
  kind: ToolKind;
  name: string;
  path: string;
  /** `%d` is replaced by the folder. */
  args: string;
}

export type SignChoice = "config" | "always" | "never";

export interface FlowKinds {
  feature: boolean;
  release: boolean;
  hotfix: boolean;
}

export interface Profile {
  id: string;
  name: string;
  userName: string;
  userEmail: string;
  /** OpenPGP key id; the SSH signing key is `signing.sshKey`. */
  signingKey: string | null;
  general: { rememberTabs: boolean };
  tools: { editor: EditorTool; terminal: TerminalTool; mergeTool: CompareTool; diffTool: CompareTool };
  /** `clonePath`: the folder new clones go in; blank for the one last cloned into (`lastPath`). */
  repoInit: { lastPath: string; lastOpenPath: string; clonePath: string };
  signing: {
    /** Blank = git config decides. */
    format: "" | "openpgp" | "ssh";
    sshKey: string;
    gpgProgram: string;
    sshProgram: string;
    allowedSignersFile: string;
    commits: SignChoice;
    tags: SignChoice;
  };
  ssh: { useAgent: boolean; privateKey: string; useCredentialHelper: boolean };
  git: { defaultBranch: string };
  submodules: { autoUpdate: boolean };
  gitflow: { startFromCurrent: FlowKinds; rebaseOnFinish: boolean; deleteOnFinish: FlowKinds };
  editor: {
    /** Blank = the app's monospace font. */
    fontFamily: string;
    fontSize: number;
    tabSize: number;
    lineEnding: "keep" | "lf" | "crlf";
    syntaxHighlighting: boolean;
    showLineNumbers: boolean;
    wordWrap: boolean;
  };
  diff: { ignoreWhitespace: boolean; wordWrap: boolean };
  /** The in-app terminal. */
  cli: {
    /** Windows: powershell, pwsh, cmd, git-bash. Linux: default (the login shell), bash, zsh, fish. */
    shell: "powershell" | "pwsh" | "cmd" | "git-bash" | "default" | "bash" | "zsh" | "fish";
    fontFamily: string;
    fontSize: number;
    lineHeight: number;
    cursorStyle: "block" | "underline" | "bar";
    dimWhenUnfocused: boolean;
    panelHeight: number;
  };
  /** Tokens are in Windows Credential Manager or the system keyring, not here. */
  integrations: {
    githubHost: string;
    githubUser: string;
    /** Client id of the user's own GitHub OAuth app, in place of the built-in one. */
    githubClientId: string;
    /** git over HTTPS to the GitHub host signs in with the connection's token. */
    githubGitAuth: boolean;
    /** Always gitlab.com; a server of its own is the Self-Managed connection. */
    gitlabHost: string;
    gitlabUser: string;
    gitlabClientId: string;
    gitlabGitAuth: boolean;
    gitlabSelfHost: string;
    gitlabSelfUser: string;
    gitlabSelfClientId: string;
    gitlabSelfGitAuth: boolean;
    /** Atlassian account email sent with an API token; blank for an access token. */
    bitbucketLogin: string;
    bitbucketUser: string;
    bitbucketGitAuth: boolean;
    bitbucketServerHost: string;
    bitbucketServerUser: string;
    bitbucketServerGitAuth: boolean;
    /** `dev.azure.com/<organisation>`, or a server with its collection. */
    azureHost: string;
    azureUser: string;
    azureGitAuth: boolean;
  };
  layout: { sidebarWidth: number; sidebarCollapsed: boolean; rightWidth: number; closedSections: SidebarSection[]; hiddenSections: SidebarSection[] };
  fileList: { sort: "path" | "name" | "status"; view: "path" | "tree"; showIgnored: boolean };
}

export type SidebarSection = "branches" | "remotes" | "pulls" | "tags" | "stashes" | "worktrees" | "submodules";

export type Provider = "github" | "gitlab" | "gitlabSelfManaged" | "bitbucket" | "bitbucketServer" | "azure";

/** Device sign-in on GitHub or GitLab: the user confirms `userCode` on `verificationUri`. */
export interface DeviceStart {
  deviceCode: string;
  userCode: string;
  verificationUri: string;
  interval: number;
  expiresIn: number;
}

export type DevicePoll = { state: "waiting"; interval: number } | { state: "done"; connection: Connection } | { state: "failed"; message: string };

export interface Connection {
  provider: Provider;
  host: string;
  user: string;
  /** Sent with the token where the service needs it (the Bitbucket account email). */
  login: string;
  connected: boolean;
  /** Browser sign-in works without an OAuth app of the user's own (github.com and gitlab.com only). */
  builtInApp: boolean;
}

/** A repository a connected account can clone. */
export interface AccountRepo {
  /** Owner, GitLab namespace, Bitbucket workspace, Data Center project key or Azure DevOps project. */
  owner: string;
  /** The name in its address, and the folder a clone goes into. */
  name: string;
  description: string;
  cloneUrl: string;
  private: boolean;
  fork: boolean;
  updated: string;
}

export interface RepoHosting {
  remote: string;
  provider: Provider;
  host: string;
  owner: string;
  name: string;
  web: string;
  connected: boolean;
}

export type HostingLink =
  | { kind: "repo" }
  | { kind: "commit"; sha: string }
  | { kind: "branch"; name: string }
  | { kind: "file"; rev: string; path: string }
  | { kind: "newPr"; head: string; base: string };

export interface HostingItem {
  provider: Provider;
  kind: "pr" | "issue";
  number: number;
  title: string;
  author: string;
  repo: string;
  url: string;
  head: string;
  base: string;
  draft: boolean;
  /** The head branch lives in a fork. */
  cross: boolean;
  /** Where a fork's branch can be fetched from, when the service has no pull request ref. */
  headUrl: string;
  /** ISO 8601. */
  updated: string;
}

export interface Launchpad {
  mine: HostingItem[];
  review: HostingItem[];
  issues: HostingItem[];
  errors: string[];
}

export interface TextFile {
  /** With LF line endings. */
  text: string;
  crlf: boolean;
  binary: boolean;
  exists: boolean;
  /** What it was read as (a BOM wins over the repository setting); saving writes it back the same way. */
  encoding: string;
  bom: boolean;
}

export interface RepoSettings {
  commit: { pushAfter: boolean; skipHooks: boolean };
  merge: { squash: boolean };
  predict: { enabled: boolean };
  template: { apply: boolean; stripComments: boolean };
  submodules: { autoUpdate: "default" | "on" | "off" };
  /** WHATWG label (`utf-8`, `windows-1252`, ...) or `guess`. */
  encoding: { defaultEncoding: string };
  graph: {
    /** Full ref names left out as starting points of the graph. */
    hidden: string[];
    /** When not empty, only these refs (and HEAD) start the graph. */
    solo: string[];
    columnWidths: Record<string, number>;
  };
}

export type GraphColumn = "refs" | "graph" | "author" | "date" | "sha";

export interface WindowState {
  x: number;
  y: number;
  width: number;
  height: number;
  maximized: boolean;
  fullscreen: boolean;
}

export interface Settings {
  version: number;
  gitPath: string;
  recentRepos: string[];
  openTabs: string[];
  activeTab: string | null;
  themeId: string;
  graphLimit: number;
  diffContext: number;
  diffView: "unified" | "split";
  autoFetchMinutes: number;
  fetchPrune: boolean;
  pullMode: PullButton;
  predictEnabled: boolean;
  predictRecentDays: number;
  showRemoteBranches: boolean;
  showTags: boolean;
  showStashes: boolean;
  confirmDestructive: boolean;
  graph: { showAll: boolean; lazyLoad: boolean; avatars: boolean; columns: Record<GraphColumn, boolean> };
  activityLog: { includeReads: boolean };
  notify: { desktop: boolean };
  ui: { toastPosition: ToastPosition; showToolbarLabels: boolean; spellcheck: boolean; dateFormat: "relative" | "date" | "datetime"; zoom: number };
  window: { state: WindowState | null };
  gitconfig: { sync: boolean };
  profiles: Profile[];
  activeProfile: string;
  repoSettings: Record<string, RepoSettings>;
  /** Shortcut overrides by action id; an empty string turns one off. */
  keys: Record<string, string>;
  launchpad: LaunchpadState;
  /** The agent buttons and the coding agent they ask. */
  agent: AgentSettings;
  /** `owner/name` of the GitHub repository whose releases carry GitBerserker, or a folder; blank = the build's own. */
  update: { source: string; check: boolean };
}

export interface UpdateInfo {
  current: string;
  version: string;
  date: string;
  notes: string;
  available: boolean;
  kind: "github" | "folder" | "none";
  source: string;
  /** How this copy updates: the Windows installer, a new AppImage, or a .deb/.rpm for the software installer. */
  package: "setup" | "appimage" | "deb" | "rpm";
}

export type AgentProvider = "claude" | "codex" | "opencode" | "copilot" | "ollama";

/** One CLI agent's choices; blank values leave the CLI's own default. */
export interface AgentCli {
  path: string;
  model: string;
  effort: string;
}

export interface AgentSettings {
  enabled: boolean;
  provider: AgentProvider;
  /** Let a CLI agent load the user's own instruction files, hooks, MCP servers and config. */
  userSettings: boolean;
  claude: AgentCli;
  codex: AgentCli;
  opencode: AgentCli;
  copilot: AgentCli;
  /** Blank address = Ollama on this computer; blank model = the first one it lists. */
  ollama: { address: string; model: string };
}

export type AgentTask =
  | { kind: "commitMessage" }
  | { kind: "review" }
  | { kind: "explainCommit"; sha: string }
  | { kind: "pullRequest"; head: string; base: string }
  | { kind: "explainConflict"; path: string };

/** What a second start of GitBerserker (`berserk open`, `berserk propose-commit`, Explorer) asks for. */
export interface OpenRequest {
  repo: string;
  commit: string | null;
  /** Working-tree file whose changes to show, relative to the repository. */
  diff: string | null;
  /** A commit message offered to the user; they decide whether to use it. */
  message: string | null;
}

export interface AgentInfo {
  provider: string;
  /** The executable, or Ollama's address. */
  path: string;
  version: string;
}

export interface LaunchpadState {
  /** Item keys, `provider:repo:kind:number`. */
  pinned: string[];
  /** `until` in Unix seconds, 0 = until the item changes; newer activity than `updated` ends any snooze. */
  snoozed: Record<string, { until: number; updated: string }>;
  views: { name: string; query: string; provider: "" | Provider }[];
}

export type SettingsScope = "app" | "profile" | "repo";

export type ProfileOp =
  | { kind: "create"; name: string; copySettings: boolean }
  | { kind: "duplicate"; id: string }
  | { kind: "delete"; id: string }
  | { kind: "switch"; id: string }
  | { kind: "update"; id: string; name?: string; userName?: string; userEmail?: string; signingKey?: string };

export interface SettingsDefaults {
  settings: Settings;
  profile: Profile;
  repo: RepoSettings;
}

export interface KnownTool {
  id: string;
  name: string;
  found: boolean;
  path: string | null;
}

export interface KnownCompareTool extends KnownTool {
  /** The command line it gets unless another is given. */
  args: string;
}

export interface DetectedTools {
  editors: KnownTool[];
  terminals: KnownTool[];
  mergeTools: KnownCompareTool[];
  diffTools: KnownCompareTool[];
}

export interface MergeOutcome {
  resolved: boolean;
  message: string;
}

/** `empty` is a file that does not exist yet, as the left side of a new file. */
export type CompareSide = { kind: "worktree" } | { kind: "index" } | { kind: "rev"; rev: string } | { kind: "empty" };

export type ConfigScope = "system" | "global" | "local" | "worktree";

export interface ConfigEntry {
  key: string;
  value: string;
  /** A `ConfigScope`, or `command` for a `-c` override. */
  scope: ConfigScope | "command";
  /** The config file; empty for `command`. */
  origin: string;
}

export interface HeadInfo {
  branch: string | null;
  fullRef: string | null;
  sha: string | null;
  detached: boolean;
  unborn: boolean;
}

export type RepoState =
  | { kind: "clean" }
  | { kind: "merging"; head: string | null }
  | { kind: "rebasing"; interactive: boolean; step: number | null; total: number | null; headName: string | null; onto: string | null }
  | { kind: "applyingMailbox" }
  | { kind: "cherryPicking"; head: string | null }
  | { kind: "reverting"; head: string | null }
  | { kind: "bisecting" };

export interface RepoInfo {
  workdir: string;
  gitdir: string;
  commonDir: string;
  name: string;
  isLinkedWorktree: boolean;
  head: HeadInfo;
  state: RepoState;
}

export interface OpenedRepo {
  key: string;
  info: RepoInfo;
}

export interface FileChange {
  path: string;
  origPath: string | null;
  status: string;
  submodule: boolean;
}

export interface ConflictEntry {
  path: string;
  code: string;
  description: string;
}

export interface Status {
  branch: string | null;
  oid: string | null;
  upstream: string | null;
  ahead: number;
  behind: number;
  staged: FileChange[];
  unstaged: FileChange[];
  untracked: FileChange[];
  conflicted: ConflictEntry[];
}

export type RefKind = "local" | "remote" | "tag";

export interface RefInfo {
  name: string;
  short: string;
  kind: RefKind;
  target: string;
  commit: string;
  upstream: string | null;
  ahead: number;
  behind: number;
  upstreamGone: boolean;
  isHead: boolean;
  remote: string | null;
  worktreePath: string | null;
  date: number;
  subject: string;
  symbolicTarget: string | null;
}

export interface StashInfo {
  index: number;
  name: string;
  sha: string;
  parents: string[];
  message: string;
  time: number;
}

export interface RemoteInfo {
  name: string;
  fetchUrl: string | null;
  pushUrl: string | null;
}

export interface Worktree {
  path: string;
  head: string | null;
  branch: string | null;
  detached: boolean;
  bare: boolean;
  locked: string | null;
  prunable: string | null;
  isMain: boolean;
  isCurrent: boolean;
}

export type FlowKind = "feature" | "release" | "hotfix" | "support";

export interface FlowConfig {
  master: string;
  develop: string;
  feature: string;
  /** Not shown; git-flow (AVH) refuses a repository without it, so it is kept and written back. */
  bugfix: string;
  release: string;
  hotfix: string;
  support: string;
  versionTag: string;
}

export interface FlowBranch {
  kind: FlowKind;
  /** Without the prefix. */
  name: string;
  branch: string;
  current: boolean;
  published: boolean;
  base: string | null;
}

export interface FlowStatus {
  configured: boolean;
  initialized: boolean;
  config: FlowConfig;
  masterExists: boolean;
  developExists: boolean;
  hasCommits: boolean;
  branches: FlowBranch[];
  current: FlowBranch | null;
  remotes: string[];
}

export interface FlowFinishOptions {
  deleteBranch: boolean;
  rebase: boolean;
  tag: boolean;
  tagMessage: string | null;
}

export interface LfsInfo {
  installed: boolean;
  version: string | null;
  /** The clean/smudge filter is configured, here or globally. */
  filter: boolean;
  /** The pre-push hook that uploads LFS objects is installed in this repository. */
  hooks: boolean;
}

export interface LfsPattern {
  pattern: string;
  /** Attributes file that holds it, relative to the repository root. */
  source: string;
  lockable: boolean;
  excluded: boolean;
}

export interface LfsFile {
  path: string;
  oid: string;
  size: number;
  /** The object is in the local LFS store. */
  downloaded: boolean;
  /** The working tree holds the real content, not the pointer. */
  checkedOut: boolean;
}

export interface LfsLock {
  id: string;
  path: string;
  owner: string;
  lockedAt: string | null;
  ours: boolean;
}

export type SubmoduleState = "current" | "moved" | "uninitialized" | "conflict";

export interface Submodule {
  name: string;
  path: string;
  url: string | null;
  branch: string | null;
  recorded: string | null;
  checkedOut: string | null;
  state: SubmoduleState;
  dirty: boolean;
}

export interface SubmoduleUpdateOptions {
  init: boolean;
  recursive: boolean;
  /** Newest commit of the tracked branch instead of the recorded one. */
  remote: boolean;
}

export interface SparseStatus {
  enabled: boolean;
  cone: boolean;
  patterns: string[];
}

export interface RefsPayload {
  head: HeadInfo;
  refs: RefInfo[];
  stashes: StashInfo[];
  remotes: RemoteInfo[];
  worktrees: Worktree[];
  state: RepoState;
}

export interface Commit {
  sha: string;
  parents: string[];
  authorName: string;
  authorEmail: string;
  authorTime: number;
  committerName: string;
  committerEmail: string;
  commitTime: number;
  subject: string;
}

export type NodeKind = "commit" | "wip" | "stash";

export interface GraphRow {
  id: string;
  kind: NodeKind;
  index: number;
  col: number;
  color: number;
  segs: [number, number, number, number, number][];
}

export interface GraphPayload {
  commits: Commit[];
  stashes: StashInfo[];
  layout: { rows: GraphRow[]; maxWidth: number };
  hasMore: boolean;
  head: string | null;
}

export interface CommitDetail {
  commit: Commit;
  body: string;
  refs: string[];
  signature: string | null;
}

export interface ChangedFile {
  path: string;
  oldPath: string | null;
  status: string;
  additions: number | null;
  deletions: number | null;
  binary: boolean;
}

export interface DiffLine {
  kind: " " | "+" | "-" | "\\";
  oldNo: number | null;
  newNo: number | null;
  text: string;
}

export interface Hunk {
  id: string;
  oldStart: number;
  oldLines: number;
  newStart: number;
  newLines: number;
  section: string;
  lines: DiffLine[];
}

export interface FileDiff {
  path: string;
  oldPath: string | null;
  newPath: string | null;
  status: string;
  oldMode: string | null;
  newMode: string | null;
  similarity: number | null;
  binary: boolean;
  submodule: boolean;
  additions: number;
  deletions: number;
  truncated: boolean;
  hunks: Hunk[];
}

export interface UndoState {
  undo: string | null;
  undoId: string | null;
  redo: string | null;
  redoId: string | null;
  entries: { id: string; time: number; op: string; label: string; undone: boolean; undoable: boolean }[];
}

export interface OpOutcome {
  conflicts: boolean;
  message: string;
}

export interface Progress {
  phase: string;
  percent: number | null;
  text: string;
}

export interface CommandRecord {
  time: number;
  cwd: string;
  args: string;
  ms: number;
  code: number;
  readOnly: boolean;
  error: string | null;
}

export type StageBlob = { sha: string; mode: string };

export type Chunk =
  | { kind: "common"; lines: string[] }
  | { kind: "conflict"; index: number; ours: string[]; base: string[]; theirs: string[] };

export interface ConflictFile {
  path: string;
  code: string;
  base: StageBlob | null;
  ours: StageBlob | null;
  theirs: StageBlob | null;
  wholeFileOnly: boolean;
  reason: string | null;
  eol: string;
  finalNewline: boolean;
  chunks: Chunk[];
  conflictCount: number;
  oursLabel: string;
  theirsLabel: string;
}

export type RebaseAction = "pick" | "reword" | "squash" | "fixup" | "drop" | "edit";

export interface RebaseStep {
  action: RebaseAction;
  sha: string;
  message?: string | null;
}

export interface RebasePlan {
  base: string | null;
  commits: { commit: Commit; message: string }[];
}

export interface ComposeUnit {
  index: number;
  path: string;
  status: string;
  wholeFile: boolean;
  binary: boolean;
  header: string | null;
  additions: number;
  deletions: number;
  lines: DiffLine[];
}

export interface ComposeSnapshot {
  token: string;
  base: string;
  workTree: string;
  includeUntracked: boolean;
  units: ComposeUnit[];
}

export interface ComposePlan {
  token: string;
  commits: { message: string; units: number[] }[];
}

export interface Prediction {
  target: string;
  reason: string;
  author: string;
  lastCommitTime: number;
  conflicts: string[];
  overlaps: string[];
  upToDate: boolean;
  error: string | null;
}

export interface PredictReport {
  ours: string;
  includesWip: boolean;
  predictions: Prediction[];
}

export interface PatchCheck {
  files: ChangedFile[];
  isMailbox: boolean;
  appliesCleanly: boolean;
  appliesWith3way: boolean;
  message: string;
}

export interface Workspace {
  id: string;
  name: string;
  repos: string[];
}

export interface RepoSummary {
  path: string;
  name: string;
  error: string | null;
  branch: string | null;
  detached: boolean;
  upstream: string | null;
  ahead: number;
  behind: number;
  changes: number;
  conflicts: number;
  stashes: number;
  state: string;
  lastCommitTime: number;
  lastCommitSubject: string;
}

export interface BulkResult {
  path: string;
  ok: boolean;
  message: string;
}

export interface FileRevision {
  commit: Commit;
  path: string;
  status: string;
}

export interface Blame {
  lines: { sha: string; line: number; origLine: number; text: string }[];
  commits: Record<string, { sha: string; author: string; authorTime: number; summary: string }>;
}

export interface Identity {
  name: string;
  email: string;
  signingKey?: string | null;
}

export type PullMode = "ffOnly" | "merge" | "rebase" | "gitConfig";
/** What the Pull button does: a pull mode, or fetching all remotes. */
export type PullButton = PullMode | "fetch";

export interface GpgKey {
  id: string;
  fingerprint: string;
  uid: string;
  created: number | null;
  expires: number | null;
}
export type FfMode = "auto" | "ffOnly" | "noFf" | "squash";
export type ResetMode = "soft" | "mixed" | "hard" | "keep";
export type LineAction = "stage" | "unstage" | "discard";

export type CheckoutTarget =
  | { kind: "branch"; name: string }
  | { kind: "remote"; name: string; localName?: string | null }
  | { kind: "detached"; rev: string };

export interface ApiError {
  message: string;
  kind: string;
  stderr: string | null;
}
