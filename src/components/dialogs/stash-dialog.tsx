import { useState } from "react";
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { api } from "@/lib/api";
import { run } from "@/lib/actions";

export function StashDialog({ repo, onClose }: { repo: string; onClose: () => void }) {
  const [message, setMessage] = useState("");
  const [untracked, setUntracked] = useState(true);
  const [keepIndex, setKeepIndex] = useState(false);
  const go = async () => {
    const ok = await run(repo, "Stash", () => api.stashPush(repo, { message: message.trim(), includeUntracked: untracked, keepIndex }), {
      success: "Stashed your changes",
    });
    if (ok !== undefined) onClose();
  };
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()}>
      <DialogContent className="sm:max-w-md">
        <DialogHeader>
          <DialogTitle>Stash changes</DialogTitle>
          <DialogDescription>Puts your work aside and cleans the working tree.</DialogDescription>
        </DialogHeader>
        <form
          className="grid gap-3"
          onSubmit={(e) => {
            e.preventDefault();
            go();
          }}
        >
          <Input autoFocus placeholder="Message (optional)" value={message} onChange={(e) => setMessage(e.target.value)} />
          <label className="flex items-center gap-2">
            <input type="checkbox" checked={untracked} onChange={(e) => setUntracked(e.target.checked)} />
            Include untracked files
          </label>
          <label className="flex items-center gap-2">
            <input type="checkbox" checked={keepIndex} onChange={(e) => setKeepIndex(e.target.checked)} />
            Keep staged changes in place
          </label>
          <DialogFooter>
            <Button type="button" variant="outline" onClick={onClose}>
              Cancel
            </Button>
            <Button type="submit">Stash</Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}
