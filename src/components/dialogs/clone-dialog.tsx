import { useEffect, useMemo, useState } from "react";
import { useIsFetching, useQuery, useQueryClient } from "@tanstack/react-query";
import { homeDir } from "@tauri-apps/api/path";
import { BookIcon, GitForkIcon, LockIcon, RefreshCwIcon } from "lucide-react";
import { toast } from "sonner";
import { cn } from "cn";
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { NativeSelect, NativeSelectOption } from "@/components/ui/native-select";
import { Progress } from "@/components/ui/progress";
import { Spinner } from "@/components/ui/spinner";
import { pickFolder } from "@/components/dialogs/clone-init";
import { api, errorMessage } from "@/lib/api";
import { GIT_AUTH_KEY, PROVIDER_NAME, useConnections } from "@/lib/hosting";
import { IS_WINDOWS } from "@/lib/platform";
import { activateTab, parentFolder } from "@/lib/repo-actions";
import { setSetting, useProfile } from "@/lib/settings";
import { useStore } from "@/lib/store";
import type { AccountRepo, Connection, Provider } from "@/lib/types";

const CAP = 1000;

function repoNameFromUrl(url: string) {
  const m = url.trim().replace(/\/+$/, "").match(/([^/\\:]+?)(\.git)?$/);
  return m ? m[1] : "";
}

function joinPath(parent: string, name: string) {
  const p = parent.replace(/[\\/]+$/, "");
  const sep = p.includes("\\") || (IS_WINDOWS && !p.includes("/")) ? "\\" : "/";
  return `${p}${sep}${name}`;
}

/** `@user - GitHub.com`, with the server and the service for the self-hosted ones. */
function accountLabel(c: Connection) {
  const where =
    c.provider === "github" && c.host === "github.com"
      ? "GitHub.com"
      : c.provider === "gitlab"
        ? "GitLab.com"
        : c.provider === "bitbucket"
          ? "Bitbucket.org"
          : `${c.host} (${PROVIDER_NAME[c.provider]})`;
  return c.user ? `@${c.user} - ${where}` : where;
}

type Source = Provider | "url";

const reposKey = (c: Connection) => ["account-repos", c.provider, c.host, c.user];

function RepoList({ account, filter, selected, onSelect, onPick }: { account: Connection; filter: string; selected: AccountRepo | null; onSelect: (r: AccountRepo) => void; onPick: (r: AccountRepo) => void }) {
  const setDialog = useStore((s) => s.setDialog);
  const repos = useQuery({
    queryKey: reposKey(account),
    queryFn: () => api.accountRepos(account.provider),
    staleTime: 5 * 60_000,
    retry: false,
  });
  const shown = useMemo(() => {
    const q = filter.trim().toLowerCase();
    const all = repos.data ?? [];
    return q ? all.filter((r) => `${r.owner}/${r.name}`.toLowerCase().includes(q) || r.description.toLowerCase().includes(q)) : all;
  }, [repos.data, filter]);

  return (
    <div className="grid gap-1">
      <div className="h-64 overflow-y-auto rounded-md border">
        {repos.isFetching && !repos.data ? (
          <div className="flex h-full items-center justify-center gap-2 text-muted-foreground">
            <Spinner /> Loading repositories
          </div>
        ) : repos.error ? (
          <div className="flex h-full flex-col items-center justify-center gap-2 px-6 text-center">
            <p className="text-[12.5px] text-del">{errorMessage(repos.error)}</p>
            <Button size="sm" variant="outline" onClick={() => setDialog({ kind: "settings", tab: "integrations" })}>
              Open Git Integrations
            </Button>
          </div>
        ) : shown.length === 0 ? (
          <div className="flex h-full items-center justify-center text-muted-foreground">{filter.trim() ? "Nothing matches." : "This account has no repositories to clone."}</div>
        ) : (
          <ul className="py-1">
            {shown.map((r) => {
              const key = `${r.owner}/${r.name}`;
              const on = selected?.cloneUrl === r.cloneUrl;
              const Icon = r.fork ? GitForkIcon : BookIcon;
              return (
                <li key={r.cloneUrl}>
                  <button
                    className={cn("flex w-full items-center gap-2 px-3 py-1.5 text-left text-[13px] hover:bg-row-hover", on && "bg-row-selected")}
                    title={r.description || key}
                    onClick={() => onSelect(r)}
                    onDoubleClick={() => onPick(r)}
                  >
                    <Icon className="size-3.5 shrink-0 text-muted-foreground" aria-label={r.fork ? "Fork" : undefined} />
                    <span className="min-w-0 flex-1 truncate">
                      {r.owner && <span className="text-muted-foreground">{r.owner}/</span>}
                      <span className="font-medium">{r.name}</span>
                    </span>
                    {r.private && <LockIcon className="size-3 shrink-0 text-muted-foreground" aria-label="Private" />}
                  </button>
                </li>
              );
            })}
          </ul>
        )}
      </div>
      {repos.data && (
        <p className="text-[11.5px] text-muted-foreground">
          {shown.length === repos.data.length ? `${repos.data.length} repositories` : `${shown.length} of ${repos.data.length} repositories`}
          {repos.data.length >= CAP && `; only the first ${CAP} are listed, so give the URL for others`}
        </p>
      )}
    </div>
  );
}

/** Clones from a connected account's repositories, or from a URL, and opens the clone in a tab. */
export function CloneDialog({ onClose }: { onClose: () => void }) {
  const profile = useProfile();
  const connections = useConnections();
  const accounts = (connections.data ?? []).filter((c) => c.connected);
  const [source, setSource] = useState<Source | null>(null);
  const chosen: Source = source ?? accounts[0]?.provider ?? "url";
  const account = chosen === "url" ? null : (accounts.find((c) => c.provider === chosen) ?? null);

  const [url, setUrl] = useState("");
  const [filter, setFilter] = useState("");
  const [selected, setSelected] = useState<AccountRepo | null>(null);
  const [base, setBase] = useState(profile?.repoInit.clonePath || profile?.repoInit.lastPath || "");
  const [typedPath, setTypedPath] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (base) return;
    homeDir()
      .then((h) => setBase((b) => b || h))
      .catch(() => {});
  }, []);

  const name = account ? (selected?.name ?? "") : repoNameFromUrl(url);
  const cloneUrl = account ? (selected?.cloneUrl ?? "") : url.trim();
  const dest = typedPath ?? (name && base ? joinPath(base, name) : "");
  const op = useStore((s) => (busy && dest ? s.ops.find((o) => o.repo === dest) : undefined));

  /** A new repository keeps the folder the typed path was in. */
  const retarget = () => {
    if (typedPath) setBase(parentFolder(typedPath) || base);
    setTypedPath(null);
    setError(null);
  };

  const changeSource = (s: Source) => {
    setSource(s);
    setSelected(null);
    setFilter("");
    retarget();
  };

  const choose = async () => {
    const picked = await pickFolder("Clone into", typedPath ? parentFolder(typedPath) : base);
    if (!picked) return;
    setBase(picked);
    setTypedPath(null);
  };

  const go = async (target = dest, from = cloneUrl) => {
    if (!target || !from || busy) return;
    setBusy(true);
    setError(null);
    try {
      const opened = await api.cloneRepo(from, target, account?.provider ?? null);
      useStore.getState().openTab(opened.key);
      await activateTab(opened.key);
      toast.success(`Cloned ${opened.info.name}`);
      await setSetting("profile", "repoInit.lastPath", parentFolder(target));
      onClose();
    } catch (e) {
      setError(errorMessage(e));
    } finally {
      setBusy(false);
    }
  };

  const cancel = () => {
    if (op) void api.cancelOp(op.op);
    else if (!busy) onClose();
  };

  return (
    <Dialog open onOpenChange={(o) => !o && !busy && onClose()}>
      <DialogContent className="sm:max-w-xl">
        <DialogHeader>
          <DialogTitle>Clone a repository</DialogTitle>
          <DialogDescription>
            {account
              ? profile?.integrations[GIT_AUTH_KEY[account.provider]]
                ? `git signs in with your ${PROVIDER_NAME[account.provider]} connection, for the clone and for fetch and push later, so nothing asks for a password.`
                : `The clone signs in with your ${PROVIDER_NAME[account.provider]} connection. Fetch and push later use your own credential helper, unless you turn on Use this connection for git over HTTPS under Preferences, Git Integrations.`
              : "Over HTTPS, connections with Use this connection for git over HTTPS on sign in for git; anything else uses Git Credential Manager or your SSH agent, as on the command line."}
          </DialogDescription>
        </DialogHeader>
        <div className="grid gap-3">
          <label className="grid gap-1">
            <span className="text-[12px] text-muted-foreground">From</span>
            <NativeSelect className="w-full" value={chosen} disabled={busy} onChange={(e) => changeSource(e.target.value as Source)}>
              {accounts.map((c) => (
                <NativeSelectOption key={c.provider} value={c.provider}>
                  {accountLabel(c)}
                </NativeSelectOption>
              ))}
              <NativeSelectOption value="url">URL</NativeSelectOption>
            </NativeSelect>
          </label>
          {account ? (
            <AccountPicker
              account={account}
              filter={filter}
              setFilter={setFilter}
              selected={selected}
              busy={busy}
              onSelect={(r) => {
                setSelected(r);
                retarget();
              }}
              onPick={(r) => {
                setSelected(r);
                retarget();
                const target = typedPath ? joinPath(parentFolder(typedPath) || base, r.name) : base ? joinPath(base, r.name) : "";
                void go(target, r.cloneUrl);
              }}
            />
          ) : (
            <>
              <label className="grid gap-1">
                <span className="text-[12px] text-muted-foreground">URL</span>
                <Input
                  autoFocus
                  className="font-mono"
                  placeholder="https://github.com/owner/repo.git"
                  value={url}
                  disabled={busy}
                  onChange={(e) => {
                    setUrl(e.target.value);
                    retarget();
                  }}
                />
              </label>
              {accounts.length === 0 && connections.data && (
                <p className="text-[12px] text-muted-foreground">
                  Connect GitHub, GitLab, Bitbucket or Azure DevOps under Preferences, Git Integrations, to pick from your repositories here.
                </p>
              )}
            </>
          )}
          <label className="grid gap-1">
            <span className="text-[12px] text-muted-foreground">Local path</span>
            <div className="flex gap-2">
              <Input
                className="font-mono"
                value={dest}
                disabled={busy}
                placeholder={base ? joinPath(base, "repository") : "Choose a folder"}
                onChange={(e) => {
                  setTypedPath(e.target.value);
                  setError(null);
                }}
              />
              <Button variant="outline" disabled={busy} onClick={choose}>
                Choose…
              </Button>
            </div>
          </label>
          {busy && (
            <div className="grid gap-1">
              <div className="flex items-center gap-2 text-[12px] text-muted-foreground">
                <Spinner className="size-3.5" />
                <span className="truncate">{op?.progress?.phase || "Cloning"}</span>
                {op?.progress?.percent != null && <span className="ml-auto font-mono tabular-nums">{op.progress.percent}%</span>}
              </div>
              <Progress value={op?.progress?.percent ?? null} />
            </div>
          )}
          {error && <p className="text-[12.5px] whitespace-pre-wrap text-del">{error}</p>}
        </div>
        <DialogFooter>
          <Button variant="outline" disabled={busy && !op} onClick={cancel}>
            Cancel
          </Button>
          <Button disabled={busy || !cloneUrl || !dest} onClick={() => go()}>
            {busy ? "Cloning…" : "Clone"}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

function AccountPicker({
  account,
  filter,
  setFilter,
  selected,
  busy,
  onSelect,
  onPick,
}: {
  account: Connection;
  filter: string;
  setFilter: (v: string) => void;
  selected: AccountRepo | null;
  busy: boolean;
  onSelect: (r: AccountRepo) => void;
  onPick: (r: AccountRepo) => void;
}) {
  const qc = useQueryClient();
  const key = reposKey(account);
  const refreshing = useIsFetching({ queryKey: key }) > 0;
  return (
    <div className={cn("grid gap-2", busy && "pointer-events-none opacity-60")}>
      <div className="flex gap-2">
        <Input autoFocus placeholder="Filter repositories" value={filter} onChange={(e) => setFilter(e.target.value)} />
        <Button
          variant="outline"
          size="icon"
          title="Refresh the list"
          aria-label="Refresh the list"
          onClick={() => void qc.invalidateQueries({ queryKey: key })}
        >
          <RefreshCwIcon className={cn("size-4", refreshing && "animate-spin")} />
        </Button>
      </div>
      <RepoList account={account} filter={filter} selected={selected} onSelect={onSelect} onPick={onPick} />
    </div>
  );
}
