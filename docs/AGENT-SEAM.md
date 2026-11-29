# The agent seam

GitBerserker has no AI service of its own. A coding agent works with it in three ways:

1. **The composer's clipboard.** In Compose commits, "Copy for agent" puts the working changes and
   the plan format on the clipboard. Paste that to any agent or chat, copy its JSON answer, and use
   "Paste plan". The plan fills the composer; nothing is committed until you press Create commits.
2. **Agent buttons.** Write with agent (commit message), Review with agent, Explain with agent (commit
   or conflict) and the pull request dialog's title and description ask the agent chosen under
   Preferences, Agent Integrations, once per press. A CLI agent runs in an empty folder (`agent-work`
   in the settings folder) with your own login; Stop, or the status bar's cancel, ends the process and
   anything it started. Each agent has a Test button that asks it for one word.
3. **`berserk`, the engine on the command line.** An agent (or any script) runs it in a repository
   and reads JSON. It uses the same engine as the app, including the undo journal, so anything it
   does shows up in the app and can be undone there.

## Agents the buttons can ask

One is in use at a time; each keeps its own program, model and effort. "Use my own agent settings"
is off by default: the agent then runs without your instruction files, hooks, MCP servers and config,
so a repository cannot make it do anything but answer. The built-in tools that run commands, read or
write files or fetch from the web stay off either way: turning your own settings on brings back your
instructions, MCP servers and config, never those tools. Every run has a five minute limit.

| Agent | How it runs | Prompt | Answer |
|---|---|---|---|
| Claude Code | `claude -p --output-format json --no-session-persistence --tools= --system-prompt ...`, plus `--safe-mode` unless your own settings are on | stdin | the `result` of the JSON |
| OpenAI Codex CLI | `codex exec --sandbox read-only --skip-git-repo-check --ephemeral --color never --output-last-message FILE --disable shell_tool -c web_search=disabled -c features.NAME=false ... -`, which turns off the shell (the read-only sandbox alone would still let a command read any file), resumable exec, code mode, image viewing, apps, plugins, sub-agents, browser and computer use; plus `--ignore-user-config` unless your own settings are on; a Codex too old to know `shell_tool` refuses to run; effort as `-c model_reasoning_effort=...` | stdin | the last message file, else stdout |
| OpenCode | `opencode run --format json [--model provider/model] <instructions>`; `OPENCODE_CONFIG_CONTENT` always denies every tool, by name and by `*`, for the run and its `build` and `plan` agents, and is merged over your own config, so your providers and keys still load | the material on stdin, which OpenCode appends to the message | the text events of the last step; an `error` event is shown as the error |
| GitHub Copilot CLI | `copilot -s --no-color --no-auto-update --no-ask-user --deny-tool=shell --deny-tool=write --deny-tool=read --deny-tool=url --deny-tool=memory`, plus `--no-custom-instructions --disable-builtin-mcps` unless your own settings are on; no tool permission is granted | `-p` for a real executable and a prompt that fits a command line, else stdin (npm's `.cmd` and `.ps1` shims) | stdout, with any usage summary cut off |
| Ollama | `POST /api/chat` at the address in the settings (this computer by default), with `stream: false` and an `options.num_ctx` that fits the whole prompt, so Ollama does not cut it; no proxy, no redirects | system and user messages | `message.content`, without a leading thinking block |

Programs are looked up on PATH, then where each CLI usually installs itself; on Windows `.exe`, `.cmd`
and `.ps1` (run through Windows PowerShell) all count. Arguments are passed as a list, never through a
shell string. The Ollama model list in Preferences comes from `GET /api/tags`.

## `berserk`

```
berserk <command> [--repo PATH] [options]
```

`--repo` defaults to the current folder. Output is always JSON on stdout. Exit code 0 means success,
1 means an error printed as `{"error": "...", "kind": "git|io|json|cancelled|message", "stderr": ...}`,
2 means the arguments were wrong.

| Command | Does |
|---|---|
| `doctor` | git path and version, the minimum version, the repository's state, and `"telemetry": "none"` |
| `status` | staged, unstaged, untracked and conflicted files, branch and upstream |
| `log [-n N]` | recent commits (default 30) |
| `units [--untracked]` | the composer snapshot: a token and numbered units |
| `compose --plan FILE\|- [--dry-run]` | builds commits from a plan |
| `predict [--target REF]... [--no-wip]` | test-merges your branch (and work in progress) against other branches |
| `conflicts` | conflicted files with their three-way chunks |
| `resolve --path P (--file F\|-)` | writes the resolved text of a conflicted file and stages it |
| `resolve --path P --choice ours\|theirs\|keep\|delete` | resolves a whole file one way |
| `rebase-plan --base REV\|--root` | the commits an interactive rebase would replay |
| `rebase (--base REV\|--root) --steps FILE\|-` | runs an interactive rebase |
| `undo [--list]` | undoes GitBerserker's last action, or lists the journal |
| `stage --path P...`, `unstage --path P...` | stages or unstages files (paths inside the repository only) and prints the status |
| `open [--commit REV] [--diff PATH]` | shows the repository in GitBerserker, at a commit or a file's changes; a running window is reused |
| `propose-commit (--message TEXT \| --file FILE \| -)` | offers a commit message in GitBerserker's commit box; it waits there until the user uses or dismisses it |
| `themes [--resolve ID]` | the UI themes, or one theme's CSS variables |

`GITBERSERKER_GIT` picks the git executable; `GITBERSERKER_CONFIG_DIR` the settings folder (for `themes`);
`GITBERSERKER_APP` the GitBerserker program for `open` and `propose-commit` (otherwise the one next to
`berserk`, or the installed one).

## Handing work to the user

The agent prepares, the user commits: `berserk stage` the files that belong together, `berserk
propose-commit --message ...` for them, and `berserk open --diff <file>` or `--commit <rev>` to show
what to look at. GitBerserker takes these requests in its open window (a second start hands its
arguments over through a local pipe; nothing listens on the network). A proposed message shows above
the commit box with Use it and Dismiss; it never commits by itself.

## Splitting work into commits

`berserk units` returns:

```json
{
  "token": "<HEAD sha>:<work tree sha>",
  "base": "<HEAD sha>",
  "workTree": "<tree sha>",
  "includeUntracked": false,
  "units": [
    { "index": 0, "path": "src/a.rs", "status": "M", "wholeFile": false, "binary": false,
      "header": "@@ -10,6 +10,8 @@ fn main", "additions": 2, "deletions": 0,
      "lines": [{ "kind": "+", "oldNo": null, "newNo": 12, "text": "..." }] }
  ]
}
```

A unit is one hunk, or a whole file for additions, deletions, binary files, submodules and mode
changes. Answer with a plan:

```json
{
  "token": "<the token from units>",
  "commits": [
    { "message": "Summary line\n\nWhy the change was made.", "units": [0, 2] },
    { "message": "Second commit", "units": [1] }
  ]
}
```

Rules: commits are created in the order given, each on top of the previous one; a unit index may
appear in at most one commit; units left out stay as uncommitted changes. A plan made for another
token (the branch moved or the files changed since) is refused.

`berserk compose --plan plan.json` rebuilds each commit's files from HEAD plus the chosen hunks with
exact line arithmetic, proves that the commits plus the leftover units reproduce the working tree byte
for byte, and only then moves the branch. It prints `{"commits": [<sha>...], "leftoverUnits": N}`.
`--dry-run` writes the objects without moving any ref. One undo in the app (or `berserk undo`) takes
the whole composition back.

## Conflicts

`berserk conflicts` lists each conflicted file with the blobs of its three sides (`base`, `ours`,
`theirs`), its `chunks` (shared text, and the ours and theirs halves of each conflict), its line
endings, and `wholeFileOnly` with a `reason` when only a whole-file choice is possible (binary files,
text that is not UTF-8, deleted on one side). Write the resolved content to stdin or a file and run
`berserk resolve --path <path> --file -`; line endings and the final newline follow the original.
`--choice` takes one side for the whole file, keeps the file as it is (`keep`), or deletes it.

## Interactive rebase

`berserk rebase-plan --base <rev>` returns the commits after `<rev>` with their full messages. Send
back steps, oldest first:

```json
[
  { "action": "pick", "sha": "<sha>" },
  { "action": "reword", "sha": "<sha>", "message": "New message" },
  { "action": "squash", "sha": "<sha>", "message": "Combined message" },
  { "action": "fixup", "sha": "<sha>" },
  { "action": "drop", "sha": "<sha>" },
  { "action": "edit", "sha": "<sha>" }
]
```

`berserk rebase --base <rev> --steps -` runs it with autostash and returns the outcome; when it
stops on a conflict, use `conflicts` and `resolve`, then continue from the app.

## Conflict watch

`berserk predict` test-merges the current branch, with or without work in progress (`--no-wip`),
against the branches given with `--target`, or against recently active branches when none are given.
Nothing in the repository changes: the merges happen in memory with `git merge-tree`.
