import { useEffect, useRef, useState, type ReactNode } from "react";
import { writeText } from "@tauri-apps/plugin-clipboard-manager";
import { toast } from "sonner";
import { ChevronRightIcon, CopyIcon, ExternalLinkIcon, LogInIcon, PlugIcon, UnplugIcon } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Spinner } from "@/components/ui/spinner";
import { Switch } from "@/components/ui/switch";
import { api, errorMessage } from "@/lib/api";
import { GIT_AUTH_KEY, openUrl, PROVIDER_NAME, refreshConnections, serverOf, useConnections } from "@/lib/hosting";
import { TOKEN_STORE } from "@/lib/platform";
import { setSetting, useProfile } from "@/lib/settings";
import type { Connection, Profile, Provider } from "@/lib/types";

type ProfileIntegrations = Profile["integrations"];

interface SignInUi {
  clientIdKey: keyof ProfileIntegrations & `${string}ClientId`;
  /** The only host the built-in OAuth app works on; none for a self-managed server. */
  builtInHost: string | null;
  clientIdPlaceholder: string;
  ownAppSteps: (host: string) => ReactNode;
}

const OpenForm = ({ url, children }: { url: string; children: ReactNode }) => (
  <button type="button" className="inline-flex items-center gap-1 text-brand hover:underline" onClick={() => openUrl(url)}>
    {children} <ExternalLinkIcon className="size-3" />
  </button>
);

const b = (text: string) => <b className="text-foreground">{text}</b>;

const gitlabSteps = (host: string, selfManaged: boolean) => (
  <>
    <li>
      <OpenForm url={`https://${host}/-/user_settings/applications`}>Open GitLab&rsquo;s applications page</OpenForm> and add an application: name {b("GitBerserker")}, redirect URI{" "}
      <span className="font-mono text-foreground">http://127.0.0.1</span> (not used).
    </li>
    <li>
      Untick {b("Confidential")}, tick the scopes {b("api")} and {b("write_repository")}, and save it.
    </li>
    <li>Copy its Application ID here (there is no secret to copy).</li>
    {selfManaged && <li>Browser sign-in needs GitLab 17.3 or later. An instance-wide application from your administrator works too.</li>}
  </>
);

const SIGN_IN: Partial<Record<Provider, SignInUi>> = {
  github: {
    clientIdKey: "githubClientId",
    builtInHost: "github.com",
    clientIdPlaceholder: "Client ID",
    ownAppSteps: (host) => (
      <>
        <li>
          <OpenForm url={`https://${host}/settings/applications/new`}>Open GitHub&rsquo;s form</OpenForm> and fill in: name {b("GitBerserker")}, homepage your GitHub profile, callback URL{" "}
          <span className="font-mono text-foreground">http://127.0.0.1</span> (not used).
        </li>
        <li>Tick {b("Enable Device Flow")} and register the application.</li>
        <li>Copy its Client ID here (there is no secret to copy).</li>
      </>
    ),
  },
  gitlab: {
    clientIdKey: "gitlabClientId",
    builtInHost: "gitlab.com",
    clientIdPlaceholder: "Application ID",
    ownAppSteps: (host) => gitlabSteps(host, false),
  },
  gitlabSelfManaged: {
    clientIdKey: "gitlabSelfClientId",
    builtInHost: null,
    clientIdPlaceholder: "Application ID",
    ownAppSteps: (host) => gitlabSteps(host, true),
  },
};

/** The client id of an OAuth app of the user's own, folded away unless they want it. */
function OwnApp({ provider, host, ui }: { provider: Provider; host: string; ui: SignInUi }) {
  const profile = useProfile();
  const own = profile?.integrations[ui.clientIdKey] ?? "";
  const [open, setOpen] = useState(false);
  const [draft, setDraft] = useState(own);
  const name = PROVIDER_NAME[provider];
  const path = `integrations.${ui.clientIdKey}`;
  return (
    <div className="text-[12px]" data-own-app={provider}>
      <button type="button" className="inline-flex items-center gap-1 text-muted-foreground hover:text-foreground" aria-expanded={open} onClick={() => setOpen(!open)}>
        <ChevronRightIcon className={`size-3.5 transition-transform ${open ? "rotate-90" : ""}`} />
        Use my own OAuth app{own ? " (in use)" : ""}
      </button>
      {open && (
        <div className="mt-2 grid gap-2 rounded-md border border-dashed p-3">
          <p className="text-muted-foreground">Register GitBerserker as an OAuth app on your {name} account. It is free, has no secret to keep, and nothing of ours sits between you and {name}.</p>
          <ol className="list-decimal space-y-1 pl-5 text-muted-foreground">{ui.ownAppSteps(host)}</ol>
          <div className="flex gap-2">
            <Input className="font-mono" value={draft} onChange={(e) => setDraft(e.target.value)} placeholder={ui.clientIdPlaceholder} aria-label={`${name} client id`} />
            <Button type="button" variant="outline" disabled={!draft.trim() || draft.trim() === own} onClick={() => setSetting("profile", path, draft.trim())}>
              Save
            </Button>
            {own && (
              <Button
                type="button"
                variant="ghost"
                onClick={() => {
                  setDraft("");
                  void setSetting("profile", path, "");
                }}
              >
                Remove
              </Button>
            )}
          </div>
        </div>
      )}
    </div>
  );
}

/**
 * Sign-in on the service's own page (device flow): GitBerserker shows a code, the user confirms it there,
 * and the token comes back to the app. It uses the user's own OAuth app when they gave one, else the
 * built-in one; there is no server of ours in between.
 */
function OAuthSignIn({ c, host, ui }: { c: Connection; host: string; ui: SignInUi }) {
  const profile = useProfile();
  const name = PROVIDER_NAME[c.provider];
  const own = profile?.integrations[ui.clientIdKey] ?? "";
  const canSignIn = !!host && (!!own || (c.builtInApp && host === ui.builtInHost));
  const [code, setCode] = useState<{ user: string; uri: string } | null>(null);
  const [busy, setBusy] = useState(false);
  const stopped = useRef(false);
  useEffect(() => {
    stopped.current = false;
    return () => {
      stopped.current = true;
    };
  }, []);

  const signIn = async () => {
    stopped.current = false;
    setBusy(true);
    try {
      const d = await api.deviceSignInStart(c.provider, host);
      setCode({ user: d.userCode, uri: d.verificationUri });
      await writeText(d.userCode).catch(() => {});
      void openUrl(d.verificationUri);
      let interval = d.interval;
      const deadline = Date.now() + d.expiresIn * 1000;
      while (!stopped.current && Date.now() < deadline) {
        await new Promise((r) => setTimeout(r, interval * 1000));
        if (stopped.current) break;
        const p = await api.deviceSignInPoll(c.provider, host, d.deviceCode, interval);
        if (p.state === "done") {
          toast.success(`Connected to ${name} as ${p.connection.user}`);
          await refreshConnections();
          break;
        }
        if (p.state === "failed") {
          toast.error(`${name} sign-in did not finish`, { description: p.message });
          break;
        }
        interval = p.interval;
      }
    } catch (e) {
      toast.error(`${name} sign-in did not start`, { description: errorMessage(e) });
    } finally {
      setBusy(false);
      setCode(null);
    }
  };

  if (code) {
    return (
      <div className="grid gap-2 rounded-md border border-brand/40 bg-brand/10 p-3 text-[12px]" data-sign-in-code={c.provider}>
        <div className="text-muted-foreground">Confirm this code on {name}&rsquo;s page (it is on your clipboard):</div>
        <div className="flex items-center gap-3">
          <span className="font-mono text-[22px] font-semibold tracking-[0.15em] text-foreground">{code.user}</span>
          <Button type="button" size="xs" variant="outline" onClick={() => writeText(code.user)}>
            <CopyIcon /> Copy
          </Button>
        </div>
        <div className="flex items-center gap-2 text-muted-foreground">
          <Spinner className="size-3.5" /> Waiting for you to approve on {name}…
          <button type="button" className="ml-auto text-brand hover:underline" onClick={() => openUrl(code.uri)}>
            Open the page again
          </button>
          <button
            type="button"
            className="hover:text-foreground"
            onClick={() => {
              stopped.current = true;
              setCode(null);
            }}
          >
            Cancel
          </button>
        </div>
      </div>
    );
  }

  return (
    <div className="grid gap-2">
      <div className="flex items-center gap-3">
        <Button type="button" disabled={busy || !canSignIn} onClick={signIn}>
          {busy ? <Spinner /> : <LogInIcon />} {c.connected ? "Sign in again" : `Sign in with ${name}`}
        </Button>
        <span className="text-[12px] text-muted-foreground">
          {canSignIn ? `Opens ${name} in your browser. Or paste a token below.` : `Signing in to ${host || "a server"} in the browser needs an OAuth app of your own; or paste a token below.`}
        </span>
      </div>
      <OwnApp provider={c.provider} host={host || ui.builtInHost || "gitlab.example.com"} ui={ui} />
    </div>
  );
}

/** git's own login to the service: pull, push and fetch over HTTPS use the connection's token. */
function GitAuth({ provider, host }: { provider: Provider; host: string }) {
  const profile = useProfile();
  const key = GIT_AUTH_KEY[provider];
  const on = profile?.integrations[key] ?? false;
  return (
    <div className="flex items-start gap-3 text-[12px]" data-git-auth={key}>
      <Switch checked={on} onCheckedChange={(v) => setSetting("profile", `integrations.${key}`, v)} aria-label="Use this connection for git over HTTPS" />
      <div>
        <div className="text-[13px]">Use this connection for git over HTTPS</div>
        <p className="text-muted-foreground">
          Pull, push and fetch over HTTPS to {host || "the server"} sign in with it, in place of your own credential helper, so git asks for no password. The token needs access to the
          repositories for that. SSH remotes are not affected.
        </p>
      </div>
    </div>
  );
}

interface ProviderUi {
  defaultHost: string;
  hostLabel: string;
  hostPlaceholder: string;
  /** bitbucket.org is the only Bitbucket Cloud, gitlab.com the only GitLab.com. */
  hostFixed?: boolean;
  /** Sent with the token (Bitbucket's account email for an API token). */
  loginLabel?: string;
  loginPlaceholder?: string;
  scopes: string;
  tokenPage: (host: string) => string | null;
}

const GITLAB_SCOPES =
  "A personal access token with the api scope, or read_api if you only list. Git over HTTPS needs read_repository and write_repository too (api covers both); a browser sign-in has them and turns git over HTTPS on.";
const gitlabTokenPage = (h: string) => `https://${h}/-/user_settings/personal_access_tokens?name=GitBerserker&scopes=api`;

const UI: Record<Provider, ProviderUi> = {
  github: {
    defaultHost: "github.com",
    hostLabel: "Server",
    hostPlaceholder: "github.com",
    scopes:
      "A classic token with the repo and workflow scopes, or a fine-grained token with read and write access to contents, pull requests and workflows and read access to issues. Workflow access lets git push changes to GitHub Actions files.",
    tokenPage: (h) => `https://${h}/settings/tokens/new?scopes=repo,workflow&description=GitBerserker`,
  },
  gitlab: {
    defaultHost: "gitlab.com",
    hostLabel: "Server",
    hostPlaceholder: "gitlab.com",
    hostFixed: true,
    scopes: GITLAB_SCOPES,
    tokenPage: gitlabTokenPage,
  },
  gitlabSelfManaged: {
    defaultHost: "",
    hostLabel: "Server",
    hostPlaceholder: "gitlab.example.com or git.example.com/gitlab",
    scopes: GITLAB_SCOPES,
    tokenPage: (h) => (h ? gitlabTokenPage(h) : null),
  },
  bitbucket: {
    defaultHost: "bitbucket.org",
    hostLabel: "Server",
    hostPlaceholder: "bitbucket.org",
    hostFixed: true,
    loginLabel: "Account email",
    loginPlaceholder: "Your Atlassian account email",
    scopes:
      "An Atlassian API token with read access to your account, read and write access to repositories and write access to pull requests, with your account email. A workspace or repository access token works too; leave the email blank for one. Write access to repositories lets git push with it. Bitbucket has no list of reviews waiting for you, so Launchpad shows only your own pull requests from it.",
    tokenPage: () => "https://id.atlassian.com/manage-profile/security/api-tokens",
  },
  bitbucketServer: {
    defaultHost: "",
    hostLabel: "Server",
    hostPlaceholder: "git.example.com or git.example.com/bitbucket",
    scopes: "An HTTP access token with write access to repositories, which lets git push and creates pull requests.",
    tokenPage: (h) => (h ? `https://${h}/plugins/servlet/access-tokens/manage` : null),
  },
  azure: {
    defaultHost: "",
    hostLabel: "Organization",
    hostPlaceholder: "dev.azure.com/your-organization",
    scopes: "A personal access token with Code (read and write), Work Items (read) and Project and Team (read). Launchpad looks at your first 25 projects.",
    tokenPage: (h) => (h.includes("/") ? `https://${h}/_usersSettings/tokens` : null),
  },
};

function ProviderCard({ c }: { c: Connection }) {
  const ui = UI[c.provider];
  const signIn = SIGN_IN[c.provider];
  const name = PROVIDER_NAME[c.provider];
  const [host, setHost] = useState(c.host || ui.defaultHost);
  const [login, setLogin] = useState(c.login);
  const [token, setToken] = useState("");
  const [busy, setBusy] = useState(false);
  const site = serverOf(host);
  const page = ui.tokenPage(site);

  const connect = async () => {
    setBusy(true);
    try {
      const done = await api.integrationConnect(c.provider, host, token, ui.loginLabel ? login : null);
      setToken("");
      toast.success(done.user ? `Connected to ${name} as ${done.user}` : `Connected to ${name}`);
    } catch (e) {
      toast.error(`${name} was not connected`, { description: errorMessage(e) });
    } finally {
      setBusy(false);
      await refreshConnections();
    }
  };
  const disconnect = async () => {
    try {
      await api.integrationDisconnect(c.provider);
      toast.success(`Disconnected from ${name}; its token was removed from ${TOKEN_STORE}`);
    } catch (e) {
      toast.error(`${name} could not be disconnected`, { description: errorMessage(e) });
    } finally {
      await refreshConnections();
    }
  };

  return (
    <section className="grid gap-3 border-b py-4 last:border-b-0" aria-label={name}>
      <div className="flex items-center gap-2">
        <span className="text-[14px] font-semibold">{name}</span>
        {c.connected ? (
          <span className="text-add">
            Connected{c.user ? <> as <b>{c.user}</b></> : null} on {c.host}
          </span>
        ) : (
          <span className="text-muted-foreground">Not connected</span>
        )}
        {c.connected && (
          <Button size="sm" variant="outline" className="ml-auto" onClick={disconnect}>
            <UnplugIcon /> Disconnect
          </Button>
        )}
      </div>
      {signIn && <OAuthSignIn c={c} host={site || ui.defaultHost} ui={signIn} />}
      <GitAuth provider={c.provider} host={site || ui.defaultHost} />
      <form
        className="grid grid-cols-[7rem_minmax(0,1fr)] items-center gap-x-3 gap-y-2"
        onSubmit={(e) => {
          e.preventDefault();
          if (host.trim() && token.trim() && !busy) void connect();
        }}
      >
        <label className="text-muted-foreground" htmlFor={`${c.provider}-host`}>
          {ui.hostLabel}
        </label>
        <Input id={`${c.provider}-host`} className="font-mono" value={host} disabled={c.connected || ui.hostFixed} onChange={(e) => setHost(e.target.value)} placeholder={ui.hostPlaceholder} />
        {ui.loginLabel && (
          <>
            <label className="text-muted-foreground" htmlFor={`${c.provider}-login`}>
              {ui.loginLabel}
            </label>
            <Input id={`${c.provider}-login`} value={login} onChange={(e) => setLogin(e.target.value)} placeholder={ui.loginPlaceholder} autoComplete="off" />
          </>
        )}
        <label className="text-muted-foreground" htmlFor={`${c.provider}-token`}>
          {c.connected ? "New token" : "Token"}
        </label>
        <div className="flex gap-2">
          <Input id={`${c.provider}-token`} type="password" autoComplete="off" className="font-mono" value={token} onChange={(e) => setToken(e.target.value)} placeholder="Paste a token" />
          <Button type="submit" disabled={busy || !host.trim() || !token.trim()}>
            {busy ? <Spinner /> : <PlugIcon />} {c.connected ? "Replace" : "Connect"}
          </Button>
        </div>
        <span />
        <p className="text-[12px] text-muted-foreground">
          {ui.scopes}{" "}
          {page && (
            <button type="button" className="inline-flex items-center gap-1 text-brand hover:underline" onClick={() => openUrl(page)}>
              Make one <ExternalLinkIcon className="size-3" />
            </button>
          )}
        </p>
      </form>
    </section>
  );
}

export function IntegrationsPanel() {
  const profile = useProfile();
  const conns = useConnections();
  return (
    <>
      <p className="text-[12px] text-muted-foreground">
        Pull requests and issues of the profile <b className="text-foreground">{profile?.name}</b>. Tokens are kept in {TOKEN_STORE}, never in the settings file. GitBerserker talks to these
        services only when you connect, load a list or create a pull request.
      </p>
      {conns.error && <p className="mt-2 text-del">{errorMessage(conns.error)}</p>}
      {conns.data?.map((c) => (
        <ProviderCard key={`${profile?.id}:${c.provider}:${c.host}:${c.connected}`} c={c} />
      ))}
    </>
  );
}
