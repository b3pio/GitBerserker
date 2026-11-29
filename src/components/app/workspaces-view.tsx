import { useEffect, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { open } from "@tauri-apps/plugin-dialog";
import { toast } from "sonner";
import { ArrowLeftIcon, DownloadCloudIcon, FolderPlusIcon, PlusIcon, RefreshCwIcon, Trash2Icon, XIcon } from "lucide-react";
import { cn } from "cn";
import { Button } from "@/components/ui/button";
import { Spinner } from "@/components/ui/spinner";
import { api, errorMessage } from "@/lib/api";
import { promptText } from "@/lib/actions";
import { openRepo } from "@/lib/repo-actions";
import { useStore } from "@/lib/store";
import { relTime } from "@/lib/format";
import type { BulkResult, Workspace } from "@/lib/types";

export function WorkspacesView() {
  const setHome = useStore((s) => s.setHome);
  const store = useQuery({ queryKey: ["workspaces"], queryFn: api.workspacesGet });
  const [list, setList] = useState<Workspace[]>([]);
  const [current, setCurrent] = useState<string | null>(null);
  const [results, setResults] = useState<Record<string, BulkResult>>({});
  const [busy, setBusy] = useState<string | null>(null);

  useEffect(() => {
    if (store.data) {
      setList(store.data.workspaces);
      setCurrent((c) => c ?? store.data.workspaces[0]?.id ?? null);
    }
  }, [store.data]);

  const save = async (next: Workspace[]) => {
    setList(next);
    try {
      await api.workspacesSave({ workspaces: next });
    } catch (e) {
      toast.error("Workspaces were not saved", { description: errorMessage(e) });
    }
  };
  const ws = list.find((w) => w.id === current) ?? null;
  const summaries = useQuery({ queryKey: ["wsSummary", ws?.repos], queryFn: () => api.workspaceSummaries(ws!.repos), enabled: !!ws && ws.repos.length > 0 });

  const create = async () => {
    const name = await promptText({ title: "New workspace", label: "Name", initial: "", confirm: "Create" });
    if (!name) return;
    const w = { id: crypto.randomUUID(), name, repos: [] };
    await save([...list, w]);
    setCurrent(w.id);
  };
  const addRepo = async () => {
    if (!ws) return;
    const dir = (await open({ directory: true, multiple: true, title: "Add repositories" })) as string[] | string | null;
    const dirs = Array.isArray(dir) ? dir : dir ? [dir] : [];
    if (!dirs.length) return;
    await save(list.map((w) => (w.id === ws.id ? { ...w, repos: [...new Set([...w.repos, ...dirs])] } : w)));
  };
  const bulk = async (action: "fetch" | "pullFfOnly") => {
    if (!ws) return;
    setBusy(action);
    try {
      const r = await api.workspaceBulk(ws.repos, action);
      setResults(Object.fromEntries(r.map((x) => [x.path, x])));
      const failed = r.filter((x) => !x.ok).length;
      if (failed) toast.warning(`${failed} of ${r.length} repositories failed`);
      else toast.success(action === "fetch" ? "Fetched every repository" : "Pulled every repository");
      summaries.refetch();
    } catch (e) {
      toast.error("Bulk action failed", { description: errorMessage(e) });
    } finally {
      setBusy(null);
    }
  };

  return (
    <div className="flex min-h-0 flex-1">
      <div className="flex w-60 shrink-0 flex-col border-r bg-panel">
        <button className="flex h-10 items-center gap-2 border-b px-3 text-muted-foreground hover:text-foreground" onClick={() => setHome("start")}>
          <ArrowLeftIcon className="size-4" /> Start page
        </button>
        <div className="flex items-center justify-between px-3 py-2">
          <span className="font-semibold">Workspaces</span>
          <button className="rounded p-0.5 text-muted-foreground hover:text-brand" title="New workspace" onClick={create}>
            <PlusIcon className="size-4" />
          </button>
        </div>
        {list.length === 0 && <p className="px-3 text-muted-foreground">Group repositories you work on together, then fetch, pull and check them in one place.</p>}
        {list.map((w) => (
          <button key={w.id} className={cn("flex items-center gap-2 px-3 py-1.5 text-left hover:bg-row-hover", w.id === current && "bg-row-selected text-brand")} onClick={() => setCurrent(w.id)}>
            <span className="flex-1 truncate">{w.name}</span>
            <span className="text-[11px] text-muted-foreground">{w.repos.length}</span>
          </button>
        ))}
      </div>
      <div className="flex min-w-0 flex-1 flex-col">
        {!ws ? (
          <div className="flex flex-1 items-center justify-center">
            <Button onClick={create}>
              <PlusIcon /> Create a workspace
            </Button>
          </div>
        ) : (
          <>
            <div className="flex h-12 shrink-0 items-center gap-2 border-b px-4">
              <span className="text-[15px] font-semibold">{ws.name}</span>
              <span className="text-muted-foreground">{ws.repos.length} repositories</span>
              <div className="ml-auto flex items-center gap-1.5">
                <Button size="sm" variant="outline" onClick={addRepo}>
                  <FolderPlusIcon /> Add repositories
                </Button>
                <Button size="sm" variant="outline" disabled={!!busy || ws.repos.length === 0} onClick={() => bulk("fetch")}>
                  {busy === "fetch" ? <Spinner /> : <RefreshCwIcon />} Fetch all
                </Button>
                <Button size="sm" variant="outline" disabled={!!busy || ws.repos.length === 0} onClick={() => bulk("pullFfOnly")}>
                  {busy === "pullFfOnly" ? <Spinner /> : <DownloadCloudIcon />} Pull all (fast-forward)
                </Button>
                <Button
                  size="icon-sm"
                  variant="ghost"
                  title="Delete workspace"
                  onClick={async () => {
                    await save(list.filter((w) => w.id !== ws.id));
                    setCurrent(null);
                  }}
                >
                  <Trash2Icon />
                </Button>
              </div>
            </div>
            <div className="min-h-0 flex-1 overflow-auto">
              <table className="w-full text-[12.5px]">
                <thead className="sticky top-0 bg-app text-left text-[11.5px] text-muted-foreground">
                  <tr className="border-b">
                    <th className="px-4 py-1.5 font-medium">Repository</th>
                    <th className="px-2 py-1.5 font-medium">Branch</th>
                    <th className="px-2 py-1.5 font-medium">Ahead / behind</th>
                    <th className="px-2 py-1.5 font-medium">Changes</th>
                    <th className="px-2 py-1.5 font-medium">Last commit</th>
                    <th className="px-2 py-1.5 font-medium">Last action</th>
                    <th />
                  </tr>
                </thead>
                <tbody>
                  {ws.repos.map((p) => {
                    const s = summaries.data?.find((x) => x.path === p);
                    const r = results[p];
                    return (
                      <tr key={p} className="border-b hover:bg-row-hover">
                        <td className="px-4 py-1.5">
                          <button className="text-left" onClick={() => openRepo(p)}>
                            <div className="font-semibold hover:text-brand">{s?.name ?? p.split(/[\\/]/).pop()}</div>
                            <div className="font-mono text-[11px] text-muted-foreground">{p}</div>
                          </button>
                        </td>
                        <td className="px-2 py-1.5">{s ? (s.error ? <span className="text-del">{s.error}</span> : (s.branch ?? (s.detached ? "detached" : "-"))) : <Spinner className="size-3.5" />}</td>
                        <td className="px-2 py-1.5 tabular">
                          {s && !s.error && (
                            <>
                              <span className={s.ahead ? "text-add" : "text-muted-foreground"}>↑{s.ahead}</span> <span className={s.behind ? "text-mod" : "text-muted-foreground"}>↓{s.behind}</span>
                              {!s.upstream && <span className="ml-1 text-[11px] text-muted-foreground">no upstream</span>}
                            </>
                          )}
                        </td>
                        <td className="px-2 py-1.5 tabular">
                          {s && !s.error && (
                            <span className={s.conflicts ? "text-conflict" : s.changes ? "text-foreground" : "text-muted-foreground"}>
                              {s.conflicts ? `${s.conflicts} conflicted` : s.changes ? s.changes : "clean"}
                              {s.stashes ? <span className="ml-1 text-[11px] text-muted-foreground">{s.stashes} stashed</span> : null}
                            </span>
                          )}
                        </td>
                        <td className="max-w-80 px-2 py-1.5">
                          {s && !s.error && (
                            <div className="truncate" title={s.lastCommitSubject}>
                              <span className="text-muted-foreground">{relTime(s.lastCommitTime)}</span> {s.lastCommitSubject}
                            </div>
                          )}
                        </td>
                        <td className={cn("max-w-64 truncate px-2 py-1.5 text-[11.5px]", r ? (r.ok ? "text-add" : "text-del") : "")} title={r?.message}>
                          {r?.message}
                        </td>
                        <td className="px-2">
                          <button className="rounded p-1 text-muted-foreground hover:text-del" title="Remove from workspace" onClick={() => save(list.map((w) => (w.id === ws.id ? { ...w, repos: w.repos.filter((x) => x !== p) } : w)))}>
                            <XIcon className="size-3.5" />
                          </button>
                        </td>
                      </tr>
                    );
                  })}
                </tbody>
              </table>
              {ws.repos.length === 0 && <p className="p-4 text-muted-foreground">Add the repositories that belong to this workspace.</p>}
            </div>
          </>
        )}
      </div>
    </div>
  );
}
