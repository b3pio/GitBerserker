import { useState } from "react";
import { open, save } from "@tauri-apps/plugin-dialog";
import { writeText } from "@tauri-apps/plugin-clipboard-manager";
import { toast } from "sonner";
import { cn } from "cn";
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Button } from "@/components/ui/button";
import { Textarea } from "@/components/ui/textarea";
import { api, errorMessage, type PatchSource } from "@/lib/api";
import { run } from "@/lib/actions";
import { short, STATUS_COLOR } from "@/lib/format";
import type { PatchCheck } from "@/lib/types";

export function PatchDialog({ repo, mode: initial, sha, onClose }: { repo: string; mode: "export" | "apply"; sha?: string; onClose: () => void }) {
  const [mode, setMode] = useState(initial);
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()}>
      <DialogContent className="sm:max-w-2xl">
        <DialogHeader>
          <DialogTitle>Patches</DialogTitle>
          <DialogDescription>Share work as a plain .patch file and apply ones you receive. Nothing is uploaded anywhere.</DialogDescription>
        </DialogHeader>
        <div className="flex gap-1 rounded-md bg-muted p-1">
          {(["export", "apply"] as const).map((m) => (
            <button key={m} className={cn("flex-1 rounded px-3 py-1.5", mode === m ? "bg-background text-foreground" : "text-muted-foreground hover:text-foreground")} onClick={() => setMode(m)}>
              {m === "export" ? "Create a patch" : "Apply a patch"}
            </button>
          ))}
        </div>
        {mode === "export" ? <ExportPane repo={repo} sha={sha} onDone={onClose} /> : <ApplyPane repo={repo} onDone={onClose} />}
      </DialogContent>
    </Dialog>
  );
}

function ExportPane({ repo, sha, onDone }: { repo: string; sha?: string; onDone: () => void }) {
  const [kind, setKind] = useState<"wip" | "staged" | "commit">(sha ? "commit" : "wip");
  const source: PatchSource = kind === "commit" && sha ? { kind: "commit", sha } : kind === "staged" ? { kind: "staged" } : { kind: "wip" };
  const options = [
    { k: "wip" as const, title: "All uncommitted changes", body: "Tracked and untracked files, against HEAD." },
    { k: "staged" as const, title: "Staged changes only", body: "What the next commit would contain." },
    ...(sha ? [{ k: "commit" as const, title: `Commit ${short(sha)}`, body: "Mail format: keeps the author and message, applies as a commit." }] : []),
  ];
  const toFile = async () => {
    const dest = await save({ title: "Save patch", defaultPath: kind === "commit" && sha ? `${short(sha)}.patch` : "changes.patch", filters: [{ name: "Patch", extensions: ["patch", "diff"] }] });
    if (!dest) return;
    const r = await run(repo, "Create patch", () => api.patchExport(repo, source, dest), { success: `Saved ${dest}`, parts: [] });
    if (r !== undefined) onDone();
  };
  const toClipboard = async () => {
    try {
      const text = await api.patchText(repo, source);
      await writeText(text);
      toast.success("Patch copied");
      onDone();
    } catch (e) {
      toast.error("Could not create the patch", { description: errorMessage(e) });
    }
  };
  return (
    <>
      <div className="grid gap-1.5">
        {options.map((o) => (
          <button key={o.k} className={cn("flex flex-col items-start rounded-md border px-3 py-2 text-left", kind === o.k ? "border-brand/70 bg-row-selected" : "hover:bg-row-hover")} onClick={() => setKind(o.k)}>
            <span className="font-semibold">{o.title}</span>
            <span className="text-muted-foreground">{o.body}</span>
          </button>
        ))}
      </div>
      <DialogFooter>
        <Button variant="outline" onClick={toClipboard}>
          Copy to clipboard
        </Button>
        <Button onClick={toFile}>Save as file</Button>
      </DialogFooter>
    </>
  );
}

function ApplyPane({ repo, onDone }: { repo: string; onDone: () => void }) {
  const [file, setFile] = useState<string | null>(null);
  const [text, setText] = useState("");
  const [check, setCheck] = useState<PatchCheck | null>(null);
  const [checking, setChecking] = useState(false);
  const [into, setInto] = useState<"worktree" | "index" | "commits">("worktree");

  const runCheck = async (f: string | null, t: string) => {
    setChecking(true);
    try {
      const c = await api.patchCheck(repo, f, f ? null : t);
      setCheck(c);
      if (c.isMailbox) setInto("commits");
    } catch (e) {
      toast.error("Not a patch git can read", { description: errorMessage(e) });
      setCheck(null);
    } finally {
      setChecking(false);
    }
  };

  const pick = async () => {
    const f = (await open({ title: "Patch file", filters: [{ name: "Patch", extensions: ["patch", "diff", "txt", "eml"] }] })) as string | null;
    if (!f) return;
    setFile(f);
    setText("");
    runCheck(f, "");
  };

  const apply = async () => {
    const threeWay = !!check && !check.appliesCleanly && check.appliesWith3way;
    const r = await run(repo, "Apply patch", () => api.patchApply(repo, file, file ? null : text, into, threeWay), { success: "Patch applied" });
    if (r !== undefined) onDone();
  };

  return (
    <>
      <div className="grid gap-2">
        <div className="flex items-center gap-2">
          <Button variant="outline" onClick={pick}>
            Choose a file
          </Button>
          <span className="truncate font-mono text-[11.5px] text-muted-foreground">{file ?? "or paste the patch below"}</span>
        </div>
        {!file && (
          <Textarea className="h-36 font-mono text-[11.5px]" placeholder="diff --git a/… b/…" value={text} onChange={(e) => setText(e.target.value)} onBlur={() => text.trim() && runCheck(null, text)} />
        )}
        {checking && <p className="text-muted-foreground">Checking…</p>}
        {check && (
          <div className="grid gap-2 rounded-md border p-3">
            <p className={check.appliesCleanly ? "text-add" : check.appliesWith3way ? "text-conflict" : "text-del"}>
              {check.appliesCleanly
                ? "Applies cleanly."
                : check.appliesWith3way
                  ? "Needs a three-way merge; conflicts may need resolving afterwards."
                  : `Does not apply: ${check.message}`}
            </p>
            <ul className="max-h-36 overflow-auto font-mono text-[11.5px]">
              {check.files.map((f) => (
                <li key={f.path} className="flex gap-2">
                  <span className={cn("w-3", STATUS_COLOR[f.status])}>{f.status}</span>
                  <span className="flex-1 truncate">{f.path}</span>
                  <span className="text-add">{f.binary ? "bin" : `+${f.additions ?? 0}`}</span>
                  {!f.binary && <span className="text-del">-{f.deletions ?? 0}</span>}
                </li>
              ))}
            </ul>
            <div className="flex gap-3">
              {(check.isMailbox ? (["commits", "worktree", "index"] as const) : (["worktree", "index"] as const)).map((m) => (
                <label key={m} className="flex items-center gap-1.5">
                  <input type="radio" checked={into === m} onChange={() => setInto(m)} />
                  {m === "worktree" ? "Into my files" : m === "index" ? "Into my files and stage it" : "As commits"}
                </label>
              ))}
            </div>
          </div>
        )}
      </div>
      <DialogFooter>
        <Button disabled={!check || (!check.appliesCleanly && !check.appliesWith3way)} onClick={apply}>
          Apply patch
        </Button>
      </DialogFooter>
    </>
  );
}
