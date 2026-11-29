import { useEffect, useState } from "react";
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { useDialogBus } from "@/lib/actions";
import { useStore } from "@/lib/store";
import { PreferencesView } from "@/components/preferences/preferences-view";
import { InitDialog } from "@/components/dialogs/clone-init";
import { CloneDialog } from "@/components/dialogs/clone-dialog";
import { BranchDialog, TagDialog } from "@/components/dialogs/branch-tag";
import { PushDialog } from "@/components/dialogs/push-dialog";
import { ResetDialog } from "@/components/dialogs/reset-dialog";
import { StashDialog } from "@/components/dialogs/stash-dialog";
import { WorktreesDialog } from "@/components/dialogs/worktrees-dialog";
import { PatchDialog } from "@/components/dialogs/patch-dialog";
import { RemotesDialog } from "@/components/dialogs/remotes-dialog";
import { IdentityDialog } from "@/components/dialogs/identity-dialog";
import { GitflowDialog, GitflowFinishDialog, GitflowStartDialog } from "@/components/dialogs/gitflow-dialogs";
import { LfsDialog, SparseDialog, SubmoduleAddDialog } from "@/components/dialogs/repo-tools-dialogs";
import { PullRequestDialog } from "@/components/dialogs/pull-request-dialog";
import { AgentAnswerDialog } from "@/components/dialogs/agent-answer-dialog";
import { UpdateDialog } from "@/components/dialogs/update-dialog";

function ConfirmHost() {
  const req = useDialogBus((s) => s.confirm);
  const set = useDialogBus((s) => s.set);
  const [checked, setChecked] = useState(false);
  useEffect(() => setChecked(false), [req]);
  const close = (ok: boolean) => {
    req?.resolve({ ok, checked });
    set({ confirm: null });
  };
  return (
    <Dialog open={!!req} onOpenChange={(o) => !o && close(false)}>
      <DialogContent className="sm:max-w-md">
        <DialogHeader>
          <DialogTitle>{req?.title}</DialogTitle>
          {req?.body && <DialogDescription>{req.body}</DialogDescription>}
        </DialogHeader>
        {req?.checkbox && (
          <label className="flex items-center gap-2 text-[13px]">
            <input type="checkbox" checked={checked} onChange={(e) => setChecked(e.target.checked)} />
            {req.checkbox}
          </label>
        )}
        <DialogFooter>
          <Button variant="outline" onClick={() => close(false)}>
            Cancel
          </Button>
          <Button variant={req?.destructive ? "destructive" : "default"} autoFocus onClick={() => close(true)}>
            {req?.confirm}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

function PromptHost() {
  const req = useDialogBus((s) => s.prompt);
  const set = useDialogBus((s) => s.set);
  const [value, setValue] = useState("");
  useEffect(() => setValue(req?.initial ?? ""), [req]);
  const error = req?.validate ? req.validate(value) : null;
  const close = (v: string | null) => {
    req?.resolve(v);
    set({ prompt: null });
  };
  return (
    <Dialog open={!!req} onOpenChange={(o) => !o && close(null)}>
      <DialogContent className="sm:max-w-md">
        <DialogHeader>
          <DialogTitle>{req?.title}</DialogTitle>
          {req?.body && <DialogDescription>{req.body}</DialogDescription>}
        </DialogHeader>
        <form
          className="flex flex-col gap-2"
          onSubmit={(e) => {
            e.preventDefault();
            if (!error && value.trim()) close(value.trim());
          }}
        >
          <label className="text-[12px] text-muted-foreground">{req?.label}</label>
          <Input autoFocus value={value} onChange={(e) => setValue(e.target.value)} className="font-mono" />
          {error && <p className="text-[12px] text-del">{error}</p>}
          <DialogFooter className="mt-2">
            <Button type="button" variant="outline" onClick={() => close(null)}>
              Cancel
            </Button>
            <Button type="submit" disabled={!!error || !value.trim()}>
              {req?.confirm}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}

export function DialogHost() {
  const dialog = useStore((s) => s.dialog);
  const setDialog = useStore((s) => s.setDialog);
  const close = () => setDialog(null);
  return (
    <>
      <ConfirmHost />
      <PromptHost />
      {dialog?.kind === "settings" && <PreferencesView key={dialog.tab ?? "general"} initialTab={dialog.tab} onClose={close} />}
      {dialog?.kind === "clone" && <CloneDialog onClose={close} />}
      {dialog?.kind === "init" && <InitDialog onClose={close} />}
      {dialog?.kind === "branch" && <BranchDialog {...dialog} onClose={close} />}
      {dialog?.kind === "tag" && <TagDialog {...dialog} onClose={close} />}
      {dialog?.kind === "push" && <PushDialog {...dialog} onClose={close} />}
      {dialog?.kind === "reset" && <ResetDialog {...dialog} onClose={close} />}
      {dialog?.kind === "stash" && <StashDialog {...dialog} onClose={close} />}
      {dialog?.kind === "worktrees" && <WorktreesDialog {...dialog} onClose={close} />}
      {dialog?.kind === "patch" && <PatchDialog {...dialog} onClose={close} />}
      {dialog?.kind === "remotes" && <RemotesDialog {...dialog} onClose={close} />}
      {dialog?.kind === "identity" && <IdentityDialog {...dialog} onClose={close} />}
      {dialog?.kind === "gitflow" && <GitflowDialog {...dialog} onClose={close} />}
      {dialog?.kind === "gitflow-start" && <GitflowStartDialog {...dialog} onClose={close} />}
      {dialog?.kind === "gitflow-finish" && <GitflowFinishDialog {...dialog} onClose={close} />}
      {dialog?.kind === "lfs" && <LfsDialog {...dialog} onClose={close} />}
      {dialog?.kind === "sparse" && <SparseDialog {...dialog} onClose={close} />}
      {dialog?.kind === "submodule-add" && <SubmoduleAddDialog {...dialog} onClose={close} />}
      {dialog?.kind === "pull-request" && <PullRequestDialog {...dialog} onClose={close} />}
      {dialog?.kind === "agent-answer" && <AgentAnswerDialog {...dialog} onClose={close} />}
      {dialog?.kind === "update" && <UpdateDialog onClose={close} />}
    </>
  );
}
