import { useMemo, useState } from "react";
import {
  ArchiveIcon,
  ChevronRightIcon,
  CloudIcon,
  CrosshairIcon,
  EyeOffIcon,
  FolderIcon,
  GitBranchIcon,
  GitPullRequestIcon,
  LayersIcon,
  MonitorIcon,
  RefreshCwIcon,
  SearchIcon,
  SplitIcon,
  TagIcon,
} from "lucide-react";
import { cn } from "cn";
import { ContextMenu, ContextMenuCheckboxItem, ContextMenuContent, ContextMenuGroup, ContextMenuItem, ContextMenuLabel, ContextMenuSeparator, ContextMenuTrigger } from "@/components/ui/context-menu";
import { useRefs, useSubmodules } from "@/lib/queries";
import { useStore, useUi } from "@/lib/store";
import { api, errorMessage } from "@/lib/api";
import { confirmAction, promptText, run } from "@/lib/actions";
import { checkoutBranch, openRepo } from "@/lib/repo-actions";
import { relTime, short } from "@/lib/format";
import { dropHandlers, startRefDrag } from "@/lib/ref-dnd";
import { setSetting, useProfile, useRepoSettings } from "@/lib/settings";
import type { RefInfo, SidebarSection, Submodule } from "@/lib/types";
import { checkoutPullRequest, copyText, isGitlab, openUrl, PROVIDER_NAME, prMark, usePullRequests, useHosting } from "@/lib/hosting";
import { Spinner } from "@/components/ui/spinner";
import type { HostingItem, RefsPayload, RepoHosting } from "@/lib/types";
import { RefMenuItems } from "./ref-menu";

interface TreeNode {
  name: string;
  path: string;
  ref?: RefInfo;
  children: TreeNode[];
}

function buildTree(refs: RefInfo[], strip = 0): TreeNode[] {
  const root: TreeNode = { name: "", path: "", children: [] };
  for (const r of refs) {
    const parts = r.short.split("/").slice(strip);
    let node = root;
    parts.forEach((part, i) => {
      const leaf = i === parts.length - 1;
      let child = node.children.find((c) => c.name === part && !!c.ref === leaf && (!leaf || c.ref?.name === r.name));
      if (!child) {
        child = { name: part, path: parts.slice(0, i + 1).join("/"), children: [], ref: leaf ? r : undefined };
        node.children.push(child);
      }
      node = child;
    });
  }
  const sort = (n: TreeNode[]) => {
    n.sort((a, b) => (!!a.ref === !!b.ref ? a.name.localeCompare(b.name) : a.ref ? 1 : -1));
    n.forEach((c) => sort(c.children));
  };
  sort(root.children);
  return root.children;
}

const SECTIONS: { id: SidebarSection; label: string }[] = [
  { id: "branches", label: "Branches" },
  { id: "remotes", label: "Remotes" },
  { id: "pulls", label: "Pull requests" },
  { id: "tags", label: "Tags" },
  { id: "stashes", label: "Stashes" },
  { id: "worktrees", label: "Worktrees" },
  { id: "submodules", label: "Submodules" },
];

/** Which sections the left panel shows; on every section header's context menu. */
function SectionsMenu() {
  const hidden = useProfile()?.layout.hiddenSections ?? [];
  return (
    <ContextMenuContent>
      <ContextMenuGroup>
        <ContextMenuLabel>Show in the left panel</ContextMenuLabel>
        {SECTIONS.map((s) => (
          <ContextMenuCheckboxItem
            key={s.id}
            checked={!hidden.includes(s.id)}
            onCheckedChange={(on) => setSetting("profile", "layout.hiddenSections", on ? hidden.filter((h) => h !== s.id) : [...hidden, s.id])}
          >
            {s.label}
          </ContextMenuCheckboxItem>
        ))}
      </ContextMenuGroup>
    </ContextMenuContent>
  );
}

/** With every section hidden there is no header left to bring them back from. */
function AllHiddenNote() {
  const hidden = useProfile()?.layout.hiddenSections ?? [];
  if (hidden.length < SECTIONS.length) return null;
  return (
    <p className="px-3 py-2 text-[12px] text-muted-foreground">
      Every section is hidden.{" "}
      <button className="text-brand hover:underline" onClick={() => setSetting("profile", "layout.hiddenSections", [])}>
        Show them
      </button>
    </p>
  );
}

/** Open or closed as last left, per profile. */
function Section({ id, title, count, icon: Icon, children, action }: { id: SidebarSection; title: string; count?: number; icon: React.ElementType; children: React.ReactNode; action?: React.ReactNode }) {
  const layout = useProfile()?.layout;
  const closed = layout?.closedSections ?? [];
  const open = !closed.includes(id);
  if (layout?.hiddenSections.includes(id)) return null;
  return (
    <div className="flex flex-col" data-section={id}>
      <ContextMenu>
        <ContextMenuTrigger>
          <div className="group flex h-7 items-center gap-1.5 px-2 text-[12px] font-semibold text-muted-foreground">
            <button className="flex flex-1 items-center gap-1.5 hover:text-foreground" aria-expanded={open} onClick={() => setSetting("profile", "layout.closedSections", open ? [...closed, id] : closed.filter((c) => c !== id))}>
              <ChevronRightIcon className={cn("size-3 transition-transform", open && "rotate-90")} />
              <Icon className="size-3.5" />
              <span>{title}</span>
              {count != null && <span className="font-normal opacity-70 tabular">{count}</span>}
            </button>
            {action}
          </div>
        </ContextMenuTrigger>
        <SectionsMenu />
      </ContextMenu>
      {open && <div className="pb-2">{children}</div>}
    </div>
  );
}

function Row({
  depth,
  active,
  current,
  onClick,
  onDoubleClick,
  children,
  title,
  extra,
}: {
  depth: number;
  active?: boolean;
  current?: boolean;
  onClick?: () => void;
  onDoubleClick?: () => void;
  children: React.ReactNode;
  title?: string;
  extra?: React.HTMLAttributes<HTMLDivElement> & { draggable?: boolean };
}) {
  return (
    <div
      {...extra}
      className={cn(
        "relative flex h-6 cursor-default items-center gap-1.5 pr-2 text-[12.5px] hover:bg-row-hover",
        active && "bg-row-selected",
        current && "font-semibold text-brand",
      )}
      style={{ paddingLeft: 10 + depth * 12 }}
      onClick={onClick}
      onDoubleClick={onDoubleClick}
      title={title}
    >
      {children}
    </div>
  );
}

function RefTree({ repo, nodes, depth, headBranch, selected, filter }: { repo: string; nodes: TreeNode[]; depth: number; headBranch: string | null; selected: string; filter: string }) {
  const [closed, setClosed] = useState<Record<string, boolean>>({});
  const jumpTo = useStore((s) => s.jumpTo);
  const { hidden, solo } = useRepoSettings(repo).graph;
  return (
    <>
      {nodes.map((n) => {
        if (!n.ref) {
          const isClosed = closed[n.path] && !filter;
          return (
            <div key={`d:${n.path}`}>
              <Row depth={depth} onClick={() => setClosed({ ...closed, [n.path]: !closed[n.path] })}>
                <ChevronRightIcon className={cn("size-3 shrink-0 text-muted-foreground transition-transform", !isClosed && "rotate-90")} />
                <FolderIcon className="size-3.5 shrink-0 text-muted-foreground" />
                <span className="truncate">{n.name}</span>
              </Row>
              {!isClosed && <RefTree repo={repo} nodes={n.children} depth={depth + 1} headBranch={headBranch} selected={selected} filter={filter} />}
            </div>
          );
        }
        const r = n.ref;
        const Icon = r.kind === "tag" ? TagIcon : r.kind === "remote" ? CloudIcon : GitBranchIcon;
        const isHidden = hidden.includes(r.name) && !solo.length;
        const isSolo = solo.includes(r.name);
        return (
          <ContextMenu key={r.name}>
            <ContextMenuTrigger>
              <Row
                depth={depth}
                current={r.isHead}
                active={selected === r.commit}
                onClick={() => jumpTo(repo, r.commit, "commit")}
                onDoubleClick={() => r.kind !== "tag" && !r.isHead && checkoutBranch(repo, r.short, r.kind === "remote")}
                title={`${r.short}\n${r.subject}\n${relTime(r.date)} ago${r.kind !== "tag" ? "\nDrag onto another branch for merge, rebase and push" : ""}`}
                extra={{ draggable: r.kind !== "tag", onDragStart: (e) => startRefDrag(e, r), ...dropHandlers(repo, { kind: "ref", ref: r }, headBranch) }}
              >
                <span className="w-3 shrink-0" />
                <Icon className={cn("size-3.5 shrink-0", r.isHead ? "text-brand" : "text-muted-foreground")} />
                <span className={cn("truncate", isHidden && "opacity-45")}>{n.name}</span>
                {isHidden && <EyeOffIcon className="size-3 shrink-0 text-muted-foreground" aria-label="hidden in the graph" />}
                {isSolo && <CrosshairIcon className="size-3 shrink-0 text-brand" aria-label="soloed in the graph" />}
                {r.worktreePath && !r.isHead && <MonitorIcon className="size-3 shrink-0 text-muted-foreground" aria-label="checked out in another worktree" />}
                <span className="ml-auto flex shrink-0 items-center gap-1 text-[10.5px] font-normal text-muted-foreground tabular">
                  {r.upstreamGone && <span className="text-del">gone</span>}
                  {r.ahead > 0 && <span className="text-add">↑{r.ahead}</span>}
                  {r.behind > 0 && <span className="text-mod">↓{r.behind}</span>}
                </span>
              </Row>
            </ContextMenuTrigger>
            <ContextMenuContent>
              <RefMenuItems repo={repo} r={r} headBranch={headBranch} />
            </ContextMenuContent>
          </ContextMenu>
        );
      })}
    </>
  );
}

export function Sidebar({ repo }: { repo: string }) {
  const refs = useRefs(repo);
  const ui = useUi(repo);
  const jumpTo = useStore((s) => s.jumpTo);
  const setDialog = useStore((s) => s.setDialog);
  const [filter, setFilter] = useState("");
  const data = refs.data;
  const f = filter.trim().toLowerCase();
  const match = (s: string) => !f || s.toLowerCase().includes(f);
  const headBranch = data?.head.branch ?? null;

  const locals = useMemo(() => buildTree((data?.refs ?? []).filter((r) => r.kind === "local" && match(r.short))), [data, f]);
  const remotesByName = useMemo(() => {
    const groups = new Map<string, RefInfo[]>();
    for (const r of data?.refs ?? []) {
      if (r.kind !== "remote" || r.short.endsWith("/HEAD") || !match(r.short)) continue;
      const k = r.remote ?? r.short.split("/")[0];
      groups.set(k, [...(groups.get(k) ?? []), r]);
    }
    return [...groups.entries()].sort(([a], [b]) => a.localeCompare(b));
  }, [data, f]);
  const tags = useMemo(() => buildTree((data?.refs ?? []).filter((r) => r.kind === "tag" && match(r.short))), [data, f]);
  const stashes = (data?.stashes ?? []).filter((s) => match(s.message));
  const worktrees = data?.worktrees ?? [];
  const submodules = useSubmodules(repo).data ?? [];

  return (
    <div className="flex h-full flex-col bg-panel">
      <div className="flex h-9 shrink-0 items-center gap-2 border-b px-2">
        <SearchIcon className="size-3.5 text-muted-foreground" />
        <input className="min-w-0 flex-1 bg-transparent text-[12.5px] outline-none placeholder:text-muted-foreground" placeholder="Filter branches, tags, stashes" value={filter} onChange={(e) => setFilter(e.target.value)} />
      </div>
      <div className="min-h-0 flex-1 overflow-auto py-1">
        <AllHiddenNote />
        <Section id="branches" title="Branches" count={(data?.refs ?? []).filter((r) => r.kind === "local").length} icon={GitBranchIcon}>
          <RefTree repo={repo} nodes={locals} depth={0} headBranch={headBranch} selected={ui.selected} filter={f} />
        </Section>
        <Section
          id="remotes"
          title="Remotes"
          count={remotesByName.reduce((n, [, l]) => n + l.length, 0)}
          icon={CloudIcon}
          action={
            <button className="opacity-0 group-hover:opacity-80 hover:opacity-100" onClick={() => setDialog({ kind: "remotes", repo })}>
              Edit
            </button>
          }
        >
          {remotesByName.length === 0 && <p className="px-6 text-[12px] text-muted-foreground">No remotes.</p>}
          {remotesByName.map(([name, list]) => (
            <div key={name}>
              <Row depth={0}>
                <CloudIcon className="size-3.5 text-muted-foreground" />
                <span className="font-medium">{name}</span>
              </Row>
              <RefTree repo={repo} nodes={buildTree(list, 1)} depth={1} headBranch={headBranch} selected={ui.selected} filter={f} />
            </div>
          ))}
        </Section>
        <PullRequests repo={repo} refs={data} match={match} />
        <Section id="tags" title="Tags" count={(data?.refs ?? []).filter((r) => r.kind === "tag").length} icon={TagIcon}>
          <RefTree repo={repo} nodes={tags} depth={0} headBranch={headBranch} selected={ui.selected} filter={f} />
        </Section>
        <Section id="stashes" title="Stashes" count={data?.stashes.length} icon={ArchiveIcon}>
          {stashes.length === 0 && <p className="px-6 text-[12px] text-muted-foreground">None.</p>}
          {stashes.map((s) => (
            <ContextMenu key={s.sha}>
              <ContextMenuTrigger>
                <Row depth={0} active={ui.selected === s.sha} onClick={() => jumpTo(repo, s.sha, "stash")} title={`${s.name}\n${s.message}`}>
                  <span className="w-3 shrink-0" />
                  <ArchiveIcon className="size-3.5 shrink-0 text-muted-foreground" />
                  <span className="truncate">{s.message.replace(/^(WIP on|On) [^:]+: /, "")}</span>
                  <span className="ml-auto shrink-0 text-[10.5px] text-muted-foreground">{relTime(s.time)}</span>
                </Row>
              </ContextMenuTrigger>
              <ContextMenuContent>
                <ContextMenuItem onClick={() => run(repo, "Apply stash", () => api.stashApply(repo, s.name, false), { success: "Applied stash" })}>Apply</ContextMenuItem>
                <ContextMenuItem onClick={() => run(repo, "Pop stash", () => api.stashApply(repo, s.name, true), { success: "Popped stash" })}>Pop (apply and drop)</ContextMenuItem>
                <ContextMenuItem onClick={() => run(repo, "Apply stash", () => api.stashApply(repo, s.name, false, true), { success: "Applied stash with its staged changes" })}>
                  Apply with staged changes
                </ContextMenuItem>
                <ContextMenuSeparator />
                <ContextMenuItem
                  variant="destructive"
                  onClick={async () => {
                    const c = await confirmAction({ title: "Drop this stash?", body: s.message, confirm: "Drop", destructive: true });
                    if (c.ok) await run(repo, "Drop stash", () => api.stashDrop(repo, s.name), { success: "Dropped stash" });
                  }}
                >
                  Drop
                </ContextMenuItem>
              </ContextMenuContent>
            </ContextMenu>
          ))}
        </Section>
        {worktrees.length > 1 && (
          <Section id="worktrees" title="Worktrees" count={worktrees.length} icon={SplitIcon}>
            {worktrees.map((w) => (
              <Row key={w.path} depth={0} current={w.isCurrent} onDoubleClick={() => !w.isCurrent && openRepo(w.path)} title={w.path}>
                <span className="w-3 shrink-0" />
                <MonitorIcon className="size-3.5 shrink-0 text-muted-foreground" />
                <span className="truncate">{w.branch ?? "detached"}</span>
                <span className="ml-auto truncate text-[10.5px] text-muted-foreground">{w.path.split(/[\\/]/).pop()}</span>
              </Row>
            ))}
          </Section>
        )}
        <Section
          id="submodules"
          title="Submodules"
          count={submodules.length}
          icon={LayersIcon}
          action={
            <button className="opacity-0 group-hover:opacity-80 hover:opacity-100" onClick={() => setDialog({ kind: "submodule-add", repo })}>
              Add
            </button>
          }
        >
          {submodules.length === 0 && <p className="px-6 text-[12px] text-muted-foreground">None.</p>}
          {submodules.map((s) => (
            <SubmoduleRow key={s.path} repo={repo} s={s} />
          ))}
        </Section>
      </div>
    </div>
  );
}

/** Open pull requests of the remote's repository. Loads only when asked, since it calls the service. */
function PullRequests({ repo, refs, match }: { repo: string; refs: RefsPayload | undefined; match: (s: string) => boolean }) {
  const h = useHosting(repo).data;
  const pulls = usePullRequests(repo);
  const setDialog = useStore((s) => s.setDialog);
  if (!h) return null;
  const title = isGitlab(h.provider) ? "Merge requests" : "Pull requests";
  const list = (pulls.data ?? []).filter((p) => match(`${p.title} ${p.head} ${p.author} ${p.number}`));
  const hint = "px-6 text-[12px] text-muted-foreground";
  return (
    <Section
      id="pulls"
      title={title}
      count={pulls.data?.length}
      icon={GitPullRequestIcon}
      action={
        <span className="flex items-center gap-2 opacity-0 group-hover:opacity-80">
          {h.connected && (
            <button className="hover:opacity-100" title={`Load ${title.toLowerCase()} from ${PROVIDER_NAME[h.provider]}`} aria-label={`Refresh ${title.toLowerCase()}`} onClick={() => pulls.refetch()}>
              <RefreshCwIcon className="size-3" />
            </button>
          )}
          <button className="hover:opacity-100" onClick={() => setDialog({ kind: "pull-request", repo })}>
            New
          </button>
        </span>
      }
    >
      {!h.connected ? (
        <p className={hint}>
          <button className="text-brand hover:underline" onClick={() => setDialog({ kind: "settings", tab: "integrations" })}>
            Connect {PROVIDER_NAME[h.provider]}
          </button>{" "}
          to list them here.
        </p>
      ) : pulls.isFetching && !pulls.data ? (
        <p className={cn(hint, "flex items-center gap-1.5")}>
          <Spinner className="size-3" /> Asking {PROVIDER_NAME[h.provider]}…
        </p>
      ) : pulls.error ? (
        <p className="px-6 text-[12px] text-del">{errorMessage(pulls.error)}</p>
      ) : !pulls.data ? (
        <button className="px-6 text-left text-[12px] text-brand hover:underline" onClick={() => pulls.refetch()}>
          Load open {title.toLowerCase()} of {h.owner}/{h.name}
        </button>
      ) : list.length === 0 ? (
        <p className={hint}>{pulls.data.length ? "None match the filter." : "None open."}</p>
      ) : (
        list.map((p) => <PullRow key={p.number} repo={repo} p={p} h={h} refs={refs} />)
      )}
    </Section>
  );
}

function PullRow({ repo, p, h, refs }: { repo: string; p: HostingItem; h: RepoHosting; refs: RefsPayload | undefined }) {
  const ui = useUi(repo);
  const jumpTo = useStore((s) => s.jumpTo);
  const site = PROVIDER_NAME[h.provider];
  const tip = (refs?.refs ?? []).find((r) => (!p.cross && r.kind === "remote" && r.short === `${h.remote}/${p.head}`) || (r.kind === "local" && r.short === `pr/${p.number}`));
  return (
    <ContextMenu>
      <ContextMenuTrigger>
        <Row
          depth={0}
          active={!!tip && ui.selected === tip.commit}
          onClick={() => tip && jumpTo(repo, tip.commit, "commit")}
          onDoubleClick={() => checkoutPullRequest(repo, p, h)}
          title={`${prMark(h.provider)}${p.number} ${p.title}\n${p.author}: ${p.head} into ${p.base}${p.cross ? " (from a fork)" : ""}${p.draft ? "\nDraft" : ""}\nDouble-click to check it out`}
        >
          <span className="w-3 shrink-0" />
          <GitPullRequestIcon className={cn("size-3.5 shrink-0", p.draft ? "text-muted-foreground" : "text-add")} />
          <span className={cn("truncate", p.draft && "text-muted-foreground")}>{p.title}</span>
          <span className="ml-auto shrink-0 text-[10.5px] text-muted-foreground tabular">
            {prMark(h.provider)}
            {p.number}
          </span>
        </Row>
      </ContextMenuTrigger>
      <ContextMenuContent>
        <ContextMenuItem onClick={() => checkoutPullRequest(repo, p, h)}>Check out {p.cross ? `as pr/${p.number}` : p.head}</ContextMenuItem>
        <ContextMenuItem onClick={() => openUrl(p.url)}>Open on {site}</ContextMenuItem>
        <ContextMenuSeparator />
        <ContextMenuItem onClick={() => copyText(p.url)}>Copy link</ContextMenuItem>
        <ContextMenuItem onClick={() => copyText(p.head, "Branch name")}>Copy branch name</ContextMenuItem>
      </ContextMenuContent>
    </ContextMenu>
  );
}

const SUB_STATE: Record<Submodule["state"], { word: string; color: string }> = {
  current: { word: "", color: "text-muted-foreground" },
  moved: { word: "moved", color: "text-conflict" },
  uninitialized: { word: "not initialised", color: "text-del" },
  conflict: { word: "conflict", color: "text-del" },
};

function SubmoduleRow({ repo, s }: { repo: string; s: Submodule }) {
  const full = `${repo}\\${s.path.replace(/\//g, "\\")}`;
  const one = [s.path];
  const state = SUB_STATE[s.state];
  const update = (remote: boolean) =>
    run(repo, "Update submodule", () => api.submoduleUpdate(repo, one, { init: true, recursive: true, remote }), { success: `Updated ${s.path}` });
  const lines = [s.path, s.url ?? "no URL in .gitmodules", s.recorded && `Recorded ${short(s.recorded)}`, s.checkedOut && s.checkedOut !== s.recorded && `Checked out ${short(s.checkedOut)}`];
  return (
    <ContextMenu>
      <ContextMenuTrigger>
        <Row depth={0} onDoubleClick={() => s.state !== "uninitialized" && openRepo(full)} title={[...lines.filter(Boolean), "Double-click to open it as a repository"].join("\n")}>
          <span className="w-3 shrink-0" />
          <LayersIcon className="size-3.5 shrink-0 text-muted-foreground" />
          <span className="truncate">{s.path.split("/").pop()}</span>
          {s.dirty && <span className="text-[10.5px] text-mod" title="Has uncommitted changes">●</span>}
          <span className={cn("ml-auto text-[10.5px]", state.color)}>{state.word}</span>
        </Row>
      </ContextMenuTrigger>
      <ContextMenuContent>
        <ContextMenuItem disabled={s.state === "uninitialized"} onClick={() => openRepo(full)}>
          Open as repository
        </ContextMenuItem>
        <ContextMenuSeparator />
        <ContextMenuItem onClick={() => update(false)}>{s.state === "uninitialized" ? "Initialize and check out" : "Update to the recorded commit"}</ContextMenuItem>
        <ContextMenuItem onClick={() => update(true)}>Update to the newest commit on {s.branch ?? "the default branch"}</ContextMenuItem>
        <ContextMenuItem onClick={() => run(repo, "Sync submodule URL", () => api.submoduleSync(repo, one), { success: `Synced the URL of ${s.path}` })}>Sync URL from .gitmodules</ContextMenuItem>
        <ContextMenuSeparator />
        <ContextMenuItem
          onClick={async () => {
            const url = await promptText({ title: `URL of ${s.path}`, label: "Repository URL", initial: s.url ?? "", confirm: "Change URL", validate: (v) => (v.trim().startsWith("-") ? "Not a repository URL" : null) });
            if (url) await run(repo, "Change submodule URL", () => api.submoduleSetUrl(repo, s.path, url), { success: `Changed the URL of ${s.path}` });
          }}
        >
          Change URL…
        </ContextMenuItem>
        <ContextMenuItem
          onClick={async () => {
            const b = await promptText({ title: `Branch ${s.path} follows`, body: "Used by Update to the newest commit.", label: "Branch", initial: s.branch ?? "", confirm: "Save" });
            if (b) await run(repo, "Set submodule branch", () => api.submoduleSetBranch(repo, s.path, b), { success: `${s.path} follows ${b}` });
          }}
        >
          Follow branch…
        </ContextMenuItem>
        {s.branch && (
          <ContextMenuItem onClick={() => run(repo, "Set submodule branch", () => api.submoduleSetBranch(repo, s.path, null), { success: `${s.path} follows the remote's default branch` })}>
            Follow the default branch
          </ContextMenuItem>
        )}
        <ContextMenuItem onClick={() => navigator.clipboard.writeText(s.path)}>Copy path</ContextMenuItem>
        {s.state !== "uninitialized" && (
          <>
            <ContextMenuSeparator />
            <ContextMenuItem
              variant="destructive"
              onClick={async () => {
                const c = await confirmAction({
                  title: `Deinitialize ${s.path}?`,
                  body: "Its folder is emptied and it stops being checked out here. It stays recorded in the repository, so Initialize brings it back.",
                  confirm: "Deinitialize",
                  destructive: true,
                  checkbox: s.dirty ? "Also throw away its uncommitted changes" : undefined,
                });
                if (c.ok) await run(repo, "Deinitialize submodule", () => api.submoduleDeinit(repo, one, c.checked), { success: `Deinitialized ${s.path}` });
              }}
            >
              Deinitialize…
            </ContextMenuItem>
          </>
        )}
      </ContextMenuContent>
    </ContextMenu>
  );
}
