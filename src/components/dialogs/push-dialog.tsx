import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { NativeSelect, NativeSelectOption } from "@/components/ui/native-select";
import { api } from "@/lib/api";
import { run } from "@/lib/actions";

export function PushDialog({ repo, branch, onClose }: { repo: string; branch: string | null; onClose: () => void }) {
  const refs = useQuery({ queryKey: ["refs", repo], queryFn: () => api.refs(repo) });
  const remotes = refs.data?.remotes ?? [];
  const [remote, setRemote] = useState<string>("");
  const [target, setTarget] = useState(branch ?? "");
  const [force, setForce] = useState(false);
  const chosen = remote || remotes[0]?.name || "";

  const go = async () => {
    const ok = await run(
      repo,
      "Push",
      () => api.push(repo, { remote: chosen, source: branch!, target, setUpstream: true, forceWithLease: force }, `Push ${branch}`),
      { success: `Pushed ${branch} to ${chosen}/${target}` },
    );
    if (ok !== undefined) onClose();
  };

  return (
    <Dialog open onOpenChange={(o) => !o && onClose()}>
      <DialogContent className="sm:max-w-md">
        <DialogHeader>
          <DialogTitle>Push {branch}</DialogTitle>
          <DialogDescription>This branch has no upstream yet. Pick where it goes; it will track that branch from now on.</DialogDescription>
        </DialogHeader>
        {remotes.length === 0 ? (
          <p className="text-del">This repository has no remotes. Add one under Remotes first.</p>
        ) : (
          <div className="grid gap-3">
            <label className="grid gap-1">
              <span className="text-[12px] text-muted-foreground">Remote</span>
              <NativeSelect value={chosen} onChange={(e) => setRemote(e.target.value)}>
                {remotes.map((r) => (
                  <NativeSelectOption key={r.name} value={r.name}>
                    {r.name}: {r.pushUrl ?? r.fetchUrl}
                  </NativeSelectOption>
                ))}
              </NativeSelect>
            </label>
            <label className="grid gap-1">
              <span className="text-[12px] text-muted-foreground">Remote branch</span>
              <Input className="font-mono" value={target} onChange={(e) => setTarget(e.target.value)} />
            </label>
            <label className="flex items-center gap-2">
              <input type="checkbox" checked={force} onChange={(e) => setForce(e.target.checked)} />
              Force with lease
            </label>
          </div>
        )}
        <DialogFooter>
          <Button variant="outline" onClick={onClose}>
            Cancel
          </Button>
          <Button disabled={!branch || !chosen || !target.trim()} onClick={go}>
            Push
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
