import { useState } from "react";
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { RepoLfs } from "@/components/settings/repo-lfs";
import { RepoSparse } from "@/components/settings/repo-sparse";
import { run } from "@/lib/actions";
import { api } from "@/lib/api";

export function LfsDialog({ repo, onClose }: { repo: string; onClose: () => void }) {
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()}>
      <DialogContent className="sm:max-w-2xl">
        <DialogHeader>
          <DialogTitle>Git LFS</DialogTitle>
          <DialogDescription>Large files are stored outside the history and downloaded when a commit needs them.</DialogDescription>
        </DialogHeader>
        <RepoLfs repo={repo} />
      </DialogContent>
    </Dialog>
  );
}

export function SparseDialog({ repo, onClose }: { repo: string; onClose: () => void }) {
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()}>
      <DialogContent className="sm:max-w-xl">
        <DialogHeader>
          <DialogTitle>Sparse checkout</DialogTitle>
        </DialogHeader>
        <RepoSparse repo={repo} />
      </DialogContent>
    </Dialog>
  );
}

/** Folder name a clone of `url` would get. */
export const repoFolderName = (url: string) =>
  url
    .trim()
    .replace(/[\\/]+$/, "")
    .split(/[\\/:]/)
    .pop()
    ?.replace(/\.git$/i, "") ?? "";

export function SubmoduleAddDialog({ repo, onClose }: { repo: string; onClose: () => void }) {
  const [url, setUrl] = useState("");
  const [path, setPath] = useState("");
  const [branch, setBranch] = useState("");
  const target = path.trim() || repoFolderName(url);
  const problem =
    target.startsWith("/") || /^[a-z]:/i.test(target) || target.split(/[\\/]/).includes("..") ? "The folder must be inside this repository" : url.trim().startsWith("-") ? "Not a repository URL" : null;

  const add = async () => {
    const ok = await run(repo, "Add submodule", () => api.submoduleAdd(repo, url.trim(), target, branch.trim() || null), {
      success: `Added ${target}. Commit .gitmodules and the folder to record it.`,
    });
    if (ok !== undefined) onClose();
  };

  return (
    <Dialog open onOpenChange={(o) => !o && onClose()}>
      <DialogContent className="sm:max-w-lg">
        <DialogHeader>
          <DialogTitle>Add submodule</DialogTitle>
          <DialogDescription>Clones another repository into a folder of this one and records the commit it is at.</DialogDescription>
        </DialogHeader>
        <form
          className="grid gap-3"
          onSubmit={(e) => {
            e.preventDefault();
            if (url.trim() && target && !problem) void add();
          }}
        >
          <label className="grid gap-1">
            <span className="text-[12px] text-muted-foreground">Repository URL or path</span>
            <Input autoFocus className="font-mono" value={url} onChange={(e) => setUrl(e.target.value)} placeholder="https://github.com/owner/library.git" />
          </label>
          <label className="grid gap-1">
            <span className="text-[12px] text-muted-foreground">Folder in this repository</span>
            <Input className="font-mono" value={path} onChange={(e) => setPath(e.target.value)} placeholder={repoFolderName(url) || "libs/library"} />
          </label>
          <label className="grid gap-1">
            <span className="text-[12px] text-muted-foreground">Branch to follow (optional)</span>
            <Input className="font-mono" value={branch} onChange={(e) => setBranch(e.target.value)} placeholder="the remote's default branch" />
          </label>
          {problem && <p className="text-[12px] text-del">{problem}</p>}
          <DialogFooter>
            <Button type="button" variant="outline" onClick={onClose}>
              Cancel
            </Button>
            <Button type="submit" disabled={!url.trim() || !target || !!problem}>
              Add submodule
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}
