import { useEffect, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { toast } from "sonner";
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { api, errorMessage } from "@/lib/api";
import { useStore } from "@/lib/store";
import { activateTab, parentFolder } from "@/lib/repo-actions";
import { setSetting, useProfile } from "@/lib/settings";

export async function pickFolder(title: string, defaultPath?: string) {
  return (await open({ directory: true, multiple: false, title, defaultPath: defaultPath || undefined })) as string | null;
}

export function InitDialog({ onClose }: { onClose: () => void }) {
  const profile = useProfile();
  const lastPath = profile?.repoInit.lastPath ?? "";
  const [path, setPath] = useState("");
  const [branch, setBranch] = useState(profile?.git.defaultBranch || "main");
  useEffect(() => {
    if (profile?.git.defaultBranch) return;
    api
      .gitConfigGet(null, ["init.defaultBranch"])
      .then((m) => {
        const v = m["init.defaultBranch"]?.at(-1)?.value;
        if (v) setBranch((b) => (b === "main" ? v : b));
      })
      .catch(() => {});
  }, []);
  const go = async () => {
    try {
      const opened = await api.repoInit(path.trim(), branch.trim() || "main");
      useStore.getState().openTab(opened.key);
      await activateTab(opened.key);
      toast.success(`Created ${opened.info.name}`);
      await setSetting("profile", "repoInit.lastPath", parentFolder(path.trim()));
      onClose();
    } catch (e) {
      toast.error("Could not create the repository", { description: errorMessage(e) });
    }
  };
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()}>
      <DialogContent className="sm:max-w-lg">
        <DialogHeader>
          <DialogTitle>Create a repository</DialogTitle>
          <DialogDescription>Runs git init in the folder. Existing files stay as they are, untracked.</DialogDescription>
        </DialogHeader>
        <div className="grid gap-3">
          <label className="grid gap-1">
            <span className="text-[12px] text-muted-foreground">Folder</span>
            <div className="flex gap-2">
              <Input autoFocus className="font-mono" value={path} onChange={(e) => setPath(e.target.value)} />
              <Button variant="outline" onClick={async () => setPath((await pickFolder("Folder for the new repository", path || lastPath)) ?? path)}>
                Browse
              </Button>
            </div>
          </label>
          <label className="grid gap-1">
            <span className="text-[12px] text-muted-foreground">First branch</span>
            <Input className="font-mono" value={branch} onChange={(e) => setBranch(e.target.value)} />
          </label>
        </div>
        <DialogFooter>
          <Button variant="outline" onClick={onClose}>
            Cancel
          </Button>
          <Button disabled={!path.trim()} onClick={go}>
            Create
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
