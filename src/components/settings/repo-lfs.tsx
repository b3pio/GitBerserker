import { useState } from "react";
import { DownloadIcon, LockIcon, RefreshCwIcon, Trash2Icon, UnlockIcon, XIcon } from "lucide-react";
import { cn } from "cn";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs";
import { confirmAction, run } from "@/lib/actions";
import { api, errorMessage } from "@/lib/api";
import { bytes, plural, relTime } from "@/lib/format";
import { useLfsFiles, useLfsInfo, useLfsLocks, useLfsPatterns } from "@/lib/queries";
import type { LfsFile } from "@/lib/types";

const fileState = (f: LfsFile) => (f.checkedOut ? "Here" : f.downloaded ? "In the store, pointer in the folder" : "Not downloaded");

/** Git LFS for one repository: tracked patterns, file states, transfers and locks. */
export function RepoLfs({ repo }: { repo: string }) {
  const info = useLfsInfo(repo);
  const ready = !!info.data?.installed;
  const patterns = useLfsPatterns(repo, ready);
  const files = useLfsFiles(repo, ready);

  if (!info.data) return <p className="text-muted-foreground">{info.error ? errorMessage(info.error) : "Loading…"}</p>;
  if (!ready) {
    return <p className="text-muted-foreground">Git LFS is not installed. Install it (it ships with Git for Windows), then open this panel again.</p>;
  }
  const setUp = info.data.hooks && info.data.filter;
  const tracked = (patterns.data ?? []).filter((p) => !p.excluded);
  const list = files.data ?? [];
  const pointers = list.filter((f) => !f.checkedOut).length;

  return (
    <div className="grid gap-3">
      <div className="flex flex-wrap items-center gap-2 text-[12.5px]">
        <span className="font-medium">Git LFS {info.data.version}</span>
        <span className={cn("text-muted-foreground", !setUp && "text-conflict")}>
          {setUp ? "· set up in this repository" : "· the filter or the push hook is missing here, so large files would be committed as they are"}
        </span>
        {!setUp && (
          <Button size="sm" variant="outline" className="ml-auto" onClick={() => run(repo, "Set up Git LFS", () => api.lfsInstall(repo), { success: "Git LFS is set up for this repository" })}>
            Set up here
          </Button>
        )}
      </div>
      <Tabs defaultValue="patterns">
        <TabsList variant="line">
          <TabsTrigger value="patterns">Patterns {tracked.length > 0 && <span className="text-muted-foreground tabular">{tracked.length}</span>}</TabsTrigger>
          <TabsTrigger value="files">Files {list.length > 0 && <span className="text-muted-foreground tabular">{list.length}</span>}</TabsTrigger>
          <TabsTrigger value="locks">Locks</TabsTrigger>
        </TabsList>
        <TabsContent value="patterns">
          <Patterns repo={repo} />
        </TabsContent>
        <TabsContent value="files" className="grid gap-2">
          <div className="flex flex-wrap gap-1.5">
            <Button size="sm" variant="outline" onClick={() => run(repo, "LFS fetch", () => api.lfsFetch(repo), { success: (r) => String(r || "Fetched") })}>
              <DownloadIcon /> Fetch
            </Button>
            <Button size="sm" variant="outline" onClick={() => run(repo, "LFS pull", () => api.lfsPull(repo), { success: "Downloaded and checked out" })}>
              Pull
            </Button>
            <Button size="sm" variant="outline" disabled={pointers === 0} onClick={() => run(repo, "LFS checkout", () => api.lfsCheckout(repo), { success: "Pointers replaced with content" })}>
              Check out {pointers > 0 && plural(pointers, "pointer")}
            </Button>
            <Button size="sm" variant="ghost" className="ml-auto" onClick={() => prune(repo)}>
              <Trash2Icon /> Prune old objects
            </Button>
          </div>
          {list.length === 0 ? (
            <p className="text-muted-foreground">{files.isLoading ? "Loading…" : "No LFS files in this commit."}</p>
          ) : (
            <div className="max-h-72 overflow-auto rounded-md border">
              {list.map((f) => (
                <div key={f.path} className="flex items-center gap-2 border-b px-2 py-1 text-[12.5px] last:border-b-0" title={f.oid}>
                  <span className="min-w-0 flex-1 truncate font-mono">{f.path}</span>
                  <span className="shrink-0 text-muted-foreground tabular">{bytes(f.size)}</span>
                  <span className={cn("w-56 shrink-0 text-right text-[11.5px]", f.checkedOut ? "text-muted-foreground" : f.downloaded ? "text-conflict" : "text-del")}>{fileState(f)}</span>
                </div>
              ))}
            </div>
          )}
        </TabsContent>
        <TabsContent value="locks">
          <Locks repo={repo} />
        </TabsContent>
      </Tabs>
    </div>
  );
}

async function prune(repo: string) {
  let preview: string;
  try {
    preview = await api.lfsPrune(repo, { dryRun: true, verifyRemote: false });
  } catch (e) {
    await run(repo, "LFS prune", () => Promise.reject(e));
    return;
  }
  const c = await confirmAction({
    title: "Delete old LFS objects?",
    body: `${preview || "Nothing to prune."} Objects that are not pushed, or are needed by recent commits, are kept.`,
    confirm: "Prune",
    checkbox: "First ask the server whether it has each object",
    destructive: true,
  });
  if (c.ok) await run(repo, "LFS prune", () => api.lfsPrune(repo, { dryRun: false, verifyRemote: c.checked }), { success: (r) => String(r || "Pruned") });
}

function Patterns({ repo }: { repo: string }) {
  const patterns = useLfsPatterns(repo);
  const [text, setText] = useState("");
  const [lockable, setLockable] = useState(false);
  const [literal, setLiteral] = useState(false);
  const list = patterns.data ?? [];

  const track = async () => {
    const items = text.split(/[\n,]/).map((s) => s.trim()).filter(Boolean);
    if (items.length === 0) return;
    const ok = await run(repo, "Track with Git LFS", () => api.lfsTrack(repo, items, { lockable, literal }), {
      success: `Tracking ${items.length === 1 ? items[0] : plural(items.length, "pattern")}. Commit .gitattributes to share it.`,
    });
    if (ok !== undefined) setText("");
  };

  return (
    <div className="grid gap-2">
      <form
        className="flex flex-wrap items-center gap-2"
        onSubmit={(e) => {
          e.preventDefault();
          void track();
        }}
      >
        <Input className="min-w-48 flex-1 font-mono" placeholder="*.psd, assets/**/*.png" value={text} onChange={(e) => setText(e.target.value)} />
        <label className="flex items-center gap-1.5 text-[12.5px]">
          <input type="checkbox" checked={lockable} onChange={(e) => setLockable(e.target.checked)} /> Lockable
        </label>
        <label className="flex items-center gap-1.5 text-[12.5px]" title="Treat the text as exact file names; glob characters are escaped">
          <input type="checkbox" checked={literal} onChange={(e) => setLiteral(e.target.checked)} /> Exact names
        </label>
        <Button size="sm" type="submit" disabled={!text.trim()}>
          Track
        </Button>
      </form>
      {list.length === 0 ? (
        <p className="text-muted-foreground">{patterns.isLoading ? "Loading…" : "Nothing is tracked with Git LFS yet."}</p>
      ) : (
        <div className="max-h-64 overflow-auto rounded-md border">
          {list.map((p) => (
            <div key={`${p.source}\n${p.pattern}`} className="group flex items-center gap-2 border-b px-2 py-1 text-[12.5px] last:border-b-0">
              <span className="min-w-0 flex-1 truncate font-mono">{p.pattern}</span>
              {p.lockable && <span className="shrink-0 text-[11px] text-muted-foreground">lockable</span>}
              {p.excluded && <span className="shrink-0 text-[11px] text-conflict">excluded</span>}
              <span className="shrink-0 truncate text-[11px] text-muted-foreground">{p.source}</span>
              <button
                className="shrink-0 rounded p-0.5 text-muted-foreground opacity-0 group-hover:opacity-100 hover:bg-row-hover hover:text-foreground"
                title="Stop tracking this pattern"
                onClick={() => run(repo, "Stop tracking", () => api.lfsUntrack(repo, p.pattern, p.source), { success: `No longer tracking ${p.pattern}` })}
              >
                <XIcon className="size-3.5" />
              </button>
            </div>
          ))}
        </div>
      )}
      <p className="text-[11.5px] text-muted-foreground">Files that are already committed stay in normal git history; only new commits store matching files in LFS.</p>
    </div>
  );
}

function Locks({ repo }: { repo: string }) {
  const locks = useLfsLocks(repo);
  const [path, setPath] = useState("");
  const list = locks.data ?? [];

  const unlock = async (id: string, file: string, ours: boolean) => {
    if (!ours) {
      const c = await confirmAction({ title: `Break the lock on ${file}?`, body: "Someone else holds it. They may lose work if they push changes to it.", confirm: "Break lock", destructive: true });
      if (!c.ok) return;
    }
    await run(repo, "Unlock", () => api.lfsUnlock(repo, { id }, !ours), { success: `Unlocked ${file}` });
    await locks.refetch();
  };

  return (
    <div className="grid gap-2">
      <div className="flex flex-wrap items-center gap-2">
        <Button size="sm" variant="outline" onClick={() => locks.refetch()} disabled={locks.isFetching}>
          <RefreshCwIcon className={locks.isFetching ? "animate-spin" : undefined} /> {locks.data ? "Refresh" : "Check locks on the server"}
        </Button>
        <form
          className="ml-auto flex items-center gap-2"
          onSubmit={async (e) => {
            e.preventDefault();
            const ok = await run(repo, "Lock", () => api.lfsLock(repo, path.trim()), { success: `Locked ${path.trim()}` });
            if (ok !== undefined) {
              setPath("");
              await locks.refetch();
            }
          }}
        >
          <Input className="w-56 font-mono" placeholder="path/to/file.psd" value={path} onChange={(e) => setPath(e.target.value)} />
          <Button size="sm" type="submit" disabled={!path.trim()}>
            <LockIcon /> Lock
          </Button>
        </form>
      </div>
      {locks.error ? (
        <p className="text-del">{errorMessage(locks.error)}</p>
      ) : !locks.data ? (
        <p className="text-muted-foreground">Locks live on the LFS server, so they are only fetched when you ask.</p>
      ) : list.length === 0 ? (
        <p className="text-muted-foreground">No files are locked.</p>
      ) : (
        <div className="max-h-64 overflow-auto rounded-md border">
          {list.map((l) => (
            <div key={l.id} className="flex items-center gap-2 border-b px-2 py-1 text-[12.5px] last:border-b-0">
              <LockIcon className={cn("size-3.5 shrink-0", l.ours ? "text-brand" : "text-muted-foreground")} />
              <span className="min-w-0 flex-1 truncate font-mono">{l.path}</span>
              <span className="shrink-0 text-muted-foreground">{l.ours ? "you" : l.owner}</span>
              {l.lockedAt && <span className="shrink-0 text-[11px] text-muted-foreground">{relTime(Date.parse(l.lockedAt) / 1000)}</span>}
              <Button size="xs" variant="ghost" onClick={() => unlock(l.id, l.path, l.ours)}>
                <UnlockIcon /> {l.ours ? "Unlock" : "Break"}
              </Button>
            </div>
          ))}
        </div>
      )}
    </div>
  );
}
