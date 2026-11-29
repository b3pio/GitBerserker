import { useState } from "react";
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Textarea } from "@/components/ui/textarea";
import { api } from "@/lib/api";
import { run } from "@/lib/actions";

// git check-ref-format rules that matter while typing.
export function branchNameProblem(name: string): string | null {
  if (!name) return null;
  if (/\s/.test(name)) return "No spaces";
  if (/[~^:?*[\\\x00-\x1f\x7f]/.test(name)) return "Not allowed: ~ ^ : ? * [ \\";
  if (name.includes("..")) return "No “..”";
  if (name.includes("@{")) return "No “@{”";
  if (name.startsWith("-") || name.startsWith("/") || name.endsWith("/") || name.endsWith(".") || name.endsWith(".lock")) return "Bad start or end";
  if (name.includes("//")) return "No empty path parts";
  return null;
}

export function BranchDialog({ repo, start, startLabel, onClose }: { repo: string; start: string; startLabel: string; onClose: () => void }) {
  const [name, setName] = useState("");
  const [checkout, setCheckout] = useState(true);
  const problem = branchNameProblem(name);
  const go = async () => {
    const ok = await run(repo, "Create branch", () => api.createBranch(repo, name.trim(), start, checkout), {
      success: checkout ? `Created and checked out ${name}` : `Created ${name}`,
    });
    if (ok !== undefined) onClose();
  };
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()}>
      <DialogContent className="sm:max-w-md">
        <DialogHeader>
          <DialogTitle>New branch</DialogTitle>
          <DialogDescription>
            Starts at <span className="font-mono text-foreground">{startLabel}</span>.
          </DialogDescription>
        </DialogHeader>
        <form
          className="grid gap-3"
          onSubmit={(e) => {
            e.preventDefault();
            if (name.trim() && !problem) go();
          }}
        >
          <Input autoFocus className="font-mono" placeholder="feature/name" value={name} onChange={(e) => setName(e.target.value)} />
          {problem && <p className="text-[12px] text-del">{problem}</p>}
          <label className="flex items-center gap-2">
            <input type="checkbox" checked={checkout} onChange={(e) => setCheckout(e.target.checked)} />
            Check it out
          </label>
          <DialogFooter>
            <Button type="button" variant="outline" onClick={onClose}>
              Cancel
            </Button>
            <Button type="submit" disabled={!name.trim() || !!problem}>
              Create branch
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}

export function TagDialog({ repo, target, targetLabel, onClose }: { repo: string; target: string; targetLabel: string; onClose: () => void }) {
  const [name, setName] = useState("");
  const [message, setMessage] = useState("");
  const problem = branchNameProblem(name);
  const go = async () => {
    const ok = await run(repo, "Create tag", () => api.createTag(repo, name.trim(), target, message.trim() || null), { success: `Tagged ${targetLabel} as ${name}` });
    if (ok !== undefined) onClose();
  };
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()}>
      <DialogContent className="sm:max-w-md">
        <DialogHeader>
          <DialogTitle>New tag</DialogTitle>
          <DialogDescription>
            On <span className="font-mono text-foreground">{targetLabel}</span>. With a message it becomes an annotated tag.
          </DialogDescription>
        </DialogHeader>
        <div className="grid gap-3">
          <Input autoFocus className="font-mono" placeholder="v1.0.0" value={name} onChange={(e) => setName(e.target.value)} />
          {problem && <p className="text-[12px] text-del">{problem}</p>}
          <Textarea placeholder="Message (optional)" value={message} onChange={(e) => setMessage(e.target.value)} rows={3} />
        </div>
        <DialogFooter>
          <Button variant="outline" onClick={onClose}>
            Cancel
          </Button>
          <Button disabled={!name.trim() || !!problem} onClick={go}>
            Create tag
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
