import { useEffect, useMemo, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { BellIcon, SearchIcon, XIcon } from "lucide-react";
import { cn } from "cn";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { NativeSelect, NativeSelectOption } from "@/components/ui/native-select";
import { Switch } from "@/components/ui/switch";
import { ThemePicker } from "@/components/dialogs/theme-picker";
import { RepoGitflow } from "@/components/settings/repo-gitflow";
import { RepoLfs } from "@/components/settings/repo-lfs";
import { RepoSparse } from "@/components/settings/repo-sparse";
import { api } from "@/lib/api";
import { APP_TABS, GIT_OPTIONS, matches, matchesGit, OPTIONS, REPO_TABS, type GitOptionDef, type OptionDef, type PrefTab } from "@/lib/settings-registry";
import { getPath, scopeRoot, setSetting } from "@/lib/settings";
import { useStore } from "@/lib/store";
import { GitConfigRow } from "./git-config-row";
import { IntegrationsPanel } from "./integrations-panel";
import { AgentPanel, AgentStatus } from "./agent-panel";
import { UpdatesPanel } from "./updates-panel";
import { SigningKeyPanel, SshKeyPanel } from "./key-panels";
import { KeysPanel } from "./keys-panel";
import { ProfilesPanel } from "./profiles-panel";
import { TemplateEditor } from "./template-editor";
import { ToolsPanel } from "./tools-panel";

const isWindows = navigator.userAgent.includes("Windows");
const gitOptionShown = (o: GitOptionDef, repo: string | null) => (o.scope === "global" || !!repo) && (!o.windowsOnly || isWindows);

const repoName = (p: string) => p.replace(/[\\/]+$/, "").split(/[\\/]/).pop() ?? p;

function Row({ label, help, children }: { label: string; help?: string; children: React.ReactNode }) {
  return (
    <div className="grid grid-cols-[minmax(0,1fr)_minmax(0,18rem)] items-center gap-6 border-b py-3 last:border-b-0">
      <div className="min-w-0">
        <div className="font-medium">{label}</div>
        {help && <div className="text-[12px] text-muted-foreground">{help}</div>}
      </div>
      <div className="flex min-w-0 items-center justify-end gap-2">{children}</div>
    </div>
  );
}

/** Text and number fields save on blur or Enter, so a half-typed value is never stored. */
function DraftInput({ value, onCommit, mono, placeholder, type = "text", className }: { value: string; onCommit: (v: string) => void; mono?: boolean; placeholder?: string; type?: string; className?: string }) {
  const [draft, setDraft] = useState(value);
  useEffect(() => setDraft(value), [value]);
  const commit = () => draft !== value && onCommit(draft);
  return (
    <Input
      type={type}
      className={cn(mono && "font-mono", className)}
      value={draft}
      placeholder={placeholder}
      onChange={(e) => setDraft(e.target.value)}
      onBlur={commit}
      onKeyDown={(e) => {
        if (e.key === "Enter") commit();
        if (e.key === "Escape") setDraft(value);
      }}
    />
  );
}

function OptionRow({ o, repo }: { o: OptionDef; repo: string | null }) {
  const settings = useStore((s) => s.settings)!;
  const value = getPath(scopeRoot(settings, o.scope, repo), o.path);
  const save = (v: unknown) => setSetting(o.scope, o.path, v, o.scope === "repo" ? repo : null);
  const c = o.control;
  let control: React.ReactNode;
  switch (c.kind) {
    case "switch":
      control = <Switch checked={!!value} onCheckedChange={(v) => save(v)} aria-label={o.label} />;
      break;
    case "select":
      control = (
        <NativeSelect value={String(value)} onChange={(e) => save(c.numeric ? Number(e.target.value) : e.target.value)} aria-label={o.label}>
          {c.options.map((x) => (
            <NativeSelectOption key={x.value} value={x.value}>
              {x.label}
            </NativeSelectOption>
          ))}
        </NativeSelect>
      );
      break;
    case "number":
      control = (
        <>
          <DraftInput
            type="number"
            className="w-28 text-right tabular"
            value={String(value)}
            onCommit={(v) => {
              const n = Number(v);
              const step = c.step && c.step < 1 ? c.step : 1;
              save(Number.isFinite(n) ? Math.min(c.max, Math.max(c.min, Number((Math.round(n / step) * step).toFixed(2)))) : value);
            }}
          />
          {c.suffix && <span className="text-muted-foreground">{c.suffix}</span>}
        </>
      );
      break;
    case "text":
      control = <DraftInput mono={c.mono} placeholder={c.placeholder} value={String(value ?? "")} onCommit={save} />;
      break;
    case "file":
      control = (
        <>
          <DraftInput mono placeholder={c.placeholder} value={String(value ?? "")} onCommit={save} />
          <Button
            variant="outline"
            onClick={async () => {
              const f = (await open({ title: c.title, filters: c.extensions.length ? [{ name: c.title, extensions: c.extensions }] : undefined })) as string | null;
              if (f) save(f);
            }}
          >
            Browse
          </Button>
        </>
      );
      break;
  }
  return (
    <Row label={o.label} help={o.help}>
      {control}
    </Row>
  );
}

function Rows({ tab, repo }: { tab: PrefTab; repo: string | null }) {
  const settings = useStore((s) => s.settings)!;
  const list = OPTIONS.filter((o) => o.tab === tab && (!o.when || o.when(settings)));
  const git = GIT_OPTIONS.filter((o) => o.tab === tab && gitOptionShown(o, repo));
  if (list.length === 0 && git.length === 0) return null;
  return (
    <section>
      {list.map((o) => (
        <OptionRow key={`${o.scope}:${o.path}`} o={o} repo={repo} />
      ))}
      {git.map((o) => (
        <GitConfigRow key={o.key} o={o} repo={repo} />
      ))}
    </section>
  );
}

function GitInfoLine() {
  const info = useStore((s) => s.appInfo);
  if (!info) return null;
  return <p className="mt-1 text-[12px] text-muted-foreground">{info.git ? `Using ${info.git.path} (${info.git.version}).` : info.gitError}</p>;
}

function TabBody({ tab, repo }: { tab: PrefTab; repo: string | null }) {
  const settings = useStore((s) => s.settings)!;
  switch (tab) {
    case "general":
      return (
        <>
          <Rows tab="general" repo={repo} />
          <GitInfoLine />
        </>
      );
    case "profiles":
      return (
        <>
          <Rows tab="profiles" repo={repo} />
          <div className="mt-4">
            <ProfilesPanel />
          </div>
        </>
      );
    case "ssh":
      return (
        <>
          <Rows tab="ssh" repo={repo} />
          <SshKeyPanel />
        </>
      );
    case "signing":
      return (
        <>
          <Rows tab="signing" repo={repo} />
          <SigningKeyPanel />
        </>
      );
    case "repo-commit":
      return (
        <>
          <Rows tab="repo-commit" repo={repo} />
          {repo && <TemplateEditor repo={repo} />}
        </>
      );
    case "tools":
      return <ToolsPanel repo={repo} />;
    case "ui":
      return (
        <>
          <section className="border-b pb-4">
            <div className="mb-2 font-medium">Theme</div>
            <ThemePicker value={settings.themeId} onPick={(id) => void setSetting("app", "themeId", id)} />
          </section>
          <Rows tab="ui" repo={repo} />
        </>
      );
    case "notifications":
      return (
        <>
          <Rows tab="notifications" repo={repo} />
          <Button variant="outline" className="mt-3" disabled={!settings.notify.desktop} onClick={() => api.notifyDesktop("GitBerserker", "Notifications reach you here.", true)}>
            <BellIcon /> Send a test notification
          </Button>
        </>
      );
    case "keys":
      return <KeysPanel />;
    case "integrations":
      return <IntegrationsPanel />;
    case "updates":
      return (
        <>
          <UpdatesPanel />
          <Rows tab="updates" repo={repo} />
        </>
      );
    case "agents":
      return (
        <>
          <AgentPanel />
          <Rows tab="agents" repo={repo} />
          <AgentStatus />
        </>
      );
    case "repo-gitflow":
      return repo ? (
        <>
          <RepoGitflow repo={repo} />
          <h3 className="mt-6 mb-1 font-semibold">Start and finish</h3>
          <p className="text-[12px] text-muted-foreground">Starting choices of the start and finish dialogs, for every repository using this profile.</p>
          <Rows tab="repo-gitflow" repo={repo} />
        </>
      ) : null;
    case "repo-lfs":
      return repo ? <RepoLfs repo={repo} /> : null;
    case "repo-sparse":
      return repo ? <RepoSparse repo={repo} /> : null;
    default:
      return <Rows tab={tab} repo={repo} />;
  }
}

function SearchResults({ query, repo, go }: { query: string; repo: string | null; go: (t: PrefTab) => void }) {
  const settings = useStore((s) => s.settings)!;
  const tabs = [...APP_TABS, ...(repo ? REPO_TABS : [])];
  const q = query.trim().toLowerCase();
  const tabIds = new Set(tabs.map((t) => t.id));
  const hits = OPTIONS.filter((o) => tabIds.has(o.tab) && (o.scope !== "repo" || repo) && (!o.when || o.when(settings)) && matches(o, query));
  const gitHits = GIT_OPTIONS.filter((o) => tabIds.has(o.tab) && gitOptionShown(o, repo) && matchesGit(o, query));
  const hasHit = (id: PrefTab) => hits.some((h) => h.tab === id) || gitHits.some((h) => h.tab === id);
  const tabHits = tabs.filter((t) => `${t.label} ${t.keywords ?? ""}`.toLowerCase().includes(q) && !hasHit(t.id));
  if (hits.length === 0 && gitHits.length === 0 && tabHits.length === 0) return <p className="text-muted-foreground">No preference matches “{query.trim()}”.</p>;
  return (
    <div className="grid gap-5">
      {tabs
        .filter((t) => hasHit(t.id))
        .map((t) => (
          <section key={t.id}>
            <button className="mb-1 text-[12px] font-semibold text-muted-foreground hover:text-foreground" onClick={() => go(t.id)}>
              {t.label}
            </button>
            {hits
              .filter((h) => h.tab === t.id)
              .map((o) => (
                <OptionRow key={`${o.scope}:${o.path}`} o={o} repo={repo} />
              ))}
            {gitHits
              .filter((h) => h.tab === t.id)
              .map((o) => (
                <GitConfigRow key={o.key} o={o} repo={repo} />
              ))}
          </section>
        ))}
      {tabHits.length > 0 && (
        <section>
          <div className="mb-1 text-[12px] font-semibold text-muted-foreground">Pages</div>
          {tabHits.map((t) => (
            <button key={t.id} className="block py-1 text-left text-brand hover:underline" onClick={() => go(t.id)}>
              {t.label}
            </button>
          ))}
        </section>
      )}
    </div>
  );
}

export function PreferencesView({ initialTab, onClose }: { initialTab?: PrefTab; onClose: () => void }) {
  const settings = useStore((s) => s.settings);
  const info = useStore((s) => s.appInfo);
  const repo = useStore((s) => s.active);
  const [tab, setTab] = useState<PrefTab>(initialTab ?? "general");
  const [query, setQuery] = useState("");
  const isRepoTab = tab.startsWith("repo-");
  const current = isRepoTab && !repo ? "general" : tab;
  const title = useMemo(() => [...APP_TABS, ...REPO_TABS].find((t) => t.id === current)?.label ?? "", [current]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape" && !document.querySelector("[role=dialog], [role=menu]")) onClose();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);

  if (!settings) return null;
  const go = (t: PrefTab) => {
    setTab(t);
    setQuery("");
  };
  const navItem = (t: { id: PrefTab; label: string }) => (
    <button
      key={t.id}
      className={cn("flex h-8 w-full items-center rounded-md px-2.5 text-left", current === t.id && !query ? "bg-row-selected font-medium text-foreground" : "text-muted-foreground hover:bg-row-hover hover:text-foreground")}
      onClick={() => go(t.id)}
    >
      {t.label}
    </button>
  );

  return (
    <div className="fixed inset-x-0 top-10 bottom-0 z-30 flex bg-app text-[13px]" role="region" aria-label="Preferences">
      <nav className="flex w-60 shrink-0 flex-col border-r bg-panel">
        <div className="flex h-12 shrink-0 items-center gap-2 border-b px-3">
          <img src="/logo-small.svg" alt="" className="size-6" />
          <span className="font-semibold">Preferences</span>
        </div>
        <div className="p-2">
          <div className="flex h-8 items-center gap-2 rounded-md border bg-app px-2">
            <SearchIcon className="size-3.5 text-muted-foreground" />
            <input autoFocus className="min-w-0 flex-1 bg-transparent outline-none placeholder:text-muted-foreground" placeholder="Search preferences" value={query} onChange={(e) => setQuery(e.target.value)} />
          </div>
        </div>
        <div className="min-h-0 flex-1 overflow-auto px-2 pb-2">
          {APP_TABS.map(navItem)}
          {repo && (
            <>
              <div className="mt-4 mb-1 truncate px-2.5 text-[11.5px] text-muted-foreground" title={repo}>
                Repository: {repoName(repo)}
              </div>
              {REPO_TABS.map(navItem)}
            </>
          )}
        </div>
        <p className="border-t p-3 text-[11px] leading-snug text-muted-foreground">
          Saved as you change them, in <span className="break-all font-mono">{info?.configDir}</span>. No telemetry, accounts or licence checks.
        </p>
      </nav>
      <main className="flex min-w-0 flex-1 flex-col">
        <header className="flex h-12 shrink-0 items-center border-b px-6">
          <h2 className="text-[15px] font-semibold">{query.trim() ? "Search" : isRepoTab && repo ? `${title} · ${repoName(repo)}` : title}</h2>
          <Button variant="ghost" className="ml-auto" onClick={onClose}>
            <XIcon /> Close
          </Button>
        </header>
        <div className="min-h-0 flex-1 overflow-auto">
          <div className="mx-auto max-w-3xl px-6 py-4">{query.trim() ? <SearchResults query={query} repo={repo} go={go} /> : <TabBody tab={current} repo={repo} />}</div>
        </div>
      </main>
    </div>
  );
}
