import { writeText } from "@tauri-apps/plugin-clipboard-manager";
import { toast } from "sonner";
import { ContextMenuItem, ContextMenuSeparator } from "@/components/ui/context-menu";
import { api } from "@/lib/api";
import { confirmAction, run } from "@/lib/actions";
import { checkoutBranch, deleteBranch, mergeInto, rebaseOnto, renameBranch } from "@/lib/repo-actions";
import { useStore } from "@/lib/store";
import { patchSettings, useRepoSettings } from "@/lib/settings";
import type { RefInfo } from "@/lib/types";
import { HostingRefItems } from "./hosting-items";

/** Hide a ref from the graph, or show only it (soloed refs stack), per repository. */
function GraphFilterItems({ repo, r }: { repo: string; r: RefInfo }) {
  const { hidden, solo } = useRepoSettings(repo).graph;
  const isHidden = hidden.includes(r.name);
  const isSolo = solo.includes(r.name);
  const save = (next: { hidden?: string[]; solo?: string[] }) => patchSettings("repo", { graph: next }, repo);
  return (
    <>
      <ContextMenuSeparator />
      {r.kind !== "local" || !r.isHead ? (
        <ContextMenuItem onClick={() => save({ hidden: isHidden ? hidden.filter((h) => h !== r.name) : [...hidden, r.name] })}>{isHidden ? "Show in the graph" : "Hide in the graph"}</ContextMenuItem>
      ) : null}
      <ContextMenuItem onClick={() => save({ solo: isSolo ? solo.filter((s) => s !== r.name) : [...solo, r.name] })}>{isSolo ? "Stop soloing" : solo.length ? "Add to soloed branches" : "Solo: show only this and HEAD"}</ContextMenuItem>
    </>
  );
}

export function RefMenuItems({ repo, r, headBranch }: { repo: string; r: RefInfo; headBranch: string | null }) {
  const setDialog = useStore((s) => s.setDialog);
  const copy = async (t: string) => {
    await writeText(t);
    toast.success(`Copied ${t}`);
  };
  const isCurrent = r.kind === "local" && r.isHead;

  if (r.kind === "tag") {
    return (
      <>
        <ContextMenuItem onClick={() => setDialog({ kind: "branch", repo, start: r.commit, startLabel: r.short })}>New branch from {r.short}…</ContextMenuItem>
        <ContextMenuItem onClick={() => api.checkout(repo, { kind: "detached", rev: r.name }).then(() => toast.success(`Checked out ${r.short} (detached)`)).catch((e) => toast.error(String(e?.message ?? e)))}>
          Check out (detached)
        </ContextMenuItem>
        <ContextMenuSeparator />
        <PushTagItems repo={repo} tag={r.short} />
        <ContextMenuItem onClick={() => copy(r.short)}>Copy name</ContextMenuItem>
        <GraphFilterItems repo={repo} r={r} />
        <ContextMenuSeparator />
        <ContextMenuItem
          variant="destructive"
          onClick={async () => {
            const c = await confirmAction({ title: `Delete tag ${r.short}?`, body: "Only the local tag. Undo brings it back.", confirm: "Delete tag", destructive: true });
            if (c.ok) await run(repo, "Delete tag", () => api.deleteTag(repo, r.short), { success: `Deleted ${r.short}` });
          }}
        >
          Delete tag
        </ContextMenuItem>
      </>
    );
  }

  const remote = r.kind === "remote";
  return (
    <>
      {!isCurrent && <ContextMenuItem onClick={() => checkoutBranch(repo, r.short, remote)}>{remote ? `Check out as local branch` : `Check out ${r.short}`}</ContextMenuItem>}
      {!isCurrent && headBranch && (
        <>
          <ContextMenuItem onClick={() => mergeInto(repo, r.short, headBranch)}>
            Merge {r.short} into {headBranch}
          </ContextMenuItem>
          <ContextMenuItem onClick={() => rebaseOnto(repo, r.short, headBranch)}>
            Rebase {headBranch} onto {r.short}
          </ContextMenuItem>
        </>
      )}
      <ContextMenuSeparator />
      <ContextMenuItem onClick={() => setDialog({ kind: "branch", repo, start: r.name, startLabel: r.short })}>New branch from {r.short}…</ContextMenuItem>
      <ContextMenuItem onClick={() => setDialog({ kind: "tag", repo, target: r.commit, targetLabel: r.short })}>Tag {r.short}…</ContextMenuItem>
      {!remote && (
        <>
          {isCurrent && (
            <ContextMenuItem onClick={() => setDialog({ kind: "push", repo, branch: r.short })}>Push to…</ContextMenuItem>
          )}
          {r.upstream && (
            <ContextMenuItem onClick={() => run(repo, "Unset upstream", () => api.setUpstream(repo, r.short, null), { success: `${r.short} no longer tracks ${r.upstream}` })}>
              Stop tracking {r.upstream}
            </ContextMenuItem>
          )}
          <ContextMenuItem onClick={() => renameBranch(repo, r.short)}>Rename…</ContextMenuItem>
        </>
      )}
      <ContextMenuItem onClick={() => copy(r.short)}>Copy name</ContextMenuItem>
      <HostingRefItems repo={repo} r={r} />
      <GraphFilterItems repo={repo} r={r} />
      <ContextMenuSeparator />
      {!remote && !isCurrent && (
        <ContextMenuItem variant="destructive" onClick={() => deleteBranch(repo, r.short)}>
          Delete {r.short}
        </ContextMenuItem>
      )}
      {remote && (
        <ContextMenuItem
          variant="destructive"
          onClick={async () => {
            const [rem, ...rest] = r.short.split("/");
            const branch = rest.join("/");
            const c = await confirmAction({
              title: `Delete ${branch} on ${rem}?`,
              body: "This deletes the branch on the server for everyone. Undo cannot bring it back.",
              confirm: "Delete on server",
              destructive: true,
            });
            if (c.ok) await run(repo, "Delete remote branch", () => api.push(repo, { remote: rem, source: "", target: branch, delete: true }, `Delete ${r.short}`), { success: `Deleted ${r.short}` });
          }}
        >
          Delete on the server
        </ContextMenuItem>
      )}
    </>
  );
}

function PushTagItems({ repo, tag }: { repo: string; tag: string }) {
  return (
    <ContextMenuItem
      onClick={async () => {
        const remotes = (await api.refs(repo)).remotes;
        const remote = remotes.find((r) => r.name === "origin") ?? remotes[0];
        if (!remote) {
          toast.error("No remote to push to");
          return;
        }
        await run(repo, "Push tag", () => api.push(repo, { remote: remote.name, source: `refs/tags/${tag}`, target: `refs/tags/${tag}` }, `Push tag ${tag}`), {
          success: `Pushed ${tag} to ${remote.name}`,
        });
      }}
    >
      Push tag to the remote
    </ContextMenuItem>
  );
}
