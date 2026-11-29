//! Settings model v2.
//!
//! Three scopes live in one file. App settings sit at the top level: the flat keys of the first
//! version keep their names, newer options are grouped. Profile settings live in the profile bundle
//! (`profiles[]`, chosen by `activeProfile`), repository settings in `repoSettings`, keyed by the
//! path the tab uses. The scope-aware registry on the UI side addresses all three with plain key
//! paths, which `apply_patch` merges and validates.

use berserker_core::encoding::TextEncoding;
use berserker_core::hosting::{Provider, GITLAB_COM};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

pub const VERSION: u32 = 2;

pub const TOOL_NONE: &str = "none";
pub const TOOL_DETECTED: &str = "detected";
pub const TOOL_CUSTOM: &str = "custom";
pub const TOOL_GIT_CONFIG: &str = "gitConfig";
pub const TOOL_USE_MERGE: &str = "mergeTool";

const TOAST_POSITIONS: [&str; 4] = ["bottom-left", "bottom-right", "top-left", "top-right"];

// ---------------------------------------------------------------- app groups

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct GraphColumns {
    pub refs: bool,
    pub graph: bool,
    pub author: bool,
    pub date: bool,
    pub sha: bool,
}

impl Default for GraphColumns {
    fn default() -> Self {
        GraphColumns { refs: true, graph: true, author: true, date: true, sha: true }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct GraphSettings {
    /// Load the whole history; `graphLimit` is then ignored.
    pub show_all: bool,
    /// Load the next part of the history when the list reaches its end.
    pub lazy_load: bool,
    /// Initials of the author beside the name; made locally, no avatar service.
    pub avatars: bool,
    /// Which columns show. The commit message always does.
    pub columns: GraphColumns,
}

impl Default for GraphSettings {
    fn default() -> Self {
        GraphSettings { show_all: false, lazy_load: true, avatars: true, columns: GraphColumns::default() }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct ActivityLogSettings {
    /// Show read-only commands in the command log.
    pub include_reads: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct NotifySettings {
    /// OS notifications for things that finish while the window is in the background.
    pub desktop: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct UiSettings {
    /// `top-left`, `top-right`, `bottom-left` or `bottom-right`.
    pub toast_position: String,
    pub show_toolbar_labels: bool,
    pub spellcheck: bool,
    /// Commit dates: `relative` (2h, Oct 8), `date` (2026-10-08) or `datetime` (2026-10-08 14:03).
    pub date_format: String,
    /// Window zoom, 0.5 to 2.
    pub zoom: f64,
}

impl Default for UiSettings {
    fn default() -> Self {
        UiSettings { toast_position: "bottom-left".into(), show_toolbar_labels: true, spellcheck: true, date_format: "relative".into(), zoom: 1.0 }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct EditorProfile {
    /// Blank = the app's monospace font.
    pub font_family: String,
    pub font_size: u32,
    pub tab_size: u32,
    /// `keep` (what the file has), `lf` or `crlf`, for saved files.
    pub line_ending: String,
    pub syntax_highlighting: bool,
    pub show_line_numbers: bool,
    pub word_wrap: bool,
}

impl Default for EditorProfile {
    fn default() -> Self {
        EditorProfile { font_family: String::new(), font_size: 12, tab_size: 4, line_ending: "keep".into(), syntax_highlighting: true, show_line_numbers: true, word_wrap: false }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct DiffProfile {
    /// Leave out changes that only touch whitespace (view only; staging uses the exact diff).
    pub ignore_whitespace: bool,
    pub word_wrap: bool,
}

/// The In-App Terminal's shell choices; the first is the default. `default` on Linux is the login shell.
pub const SHELLS: &[&str] = if cfg!(windows) { &["powershell", "pwsh", "cmd", "git-bash"] } else { &["default", "bash", "zsh", "fish"] };

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct CliProfile {
    /// One of [`SHELLS`].
    pub shell: String,
    /// Blank = the app's monospace font.
    pub font_family: String,
    pub font_size: u32,
    pub line_height: f64,
    /// `block`, `underline` or `bar`.
    pub cursor_style: String,
    pub dim_when_unfocused: bool,
    /// Height of the terminal panel in pixels.
    pub panel_height: u32,
}

impl Default for CliProfile {
    fn default() -> Self {
        CliProfile { shell: SHELLS[0].into(), font_family: String::new(), font_size: 12, line_height: 1.2, cursor_style: "bar".into(), dim_when_unfocused: true, panel_height: 260 }
    }
}

/// Sizes of the side panels and the left panel's sections.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct LayoutProfile {
    pub sidebar_width: u32,
    pub sidebar_collapsed: bool,
    pub right_width: u32,
    /// Left panel sections that start closed, and sections not shown at all.
    pub closed_sections: Vec<String>,
    pub hidden_sections: Vec<String>,
}

pub const SIDEBAR_SECTIONS: [&str; 7] = ["branches", "remotes", "pulls", "tags", "stashes", "worktrees", "submodules"];

impl Default for LayoutProfile {
    fn default() -> Self {
        LayoutProfile { sidebar_width: 248, sidebar_collapsed: false, right_width: 380, closed_sections: vec!["tags".into()], hidden_sections: Vec::new() }
    }
}

/// How file lists (work in progress, commits, comparisons) are laid out.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct FileListProfile {
    /// `path`, `name` or `status`.
    pub sort: String,
    /// `path` (flat list of paths) or `tree` (folders).
    pub view: String,
    pub show_ignored: bool,
}

impl Default for FileListProfile {
    fn default() -> Self {
        FileListProfile { sort: "path".into(), view: "path".into(), show_ignored: false }
    }
}

/// Servers and account names of the hosting connections. The tokens are in Credential Manager.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct IntegrationsProfile {
    pub github_host: String,
    pub github_user: String,
    /// Client id of the user's own GitHub OAuth app, for signing in through the browser. Not a secret.
    pub github_client_id: String,
    /// git over HTTPS to the GitHub host uses the connection's token instead of asking.
    pub github_git_auth: bool,
    /// Always gitlab.com; a server of its own is the Self-Managed connection.
    pub gitlab_host: String,
    pub gitlab_user: String,
    /// Client id of the user's own gitlab.com OAuth app, in place of the built-in one. Not a secret.
    pub gitlab_client_id: String,
    /// Off when missing: a token pasted before git sign-in existed may only read the API.
    pub gitlab_git_auth: bool,
    /// A self-managed GitLab, with its context path if it has one.
    pub gitlab_self_host: String,
    pub gitlab_self_user: String,
    /// Client id of an OAuth app on the self-managed instance, for signing in through the browser.
    pub gitlab_self_client_id: String,
    pub gitlab_self_git_auth: bool,
    /// Atlassian account email for an API token (Basic auth); blank = the token is an access token (Bearer).
    pub bitbucket_login: String,
    pub bitbucket_user: String,
    pub bitbucket_git_auth: bool,
    pub bitbucket_server_host: String,
    pub bitbucket_server_user: String,
    pub bitbucket_server_git_auth: bool,
    /// `dev.azure.com/<organisation>`, or a server with its collection.
    pub azure_host: String,
    pub azure_user: String,
    pub azure_git_auth: bool,
}

impl Default for IntegrationsProfile {
    fn default() -> Self {
        IntegrationsProfile {
            github_host: "github.com".into(),
            github_user: String::new(),
            github_client_id: String::new(),
            github_git_auth: true,
            gitlab_host: GITLAB_COM.into(),
            gitlab_user: String::new(),
            gitlab_client_id: String::new(),
            gitlab_git_auth: false,
            gitlab_self_host: String::new(),
            gitlab_self_user: String::new(),
            gitlab_self_client_id: String::new(),
            gitlab_self_git_auth: false,
            bitbucket_login: String::new(),
            bitbucket_user: String::new(),
            bitbucket_git_auth: false,
            bitbucket_server_host: String::new(),
            bitbucket_server_user: String::new(),
            bitbucket_server_git_auth: false,
            azure_host: String::new(),
            azure_user: String::new(),
            azure_git_auth: false,
        }
    }
}

impl IntegrationsProfile {
    pub fn host(&self, p: Provider) -> &str {
        match p {
            Provider::Github => &self.github_host,
            Provider::Gitlab => GITLAB_COM,
            Provider::GitlabSelfManaged => &self.gitlab_self_host,
            Provider::Bitbucket => "bitbucket.org",
            Provider::BitbucketServer => &self.bitbucket_server_host,
            Provider::Azure => &self.azure_host,
        }
    }

    pub fn user(&self, p: Provider) -> &str {
        match p {
            Provider::Github => &self.github_user,
            Provider::Gitlab => &self.gitlab_user,
            Provider::GitlabSelfManaged => &self.gitlab_self_user,
            Provider::Bitbucket => &self.bitbucket_user,
            Provider::BitbucketServer => &self.bitbucket_server_user,
            Provider::Azure => &self.azure_user,
        }
    }

    /// The login sent with the token, where the service needs one.
    pub fn login(&self, p: Provider) -> &str {
        if p == Provider::Bitbucket {
            &self.bitbucket_login
        } else {
            ""
        }
    }

    pub fn set(&mut self, p: Provider, host: String, user: String) {
        match p {
            Provider::Github => (self.github_host, self.github_user) = (host, user),
            Provider::Gitlab => (self.gitlab_host, self.gitlab_user) = (GITLAB_COM.into(), user),
            Provider::GitlabSelfManaged => (self.gitlab_self_host, self.gitlab_self_user) = (host, user),
            Provider::Bitbucket => self.bitbucket_user = user,
            Provider::BitbucketServer => (self.bitbucket_server_host, self.bitbucket_server_user) = (host, user),
            Provider::Azure => (self.azure_host, self.azure_user) = (host, user),
        }
    }

    /// Client id of the user's own OAuth app for browser sign-in; blank for the built-in app, or none.
    pub fn own_client_id(&self, p: Provider) -> &str {
        match p {
            Provider::Github => &self.github_client_id,
            Provider::Gitlab => &self.gitlab_client_id,
            Provider::GitlabSelfManaged => &self.gitlab_self_client_id,
            _ => "",
        }
    }

    /// git over HTTPS to the connection's host signs in with its token.
    pub fn git_auth(&self, p: Provider) -> bool {
        match p {
            Provider::Github => self.github_git_auth,
            Provider::Gitlab => self.gitlab_git_auth,
            Provider::GitlabSelfManaged => self.gitlab_self_git_auth,
            Provider::Bitbucket => self.bitbucket_git_auth,
            Provider::BitbucketServer => self.bitbucket_server_git_auth,
            Provider::Azure => self.azure_git_auth,
        }
    }

    pub fn set_git_auth(&mut self, p: Provider, on: bool) {
        *match p {
            Provider::Github => &mut self.github_git_auth,
            Provider::Gitlab => &mut self.gitlab_git_auth,
            Provider::GitlabSelfManaged => &mut self.gitlab_self_git_auth,
            Provider::Bitbucket => &mut self.bitbucket_git_auth,
            Provider::BitbucketServer => &mut self.bitbucket_server_git_auth,
            Provider::Azure => &mut self.azure_git_auth,
        } = on;
    }

    /// Before GitLab Self-Managed had a connection of its own, a server of one was the GitLab connection's.
    /// Its token is kept under the same name, so moving the host and user carries the connection over.
    fn split_gitlab(&mut self) {
        let host = self.gitlab_host.trim().trim_end_matches('/').to_ascii_lowercase();
        if host.is_empty() || host == GITLAB_COM {
            self.gitlab_host = GITLAB_COM.into();
            return;
        }
        if self.gitlab_self_host.is_empty() {
            self.gitlab_self_host = host;
            self.gitlab_self_user = std::mem::take(&mut self.gitlab_user);
        }
        self.gitlab_host = GITLAB_COM.into();
        self.gitlab_user.clear();
    }

    /// Self-hosted servers to recognise in remote URLs.
    pub fn servers(&self) -> Vec<(Provider, String)> {
        [Provider::Github, Provider::GitlabSelfManaged, Provider::BitbucketServer, Provider::Azure].into_iter().map(|p| (p, self.host(p).to_string())).filter(|(_, h)| !h.is_empty()).collect()
    }
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct WindowState {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub maximized: bool,
    pub fullscreen: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct WindowSettings {
    /// Saved when the window closes, restored at launch.
    pub state: Option<WindowState>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct GitconfigSettings {
    /// Off: nothing is written to `~/.gitconfig` on the user's behalf.
    pub sync: bool,
}

// ---------------------------------------------------------------- profile bundle

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct GeneralProfile {
    pub remember_tabs: bool,
}

impl Default for GeneralProfile {
    fn default() -> Self {
        GeneralProfile { remember_tabs: true }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct EditorTool {
    /// `none`, `detected` (one of the known editors, named by `name`) or `custom` (`path`).
    pub kind: String,
    pub name: String,
    pub path: String,
    /// Arguments to open a file; `$REPO_PATH` and `$FILE_PATH` are replaced. Blank = the editor's default.
    pub file_args: String,
    /// Arguments to open the repository folder; `$REPO_PATH` is replaced. Blank = the editor's default.
    pub repo_args: String,
}

impl Default for EditorTool {
    fn default() -> Self {
        EditorTool { kind: TOOL_DETECTED.into(), name: "code".into(), path: String::new(), file_args: String::new(), repo_args: String::new() }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct TerminalTool {
    pub kind: String,
    pub name: String,
    pub path: String,
    /// Arguments for a custom terminal; `%d` is replaced by the folder to open.
    pub args: String,
}

impl Default for TerminalTool {
    fn default() -> Self {
        let name = if cfg!(windows) { "wt" } else { "x-terminal-emulator" };
        TerminalTool { kind: TOOL_DETECTED.into(), name: name.into(), path: String::new(), args: String::new() }
    }
}

/// A merge or diff tool: `none`, `gitConfig` (git's `merge.tool` / `diff.tool`), `mergeTool` (the diff
/// tool only: whatever the merge tool is), `detected` (a known tool, named by `name`) or `custom` (`path`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct CompareTool {
    pub kind: String,
    pub name: String,
    pub path: String,
    /// Command-line template; blank = the tool's own. Merges replace `$BASE`, `$LOCAL`, `$REMOTE` and
    /// `$MERGED`, diffs `$LOCAL`, `$REMOTE` and `$MERGED` (the file in the repository).
    pub args: String,
}

impl CompareTool {
    fn with_kind(kind: &str) -> Self {
        CompareTool { kind: kind.into(), name: String::new(), path: String::new(), args: String::new() }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct ToolsSettings {
    pub editor: EditorTool,
    pub terminal: TerminalTool,
    pub merge_tool: CompareTool,
    pub diff_tool: CompareTool,
}

impl Default for ToolsSettings {
    fn default() -> Self {
        ToolsSettings { editor: EditorTool::default(), terminal: TerminalTool::default(), merge_tool: CompareTool::with_kind(TOOL_GIT_CONFIG), diff_tool: CompareTool::with_kind(TOOL_USE_MERGE) }
    }
}

impl Default for CompareTool {
    fn default() -> Self {
        CompareTool::with_kind(TOOL_GIT_CONFIG)
    }
}

/// `config` leaves the decision to git config; `always` and `never` are passed with `-c` on every command.
pub const SIGN_CHOICES: [&str; 3] = ["config", "always", "never"];

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct SigningProfile {
    /// Blank = git config decides; `openpgp` or `ssh` = passed as `gpg.format`.
    pub format: String,
    /// Public key file or `key::` literal used when the format is ssh. The OpenPGP key is `Profile::signing_key`.
    pub ssh_key: String,
    pub gpg_program: String,
    pub ssh_program: String,
    pub allowed_signers_file: String,
    pub commits: String,
    pub tags: String,
}

impl Default for SigningProfile {
    fn default() -> Self {
        SigningProfile {
            format: String::new(),
            ssh_key: String::new(),
            gpg_program: String::new(),
            ssh_program: String::new(),
            allowed_signers_file: String::new(),
            commits: "config".into(),
            tags: "config".into(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct SshProfile {
    /// On: git's ssh finds keys itself (agent, ~/.ssh). Off: `private_key` is the only key offered.
    pub use_agent: bool,
    pub private_key: String,
    /// Off: commands run with an empty `credential.helper`, so git asks no helper for passwords.
    pub use_credential_helper: bool,
}

impl Default for SshProfile {
    fn default() -> Self {
        SshProfile { use_agent: true, private_key: String::new(), use_credential_helper: true }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct GitProfile {
    /// First branch of repositories created here; blank = git's `init.defaultBranch`, else main.
    pub default_branch: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct SubmodulesProfile {
    /// Update submodules after a pull, checkout or merge. Off by default: it can clone.
    pub auto_update: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct FlowKinds {
    pub feature: bool,
    pub release: bool,
    pub hotfix: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct GitflowProfile {
    /// Start features and releases from the current branch instead of develop.
    pub start_from_current: FlowKinds,
    pub rebase_on_finish: bool,
    pub delete_on_finish: FlowKinds,
}

impl Default for GitflowProfile {
    fn default() -> Self {
        GitflowProfile {
            start_from_current: FlowKinds { feature: false, release: false, hotfix: false },
            rebase_on_finish: false,
            delete_on_finish: FlowKinds { feature: true, release: true, hotfix: true },
        }
    }
}

impl Default for FlowKinds {
    fn default() -> Self {
        FlowKinds { feature: false, release: false, hotfix: false }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct RepoInit {
    /// Parent folder last used to clone into or to create a repository in.
    pub last_path: String,
    /// Folder the "open a repository" picker last returned a repository from.
    pub last_open_path: String,
    /// Folder new clones go in; blank: the one last cloned into.
    pub clone_path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Profile {
    pub id: String,
    pub name: String,
    /// Author identity this profile applies to a repository from the Identity dialog.
    pub user_name: String,
    pub user_email: String,
    pub signing_key: Option<String>,
    pub general: GeneralProfile,
    pub tools: ToolsSettings,
    pub repo_init: RepoInit,
    pub signing: SigningProfile,
    pub ssh: SshProfile,
    pub git: GitProfile,
    pub submodules: SubmodulesProfile,
    pub gitflow: GitflowProfile,
    pub editor: EditorProfile,
    pub diff: DiffProfile,
    pub cli: CliProfile,
    pub integrations: IntegrationsProfile,
    pub layout: LayoutProfile,
    pub file_list: FileListProfile,
}

impl Default for Profile {
    fn default() -> Self {
        Profile {
            id: String::new(),
            name: "Default Profile".into(),
            user_name: String::new(),
            user_email: String::new(),
            signing_key: None,
            general: GeneralProfile::default(),
            tools: ToolsSettings::default(),
            repo_init: RepoInit::default(),
            signing: SigningProfile::default(),
            ssh: SshProfile::default(),
            git: GitProfile::default(),
            submodules: SubmodulesProfile::default(),
            gitflow: GitflowProfile::default(),
            editor: EditorProfile::default(),
            diff: DiffProfile::default(),
            cli: CliProfile::default(),
            integrations: IntegrationsProfile::default(),
            layout: LayoutProfile::default(),
            file_list: FileListProfile::default(),
        }
    }
}

// ---------------------------------------------------------------- repository settings

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct CommitRepoSettings {
    /// Starting state of the commit panel's "push after commit" box.
    pub push_after: bool,
    /// Starting state of its "skip hooks" box.
    pub skip_hooks: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct MergeRepoSettings {
    /// Local merges stage the changes without making a merge commit.
    pub squash: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct PredictRepoSettings {
    /// Can only switch the app-wide conflict watch off for this repository, never on.
    pub enabled: bool,
}

impl Default for PredictRepoSettings {
    fn default() -> Self {
        PredictRepoSettings { enabled: true }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct TemplateRepoSettings {
    /// Fill an empty commit message with the commit template.
    pub apply: bool,
    /// Commit with `--cleanup=strip`, dropping the template's `#` lines.
    pub strip_comments: bool,
}

impl Default for TemplateRepoSettings {
    fn default() -> Self {
        TemplateRepoSettings { apply: true, strip_comments: false }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct SubmodulesRepoSettings {
    /// `default` follows the profile; `on` and `off` override it here.
    pub auto_update: String,
}

impl Default for SubmodulesRepoSettings {
    fn default() -> Self {
        SubmodulesRepoSettings { auto_update: "default".into() }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct RepoGraphSettings {
    /// Full ref names the graph leaves out as starting points.
    pub hidden: Vec<String>,
    /// When not empty, only these refs (and HEAD) start the graph.
    pub solo: Vec<String>,
    /// Pixel widths of the resizable graph columns, by column id.
    pub column_widths: BTreeMap<String, u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct EncodingRepoSettings {
    /// WHATWG label of the files' text encoding (`utf-8`, `windows-1252`, ...) or `guess`.
    pub default_encoding: String,
}

impl Default for EncodingRepoSettings {
    fn default() -> Self {
        EncodingRepoSettings { default_encoding: "utf-8".into() }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct RepoSettings {
    pub commit: CommitRepoSettings,
    pub merge: MergeRepoSettings,
    pub predict: PredictRepoSettings,
    pub template: TemplateRepoSettings,
    pub submodules: SubmodulesRepoSettings,
    pub graph: RepoGraphSettings,
    pub encoding: EncodingRepoSettings,
}

/// Where updates come from and whether to look for them.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct UpdateSettings {
    /// `owner/name` of the GitHub repository whose releases carry GitBerserker, or a folder of releases.
    /// Blank = the project's public releases (or the source a fork's build names).
    pub source: String,
    /// Look when GitBerserker starts and once a day after that.
    pub check: bool,
}

impl Default for UpdateSettings {
    fn default() -> Self {
        UpdateSettings { source: String::new(), check: true }
    }
}

/// Ids of the agents the agent buttons can ask.
pub const AGENT_PROVIDERS: &[&str] = &["claude", "codex", "opencode", "copilot", "ollama"];

/// The agent buttons and the coding agent they ask, one at a time.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct AgentSettings {
    pub enabled: bool,
    /// One of `AGENT_PROVIDERS`.
    pub provider: String,
    /// Let a CLI agent load the user's own instruction files, hooks, MCP servers and config; off locks it down.
    pub user_settings: bool,
    pub claude: AgentCli,
    pub codex: AgentCli,
    pub opencode: AgentCli,
    pub copilot: AgentCli,
    pub ollama: OllamaSettings,
}

impl Default for AgentSettings {
    fn default() -> Self {
        AgentSettings {
            enabled: true,
            provider: "claude".into(),
            user_settings: false,
            claude: AgentCli::default(),
            codex: AgentCli::default(),
            opencode: AgentCli::default(),
            copilot: AgentCli::default(),
            ollama: OllamaSettings::default(),
        }
    }
}

/// One CLI agent's choices. Blank values leave the CLI's own default.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct AgentCli {
    /// Blank = find the CLI on PATH or where it installs itself.
    pub path: String,
    pub model: String,
    pub effort: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct OllamaSettings {
    /// Blank = Ollama on this computer at its default port.
    pub address: String,
    /// Blank = the first model Ollama lists.
    pub model: String,
}

/// Launchpad state kept on this machine: pins, snoozes and saved filters.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct LaunchpadSettings {
    /// Item keys, `provider:repo:kind:number`.
    pub pinned: Vec<String>,
    pub snoozed: BTreeMap<String, Snooze>,
    pub views: Vec<LaunchpadView>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Snooze {
    /// Unix seconds; 0 = until the item changes.
    pub until: i64,
    /// The item's last update when it was snoozed; newer activity brings it back early.
    pub updated: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct LaunchpadView {
    pub name: String,
    pub query: String,
    /// Blank for every service, or `github` / `gitlab`.
    pub provider: String,
}

// ---------------------------------------------------------------- root

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub version: u32,
    /// Empty = find git on PATH.
    pub git_path: String,
    pub recent_repos: Vec<String>,
    pub open_tabs: Vec<String>,
    pub active_tab: Option<String>,
    /// Id from `themes_list`: `berserker-dark`, `imported:foo.jsonc`, ...
    pub theme_id: String,
    pub graph_limit: usize,
    pub diff_context: u32,
    pub diff_view: String,
    /// Minutes between automatic fetches of open repositories; 0 = never (default), at most 60.
    pub auto_fetch_minutes: u32,
    pub fetch_prune: bool,
    pub pull_mode: String,
    pub predict_enabled: bool,
    pub predict_recent_days: u32,
    pub show_remote_branches: bool,
    pub show_tags: bool,
    pub show_stashes: bool,
    pub confirm_destructive: bool,
    pub graph: GraphSettings,
    pub activity_log: ActivityLogSettings,
    pub notify: NotifySettings,
    pub ui: UiSettings,
    pub window: WindowSettings,
    pub gitconfig: GitconfigSettings,
    pub profiles: Vec<Profile>,
    /// Id of the profile whose bundle is in effect.
    pub active_profile: String,
    pub repo_settings: BTreeMap<String, RepoSettings>,
    pub launchpad: LaunchpadSettings,
    pub agent: AgentSettings,
    pub update: UpdateSettings,
    /// Keyboard shortcut overrides by action id, such as `Ctrl+Shift+P`; an empty string turns one off.
    pub keys: BTreeMap<String, String>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            version: VERSION,
            git_path: String::new(),
            recent_repos: Vec::new(),
            open_tabs: Vec::new(),
            active_tab: None,
            theme_id: berserker_core::themes::DEFAULT_THEME.into(),
            graph_limit: 4000,
            diff_context: 3,
            diff_view: "unified".into(),
            auto_fetch_minutes: 0,
            fetch_prune: true,
            pull_mode: "ffOnly".into(),
            predict_enabled: true,
            predict_recent_days: 21,
            show_remote_branches: true,
            show_tags: true,
            show_stashes: true,
            confirm_destructive: true,
            graph: GraphSettings::default(),
            activity_log: ActivityLogSettings::default(),
            notify: NotifySettings::default(),
            ui: UiSettings::default(),
            window: WindowSettings::default(),
            gitconfig: GitconfigSettings::default(),
            profiles: Vec::new(),
            active_profile: String::new(),
            repo_settings: BTreeMap::new(),
            launchpad: LaunchpadSettings::default(),
            agent: AgentSettings::default(),
            update: UpdateSettings::default(),
            keys: BTreeMap::new(),
        }
    }
}

/// Which object a patch applies to.
#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Scope {
    App,
    Profile,
    Repo,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", rename_all_fields = "camelCase", tag = "kind")]
pub enum ProfileOp {
    /// A fresh profile, optionally starting from the settings of the one in use.
    Create { name: String, copy_settings: bool },
    Duplicate { id: String },
    Delete { id: String },
    Switch { id: String },
    Update {
        id: String,
        #[serde(default)]
        name: Option<String>,
        #[serde(default)]
        user_name: Option<String>,
        #[serde(default)]
        user_email: Option<String>,
        /// Blank clears it.
        #[serde(default)]
        signing_key: Option<String>,
    },
}

fn fallback_profile() -> &'static Profile {
    static P: OnceLock<Profile> = OnceLock::new();
    P.get_or_init(Profile::default)
}

fn same_repo(a: &str, b: &str) -> bool {
    let norm = |s: &str| s.trim_end_matches(['\\', '/']).replace('/', "\\");
    if cfg!(windows) {
        norm(a).eq_ignore_ascii_case(&norm(b))
    } else {
        a.trim_end_matches('/') == b.trim_end_matches('/')
    }
}

impl Settings {
    fn active_index(&self) -> usize {
        self.profiles.iter().position(|p| p.id == self.active_profile).unwrap_or(0)
    }

    /// The profile whose bundle is in effect.
    pub fn profile(&self) -> &Profile {
        self.profiles.get(self.active_index()).unwrap_or_else(|| fallback_profile())
    }

    pub fn profile_mut(&mut self) -> &mut Profile {
        if self.profiles.is_empty() {
            self.profiles.push(Profile::default());
        }
        let i = self.active_index();
        &mut self.profiles[i]
    }

    /// The key an existing entry for this repository is stored under, or the key to create one with.
    fn repo_key(&self, repo: &str) -> String {
        self.repo_settings.keys().find(|k| same_repo(k, repo)).cloned().unwrap_or_else(|| repo.to_string())
    }

    /// Makes sure the repository has an entry, so the UI can always read its settings.
    pub fn ensure_repo(&mut self, repo: &str) {
        let key = self.repo_key(repo);
        self.repo_settings.entry(key).or_default();
    }

    /// What the active profile adds to every git command: signing choices as `-c`, and the ssh key and
    /// credential-helper choice. Anything left at "git config decides" adds nothing.
    pub fn git_overrides(&self) -> berserker_core::git::Overrides {
        let p = self.profile();
        let s = &p.signing;
        let mut config: Vec<(String, String)> = Vec::new();
        let mut put = |k: &str, v: &str| config.push((k.to_string(), v.to_string()));
        if !s.format.is_empty() {
            put("gpg.format", &s.format);
            let key = if s.format == "ssh" { s.ssh_key.trim() } else { p.signing_key.as_deref().unwrap_or("").trim() };
            if !key.is_empty() {
                put("user.signingKey", key);
            }
        }
        for (k, v) in [("gpg.program", &s.gpg_program), ("gpg.ssh.program", &s.ssh_program), ("gpg.ssh.allowedSignersFile", &s.allowed_signers_file)] {
            if !v.trim().is_empty() {
                put(k, v.trim());
            }
        }
        match s.commits.as_str() {
            "always" => put("commit.gpgSign", "true"),
            "never" => put("commit.gpgSign", "false"),
            _ => {}
        }
        match s.tags.as_str() {
            "always" => {
                put("tag.gpgSign", "true");
                put("tag.forceSignAnnotated", "true");
            }
            "never" => {
                put("tag.gpgSign", "false");
                put("tag.forceSignAnnotated", "false");
            }
            _ => {}
        }
        if !p.ssh.use_credential_helper {
            put("credential.helper", "");
        }
        let mut env = Vec::new();
        if !p.ssh.use_agent && !p.ssh.private_key.trim().is_empty() {
            env.push(("GIT_SSH_COMMAND".to_string(), berserker_core::signing::ssh_command_for_key(&berserker_core::signing::expand_home(&p.ssh.private_key))));
        }
        berserker_core::git::Overrides { config, env }
    }

    /// Global git config values the profile stands for, written when `gitconfig.sync` is on. Only values
    /// the profile actually sets; nothing is ever removed from the user's global config.
    pub fn global_sync_values(&self) -> Vec<(String, String)> {
        let p = self.profile();
        let mut v: Vec<(String, String)> = Vec::new();
        let mut put = |k: &str, val: &str| {
            if !val.trim().is_empty() {
                v.push((k.to_string(), val.trim().to_string()));
            }
        };
        put("user.name", &p.user_name);
        put("user.email", &p.user_email);
        put("init.defaultBranch", &p.git.default_branch);
        let s = &p.signing;
        put("gpg.format", &s.format);
        put("user.signingkey", if s.format == "ssh" { s.ssh_key.as_str() } else { p.signing_key.as_deref().unwrap_or("") });
        put("gpg.program", &s.gpg_program);
        put("gpg.ssh.program", &s.ssh_program);
        put("gpg.ssh.allowedSignersFile", &s.allowed_signers_file);
        match s.commits.as_str() {
            "always" => put("commit.gpgsign", "true"),
            "never" => put("commit.gpgsign", "false"),
            _ => {}
        }
        match s.tags.as_str() {
            "always" => put("tag.forceSignAnnotated", "true"),
            "never" => put("tag.forceSignAnnotated", "false"),
            _ => {}
        }
        v
    }

    /// Whether submodules are updated after pulls, checkouts and merges in `repo`.
    pub fn submodules_auto_update(&self, repo: &str) -> bool {
        let key = self.repo_key(repo);
        match self.repo_settings.get(&key).map(|r| r.submodules.auto_update.as_str()) {
            Some("on") => true,
            Some("off") => false,
            _ => self.profile().submodules.auto_update,
        }
    }

    /// How the repository's file contents are decoded and saved.
    pub fn text_encoding(&self, repo: &str) -> TextEncoding {
        let key = self.repo_key(repo);
        self.repo_settings.get(&key).map(|r| TextEncoding::from_label(&r.encoding.default_encoding)).unwrap_or_default()
    }

    /// Brings every value into range and the profile list into a usable shape. Never fails: a value
    /// that does not fit is replaced by a nearby valid one or the default.
    pub fn sanitize(&mut self) {
        self.version = VERSION;
        self.graph_limit = self.graph_limit.clamp(200, 1_000_000);
        self.diff_context = self.diff_context.min(20);
        self.auto_fetch_minutes = self.auto_fetch_minutes.min(60);
        self.predict_recent_days = self.predict_recent_days.clamp(1, 3650);
        if !["ffOnly", "merge", "rebase", "gitConfig", "fetch"].contains(&self.pull_mode.as_str()) {
            self.pull_mode = "ffOnly".into();
        }
        if !["unified", "split"].contains(&self.diff_view.as_str()) {
            self.diff_view = "unified".into();
        }
        if !TOAST_POSITIONS.contains(&self.ui.toast_position.as_str()) {
            self.ui.toast_position = UiSettings::default().toast_position;
        }
        if !["relative", "date", "datetime"].contains(&self.ui.date_format.as_str()) {
            self.ui.date_format = "relative".into();
        }
        self.ui.zoom = if self.ui.zoom.is_finite() { (self.ui.zoom * 20.0).round() / 20.0 } else { 1.0 }.clamp(0.5, 2.0);
        self.recent_repos.truncate(20);
        if let Some(w) = &mut self.window.state {
            w.width = w.width.max(200);
            w.height = w.height.max(200);
        }

        if self.profiles.is_empty() {
            self.profiles.push(Profile::default());
        }
        let mut seen: Vec<String> = Vec::new();
        for p in &mut self.profiles {
            if p.id.is_empty() || seen.contains(&p.id) {
                p.id = if seen.is_empty() && p.id.is_empty() { "default".to_string() } else { berserker_core::undo::new_id() };
            }
            seen.push(p.id.clone());
            if p.name.trim().is_empty() {
                p.name = "Profile".into();
            }
            p.signing_key = p.signing_key.take().filter(|k| !k.trim().is_empty());
            sanitize_tool(&mut p.tools.editor.kind, &mut p.tools.editor.name, EditorTool::default().name);
            sanitize_tool(&mut p.tools.terminal.kind, &mut p.tools.terminal.name, TerminalTool::default().name);
            sanitize_compare_tool(&mut p.tools.merge_tool, &[TOOL_NONE, TOOL_GIT_CONFIG, TOOL_DETECTED, TOOL_CUSTOM], TOOL_GIT_CONFIG);
            sanitize_compare_tool(&mut p.tools.diff_tool, &[TOOL_NONE, TOOL_USE_MERGE, TOOL_GIT_CONFIG, TOOL_DETECTED, TOOL_CUSTOM], TOOL_USE_MERGE);
            let e = &mut p.editor;
            e.font_size = e.font_size.clamp(8, 32);
            e.tab_size = e.tab_size.clamp(1, 16);
            if !["keep", "lf", "crlf"].contains(&e.line_ending.as_str()) {
                e.line_ending = "keep".into();
            }
            let c = &mut p.cli;
            if !SHELLS.contains(&c.shell.as_str()) {
                c.shell = SHELLS[0].into();
            }
            if !["block", "underline", "bar"].contains(&c.cursor_style.as_str()) {
                c.cursor_style = "bar".into();
            }
            c.font_size = c.font_size.clamp(8, 72);
            c.line_height = if c.line_height.is_finite() { c.line_height.clamp(1.0, 5.0) } else { 1.2 };
            c.panel_height = c.panel_height.clamp(80, 2000);
            let s = &mut p.signing;
            if !["", "openpgp", "ssh"].contains(&s.format.as_str()) {
                s.format.clear();
            }
            for choice in [&mut s.commits, &mut s.tags] {
                if !SIGN_CHOICES.contains(&choice.as_str()) {
                    *choice = "config".into();
                }
            }
            p.git.default_branch = p.git.default_branch.trim().to_string();
            let l = &mut p.layout;
            l.sidebar_width = l.sidebar_width.clamp(170, 480);
            l.right_width = l.right_width.clamp(300, 720);
            for list in [&mut l.closed_sections, &mut l.hidden_sections] {
                list.retain(|s| SIDEBAR_SECTIONS.contains(&s.as_str()));
                list.sort();
                list.dedup();
            }
            let i = &mut p.integrations;
            for id in [&mut i.github_client_id, &mut i.gitlab_client_id, &mut i.gitlab_self_client_id] {
                id.retain(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_' || c == '-');
            }
            i.split_gitlab();
            let fl = &mut p.file_list;
            if !["path", "name", "status"].contains(&fl.sort.as_str()) {
                fl.sort = "path".into();
            }
            if !["path", "tree"].contains(&fl.view.as_str()) {
                fl.view = "path".into();
            }
        }
        for r in self.repo_settings.values_mut() {
            if !["default", "on", "off"].contains(&r.submodules.auto_update.as_str()) {
                r.submodules.auto_update = "default".into();
            }
            for list in [&mut r.graph.hidden, &mut r.graph.solo] {
                list.retain(|n| n.starts_with("refs/"));
                list.sort();
                list.dedup();
            }
            r.graph.column_widths.retain(|_, w| (24..=2000).contains(w));
            r.encoding.default_encoding = match TextEncoding::from_label(&r.encoding.default_encoding) {
                TextEncoding::Utf8 => "utf-8".into(),
                TextEncoding::Guess => "guess".into(),
                e => e.name().to_ascii_lowercase(),
            };
        }
        if !self.profiles.iter().any(|p| p.id == self.active_profile) {
            self.active_profile = self.profiles[0].id.clone();
        }
        self.update.source = self.update.source.trim().to_string();
        let a = &mut self.agent;
        if !AGENT_PROVIDERS.contains(&a.provider.as_str()) {
            a.provider = AgentSettings::default().provider;
        }
        let model_chars = |ch: char| ch.is_ascii_alphanumeric() || "._-[]/:@".contains(ch);
        for (c, efforts) in [(&mut a.claude, &["", "low", "medium", "high", "xhigh", "max"][..]), (&mut a.codex, &["", "minimal", "low", "medium", "high", "xhigh"][..]), (&mut a.opencode, &[""][..]), (&mut a.copilot, &[""][..])] {
            c.path = c.path.trim().to_string();
            c.model.retain(model_chars);
            if !efforts.contains(&c.effort.as_str()) {
                c.effort.clear();
            }
        }
        a.ollama.address = a.ollama.address.trim().to_string();
        a.ollama.model.retain(model_chars);
        let lp = &mut self.launchpad;
        lp.pinned.dedup();
        lp.pinned.truncate(500);
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
        lp.snoozed.retain(|_, s| s.until == 0 || s.until > now);
        while lp.snoozed.len() > 1000 {
            let oldest = lp.snoozed.keys().next().cloned();
            if let Some(k) = oldest {
                lp.snoozed.remove(&k);
            }
        }
        let mut names: Vec<String> = Vec::new();
        lp.views.retain_mut(|v| {
            v.name = v.name.trim().to_string();
            if !v.provider.is_empty() && Provider::from_word(&v.provider).is_none() {
                v.provider.clear();
            }
            let keep = !v.name.is_empty() && !names.iter().any(|n| n.eq_ignore_ascii_case(&v.name));
            names.push(v.name.clone());
            keep
        });
        lp.views.truncate(20);
    }

    /// Applies a JSON merge patch (objects merge, `null` removes, anything else replaces) to the
    /// settings of one scope. Rolls back as a whole when a value has the wrong type or names a setting
    /// that does not exist.
    pub fn apply_patch(&mut self, scope: Scope, repo: Option<&str>, patch: &Value) -> Result<(), String> {
        if !patch.is_object() {
            return Err("a settings patch must be an object".into());
        }
        let repo_key = match scope {
            Scope::Repo => Some(self.repo_key(repo.ok_or("repository settings need a repository")?)),
            _ => None,
        };
        let mut draft = self.clone();
        if let Some(k) = &repo_key {
            draft.repo_settings.entry(k.clone()).or_default();
        }
        let index = draft.active_index();
        let mut root = serde_json::to_value(&draft).map_err(|e| e.to_string())?;
        let target = scope_object_mut(&mut root, scope, index, repo_key.as_deref()).ok_or("the settings scope does not exist")?;
        merge_patch(target, patch);
        let mut next: Settings = serde_json::from_value(root).map_err(|e| format!("invalid setting value: {e}"))?;
        // Compared before sanitizing: unknown fields are gone after parsing, but map entries that
        // sanitizing drops (an expired snooze, say) were still real settings.
        let parsed = serde_json::to_value(&next).map_err(|e| e.to_string())?;
        next.sanitize();

        let resolved = scope_object(&parsed, scope, index, repo_key.as_deref()).ok_or("the settings scope does not exist")?;
        let mut unknown = Vec::new();
        unknown_paths(patch, resolved, "", &mut unknown);
        if !unknown.is_empty() {
            return Err(format!("unknown setting: {}", unknown.join(", ")));
        }
        *self = next;
        Ok(())
    }

    pub fn apply_profile_op(&mut self, op: ProfileOp) -> Result<(), String> {
        let find = |profiles: &[Profile], id: &str| profiles.iter().position(|p| p.id == id).ok_or_else(|| "that profile no longer exists".to_string());
        match op {
            ProfileOp::Create { name, copy_settings } => {
                let mut p = if copy_settings { self.profile().clone() } else { Profile::default() };
                p.id = berserker_core::undo::new_id();
                p.name = self.free_name(&name);
                p.user_name.clear();
                p.user_email.clear();
                p.signing_key = None;
                self.profiles.push(p);
            }
            ProfileOp::Duplicate { id } => {
                let mut p = self.profiles[find(&self.profiles, &id)?].clone();
                p.id = berserker_core::undo::new_id();
                p.name = self.free_name(&format!("{} copy", p.name));
                self.profiles.push(p);
            }
            ProfileOp::Delete { id } => {
                let at = find(&self.profiles, &id)?;
                if self.profiles.len() == 1 {
                    return Err("There has to be at least one profile".into());
                }
                self.profiles.remove(at);
            }
            ProfileOp::Switch { id } => {
                find(&self.profiles, &id)?;
                self.active_profile = id;
            }
            ProfileOp::Update { id, name, user_name, user_email, signing_key } => {
                let at = find(&self.profiles, &id)?;
                let renamed = match name.map(|n| n.trim().to_string()) {
                    Some(n) if n.is_empty() => return Err("A profile needs a name".into()),
                    Some(n) => Some(self.free_name_except(&n, at)),
                    None => None,
                };
                let p = &mut self.profiles[at];
                if let Some(n) = renamed {
                    p.name = n;
                }
                if let Some(v) = user_name {
                    p.user_name = v.trim().to_string();
                }
                if let Some(v) = user_email {
                    p.user_email = v.trim().to_string();
                }
                if let Some(v) = signing_key {
                    p.signing_key = Some(v.trim().to_string()).filter(|k| !k.is_empty());
                }
            }
        }
        self.sanitize();
        Ok(())
    }

    fn free_name(&self, wanted: &str) -> String {
        self.free_name_except(wanted, usize::MAX)
    }

    /// `wanted`, or `wanted 2`, `wanted 3`... when another profile already has that name.
    fn free_name_except(&self, wanted: &str, except: usize) -> String {
        let base = if wanted.trim().is_empty() { "Profile" } else { wanted.trim() };
        let taken = |n: &str| self.profiles.iter().enumerate().any(|(i, p)| i != except && p.name.eq_ignore_ascii_case(n));
        let mut name = base.to_string();
        let mut n = 2;
        while taken(&name) {
            name = format!("{base} {n}");
            n += 1;
        }
        name
    }
}

fn sanitize_tool(kind: &mut String, name: &mut String, fallback_name: String) {
    if ![TOOL_NONE, TOOL_DETECTED, TOOL_CUSTOM].contains(&kind.as_str()) {
        *kind = TOOL_DETECTED.into();
    }
    if name.trim().is_empty() {
        *name = fallback_name;
    }
}

fn sanitize_compare_tool(t: &mut CompareTool, kinds: &[&str], fallback: &str) {
    t.name = t.name.trim().to_string();
    if !kinds.contains(&t.kind.as_str()) || (t.kind == TOOL_DETECTED && t.name.is_empty()) {
        t.kind = fallback.into();
    }
}

fn scope_object<'a>(root: &'a Value, scope: Scope, profile_index: usize, repo_key: Option<&str>) -> Option<&'a Value> {
    match scope {
        Scope::App => Some(root),
        Scope::Profile => root.get("profiles")?.get(profile_index),
        Scope::Repo => root.get("repoSettings")?.get(repo_key?),
    }
}

fn scope_object_mut<'a>(root: &'a mut Value, scope: Scope, profile_index: usize, repo_key: Option<&str>) -> Option<&'a mut Value> {
    match scope {
        Scope::App => Some(root),
        Scope::Profile => root.get_mut("profiles")?.get_mut(profile_index),
        Scope::Repo => root.get_mut("repoSettings")?.get_mut(repo_key?),
    }
}

fn merge_patch(target: &mut Value, patch: &Value) {
    let Value::Object(entries) = patch else {
        *target = patch.clone();
        return;
    };
    if !target.is_object() {
        *target = Value::Object(Map::new());
    }
    if let Value::Object(t) = target {
        for (k, v) in entries {
            if v.is_null() {
                t.remove(k);
            } else {
                merge_patch(t.entry(k.clone()).or_insert(Value::Null), v);
            }
        }
    }
}

/// Paths in `patch` that the settings did not keep, i.e. names no field has.
fn unknown_paths(patch: &Value, resolved: &Value, prefix: &str, out: &mut Vec<String>) {
    let Value::Object(entries) = patch else { return };
    for (k, v) in entries {
        if v.is_null() {
            continue;
        }
        let path = if prefix.is_empty() { k.clone() } else { format!("{prefix}.{k}") };
        match resolved.get(k) {
            None => out.push(path),
            Some(r) => unknown_paths(v, r, &path, out),
        }
    }
}

// ---------------------------------------------------------------- files

pub fn path(config_dir: &Path) -> PathBuf {
    config_dir.join("settings.json")
}

fn legacy_tool(value: &str, known: &[&str]) -> Value {
    let value = value.trim();
    if value.is_empty() {
        serde_json::json!({ "kind": TOOL_NONE })
    } else if known.contains(&value) {
        serde_json::json!({ "kind": TOOL_DETECTED, "name": value })
    } else {
        serde_json::json!({ "kind": TOOL_CUSTOM, "path": value })
    }
}

/// Version 1 kept `identities[]` and two plain strings, `terminal` and `editor`. They become profiles and
/// the bundle of every profile, so switching profiles does not change the tools a user already chose.
fn upgrade(v: &mut Value) {
    let Value::Object(root) = v else { return };
    if root.get("version").and_then(Value::as_u64).unwrap_or(1) >= 2 {
        return;
    }
    let mut tools = Map::new();
    if let Some(t) = root.remove("terminal").as_ref().and_then(Value::as_str) {
        tools.insert("terminal".into(), legacy_tool(t, &["wt", "pwsh", "powershell", "git-bash"]));
    }
    if let Some(e) = root.remove("editor").as_ref().and_then(Value::as_str) {
        let mut editor = legacy_tool(e, &["code"]);
        if editor["kind"] == TOOL_CUSTOM {
            // The old command received only the file or folder.
            editor["fileArgs"] = "$FILE_PATH".into();
            editor["repoArgs"] = "$REPO_PATH".into();
        }
        tools.insert("editor".into(), editor);
    }
    let bundle = |mut profile: Map<String, Value>| {
        if !tools.is_empty() {
            profile.insert("tools".into(), Value::Object(tools.clone()));
        }
        Value::Object(profile)
    };
    let text = |v: &Value, key: &str| v.get(key).and_then(Value::as_str).unwrap_or("").to_string();
    let mut profiles = vec![bundle(Map::from_iter([("id".to_string(), Value::from("default"))]))];
    if let Some(Value::Array(identities)) = root.remove("identities") {
        for i in identities {
            let (label, name) = (text(&i, "label"), text(&i, "name"));
            let mut p = Map::new();
            p.insert("id".into(), Value::from(text(&i, "id")));
            p.insert("name".into(), Value::from(if label.trim().is_empty() { name.clone() } else { label }));
            p.insert("userName".into(), Value::from(name));
            p.insert("userEmail".into(), Value::from(text(&i, "email")));
            if let Some(k) = i.get("signingKey").filter(|k| k.is_string()) {
                p.insert("signingKey".into(), k.clone());
            }
            profiles.push(bundle(p));
        }
    }
    root.insert("profiles".into(), Value::Array(profiles));
    root.insert("activeProfile".into(), Value::from("default"));
    root.insert("version".into(), Value::from(VERSION));
}

/// Before Agent Integrations the buttons always ran Claude Code, set up in a flat `claude` object. Its
/// choices become the Claude Code provider's, which stays the one in use.
fn upgrade_agent(v: &mut Value) {
    let Value::Object(root) = v else { return };
    let Some(Value::Object(old)) = root.remove("claude") else { return };
    if root.contains_key("agent") {
        return;
    }
    let mut agent = Map::new();
    let mut claude = Map::new();
    for (k, val) in old {
        match k.as_str() {
            "enabled" | "userSettings" => agent.insert(k, val),
            _ => claude.insert(k, val),
        };
    }
    agent.insert("provider".into(), Value::from("claude"));
    agent.insert("claude".into(), Value::Object(claude));
    root.insert("agent".into(), Value::Object(agent));
}

pub fn parse(bytes: &[u8]) -> Result<Settings, serde_json::Error> {
    let mut v: Value = serde_json::from_slice(bytes)?;
    upgrade(&mut v);
    upgrade_agent(&mut v);
    let mut s: Settings = serde_json::from_value(v)?;
    s.sanitize();
    Ok(s)
}

/// Reads settings.json, upgrading older files. A file that cannot be read is kept as `settings.json.bad`
/// before defaults take over, so the next save does not destroy it.
pub fn load(config_dir: &Path) -> Settings {
    let p = path(config_dir);
    let Ok(bytes) = std::fs::read(&p) else {
        let mut s = Settings::default();
        s.sanitize();
        return s;
    };
    let mut s = match parse(&bytes) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("settings.json could not be read ({e}); a copy is kept as settings.json.bad");
            let _ = std::fs::copy(&p, p.with_extension("json.bad"));
            let mut s = Settings::default();
            s.sanitize();
            s
        }
    };
    if !s.profile().general.remember_tabs {
        s.open_tabs.clear();
        s.active_tab = None;
    }
    s
}

pub fn save(config_dir: &Path, s: &Settings) -> std::io::Result<()> {
    std::fs::create_dir_all(config_dir)?;
    let p = path(config_dir);
    let tmp = p.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(s).unwrap_or_default())?;
    std::fs::rename(tmp, p)
}

/// Points the theme at its file's new name, or at the copy of a theme kept under an id this version no longer
/// reads (else the default). True when the setting changed.
pub fn follow_theme(s: &mut Settings, env: &berserker_core::themes::ThemeEnv, renamed: &berserker_core::themes::Renamed) -> bool {
    match berserker_core::themes::follow_id(env, &s.theme_id, renamed) {
        Some(id) if id != s.theme_id => {
            s.theme_id = id;
            true
        }
        _ => false,
    }
}

pub fn remember_repo(s: &mut Settings, repo: &str) {
    s.recent_repos.retain(|r| !r.eq_ignore_ascii_case(repo));
    s.recent_repos.insert(0, repo.to_string());
    s.recent_repos.truncate(20);
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// A settings.json as the first version wrote it.
    const V1: &str = r#"{
        "gitPath": "",
        "recentRepos": ["D:\\[code]\\saga"],
        "openTabs": ["D:\\[code]\\saga", "D:\\code\\other"],
        "activeTab": "D:\\code\\other",
        "themeId": "legacy:dark",
        "graphLimit": 6000,
        "diffContext": 5,
        "diffView": "split",
        "autoFetchMinutes": 5,
        "fetchPrune": false,
        "pullMode": "rebase",
        "predictEnabled": false,
        "predictRecentDays": 30,
        "identities": [
            { "id": "a1", "label": "Work", "name": "Jane Doe", "email": "jane@work.example", "signingKey": "ABCD1234" },
            { "id": "b2", "label": "", "name": "Jane D", "email": "jane@home.example" }
        ],
        "showRemoteBranches": true,
        "showTags": false,
        "showStashes": true,
        "confirmDestructive": false,
        "terminal": "pwsh",
        "editor": "notepad++"
    }"#;

    #[test]
    fn a_saved_theme_follows_its_file() {
        let dir = std::env::temp_dir().join("gb tests [x]").join(format!("follow-theme-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let env = berserker_core::themes::ThemeEnv::new(&dir);
        std::fs::create_dir_all(env.themes_dir()).unwrap();
        std::fs::write(env.themes_dir().join("Night.jsonc"), r#"{ "meta": { "name": "Night", "scheme": "dark" }, "themeValues": {} }"#).unwrap();
        let renamed = berserker_core::themes::Renamed::from([("imported:Old Night.jsonc".to_string(), "imported:Night.jsonc".to_string())]);
        let mut s = parse(V1.as_bytes()).unwrap();
        assert!(follow_theme(&mut s, &env, &renamed), "an id of a kind no longer read");
        assert_eq!(s.theme_id, "berserker-dark");
        s.theme_id = "imported:Old Night.jsonc".into();
        assert!(follow_theme(&mut s, &env, &renamed));
        assert_eq!(s.theme_id, "imported:Night.jsonc");
        assert!(!follow_theme(&mut s, &env, &renamed), "already the new name");
        s.theme_id = "legacy-custom:Night.jsonc".into();
        assert!(follow_theme(&mut s, &env, &renamed));
        assert_eq!(s.theme_id, "imported:Night.jsonc");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_version_1_file_loads_with_every_old_value_in_effect() {
        let s = parse(V1.as_bytes()).unwrap();
        assert_eq!(s.version, VERSION);
        assert_eq!((s.theme_id.as_str(), s.graph_limit, s.diff_context, s.diff_view.as_str()), ("legacy:dark", 6000, 5, "split"));
        assert_eq!((s.auto_fetch_minutes, s.fetch_prune, s.pull_mode.as_str(), s.predict_enabled, s.predict_recent_days), (5, false, "rebase", false, 30));
        assert_eq!((s.show_remote_branches, s.show_tags, s.show_stashes, s.confirm_destructive), (true, false, true, false));
        assert_eq!(s.open_tabs.len(), 2);
        assert_eq!(s.active_tab.as_deref(), Some("D:\\code\\other"));

        assert_eq!(s.profiles.len(), 3, "a default profile plus the two identities");
        assert_eq!(s.active_profile, "default");
        let work = &s.profiles[1];
        assert_eq!((work.id.as_str(), work.name.as_str(), work.user_name.as_str(), work.user_email.as_str(), work.signing_key.as_deref()), ("a1", "Work", "Jane Doe", "jane@work.example", Some("ABCD1234")));
        assert_eq!(s.profiles[2].name, "Jane D", "a blank label falls back to the name");
        for p in &s.profiles {
            assert_eq!((p.tools.terminal.kind.as_str(), p.tools.terminal.name.as_str()), (TOOL_DETECTED, "pwsh"));
            assert_eq!((p.tools.editor.kind.as_str(), p.tools.editor.path.as_str()), (TOOL_CUSTOM, "notepad++"));
            assert_eq!((p.tools.editor.file_args.as_str(), p.tools.editor.repo_args.as_str()), ("$FILE_PATH", "$REPO_PATH"));
        }
        let saved = serde_json::to_value(&s).unwrap();
        for gone in ["identities", "terminal", "editor"] {
            assert!(saved.get(gone).is_none(), "{gone} is not written back");
        }
    }

    #[test]
    fn the_minimal_file_the_launch_script_writes_still_loads() {
        let s = parse(br#"{ "openTabs": ["C:\\r"], "activeTab": "C:\\r", "recentRepos": ["C:\\r"] }"#).unwrap();
        assert_eq!(s.open_tabs, vec!["C:\\r"]);
        assert_eq!(s.profiles.len(), 1);
        let p = s.profile();
        assert_eq!((p.tools.editor.name.as_str(), p.tools.terminal.name.as_str()), ("code", TerminalTool::default().name.as_str()));
        assert!(p.general.remember_tabs);
    }

    #[test]
    fn an_empty_or_new_file_gets_the_decided_defaults() {
        let s = parse(b"{}").unwrap();
        assert_eq!(s.auto_fetch_minutes, 0);
        assert_eq!(s.pull_mode, "ffOnly");
        assert!(!s.gitconfig.sync);
        assert!(!s.graph.show_all && !s.notify.desktop && !s.activity_log.include_reads);
        assert_eq!((s.ui.toast_position.as_str(), s.ui.show_toolbar_labels, s.ui.spellcheck), ("bottom-left", true, true));
        let r = RepoSettings::default();
        assert!(!r.commit.push_after && !r.commit.skip_hooks && !r.merge.squash && r.predict.enabled);
    }

    #[test]
    fn the_current_format_round_trips() {
        let mut s = parse(V1.as_bytes()).unwrap();
        s.ensure_repo("C:\\r");
        s.window.state = Some(WindowState { x: 10, y: 20, width: 1500, height: 920, maximized: true, fullscreen: false });
        let again = parse(&serde_json::to_vec(&s).unwrap()).unwrap();
        assert_eq!(s, again);
    }

    #[test]
    fn out_of_range_values_are_pulled_back_in() {
        let s = parse(br#"{ "graphLimit": 3, "diffContext": 99, "autoFetchMinutes": 500, "predictRecentDays": 0, "pullMode": "squash", "diffView": "x", "ui": { "toastPosition": "middle" } }"#).unwrap();
        assert_eq!((s.graph_limit, s.diff_context, s.auto_fetch_minutes, s.predict_recent_days), (200, 20, 60, 1));
        assert_eq!((s.pull_mode.as_str(), s.diff_view.as_str(), s.ui.toast_position.as_str()), ("ffOnly", "unified", "bottom-left"));
    }

    #[test]
    fn a_broken_profile_list_is_repaired() {
        let s = parse(br#"{ "version": 2, "profiles": [ { "id": "x", "name": " " }, { "id": "x", "name": "Dup", "tools": { "editor": { "kind": "weird", "name": "" } } } ], "activeProfile": "gone" }"#).unwrap();
        assert_eq!(s.profiles.len(), 2);
        assert_ne!(s.profiles[0].id, s.profiles[1].id);
        assert_eq!(s.profiles[0].name, "Profile");
        assert_eq!(s.active_profile, s.profiles[0].id);
        assert_eq!((s.profiles[1].tools.editor.kind.as_str(), s.profiles[1].tools.editor.name.as_str()), (TOOL_DETECTED, "code"));
    }

    #[test]
    fn merge_and_diff_tools_default_to_git_and_stay_valid() {
        let s = parse(br#"{ "version": 2, "profiles": [ { "id": "a", "tools": { "editor": { "kind": "none" } } } ] }"#).unwrap();
        let t = &s.profile().tools;
        assert_eq!((t.editor.kind.as_str(), t.merge_tool.kind.as_str(), t.diff_tool.kind.as_str()), (TOOL_NONE, TOOL_GIT_CONFIG, TOOL_USE_MERGE), "a file from before these settings");
        let s = parse(
            br#"{ "version": 2, "profiles": [ { "id": "a", "tools": {
                "mergeTool": { "kind": "mergeTool" }, "diffTool": { "kind": "detected", "name": " " } } },
              { "id": "b", "tools": { "mergeTool": { "kind": "detected", "name": "bc", "args": "-x" }, "diffTool": { "kind": "custom", "path": "C:\\d.exe" } } } ] }"#,
        )
        .unwrap();
        let (a, b) = (&s.profiles[0].tools, &s.profiles[1].tools);
        assert_eq!((a.merge_tool.kind.as_str(), a.diff_tool.kind.as_str()), (TOOL_GIT_CONFIG, TOOL_USE_MERGE), "the merge tool cannot follow itself; a known tool needs its name");
        assert_eq!((b.merge_tool.kind.as_str(), b.merge_tool.name.as_str(), b.merge_tool.args.as_str()), (TOOL_DETECTED, "bc", "-x"));
        assert_eq!((b.diff_tool.kind.as_str(), b.diff_tool.path.as_str()), (TOOL_CUSTOM, "C:\\d.exe"));
    }

    #[test]
    fn the_old_claude_settings_become_the_claude_code_agent() {
        let s = parse(br#"{ "version": 2, "claude": { "enabled": false, "path": "C:\\tools\\claude.exe", "model": "opus", "effort": "low", "userSettings": true } }"#).unwrap();
        let a = &s.agent;
        assert_eq!((a.enabled, a.provider.as_str(), a.user_settings), (false, "claude", true));
        assert_eq!((a.claude.path.as_str(), a.claude.model.as_str(), a.claude.effort.as_str()), ("C:\\tools\\claude.exe", "opus", "low"));
        assert!(serde_json::to_value(&s).unwrap().get("claude").is_none(), "the old object is not written back");
        let fresh = parse(b"{}").unwrap().agent;
        assert_eq!((fresh.enabled, fresh.provider.as_str(), fresh.user_settings), (true, "claude", false));
        let odd = parse(br#"{ "agent": { "provider": "skynet", "codex": { "effort": "max", "model": "gpt 5" }, "opencode": { "model": "ollama/qwen3:8b" } } }"#).unwrap().agent;
        assert_eq!((odd.provider.as_str(), odd.codex.effort.as_str(), odd.codex.model.as_str(), odd.opencode.model.as_str()), ("claude", "", "gpt5", "ollama/qwen3:8b"));
    }

    #[test]
    fn a_file_that_cannot_be_read_is_kept_aside() {
        let dir = std::env::temp_dir().join(format!("gb settings test [x] {}", berserker_core::undo::new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(path(&dir), br#"{ "graphLimit": "lots" }"#).unwrap();
        let s = load(&dir);
        assert_eq!(s.graph_limit, 4000);
        assert_eq!(std::fs::read_to_string(dir.join("settings.json.bad")).unwrap(), r#"{ "graphLimit": "lots" }"#);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn remember_tabs_off_starts_without_tabs() {
        let dir = std::env::temp_dir().join(format!("gb settings test [x] {}", berserker_core::undo::new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut s = parse(br#"{ "openTabs": ["C:\\r"], "activeTab": "C:\\r", "recentRepos": ["C:\\r"] }"#).unwrap();
        s.apply_patch(Scope::Profile, None, &json!({ "general": { "rememberTabs": false } })).unwrap();
        save(&dir, &s).unwrap();
        let back = load(&dir);
        assert!(back.open_tabs.is_empty() && back.active_tab.is_none());
        assert_eq!(back.recent_repos, vec!["C:\\r"], "the recent list stays");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn patches_reach_the_scope_they_name() {
        let mut s = parse(b"{}").unwrap();
        s.apply_patch(Scope::App, None, &json!({ "ui": { "toastPosition": "top-right" }, "graph": { "showAll": true } })).unwrap();
        assert_eq!((s.ui.toast_position.as_str(), s.ui.show_toolbar_labels, s.graph.show_all), ("top-right", true, true));

        s.apply_patch(Scope::Profile, None, &json!({ "tools": { "editor": { "kind": "custom", "path": "C:\\ed.exe" } } })).unwrap();
        let e = &s.profile().tools.editor;
        assert_eq!((e.kind.as_str(), e.path.as_str(), e.name.as_str()), (TOOL_CUSTOM, "C:\\ed.exe", "code"), "siblings are untouched");

        let respelled = if cfg!(windows) { "c:\\work\\r\\" } else { "C:\\work\\r" };
        s.apply_patch(Scope::Repo, Some("C:\\work\\r"), &json!({ "commit": { "pushAfter": true } })).unwrap();
        s.apply_patch(Scope::Repo, Some(respelled), &json!({ "merge": { "squash": true } })).unwrap();
        assert_eq!(s.repo_settings.len(), 1, "the same folder spelled differently is one repository");
        let r = &s.repo_settings["C:\\work\\r"];
        assert!(r.commit.push_after && r.merge.squash && r.predict.enabled);
    }

    #[test]
    fn null_resets_a_value_and_lists_are_replaced() {
        let mut s = parse(br#"{ "activeTab": "C:\\r", "recentRepos": ["a", "b"] }"#).unwrap();
        s.apply_patch(Scope::App, None, &json!({ "activeTab": null, "recentRepos": ["z"] })).unwrap();
        assert_eq!((s.active_tab, s.recent_repos), (None, vec!["z".to_string()]));
    }

    #[test]
    fn a_bad_patch_changes_nothing() {
        let mut s = parse(b"{}").unwrap();
        let before = s.clone();
        let wrong_type = s.apply_patch(Scope::App, None, &json!({ "graph": { "showAll": "yes" } }));
        assert!(wrong_type.unwrap_err().starts_with("invalid setting value"));
        let unknown = s.apply_patch(Scope::App, None, &json!({ "ui": { "toastPositon": "top-left" }, "nonsense": 1 })).unwrap_err();
        assert!(unknown.contains("ui.toastPositon") && unknown.contains("nonsense"), "{unknown}");
        assert!(s.apply_patch(Scope::Repo, None, &json!({ "merge": { "squash": true } })).is_err());
        assert!(s.apply_patch(Scope::App, None, &json!([1])).is_err());
        assert_eq!(s, before);
    }

    #[test]
    fn a_patched_value_that_is_clamped_is_not_an_error() {
        let mut s = parse(b"{}").unwrap();
        s.apply_patch(Scope::App, None, &json!({ "autoFetchMinutes": 600 })).unwrap();
        assert_eq!(s.auto_fetch_minutes, 60);
    }

    #[test]
    fn layout_file_lists_and_encodings_stay_usable() {
        let mut s = parse(b"{}").unwrap();
        s.apply_patch(Scope::Profile, None, &json!({ "layout": { "sidebarWidth": 5, "closedSections": ["tags", "nope", "tags"] }, "fileList": { "view": "grid", "sort": "status" } })).unwrap();
        let p = s.profile();
        assert_eq!((p.layout.sidebar_width, p.layout.closed_sections.clone()), (170, vec!["tags".to_string()]));
        assert_eq!((p.file_list.view.as_str(), p.file_list.sort.as_str()), ("path", "status"));
        s.apply_patch(Scope::Repo, Some("C:\\r"), &json!({ "encoding": { "defaultEncoding": "Latin1" } })).unwrap();
        assert_eq!(s.text_encoding("C:\\r").name(), "windows-1252");
        assert_eq!(s.repo_settings.values().next().unwrap().encoding.default_encoding, "windows-1252");
        s.apply_patch(Scope::Repo, Some("C:\\r"), &json!({ "encoding": { "defaultEncoding": "klingon" } })).unwrap();
        assert_eq!(s.text_encoding("C:\\r"), TextEncoding::Utf8);
        assert_eq!(s.text_encoding("C:\\elsewhere"), TextEncoding::Utf8);
    }

    #[test]
    fn launchpad_state_drops_expired_snoozes_and_bad_views() {
        let mut s = parse(b"{}").unwrap();
        let patch = json!({ "launchpad": {
            "pinned": ["github:a/b:pr:1"],
            "snoozed": { "github:a/b:pr:2": { "until": 1, "updated": "x" }, "github:a/b:pr:3": { "until": 0, "updated": "y" }, "github:a/b:pr:4": { "until": 9999999999i64, "updated": "z" } },
            "views": [{ "name": " Mine ", "query": "saga", "provider": "github" }, { "name": "mine", "query": "" }, { "name": "", "query": "q" }, { "name": "Odd", "provider": "svn" }]
        } });
        s.apply_patch(Scope::App, None, &patch).unwrap();
        let lp = &s.launchpad;
        assert_eq!(lp.snoozed.keys().cloned().collect::<Vec<_>>(), ["github:a/b:pr:3", "github:a/b:pr:4"], "an expired snooze is dropped");
        assert_eq!(lp.views.iter().map(|v| (v.name.as_str(), v.provider.as_str())).collect::<Vec<_>>(), [("Mine", "github"), ("Odd", "")]);
        s.apply_patch(Scope::App, None, &json!({ "launchpad": { "snoozed": { "github:a/b:pr:3": null } } })).unwrap();
        assert_eq!(s.launchpad.snoozed.len(), 1, "null removes one snooze");
        s.apply_patch(Scope::App, None, &json!({ "launchpad": { "views": [{ "name": "Corp", "provider": "gitlabSelfManaged" }] } })).unwrap();
        assert_eq!(s.launchpad.views[0].provider, "gitlabSelfManaged", "every service can have a view");
    }

    #[test]
    fn a_self_managed_gitlab_moves_to_its_own_connection() {
        let old = json!({ "version": 2, "profiles": [{ "id": "default", "integrations": { "gitlabHost": "Git.Corp.Example/", "gitlabUser": "ann" } }], "activeProfile": "default" });
        let s = parse(old.to_string().as_bytes()).unwrap();
        let i = &s.profile().integrations;
        assert_eq!((i.host(Provider::Gitlab), i.user(Provider::Gitlab)), (GITLAB_COM, ""));
        assert_eq!((i.host(Provider::GitlabSelfManaged), i.user(Provider::GitlabSelfManaged)), ("git.corp.example", "ann"));
        assert!(!i.git_auth(Provider::Gitlab) && !i.git_auth(Provider::GitlabSelfManaged), "a token from before git sign-in may only read the API");
        assert!(i.git_auth(Provider::Github), "GitHub signed git in before");
        assert!(!i.git_auth(Provider::Bitbucket) && !i.git_auth(Provider::BitbucketServer) && !i.git_auth(Provider::Azure));
        let on = json!({ "version": 2, "profiles": [{ "id": "default", "integrations": { "gitlabGitAuth": true, "azureGitAuth": true } }], "activeProfile": "default" });
        let s = parse(on.to_string().as_bytes()).unwrap();
        assert!(s.profile().integrations.git_auth(Provider::Gitlab) && s.profile().integrations.git_auth(Provider::Azure), "a choice made is kept");
        assert!(i.servers().contains(&(Provider::GitlabSelfManaged, "git.corp.example".into())));
        assert!(!i.servers().iter().any(|(p, _)| *p == Provider::Gitlab), "gitlab.com needs no server entry");

        let com = json!({ "version": 2, "profiles": [{ "id": "default", "integrations": { "gitlabHost": "gitlab.com", "gitlabUser": "rune", "gitlabClientId": "abc 123" } }], "activeProfile": "default" });
        let s = parse(com.to_string().as_bytes()).unwrap();
        let i = &s.profile().integrations;
        assert_eq!((i.user(Provider::Gitlab), i.host(Provider::GitlabSelfManaged), i.own_client_id(Provider::Gitlab)), ("rune", "", "abc123"));
    }

    #[test]
    fn profiles_can_be_created_copied_renamed_switched_and_deleted() {
        let mut s = parse(b"{}").unwrap();
        s.apply_patch(Scope::Profile, None, &json!({ "general": { "rememberTabs": false } })).unwrap();
        let first = s.active_profile.clone();

        s.apply_profile_op(ProfileOp::Create { name: "Work".into(), copy_settings: true }).unwrap();
        s.apply_profile_op(ProfileOp::Create { name: "work".into(), copy_settings: false }).unwrap();
        assert_eq!(s.profiles.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), vec!["Default Profile", "Work", "work 2"]);
        assert!(!s.profiles[1].general.remember_tabs, "copied from the profile in use");
        assert!(s.profiles[2].general.remember_tabs, "started from defaults");
        assert_eq!(s.active_profile, first, "creating does not switch");

        let work = s.profiles[1].id.clone();
        s.apply_profile_op(ProfileOp::Update { id: work.clone(), name: Some("Day job".into()), user_name: Some(" Jane ".into()), user_email: Some("jane@work.example".into()), signing_key: Some("KEY".into()) }).unwrap();
        s.apply_profile_op(ProfileOp::Duplicate { id: work.clone() }).unwrap();
        let copy = s.profiles.last().unwrap().clone();
        assert_eq!((copy.name.as_str(), copy.user_name.as_str(), copy.signing_key.as_deref()), ("Day job copy", "Jane", Some("KEY")));
        assert_ne!(copy.id, work);

        s.apply_profile_op(ProfileOp::Switch { id: work.clone() }).unwrap();
        assert_eq!(s.profile().name, "Day job");
        s.apply_profile_op(ProfileOp::Update { id: work.clone(), name: None, user_name: None, user_email: None, signing_key: Some("  ".into()) }).unwrap();
        assert_eq!(s.profile().signing_key, None);
        assert!(s.apply_profile_op(ProfileOp::Update { id: work.clone(), name: Some(" ".into()), user_name: None, user_email: None, signing_key: None }).is_err());

        s.apply_profile_op(ProfileOp::Delete { id: work }).unwrap();
        assert_eq!(s.active_profile, first, "deleting the profile in use falls back to the first one");
        while s.profiles.len() > 1 {
            let id = s.profiles[1].id.clone();
            s.apply_profile_op(ProfileOp::Delete { id }).unwrap();
        }
        assert!(s.apply_profile_op(ProfileOp::Delete { id: first }).is_err(), "the last profile stays");
        assert!(s.apply_profile_op(ProfileOp::Switch { id: "nope".into() }).is_err());
    }

    #[test]
    fn signing_and_ssh_choices_become_command_overrides() {
        let mut s = parse(b"{}").unwrap();
        assert_eq!(s.git_overrides(), berserker_core::git::Overrides::default(), "defaults leave git config in charge");
        s.apply_patch(Scope::Profile, None, &json!({ "signing": { "format": "ssh", "sshKey": "C:\\k\\id.pub", "commits": "always", "tags": "never" }, "ssh": { "useAgent": false, "privateKey": "C:\\k\\id", "useCredentialHelper": false } })).unwrap();
        let o = s.git_overrides();
        let get = |k: &str| o.config.iter().find(|(key, _)| key == k).map(|(_, v)| v.as_str());
        assert_eq!((get("gpg.format"), get("user.signingKey"), get("commit.gpgSign")), (Some("ssh"), Some("C:\\k\\id.pub"), Some("true")));
        assert_eq!((get("tag.gpgSign"), get("tag.forceSignAnnotated"), get("credential.helper")), (Some("false"), Some("false"), Some("")));
        assert_eq!(o.env, vec![("GIT_SSH_COMMAND".to_string(), "ssh -i 'C:/k/id' -o IdentitiesOnly=yes".to_string())]);

        s.apply_patch(Scope::Profile, None, &json!({ "signing": { "commits": "sometimes", "format": "x509" } })).unwrap();
        assert_eq!((s.profile().signing.commits.as_str(), s.profile().signing.format.as_str()), ("config", ""), "unknown choices fall back");
    }

    #[test]
    fn global_sync_writes_only_what_the_profile_sets() {
        let mut s = parse(b"{}").unwrap();
        assert!(s.global_sync_values().is_empty());
        s.apply_profile_op(ProfileOp::Update { id: s.active_profile.clone(), name: None, user_name: Some("Jane".into()), user_email: Some("jane@x.test".into()), signing_key: Some("ABC".into()) }).unwrap();
        s.apply_patch(Scope::Profile, None, &json!({ "signing": { "format": "openpgp", "commits": "always" }, "git": { "defaultBranch": " trunk " } })).unwrap();
        let v = s.global_sync_values();
        let get = |k: &str| v.iter().find(|(key, _)| key == k).map(|(_, x)| x.as_str());
        assert_eq!((get("user.name"), get("user.email"), get("user.signingkey"), get("commit.gpgsign"), get("init.defaultBranch")), (Some("Jane"), Some("jane@x.test"), Some("ABC"), Some("true"), Some("trunk")));
        assert_eq!(get("tag.forceSignAnnotated"), None);
    }

    #[test]
    fn submodule_updates_follow_the_profile_unless_the_repo_says_otherwise() {
        let mut s = parse(b"{}").unwrap();
        assert!(!s.submodules_auto_update("C:\\r"));
        s.apply_patch(Scope::Profile, None, &json!({ "submodules": { "autoUpdate": true } })).unwrap();
        assert!(s.submodules_auto_update("C:\\r"));
        s.apply_patch(Scope::Repo, Some("C:\\r"), &json!({ "submodules": { "autoUpdate": "off" } })).unwrap();
        assert!(!s.submodules_auto_update("C:\\r"));
        s.apply_patch(Scope::Repo, Some("C:\\r"), &json!({ "submodules": { "autoUpdate": "maybe" } })).unwrap();
        assert!(s.submodules_auto_update("C:\\r"), "an unknown value means default");
    }

    #[test]
    fn profile_settings_follow_the_profile_in_use() {
        let mut s = parse(b"{}").unwrap();
        s.apply_profile_op(ProfileOp::Create { name: "Other".into(), copy_settings: false }).unwrap();
        let other = s.profiles[1].id.clone();
        s.apply_patch(Scope::Profile, None, &json!({ "repoInit": { "lastPath": "D:\\one" } })).unwrap();
        s.apply_profile_op(ProfileOp::Switch { id: other }).unwrap();
        assert_eq!(s.profile().repo_init.last_path, "");
        s.apply_patch(Scope::Profile, None, &json!({ "repoInit": { "lastPath": "D:\\two" } })).unwrap();
        assert_eq!((s.profiles[0].repo_init.last_path.as_str(), s.profiles[1].repo_init.last_path.as_str()), ("D:\\one", "D:\\two"));
    }
}
