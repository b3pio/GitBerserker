import { WorkflowIcon } from "lucide-react";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuGroup,
  DropdownMenuItem,
  DropdownMenuLabel,
  DropdownMenuSeparator,
  DropdownMenuSub,
  DropdownMenuSubContent,
  DropdownMenuSubTrigger,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { run } from "@/lib/actions";
import { api } from "@/lib/api";
import { useGitflow } from "@/lib/queries";
import { useStore } from "@/lib/store";
import type { FlowBranch, FlowKind } from "@/lib/types";

const STARTABLE: { kind: FlowKind; label: string }[] = [
  { kind: "feature", label: "Start feature…" },
  { kind: "release", label: "Start release…" },
  { kind: "hotfix", label: "Start hotfix…" },
];

export function GitflowMenu({ repo }: { repo: string }) {
  const status = useGitflow(repo);
  const setDialog = useStore((s) => s.setDialog);
  const data = status.data;
  const active = data?.initialized ? data.branches.filter((b) => b.kind !== "support") : [];
  const canPublish = (b: FlowBranch) => !b.published && (data?.remotes.length ?? 0) > 0;
  const labels = useStore((s) => s.settings?.ui.showToolbarLabels ?? true);

  return (
    <DropdownMenu>
      <DropdownMenuTrigger
        title="Gitflow: feature, release and hotfix branches"
        aria-label="Gitflow"
        render={<button className="relative flex h-12 min-w-10 flex-col items-center justify-center gap-0.5 rounded-md px-2 text-[11px] text-muted-foreground hover:bg-row-hover hover:text-foreground aria-expanded:bg-row-selected aria-expanded:text-foreground" />}
      >
        <WorkflowIcon className="size-[18px]" />
        {labels && <span>Gitflow</span>}
        {active.length > 0 && <span className="absolute top-1 right-1 rounded-full bg-brand px-1 text-[9.5px] leading-[14px] font-bold text-brand-ink tabular">{active.length}</span>}
      </DropdownMenuTrigger>
      <DropdownMenuContent className="w-64">
        {data?.initialized ? (
          <>
            <DropdownMenuGroup>
              {STARTABLE.map((s) => (
                <DropdownMenuItem key={s.kind} onClick={() => setDialog({ kind: "gitflow-start", repo, flow: s.kind })}>
                  {s.label}
                </DropdownMenuItem>
              ))}
            </DropdownMenuGroup>
            {active.length > 0 && (
              <>
                <DropdownMenuSeparator />
                <DropdownMenuGroup>
                  <DropdownMenuLabel>Open branches</DropdownMenuLabel>
                  {active.map((b) => (
                    <DropdownMenuSub key={b.branch}>
                      <DropdownMenuSubTrigger>
                        <span className={b.current ? "truncate font-semibold text-brand" : "truncate"}>{b.branch}</span>
                      </DropdownMenuSubTrigger>
                      <DropdownMenuSubContent className="w-44">
                        <DropdownMenuItem onClick={() => setDialog({ kind: "gitflow-finish", repo, flow: b.kind, name: b.name })}>Finish…</DropdownMenuItem>
                        {canPublish(b) && (
                          <DropdownMenuItem onClick={() => run(repo, "Publish", () => api.gitflowPublish(repo, b.kind, b.name), { success: `Published ${b.branch}` })}>Publish</DropdownMenuItem>
                        )}
                      </DropdownMenuSubContent>
                    </DropdownMenuSub>
                  ))}
                </DropdownMenuGroup>
              </>
            )}
            <DropdownMenuSeparator />
            <DropdownMenuItem onClick={() => setDialog({ kind: "gitflow", repo })}>Gitflow settings…</DropdownMenuItem>
          </>
        ) : (
          <DropdownMenuItem onClick={() => setDialog({ kind: "gitflow", repo })}>Initialize Gitflow…</DropdownMenuItem>
        )}
      </DropdownMenuContent>
    </DropdownMenu>
  );
}
