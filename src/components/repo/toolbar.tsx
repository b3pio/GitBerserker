import {
  ArrowDownToLineIcon,
  ArrowUpFromLineIcon,
  ChevronDownIcon,
  ExternalLinkIcon,
  FileDiffIcon,
  FolderIcon,
  GitBranchPlusIcon,
  RefreshCwIcon,
  ShieldCheckIcon,
  SplitIcon,
  SquareTerminalIcon,
  ArchiveRestoreIcon,
  ArchiveIcon,
  UserRoundIcon,
  WandSparklesIcon,
  GlobeIcon,
  HardDriveDownloadIcon,
} from "lucide-react";
import { cn } from "cn";
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuSeparator, DropdownMenuTrigger } from "@/components/ui/dropdown-menu";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { useIdentity, useLfsPatterns, useRefs, useStatus } from "@/lib/queries";
import { useStore, useUi } from "@/lib/store";
import { fetchAll, popStash, pull, push, stashQuick, newBranch, openInEditor, openTerminal, revealPath } from "@/lib/repo-actions";
import { BranchSwitcher } from "./branch-switcher";
import { GitflowMenu } from "./gitflow-menu";
import { PredictBadge } from "./predict-view";

export const useToolbarLabels = () => useStore((s) => s.settings?.ui.showToolbarLabels ?? true);

function ToolButton({
  icon: Icon,
  label,
  hint,
  onClick,
  onContextMenu,
  badge,
  active,
}: {
  icon: React.ElementType;
  label: string;
  hint?: string;
  onClick: () => void;
  onContextMenu?: () => void;
  badge?: number | string | null;
  active?: boolean;
}) {
  const labels = useToolbarLabels();
  const tip = labels ? hint : hint ? `${label}: ${hint}` : label;
  return (
    <Tooltip>
      <TooltipTrigger
        render={
          <button
            aria-label={label}
            className={cn(
              "relative flex h-12 min-w-12 flex-col items-center justify-center gap-0.5 rounded-md px-2 text-[11px] text-muted-foreground hover:bg-row-hover hover:text-foreground",
              !labels && "min-w-10",
              active && "bg-row-selected text-foreground",
            )}
            onClick={onClick}
            onContextMenu={
              onContextMenu &&
              ((e) => {
                e.preventDefault();
                onContextMenu();
              })
            }
          />
        }
      >
        <Icon className="size-[18px]" />
        {labels && <span>{label}</span>}
        {badge != null && badge !== 0 && (
          <span className="absolute top-1 right-1 rounded-full bg-brand px-1 text-[9.5px] leading-[14px] font-bold text-brand-ink tabular">{badge}</span>
        )}
      </TooltipTrigger>
      {tip && <TooltipContent>{tip}</TooltipContent>}
    </Tooltip>
  );
}

export function Toolbar({ repo }: { repo: string }) {
  const refs = useRefs(repo);
  const status = useStatus(repo);
  const identity = useIdentity(repo);
  const ui = useUi(repo);
  const setDialog = useStore((s) => s.setDialog);
  const setCenter = useStore((s) => s.setCenter);
  const terminalOpen = useStore((s) => !!s.terminals[repo]);
  const toggleTerminal = useStore((s) => s.toggleTerminal);
  const head = refs.data?.head;
  const local = refs.data?.refs.find((r) => r.kind === "local" && r.isHead);
  const behind = status.data?.behind ?? 0;
  const ahead = status.data?.ahead ?? 0;
  const stashes = refs.data?.stashes.length ?? 0;
  const usesLfs = (useLfsPatterns(repo).data ?? []).some((p) => !p.excluded);

  return (
    <div className="flex h-14 shrink-0 items-center gap-1 border-b px-2">
      <BranchSwitcher repo={repo} />
      <div className="mx-1 h-8 w-px bg-border" />
      <div className="flex items-center">
        <ToolButton icon={ArrowDownToLineIcon} label="Pull" hint={`Pull ${local?.upstream ?? ""}`} badge={behind || null} onClick={() => pull(repo)} />
        <DropdownMenu>
          <DropdownMenuTrigger render={<button className="flex h-12 w-4 items-center justify-center rounded-md text-muted-foreground hover:bg-row-hover hover:text-foreground" />}>
            <ChevronDownIcon className="size-3" />
          </DropdownMenuTrigger>
          <DropdownMenuContent>
            <DropdownMenuItem onClick={() => fetchAll(repo)}>Fetch all</DropdownMenuItem>
            <DropdownMenuItem onClick={() => pull(repo, "ffOnly")}>Pull, fast-forward only</DropdownMenuItem>
            <DropdownMenuItem onClick={() => pull(repo, "merge")}>Pull and merge</DropdownMenuItem>
            <DropdownMenuItem onClick={() => pull(repo, "rebase")}>Pull and rebase</DropdownMenuItem>
          </DropdownMenuContent>
        </DropdownMenu>
        <ToolButton icon={ArrowUpFromLineIcon} label="Push" hint={local?.upstream ? `Push to ${local.upstream}` : "Push and choose an upstream"} badge={ahead || null} onClick={() => push(repo)} />
        <DropdownMenu>
          <DropdownMenuTrigger render={<button className="flex h-12 w-4 items-center justify-center rounded-md text-muted-foreground hover:bg-row-hover hover:text-foreground" />}>
            <ChevronDownIcon className="size-3" />
          </DropdownMenuTrigger>
          <DropdownMenuContent>
            <DropdownMenuItem onClick={() => push(repo)}>Push</DropdownMenuItem>
            <DropdownMenuItem onClick={() => setDialog({ kind: "push", repo, branch: head?.branch ?? null })}>Push to…</DropdownMenuItem>
            <DropdownMenuSeparator />
            <DropdownMenuItem variant="destructive" onClick={() => push(repo, true)}>
              Force push with lease
            </DropdownMenuItem>
          </DropdownMenuContent>
        </DropdownMenu>
        <ToolButton icon={RefreshCwIcon} label="Fetch" hint="Fetch all remotes (Ctrl+Shift+F)" onClick={() => fetchAll(repo)} />
      </div>
      <div className="mx-1 h-8 w-px bg-border" />
      <ToolButton icon={GitBranchPlusIcon} label="Branch" hint="New branch from HEAD" onClick={() => newBranch(repo)} />
      <ToolButton icon={ArchiveIcon} label="Stash" hint="Stash everything (right-click the WIP row for options)" onClick={() => stashQuick(repo)} />
      <ToolButton icon={ArchiveRestoreIcon} label="Pop" hint="Pop the newest stash" badge={stashes || null} onClick={() => popStash(repo)} />
      <div className="mx-1 h-8 w-px bg-border" />
      <ToolButton icon={WandSparklesIcon} label="Compose" hint="Split your changes into several commits" active={ui.center.kind === "compose"} onClick={() => setCenter(repo, ui.center.kind === "compose" ? { kind: "graph" } : { kind: "compose" })} />
      <ToolButton icon={ShieldCheckIcon} label="Conflicts" hint="Check for conflicts with other branches" active={ui.center.kind === "predict"} onClick={() => setCenter(repo, ui.center.kind === "predict" ? { kind: "graph" } : { kind: "predict" })} />
      <ToolButton icon={SplitIcon} label="Worktrees" hint="Extra working folders" badge={(refs.data?.worktrees.length ?? 1) > 1 ? (refs.data?.worktrees.length ?? 1) - 1 : null} onClick={() => setDialog({ kind: "worktrees", repo })} />
      <ToolButton icon={FileDiffIcon} label="Patches" hint="Create or apply a patch file" onClick={() => setDialog({ kind: "patch", repo, mode: "export" })} />
      <GitflowMenu repo={repo} />
      {usesLfs && <ToolButton icon={HardDriveDownloadIcon} label="LFS" hint="Git LFS: patterns, files and locks" onClick={() => setDialog({ kind: "lfs", repo })} />}
      <div className="ml-auto flex items-center gap-1">
        <PredictBadge repo={repo} />
        <DropdownMenu>
          <DropdownMenuTrigger render={<button className="flex h-9 items-center gap-2 rounded-md px-2 text-muted-foreground hover:bg-row-hover hover:text-foreground" />}>
            <UserRoundIcon className="size-4" />
            <span className="max-w-40 truncate text-[12px]">{identity.data?.name || "No identity"}</span>
          </DropdownMenuTrigger>
          <DropdownMenuContent align="end">
            <DropdownMenuItem onClick={() => setDialog({ kind: "identity", repo })}>Commit identity and profiles…</DropdownMenuItem>
            <DropdownMenuItem onClick={() => setDialog({ kind: "remotes", repo })}>
              <GlobeIcon /> Remotes…
            </DropdownMenuItem>
          </DropdownMenuContent>
        </DropdownMenu>
        <ToolButton
          icon={SquareTerminalIcon}
          label="Terminal"
          hint="Terminal in this window (Ctrl+`); right-click for your external terminal"
          active={terminalOpen}
          onClick={() => toggleTerminal(repo)}
          onContextMenu={() => openTerminal(repo)}
        />
        <ToolButton icon={FolderIcon} label="Folder" onClick={() => revealPath(repo)} />
        <ToolButton icon={ExternalLinkIcon} label="Editor" onClick={() => openInEditor(repo)} />
      </div>
    </div>
  );
}
