//! GitHub, GitLab (GitLab.com and Self-Managed), Bitbucket (Cloud and Data Center) and Azure DevOps: pull
//! requests, issues and links.
//! Tokens live in Windows Credential Manager (the Secret Service keyring on Linux), never in settings.json.
//! Every request here answers something the user did (connect, refresh, create); nothing polls.

use crate::commands::{blocking, st};
use crate::state::{ApiError, ApiResult};
use crate::oauth_apps::{BUILT_IN_GITHUB_CLIENT_ID, BUILT_IN_GITLAB_CLIENT_ID};
use berserker_core::hosting::{self, encode_component as enc, HostRepo, Provider, GITLAB_COM};
use berserker_core::Repo;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::time::Duration;
use tauri::AppHandle;

const SERVICE: &str = "GitBerserker";
/// The token store's name in error messages.
const STORE: &str = if cfg!(windows) { "Credential Manager" } else { "Keyring" };
const NOT_HOSTED: &str = "this repository's remote is not on a connected kind of service (GitHub, GitLab, Bitbucket, Azure DevOps)";
/// Where the connections are set up, for messages that send the user there.
const PREFERENCES: &str = "Preferences, Git Integrations";

/// A self-managed GitLab keeps the name its token had when it was the GitLab connection; the host tells
/// it from gitlab.com. The host is in lower case, as it always was before context paths kept their case:
/// the Linux keyring compares names exactly, and a remote may spell an organization differently.
fn account(profile: &str, provider: Provider, host: &str) -> String {
    let word = if provider.is_gitlab() { Provider::Gitlab.word() } else { provider.word() };
    format!("{profile}/{word}/{}", host.to_ascii_lowercase())
}

fn service() -> String {
    crate::scratch_tag().map_or_else(|| SERVICE.to_string(), |tag| format!("{SERVICE}-{tag}"))
}

fn entry(account: &str) -> ApiResult<keyring::Entry> {
    keyring::Entry::new(&service(), account).map_err(|e| ApiError::msg(format!("{STORE}: {e}")))
}

fn token_entry(profile: &str, provider: Provider, host: &str) -> ApiResult<keyring::Entry> {
    entry(&account(profile, provider, host))
}

pub(crate) fn read_token(profile: &str, provider: Provider, host: &str) -> Option<String> {
    if host.is_empty() {
        return None;
    }
    token_entry(profile, provider, host).ok()?.get_password().ok().filter(|t| !t.is_empty())
}

/// One service connection: where, the token, and the login some services send with it.
struct Conn {
    provider: Provider,
    host: String,
    token: String,
    login: String,
}

/// The active profile's connection to `provider`. It may renew an OAuth token over the network, so call
/// it inside `blocking`.
fn connection(app: &AppHandle, provider: Provider) -> ApiResult<Conn> {
    let (profile, host, login) = {
        let state = st(app);
        let s = state.settings.read().unwrap();
        let p = s.profile();
        (p.id.clone(), p.integrations.host(provider).to_string(), p.integrations.login(provider).to_string())
    };
    let token = current_token(&profile, provider, &host).ok_or_else(|| ApiError::msg(format!("{} is not connected; sign in or add a token under {PREFERENCES}", provider.name())))?;
    Ok(Conn { provider, host, token, login })
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(20))).http_status_as_error(false).build().into()
}

fn basic(user: &str, password: &str) -> String {
    format!("Basic {}", berserker_core::files::base64(format!("{user}:{password}").as_bytes()))
}

fn authorise<B>(req: ureq::RequestBuilder<B>, c: &Conn) -> ureq::RequestBuilder<B> {
    let req = req.header("User-Agent", "GitBerserker").header("Accept", "application/json");
    let bearer = format!("Bearer {}", c.token);
    match c.provider {
        Provider::Github => req.header("Authorization", &bearer).header("X-GitHub-Api-Version", "2022-11-28"),
        // Bearer carries OAuth tokens and personal, project and group access tokens alike.
        Provider::Gitlab | Provider::GitlabSelfManaged => req.header("Authorization", &bearer),
        // An Atlassian API token goes with the account email; an access token stands alone.
        Provider::Bitbucket if !c.login.is_empty() => req.header("Authorization", &basic(&c.login, &c.token)),
        Provider::Bitbucket | Provider::BitbucketServer => req.header("Authorization", &bearer),
        Provider::Azure => req.header("Authorization", &basic("", &c.token)),
    }
}

fn detail(body: &Value) -> String {
    let pick = |v: Option<&Value>| v.and_then(Value::as_str).map(str::to_string);
    pick(body.get("message"))
        .or_else(|| pick(body.pointer("/error/message")))
        .or_else(|| pick(body.get("error")))
        .or_else(|| pick(body.pointer("/errors/0/message")))
        .unwrap_or_default()
}

fn check(provider: Provider, status: u16, body: Value) -> ApiResult<Value> {
    // Azure DevOps answers a bad token with 203 and a sign-in page.
    if (200..300).contains(&status) && !(status == 203 && body.is_null()) {
        return Ok(body);
    }
    let detail = detail(&body);
    let reason = match status {
        401 | 203 => "the token was refused".to_string(),
        403 => format!("access was denied{}", if detail.is_empty() { String::new() } else { format!(": {detail}") }),
        404 => "not found, or the token cannot see it".to_string(),
        409 | 422 | 400 => format!("the request was not accepted: {detail}"),
        _ => format!("HTTP {status} {detail}"),
    };
    Err(ApiError::msg(format!("{}: {reason}", provider.name())))
}

fn url_for(c: &Conn, path: &str) -> String {
    format!("{}{path}", c.provider.api_root(&c.host))
}

/// The body, and the user name Bitbucket Data Center reports for the token.
fn send(c: &Conn, path: &str, payload: Option<&Value>) -> ApiResult<(Value, String)> {
    let url = url_for(c, path);
    let fail = |e: ureq::Error| ApiError::msg(format!("{}: {e}", c.provider.name()));
    let mut resp = match payload {
        Some(p) => authorise(agent().post(&url), c).send_json(p).map_err(fail)?,
        None => authorise(agent().get(&url), c).call().map_err(fail)?,
    };
    let status = resp.status().as_u16();
    let user = resp.headers().get("X-AUSERNAME").and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
    let body: Value = resp.body_mut().read_json().unwrap_or(Value::Null);
    Ok((check(c.provider, status, body)?, user))
}

fn get(c: &Conn, path: &str) -> ApiResult<Value> {
    send(c, path, None).map(|(v, _)| v)
}

fn post(c: &Conn, path: &str, payload: &Value) -> ApiResult<Value> {
    send(c, path, Some(payload)).map(|(v, _)| v)
}

fn s(v: &Value, path: &[&str]) -> String {
    path.iter().try_fold(v, |acc, k| acc.get(k)).and_then(|x| x.as_str()).unwrap_or("").to_string()
}

fn first(options: &[String]) -> String {
    options.iter().find(|x| !x.is_empty()).cloned().unwrap_or_default()
}

fn num(v: &Value, key: &str) -> u64 {
    v.get(key).and_then(Value::as_u64).unwrap_or(0)
}

fn flag(v: &Value, key: &str) -> bool {
    v.get(key).and_then(Value::as_bool).unwrap_or(false)
}

/// Milliseconds since 1970 as an RFC 3339 UTC time, so every service's items sort the same way.
fn iso_from_millis(ms: i64) -> String {
    if ms <= 0 {
        return String::new();
    }
    let secs = ms.div_euclid(1000);
    let (days, rem) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z", rem / 3600, rem % 3600 / 60, rem % 60)
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    pub provider: Provider,
    pub kind: &'static str,
    pub number: u64,
    pub title: String,
    pub author: String,
    /// `owner/name`, the GitLab project path, `PROJECT/repo` or the Azure DevOps `project/repo`.
    pub repo: String,
    pub url: String,
    pub head: String,
    pub base: String,
    pub draft: bool,
    /// The head branch is in another repository (a fork).
    pub cross: bool,
    /// Where a fork's branch can be fetched from, when the service publishes no pull request ref.
    pub head_url: String,
    pub updated: String,
}

fn github_item(v: &Value, kind: &'static str) -> Item {
    let repo = s(v, &["repository_url"]).rsplitn(3, '/').take(2).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join("/");
    let repo = if repo.is_empty() { s(v, &["base", "repo", "full_name"]) } else { repo };
    let cross = v.get("head").is_some() && s(v, &["head", "repo", "full_name"]) != s(v, &["base", "repo", "full_name"]);
    Item {
        provider: Provider::Github,
        kind,
        number: num(v, "number"),
        title: s(v, &["title"]),
        author: s(v, &["user", "login"]),
        repo,
        url: s(v, &["html_url"]),
        head: s(v, &["head", "ref"]),
        base: s(v, &["base", "ref"]),
        draft: flag(v, "draft"),
        cross,
        head_url: if cross { s(v, &["head", "repo", "clone_url"]) } else { String::new() },
        updated: s(v, &["updated_at"]),
    }
}

fn gitlab_item(v: &Value, kind: &'static str, provider: Provider) -> Item {
    let full = s(v, &["references", "full"]);
    let repo = full.split(['!', '#']).next().unwrap_or("").to_string();
    Item {
        provider,
        kind,
        number: num(v, "iid"),
        title: s(v, &["title"]),
        author: s(v, &["author", "username"]),
        repo,
        url: s(v, &["web_url"]),
        head: s(v, &["source_branch"]),
        base: s(v, &["target_branch"]),
        draft: v.get("draft").or_else(|| v.get("work_in_progress")).and_then(Value::as_bool).unwrap_or(false),
        cross: matches!((v.get("source_project_id"), v.get("target_project_id")), (Some(a), Some(b)) if a != b),
        head_url: String::new(),
        updated: s(v, &["updated_at"]),
    }
}

fn bitbucket_item(v: &Value) -> Item {
    let (src, dst) = (s(v, &["source", "repository", "full_name"]), s(v, &["destination", "repository", "full_name"]));
    let cross = !src.is_empty() && !dst.is_empty() && src != dst;
    Item {
        provider: Provider::Bitbucket,
        kind: "pr",
        number: num(v, "id"),
        title: s(v, &["title"]),
        author: first(&[s(v, &["author", "nickname"]), s(v, &["author", "display_name"])]),
        repo: dst,
        url: s(v, &["links", "html", "href"]),
        head: s(v, &["source", "branch", "name"]),
        base: s(v, &["destination", "branch", "name"]),
        draft: flag(v, "draft"),
        cross,
        head_url: if cross { format!("https://bitbucket.org/{src}.git") } else { String::new() },
        updated: s(v, &["updated_on"]),
    }
}

fn bbs_item(v: &Value) -> Item {
    let repo_of = |side: &str| format!("{}/{}", s(v, &[side, "repository", "project", "key"]), s(v, &[side, "repository", "slug"]));
    let (from, to) = (repo_of("fromRef"), repo_of("toRef"));
    let cross = from != to;
    let clone = v.pointer("/fromRef/repository/links/clone").and_then(Value::as_array).and_then(|a| a.iter().find(|l| s(l, &["name"]) == "http")).map(|l| s(l, &["href"])).unwrap_or_default();
    Item {
        provider: Provider::BitbucketServer,
        kind: "pr",
        number: num(v, "id"),
        title: s(v, &["title"]),
        author: first(&[s(v, &["author", "user", "displayName"]), s(v, &["author", "user", "name"])]),
        repo: to,
        url: v.pointer("/links/self/0/href").and_then(Value::as_str).unwrap_or("").to_string(),
        head: s(v, &["fromRef", "displayId"]),
        base: s(v, &["toRef", "displayId"]),
        draft: flag(v, "draft"),
        cross,
        head_url: if cross { clone } else { String::new() },
        updated: iso_from_millis(v.get("updatedDate").and_then(Value::as_i64).unwrap_or(0)),
    }
}

fn azure_item(v: &Value, host: &str) -> Item {
    let (project, repo) = (s(v, &["repository", "project", "name"]), s(v, &["repository", "name"]));
    let id = num(v, "pullRequestId");
    let fork = s(v, &["forkSource", "repository", "remoteUrl"]);
    let branch = |key: &str| s(v, &[key]).trim_start_matches("refs/heads/").to_string();
    Item {
        provider: Provider::Azure,
        kind: "pr",
        number: id,
        title: s(v, &["title"]),
        author: s(v, &["createdBy", "displayName"]),
        url: format!("https://{host}/{}/_git/{}/pullrequest/{id}", enc(&project), enc(&repo)),
        repo: format!("{project}/{repo}"),
        head: branch("sourceRefName"),
        base: branch("targetRefName"),
        draft: flag(v, "isDraft"),
        cross: !fork.is_empty(),
        head_url: fork,
        updated: s(v, &["creationDate"]),
    }
}

fn azure_work_item(v: &Value, host: &str) -> Item {
    let f = v.get("fields").cloned().unwrap_or(Value::Null);
    let project = s(&f, &["System.TeamProject"]);
    let id = num(v, "id");
    let author = f.get("System.CreatedBy").map(|a| a.get("displayName").and_then(Value::as_str).or_else(|| a.as_str()).unwrap_or("").to_string()).unwrap_or_default();
    Item {
        provider: Provider::Azure,
        kind: "issue",
        number: id,
        title: s(&f, &["System.Title"]),
        author,
        url: format!("https://{host}/{}/_workitems/edit/{id}", enc(&project)),
        repo: project,
        head: String::new(),
        base: String::new(),
        draft: false,
        cross: false,
        head_url: String::new(),
        updated: s(&f, &["System.ChangedDate"]),
    }
}

/// The list in a response: GitHub search `items`, Bitbucket `values`, Azure DevOps `value`, or the body itself.
fn items<T>(v: &Value, f: impl Fn(&Value) -> T) -> Vec<T> {
    let list = v.get("items").or_else(|| v.get("values")).or_else(|| v.get("value")).unwrap_or(v);
    list.as_array().map(|a| a.iter().map(f).collect()).unwrap_or_default()
}

// ---------------------------------------------------------------- commands

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Connection {
    pub provider: Provider,
    pub host: String,
    pub user: String,
    /// What is sent with the token, where the service needs it (the Bitbucket account email).
    pub login: String,
    pub connected: bool,
    /// Browser sign-in works without an OAuth app of the user's own (on github.com and gitlab.com only).
    pub built_in_app: bool,
}

/// What is connected for the active profile. Reads Credential Manager only; no network.
#[tauri::command]
pub fn integrations_status(app: AppHandle) -> Vec<Connection> {
    let state = st(&app);
    let s = state.settings.read().unwrap();
    let p = s.profile();
    hosting::ALL
        .into_iter()
        .map(|provider| {
            let host = p.integrations.host(provider).to_string();
            Connection {
                provider,
                connected: read_token(&p.id, provider, &host).is_some(),
                user: p.integrations.user(provider).to_string(),
                login: p.integrations.login(provider).to_string(),
                built_in_app: !built_in_client_id(provider, if provider == Provider::Github { GITHUB_COM } else { &host }).is_empty(),
                host,
            }
        })
        .collect()
}

const GITHUB_COM: &str = "github.com";

/// The server in lower case with its context path as given, and `dev.azure.com/org` for both forms of an
/// Azure DevOps organization address.
fn normalise_host(provider: Provider, host: &str) -> String {
    let h = host.trim();
    let h = ["https://", "http://"].into_iter().find_map(|scheme| h.get(..scheme.len()).filter(|s| s.eq_ignore_ascii_case(scheme)).map(|_| &h[scheme.len()..])).unwrap_or(h);
    let h = hosting::server_key(h);
    match provider {
        Provider::Bitbucket => "bitbucket.org".into(),
        Provider::Gitlab => GITLAB_COM.into(),
        Provider::Azure if h.ends_with(".visualstudio.com") && !h.contains('/') => format!("dev.azure.com/{}", h.trim_end_matches(".visualstudio.com")),
        _ => h,
    }
}

/// The connection's host, normalised, or why it cannot be one.
fn usable_host(provider: Provider, host: &str) -> ApiResult<String> {
    let host = normalise_host(provider, host);
    if host.is_empty() {
        return Err(ApiError::msg("give the server"));
    }
    if host.contains("://") || host.contains(char::is_whitespace) {
        return Err(ApiError::msg("give the server as host or host/path, such as git.example.com/gitlab"));
    }
    if provider == Provider::GitlabSelfManaged && host.split('/').next() == Some(GITLAB_COM) {
        return Err(ApiError::msg("gitlab.com is the GitLab connection; give your own GitLab server here"));
    }
    if provider == Provider::Azure && !host.contains('/') {
        return Err(ApiError::msg("give the organization too, as dev.azure.com/your-organization"));
    }
    Ok(host)
}

/// Who the token belongs to (one request).
fn whoami(c: &Conn) -> ApiResult<String> {
    let refused = || ApiError::msg(format!("{}: the token was refused", c.provider.name()));
    Ok(match c.provider {
        Provider::Github => s(&get(c, "/user")?, &["login"]),
        Provider::Gitlab | Provider::GitlabSelfManaged => s(&get(c, "/user")?, &["username"]),
        Provider::Bitbucket => {
            let me = get(c, "/user")?;
            first(&[s(&me, &["username"]), s(&me, &["nickname"]), s(&me, &["display_name"])])
        }
        Provider::BitbucketServer => send(c, "/application-properties", None)?.1,
        Provider::Azure => {
            let me = get(c, "/_apis/connectionData")?;
            let user = s(&me, &["authenticatedUser", "providerDisplayName"]);
            if me.pointer("/authenticatedUser/id").is_none() || user.eq_ignore_ascii_case("anonymous") {
                return Err(refused());
            }
            user
        }
    })
}

/// Connects with a pasted token.
#[tauri::command]
pub async fn integration_connect(app: AppHandle, provider: Provider, host: String, token: String, login: Option<String>) -> ApiResult<Connection> {
    connect(app, provider, host, token, login, None, false).await
}

/// Whether git over HTTPS signs in with a connection made just now, or None to keep the user's choice.
/// A GitLab sign-in in the browser asks for write_repository; a pasted GitLab token may be read_api,
/// which cannot do git. The tokens Bitbucket, Bitbucket Data Center and Azure DevOps need to list
/// repositories and pull requests read repositories over git too, so a new connection of theirs signs
/// git in and a replaced token keeps the switch as it was.
fn git_auth_on_connect(provider: Provider, browser: bool, was_connected: bool) -> Option<bool> {
    match provider {
        Provider::Github => None,
        Provider::Gitlab | Provider::GitlabSelfManaged => Some(browser),
        Provider::Bitbucket | Provider::BitbucketServer | Provider::Azure => (!was_connected).then_some(true),
    }
}

/// Checks the token against the service (one request), then keeps it, and how to renew it, in
/// Credential Manager. `browser` is a sign-in on the service's page rather than a pasted token.
async fn connect(app: AppHandle, provider: Provider, host: String, token: String, login: Option<String>, renewal: Option<Renewal>, browser: bool) -> ApiResult<Connection> {
    let host = usable_host(provider, &host)?;
    let token = token.trim().to_string();
    let login = if provider == Provider::Bitbucket { login.unwrap_or_default().trim().to_string() } else { String::new() };
    if token.is_empty() {
        return Err(ApiError::msg("give the server and a token"));
    }
    let c = Conn { provider, host: host.clone(), token: token.clone(), login: login.clone() };
    let user = blocking(move || whoami(&c)).await?;
    let profile = st(&app).settings.read().unwrap().profile().id.clone();
    let (p, h) = (profile.clone(), host.clone());
    let was_connected = blocking(move || {
        let _turn = renewal_turn();
        let was = read_token(&p, provider, &h).is_some();
        store_token(&p, provider, &h, &token, renewal.as_ref())?;
        Ok(was)
    })
    .await?;
    let git = git_auth_on_connect(provider, browser, was_connected);
    let (h, u, l) = (host.clone(), user.clone(), login.clone());
    crate::commands::commit_settings(&app, move |s| {
        let i = &mut s.profile_mut().integrations;
        i.set(provider, h, u);
        if provider == Provider::Bitbucket {
            i.bitbucket_login = l;
        }
        if let Some(on) = git {
            i.set_git_auth(provider, on);
        }
        Ok(())
    })?;
    let built_in_app = !built_in_client_id(provider, &host).is_empty();
    Ok(Connection { provider, host, user, login, connected: true, built_in_app })
}

// ---------------------------------------------------------------- short-lived OAuth tokens

/// The connections that sign in through the browser, may hold a token that runs out, and can sign git in.
const BROWSER_SIGN_IN: [Provider; 3] = [Provider::Github, Provider::Gitlab, Provider::GitlabSelfManaged];

/// How to renew a short-lived OAuth token. GitHub OAuth apps registered since August 2026 hand out
/// tokens that last eight hours, GitLab's last two; each refresh token works once and comes back new.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Renewal {
    client_id: String,
    refresh_token: String,
    /// When the token runs out, in seconds since 1970.
    expires_at: u64,
}

/// The service's documented lifetime of a short-lived token, should an answer leave it out.
fn lifetime(provider: Provider) -> u64 {
    if provider.is_gitlab() {
        2 * 3600
    } else {
        8 * 3600
    }
}

/// Renewed this long before it runs out, so a long fetch never outlives its token.
const RENEW_EARLY_SECS: u64 = 600;

fn now_secs() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Where the service hands out tokens, for a sign-in and a renewal.
fn token_url(provider: Provider, host: &str) -> String {
    if provider.is_gitlab() {
        format!("https://{host}/oauth/token")
    } else {
        format!("https://{host}/login/oauth/access_token")
    }
}

fn renewal_entry(profile: &str, provider: Provider, host: &str) -> ApiResult<keyring::Entry> {
    entry(&format!("{}/refresh", account(profile, provider, host)))
}

fn read_renewal(profile: &str, provider: Provider, host: &str) -> Option<Renewal> {
    serde_json::from_str(&renewal_entry(profile, provider, host).ok()?.get_password().ok()?).ok()
}

fn forget_renewal(profile: &str, provider: Provider, host: &str) {
    if let Ok(e) = renewal_entry(profile, provider, host) {
        let _ = e.delete_credential();
    }
}

/// Keeps the token, and how to renew it; a token without a renewal drops an older one.
fn store_token(profile: &str, provider: Provider, host: &str, token: &str, renewal: Option<&Renewal>) -> ApiResult<()> {
    let fail = |e: keyring::Error| ApiError::msg(format!("{STORE}: {e}"));
    token_entry(profile, provider, host)?.set_password(token).map_err(fail)?;
    if !BROWSER_SIGN_IN.contains(&provider) {
        return Ok(());
    }
    match renewal {
        Some(r) => {
            let json = serde_json::to_string(r).map_err(|e| ApiError::msg(e.to_string()))?;
            renewal_entry(profile, provider, host)?.set_password(&json).map_err(fail)?;
        }
        None => forget_renewal(profile, provider, host),
    }
    Ok(())
}

/// The token in the service's answer to a sign-in or a renewal, and how to renew it when it is short-lived.
fn grant(v: &Value, client_id: &str, now: u64, lifetime: u64) -> Option<(String, Option<Renewal>)> {
    let token = v.get("access_token").and_then(Value::as_str).filter(|t| !t.is_empty())?;
    let renewal = v.get("refresh_token").and_then(Value::as_str).filter(|t| !t.is_empty()).map(|refresh| Renewal {
        client_id: client_id.to_string(),
        refresh_token: refresh.to_string(),
        expires_at: now + v.get("expires_in").and_then(Value::as_u64).unwrap_or(lifetime),
    });
    Some((token.to_string(), renewal))
}

fn due(r: &Renewal, now: u64) -> bool {
    r.expires_at <= now + RENEW_EARLY_SECS
}

/// Where the renewal lock lives: a folder of the user's own. On Linux the shared /tmp may hold another
/// account's lock file, which this user cannot open.
fn lock_dir_of(runtime: Option<std::path::PathBuf>, cache: Option<std::path::PathBuf>, home: Option<std::path::PathBuf>) -> Option<std::path::PathBuf> {
    let own = |p: Option<std::path::PathBuf>| p.filter(|p| p.is_absolute());
    own(runtime).or_else(|| own(cache).map(|c| c.join(SERVICE))).or_else(|| own(home).map(|h| h.join(".cache").join(SERVICE)))
}

fn lock_dir() -> std::path::PathBuf {
    if cfg!(all(unix, not(target_os = "macos"))) {
        let var = |name: &str| std::env::var_os(name).map(std::path::PathBuf::from);
        if let Some(dir) = lock_dir_of(var("XDG_RUNTIME_DIR"), var("XDG_CACHE_HOME"), var("HOME")) {
            let _ = std::fs::create_dir_all(&dir);
            return dir;
        }
    }
    std::env::temp_dir()
}

/// The app and git's helper processes renew one at a time, since a refresh token works only once.
fn renewal_turn() -> Option<std::fs::File> {
    let path = lock_dir().join(format!("{}-renew.lock", service()));
    let f = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(path).ok()?;
    f.lock().ok()?;
    Some(f)
}

/// The form that swaps a refresh token for a new token. A public client sends no secret.
fn renewal_form(r: &Renewal) -> [(&'static str, &str); 3] {
    [("client_id", &r.client_id), ("grant_type", "refresh_token"), ("refresh_token", &r.refresh_token)]
}

/// Swaps the refresh token for a new token. None when that cannot happen now; a refresh token the
/// service turns down is dropped, and the user signs in again.
fn renew(profile: &str, provider: Provider, host: &str) -> Option<String> {
    // Unlocked, another process could spend the same refresh token and drop the renewal this one stores.
    let _turn = renewal_turn()?;
    let r = read_renewal(profile, provider, host)?;
    if !due(&r, now_secs()) {
        // Renewed by another process while this one waited.
        return read_token(profile, provider, host);
    }
    let (status, v) = form_answer(provider, &token_url(provider, host), &renewal_form(&r)).ok()?;
    if let Some((token, renewal)) = grant(&v, &r.client_id, now_secs(), lifetime(provider)) {
        let _ = store_token(profile, provider, host, &token, renewal.as_ref());
        return Some(token);
    }
    if refused(status, &v) {
        forget_renewal(profile, provider, host);
    }
    None
}

/// The service turned the renewal down for good; an outage, a rate limit or a captive portal is no answer.
fn refused(status: u16, v: &Value) -> bool {
    status != 429 && v.get("error").is_some_and(|e| !e.is_null())
}

/// The connection's token, renewed first when it is a short-lived OAuth token that runs out soon (the
/// only time this goes to the network).
pub(crate) fn current_token(profile: &str, provider: Provider, host: &str) -> Option<String> {
    let token = read_token(profile, provider, host)?;
    if BROWSER_SIGN_IN.contains(&provider) && read_renewal(profile, provider, host).is_some_and(|r| due(&r, now_secs())) {
        // Re-read: a disconnect may have removed the token while this waited for its turn.
        return renew(profile, provider, host).or_else(|| read_token(profile, provider, host));
    }
    Some(token)
}

// ---------------------------------------------------------------- git's login to the services

/// Started with this argument, GitBerserker.exe is git's credential helper instead of the app; see `git_credential`.
pub const GIT_CREDENTIAL_ARG: &str = "--git-credential";

/// The user name git sends with the token. GitHub reads only the token; GitLab wants oauth2 with an
/// OAuth token and takes any name with an access token.
fn git_user(provider: Provider) -> &'static str {
    if provider.is_gitlab() {
        "oauth2"
    } else {
        "x-access-token"
    }
}

/// The user name git sends with a token of a connection that signs in by pasted token only: an
/// access token of Bitbucket Cloud goes as x-token-auth and an API token as x-bitbucket-api-token-auth;
/// Bitbucket Data Center wants the token's own user; Azure DevOps reads only the token.
fn token_git_user(provider: Provider, i: &crate::settings::IntegrationsProfile) -> String {
    match provider {
        Provider::Bitbucket if !i.bitbucket_login.is_empty() => "x-bitbucket-api-token-auth".into(),
        Provider::BitbucketServer if !i.bitbucket_server_user.is_empty() => i.bitbucket_server_user.clone(),
        Provider::Bitbucket | Provider::BitbucketServer => "x-token-auth".into(),
        Provider::Azure => "pat".into(),
        _ => git_user(provider).into(),
    }
}

/// One word for `sh -c`, which runs credential helpers on Windows too.
fn sh_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

/// The `-c` pairs that make git ask GitBerserker.exe for its login to the connection's host. The empty
/// helper first clears whatever helpers the user's config names for that host (the Git for Windows
/// selector, say); other hosts keep theirs. The token stays in Credential Manager until git asks for it,
/// so hooks and other programs git starts never see it. `user` is the name sent with the token where it
/// is not the service's fixed one. `urls` are the addresses git looks the helper up by.
fn helper_config(exe: &str, provider: Provider, profile: &str, host: &str, user: Option<&str>, urls: &[String]) -> Vec<(String, String)> {
    let mut helper = format!("!{} {GIT_CREDENTIAL_ARG} {} {} {}", sh_quote(&exe.replace('\\', "/")), sh_quote(provider.word()), sh_quote(profile), sh_quote(host));
    if let Some(user) = user {
        helper = format!("{helper} {}", sh_quote(user));
    }
    urls.iter().flat_map(|url| {
        let key = format!("credential.{url}.helper");
        [(key.clone(), String::new()), (key, helper.clone())]
    })
    .collect()
}

/// `org.visualstudio.com`, the older address of the Azure DevOps organization `dev.azure.com/org`.
fn legacy_azure_host(host: &str) -> Option<String> {
    let (server, rest) = host.split_once('/')?;
    let org = rest.split('/').next().filter(|o| !o.is_empty())?;
    server.eq_ignore_ascii_case("dev.azure.com").then(|| format!("{}.visualstudio.com", org.to_ascii_lowercase()))
}

/// The addresses git looks the connection's helper up by: its server, and for an Azure DevOps
/// organization its org.visualstudio.com address too.
fn git_urls(host: &str) -> Vec<String> {
    let mut urls = vec![format!("https://{host}")];
    urls.extend(legacy_azure_host(host).map(|h| format!("https://{h}")));
    urls
}

/// The helper's address for one clone, spelled as the clone URL spells it, since git compares the path
/// of `credential.<url>` case and all. Falls back to the connection's own addresses.
fn clone_urls(host: &str, url: &str) -> Vec<String> {
    let spelled = git_urls(host).into_iter().find_map(|prefix| {
        let head = url.get(..prefix.len())?;
        let rest = &url[prefix.len()..];
        (head.eq_ignore_ascii_case(&prefix) && (rest.is_empty() || rest.starts_with('/'))).then(|| head.to_string())
    });
    spelled.map_or_else(|| git_urls(host), |u| vec![u])
}

/// The user name to hand the helper: none for the services whose name the helper knows.
fn helper_user(provider: Provider, i: &crate::settings::IntegrationsProfile) -> Option<String> {
    (!BROWSER_SIGN_IN.contains(&provider)).then(|| token_git_user(provider, i))
}

/// What a token needs for git over HTTPS, for the helper's message when the service refuses it.
fn git_scopes(provider: Provider) -> &'static str {
    match provider {
        Provider::Github => "the repo scope (read and write access to contents for a fine-grained token)",
        Provider::Gitlab | Provider::GitlabSelfManaged => "the read_repository and write_repository scopes (or api)",
        Provider::Bitbucket => "read and write access to repositories",
        Provider::BitbucketServer => "read and write permission on the repository",
        Provider::Azure => "the Code (read and write) scope",
    }
}

/// The program git starts as the credential helper. Inside an AppImage that is the image file, not the
/// program in the image's temporary mount.
fn helper_exe() -> Option<String> {
    let exe = match std::env::var_os("APPIMAGE").filter(|_| cfg!(target_os = "linux")) {
        Some(image) => std::path::PathBuf::from(image),
        None => std::env::current_exe().ok()?,
    };
    Some(exe.to_string_lossy().into_owned())
}

/// git's login over HTTPS from the active profile's connections that are on and connected.
pub(crate) fn git_auth(s: &crate::settings::Settings) -> Vec<(String, String)> {
    let p = s.profile();
    let i = &p.integrations;
    let on: Vec<(Provider, &str)> = hosting::ALL.into_iter().map(|pr| (pr, i.host(pr))).filter(|&(pr, host)| i.git_auth(pr) && read_token(&p.id, pr, host).is_some()).collect();
    if on.is_empty() {
        return Vec::new();
    }
    let Some(exe) = helper_exe() else { return Vec::new() };
    on.into_iter().flat_map(|(pr, host)| helper_config(&exe, pr, &p.id, host, helper_user(pr, i).as_deref(), &git_urls(host))).collect()
}

/// git's login to the active profile's connection to `provider`, for one clone of `url` from that
/// account. It works for every service and whether or not git's login is on for the connection, so the
/// clone never asks for a password.
pub(crate) fn clone_auth(app: &AppHandle, provider: Provider, url: &str) -> ApiResult<Vec<(String, String)>> {
    let (profile, host, user) = {
        let state = st(app);
        let s = state.settings.read().unwrap();
        let p = s.profile();
        let i = &p.integrations;
        (p.id.clone(), i.host(provider).to_string(), helper_user(provider, i))
    };
    if read_token(&profile, provider, &host).is_none() {
        return Err(ApiError::msg(format!("{} is not connected; sign in or add a token under {PREFERENCES}", provider.name())));
    }
    let exe = helper_exe().ok_or_else(|| ApiError::msg("could not find GitBerserker's own program for git to sign in with"))?;
    Ok(helper_config(&exe, provider, &profile, &host, user.as_deref(), &clone_urls(&host, url.trim())))
}

/// The helper's arguments: `<service> <profile> <host> [<user>] <operation>`, or, as GitBerserker 0.2 wrote
/// them for GitHub alone, `<profile> <host> <operation>`. Only the services that sign git in may leave out
/// the user.
fn helper_args(args: &[String]) -> Option<(Provider, &str, &str, String, &str)> {
    let (provider, profile, host, user, operation) = match args {
        [provider, profile, host, user, operation] => (Provider::from_word(provider)?, profile, host, Some(user.as_str()), operation),
        [provider, profile, host, operation] => (Provider::from_word(provider)?, profile, host, None, operation),
        [profile, host, operation] => (Provider::Github, profile, host, None, operation),
        _ => return None,
    };
    let user = match user.filter(|u| !u.is_empty()) {
        Some(u) => u.to_string(),
        None if BROWSER_SIGN_IN.contains(&provider) => git_user(provider).to_string(),
        None => return None,
    };
    Some((provider, profile.as_str(), host.as_str(), user, operation.as_str()))
}

/// The credential helper, as `GitBerserker.exe --git-credential <service> <profile> <host> [<user>] <operation>`:
/// answers `get` for that host over HTTPS with the connection's token, renewed first when it runs out
/// soon. `store` is ignored. `erase` (the service refused the token) keeps it, since it belongs to the
/// connection, and adds what to do to git's error.
pub fn git_credential(args: &[String]) -> i32 {
    let Some((provider, profile, host, user, operation)) = helper_args(args) else { return 1 };
    let mut request = String::new();
    let _ = std::io::Read::read_to_string(&mut std::io::stdin(), &mut request);
    if !asks_for(&request, host) {
        return 0;
    }
    match operation {
        "get" => {
            if let Some(token) = current_token(profile, provider, host) {
                println!("username={user}\npassword={token}");
            }
        }
        "erase" if field(&request, "username") == user => {
            let name = provider.name();
            eprintln!(
                "GitBerserker: {name} refused the token of the {name} connection. It may have run out, or lack {}; sign in again or give a new token under {PREFERENCES}, or turn off Use this connection for git over HTTPS there.",
                git_scopes(provider)
            );
        }
        _ => {}
    }
    0
}

fn field<'a>(request: &'a str, name: &str) -> &'a str {
    request.lines().find_map(|l| l.strip_prefix(name)?.strip_prefix('=')).unwrap_or("")
}

/// Whether git's credential request is for the connection's server over HTTPS. git names the host (and
/// port) only, never a context path; an Azure DevOps organization also answers on org.visualstudio.com.
fn asks_for(request: &str, host: &str) -> bool {
    let server = host.split('/').next().unwrap_or(host);
    let asked = field(request, "host");
    field(request, "protocol") == "https" && (asked.eq_ignore_ascii_case(server) || legacy_azure_host(host).is_some_and(|h| asked.eq_ignore_ascii_case(&h)))
}

// ---------------------------------------------------------------- sign-in in the browser

/// The built-in OAuth app for a connection; there are apps on github.com and gitlab.com only.
fn built_in_client_id(provider: Provider, host: &str) -> &'static str {
    match (provider, host) {
        (Provider::Github, GITHUB_COM) => BUILT_IN_GITHUB_CLIENT_ID,
        (Provider::Gitlab, _) => BUILT_IN_GITLAB_CLIENT_ID,
        _ => "",
    }
}

/// The user's own OAuth app when they gave one, else the built-in one.
fn pick_client_id(own: &str, built_in: &str) -> Option<String> {
    [own, built_in].into_iter().map(str::trim).find(|id| !id.is_empty()).map(str::to_string)
}

/// The device flow of GitHub and GitLab: the user confirms a short code on the service's own page; there
/// is no server of ours in between.
fn client_id(app: &AppHandle, provider: Provider, host: &str) -> ApiResult<String> {
    let own = st(app).settings.read().unwrap().profile().integrations.own_client_id(provider).to_string();
    pick_client_id(&own, built_in_client_id(provider, host))
        .ok_or_else(|| ApiError::msg(format!("there is no OAuth app to sign in to {host} with; give your own under Use my own OAuth app, or paste a token")))
}

/// GitHub's scopes for repositories, workflows and organizations; on GitLab api, and write_repository,
/// which an OAuth token needs for git over HTTPS.
fn scopes(provider: Provider) -> &'static str {
    if provider.is_gitlab() {
        "api write_repository"
    } else {
        "repo workflow read:org"
    }
}

fn device_code_url(provider: Provider, host: &str) -> String {
    if provider.is_gitlab() {
        format!("https://{host}/oauth/authorize_device")
    } else {
        format!("https://{host}/login/device/code")
    }
}

fn device_page(provider: Provider, host: &str) -> String {
    if provider.is_gitlab() {
        format!("https://{host}/oauth/device")
    } else {
        format!("https://{host}/login/device")
    }
}

const DEVICE_GRANT: &str = "urn:ietf:params:oauth:grant-type:device_code";

/// The OAuth endpoints answer forms with JSON when asked to. A refusal is an `error` field, sent with 200
/// (GitHub) or with an error status (GitLab, and GitHub for an unknown client id).
fn form_answer(provider: Provider, url: &str, fields: &[(&str, &str)]) -> ApiResult<(u16, Value)> {
    let mut resp = agent()
        .post(url)
        .header("User-Agent", "GitBerserker")
        .header("Accept", "application/json")
        .send_form(fields.iter().copied())
        .map_err(|e| ApiError::msg(format!("{}: {e}", provider.name())))?;
    let status = resp.status().as_u16();
    Ok((status, resp.body_mut().read_json().unwrap_or(Value::Null)))
}

fn device_error(provider: Provider, v: &Value) -> String {
    let name = provider.name();
    match s(v, &["error"]).as_str() {
        "device_flow_disabled" => "device flow is off for this OAuth app; tick Enable Device Flow in its settings on GitHub".into(),
        "invalid_client" if provider.is_gitlab() => "GitLab does not know that client id, or its application is confidential; untick Confidential in the application's settings".into(),
        "unauthorized_client" | "incorrect_client_credentials" | "invalid_client" => format!("{name} does not know that client id"),
        "invalid_scope" => format!("the OAuth app may not ask for {}; tick those scopes in its settings", scopes(provider)),
        "expired_token" => "the code expired; start again".into(),
        "access_denied" => format!("sign-in was cancelled on {name}"),
        other => first(&[s(v, &["error_description"]), other.to_string()]),
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceStart {
    pub device_code: String,
    pub user_code: String,
    pub verification_uri: String,
    pub interval: u64,
    pub expires_in: u64,
}

/// The code for the user to confirm, from the service's answer. The page opened carries the code where
/// the service offers that, and the code is shown either way.
fn start_answer(provider: Provider, host: &str, status: u16, v: &Value) -> ApiResult<DeviceStart> {
    let device_code = s(v, &["device_code"]);
    if device_code.is_empty() {
        let why = match (v.get("error"), status) {
            (Some(e), _) if !e.is_null() => device_error(provider, v),
            (_, 404) if provider.is_gitlab() => "this GitLab has no device sign-in (it needs GitLab 17.3 or later); paste a token instead".into(),
            _ => format!("HTTP {status} {}", detail(v)).trim_end().to_string(),
        };
        return Err(ApiError::msg(format!("{}: {why}", provider.name())));
    }
    Ok(DeviceStart {
        device_code,
        user_code: s(v, &["user_code"]),
        verification_uri: first(&[s(v, &["verification_uri_complete"]), s(v, &["verification_uri"]), device_page(provider, host)]),
        interval: num(v, "interval").max(5),
        expires_in: match num(v, "expires_in") {
            0 => 900,
            n => n,
        },
    })
}

/// Which services sign in through the browser, on a host they can do it on.
fn sign_in_host(provider: Provider, host: &str) -> ApiResult<String> {
    if !BROWSER_SIGN_IN.contains(&provider) {
        return Err(ApiError::msg(format!("{} has no browser sign-in; paste a token", provider.name())));
    }
    usable_host(provider, host)
}

/// Asks the service for a code for the user to confirm on its page.
#[tauri::command]
pub async fn device_sign_in_start(app: AppHandle, provider: Provider, host: String) -> ApiResult<DeviceStart> {
    let host = sign_in_host(provider, &host)?;
    let client_id = client_id(&app, provider, &host)?;
    blocking(move || {
        let (status, v) = form_answer(provider, &device_code_url(provider, &host), &[("client_id", &client_id), ("scope", scopes(provider))])?;
        start_answer(provider, &host, status, &v)
    })
    .await
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase", tag = "state")]
pub enum DevicePoll {
    /// Not confirmed yet; ask again after `interval` seconds.
    Waiting { interval: u64 },
    Done { connection: Connection },
    Failed { message: String },
}

/// The token once the user confirmed, else whether to ask again.
fn poll_answer(provider: Provider, status: u16, v: &Value, client_id: &str, interval: u64, now: u64) -> Result<(String, Option<Renewal>), DevicePoll> {
    if let Some(g) = grant(v, client_id, now, lifetime(provider)) {
        return Ok(g);
    }
    Err(match s(v, &["error"]).as_str() {
        "authorization_pending" => DevicePoll::Waiting { interval },
        "slow_down" => DevicePoll::Waiting { interval: num(v, "interval").max(interval + 5) },
        // An outage or a rate limit is no answer; the code's deadline still ends the wait.
        "" if status == 429 || status >= 500 => DevicePoll::Waiting { interval: interval + 5 },
        "" => DevicePoll::Failed { message: format!("HTTP {status} {}", detail(v)).trim_end().to_string() },
        _ => DevicePoll::Failed { message: device_error(provider, v) },
    })
}

/// One check whether the user confirmed the code; on success the token is stored like a pasted one.
#[tauri::command]
pub async fn device_sign_in_poll(app: AppHandle, provider: Provider, host: String, device_code: String, interval: u64) -> ApiResult<DevicePoll> {
    let host = sign_in_host(provider, &host)?;
    let client_id = client_id(&app, provider, &host)?;
    let (url, id) = (token_url(provider, &host), client_id.clone());
    let (status, v) = blocking(move || form_answer(provider, &url, &[("client_id", &id), ("device_code", &device_code), ("grant_type", DEVICE_GRANT)])).await?;
    match poll_answer(provider, status, &v, &client_id, interval, now_secs()) {
        Ok((token, renewal)) => Ok(DevicePoll::Done { connection: connect(app, provider, host, token, None, renewal, true).await? }),
        Err(not_yet) => Ok(not_yet),
    }
}

#[tauri::command]
pub async fn integration_disconnect(app: AppHandle, provider: Provider) -> ApiResult<()> {
    let (profile, host) = {
        let state = st(&app);
        let s = state.settings.read().unwrap();
        let p = s.profile();
        (p.id.clone(), p.integrations.host(provider).to_string())
    };
    blocking(move || {
        // A renewal in flight would otherwise write the token back after it is removed.
        let _turn = renewal_turn();
        if let Ok(e) = token_entry(&profile, provider, &host) {
            let _ = e.delete_credential();
        }
        if BROWSER_SIGN_IN.contains(&provider) {
            forget_renewal(&profile, provider, &host);
        }
        Ok(())
    })
    .await?;
    crate::commands::commit_settings(&app, move |s| {
        let host = s.profile().integrations.host(provider).to_string();
        s.profile_mut().integrations.set(provider, host, String::new());
        Ok(())
    })?;
    Ok(())
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RepoHosting {
    pub remote: String,
    #[serde(flatten)]
    pub repo: HostRepo,
    pub web: String,
    pub connected: bool,
}

fn hosting_of(app: &AppHandle, r: &Repo) -> ApiResult<Option<RepoHosting>> {
    let (extra, profile) = {
        let state = st(app);
        let s = state.settings.read().unwrap();
        let p = s.profile();
        (p.integrations.servers(), p.id.clone())
    };
    let remotes = berserker_core::refs::list_remotes(r)?;
    let mut ordered: Vec<_> = remotes.iter().filter(|x| x.name == "origin").chain(remotes.iter().filter(|x| x.name != "origin")).collect();
    ordered.dedup_by(|a, b| a.name == b.name);
    for remote in ordered {
        let Some(url) = remote.fetch_url.as_deref().or(remote.push_url.as_deref()) else { continue };
        if let Some(repo) = hosting::parse_remote(url, &extra) {
            let connected = read_token(&profile, repo.provider, &repo.host).is_some();
            return Ok(Some(RepoHosting { remote: remote.name.clone(), web: repo.web(), connected, repo }));
        }
    }
    Ok(None)
}

/// Which service the repository's remote is on (origin first). No network.
#[tauri::command]
pub async fn repo_hosting(app: AppHandle, repo: String) -> ApiResult<Option<RepoHosting>> {
    let r = st(&app).repo(&repo)?;
    let app2 = app.clone();
    blocking(move || hosting_of(&app2, &r)).await
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Link {
    Repo,
    Commit { sha: String },
    Branch { name: String },
    File { rev: String, path: String },
    NewPr { head: String, base: String },
}

/// A web address on the repository's service. No network.
#[tauri::command]
pub async fn hosting_link(app: AppHandle, repo: String, link: Link) -> ApiResult<String> {
    let r = st(&app).repo(&repo)?;
    let app2 = app.clone();
    let h = blocking(move || hosting_of(&app2, &r)).await?.ok_or_else(|| ApiError::msg(NOT_HOSTED))?.repo;
    Ok(match link {
        Link::Repo => h.web(),
        Link::Commit { sha } => h.commit_url(&sha),
        Link::Branch { name } => h.branch_url(&name),
        Link::File { rev, path } => h.file_url(&rev, &path),
        Link::NewPr { head, base } => h.new_pr_url(&head, &base),
    })
}

/// API paths of one repository on its service.
fn repo_path(h: &HostRepo) -> String {
    match h.provider {
        Provider::Github => format!("/repos/{}/{}", h.owner, h.name),
        Provider::Gitlab | Provider::GitlabSelfManaged => format!("/projects/{}", h.gitlab_id()),
        Provider::Bitbucket => format!("/repositories/{}/{}", h.owner, h.name),
        Provider::BitbucketServer => format!("/projects/{}/repos/{}", h.owner_enc(), h.name_enc()),
        Provider::Azure => format!("/{}/_apis/git/repositories/{}", h.owner_enc(), h.name_enc()),
    }
}

fn open_pull_requests(c: &Conn, h: &HostRepo) -> ApiResult<Vec<Item>> {
    let base = repo_path(h);
    Ok(match h.provider {
        Provider::Github => items(&get(c, &format!("{base}/pulls?state=open&per_page=50"))?, |v| github_item(v, "pr")),
        Provider::Gitlab | Provider::GitlabSelfManaged => items(&get(c, &format!("{base}/merge_requests?state=opened&per_page=50"))?, |v| gitlab_item(v, "pr", h.provider)),
        Provider::Bitbucket => items(&get(c, &format!("{base}/pullrequests?state=OPEN&pagelen=50"))?, bitbucket_item),
        Provider::BitbucketServer => items(&get(c, &format!("{base}/pull-requests?state=OPEN&limit=50"))?, bbs_item),
        Provider::Azure => items(&get(c, &format!("{base}/pullrequests?searchCriteria.status=active&$top=50&api-version=7.1"))?, |v| azure_item(v, &c.host)),
    })
}

/// Open pull requests of the repository on its service.
#[tauri::command]
pub async fn repo_pull_requests(app: AppHandle, repo: String) -> ApiResult<Vec<Item>> {
    let r = st(&app).repo(&repo)?;
    let h = hosting_of(&app, &r)?.ok_or_else(|| ApiError::msg(NOT_HOSTED))?;
    blocking(move || open_pull_requests(&connection(&app, h.repo.provider)?, &h.repo)).await
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Launchpad {
    pub mine: Vec<Item>,
    pub review: Vec<Item>,
    pub issues: Vec<Item>,
    /// Services that failed, with the reason; the others still fill the lists.
    pub errors: Vec<String>,
}

const AZURE_PROJECTS: usize = 25;

fn launchpad_of(c: &Conn, out: &mut Launchpad) -> ApiResult<()> {
    match c.provider {
        Provider::Github => {
            let q = |query: &str| format!("/search/issues?per_page=50&sort=updated&q={}", query.replace(' ', "+").replace(':', "%3A").replace('@', "%40"));
            out.mine.extend(items(&get(c, &q("is:open is:pr author:@me archived:false"))?, |v| github_item(v, "pr")));
            out.review.extend(items(&get(c, &q("is:open is:pr review-requested:@me archived:false"))?, |v| github_item(v, "pr")));
            out.issues.extend(items(&get(c, &q("is:open is:issue assignee:@me archived:false"))?, |v| github_item(v, "issue")));
        }
        Provider::Gitlab | Provider::GitlabSelfManaged => {
            let item = |kind| move |v: &Value| gitlab_item(v, kind, c.provider);
            out.mine.extend(items(&get(c, "/merge_requests?state=opened&scope=created_by_me&per_page=50")?, item("pr")));
            let review = get(c, "/merge_requests?state=opened&scope=all&reviewer_username=@me&per_page=50").or_else(|_| get(c, "/merge_requests?state=opened&scope=assigned_to_me&per_page=50"))?;
            out.review.extend(items(&review, item("pr")));
            out.issues.extend(items(&get(c, "/issues?state=opened&scope=assigned_to_me&per_page=50")?, item("issue")));
        }
        // Bitbucket Cloud lists a user's own pull requests across workspaces; it has no such list of reviews.
        Provider::Bitbucket => {
            let uuid = s(&get(c, "/user")?, &["uuid"]);
            out.mine.extend(items(&get(c, &format!("/pullrequests/{}?state=OPEN&pagelen=50", enc(&uuid)))?, bitbucket_item));
        }
        Provider::BitbucketServer => {
            out.mine.extend(items(&get(c, "/dashboard/pull-requests?state=OPEN&role=AUTHOR&limit=50")?, bbs_item));
            out.review.extend(items(&get(c, "/dashboard/pull-requests?state=OPEN&role=REVIEWER&limit=50")?, bbs_item));
        }
        Provider::Azure => {
            let me = get(c, "/_apis/connectionData")?;
            let id = s(&me, &["authenticatedUser", "id"]);
            let projects = get(c, &format!("/_apis/projects?$top={AZURE_PROJECTS}&api-version=7.1"))?;
            let names: Vec<String> = projects.get("value").and_then(Value::as_array).map(|a| a.iter().map(|p| s(p, &["name"])).filter(|n| !n.is_empty()).collect()).unwrap_or_default();
            for project in names {
                let base = format!("/{}/_apis/git/pullrequests?searchCriteria.status=active&$top=50&api-version=7.1", enc(&project));
                out.mine.extend(items(&get(c, &format!("{base}&searchCriteria.creatorId={id}"))?, |v| azure_item(v, &c.host)));
                out.review.extend(items(&get(c, &format!("{base}&searchCriteria.reviewerId={id}"))?, |v| azure_item(v, &c.host)));
            }
            let query = json!({ "query": "SELECT [System.Id] FROM WorkItems WHERE [System.AssignedTo] = @Me AND [System.State] NOT IN ('Closed', 'Done', 'Removed', 'Resolved', 'Completed') ORDER BY [System.ChangedDate] DESC" });
            let found = post(c, "/_apis/wit/wiql?$top=50&api-version=7.1", &query)?;
            let ids: Vec<String> = found.get("workItems").and_then(Value::as_array).map(|a| a.iter().filter_map(|w| w.get("id").and_then(Value::as_u64)).take(50).map(|n| n.to_string()).collect()).unwrap_or_default();
            if !ids.is_empty() {
                let fields = "System.Title,System.TeamProject,System.CreatedBy,System.ChangedDate";
                out.issues.extend(items(&get(c, &format!("/_apis/wit/workitems?ids={}&fields={fields}&api-version=7.1", ids.join(",")))?, |v| azure_work_item(v, &c.host)));
            }
        }
    }
    Ok(())
}

/// Your pull requests, those waiting for your review and issues assigned to you, on every connected service.
#[tauri::command]
pub async fn launchpad(app: AppHandle) -> ApiResult<Launchpad> {
    blocking(move || {
        let conns: Vec<Conn> = hosting::ALL.into_iter().filter_map(|p| connection(&app, p).ok()).collect();
        if conns.is_empty() {
            return Err(ApiError::msg(format!("connect a service under {PREFERENCES} first")));
        }
        let mut out = Launchpad::default();
        for c in &conns {
            if let Err(e) = launchpad_of(c, &mut out) {
                out.errors.push(e.message);
            }
        }
        for list in [&mut out.mine, &mut out.review, &mut out.issues] {
            list.sort_by(|a, b| b.updated.cmp(&a.updated));
            list.dedup_by(|a, b| a.provider == b.provider && a.repo == b.repo && a.number == b.number && a.kind == b.kind);
        }
        Ok(out)
    })
    .await
}

fn create_pull_request(c: &Conn, h: &HostRepo, title: &str, body: &str, head: &str, base: &str, draft: bool) -> ApiResult<Item> {
    let path = repo_path(h);
    Ok(match h.provider {
        Provider::Github => github_item(&post(c, &format!("{path}/pulls"), &json!({ "title": title, "body": body, "head": head, "base": base, "draft": draft }))?, "pr"),
        Provider::Gitlab | Provider::GitlabSelfManaged => {
            let title = if draft { format!("Draft: {title}") } else { title.to_string() };
            gitlab_item(&post(c, &format!("{path}/merge_requests"), &json!({ "title": title, "description": body, "source_branch": head, "target_branch": base }))?, "pr", h.provider)
        }
        Provider::Bitbucket => {
            let payload = json!({ "title": title, "description": body, "draft": draft, "source": { "branch": { "name": head } }, "destination": { "branch": { "name": base } } });
            bitbucket_item(&post(c, &format!("{path}/pullrequests"), &payload)?)
        }
        Provider::BitbucketServer => {
            let repository = json!({ "slug": h.name, "project": { "key": h.owner } });
            let payload = json!({ "title": title, "description": body, "draft": draft,
                "fromRef": { "id": format!("refs/heads/{head}"), "repository": repository.clone() },
                "toRef": { "id": format!("refs/heads/{base}"), "repository": repository } });
            bbs_item(&post(c, &format!("{path}/pull-requests"), &payload)?)
        }
        Provider::Azure => {
            let payload = json!({ "title": title, "description": body, "isDraft": draft, "sourceRefName": format!("refs/heads/{head}"), "targetRefName": format!("refs/heads/{base}") });
            azure_item(&post(c, &format!("{path}/pullrequests?api-version=7.1"), &payload)?, &c.host)
        }
    })
}

/// Opens a pull request for `head` into `base` and returns it.
#[tauri::command]
pub async fn pull_request_create(app: AppHandle, repo: String, title: String, body: String, head: String, base: String, draft: bool) -> ApiResult<Item> {
    if title.trim().is_empty() {
        return Err(ApiError::msg("give the pull request a title"));
    }
    let r = st(&app).repo(&repo)?;
    let h = hosting_of(&app, &r)?.ok_or_else(|| ApiError::msg(NOT_HOSTED))?;
    blocking(move || create_pull_request(&connection(&app, h.repo.provider)?, &h.repo, title.trim(), &body, &head, &base, draft)).await
}

/// A fork to fetch from must be a plain https or ssh address, never an option or another transport.
fn fetchable(url: &str) -> bool {
    (url.starts_with("https://") || url.starts_with("ssh://") || url.starts_with("git@")) && !url.contains(char::is_whitespace)
}

/// Fetches a pull request's head into the local branch `pr/<number>`: from the service's pull request
/// ref where there is one, otherwise the head branch from the fork (or the remote).
#[tauri::command]
pub async fn pull_request_fetch(app: AppHandle, repo: String, number: u64, head: Option<String>, head_url: Option<String>) -> ApiResult<String> {
    let r = st(&app).repo(&repo)?;
    let h = hosting_of(&app, &r)?.ok_or_else(|| ApiError::msg(NOT_HOSTED))?;
    blocking(move || {
        let branch = format!("pr/{number}");
        let (source, refspec) = match h.repo.pr_ref(number) {
            Some(pr) => (h.remote.clone(), format!("+{pr}:refs/heads/{branch}")),
            None => {
                let head = head.filter(|x| !x.trim().is_empty()).ok_or_else(|| ApiError::msg("the pull request's branch is not known"))?;
                let source = match head_url.filter(|u| !u.is_empty()) {
                    Some(u) if fetchable(&u) => u,
                    Some(_) => return Err(ApiError::msg("the fork's address is not one git may fetch from")),
                    None => h.remote.clone(),
                };
                (source, format!("+refs/heads/{head}:refs/heads/{branch}"))
            }
        };
        r.cmd().args(["fetch", "--no-tags", "--end-of-options", &source, &refspec]).run()?;
        Ok(branch)
    })
    .await
}

// ---------------------------------------------------------------- an account's repositories, to clone

/// At most this many repositories are listed for one account.
const ACCOUNT_REPOS_CAP: usize = 1000;
const PAGE: usize = 100;

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AccountRepo {
    /// The owner, the GitLab namespace path, the Bitbucket workspace, the Data Center project key or the
    /// Azure DevOps project.
    pub owner: String,
    /// The name in the repository's address, and the folder a clone goes into.
    pub name: String,
    pub description: String,
    /// Over HTTPS, without a user name in it.
    pub clone_url: String,
    pub private: bool,
    pub fork: bool,
    pub updated: String,
}

/// `https://user@host/path` without the `user@`, which some services put in their clone addresses.
fn without_user(url: &str) -> String {
    let Some((scheme, rest)) = url.split_once("://") else { return url.to_string() };
    let (authority, path) = rest.split_once('/').map_or((rest, None), |(a, p)| (a, Some(p)));
    let host = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
    match path {
        Some(p) => format!("{scheme}://{host}/{p}"),
        None => format!("{scheme}://{host}"),
    }
}

fn present(v: &Value, key: &str) -> bool {
    v.get(key).is_some_and(|x| !x.is_null())
}

/// The clone address named `name` in a Bitbucket answer's `links.clone`.
fn clone_link(v: &Value, name: &str) -> String {
    v.pointer("/links/clone").and_then(Value::as_array).and_then(|a| a.iter().find(|l| s(l, &["name"]) == name)).map(|l| without_user(&s(l, &["href"]))).unwrap_or_default()
}

fn github_repo(v: &Value) -> AccountRepo {
    AccountRepo {
        owner: s(v, &["owner", "login"]),
        name: s(v, &["name"]),
        description: s(v, &["description"]),
        clone_url: s(v, &["clone_url"]),
        private: flag(v, "private"),
        fork: flag(v, "fork"),
        updated: s(v, &["updated_at"]),
    }
}

fn gitlab_repo(v: &Value) -> AccountRepo {
    let full = s(v, &["path_with_namespace"]);
    let namespace = full.rsplit_once('/').map(|(o, _)| o.to_string()).unwrap_or_default();
    AccountRepo {
        owner: first(&[s(v, &["namespace", "full_path"]), namespace]),
        name: s(v, &["path"]),
        description: s(v, &["description"]),
        clone_url: s(v, &["http_url_to_repo"]),
        private: matches!(s(v, &["visibility"]).as_str(), "private" | "internal"),
        fork: present(v, "forked_from_project"),
        updated: s(v, &["last_activity_at"]),
    }
}

fn bitbucket_repo(v: &Value) -> AccountRepo {
    let full = s(v, &["full_name"]);
    let (owner, slug) = full.split_once('/').unwrap_or(("", &full));
    AccountRepo {
        owner: first(&[s(v, &["workspace", "slug"]), owner.to_string()]),
        name: first(&[s(v, &["slug"]), slug.to_string()]),
        description: s(v, &["description"]),
        clone_url: clone_link(v, "https"),
        private: flag(v, "is_private"),
        fork: present(v, "parent"),
        updated: s(v, &["updated_on"]),
    }
}

fn bbs_repo(v: &Value) -> AccountRepo {
    AccountRepo {
        owner: s(v, &["project", "key"]),
        name: s(v, &["slug"]),
        description: s(v, &["description"]),
        clone_url: clone_link(v, "http"),
        private: !flag(v, "public"),
        fork: present(v, "origin"),
        updated: String::new(),
    }
}

fn azure_repo(v: &Value) -> AccountRepo {
    AccountRepo {
        owner: s(v, &["project", "name"]),
        name: s(v, &["name"]),
        description: String::new(),
        clone_url: without_user(&s(v, &["remoteUrl"])),
        private: s(v, &["project", "visibility"]) != "public",
        fork: flag(v, "isFork"),
        updated: s(v, &["project", "lastUpdateTime"]),
    }
}

/// Pages of a list the service numbers from 1, until one comes back short.
fn numbered_pages(c: &Conn, path: &str, out: &mut Vec<AccountRepo>, f: impl Fn(&Value) -> AccountRepo) -> ApiResult<()> {
    for page in 1.. {
        let list = items(&get(c, &format!("{path}&per_page={PAGE}&page={page}"))?, &f);
        let more = list.len() == PAGE;
        out.extend(list);
        if !more || out.len() >= ACCOUNT_REPOS_CAP {
            break;
        }
    }
    Ok(())
}

/// The path of the next page Bitbucket Cloud links to, when it is on the same API.
fn bitbucket_next(c: &Conn, page: &Value) -> Option<String> {
    s(page, &["next"]).strip_prefix(&c.provider.api_root(&c.host)).map(str::to_string)
}

/// Not simple=true: that answer leaves out visibility and forked_from_project.
const GITLAB_PROJECTS: &str = "/projects?membership=true&order_by=last_activity_at";

fn account_repos_of(c: &Conn) -> ApiResult<Vec<AccountRepo>> {
    let mut out = Vec::new();
    match c.provider {
        Provider::Github => numbered_pages(c, "/user/repos?affiliation=owner,collaborator,organization_member&sort=updated", &mut out, github_repo)?,
        Provider::Gitlab | Provider::GitlabSelfManaged => numbered_pages(c, GITLAB_PROJECTS, &mut out, gitlab_repo)?,
        Provider::Bitbucket => {
            let mut next = Some(format!("/repositories?role=member&sort=-updated_on&pagelen={PAGE}"));
            while let Some(path) = next.take() {
                let page = get(c, &path)?;
                out.extend(items(&page, bitbucket_repo));
                if out.len() < ACCOUNT_REPOS_CAP {
                    next = bitbucket_next(c, &page);
                }
            }
        }
        Provider::BitbucketServer => {
            let mut start = 0;
            loop {
                let page = get(c, &format!("/repos?permission=REPO_READ&limit={PAGE}&start={start}"))?;
                out.extend(items(&page, bbs_repo));
                let next = num(&page, "nextPageStart");
                if flag(&page, "isLastPage") || next <= start || out.len() >= ACCOUNT_REPOS_CAP {
                    break;
                }
                start = next;
            }
        }
        // One answer holds the organization's repositories across all its projects.
        Provider::Azure => {
            let page = get(c, "/_apis/git/repositories?api-version=7.1")?;
            let live = page.get("value").and_then(Value::as_array).map(|a| a.iter().filter(|r| !flag(r, "isDisabled")).cloned().collect()).unwrap_or_default();
            out.extend(items(&Value::Array(live), azure_repo));
        }
    }
    out.retain(|r| !r.clone_url.is_empty());
    out.truncate(ACCOUNT_REPOS_CAP);
    Ok(out)
}

/// The repositories the active profile's account on `provider` can clone, the most recently active first
/// where the service sorts them.
#[tauri::command]
pub async fn account_repos(app: AppHandle, provider: Provider) -> ApiResult<Vec<AccountRepo>> {
    let app2 = app.clone();
    let repos = blocking(move || account_repos_of(&connection(&app2, provider)?)).await?;
    let host = st(&app).settings.read().unwrap().profile().integrations.host(provider).to_string();
    if let Some(spelled) = spelled_host(&host, repos.iter().map(|r| r.clone_url.as_str())) {
        let _ = crate::commands::commit_settings(&app, move |s| {
            let i = &mut s.profile_mut().integrations;
            let user = i.user(provider).to_string();
            i.set(provider, spelled, user);
            Ok(())
        });
    }
    Ok(repos)
}

/// The connection's server as the service spells it in its clone addresses, where that differs from
/// the connection only in the case of the context path or organization. git's login for fetch and push
/// is looked up by that path, case and all; the token's name is in lower case either way.
fn spelled_host<'a>(host: &str, urls: impl IntoIterator<Item = &'a str>) -> Option<String> {
    if !host.contains('/') {
        return None;
    }
    let prefix = format!("https://{host}");
    urls.into_iter().find_map(|u| {
        let head = u.get(..prefix.len()).filter(|h| h.eq_ignore_ascii_case(&prefix) && u[prefix.len()..].starts_with('/'))?;
        Some(hosting::server_key(&head["https://".len()..])).filter(|spelled| spelled != host)
    })
}

/// Opens an http(s) address in the default browser.
#[tauri::command]
pub fn open_url(url: String) -> ApiResult<()> {
    if !(url.starts_with("https://") || url.starts_with("http://")) || url.contains(['"', '\n', '\r']) {
        return Err(ApiError::msg("only web addresses can be opened"));
    }
    crate::tools::open_web_address(&url).map_err(ApiError::msg)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn github_and_gitlab_items() {
        let gh = json!({ "number": 7, "title": "Add saga", "user": { "login": "rune" }, "html_url": "https://github.com/rune/saga/pull/7", "repository_url": "https://api.github.com/repos/rune/saga", "draft": true, "updated_at": "2026-10-15T10:00:00Z" });
        let i = github_item(&gh, "pr");
        assert_eq!((i.number, i.repo.as_str(), i.author.as_str(), i.draft), (7, "rune/saga", "rune", true));
        let pulls = json!({ "number": 3, "title": "x", "user": { "login": "a" }, "html_url": "u", "head": { "ref": "feature/x" }, "base": { "ref": "main", "repo": { "full_name": "rune/saga" } } });
        let p = github_item(&pulls, "pr");
        assert_eq!((p.head.as_str(), p.base.as_str(), p.repo.as_str(), p.cross), ("feature/x", "main", "rune/saga", true), "a deleted fork has no head repo");
        let same = json!({ "number": 5, "head": { "ref": "x", "repo": { "full_name": "rune/saga" } }, "base": { "ref": "main", "repo": { "full_name": "rune/saga" } } });
        assert!(!github_item(&same, "pr").cross);
        assert!(!github_item(&gh, "pr").cross, "search results carry no head");
        let gl = json!({ "iid": 4, "title": "Fix", "author": { "username": "ann" }, "web_url": "https://gitlab.com/g/p/-/merge_requests/4", "references": { "full": "g/sub/p!4" }, "source_branch": "fix", "target_branch": "main", "draft": false, "updated_at": "2026-10-14T00:00:00Z" });
        let m = gitlab_item(&gl, "pr", Provider::Gitlab);
        assert_eq!((m.number, m.repo.as_str(), m.head.as_str(), m.cross), (4, "g/sub/p", "fix", false));
        assert!(gitlab_item(&json!({ "source_project_id": 1, "target_project_id": 2 }), "pr", Provider::Gitlab).cross);
        assert_eq!(gitlab_item(&gl, "issue", Provider::GitlabSelfManaged).provider, Provider::GitlabSelfManaged);
        assert_eq!(items(&json!({ "items": [gh] }), |v| github_item(v, "pr")).len(), 1);
        assert!(items(&json!({ "nope": 1 }), |v| github_item(v, "pr")).is_empty());
    }

    #[test]
    fn bitbucket_and_azure_items() {
        let bb = json!({ "values": [{ "id": 12, "title": "Longer oars", "draft": true, "author": { "display_name": "Ann Skald", "nickname": "ann" },
            "source": { "branch": { "name": "feature/oars" }, "repository": { "full_name": "ann/saga" } },
            "destination": { "branch": { "name": "main" }, "repository": { "full_name": "vikings/saga" } },
            "links": { "html": { "href": "https://bitbucket.org/vikings/saga/pull-requests/12" } }, "updated_on": "2026-10-15T09:00:00.000000+00:00" }] });
        let b = &items(&bb, bitbucket_item)[0];
        assert_eq!((b.number, b.repo.as_str(), b.author.as_str(), b.head.as_str(), b.cross, b.draft), (12, "vikings/saga", "ann", "feature/oars", true, true));
        assert_eq!(b.head_url, "https://bitbucket.org/ann/saga.git");

        let dc = json!({ "values": [{ "id": 7, "title": "Shields", "updatedDate": 1_760_500_000_000_i64,
            "author": { "user": { "name": "rune", "displayName": "Rune Dev" } },
            "fromRef": { "displayId": "feature/shields", "repository": { "slug": "longship", "project": { "key": "SAGA" } } },
            "toRef": { "displayId": "main", "repository": { "slug": "longship", "project": { "key": "SAGA" } } },
            "links": { "self": [{ "href": "https://git.corp/projects/SAGA/repos/longship/pull-requests/7" }] } }] });
        let d = &items(&dc, bbs_item)[0];
        assert_eq!((d.repo.as_str(), d.author.as_str(), d.head.as_str(), d.cross, d.updated.as_str()), ("SAGA/longship", "Rune Dev", "feature/shields", false, "2025-10-15T03:46:40Z"));
        assert_eq!(d.url, "https://git.corp/projects/SAGA/repos/longship/pull-requests/7");

        let az = json!({ "value": [{ "pullRequestId": 31, "title": "Runes", "isDraft": false, "createdBy": { "displayName": "Ann Skald" },
            "sourceRefName": "refs/heads/feature/runes", "targetRefName": "refs/heads/main", "creationDate": "2026-10-14T08:00:00Z",
            "repository": { "name": "longship", "project": { "name": "Saga Project" } } }] });
        let a = &items(&az, |v| azure_item(v, "dev.azure.com/vikings"))[0];
        assert_eq!((a.repo.as_str(), a.head.as_str(), a.base.as_str(), a.cross), ("Saga Project/longship", "feature/runes", "main", false));
        assert_eq!(a.url, "https://dev.azure.com/vikings/Saga%20Project/_git/longship/pullrequest/31");
        let wi = json!({ "id": 5, "fields": { "System.Title": "Mend the sail", "System.TeamProject": "Saga Project", "System.CreatedBy": { "displayName": "Rune Dev" }, "System.ChangedDate": "2026-10-13T00:00:00Z" } });
        let w = azure_work_item(&wi, "dev.azure.com/vikings");
        assert_eq!((w.kind, w.title.as_str(), w.author.as_str()), ("issue", "Mend the sail", "Rune Dev"));
        assert_eq!(w.url, "https://dev.azure.com/vikings/Saga%20Project/_workitems/edit/5");
    }

    #[test]
    fn errors_say_what_happened() {
        assert!(check(Provider::Github, 401, Value::Null).unwrap_err().message.contains("refused"));
        assert!(check(Provider::Gitlab, 422, json!({ "message": "branch exists" })).unwrap_err().message.contains("branch exists"));
        assert!(check(Provider::Bitbucket, 400, json!({ "type": "error", "error": { "message": "source branch not found" } })).unwrap_err().message.contains("source branch not found"));
        assert!(check(Provider::BitbucketServer, 409, json!({ "errors": [{ "message": "Only one pull request may be open" }] })).unwrap_err().message.contains("Only one"));
        assert!(check(Provider::Azure, 203, Value::Null).unwrap_err().message.contains("refused"), "a sign-in page is a refusal");
        assert!(check(Provider::Github, 200, json!({})).is_ok());
        assert!(open_url("file:///C:/x".into()).is_err());
    }

    #[test]
    fn git_asks_the_app_for_its_login() {
        let defaults = crate::settings::IntegrationsProfile::default();
        assert!(defaults.git_auth(Provider::Github), "GitHub tokens are asked for with the repo scope");
        assert!(hosting::ALL.iter().filter(|&&p| p != Provider::Github).all(|&p| !defaults.git_auth(p)), "the others turn on when connected with a token that can do git");
        let exe = r"C:\Program Files\GitBerserker\GitBerserker.exe";
        let config = helper_config(exe, Provider::Github, "default", "github.com", None, &git_urls("github.com"));
        let key = "credential.https://github.com.helper".to_string();
        assert_eq!(config[0], (key.clone(), String::new()), "other helpers for GitHub are cleared first");
        assert_eq!(config[1], (key, "!'C:/Program Files/GitBerserker/GitBerserker.exe' --git-credential 'github' 'default' 'github.com'".to_string()));
        let corp = helper_config(exe, Provider::GitlabSelfManaged, "work", "git.corp.example/gitlab", None, &git_urls("git.corp.example/gitlab"));
        assert_eq!(corp[0].0, "credential.https://git.corp.example/gitlab.helper");
        assert_eq!(corp[1].1, "!'C:/Program Files/GitBerserker/GitBerserker.exe' --git-credential 'gitlabSelfManaged' 'work' 'git.corp.example/gitlab'");
        let bb = helper_config(exe, Provider::Bitbucket, "default", "bitbucket.org", Some("x-token-auth"), &git_urls("bitbucket.org"));
        assert_eq!(bb[1].1, "!'C:/Program Files/GitBerserker/GitBerserker.exe' --git-credential 'bitbucket' 'default' 'bitbucket.org' 'x-token-auth'");
        assert_eq!(sh_quote("it's"), r"'it'\''s'");

        let args = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(helper_args(&args(&["gitlab", "default", "gitlab.com", "get"])), Some((Provider::Gitlab, "default", "gitlab.com", "oauth2".into(), "get")));
        assert_eq!(helper_args(&args(&["default", "github.com", "get"])), Some((Provider::Github, "default", "github.com", "x-access-token".into(), "get")), "the older GitHub-only form still works");
        assert_eq!(helper_args(&args(&["bitbucket", "default", "bitbucket.org", "get"])), None, "a service without git login names its user");
        assert_eq!(helper_args(&args(&["bitbucket", "default", "bitbucket.org", "x-token-auth", "get"])), Some((Provider::Bitbucket, "default", "bitbucket.org", "x-token-auth".into(), "get")));
        assert_eq!(helper_args(&args(&["azure", "default", "dev.azure.com/vikings", "", "get"])), None);

        let mut i = crate::settings::IntegrationsProfile::default();
        assert_eq!((token_git_user(Provider::Bitbucket, &i), token_git_user(Provider::BitbucketServer, &i), token_git_user(Provider::Azure, &i)), ("x-token-auth".into(), "x-token-auth".into(), "pat".into()));
        i.bitbucket_login = "ann@example.com".into();
        i.bitbucket_server_user = "rune".into();
        assert_eq!((token_git_user(Provider::Bitbucket, &i), token_git_user(Provider::BitbucketServer, &i)), ("x-bitbucket-api-token-auth".into(), "rune".into()));
        assert_eq!(helper_args(&args(&["svn", "default", "x", "get"])), None);
        assert_eq!(helper_args(&args(&["get"])), None);
        assert_eq!((git_user(Provider::Github), git_user(Provider::Gitlab), git_user(Provider::GitlabSelfManaged)), ("x-access-token", "oauth2", "oauth2"));

        assert!(asks_for("protocol=https\nhost=GitHub.com\npath=me/repo.git\n", "github.com"));
        assert!(!asks_for("protocol=http\nhost=github.com\n", "github.com"), "never over plain HTTP");
        assert!(!asks_for("protocol=https\nhost=github.com.evil.example\n", "github.com"));
        assert!(!asks_for("", "github.com"));
        assert!(asks_for("protocol=https\nhost=git.corp.example\n", "git.corp.example/gitlab"), "git sends no context path");
        assert!(asks_for("protocol=https\nhost=git.corp.example:8443\n", "git.corp.example:8443") && !asks_for("protocol=https\nhost=git.corp.example\n", "git.corp.example:8443"));
        assert_eq!(field("protocol=https\nhost=github.com\nusername=x-access-token\n", "username"), git_user(Provider::Github), "erase names the login it rejects");
        assert!(git_scopes(Provider::Gitlab).contains("write_repository"));
    }

    #[test]
    fn every_service_can_sign_git_in_after_a_clone() {
        let mut i = crate::settings::IntegrationsProfile::default();
        for p in hosting::ALL {
            i.set_git_auth(p, true);
            assert!(i.git_auth(p), "{p:?}");
            i.set_git_auth(p, false);
            assert!(!i.git_auth(p), "{p:?}");
        }
        assert_eq!((helper_user(Provider::Azure, &i).as_deref(), helper_user(Provider::Bitbucket, &i).as_deref(), helper_user(Provider::Gitlab, &i)), (Some("pat"), Some("x-token-auth"), None));

        assert_eq!(git_auth_on_connect(Provider::Gitlab, true, false), Some(true), "a browser sign-in has write_repository");
        assert_eq!(git_auth_on_connect(Provider::GitlabSelfManaged, false, true), Some(false), "a pasted token may be read_api");
        for p in [Provider::Bitbucket, Provider::BitbucketServer, Provider::Azure] {
            assert_eq!(git_auth_on_connect(p, false, false), Some(true), "{p:?}");
            assert_eq!(git_auth_on_connect(p, false, true), None, "a new token keeps the switch as it was");
        }
        assert_eq!(git_auth_on_connect(Provider::Github, false, false), None);
    }

    #[test]
    fn azure_clones_sign_in_on_both_addresses_and_in_any_case() {
        assert_eq!(git_urls("dev.azure.com/Vikings"), ["https://dev.azure.com/Vikings", "https://vikings.visualstudio.com"]);
        assert_eq!(git_urls("tfs.corp/DefaultCollection"), ["https://tfs.corp/DefaultCollection"]);
        assert_eq!(legacy_azure_host("DEV.azure.com/Vikings").as_deref(), Some("vikings.visualstudio.com"));
        assert_eq!(legacy_azure_host("dev.azure.com"), None);

        assert_eq!(clone_urls("dev.azure.com/vikings", "https://dev.azure.com/Vikings/Saga%20Project/_git/longship"), ["https://dev.azure.com/Vikings"], "spelled as the clone URL is");
        assert_eq!(clone_urls("dev.azure.com/vikings", "https://Vikings.visualstudio.com/Saga/_git/longship"), ["https://Vikings.visualstudio.com"]);
        assert_eq!(clone_urls("dev.azure.com/vikings", "https://dev.azure.com/vikingsandmore/x/_git/y"), git_urls("dev.azure.com/vikings"), "another organization is not this one");
        assert_eq!(clone_urls("git.corp.example:8443/gitlab", "https://git.corp.example:8443/GitLab/team/app.git"), ["https://git.corp.example:8443/GitLab"]);

        assert!(asks_for("protocol=https\nhost=vikings.visualstudio.com\n", "dev.azure.com/Vikings"), "the older address of the same organization");
        assert!(asks_for("protocol=https\nhost=dev.azure.com\n", "dev.azure.com/Vikings"));
        assert!(!asks_for("protocol=https\nhost=other.visualstudio.com\n", "dev.azure.com/Vikings"));

        assert_eq!(spelled_host("dev.azure.com/vikings", ["https://dev.azure.com/Vikings/Saga/_git/longship"]).as_deref(), Some("dev.azure.com/Vikings"));
        assert_eq!(spelled_host("dev.azure.com/Vikings", ["https://dev.azure.com/Vikings/Saga/_git/longship"]), None);
        assert_eq!(spelled_host("dev.azure.com/vikings", ["https://vikings.visualstudio.com/Saga/_git/longship"]), None);
        assert_eq!(spelled_host("bitbucket.org", ["https://bitbucket.org/Vikings/saga.git"]), None, "a host without a path has no case to keep");
        assert_eq!(account("default", Provider::Azure, "dev.azure.com/Vikings"), account("default", Provider::Azure, "dev.azure.com/vikings"), "one token whatever the spelling");
    }

    #[test]
    fn the_renewal_lock_is_in_a_folder_of_the_users_own() {
        let p = std::path::PathBuf::from;
        let (run, cache, home) = if cfg!(windows) { (r"C:\run", r"C:\cache", r"C:\home") } else { ("/run/user/1000", "/home/ann/.cache", "/home/ann") };
        assert_eq!(lock_dir_of(Some(p(run)), Some(p(cache)), Some(p(home))), Some(p(run)));
        assert_eq!(lock_dir_of(None, Some(p(cache)), Some(p(home))), Some(p(cache).join(SERVICE)));
        assert_eq!(lock_dir_of(Some(p("relative")), None, Some(p(home))), Some(p(home).join(".cache").join(SERVICE)));
        assert_eq!(lock_dir_of(None, None, None), None);
        if !cfg!(all(unix, not(target_os = "macos"))) {
            assert_eq!(lock_dir(), std::env::temp_dir(), "the temporary folder is the user's own here");
        }
    }

    #[test]
    fn gitlab_projects_come_with_visibility_and_forks() {
        assert!(!GITLAB_PROJECTS.contains("simple"), "the simple answer has neither");
    }

    /// The Linux check runs this with GNOME Keyring started for it: `cargo test -p gitberserker
    /// the_keyring_keeps_tokens -- --ignored`. A scratch config folder keeps it off real entries.
    #[test]
    #[ignore = "needs a running keyring"]
    fn the_keyring_keeps_tokens() {
        std::env::set_var("GITBERSERKER_CONFIG_DIR", std::env::temp_dir().join("gb-keyring-test"));
        for (provider, host) in [(Provider::Github, "github.example"), (Provider::GitlabSelfManaged, "gitlab.example")] {
            let profile = "default";
            let renewal = Renewal { client_id: "stand-in-client".into(), refresh_token: "stand-in-refresh".into(), expires_at: 1 };
            store_token(profile, provider, host, "stand-in-token", Some(&renewal)).unwrap();
            assert_eq!(read_token(profile, provider, host).as_deref(), Some("stand-in-token"));
            assert_eq!(read_renewal(profile, provider, host), Some(renewal));
            token_entry(profile, provider, host).unwrap().delete_credential().unwrap();
            forget_renewal(profile, provider, host);
            assert!(read_token(profile, provider, host).is_none() && read_renewal(profile, provider, host).is_none());
        }
    }

    #[test]
    fn a_self_managed_gitlab_keeps_its_token_name() {
        assert_eq!(account("default", Provider::GitlabSelfManaged, "git.corp.example"), "default/gitlab/git.corp.example", "the name it had as the GitLab connection");
        assert_eq!(account("default", Provider::Gitlab, GITLAB_COM), "default/gitlab/gitlab.com");
        assert_eq!(account("default", Provider::BitbucketServer, "git.corp.example"), "default/bitbucketServer/git.corp.example");
        assert!(usable_host(Provider::GitlabSelfManaged, "https://GitLab.com/").is_err(), "gitlab.com is never self-managed");
        assert_eq!(usable_host(Provider::GitlabSelfManaged, "https://git.corp.example/gitlab/").unwrap(), "git.corp.example/gitlab");
        assert_eq!(usable_host(Provider::Gitlab, "anything").unwrap(), GITLAB_COM);
        assert!(usable_host(Provider::BitbucketServer, " ").is_err() && usable_host(Provider::Azure, "dev.azure.com").is_err());
    }

    #[test]
    fn short_lived_tokens_are_renewed_before_they_run_out() {
        let answer = json!({ "access_token": "new-token", "expires_in": 28_800, "refresh_token": "new-refresh", "refresh_token_expires_in": 15_897_600, "token_type": "bearer", "scope": "" });
        let (token, renewal) = grant(&answer, "stand-in-client-id", 1_000, lifetime(Provider::Github)).unwrap();
        let r = renewal.expect("a short-lived token comes with a refresh token");
        assert_eq!((token.as_str(), r.client_id.as_str(), r.refresh_token.as_str(), r.expires_at), ("new-token", "stand-in-client-id", "new-refresh", 29_800));
        assert!(!due(&r, 1_000) && !due(&r, 29_800 - RENEW_EARLY_SECS - 1));
        assert!(due(&r, 29_800 - RENEW_EARLY_SECS) && due(&r, 40_000), "renewed a little early, and after it ran out");
        assert_eq!(serde_json::from_str::<Renewal>(&serde_json::to_string(&r).unwrap()).unwrap(), r);

        let (_, none) = grant(&json!({ "access_token": "long-token", "token_type": "bearer", "scope": "repo" }), "stand-in-client-id", 1_000, 1).unwrap();
        assert!(none.is_none(), "a long-lived token has nothing to renew");
        assert!(grant(&json!({ "error": "bad_refresh_token" }), "stand-in-client-id", 1_000, 1).is_none());
        assert!(grant(&json!({ "access_token": "" }), "stand-in-client-id", 1_000, 1).is_none());
        assert_eq!(grant(&json!({ "access_token": "t", "refresh_token": "r" }), "c", 0, lifetime(Provider::Github)).unwrap().1.unwrap().expires_at, 8 * 3600);

        assert!(refused(200, &json!({ "error": "bad_refresh_token", "error_description": "The refresh token passed is incorrect or expired." })));
        assert!(refused(404, &json!({ "error": "Not Found" })), "GitHub's answer for an unknown client id");
        assert!(!refused(502, &Value::Null) && !refused(200, &Value::Null), "an outage or a portal page keeps the refresh token");
        assert!(!refused(429, &json!({ "error": "rate limited" })));
    }

    #[test]
    fn gitlab_tokens_last_two_hours_and_renew_with_the_client_id_alone() {
        let answer = json!({ "access_token": "gl-token", "token_type": "Bearer", "expires_in": 7200, "refresh_token": "gl-refresh", "scope": "api write_repository", "created_at": 1_000 });
        let (token, renewal) = grant(&answer, "stand-in-gitlab-app", 1_000, lifetime(Provider::Gitlab)).unwrap();
        let r = renewal.unwrap();
        assert_eq!((token.as_str(), r.refresh_token.as_str(), r.expires_at), ("gl-token", "gl-refresh", 8_200));
        assert!(due(&r, 8_200 - RENEW_EARLY_SECS) && !due(&r, 8_200 - RENEW_EARLY_SECS - 1));
        assert_eq!(grant(&json!({ "access_token": "t", "refresh_token": "r" }), "c", 0, lifetime(Provider::GitlabSelfManaged)).unwrap().1.unwrap().expires_at, 7200);
        assert_eq!(renewal_form(&r), [("client_id", "stand-in-gitlab-app"), ("grant_type", "refresh_token"), ("refresh_token", "gl-refresh")], "no secret");
        assert!(refused(400, &json!({ "error": "invalid_grant", "error_description": "The provided authorization grant is invalid, expired, revoked" })));
        assert!(refused(401, &json!({ "error": "invalid_client" })));
        assert!(!refused(503, &Value::Null));
        assert_eq!(token_url(Provider::GitlabSelfManaged, "git.corp.example/gitlab"), "https://git.corp.example/gitlab/oauth/token");
        assert_eq!(token_url(Provider::Github, "github.com"), "https://github.com/login/oauth/access_token");
    }

    #[test]
    fn gitlab_device_sign_in_answers() {
        let start = json!({ "device_code": "GmRhmhcxhwAzkoEqiMEg", "user_code": "0A44L90H", "verification_uri": "https://gitlab.com/oauth/device",
            "verification_uri_complete": "https://gitlab.com/oauth/device?user_code=0A44L90H", "expires_in": 300, "interval": 5 });
        let d = start_answer(Provider::Gitlab, GITLAB_COM, 200, &start).unwrap();
        assert_eq!((d.device_code.as_str(), d.user_code.as_str(), d.interval, d.expires_in), ("GmRhmhcxhwAzkoEqiMEg", "0A44L90H", 5, 300));
        assert_eq!(d.verification_uri, "https://gitlab.com/oauth/device?user_code=0A44L90H", "the page opens with the code filled in");
        let bare = start_answer(Provider::GitlabSelfManaged, "git.corp.example", 200, &json!({ "device_code": "x", "user_code": "Y", "interval": 1 })).unwrap();
        assert_eq!((bare.verification_uri.as_str(), bare.interval, bare.expires_in), ("https://git.corp.example/oauth/device", 5, 900));
        assert!(start_answer(Provider::Gitlab, GITLAB_COM, 401, &json!({ "error": "invalid_client" })).unwrap_err().message.contains("untick Confidential"));
        assert!(start_answer(Provider::GitlabSelfManaged, "git.corp.example", 404, &Value::Null).unwrap_err().message.contains("17.3"));
        assert!(start_answer(Provider::Gitlab, GITLAB_COM, 400, &json!({ "error": "invalid_scope" })).unwrap_err().message.contains("api write_repository"));
        assert_eq!(device_code_url(Provider::Gitlab, GITLAB_COM), "https://gitlab.com/oauth/authorize_device");
        assert_eq!(scopes(Provider::GitlabSelfManaged), "api write_repository");

        let waiting = |v: Value, status| match poll_answer(Provider::Gitlab, status, &v, "app", 5, 0) {
            Err(DevicePoll::Waiting { interval }) => Some(interval),
            _ => None,
        };
        assert_eq!(waiting(json!({ "error": "authorization_pending", "error_description": "..." }), 400), Some(5));
        assert_eq!(waiting(json!({ "error": "slow_down" }), 400), Some(10));
        assert_eq!(waiting(Value::Null, 502), Some(10), "an outage is no answer");
        for (error, says) in [("expired_token", "start again"), ("access_denied", "cancelled on GitLab")] {
            match poll_answer(Provider::Gitlab, 400, &json!({ "error": error }), "app", 5, 0) {
                Err(DevicePoll::Failed { message }) => assert!(message.contains(says), "{message}"),
                _ => panic!("{error}"),
            }
        }
        let done = poll_answer(Provider::GitlabSelfManaged, 200, &json!({ "access_token": "TOKEN", "token_type": "Bearer", "expires_in": 7200, "refresh_token": "R", "created_at": 1 }), "app", 5, 100);
        let (token, renewal) = done.ok().unwrap();
        assert_eq!((token.as_str(), renewal.map(|r| (r.client_id, r.expires_at))), ("TOKEN", Some(("app".to_string(), 7300))));
    }

    #[test]
    fn sign_in_uses_the_users_own_app_else_the_built_in_one() {
        assert_eq!(pick_client_id(" own-app ", "built-in"), Some("own-app".into()));
        assert_eq!(pick_client_id("", "built-in"), Some("built-in".into()));
        assert_eq!(pick_client_id(" ", ""), None);
        assert_eq!(built_in_client_id(Provider::Github, "github.com"), BUILT_IN_GITHUB_CLIENT_ID);
        assert_eq!(built_in_client_id(Provider::Gitlab, GITLAB_COM), BUILT_IN_GITLAB_CLIENT_ID);
        assert_eq!(built_in_client_id(Provider::Github, "ghe.corp.example"), "", "an app on github.com is unknown to GitHub Enterprise");
        assert_eq!(built_in_client_id(Provider::GitlabSelfManaged, "git.corp.example"), "", "each instance has its own apps");
        assert!(sign_in_host(Provider::Bitbucket, "bitbucket.org").is_err());
    }

    #[test]
    fn device_sign_in_errors_say_what_to_do() {
        assert!(device_error(Provider::Github, &json!({ "error": "device_flow_disabled" })).contains("Enable Device Flow"));
        assert!(device_error(Provider::Github, &json!({ "error": "access_denied" })).contains("cancelled on GitHub"));
        assert!(device_error(Provider::Github, &json!({ "error": "expired_token" })).contains("start again"));
        assert_eq!(device_error(Provider::Github, &json!({ "error": "invalid_client" })), "GitHub does not know that client id");
        assert_eq!(device_error(Provider::Github, &json!({ "error": "odd", "error_description": "Something odd" })), "Something odd");
    }

    #[test]
    fn github_and_gitlab_repositories() {
        let gh = json!([
            { "name": "saga", "full_name": "rune/saga", "owner": { "login": "rune" }, "private": true, "fork": false, "description": "Sagas",
              "clone_url": "https://github.com/rune/saga.git", "ssh_url": "git@github.com:rune/saga.git", "updated_at": "2026-10-15T10:00:00Z" },
            { "name": "oars", "full_name": "vikings/oars", "owner": { "login": "vikings" }, "private": false, "fork": true, "description": null,
              "clone_url": "https://github.com/vikings/oars.git", "updated_at": "2026-10-01T00:00:00Z" }
        ]);
        let r = items(&gh, github_repo);
        assert_eq!(r[0], AccountRepo { owner: "rune".into(), name: "saga".into(), description: "Sagas".into(), clone_url: "https://github.com/rune/saga.git".into(), private: true, fork: false, updated: "2026-10-15T10:00:00Z".into() });
        assert_eq!((r[1].owner.as_str(), r[1].private, r[1].fork, r[1].description.as_str()), ("vikings", false, true, ""));

        let gl = json!([
            { "id": 1, "name": "Long Ship", "path": "long-ship", "path_with_namespace": "vikings/fleet/long-ship", "namespace": { "full_path": "vikings/fleet" },
              "http_url_to_repo": "https://gitlab.com/vikings/fleet/long-ship.git", "ssh_url_to_repo": "git@gitlab.com:vikings/fleet/long-ship.git",
              "description": null, "visibility": "internal", "forked_from_project": { "id": 9 }, "last_activity_at": "2026-10-14T00:00:00Z" },
            { "id": 2, "name": "runes", "path": "runes", "path_with_namespace": "ann/runes", "http_url_to_repo": "https://gitlab.com/ann/runes.git", "last_activity_at": "2026-10-13T00:00:00Z" }
        ]);
        let g = items(&gl, gitlab_repo);
        assert_eq!((g[0].owner.as_str(), g[0].name.as_str(), g[0].private, g[0].fork), ("vikings/fleet", "long-ship", true, true), "the path names the folder, not the display name");
        assert_eq!((g[1].owner.as_str(), g[1].private, g[1].fork, g[1].clone_url.as_str()), ("ann", false, false, "https://gitlab.com/ann/runes.git"), "a simple answer without namespace or visibility");
    }

    #[test]
    fn bitbucket_and_azure_repositories() {
        let bb = json!({ "pagelen": 100, "next": "https://api.bitbucket.org/2.0/repositories?role=member&page=2&pagelen=100", "values": [
            { "slug": "saga", "name": "Saga", "full_name": "vikings/saga", "workspace": { "slug": "vikings" }, "is_private": true, "description": "",
              "parent": { "full_name": "ann/saga" }, "updated_on": "2026-10-15T09:00:00.000000+00:00",
              "links": { "clone": [{ "name": "https", "href": "https://ann@bitbucket.org/vikings/saga.git" }, { "name": "ssh", "href": "git@bitbucket.org:vikings/saga.git" }] } }
        ] });
        let b = &items(&bb, bitbucket_repo)[0];
        assert_eq!((b.owner.as_str(), b.name.as_str(), b.private, b.fork, b.clone_url.as_str()), ("vikings", "saga", true, true, "https://bitbucket.org/vikings/saga.git"));
        let c = Conn { provider: Provider::Bitbucket, host: "bitbucket.org".into(), token: String::new(), login: String::new() };
        assert_eq!(bitbucket_next(&c, &bb).as_deref(), Some("/repositories?role=member&page=2&pagelen=100"));
        assert_eq!(bitbucket_next(&c, &json!({ "values": [] })), None, "the last page links nowhere");
        assert_eq!(bitbucket_next(&c, &json!({ "next": "https://elsewhere.example/2.0/x" })), None);

        let dc = json!({ "size": 1, "limit": 100, "isLastPage": true, "start": 0, "values": [
            { "slug": "longship", "name": "Long Ship", "project": { "key": "SAGA", "name": "Saga" }, "public": false, "origin": { "slug": "longship" },
              "links": { "clone": [{ "name": "ssh", "href": "ssh://git@git.corp.example:7999/saga/longship.git" }, { "name": "http", "href": "https://rune@git.corp.example/scm/saga/longship.git" }] } }
        ] });
        let d = &items(&dc, bbs_repo)[0];
        assert_eq!((d.owner.as_str(), d.name.as_str(), d.private, d.fork, d.clone_url.as_str()), ("SAGA", "longship", true, true, "https://git.corp.example/scm/saga/longship.git"));

        let az = json!({ "count": 1, "value": [
            { "id": "a1", "name": "longship", "remoteUrl": "https://vikings@dev.azure.com/vikings/Saga%20Project/_git/longship", "isFork": false, "isDisabled": false,
              "project": { "name": "Saga Project", "visibility": "private", "lastUpdateTime": "2026-10-12T00:00:00Z" } }
        ] });
        let a = &items(&az, azure_repo)[0];
        assert_eq!((a.owner.as_str(), a.name.as_str(), a.private, a.fork, a.clone_url.as_str()), ("Saga Project", "longship", true, false, "https://dev.azure.com/vikings/Saga%20Project/_git/longship"));

        assert_eq!(without_user("https://host.example"), "https://host.example");
        assert_eq!(without_user("https://a:b@host.example:8443/x/y.git"), "https://host.example:8443/x/y.git");
        assert_eq!(without_user("not a url"), "not a url");
    }

    #[test]
    fn hosts_and_fetch_sources() {
        assert_eq!(normalise_host(Provider::Azure, "https://Vikings.visualstudio.com/"), "dev.azure.com/vikings");
        assert_eq!(normalise_host(Provider::Azure, "Dev.Azure.com/Vikings"), "dev.azure.com/Vikings", "the organization keeps its case");
        assert_eq!(normalise_host(Provider::GitlabSelfManaged, "HTTPS://Git.Corp.Example:8443/GitLab/"), "git.corp.example:8443/GitLab");
        assert_eq!(normalise_host(Provider::GitlabSelfManaged, "Https://git.corp.example:443"), "git.corp.example");
        assert!(usable_host(Provider::GitlabSelfManaged, "https://https://git.corp.example").is_err(), "a scheme left over is no host");
        assert!(usable_host(Provider::GitlabSelfManaged, "git corp").is_err());
        assert_eq!(normalise_host(Provider::Bitbucket, "anything"), "bitbucket.org");
        assert_eq!(normalise_host(Provider::BitbucketServer, "https://git.corp/bitbucket/"), "git.corp/bitbucket");
        assert!(fetchable("https://bitbucket.org/ann/saga.git") && fetchable("git@ssh.dev.azure.com:v3/o/p/r"));
        assert!(!fetchable("--upload-pack=calc") && !fetchable("ext::sh -c x") && !fetchable("file:///C:/x"));
        assert_eq!(iso_from_millis(0), "");
        assert_eq!(iso_from_millis(951_782_400_000), "2000-02-29T00:00:00Z");
    }
}
