import { useState } from "react";
import { cn } from "cn";
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Button } from "@/components/ui/button";
import { api } from "@/lib/api";
import { run } from "@/lib/actions";
import type { ResetMode } from "@/lib/types";

const MODES: { mode: ResetMode; title: string; body: string }[] = [
  { mode: "soft", title: "Soft", body: "Moves the branch. Everything after it stays staged." },
  { mode: "mixed", title: "Mixed", body: "Moves the branch. Changes stay in your files, unstaged." },
  { mode: "keep", title: "Keep", body: "Moves the branch and updates files, but refuses if that would overwrite your uncommitted work." },
  { mode: "hard", title: "Hard", body: "Moves the branch and makes every tracked file match. Uncommitted work is snapshotted first, so Undo can bring it back." },
];

export function ResetDialog({ repo, target, targetLabel, onClose }: { repo: string; target: string; targetLabel: string; onClose: () => void }) {
  const [mode, setMode] = useState<ResetMode>("mixed");
  const go = async () => {
    const ok = await run(repo, "Reset", () => api.reset(repo, target, mode), { success: `Reset (${mode}) to ${targetLabel}` });
    if (ok !== undefined) onClose();
  };
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()}>
      <DialogContent className="sm:max-w-lg">
        <DialogHeader>
          <DialogTitle>Reset the current branch to {targetLabel}</DialogTitle>
          <DialogDescription>Choose what happens to the commits and changes after it.</DialogDescription>
        </DialogHeader>
        <div className="grid gap-1.5">
          {MODES.map((m) => (
            <button
              key={m.mode}
              className={cn("flex flex-col items-start gap-0.5 rounded-md border px-3 py-2 text-left", mode === m.mode ? "border-brand/70 bg-row-selected" : "hover:bg-row-hover")}
              onClick={() => setMode(m.mode)}
            >
              <span className="font-semibold">{m.title}</span>
              <span className="text-muted-foreground">{m.body}</span>
            </button>
          ))}
        </div>
        <DialogFooter>
          <Button variant="outline" onClick={onClose}>
            Cancel
          </Button>
          <Button variant={mode === "hard" ? "destructive" : "default"} onClick={go}>
            Reset {mode}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
