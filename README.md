<h1 align="center">GitBerserker</h1>

<p align="center">
  <strong>A fully featured Berserker for Git forged to slay the Kraken: 'Advanced' level features with no paywall, no telemetry and no mercy.</strong>
</p>

<p align="center">
  <a href="https://github.com/b3pio/GitBerserker/releases/latest"><img alt="Latest release" src="https://img.shields.io/github/v/release/b3pio/GitBerserker?label=release"></a>
  <a href="https://github.com/b3pio/GitBerserker/actions/workflows/release.yml"><img alt="Release workflow" src="https://img.shields.io/github/actions/workflow/status/b3pio/GitBerserker/release.yml?label=Release&logo=github"></a>
  <a href="https://github.com/b3pio/GitBerserker/releases"><img alt="Downloads" src="https://img.shields.io/github/downloads/b3pio/GitBerserker/total"></a>
  <a href="LICENSE"><img alt="License: GPL-3.0-or-later" src="https://img.shields.io/badge/license-GPL--3.0--or--later-blue"></a>
  <br>
  <img alt="Windows and Linux desktop" src="https://img.shields.io/badge/Windows%20%C2%B7%20Linux-desktop-0078D4">
  <img alt="Built with Rust and Tauri" src="https://img.shields.io/badge/built%20with-Rust%20%2B%20Tauri-24C8DB?logo=tauri&logoColor=white">
  <img alt="No telemetry" src="https://img.shields.io/badge/telemetry-none-brightgreen">
  <img alt="No paywall" src="https://img.shields.io/badge/paywall-none-brightgreen">
</p>

A fast, private desktop git client for Windows and Linux, and a free, open-source alternative to GitKraken.
It has the tools of a professional git client (commit graph, line staging, conflict editor, interactive
rebase, pull requests) and none of the accounts, telemetry, licence checks or paywalls. The engine is Rust
and drives the real `git` command line; the interface is React in a Tauri window.

<p align="center">
  <img alt="The commit graph with branches, remotes and stashes on the left and work in progress on the right" src="docs/screenshots/graph.png" width="900">
  <br>
  <em>Branches, history and your work in progress in one view.</em>
</p>

<table>
  <tr>
    <td width="50%"><img alt="Split diff with line staging" src="docs/screenshots/staging.png"></td>
    <td width="50%"><img alt="The commit composer splitting work into several commits" src="docs/screenshots/composer.png"></td>
  </tr>
  <tr>
    <td align="center"><em>Stage single lines or hunks in a unified or split diff.</em></td>
    <td align="center"><em>Split your work into several commits with the composer.</em></td>
  </tr>
</table>

## Features

- **Commit graph and history.** A virtualised graph with lanes, branch and tag pills, stashes and work in
  progress; hide or solo branches; drag a branch onto another to merge, rebase or push; compare two commits;
  search by message, author, SHA, file or changed text; file history and blame.
- **Staging.** Stage or discard files, hunks or single lines; unified or split diffs with syntax
  highlighting; image diffs; edit files in place; per-repository text encodings.
- **Commits.** Templates, amend, signing with OpenPGP or SSH keys (and a key generator), and a commit
  composer that splits your work into several commits.
- **Conflicts and rebase.** A three-way conflict editor, conflict watch (test merges against other branches
  before you merge), and an interactive rebase editor: reorder, squash, fixup, reword, drop, edit.
- **Undo and redo** for every local operation, journalled per repository.
- **Repository tools.** Git LFS (track, lock, fetch, prune), submodules, worktrees, git-flow, sparse
  checkout, patches, remotes and partial stashes.
- **Several repositories.** Tabs, workspaces with bulk fetch and pull, and Launchpad: your pull requests,
  review requests and assigned issues across every connected service.
- **Git Integrations.** GitHub, GitLab, GitLab Self-Managed, Bitbucket and Azure DevOps (Enterprise, Data
  Center and Server editions too): pull requests in the side panel, check out (forks included), create
  them, open things on the web. Sign in with GitHub or GitLab in the browser, or paste a token; with Use
  this connection for git over HTTPS on, git's HTTPS remotes on that server use the same sign-in.
- **Clone from your account.** File, Clone lists the repositories of each connected account.
- **Agent Integrations.** Write a commit message, review changes, explain a commit or a conflict, or draft a
  pull request with the coding agent you already use: Claude Code, Codex, OpenCode, Copilot CLI or a local
  Ollama. GitBerserker has no AI service of its own. A CLI agent runs with no tools, in an empty folder,
  and only when you press a button. [docs/AGENT-SEAM.md](docs/AGENT-SEAM.md) also covers the `berserk`
  command line tool that lets an agent drive GitBerserker.
- **External merge and diff tools.** Known tools are detected for your OS, or give your own command line.
- **Themes.** Two built-in themes and any `.jsonc` theme file you import. It can also read every theme
  inside another app's `.asar` theme archive.
- **Built-in updates** from GitHub Releases.
- Also: an in-app terminal, a command palette, editable shortcuts, profiles (identity, signing, SSH, tools,
  layout and connections per profile), zoom and desktop notifications.

See [docs/FEATURES.md](docs/FEATURES.md) for the full list.

## Install

Download the newest release from the [Releases page](https://github.com/b3pio/GitBerserker/releases/latest):

| System | File |
|---|---|
| Windows 10 or 11 | `GitBerserker_<version>_x64-setup.exe` (installs for the current user, no admin rights needed) |
| Any Linux | `GitBerserker_<version>_amd64.AppImage` (make it executable and run it) |
| Debian, Ubuntu and relatives | `GitBerserker_<version>_amd64.deb` |
| Fedora, openSUSE and relatives | `GitBerserker-<version>-1.x86_64.rpm` |

GitBerserker needs git 2.38 or newer on the PATH. On Linux, saving sign-ins needs a Secret Service keyring,
which GNOME, KDE, Cinnamon and Xfce desktops already run.

GitBerserker updates itself: when a newer release is out, an **Update to x.y.z** button appears in the
title bar. It downloads the installer, checks its digest, installs it and restarts. The AppImage replaces
its own file; a `.deb` or `.rpm` install opens the new package in the system's software installer.

## Privacy

- No telemetry, analytics, crash reporter, avatar service or licence server.
- No GitBerserker account. Nothing is sent anywhere unless you do something that needs it.
- Tokens are kept in the OS keyring (Windows Credential Manager, or the Secret Service on Linux), never
  in the settings file, a command line or an environment variable. When git needs a login for a connected
  server, it asks GitBerserker, which reads the token from the keyring at that moment.

What talks to the network, and when:

| Connection | When |
|---|---|
| Your git remotes | Fetch, pull, push, clone, LFS and submodule transfers, and the optional background fetch (off by default) |
| GitHub, GitLab, Bitbucket or Azure DevOps | When you connect an account, load pull requests or Launchpad, create a pull request or clone from an account; renewing a short-lived sign-in when it is needed |
| GitHub, for updates | When GitBerserker starts and once every 24 hours, one request for the newest release. Turn it off under Preferences, Updates, "Look for updates" |
| The agent you chose | Only when you press an agent button or Test |
| Your web browser | Links and "Open on ..." items you click |

"Sign in with GitHub" and "Sign in with GitLab" use GitBerserker's public OAuth apps, which have no client
secret. Under "Use my own OAuth app" you can use an app of your own instead, which GitHub Enterprise and
GitLab Self-Managed need. `src-tauri/tests/privacy.rs` fails the build if a network library, tracker,
browser request or looser Content-Security-Policy sneaks in.

## Where things are kept

| What | Where |
|---|---|
| Settings, profiles, workspaces | `%APPDATA%\com.gitberserker.desktop\` on Windows, `~/.config/com.gitberserker.desktop/` on Linux (`GITBERSERKER_CONFIG_DIR` overrides it) |
| Themes | `themes/*.jsonc` in that folder |
| Undo journal and composer data | `.git/gitberserker/` inside each repository |
| Tokens | The OS keyring, service `GitBerserker` |

Nothing writes your global `~/.gitconfig` unless you turn on "Keep my global .gitconfig updated with the
profile in use" under Profiles.

## Themes

A theme is a `.jsonc` file (JSON with comments) with a `meta` block (`name`, `scheme`: `dark` or `light`)
and `themeValues` sections of colours. Values can refer to each other (`@red`) and use LESS-style colour
functions such as `lighten`, `darken`, `fade` and `mix`; a theme only needs the values it changes. Use
**Import themes...** in the theme picker to add `.jsonc` files, or every theme inside an `.asar` archive.
The built-in themes in `src-tauri/crates/berserker-core/src/builtin_themes/` are a good starting point.

## Building from source

You need:

- a current stable [Rust](https://rustup.rs) toolchain
- Node 22 and pnpm 10
- git 2.38 or newer
- on Windows: WebView2 (part of Windows 10 and 11)
- on Linux: the WebKitGTK and build libraries, for example on Ubuntu 22.04 or newer:

  ```sh
  sudo apt-get install build-essential pkg-config file patchelf libfuse2 libwebkit2gtk-4.1-dev \
    libayatana-appindicator3-dev librsvg2-dev libxdo-dev libssl-dev libdbus-1-dev
  ```

Then:

```sh
pnpm install
pnpm tauri dev                                  # development window with hot reload
pnpm tauri build                                # Windows: release build and the setup program
pnpm tauri build --bundles appimage,deb,rpm     # Linux: AppImage, .deb and .rpm
```

The packages land in `src-tauri/target/release/bundle/`. The `berserk` command line tool builds with
`cargo build --release -p berserker-core` in `src-tauri`.

Optional build-time settings:

| Variable | Effect |
|---|---|
| `GITBERSERKER_UPDATE_SOURCE` | The repository (`owner/name`) or folder this build checks for updates |
| `GITBERSERKER_GITHUB_CLIENT_ID`, `GITBERSERKER_GITLAB_CLIENT_ID` | Your own OAuth apps behind "Sign in with GitHub" and "Sign in with GitLab", for a fork; unset, the project's apps are used |

Releases are made with `scripts/release.ps1` (sets the version, commits and tags) and
`.github/workflows/release.yml`, which builds every package for a pushed `v*` tag and publishes them.

## Contributing

Issues and pull requests are welcome. Before you send a change, run the checks:

```sh
cd src-tauri
cargo test -p berserker-core     # engine: unit and integration tests on scratch repositories
cargo test -p gitberserker       # app: settings, tools, integrations
cd ..
pnpm exec tsc --noEmit -p tsconfig.json
pnpm exec vite build
```

On Windows, the UI tests in `scripts/` drive a release build over the Chrome DevTools Protocol, always on
throwaway fixture repositories in a scratch folder (`GB_SCRATCH`, or `gitberserker-scratch` in the temp
folder). A window started with a scratch config folder keeps its own settings, single-instance pipe and
keyring entries, so it runs beside an installed copy without touching it:

```powershell
.\scripts\launch.ps1                                   # release build, scratch settings, DevTools on port 9340
node scripts\cdp-driver.mjs scripts\ui-actions.mjs     # stage, commit, undo, merge, resolve, rebase, compose
node scripts\cdp-driver.mjs scripts\ui-tour.mjs        # screenshots of the main views
```

The other `scripts/ui-*.mjs` files cover hosting, layout, agents, the `berserk` bridge, sign-in, updates,
themes and the window. Never point them at a real repository.

Layout of the code:

```
src/                              React interface (components, store, API bindings, settings registry)
src-tauri/src/                    Tauri commands, settings, integrations, updater, terminal
src-tauri/crates/berserker-core/  the engine: git runner, graph, staging, undo, composer, rebase, conflicts
  src/bin/berserk.rs              the JSON command line tool
docs/                             feature list and the agent seam
scripts/                          fixtures, release script and UI tests
```

## License

GitBerserker is free software under the [GNU General Public License v3.0 or later](LICENSE).
You may use, study, share and change it; copies you distribute, changed or not, must stay under the same
license with their source available.
