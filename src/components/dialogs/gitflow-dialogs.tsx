import { useState } from "react";
import { toast } from "sonner";
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Textarea } from "@/components/ui/textarea";
import { NativeSelect, NativeSelectOption } from "@/components/ui/native-select";
import { RepoGitflow } from "@/components/settings/repo-gitflow";
import { run } from "@/lib/actions";
import { api } from "@/lib/api";
import { useGitflow, useRefs } from "@/lib/queries";
import { useStore } from "@/lib/store";
import { useProfile } from "@/lib/settings";
import type { FlowKind, OpOutcome } from "@/lib/types";
import { branchNameProblem } from "./branch-tag";

export function GitflowDialog({ repo, onClose }: { repo: string; onClose: () => void }) {
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()}>
      <DialogContent className="sm:max-w-xl">
        <DialogHeader>
          <DialogTitle>Gitflow</DialogTitle>
          <DialogDescription>Feature, release and hotfix branches with merges and tags handled for you. The settings live in this repository, in the same git config keys git-flow uses.</DialogDescription>
        </DialogHeader>
        <RepoGitflow repo={repo} />
      </DialogContent>
    </Dialog>
  );
}

const NAME_LABEL: Record<FlowKind, string> = { feature: "Feature name", release: "Version", hotfix: "Version", support: "Name" };

function NotReady({ repo, onClose }: { repo: string; onClose: () => void }) {
  const setDialog = useStore((s) => s.setDialog);
  return (
    <div className="grid gap-3">
      <p className="text-muted-foreground">Gitflow is not set up in this repository yet.</p>
      <DialogFooter>
        <Button variant="outline" onClick={onClose}>
          Cancel
        </Button>
        <Button onClick={() => setDialog({ kind: "gitflow", repo })}>Set up Gitflow</Button>
      </DialogFooter>
    </div>
  );
}

export function GitflowStartDialog({ repo, flow, onClose }: { repo: string; flow: FlowKind; onClose: () => void }) {
  const status = useGitflow(repo);
  const refs = useRefs(repo);
  const prefs = useProfile()?.gitflow;
  const [name, setName] = useState("");
  const [fromCurrent, setFromCurrent] = useState(flow === "feature" ? !!prefs?.startFromCurrent.feature : flow === "release" ? !!prefs?.startFromCurrent.release : false);
  const data = status.data;
  const cfg = data?.config;
  const prefix = cfg?.[flow] ?? "";
  const head = refs.data?.head.branch ?? null;
  const open = flow === "release" || flow === "hotfix" ? data?.branches.find((b) => b.kind === flow) : undefined;
  const base = flow === "hotfix" ? cfg?.master : fromCurrent ? (head ?? "HEAD") : cfg?.develop;
  const problem = name ? branchNameProblem(prefix + name) : null;
  const blocked = !name.trim() || !!problem || !!open;

  const go = async () => {
    const ok = await run(repo, `Start ${flow}`, () => api.gitflowStart(repo, flow, name.trim(), fromCurrent && flow !== "hotfix" ? (head ?? "HEAD") : null), {
      success: (r) => `Started ${r as string}`,
    });
    if (ok !== undefined) onClose();
  };

  return (
    <Dialog open onOpenChange={(o) => !o && onClose()}>
      <DialogContent className="sm:max-w-md">
        <DialogHeader>
          <DialogTitle>Start {flow}</DialogTitle>
          {data?.initialized && (
            <DialogDescription>
              Creates <span className="font-mono text-foreground">{prefix}{name.trim() || "…"}</span> from <span className="font-mono text-foreground">{base}</span> and checks it out.
            </DialogDescription>
          )}
        </DialogHeader>
        {data && !data.initialized ? (
          <NotReady repo={repo} onClose={onClose} />
        ) : (
          <form
            className="grid gap-3"
            onSubmit={(e) => {
              e.preventDefault();
              if (!blocked) go();
            }}
          >
            <label className="grid gap-1">
              <span className="text-[12px] text-muted-foreground">{NAME_LABEL[flow]}</span>
              <Input autoFocus className="font-mono" placeholder={flow === "feature" ? "login-page" : "1.2.0"} value={name} onChange={(e) => setName(e.target.value)} />
            </label>
            {problem && <p className="text-[12px] text-del">{problem}</p>}
            {open && (
              <p className="text-[12px] text-conflict">
                There is already an open {flow} branch ({open.branch}). Finish it before starting another, as git-flow does.
              </p>
            )}
            {(flow === "feature" || flow === "release") && (
              <label className="grid gap-1">
                <span className="text-[12px] text-muted-foreground">Start at</span>
                <NativeSelect className="w-full" value={fromCurrent ? "current" : "develop"} onChange={(e) => setFromCurrent(e.target.value === "current")}>
                  <NativeSelectOption value="develop">Latest {cfg?.develop ?? "develop"}</NativeSelectOption>
                  <NativeSelectOption value="current">Current branch ({head ?? "detached HEAD"})</NativeSelectOption>
                </NativeSelect>
              </label>
            )}
            <DialogFooter>
              <Button type="button" variant="outline" onClick={onClose}>
                Cancel
              </Button>
              <Button type="submit" disabled={blocked}>
                Start {flow}
              </Button>
            </DialogFooter>
          </form>
        )}
      </DialogContent>
    </Dialog>
  );
}

export function GitflowFinishDialog({ repo, flow, name, onClose }: { repo: string; flow: FlowKind; name: string; onClose: () => void }) {
  const status = useGitflow(repo);
  const prefs = useProfile()?.gitflow;
  const [deleteBranch, setDeleteBranch] = useState(flow === "support" ? false : (prefs?.deleteOnFinish[flow] ?? true));
  const [rebase, setRebase] = useState(flow === "feature" && !!prefs?.rebaseOnFinish);
  const [tag, setTag] = useState(true);
  const [message, setMessage] = useState("");
  const data = status.data;
  const cfg = data?.config;
  const info = data?.branches.find((b) => b.kind === flow && b.name === name);
  const branch = info?.branch ?? `${cfg?.[flow] ?? ""}${name}`;
  const tagName = `${cfg?.versionTag ?? ""}${name}`;
  const tagged = flow !== "feature";

  const go = async () => {
    const r = await run(repo, `Finish ${flow}`, () => api.gitflowFinish(repo, flow, name, { deleteBranch, rebase, tag, tagMessage: message.trim() || null }), {
      success: (res) => (res as OpOutcome)?.message ?? `Finished ${branch}`,
    });
    if (r === undefined) return;
    if (r.conflicts) toast.info("Commit the resolved merge, then finish again to tag, merge back and clean up.", { duration: 12000 });
    onClose();
  };

  return (
    <Dialog open onOpenChange={(o) => !o && onClose()}>
      <DialogContent className="sm:max-w-md">
        <DialogHeader>
          <DialogTitle>Finish {flow}</DialogTitle>
          <DialogDescription>
            {flow === "feature" ? (
              <>
                Merges <span className="font-mono text-foreground">{branch}</span> into <span className="font-mono text-foreground">{info?.base ?? cfg?.develop}</span> with a merge commit.
              </>
            ) : (
              <>
                Merges <span className="font-mono text-foreground">{branch}</span> into <span className="font-mono text-foreground">{cfg?.master}</span>
                {tag ? <>, tags it <span className="font-mono text-foreground">{tagName}</span></> : null}, then merges {tag ? "the tag" : "the branch"} into <span className="font-mono text-foreground">{cfg?.develop}</span>.
              </>
            )}
          </DialogDescription>
        </DialogHeader>
        <div className="grid gap-3">
          {flow === "feature" && (
            <label className="flex items-center gap-2">
              <input type="checkbox" checked={rebase} onChange={(e) => setRebase(e.target.checked)} />
              Rebase onto {info?.base ?? cfg?.develop} first
            </label>
          )}
          {tagged && (
            <>
              <label className="flex items-center gap-2">
                <input type="checkbox" checked={tag} onChange={(e) => setTag(e.target.checked)} />
                Tag {tagName}
              </label>
              {tag && <Textarea rows={2} placeholder={`Tag message (default: ${flow === "release" ? "Release" : "Hotfix"} ${name})`} value={message} onChange={(e) => setMessage(e.target.value)} />}
            </>
          )}
          <label className="flex items-center gap-2">
            <input type="checkbox" checked={deleteBranch} onChange={(e) => setDeleteBranch(e.target.checked)} />
            Delete {branch} afterwards
          </label>
          <p className="text-[12px] text-muted-foreground">Undo puts the branches, the tag and your place back.</p>
        </div>
        <DialogFooter>
          <Button variant="outline" onClick={onClose}>
            Cancel
          </Button>
          <Button disabled={!data?.initialized} onClick={go}>
            Finish {flow}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
