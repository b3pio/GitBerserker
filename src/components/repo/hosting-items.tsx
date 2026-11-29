import { ContextMenuItem, ContextMenuSeparator } from "@/components/ui/context-menu";
import { copyLink, openLink, PROVIDER_NAME, prWord, serviceBranch, useHosting } from "@/lib/hosting";
import { useStore } from "@/lib/store";
import type { RefInfo } from "@/lib/types";

/** Branch menu: create a pull request from it, open it on the service. */
export function HostingRefItems({ repo, r }: { repo: string; r: RefInfo }) {
  const h = useHosting(repo).data;
  const setDialog = useStore((s) => s.setDialog);
  if (!h || r.kind === "tag") return null;
  const onService = serviceBranch(r, h);
  const canPr = r.kind === "local" || !!onService;
  if (!canPr) return null;
  return (
    <>
      <ContextMenuSeparator />
      {canPr && (
        <ContextMenuItem onClick={() => setDialog({ kind: "pull-request", repo, head: r.kind === "local" ? { local: r.short } : { remote: onService! } })}>
          Create {prWord(h.provider)} from {r.short}…
        </ContextMenuItem>
      )}
      {onService && (
        <>
          <ContextMenuItem onClick={() => openLink(repo, { kind: "branch", name: onService })}>Open {onService} on {PROVIDER_NAME[h.provider]}</ContextMenuItem>
          <ContextMenuItem onClick={() => copyLink(repo, { kind: "branch", name: onService })}>Copy link to branch</ContextMenuItem>
        </>
      )}
    </>
  );
}

export function HostingCommitItems({ repo, sha }: { repo: string; sha: string }) {
  const h = useHosting(repo).data;
  if (!h) return null;
  return (
    <>
      <ContextMenuSeparator />
      <ContextMenuItem onClick={() => openLink(repo, { kind: "commit", sha })}>Open commit on {PROVIDER_NAME[h.provider]}</ContextMenuItem>
      <ContextMenuItem onClick={() => copyLink(repo, { kind: "commit", sha })}>Copy link to commit</ContextMenuItem>
    </>
  );
}

export function HostingFileItems({ repo, rev, path }: { repo: string; rev: string; path: string }) {
  const h = useHosting(repo).data;
  if (!h) return null;
  return (
    <>
      <ContextMenuSeparator />
      <ContextMenuItem onClick={() => openLink(repo, { kind: "file", rev, path })}>Open file on {PROVIDER_NAME[h.provider]}</ContextMenuItem>
      <ContextMenuItem onClick={() => copyLink(repo, { kind: "file", rev, path })}>Copy link to file</ContextMenuItem>
    </>
  );
}
