import { AlertTriangleIcon } from "lucide-react";
import { Button } from "@/components/ui/button";
import { useRefs, useStatus } from "@/lib/queries";
import { run } from "@/lib/actions";
import { api } from "@/lib/api";
import { useStore } from "@/lib/store";
import { plural, short } from "@/lib/format";

export function StateBanner({ repo }: { repo: string }) {
  const refs = useRefs(repo);
  const status = useStatus(repo);
  const setCenter = useStore((s) => s.setCenter);
  const state = refs.data?.state;
  if (!state || state.kind === "clean" || state.kind === "bisecting") return null;
  const conflicts = status.data?.conflicted ?? [];

  let text = "";
  let which: "merge" | "rebase" | "cherryPick" | "revert" | null = null;
  switch (state.kind) {
    case "merging":
      text = "Merging";
      which = "merge";
      break;
    case "rebasing":
      text = `Rebasing${state.headName ? ` ${state.headName}` : ""}${state.step && state.total ? `, step ${state.step} of ${state.total}` : ""}`;
      which = "rebase";
      break;
    case "cherryPicking":
      text = `Cherry-picking ${short(state.head)}`;
      which = "cherryPick";
      break;
    case "reverting":
      text = `Reverting ${short(state.head)}`;
      which = "revert";
      break;
    case "applyingMailbox":
      text = "Applying patches (git am)";
      break;
  }
  const act = (action: "continue" | "abort" | "skip") =>
    which && run(repo, `${text}: ${action}`, () => api.sequencer(repo, which!, action), { success: action === "abort" ? "Stopped and restored" : null });

  return (
    <div className="flex shrink-0 items-center gap-3 border-b bg-conflict/15 px-3 py-1.5">
      <AlertTriangleIcon className="size-4 text-conflict" />
      <span className="font-semibold">{text}</span>
      <span className="text-muted-foreground">
        {conflicts.length > 0 ? `${plural(conflicts.length, "conflicted file")} to resolve` : "No conflicts left. Continue when ready."}
      </span>
      {conflicts.length > 0 && (
        <Button size="sm" variant="outline" onClick={() => setCenter(repo, { kind: "conflict", path: conflicts[0].path, code: conflicts[0].code })}>
          Resolve
        </Button>
      )}
      <div className="ml-auto flex gap-2">
        {which && (
          <>
            {which !== "merge" && (
              <Button size="sm" variant="ghost" onClick={() => act("skip")}>
                Skip this commit
              </Button>
            )}
            <Button size="sm" variant="outline" onClick={() => act("abort")}>
              Abort
            </Button>
            <Button size="sm" disabled={conflicts.length > 0} onClick={() => act("continue")}>
              Continue
            </Button>
          </>
        )}
      </div>
    </div>
  );
}
