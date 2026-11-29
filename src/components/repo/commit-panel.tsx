import { writeText } from "@tauri-apps/plugin-clipboard-manager";
import { toast } from "sonner";
import { CopyIcon, GitCommitHorizontalIcon, GitMergeIcon, ShieldCheckIcon, SparklesIcon } from "lucide-react";
import { ContextMenuItem, ContextMenuSeparator } from "@/components/ui/context-menu";
import { Button } from "@/components/ui/button";
import { Spinner } from "@/components/ui/spinner";
import { useCommitDetail, useCommitFiles, useRefs } from "@/lib/queries";
import { useStore, useUi } from "@/lib/store";
import { api } from "@/lib/api";
import { confirmAction, run } from "@/lib/actions";
import { cherryPick, openInEditor, revertCommit } from "@/lib/repo-actions";
import { authorColor, authorInk, fullTime, initials, plural, short, whenPhrase } from "@/lib/format";
import { showAnswer, useAgent } from "@/lib/agent";
import { FileList } from "./file-list";
import { HostingFileItems } from "./hosting-items";

function Avatar({ name, email }: { name: string; email: string }) {
  return (
    <span className="flex size-8 shrink-0 items-center justify-center rounded-full text-[11px] font-bold" style={{ backgroundColor: authorColor(email), color: authorInk(email) }} title={`${name} <${email}>`}>
      {initials(name)}
    </span>
  );
}

const SIGNATURE: Record<string, string> = {
  G: "Good signature",
  U: "Good signature, unknown validity",
  X: "Good signature, expired",
  Y: "Good signature, expired key",
  R: "Good signature, revoked key",
  E: "Signature could not be checked",
  B: "Bad signature",
};

function ExplainCommit({ repo, sha, subject }: { repo: string; sha: string; subject: string }) {
  const agent = useAgent(repo);
  if (!agent.enabled) return null;
  return agent.busy ? (
    <Button size="xs" variant="ghost" onClick={agent.stop}>
      <Spinner /> Stop agent
    </Button>
  ) : (
    <Button
      size="xs"
      variant="outline"
      onClick={async () => {
        const text = await agent.ask({ kind: "explainCommit", sha });
        if (text) showAnswer(subject, text);
      }}
    >
      <SparklesIcon /> Explain with agent
    </Button>
  );
}

export function CommitPanel({ repo, sha, isStash }: { repo: string; sha: string; isStash: boolean }) {
  const detail = useCommitDetail(repo, sha);
  const files = useCommitFiles(repo, sha);
  const refs = useRefs(repo);
  const ui = useUi(repo);
  const setCenter = useStore((s) => s.setCenter);
  const jumpTo = useStore((s) => s.jumpTo);
  const setDialog = useStore((s) => s.setDialog);
  const dateFormat = useStore((s) => s.settings?.ui.dateFormat ?? "relative");
  const stash = isStash ? refs.data?.stashes.find((s) => s.sha === sha) : undefined;
  const d = detail.data;
  const src = ui.center.kind === "diff" ? ui.center.source : null;
  const activePath = src && (src.kind === "commit" || src.kind === "stash") && src.sha === sha ? src.path : null;

  if (detail.isError) return <div className="p-4 text-del">{String((detail.error as { message?: string })?.message ?? detail.error)}</div>;
  if (!d) {
    return (
      <div className="flex flex-1 items-center justify-center text-muted-foreground">
        <Spinner className="mr-2" /> Loading commit…
      </div>
    );
  }
  const c = d.commit;
  const sameCommitter = c.committerEmail === c.authorEmail && c.committerName === c.authorName;
  const body = d.body.split("\n").slice(1).join("\n").trim();
  const copy = async (t: string, what: string) => {
    await writeText(t);
    toast.success(`Copied ${what}`);
  };
  const add = (files.data ?? []).reduce((n, f) => n + (f.additions ?? 0), 0);
  const del = (files.data ?? []).reduce((n, f) => n + (f.deletions ?? 0), 0);

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="shrink-0 border-b p-3">
        <div className="mb-2 flex items-center gap-2 text-[11.5px] text-muted-foreground">
          {c.parents.length > 1 ? <GitMergeIcon className="size-3.5" /> : <GitCommitHorizontalIcon className="size-3.5" />}
          <span>{isStash ? (stash?.name ?? "Stash") : c.parents.length > 1 ? "Merge commit" : "Commit"}</span>
          <button className="ml-auto flex items-center gap-1 font-mono hover:text-foreground" onClick={() => copy(c.sha, "SHA")} title="Copy SHA">
            {short(c.sha, 10)}
            <CopyIcon className="size-3" />
          </button>
        </div>
        <h3 className="selectable text-[14px] leading-snug font-semibold">{isStash ? (stash?.message ?? c.subject) : c.subject}</h3>
        {body && <pre className="selectable mt-2 max-h-48 overflow-auto font-sans text-[12.5px] leading-relaxed whitespace-pre-wrap text-foreground/90">{body}</pre>}
        <div className="mt-3 flex items-center gap-2.5">
          <Avatar name={c.authorName} email={c.authorEmail} />
          <div className="min-w-0 flex-1 leading-tight">
            <div className="truncate font-medium">{c.authorName}</div>
            <div className="truncate text-[11.5px] text-muted-foreground" title={fullTime(c.authorTime)}>
              {c.authorEmail}, {whenPhrase(c.authorTime, dateFormat)}
            </div>
          </div>
        </div>
        {!sameCommitter && (
          <div className="mt-1.5 text-[11.5px] text-muted-foreground">
            Committed by {c.committerName}, {whenPhrase(c.commitTime, dateFormat)}
          </div>
        )}
        {d.signature && (
          <div className="mt-1.5 flex items-center gap-1 text-[11.5px] text-muted-foreground">
            <ShieldCheckIcon className={d.signature === "G" ? "size-3.5 text-add" : "size-3.5 text-conflict"} />
            {SIGNATURE[d.signature] ?? "Signed"}
          </div>
        )}
        {c.parents.length > 0 && (
          <div className="mt-2 flex flex-wrap items-center gap-1.5 text-[11.5px] text-muted-foreground">
            <span>{c.parents.length > 1 ? "Parents" : "Parent"}</span>
            {c.parents.map((p) => (
              <button key={p} className="rounded bg-muted px-1.5 font-mono text-foreground/80 hover:text-brand" onClick={() => jumpTo(repo, p, "commit")}>
                {short(p)}
              </button>
            ))}
          </div>
        )}
        {!isStash && (
          <div className="mt-3 flex flex-wrap gap-1.5">
            <Button size="xs" variant="outline" onClick={() => cherryPick(repo, c.sha)}>
              Cherry-pick
            </Button>
            <Button size="xs" variant="outline" onClick={() => revertCommit(repo, c.sha)}>
              Revert
            </Button>
            <Button size="xs" variant="outline" onClick={() => setDialog({ kind: "branch", repo, start: c.sha, startLabel: short(c.sha) })}>
              Branch here
            </Button>
            <Button size="xs" variant="outline" onClick={() => setCenter(repo, { kind: "rebase", base: c.sha })}>
              Rewrite after this
            </Button>
            <ExplainCommit repo={repo} sha={c.sha} subject={c.subject} />
          </div>
        )}
        {!isStash && <p className="mt-2 text-[11px] text-muted-foreground">Ctrl+click another commit to compare the two.</p>}
        {isStash && stash && (
          <div className="mt-3 flex flex-wrap gap-1.5">
            <Button size="xs" onClick={() => run(repo, "Apply stash", () => api.stashApply(repo, stash.name, false), { success: "Applied stash" })}>
              Apply
            </Button>
            <Button size="xs" variant="outline" onClick={() => run(repo, "Pop stash", () => api.stashApply(repo, stash.name, true), { success: "Popped stash" })}>
              Pop
            </Button>
            <Button
              size="xs"
              variant="ghost"
              onClick={async () => {
                const ok = await confirmAction({ title: "Drop this stash?", body: stash.message, confirm: "Drop", destructive: true });
                if (ok.ok) await run(repo, "Drop stash", () => api.stashDrop(repo, stash.name), { success: "Dropped stash" });
              }}
            >
              Drop
            </Button>
          </div>
        )}
      </div>
      <div className="flex h-8 shrink-0 items-center gap-2 border-b px-3">
        <span className="font-semibold">{files.data ? plural(files.data.length, "file") : "Files"}</span>
        {files.data && (
          <span className="font-mono text-[11px] tabular">
            <span className="text-add">+{add}</span> <span className="text-del">-{del}</span>
          </span>
        )}
        {c.parents.length > 1 && <span className="ml-auto text-[11px] text-muted-foreground">compared with the first parent</span>}
      </div>
      <div className="min-h-0 flex-1 overflow-auto">
        {files.isLoading ? (
          <div className="p-3 text-muted-foreground">Loading files…</div>
        ) : (
          <FileList
            files={files.data ?? []}
            activePath={activePath}
            onOpen={(f) => setCenter(repo, { kind: "diff", source: { kind: isStash ? "stash" : "commit", sha: c.sha, path: f.path, oldPath: f.oldPath } })}
            menu={(f) => (
              <>
                <ContextMenuItem onClick={() => setCenter(repo, { kind: "history", path: f.path })}>File history</ContextMenuItem>
                {f.status !== "D" && <ContextMenuItem onClick={() => setCenter(repo, { kind: "blame", path: f.path, rev: c.sha })}>Blame at this commit</ContextMenuItem>}
                <ContextMenuSeparator />
                <ContextMenuItem onClick={() => openInEditor(repo, f.path)}>Open current file in editor</ContextMenuItem>
                <ContextMenuItem onClick={() => copy(f.path, "path")}>Copy path</ContextMenuItem>
                {f.status !== "D" && <HostingFileItems repo={repo} rev={c.sha} path={f.path} />}
              </>
            )}
          />
        )}
      </div>
    </div>
  );
}
