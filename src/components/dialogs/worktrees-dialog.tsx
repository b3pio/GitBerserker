import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { open } from "@tauri-apps/plugin-dialog";
import { FolderOpenIcon, LockIcon, Trash2Icon, UnlockIcon } from "lucide-react";
import { Dialog, DialogContent, DialogDescription, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { api } from "@/lib/api";
import { confirmAction, run } from "@/lib/actions";
import { openRepo } from "@/lib/repo-actions";
import { short } from "@/lib/format";
import { branchNameProblem } from "./branch-tag";

export function WorktreesDialog({ repo, onClose }: { repo: string; onClose: () => void }) {
  const refs = useQuery({ queryKey: ["refs", repo], queryFn: () => api.refs(repo) });
  const list = refs.data?.worktrees ?? [];
  const [path, setPath] = useState("");
  const [start, setStart] = useState("HEAD");
  const [branch, setBranch] = useState("");
  const problem = branchNameProblem(branch);

  const add = async () => {
    await run(repo, "Add worktree", () => api.worktreeAdd(repo, path.trim(), start.trim() || "HEAD", branch.trim() || null, !branch.trim() && !isBranch(start)), {
      success: `Worktree created at ${path}`,
      parts: ["refs"],
    });
    setPath("");
    setBranch("");
  };
  const isBranch = (s: string) => !!refs.data?.refs.some((r) => r.kind === "local" && r.short === s.trim());

  return (
    <Dialog open onOpenChange={(o) => !o && onClose()}>
      <DialogContent className="sm:max-w-2xl">
        <DialogHeader>
          <DialogTitle>Worktrees</DialogTitle>
          <DialogDescription>Extra working folders that share this repository, each on its own branch. Handy for keeping a hotfix open next to a feature.</DialogDescription>
        </DialogHeader>
        <ul className="flex max-h-72 flex-col overflow-auto rounded-md border">
          {list.map((w) => (
            <li key={w.path} className="flex items-center gap-3 border-b px-3 py-2 last:border-b-0">
              <div className="min-w-0 flex-1">
                <div className="flex items-center gap-2">
                  <span className="font-medium">{w.branch ?? (w.detached ? `detached at ${short(w.head)}` : "bare")}</span>
                  {w.isMain && <span className="text-[11px] text-muted-foreground">main folder</span>}
                  {w.isCurrent && <span className="text-[11px] text-brand">this tab</span>}
                  {w.locked !== null && <span className="text-[11px] text-conflict">locked{w.locked ? `: ${w.locked}` : ""}</span>}
                  {w.prunable !== null && <span className="text-[11px] text-del">missing on disk</span>}
                </div>
                <div className="truncate font-mono text-[11px] text-muted-foreground" title={w.path}>
                  {w.path}
                </div>
              </div>
              {!w.isCurrent && (
                <Button size="sm" variant="outline" onClick={() => openRepo(w.path)}>
                  <FolderOpenIcon /> Open
                </Button>
              )}
              {!w.isMain && (
                <>
                  <Button size="icon-sm" variant="ghost" title={w.locked !== null ? "Unlock" : "Lock"} onClick={() => run(repo, "Lock worktree", () => api.worktreeLock(repo, w.path, w.locked === null), { parts: ["refs"] })}>
                    {w.locked !== null ? <UnlockIcon /> : <LockIcon />}
                  </Button>
                  <Button
                    size="icon-sm"
                    variant="ghost"
                    title="Remove"
                    onClick={async () => {
                      const c = await confirmAction({
                        title: "Remove this worktree?",
                        body: `${w.path} is deleted. Its branch stays.`,
                        confirm: "Remove",
                        destructive: true,
                        checkbox: "Remove even with uncommitted changes",
                      });
                      if (c.ok) await run(repo, "Remove worktree", () => api.worktreeRemove(repo, w.path, c.checked), { parts: ["refs"] });
                    }}
                  >
                    <Trash2Icon />
                  </Button>
                </>
              )}
            </li>
          ))}
        </ul>
        <div className="grid gap-2 rounded-md border p-3">
          <span className="font-semibold">Add a worktree</span>
          <div className="flex gap-2">
            <Input className="font-mono" placeholder="Folder for the new worktree" value={path} onChange={(e) => setPath(e.target.value)} />
            <Button variant="outline" onClick={async () => setPath(((await open({ directory: true, title: "Folder for the worktree" })) as string | null) ?? path)}>
              Browse
            </Button>
          </div>
          <div className="grid grid-cols-2 gap-2">
            <label className="grid gap-1">
              <span className="text-[12px] text-muted-foreground">Start from (branch, tag or commit)</span>
              <Input className="font-mono" value={start} onChange={(e) => setStart(e.target.value)} />
            </label>
            <label className="grid gap-1">
              <span className="text-[12px] text-muted-foreground">New branch name (optional)</span>
              <Input className="font-mono" value={branch} onChange={(e) => setBranch(e.target.value)} />
            </label>
          </div>
          {problem && <p className="text-[12px] text-del">{problem}</p>}
          <div className="flex justify-between gap-2">
            <Button variant="ghost" onClick={() => run(repo, "Prune worktrees", () => api.worktreePrune(repo), { success: "Pruned missing worktrees", parts: ["refs"] })}>
              Prune missing
            </Button>
            <Button disabled={!path.trim() || !!problem} onClick={add}>
              Add worktree
            </Button>
          </div>
        </div>
      </DialogContent>
    </Dialog>
  );
}
