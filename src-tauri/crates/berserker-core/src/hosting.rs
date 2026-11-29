//! Which hosting service a remote points at, and web addresses on it. No network access here.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Provider {
    Github,
    /// gitlab.com
    Gitlab,
    /// A GitLab instance of its own, connected beside gitlab.com.
    GitlabSelfManaged,
    /// bitbucket.org
    Bitbucket,
    /// Bitbucket Data Center (and the older Server), always self-hosted.
    BitbucketServer,
    /// Azure DevOps Services (dev.azure.com) or a self-hosted Azure DevOps Server.
    Azure,
}

/// The one host of the GitLab.com connection.
pub const GITLAB_COM: &str = "gitlab.com";

pub const ALL: [Provider; 6] = [Provider::Github, Provider::Gitlab, Provider::GitlabSelfManaged, Provider::Bitbucket, Provider::BitbucketServer, Provider::Azure];

impl Provider {
    pub fn word(self) -> &'static str {
        match self {
            Provider::Github => "github",
            Provider::Gitlab => "gitlab",
            Provider::GitlabSelfManaged => "gitlabSelfManaged",
            Provider::Bitbucket => "bitbucket",
            Provider::BitbucketServer => "bitbucketServer",
            Provider::Azure => "azure",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Provider::Github => "GitHub",
            Provider::Gitlab => "GitLab",
            Provider::GitlabSelfManaged => "GitLab Self-Managed",
            Provider::Bitbucket => "Bitbucket",
            Provider::BitbucketServer => "Bitbucket Data Center",
            Provider::Azure => "Azure DevOps",
        }
    }

    pub fn from_word(word: &str) -> Option<Provider> {
        ALL.into_iter().find(|p| p.word() == word)
    }

    /// GitLab.com or a self-managed GitLab: the same API, merge requests and URLs.
    pub fn is_gitlab(self) -> bool {
        matches!(self, Provider::Gitlab | Provider::GitlabSelfManaged)
    }

    /// REST API root for a connection's host. For Azure DevOps the host includes the organisation
    /// (`dev.azure.com/org`) or, self-hosted, the collection.
    pub fn api_root(self, host: &str) -> String {
        match (self, host) {
            (Provider::Github, "github.com") => "https://api.github.com".into(),
            (Provider::Github, h) => format!("https://{h}/api/v3"),
            (Provider::Gitlab | Provider::GitlabSelfManaged, h) => format!("https://{h}/api/v4"),
            (Provider::Bitbucket, _) => "https://api.bitbucket.org/2.0".into(),
            (Provider::BitbucketServer, h) => format!("https://{h}/rest/api/1.0"),
            (Provider::Azure, h) => format!("https://{h}"),
        }
    }
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct HostRepo {
    pub provider: Provider,
    /// What the connection is keyed by: `github.com`, `bitbucket.org`, a server (with its context
    /// path), or for Azure DevOps `dev.azure.com/<organisation>`.
    pub host: String,
    /// Owner; the whole group path on GitLab, the project key on Bitbucket Data Center, the project
    /// on Azure DevOps.
    pub owner: String,
    pub name: String,
}

/// Where a remote URL points: the host, the port when it is not the scheme's usual one, and the path.
struct Remote {
    host: String,
    /// `host:port` for a port of its own, else the host.
    authority: String,
    /// The port belongs to SSH, so it never matches a server's HTTPS port.
    ssh: bool,
    path: String,
}

/// `host[:port]` in lower case, without the usual port of `scheme`.
pub fn authority_of(scheme: &str, authority: &str) -> String {
    let a = authority.to_ascii_lowercase();
    let usual = match scheme {
        "https" => ":443",
        "http" => ":80",
        "ssh" => ":22",
        _ => "",
    };
    match a.strip_suffix(usual) {
        Some(bare) if !usual.is_empty() => bare.to_string(),
        _ => a,
    }
}

/// Host and path of a remote URL: https, ssh://, and scp-like `git@host:path`.
fn host_and_path(url: &str) -> Option<Remote> {
    let url = url.trim();
    let (scheme, rest) = match url.split_once("://") {
        Some((s, rest)) if ["https", "http", "ssh", "git"].contains(&s.to_ascii_lowercase().as_str()) => (s.to_ascii_lowercase(), Some(rest)),
        _ => (String::new(), None),
    };
    let (authority, path, ssh) = if let Some(rest) = rest {
        let (authority, path) = rest.split_once('/')?;
        (authority_of(&scheme, authority.rsplit('@').next()?), path.to_string(), scheme == "ssh")
    } else if let Some((left, path)) = url.split_once(':') {
        if left.contains('/') || left.len() < 2 || left.ends_with(['\\']) || path.starts_with('\\') {
            return None;
        }
        (left.rsplit('@').next()?.to_ascii_lowercase(), path.to_string(), true)
    } else {
        return None;
    };
    let host = authority.split(':').next().unwrap_or("").to_string();
    let path = path.trim_matches('/').trim_end_matches(".git").to_string();
    if host.is_empty() || !path.contains('/') {
        return None;
    }
    Some(Remote { host, authority, ssh, path })
}

/// A connection's server as it is keyed: `host[:port]` in lower case, a context path as given.
pub fn server_key(host: &str) -> String {
    let h = host.trim().trim_end_matches('/');
    match h.split_once('/') {
        Some((authority, path)) => format!("{}/{path}", authority_of("https", authority)),
        None => authority_of("https", h),
    }
}

/// Percent-decoding for path segments (Azure DevOps project names keep their spaces as %20).
fn decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}
/// `owner/name` from the last two segments, refusing nested owners where the service has none.
fn owner_name(provider: Provider, host: String, path: &str) -> Option<HostRepo> {
    let (owner, name) = path.rsplit_once('/')?;
    if matches!(provider, Provider::Github | Provider::Bitbucket | Provider::BitbucketServer) && owner.contains('/') {
        return None;
    }
    Some(HostRepo { provider, host, owner: owner.to_string(), name: name.to_string() })
}

/// Azure DevOps paths: `org/project/_git/repo`, `v3/org/project/repo` (SSH), `project/_git/repo`
/// on `org.visualstudio.com`, and `collection/project/_git/repo` on a server.
fn azure(base: String, path: &str) -> Option<HostRepo> {
    let parts: Vec<&str> = path.split('/').collect();
    let (prefix, project, repo) = match parts.iter().position(|p| *p == "_git") {
        Some(i) if i >= 1 && i + 1 < parts.len() => (parts[..i - 1].join("/"), parts[i - 1], parts[i + 1]),
        _ => return None,
    };
    let host = if prefix.is_empty() { base } else { format!("{base}/{prefix}") };
    Some(HostRepo { provider: Provider::Azure, host, owner: decode(project), name: decode(repo) })
}

/// The hosting repository for a remote URL: github.com, gitlab.com, bitbucket.org and dev.azure.com
/// are known (gitlab.com is always GitLab.com, never a self-managed connection); self-hosted servers come
/// from `extra` (host, with a port and a context path where it has them).
pub fn parse_remote(url: &str, extra: &[(Provider, String)]) -> Option<HostRepo> {
    let Remote { host, authority, ssh, path } = host_and_path(url)?;
    match host.as_str() {
        "github.com" | "ssh.github.com" => return owner_name(Provider::Github, "github.com".into(), &path),
        GITLAB_COM | "altssh.gitlab.com" => return owner_name(Provider::Gitlab, GITLAB_COM.into(), &path),
        "bitbucket.org" | "altssh.bitbucket.org" => return owner_name(Provider::Bitbucket, "bitbucket.org".into(), &path),
        "dev.azure.com" => return azure("dev.azure.com".into(), &path),
        "ssh.dev.azure.com" | "vs-ssh.visualstudio.com" => {
            let mut it = path.splitn(4, '/');
            let (_v3, org, project, repo) = (it.next()?, it.next()?, it.next()?, it.next()?);
            return Some(HostRepo { provider: Provider::Azure, host: format!("dev.azure.com/{org}"), owner: decode(project), name: decode(repo) });
        }
        h if h.ends_with(".visualstudio.com") => {
            let org = h.trim_end_matches(".visualstudio.com");
            return azure(format!("dev.azure.com/{org}"), path.strip_prefix("DefaultCollection/").unwrap_or(&path));
        }
        _ => {}
    }
    let full = format!("{authority}/{path}");
    let lower = full.to_ascii_lowercase();
    // A server with a context path (`host/bitbucket`) keeps it in https URLs. SSH has a port of its own and
    // may leave the context path out (Bitbucket Server) or keep it (an Azure DevOps Server collection).
    let (provider, key, rest) = extra.iter().find_map(|(p, h)| {
        let h = server_key(h);
        if h.is_empty() {
            return None;
        }
        let (server, context) = h.split_once('/').unwrap_or((h.as_str(), ""));
        if ssh {
            if server.split(':').next() != Some(host.as_str()) {
                return None;
            }
            let inside = !context.is_empty() && path.to_ascii_lowercase().starts_with(&format!("{}/", context.to_ascii_lowercase()));
            return Some((*p, h.clone(), if inside { path[context.len() + 1..].to_string() } else { path.clone() }));
        }
        if lower.starts_with(&format!("{}/", h.to_ascii_lowercase())) {
            return Some((*p, h.clone(), full[h.len() + 1..].to_string()));
        }
        (server == authority).then(|| (*p, h.clone(), path.clone()))
    })?;
    match provider {
        Provider::BitbucketServer => owner_name(provider, key, rest.strip_prefix("scm/").unwrap_or(&rest)),
        Provider::Azure => azure(key, &rest),
        _ => owner_name(provider, key, &rest),
    }
}
fn enc(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' | b'/' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// Like `enc`, but `/` is encoded too (query values and single path segments).
fn enc_all(s: &str) -> String {
    enc(s).replace('/', "%2F")
}

impl HostRepo {
    pub fn web(&self) -> String {
        match self.provider {
            Provider::BitbucketServer => format!("https://{}/projects/{}/repos/{}", self.host, enc_all(&self.owner), enc_all(&self.name)),
            Provider::Azure => format!("https://{}/{}/_git/{}", self.host, enc_all(&self.owner), enc_all(&self.name)),
            _ => format!("https://{}/{}/{}", self.host, self.owner, self.name),
        }
    }

    pub fn commit_url(&self, sha: &str) -> String {
        match self.provider {
            Provider::Github => format!("{}/commit/{sha}", self.web()),
            Provider::Gitlab | Provider::GitlabSelfManaged => format!("{}/-/commit/{sha}", self.web()),
            Provider::Bitbucket | Provider::BitbucketServer => format!("{}/commits/{sha}", self.web()),
            Provider::Azure => format!("{}/commit/{sha}", self.web()),
        }
    }

    pub fn branch_url(&self, branch: &str) -> String {
        match self.provider {
            Provider::Github => format!("{}/tree/{}", self.web(), enc(branch)),
            Provider::Gitlab | Provider::GitlabSelfManaged => format!("{}/-/tree/{}", self.web(), enc(branch)),
            Provider::Bitbucket => format!("{}/branch/{}", self.web(), enc(branch)),
            Provider::BitbucketServer => format!("{}/browse?at={}", self.web(), enc_all(&format!("refs/heads/{branch}"))),
            Provider::Azure => format!("{}?version=GB{}", self.web(), enc_all(branch)),
        }
    }

    pub fn file_url(&self, rev: &str, path: &str) -> String {
        match self.provider {
            Provider::Github => format!("{}/blob/{}/{}", self.web(), enc(rev), enc(path)),
            Provider::Gitlab | Provider::GitlabSelfManaged => format!("{}/-/blob/{}/{}", self.web(), enc(rev), enc(path)),
            Provider::Bitbucket => format!("{}/src/{}/{}", self.web(), enc(rev), enc(path)),
            Provider::BitbucketServer => format!("{}/browse/{}?at={}", self.web(), enc(path), enc_all(rev)),
            Provider::Azure => format!("{}?path={}&version=GC{}", self.web(), enc_all(&format!("/{path}")), enc_all(rev)),
        }
    }

    /// The service's own "new pull request" page for `head` into `base`.
    pub fn new_pr_url(&self, head: &str, base: &str) -> String {
        match self.provider {
            Provider::Github => format!("{}/compare/{}...{}?expand=1", self.web(), enc(base), enc(head)),
            Provider::Gitlab | Provider::GitlabSelfManaged => format!("{}/-/merge_requests/new?merge_request[source_branch]={}&merge_request[target_branch]={}", self.web(), enc(head), enc(base)),
            Provider::Bitbucket => format!("{}/pull-requests/new?source={}&dest={}", self.web(), enc_all(head), enc_all(base)),
            Provider::BitbucketServer => format!("{}/pull-requests?create&sourceBranch={}&targetBranch={}", self.web(), enc_all(&format!("refs/heads/{head}")), enc_all(&format!("refs/heads/{base}"))),
            Provider::Azure => format!("{}/pullrequestcreate?sourceRef={}&targetRef={}", self.web(), enc_all(head), enc_all(base)),
        }
    }

    /// A pull request's page; the APIs of Bitbucket Data Center and Azure DevOps leave it out.
    pub fn pr_url(&self, number: u64) -> String {
        match self.provider {
            Provider::Github => format!("{}/pull/{number}", self.web()),
            Provider::Gitlab | Provider::GitlabSelfManaged => format!("{}/-/merge_requests/{number}", self.web()),
            Provider::Bitbucket => format!("{}/pull-requests/{number}", self.web()),
            Provider::BitbucketServer => format!("{}/pull-requests/{number}/overview", self.web()),
            Provider::Azure => format!("{}/pullrequest/{number}", self.web()),
        }
    }

    /// GitLab addresses a project by its URL-encoded path.
    pub fn gitlab_id(&self) -> String {
        format!("{}/{}", self.owner, self.name).replace('/', "%2F")
    }

    /// The ref a pull request's head can be fetched from, when the service publishes one.
    /// Bitbucket Cloud has none; Azure DevOps only has the merge result, so its branches are fetched instead.
    pub fn pr_ref(&self, number: u64) -> Option<String> {
        match self.provider {
            Provider::Github => Some(format!("pull/{number}/head")),
            Provider::Gitlab | Provider::GitlabSelfManaged => Some(format!("merge-requests/{number}/head")),
            Provider::BitbucketServer => Some(format!("refs/pull-requests/{number}/from")),
            Provider::Bitbucket | Provider::Azure => None,
        }
    }

    /// Path segments for API calls, encoded.
    pub fn owner_enc(&self) -> String {
        enc_all(&self.owner)
    }

    pub fn name_enc(&self) -> String {
        enc_all(&self.name)
    }
}

/// Encodes a query value or path segment for the integrations' API calls.
pub fn encode_component(s: &str) -> String {
    enc_all(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remote_urls_of_every_shape() {
        for url in ["https://github.com/rune/saga.git", "https://user@github.com/rune/saga", "git@github.com:rune/saga.git", "ssh://git@ssh.github.com:443/rune/saga.git", "https://github.com/rune/saga/"] {
            let r = parse_remote(url, &[]).unwrap_or_else(|| panic!("{url}"));
            assert_eq!((r.provider, r.host.as_str(), r.owner.as_str(), r.name.as_str()), (Provider::Github, "github.com", "rune", "saga"), "{url}");
        }
        let g = parse_remote("git@gitlab.com:group/sub/proj.git", &[]).unwrap();
        assert_eq!((g.provider, g.owner.as_str(), g.name.as_str()), (Provider::Gitlab, "group/sub", "proj"));
        assert_eq!(g.gitlab_id(), "group%2Fsub%2Fproj");
        let own = parse_remote("https://git.example.org/team/app.git", &[(Provider::GitlabSelfManaged, "git.example.org".into())]).unwrap();
        assert_eq!(own.provider, Provider::GitlabSelfManaged);
        assert_eq!(Provider::GitlabSelfManaged.api_root("git.example.org"), "https://git.example.org/api/v4");
        assert_eq!(Provider::Github.api_root("ghe.corp"), "https://ghe.corp/api/v3");
        assert!(parse_remote("https://example.org/a/b.git", &[]).is_none());
        assert!(parse_remote(r"C:\repos\bare.git", &[]).is_none(), "a Windows path is not scp-style");
        assert!(parse_remote("/srv/git/x.git", &[]).is_none());
        assert!(parse_remote("https://github.com/a/b/c", &[]).is_none(), "GitHub has no nested owners");
    }

    #[test]
    fn gitlab_com_and_self_managed_remotes() {
        let both = [(Provider::GitlabSelfManaged, "git.corp.example".to_string())];
        for url in ["https://git.corp.example/team/sub/app.git", "git@git.corp.example:team/sub/app.git", "ssh://git@git.corp.example:2222/team/sub/app.git"] {
            let r = parse_remote(url, &both).unwrap_or_else(|| panic!("{url}"));
            assert_eq!((r.provider, r.host.as_str(), r.owner.as_str(), r.name.as_str()), (Provider::GitlabSelfManaged, "git.corp.example", "team/sub", "app"), "{url}");
        }
        let g = parse_remote("https://gitlab.com/g/p.git", &both).unwrap();
        assert_eq!((g.provider, g.host.as_str()), (Provider::Gitlab, "gitlab.com"));
        let wrong = [(Provider::GitlabSelfManaged, "gitlab.com".to_string())];
        assert_eq!(parse_remote("git@gitlab.com:g/p.git", &wrong).unwrap().provider, Provider::Gitlab, "gitlab.com stays GitLab.com");

        let ctx = [(Provider::GitlabSelfManaged, "git.corp.example/gitlab".to_string())];
        let r = parse_remote("https://git.corp.example/gitlab/team/app.git", &ctx).unwrap();
        assert_eq!((r.host.as_str(), r.owner.as_str(), r.name.as_str()), ("git.corp.example/gitlab", "team", "app"));
        assert_eq!(r.pr_url(4), "https://git.corp.example/gitlab/team/app/-/merge_requests/4");
        assert_eq!(r.pr_ref(4).as_deref(), Some("merge-requests/4/head"));
        assert_eq!(Provider::GitlabSelfManaged.api_root(&r.host), "https://git.corp.example/gitlab/api/v4");

        assert!(Provider::GitlabSelfManaged.is_gitlab() && Provider::Gitlab.is_gitlab() && !Provider::Github.is_gitlab());
        for p in ALL {
            assert_eq!(Provider::from_word(p.word()), Some(p));
            assert_eq!(serde_json::to_string(&p).unwrap(), format!("\"{}\"", p.word()), "the word is the name the app sends");
        }
        assert_eq!(Provider::from_word("nope"), None);
    }

    #[test]
    fn bitbucket_and_azure_remotes() {
        for url in ["https://rune@bitbucket.org/vikings/saga.git", "git@bitbucket.org:vikings/saga.git"] {
            let r = parse_remote(url, &[]).unwrap_or_else(|| panic!("{url}"));
            assert_eq!((r.provider, r.host.as_str(), r.owner.as_str(), r.name.as_str()), (Provider::Bitbucket, "bitbucket.org", "vikings", "saga"), "{url}");
        }
        let dc = [(Provider::BitbucketServer, "git.corp.example".to_string())];
        for url in ["https://git.corp.example/scm/saga/longship.git", "ssh://git@git.corp.example:7999/saga/longship.git"] {
            let r = parse_remote(url, &dc).unwrap_or_else(|| panic!("{url}"));
            assert_eq!((r.provider, r.host.as_str(), r.owner.as_str(), r.name.as_str()), (Provider::BitbucketServer, "git.corp.example", "saga", "longship"), "{url}");
        }
        let ctx = [(Provider::BitbucketServer, "git.corp.example/bitbucket".to_string())];
        let r = parse_remote("https://git.corp.example/bitbucket/scm/saga/longship.git", &ctx).unwrap();
        assert_eq!((r.host.as_str(), r.owner.as_str()), ("git.corp.example/bitbucket", "saga"));
        assert_eq!(r.web(), "https://git.corp.example/bitbucket/projects/saga/repos/longship");

        for url in [
            "https://dev.azure.com/vikings/Saga%20Project/_git/longship",
            "https://vikings@dev.azure.com/vikings/Saga%20Project/_git/longship",
            "git@ssh.dev.azure.com:v3/vikings/Saga%20Project/longship",
            "https://vikings.visualstudio.com/Saga%20Project/_git/longship",
            "https://vikings.visualstudio.com/DefaultCollection/Saga%20Project/_git/longship",
            "vikings@vs-ssh.visualstudio.com:v3/vikings/Saga%20Project/longship",
        ] {
            let r = parse_remote(url, &[]).unwrap_or_else(|| panic!("{url}"));
            assert_eq!((r.provider, r.host.as_str(), r.owner.as_str(), r.name.as_str()), (Provider::Azure, "dev.azure.com/vikings", "Saga Project", "longship"), "{url}");
        }
        let server = [(Provider::Azure, "tfs.corp/DefaultCollection".to_string())];
        let r = parse_remote("https://tfs.corp/DefaultCollection/Saga/_git/longship", &server).unwrap();
        assert_eq!((r.host.as_str(), r.owner.as_str(), r.name.as_str()), ("tfs.corp/DefaultCollection", "Saga", "longship"), "keyed as the connection is");
        let lower = parse_remote("https://TFS.corp/defaultcollection/Saga/_git/longship", &server).unwrap();
        assert_eq!(lower.host, "tfs.corp/DefaultCollection", "a context path matches in any case");
        for url in ["ssh://tfs.corp:22/DefaultCollection/Saga/_git/longship", "ssh://tfs.corp:2222/DefaultCollection/Saga/_git/longship"] {
            let r = parse_remote(url, &server).unwrap_or_else(|| panic!("{url}"));
            assert_eq!((r.host.as_str(), r.owner.as_str(), r.name.as_str()), ("tfs.corp/DefaultCollection", "Saga", "longship"), "SSH keeps the collection: {url}");
            assert_eq!(r.web(), "https://tfs.corp/DefaultCollection/Saga/_git/longship");
        }
    }

    #[test]
    fn servers_on_ports_of_their_own() {
        let gl = [(Provider::GitlabSelfManaged, "git.corp.example:8443".to_string())];
        for url in ["https://git.corp.example:8443/team/app.git", "ssh://git@git.corp.example:2222/team/app.git", "git@git.corp.example:team/app.git"] {
            let r = parse_remote(url, &gl).unwrap_or_else(|| panic!("{url}"));
            assert_eq!((r.provider, r.host.as_str(), r.owner.as_str(), r.name.as_str()), (Provider::GitlabSelfManaged, "git.corp.example:8443", "team", "app"), "{url}");
        }
        assert!(parse_remote("https://git.corp.example/team/app.git", &gl).is_none(), "port 443 is another server");
        assert!(parse_remote("https://git.corp.example:9443/team/app.git", &gl).is_none());
        let plain = [(Provider::BitbucketServer, "git.corp.example".to_string())];
        assert_eq!(parse_remote("https://git.corp.example:443/scm/saga/longship.git", &plain).unwrap().host, "git.corp.example", "the usual port is no port");
        assert!(parse_remote("https://git.corp.example:8443/scm/saga/longship.git", &plain).is_none());
        let ctx = [(Provider::BitbucketServer, "git.corp.example:7990/bitbucket".to_string())];
        let r = parse_remote("https://git.corp.example:7990/bitbucket/scm/saga/longship.git", &ctx).unwrap();
        assert_eq!((r.host.as_str(), r.owner.as_str(), r.name.as_str()), ("git.corp.example:7990/bitbucket", "saga", "longship"));
        assert_eq!(r.web(), "https://git.corp.example:7990/bitbucket/projects/saga/repos/longship");
        assert_eq!(parse_remote("ssh://git@git.corp.example:7999/saga/longship.git", &ctx).unwrap().host, "git.corp.example:7990/bitbucket");
        assert_eq!(server_key(" Git.Corp.Example:443/GitLab/ "), "git.corp.example/GitLab");
        assert_eq!(authority_of("https", "Host:8443"), "host:8443");
    }

    #[test]
    fn web_addresses() {
        let r = parse_remote("git@github.com:rune/saga.git", &[]).unwrap();
        assert_eq!(r.web(), "https://github.com/rune/saga");
        assert_eq!(r.branch_url("feature/x y"), "https://github.com/rune/saga/tree/feature/x%20y");
        assert_eq!(r.file_url("abc", "src/[core]/a.lua"), "https://github.com/rune/saga/blob/abc/src/%5Bcore%5D/a.lua");
        assert_eq!(r.new_pr_url("feature/x", "main"), "https://github.com/rune/saga/compare/main...feature/x?expand=1");
        assert_eq!(r.pr_ref(12).as_deref(), Some("pull/12/head"));
        let g = parse_remote("https://gitlab.com/g/p.git", &[]).unwrap();
        assert_eq!(g.commit_url("abc"), "https://gitlab.com/g/p/-/commit/abc");
        assert_eq!(g.pr_ref(3).as_deref(), Some("merge-requests/3/head"));

        let b = parse_remote("git@bitbucket.org:vikings/saga.git", &[]).unwrap();
        assert_eq!(b.commit_url("abc"), "https://bitbucket.org/vikings/saga/commits/abc");
        assert_eq!(b.file_url("abc", "a b.txt"), "https://bitbucket.org/vikings/saga/src/abc/a%20b.txt");
        assert_eq!(b.new_pr_url("feature/x", "main"), "https://bitbucket.org/vikings/saga/pull-requests/new?source=feature%2Fx&dest=main");
        assert_eq!(b.pr_ref(4), None);

        let dc = parse_remote("https://git.corp/scm/saga/longship.git", &[(Provider::BitbucketServer, "git.corp".into())]).unwrap();
        assert_eq!(dc.branch_url("feature/x"), "https://git.corp/projects/saga/repos/longship/browse?at=refs%2Fheads%2Ffeature%2Fx");
        assert_eq!(dc.pr_url(7), "https://git.corp/projects/saga/repos/longship/pull-requests/7/overview");
        assert_eq!(dc.pr_ref(7).as_deref(), Some("refs/pull-requests/7/from"));
        assert_eq!(Provider::BitbucketServer.api_root("git.corp"), "https://git.corp/rest/api/1.0");

        let az = parse_remote("https://dev.azure.com/vikings/Saga%20Project/_git/longship", &[]).unwrap();
        assert_eq!(az.web(), "https://dev.azure.com/vikings/Saga%20Project/_git/longship");
        assert_eq!(az.file_url("abc", "src/a.rs"), "https://dev.azure.com/vikings/Saga%20Project/_git/longship?path=%2Fsrc%2Fa.rs&version=GCabc");
        assert_eq!(az.pr_url(9), "https://dev.azure.com/vikings/Saga%20Project/_git/longship/pullrequest/9");
        assert_eq!(Provider::Azure.api_root(&az.host), "https://dev.azure.com/vikings");
    }
}
