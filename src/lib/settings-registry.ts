// Every preference the Preferences view shows as a plain row. A new option is one entry here; tabs whose
// content is more than rows (profiles, tools, themes, Gitflow...) add their own component in the view.
import { IS_WINDOWS, PROGRAM_EXTENSIONS } from "./platform";
import { activeProfile } from "./settings";
import type { AgentProvider, ConfigScope, Settings, SettingsScope } from "./types";

const SHELL_OPTIONS = IS_WINDOWS
  ? [
      { value: "powershell", label: "Windows PowerShell" },
      { value: "pwsh", label: "PowerShell 7" },
      { value: "cmd", label: "Command Prompt" },
      { value: "git-bash", label: "Git Bash" },
    ]
  : [
      { value: "default", label: "Your login shell" },
      { value: "bash", label: "Bash" },
      { value: "zsh", label: "Zsh" },
      { value: "fish", label: "fish" },
    ];

export type PrefTab =
  | "general"
  | "profiles"
  | "ssh"
  | "tools"
  | "ui"
  | "notifications"
  | "signing"
  | "editor"
  | "terminal"
  | "keys"
  | "integrations"
  | "agents"
  | "updates"
  | "repo-general"
  | "repo-commit"
  | "repo-hooks"
  | "repo-gitflow"
  | "repo-lfs"
  | "repo-sparse"
  | "repo-submodules";

export interface TabDef {
  id: PrefTab;
  label: string;
  /** Searched along with the tab's rows. */
  keywords?: string;
}

export const APP_TABS: TabDef[] = [
  { id: "general", label: "General", keywords: "graph fetch pull diff git executable conflict watch confirm log autocrlf longpaths default branch submodules" },
  { id: "profiles", label: "Profiles", keywords: "identity author email switch duplicate gitconfig sync" },
  { id: "ssh", label: "SSH", keywords: "key agent private public generate credential manager helper" },
  { id: "tools", label: "External Tools", keywords: "editor terminal code cursor powershell bash open merge tool diff tool mergetool difftool beyond compare kdiff3 meld p4merge winmerge tortoisegitmerge vimdiff jetbrains" },
  { id: "ui", label: "UI Customization", keywords: "theme jsonc import dark light toast toolbar labels spell" },
  { id: "notifications", label: "Notifications", keywords: "desktop notify" },
  { id: "signing", label: "Commit Signing", keywords: "gpg openpgp ssh sign verify key allowed signers tag" },
  { id: "editor", label: "Editor", keywords: "font size tab line endings syntax highlighting line numbers word wrap whitespace diff" },
  { id: "terminal", label: "In-App Terminal", keywords: "shell powershell cmd bash font cursor" },
  { id: "keys", label: "Keyboard Shortcuts", keywords: "keys bindings hotkeys" },
  { id: "updates", label: "Updates", keywords: "update upgrade version release github new" },
  {
    id: "agents",
    label: "Agent Integrations",
    keywords: "ai agent assistant claude code codex opencode copilot ollama llm local model commit message explain review pull request description effort cli test",
  },
  { id: "integrations", label: "Git Integrations", keywords: "integrations sign in oauth self-managed github gitlab bitbucket azure devops data center token pull request merge request issues work items launchpad enterprise self-hosted account connect" },
];

export const REPO_TABS: TabDef[] = [
  { id: "repo-general", label: "Repository", keywords: "conflict watch squash merge" },
  { id: "repo-commit", label: "Commit", keywords: "push hooks no-verify template comments" },
  { id: "repo-hooks", label: "Git Hooks", keywords: "hooks path core.hooksPath" },
  { id: "repo-gitflow", label: "Gitflow", keywords: "feature release hotfix develop master prefix start finish" },
  { id: "repo-lfs", label: "Git LFS", keywords: "large files track lock pointer" },
  { id: "repo-sparse", label: "Sparse checkout", keywords: "cone folders patterns" },
  { id: "repo-submodules", label: "Submodules", keywords: "update keep up to date" },
];

export type Control =
  | { kind: "switch" }
  | { kind: "select"; options: { value: string; label: string }[]; numeric?: boolean }
  | { kind: "number"; min: number; max: number; step?: number; suffix?: string }
  | { kind: "text"; placeholder?: string; mono?: boolean }
  | { kind: "file"; placeholder?: string; title: string; extensions: string[] };

export interface OptionDef {
  tab: PrefTab;
  scope: SettingsScope;
  /** Dot path inside the scope's object: the settings root, the active profile, or the repository's settings. */
  path: string;
  label: string;
  help?: string;
  control: Control;
  /** Hidden unless this holds. */
  when?: (s: Settings) => boolean;
  keywords?: string;
}

/** Labels the backend's encoding_rs understands. UTF-16 is left out: git treats it as binary. */
const ENCODINGS = [
  ["utf-8", "UTF-8"],
  ["guess", "Guess for each file"],
  ["windows-1252", "Western (Windows-1252, Latin-1)"],
  ["iso-8859-15", "Western (ISO-8859-15)"],
  ["macintosh", "Western (Mac Roman)"],
  ["windows-1250", "Central European (Windows-1250)"],
  ["iso-8859-2", "Central European (ISO-8859-2)"],
  ["windows-1251", "Cyrillic (Windows-1251)"],
  ["koi8-r", "Cyrillic (KOI8-R)"],
  ["koi8-u", "Cyrillic (KOI8-U)"],
  ["ibm866", "Cyrillic (IBM 866)"],
  ["iso-8859-5", "Cyrillic (ISO-8859-5)"],
  ["x-mac-cyrillic", "Cyrillic (Mac)"],
  ["windows-1253", "Greek (Windows-1253)"],
  ["iso-8859-7", "Greek (ISO-8859-7)"],
  ["windows-1254", "Turkish (Windows-1254, ISO-8859-9)"],
  ["windows-1255", "Hebrew (Windows-1255)"],
  ["iso-8859-8", "Hebrew (ISO-8859-8)"],
  ["windows-1256", "Arabic (Windows-1256)"],
  ["iso-8859-6", "Arabic (ISO-8859-6)"],
  ["windows-1257", "Baltic (Windows-1257)"],
  ["iso-8859-4", "Baltic (ISO-8859-4)"],
  ["iso-8859-13", "Baltic (ISO-8859-13)"],
  ["windows-1258", "Vietnamese (Windows-1258)"],
  ["windows-874", "Thai (Windows-874)"],
  ["iso-8859-3", "South European (ISO-8859-3)"],
  ["iso-8859-10", "Nordic (ISO-8859-10)"],
  ["iso-8859-14", "Celtic (ISO-8859-14)"],
  ["iso-8859-16", "South-Eastern European (ISO-8859-16)"],
  ["shift_jis", "Japanese (Shift_JIS)"],
  ["euc-jp", "Japanese (EUC-JP)"],
  ["iso-2022-jp", "Japanese (ISO-2022-JP)"],
  ["gbk", "Simplified Chinese (GBK)"],
  ["gb18030", "Simplified Chinese (GB18030)"],
  ["big5", "Traditional Chinese (Big5)"],
  ["euc-kr", "Korean (EUC-KR)"],
].map(([value, label]) => ({ value, label }));

const DEFAULT_CHOICE = { value: "", label: "The agent's default" };

const agentOn = (provider: AgentProvider) => (s: Settings) => s.agent.enabled && s.agent.provider === provider;

function agentProgram(provider: Exclude<AgentProvider, "ollama">, program: string, name: string): OptionDef {
  return {
    tab: "agents",
    scope: "app",
    path: `agent.${provider}.path`,
    label: `${name} program`,
    help: `Blank: found on PATH or where ${name} installs itself.`,
    control: { kind: "file", placeholder: IS_WINDOWS ? `${program}.exe or .cmd on PATH` : `${program} on PATH`, title: name, extensions: IS_WINDOWS ? ["exe", "cmd", "ps1"] : [] },
    when: agentOn(provider),
  };
}

const AGENT_OPTIONS: OptionDef[] = [
  {
    tab: "agents",
    scope: "app",
    path: "agent.enabled",
    label: "Agent buttons",
    help: "Write with agent, Review, Explain and pull request texts. Each press asks the agent below once.",
    control: { kind: "switch" },
    keywords: "ai",
  },
  {
    tab: "agents",
    scope: "app",
    path: "agent.provider",
    label: "Agent",
    help: "The one the buttons ask. Each keeps its own settings.",
    control: {
      kind: "select",
      options: [
        { value: "claude", label: "Claude Code" },
        { value: "codex", label: "OpenAI Codex CLI" },
        { value: "opencode", label: "OpenCode" },
        { value: "copilot", label: "GitHub Copilot CLI" },
        { value: "ollama", label: "Ollama (local models)" },
      ],
    },
    when: (s) => s.agent.enabled,
    keywords: "provider",
  },
  agentProgram("claude", "claude", "Claude Code"),
  {
    tab: "agents",
    scope: "app",
    path: "agent.claude.model",
    label: "Model",
    control: { kind: "select", options: [DEFAULT_CHOICE, { value: "fable", label: "Fable" }, { value: "opus", label: "Opus" }, { value: "sonnet", label: "Sonnet" }] },
    when: agentOn("claude"),
  },
  {
    tab: "agents",
    scope: "app",
    path: "agent.claude.effort",
    label: "Effort",
    help: "Lower answers sooner; commit messages rarely need more.",
    control: { kind: "select", options: [DEFAULT_CHOICE, { value: "low", label: "Low" }, { value: "medium", label: "Medium" }, { value: "high", label: "High" }] },
    when: agentOn("claude"),
  },
  agentProgram("codex", "codex", "Codex CLI"),
  { tab: "agents", scope: "app", path: "agent.codex.model", label: "Model", help: "Blank: the model in your Codex config.", control: { kind: "text", placeholder: "gpt-5-codex", mono: true }, when: agentOn("codex") },
  {
    tab: "agents",
    scope: "app",
    path: "agent.codex.effort",
    label: "Reasoning effort",
    help: "Lower answers sooner; commit messages rarely need more.",
    control: { kind: "select", options: [DEFAULT_CHOICE, { value: "minimal", label: "Minimal" }, { value: "low", label: "Low" }, { value: "medium", label: "Medium" }, { value: "high", label: "High" }] },
    when: agentOn("codex"),
  },
  agentProgram("opencode", "opencode", "OpenCode"),
  { tab: "agents", scope: "app", path: "agent.opencode.model", label: "Model", help: "provider/model, as OpenCode names it. Blank: OpenCode's default.", control: { kind: "text", placeholder: "provider/model", mono: true }, when: agentOn("opencode") },
  agentProgram("copilot", "copilot", "Copilot CLI"),
  { tab: "agents", scope: "app", path: "agent.copilot.model", label: "Model", help: "Blank: Copilot CLI's default.", control: { kind: "text", placeholder: "Copilot's default", mono: true }, when: agentOn("copilot") },
  {
    tab: "agents",
    scope: "app",
    path: "agent.ollama.address",
    label: "Ollama address",
    help: "Blank: Ollama on this computer. Requests go to this address and nowhere else.",
    control: { kind: "text", placeholder: "127.0.0.1:11434", mono: true },
    when: agentOn("ollama"),
    keywords: "local host port url",
  },
  {
    tab: "agents",
    scope: "app",
    path: "agent.userSettings",
    label: "Use my own agent settings",
    help: "Your instruction files (such as AGENTS.md), hooks, MCP servers and config. Off, the agent runs without them, in an empty folder, so a repository cannot make it do anything but answer. Its built-in tools for commands, files and the web stay off either way.",
    control: { kind: "switch" },
    when: (s) => s.agent.enabled && s.agent.provider !== "ollama",
    keywords: "agents.md hooks mcp safe mode config",
  },
];

export const OPTIONS: OptionDef[] = [
  // General
  { tab: "general", scope: "app", path: "graph.showAll", label: "Show all commits", help: "Load the whole history instead of the most recent commits.", control: { kind: "switch" } },
  { tab: "general", scope: "app", path: "graph.lazyLoad", label: "Load more history while scrolling", help: "Off: a Load more button at the end of the graph.", control: { kind: "switch" }, when: (s) => !s.graph.showAll, keywords: "lazy" },
  {
    tab: "general",
    scope: "app",
    path: "graphLimit",
    label: "Commits loaded",
    help: "How much history the graph loads before “Load more”.",
    control: { kind: "number", min: 200, max: 1_000_000, step: 500 },
    when: (s) => !s.graph.showAll,
  },
  { tab: "general", scope: "app", path: "showRemoteBranches", label: "Remote branches in the graph", control: { kind: "switch" } },
  { tab: "general", scope: "app", path: "showTags", label: "Tags in the graph", control: { kind: "switch" } },
  { tab: "general", scope: "app", path: "showStashes", label: "Stashes in the graph", control: { kind: "switch" } },
  { tab: "general", scope: "profile", path: "general.rememberTabs", label: "Reopen the last session's tabs", help: "Off: start on the home screen.", control: { kind: "switch" }, keywords: "remember tabs restore" },
  { tab: "general", scope: "app", path: "autoFetchMinutes", label: "Fetch automatically", help: "Fetches every open repository in the background. 0 turns it off.", control: { kind: "number", min: 0, max: 60, suffix: "minutes" }, keywords: "auto fetch interval" },
  { tab: "general", scope: "app", path: "fetchPrune", label: "Prune on fetch", help: "Remove remote-tracking branches that were deleted on the remote.", control: { kind: "switch" } },
  {
    tab: "general",
    scope: "app",
    path: "pullMode",
    label: "Pull button",
    help: "What Pull does, in particular when the branch has diverged.",
    control: {
      kind: "select",
      options: [
        { value: "ffOnly", label: "Fast-forward only" },
        { value: "merge", label: "Fast-forward if possible, else merge" },
        { value: "rebase", label: "Rebase" },
        { value: "gitConfig", label: "As git config says (pull.rebase, pull.ff)" },
        { value: "fetch", label: "Fetch all remotes only" },
      ],
    },
  },
  { tab: "general", scope: "profile", path: "git.defaultBranch", label: "Default branch name", help: "First branch of repositories you create. Blank: git's init.defaultBranch, else main.", control: { kind: "text", placeholder: "main", mono: true } },
  { tab: "general", scope: "profile", path: "repoInit.clonePath", label: "Clone into", help: "The folder new clones go in, each in a folder of its own. Blank: the folder you last cloned into.", control: { kind: "text", placeholder: "The folder last cloned into", mono: true }, keywords: "clone folder default path" },
  { tab: "general", scope: "profile", path: "submodules.autoUpdate", label: "Keep submodules up to date", help: "After a pull, checkout or merge, check submodules out at the commits the repository records. Can clone missing ones.", control: { kind: "switch" } },
  { tab: "general", scope: "app", path: "predictEnabled", label: "Conflict watch", help: "Test-merges your branch against its target and recently active branches after each fetch.", control: { kind: "switch" }, keywords: "predict conflicts" },
  {
    tab: "general",
    scope: "app",
    path: "predictRecentDays",
    label: "Watch branches active in the last",
    control: { kind: "number", min: 1, max: 3650, suffix: "days" },
    when: (s) => s.predictEnabled,
  },
  { tab: "general", scope: "app", path: "diffContext", label: "Diff context lines", control: { kind: "number", min: 0, max: 20 } },
  {
    tab: "general",
    scope: "app",
    path: "diffView",
    label: "Diff layout",
    control: {
      kind: "select",
      options: [
        { value: "unified", label: "Unified" },
        { value: "split", label: "Side by side" },
      ],
    },
  },
  { tab: "general", scope: "app", path: "confirmDestructive", label: "Confirm destructive actions", help: "Undo covers them either way.", control: { kind: "switch" } },
  { tab: "general", scope: "app", path: "activityLog.includeReads", label: "Command log shows read-only commands", help: "Status, log and diff reads, not just the commands that change something.", control: { kind: "switch" }, keywords: "activity oplog" },
  { tab: "general", scope: "app", path: "gitPath", label: "Git executable", help: "Blank: the git found on PATH.", control: { kind: "file", placeholder: "Found on PATH", title: IS_WINDOWS ? "git.exe" : "git", extensions: IS_WINDOWS ? ["exe"] : [] } },

  // UI customization (the theme picker sits above these)
  {
    tab: "ui",
    scope: "app",
    path: "ui.toastPosition",
    label: "Notification position",
    help: "Where messages about finished actions appear.",
    control: {
      kind: "select",
      options: [
        { value: "bottom-left", label: "Bottom left" },
        { value: "bottom-right", label: "Bottom right" },
        { value: "top-left", label: "Top left" },
        { value: "top-right", label: "Top right" },
      ],
    },
    keywords: "toast",
  },
  { tab: "ui", scope: "app", path: "ui.showToolbarLabels", label: "Toolbar labels", help: "Off: icons only, with the name on hover.", control: { kind: "switch" } },
  { tab: "ui", scope: "app", path: "ui.spellcheck", label: "Spell check commit messages", control: { kind: "switch" } },
  {
    tab: "ui",
    scope: "app",
    path: "ui.dateFormat",
    label: "Commit dates",
    control: {
      kind: "select",
      options: [
        { value: "relative", label: "Relative (2h, Oct 8)" },
        { value: "date", label: "Date (2026-10-08)" },
        { value: "datetime", label: "Date and time (2026-10-08 14:03)" },
      ],
    },
    keywords: "time format",
  },
  {
    tab: "ui",
    scope: "app",
    path: "ui.zoom",
    label: "Zoom",
    help: "Ctrl+= and Ctrl+- change it too; Ctrl+0 resets.",
    control: {
      kind: "select",
      numeric: true,
      options: [0.7, 0.8, 0.9, 1, 1.1, 1.2, 1.3, 1.5, 1.75, 2].map((z) => ({ value: String(z), label: `${Math.round(z * 100)}%` })),
    },
    keywords: "scale size",
  },

  // Editor (in-app file editor, conflict editor and diffs)
  { tab: "editor", scope: "profile", path: "editor.fontFamily", label: "Font", help: "Blank: Geist Mono, the app's own. Any installed font name works.", control: { kind: "text", placeholder: "Geist Mono" } },
  { tab: "editor", scope: "profile", path: "editor.fontSize", label: "Font size", control: { kind: "number", min: 8, max: 32, suffix: "px" } },
  { tab: "editor", scope: "profile", path: "editor.tabSize", label: "Tab size", control: { kind: "number", min: 1, max: 16, suffix: "spaces" } },
  {
    tab: "editor",
    scope: "profile",
    path: "editor.lineEnding",
    label: "Line endings when saving",
    control: {
      kind: "select",
      options: [
        { value: "keep", label: "Keep what the file has" },
        { value: "lf", label: "LF" },
        { value: "crlf", label: "CRLF" },
      ],
    },
    keywords: "eol crlf lf",
  },
  { tab: "editor", scope: "profile", path: "editor.syntaxHighlighting", label: "Syntax highlighting", help: "In diffs and editors.", control: { kind: "switch" } },
  { tab: "editor", scope: "profile", path: "editor.showLineNumbers", label: "Line numbers in editors", control: { kind: "switch" } },
  { tab: "editor", scope: "profile", path: "editor.wordWrap", label: "Wrap long lines in editors", control: { kind: "switch" } },
  { tab: "editor", scope: "profile", path: "diff.wordWrap", label: "Wrap long lines in diffs", control: { kind: "switch" } },
  { tab: "editor", scope: "profile", path: "diff.ignoreWhitespace", label: "Hide whitespace-only changes in diffs", help: "Lines cannot be picked for staging while this is on.", control: { kind: "switch" }, keywords: "ignore whitespace -w" },
  // In-app terminal
  {
    tab: "terminal",
    scope: "profile",
    path: "cli.shell",
    label: "Shell",
    help: "Used by the next terminal you open.",
    control: { kind: "select", options: SHELL_OPTIONS },
  },
  {
    tab: "terminal",
    scope: "profile",
    path: "cli.fontFamily",
    label: "Font",
    help: IS_WINDOWS ? "Blank: Cascadia Mono, else Consolas. Use a monospaced font." : "Blank: DejaVu Sans Mono, Ubuntu Mono or the system's monospace font. Use a monospaced font.",
    control: { kind: "text", placeholder: IS_WINDOWS ? "Cascadia Mono" : "DejaVu Sans Mono" },
  },
  { tab: "terminal", scope: "profile", path: "cli.fontSize", label: "Font size", control: { kind: "number", min: 8, max: 72, suffix: "px" } },
  { tab: "terminal", scope: "profile", path: "cli.lineHeight", label: "Line height", control: { kind: "number", min: 1, max: 5, step: 0.1 } },
  {
    tab: "terminal",
    scope: "profile",
    path: "cli.cursorStyle",
    label: "Cursor",
    control: {
      kind: "select",
      options: [
        { value: "bar", label: "Bar" },
        { value: "block", label: "Block" },
        { value: "underline", label: "Underline" },
      ],
    },
  },
  { tab: "terminal", scope: "profile", path: "cli.dimWhenUnfocused", label: "Dim the terminal when it is not focused", control: { kind: "switch" } },
  { tab: "ui", scope: "app", path: "graph.avatars", label: "Author initials in the graph", help: "Drawn here from the name; no avatar service is asked.", control: { kind: "switch" }, keywords: "avatar gravatar" },
  { tab: "ui", scope: "app", path: "graph.columns.refs", label: "Graph column: branch and tag", help: "Right-click the graph's column headers for the same choices; drag their edges to resize.", control: { kind: "switch" }, keywords: "columns" },
  { tab: "ui", scope: "app", path: "graph.columns.graph", label: "Graph column: graph", control: { kind: "switch" }, keywords: "columns lanes" },
  { tab: "ui", scope: "app", path: "graph.columns.author", label: "Graph column: author", control: { kind: "switch" }, keywords: "columns" },
  { tab: "ui", scope: "app", path: "graph.columns.date", label: "Graph column: date", control: { kind: "switch" }, keywords: "columns" },
  { tab: "ui", scope: "app", path: "graph.columns.sha", label: "Graph column: SHA", control: { kind: "switch" }, keywords: "columns" },
  {
    tab: "ui",
    scope: "profile",
    path: "fileList.view",
    label: "File lists",
    help: "Changed files of work in progress, commits and comparisons. The view menu above Unstaged has the same choices.",
    control: { kind: "select", options: [{ value: "path", label: "Paths" }, { value: "tree", label: "Folder tree" }] },
    keywords: "tree view folders",
  },
  {
    tab: "ui",
    scope: "profile",
    path: "fileList.sort",
    label: "Sort files by",
    control: { kind: "select", options: [{ value: "path", label: "Path" }, { value: "name", label: "File name" }, { value: "status", label: "Kind of change" }] },
    keywords: "order",
  },
  { tab: "ui", scope: "profile", path: "fileList.showIgnored", label: "Show ignored files in Work in progress", help: "Listed under the staged files; .gitignore still applies to everything else.", control: { kind: "switch" }, keywords: "gitignore" },

  // Updates
  { tab: "updates", scope: "app", path: "update.check", label: "Look for updates", help: "When GitBerserker starts and once every 24 hours: one request to GitHub for the newest release. No account or token is needed.", control: { kind: "switch" } },
  {
    tab: "updates",
    scope: "app",
    path: "update.source",
    label: "Where updates come from",
    help: "Blank: the public releases of b3pio/GitBerserker. Or owner/name of another GitHub repository (a fork; your GitHub connection is used for a private one), or a folder that scripts\\release.ps1 fills.",
    control: { kind: "text", placeholder: "b3pio/GitBerserker", mono: true },
  },

  // Agent Integrations (where the agent was found and the Test button sit below these)
  ...AGENT_OPTIONS,

  // Notifications
  { tab: "notifications", scope: "app", path: "notify.desktop", label: "Desktop notifications", help: "When a fetch, pull or push finishes, or a background fetch brings new commits, while GitBerserker is not in front.", control: { kind: "switch" } },

  // Repository
  {
    tab: "repo-general",
    scope: "repo",
    path: "predict.enabled",
    label: "Conflict watch in this repository",
    help: "Turn it off for repositories where the test merges are too slow.",
    control: { kind: "switch" },
    when: (s) => s.predictEnabled,
  },
  {
    tab: "repo-general",
    scope: "repo",
    path: "encoding.defaultEncoding",
    label: "Text encoding",
    help: "How file contents are read in diffs, blame and the editor, and written when you save. A byte-order mark in a file wins.",
    control: { kind: "select", options: ENCODINGS },
    keywords: "encoding charset utf-8 windows-1252 latin shift_jis",
  },
  { tab: "repo-general", scope: "repo", path: "merge.squash", label: "Squash local merges", help: "Merging a branch stages its changes as one set to commit, instead of making a merge commit.", control: { kind: "switch" } },
  { tab: "repo-commit", scope: "repo", path: "commit.pushAfter", label: "Push after committing", help: "Starting state of the Push box under the commit message.", control: { kind: "switch" } },
  { tab: "repo-commit", scope: "repo", path: "commit.skipHooks", label: "Skip commit hooks", help: "Starting state of the Skip hooks box (git commit --no-verify).", control: { kind: "switch" } },
  { tab: "repo-commit", scope: "repo", path: "template.apply", label: "Start commit messages from the template", help: "An empty message box is filled with the commit template below.", control: { kind: "switch" } },
  { tab: "repo-commit", scope: "repo", path: "template.stripComments", label: "Remove comment lines when committing", help: "Lines starting with # are dropped, as git does for its own editor.", control: { kind: "switch" } },
  {
    tab: "repo-submodules",
    scope: "repo",
    path: "submodules.autoUpdate",
    label: "Keep submodules up to date",
    help: "After a pull, checkout or merge in this repository.",
    control: {
      kind: "select",
      options: [
        { value: "default", label: "As in General preferences" },
        { value: "on", label: "Always" },
        { value: "off", label: "Never" },
      ],
    },
  },

  // Profiles
  { tab: "profiles", scope: "app", path: "gitconfig.sync", label: "Keep my global .gitconfig updated with the profile in use", help: "Writes its author, signing choices and default branch into your global git config. Off: they apply only inside GitBerserker and to repositories you set them on.", control: { kind: "switch" }, keywords: "sync" },

  // SSH (the key tools sit below these)
  { tab: "ssh", scope: "profile", path: "ssh.useAgent", label: "Let ssh choose the key", help: "Uses your ssh agent and ~/.ssh as the command line does. Off: only the key below is offered to servers.", control: { kind: "switch" }, keywords: "agent" },
  {
    tab: "ssh",
    scope: "profile",
    path: "ssh.privateKey",
    label: "Private key",
    control: { kind: "file", placeholder: "~/.ssh/id_ed25519", title: "Private key", extensions: ["*"] },
    when: (s) => !activeProfile(s)?.ssh.useAgent,
  },
  { tab: "ssh", scope: "profile", path: "ssh.useCredentialHelper", label: "Use git's credential helper", help: "Passwords and tokens for HTTPS remotes come from Git Credential Manager. Off: git asks no helper.", control: { kind: "switch" }, keywords: "credential manager https password" },

  // Commit signing (the key picker sits below these)
  {
    tab: "signing",
    scope: "profile",
    path: "signing.format",
    label: "Signature format",
    help: "Blank leaves gpg.format to your git config.",
    control: {
      kind: "select",
      options: [
        { value: "", label: "As git config says" },
        { value: "openpgp", label: "OpenPGP (gpg)" },
        { value: "ssh", label: "SSH key" },
      ],
    },
  },
  {
    tab: "signing",
    scope: "profile",
    path: "signing.commits",
    label: "Sign commits",
    help: "“Git config decides” follows commit.gpgSign.",
    control: {
      kind: "select",
      options: [
        { value: "config", label: "Git config decides" },
        { value: "always", label: "Always" },
        { value: "never", label: "Never" },
      ],
    },
  },
  {
    tab: "signing",
    scope: "profile",
    path: "signing.tags",
    label: "Sign annotated tags",
    help: "“Git config decides” follows tag.gpgSign.",
    control: {
      kind: "select",
      options: [
        { value: "config", label: "Git config decides" },
        { value: "always", label: "Always" },
        { value: "never", label: "Never" },
      ],
    },
  },
  {
    tab: "signing",
    scope: "profile",
    path: "signing.sshKey",
    label: "SSH signing key",
    help: "The public key file, or key:: followed by the key itself.",
    control: { kind: "file", placeholder: "~/.ssh/id_ed25519.pub", title: "Public key", extensions: ["pub"] },
    when: (s) => activeProfile(s)?.signing.format === "ssh",
  },
  { tab: "signing", scope: "profile", path: "signing.gpgProgram", label: "GPG program", help: "Blank: gpg from PATH or git config.", control: { kind: "file", placeholder: "gpg", title: IS_WINDOWS ? "gpg.exe" : "gpg", extensions: PROGRAM_EXTENSIONS }, when: (s) => activeProfile(s)?.signing.format !== "ssh" },
  {
    tab: "signing",
    scope: "profile",
    path: "signing.sshProgram",
    label: "SSH signing program",
    help: "Blank: ssh-keygen.",
    control: { kind: "file", placeholder: "ssh-keygen", title: "Program", extensions: PROGRAM_EXTENSIONS },
    when: (s) => activeProfile(s)?.signing.format === "ssh",
  },
  {
    tab: "signing",
    scope: "profile",
    path: "signing.allowedSignersFile",
    label: "Allowed signers file",
    help: "Used to verify SSH signatures.",
    control: { kind: "file", placeholder: "~/.ssh/allowed_signers", title: "Allowed signers", extensions: ["*"] },
    when: (s) => activeProfile(s)?.signing.format === "ssh",
  },

  // Gitflow start and finish defaults (below the branch settings)
  { tab: "repo-gitflow", scope: "profile", path: "gitflow.startFromCurrent.feature", label: "Start features from the current branch", help: "Off: from develop.", control: { kind: "switch" } },
  { tab: "repo-gitflow", scope: "profile", path: "gitflow.startFromCurrent.release", label: "Start releases from the current branch", help: "Off: from develop.", control: { kind: "switch" } },
  { tab: "repo-gitflow", scope: "profile", path: "gitflow.rebaseOnFinish", label: "Rebase features before finishing", control: { kind: "switch" } },
  { tab: "repo-gitflow", scope: "profile", path: "gitflow.deleteOnFinish.feature", label: "Delete feature branches when finished", control: { kind: "switch" } },
  { tab: "repo-gitflow", scope: "profile", path: "gitflow.deleteOnFinish.release", label: "Delete release branches when finished", control: { kind: "switch" } },
  { tab: "repo-gitflow", scope: "profile", path: "gitflow.deleteOnFinish.hotfix", label: "Delete hotfix branches when finished", control: { kind: "switch" } },
];

/** A preference that lives in git config itself; the row shows which scope's value wins. */
export interface GitOptionDef {
  tab: PrefTab;
  key: string;
  /** Where the row writes. Global needs no repository; local writes the open repository's config. */
  scope: Extract<ConfigScope, "global" | "local">;
  label: string;
  help?: string;
  control: { kind: "bool" } | { kind: "select"; options: { value: string; label: string }[] } | { kind: "folder"; placeholder?: string };
  windowsOnly?: boolean;
  keywords?: string;
}

export const GIT_OPTIONS: GitOptionDef[] = [
  { tab: "general", key: "core.longpaths", scope: "global", label: "Long paths (Windows)", help: "Lets git handle paths longer than 260 characters.", control: { kind: "bool" }, windowsOnly: true },
  {
    tab: "general",
    key: "core.autocrlf",
    scope: "global",
    label: "Line endings",
    help: "How git converts line endings between the repository and your files.",
    control: {
      kind: "select",
      options: [
        { value: "", label: "Not set" },
        { value: "true", label: "true: CRLF in files, LF in the repository" },
        { value: "input", label: "input: LF in the repository, files untouched" },
        { value: "false", label: "false: no conversion" },
      ],
    },
    windowsOnly: true,
    keywords: "crlf lf",
  },
  { tab: "repo-hooks", key: "core.hooksPath", scope: "local", label: "Hooks folder", help: "Where git looks for hooks in this repository and its worktrees. Blank: .git/hooks.", control: { kind: "folder", placeholder: ".git/hooks" } },
];

export function matchesGit(o: GitOptionDef, query: string): boolean {
  const q = query.trim().toLowerCase();
  if (!q) return true;
  return [o.label, o.help ?? "", o.keywords ?? "", o.key].some((t) => t.toLowerCase().includes(q));
}

export function matches(o: OptionDef, query: string): boolean {
  const q = query.trim().toLowerCase();
  if (!q) return true;
  return [o.label, o.help ?? "", o.keywords ?? "", o.path].some((t) => t.toLowerCase().includes(q));
}
