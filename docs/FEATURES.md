# GitBerserker features

What GitBerserker does, area by area. There are no tiers: everything here is in every build.

## Built

| Area | GitBerserker |
|---|---|
| Repositories | Any repository git can open, private and self-hosted included |
| Commit graph, branch and tag pills, column options, hide and solo branches | Drag-and-drop merge, rebase and push |
| Commit search (message, author, SHA, file, changes) | Built in |
| Compare two commits | Ctrl+click a second commit: files between them, diffs, swap direction |
| Staging files, hunks and lines; discard; diff views; ignore whitespace | Plus image diffs and syntax highlighting |
| Edit files in the app | In-app editor; each save is one undo step |
| Merge conflicts | Three-way conflict editor with editable output, whole-file choices |
| Conflict prevention | Conflict watch: in-memory test merges against other branches (local; no teammate sharing) |
| Interactive rebase | Reorder, squash, fixup, reword, drop, edit |
| Undo and redo | Journal of every local operation, per repository |
| Commit composer | You plan by hand or an agent plans through the clipboard or `berserk` |
| Multiple profiles | Profiles with identity, signing, SSH, tools, layout and connections |
| Commit signing (GPG, SSH), key generation | Built in |
| Worktrees, submodules, Git LFS, gitflow | Plus sparse checkout |
| Stashes, partial stashes, patches | Patches created and applied locally |
| Workspaces | Local workspaces with bulk fetch and pull |
| GitHub, GitLab, Bitbucket and Azure DevOps, including Enterprise, self-managed, Data Center and Server | Pull requests in the left panel, check out (forks too), create, open on the web; sign in with GitHub or GitLab in the browser, and git's HTTPS remotes on that server use the connection's sign-in when its git over HTTPS switch is on |
| Clone from an account | File, Clone lists the repositories of each connected account; cloned over HTTPS with the connection's sign-in |
| External merge and diff tools | Known tools per OS are detected, or give your own command line; opened from the conflict view and diffs |
| Launchpad, with pin, snooze and saved views | Your pull requests, review requests and assigned issues or work items across every connected service (Bitbucket Cloud: your own pull requests only); pins, snoozes and saved views kept locally |
| In-app terminal | Built in |
| Automatic updates | From GitHub Releases (this project's, a fork's, or a folder): an Update button, a checked installer, restart |
| Keyboard shortcut editor | Built in |
| Themes, custom themes | Two shipped themes plus any `.jsonc` theme, imported as files or from an `.asar` archive |
| Preferences (General, Profiles, SSH, External Tools, Git Integrations, Agent Integrations, UI, Notifications, Signing, Editor, Terminal, repository settings) | Every option that makes sense for a local client |

## Different on purpose

| Often found elsewhere | Why GitBerserker differs |
|---|---|
| Hosted AI (commit messages, explanations, composer, conflict help) | Needs a vendor's credits. Agent buttons ask the agent you already use instead (Claude Code, Codex CLI, OpenCode, Copilot CLI or a local Ollama: commit message, review, explain commit or conflict, pull request text), and [AGENT-SEAM.md](AGENT-SEAM.md) covers agents driving GitBerserker |
| A vendor CLI and MCP server | `berserk` gives any coding agent the same engine as JSON, and can open views and propose commit messages in the running app |
| Account, licence phone-home, telemetry, crash reporting, experiments | None of it exists here |
| Cloud patches, code suggestions, cloud workspaces, teams, organisations, insights | Need a vendor's servers; local patches and workspaces cover the single-user part |
| Teammate conflict detection | Needs other people's work in progress from a shared server |

## Not built yet

| Area | Note |
|---|---|
| Jira and Trello integrations | Issue trackers other than GitHub, GitLab and Azure DevOps work items are not connected |
