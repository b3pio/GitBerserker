import { memo, useEffect, useMemo, useRef, useState } from "react";
import { useVirtualizer } from "@tanstack/react-virtual";
import { writeText } from "@tauri-apps/plugin-clipboard-manager";
import { toast } from "sonner";
import { ArchiveIcon, CheckIcon, ChevronDownIcon, ChevronUpIcon, CloudIcon, EyeOffIcon, SearchIcon, TagIcon, XIcon } from "lucide-react";
import { cn } from "cn";
import { ContextMenu, ContextMenuContent, ContextMenuItem, ContextMenuSeparator, ContextMenuTrigger } from "@/components/ui/context-menu";
import { Spinner } from "@/components/ui/spinner";
import { isClean, useGraph, useRefs, useStatus } from "@/lib/queries";
import { useSlow } from "@/lib/hooks";
import { useStore, useUi } from "@/lib/store";
import { api } from "@/lib/api";
import { confirmAction, run } from "@/lib/actions";
import { checkoutBranch, cherryPick, discardAll, revertCommit } from "@/lib/repo-actions";
import { authorColor, authorInk, commitDate, fullTime, initials, laneColor, short } from "@/lib/format";
import { patchSettings, setSetting, useRepoSettings } from "@/lib/settings";
import { carriesRef, dropHandlers, startRefDrag } from "@/lib/ref-dnd";
import type { Commit, GraphColumn, GraphRow, RefInfo, StashInfo } from "@/lib/types";
import { RefMenuItems } from "./ref-menu";
import { HostingCommitItems } from "./hosting-items";

const ROW = 26;
const LANE = 14;
const MAX_LANES = 22;

const COLUMNS: { id: GraphColumn; label: string; width: number; min: number }[] = [
  { id: "refs", label: "Branch and tag", width: 192, min: 72 },
  { id: "graph", label: "Graph", width: 0, min: 48 },
  { id: "author", label: "Author", width: 150, min: 64 },
  { id: "date", label: "Date", width: 80, min: 48 },
  { id: "sha", label: "SHA", width: 80, min: 56 },
];

function segPath(x1: number, y1: number, x2: number, y2: number) {
  if (x1 === x2) return `M${x1} ${y1}L${x2} ${y2}`;
  const my = (y1 + y2) / 2;
  return `M${x1} ${y1}C${x1} ${my} ${x2} ${my} ${x2} ${y2}`;
}

const Lanes = memo(function Lanes({ row, width, isHead, isMerge }: { row: GraphRow; width: number; isHead: boolean; isMerge: boolean }) {
  const ys = [0, ROW / 2, ROW];
  const cx = row.col * LANE + LANE / 2 + 4;
  const cy = ROW / 2;
  const color = laneColor(row.color);
  return (
    <svg width={width} height={ROW} className="block shrink-0 overflow-hidden">
      {row.segs.map((s, i) =>
        s[0] < MAX_LANES || s[2] < MAX_LANES ? (
          <path
            key={i}
            d={segPath(s[0] * LANE + LANE / 2 + 4, ys[s[1]], s[2] * LANE + LANE / 2 + 4, ys[s[3]])}
            stroke={laneColor(s[4])}
            strokeWidth={1.75}
            fill="none"
            strokeDasharray={row.kind === "wip" && s[0] === row.col && s[1] === 1 ? "2 2.5" : undefined}
          />
        ) : null,
      )}
      {row.kind === "wip" ? (
        <circle cx={cx} cy={cy} r={5} fill="var(--app-bg)" stroke={color} strokeWidth={1.75} strokeDasharray="2 2" />
      ) : row.kind === "stash" ? (
        <rect x={cx - 4.5} y={cy - 4.5} width={9} height={9} rx={2} fill="var(--app-bg)" stroke={color} strokeWidth={1.75} />
      ) : isHead ? (
        <>
          <circle cx={cx} cy={cy} r={7} fill="none" stroke="var(--accent)" strokeWidth={1.5} />
          <circle cx={cx} cy={cy} r={4} fill="var(--accent)" />
        </>
      ) : isMerge ? (
        <circle cx={cx} cy={cy} r={3.5} fill="var(--app-bg)" stroke={color} strokeWidth={1.75} />
      ) : (
        <circle cx={cx} cy={cy} r={4.5} fill={color} />
      )}
    </svg>
  );
});

function RefPill({ r, color, repo, headBranch }: { r: RefInfo; color: string; repo: string; headBranch: string | null }) {
  const isHead = r.kind === "local" && r.isHead;
  const Icon = r.kind === "tag" ? TagIcon : r.kind === "remote" ? CloudIcon : null;
  return (
    <ContextMenu>
      <ContextMenuTrigger
        render={
          <span
            draggable={r.kind !== "tag"}
            onDragStart={(e) => startRefDrag(e, r)}
            {...dropHandlers(repo, { kind: "ref", ref: r }, headBranch)}
            className={cn(
              "inline-flex h-[18px] max-w-[11rem] shrink-0 items-center gap-1 rounded-[4px] px-1.5 text-[11px] leading-none font-medium",
              isHead && "bg-brand text-brand-ink",
              !isHead && r.kind === "local" && "text-[var(--pill)]",
              r.kind === "remote" && "border border-[var(--pill)]/45 text-[var(--pill)]",
              r.kind === "tag" && "border border-foreground/25 text-foreground",
            )}
            style={{ "--pill": color, backgroundColor: !isHead && r.kind === "local" ? `color-mix(in srgb, ${color} 15%, transparent)` : undefined } as React.CSSProperties}
            onDoubleClick={(e) => {
              e.stopPropagation();
              if (r.kind !== "tag" && !r.isHead) checkoutBranch(repo, r.short, r.kind === "remote");
            }}
            title={r.kind === "tag" ? r.short : `${r.short}\nDrag onto another branch or a commit for merge, rebase and push`}
          />
        }
      >
        {Icon && <Icon className="size-3 shrink-0" />}
        <span className="truncate">{r.short}</span>
      </ContextMenuTrigger>
      <ContextMenuContent>
        <RefMenuItems repo={repo} r={r} headBranch={headBranch} />
      </ContextMenuContent>
    </ContextMenu>
  );
}

function Avatar({ name, email }: { name: string; email: string }) {
  return (
    <span className="flex size-[18px] shrink-0 items-center justify-center rounded-full text-[8.5px] font-bold" style={{ background: authorColor(email), color: authorInk(email) }} aria-hidden>
      {initials(name)}
    </span>
  );
}

function CommitMenu({ repo, c, headBranch }: { repo: string; c: Commit; headBranch: string | null }) {
  const setDialog = useStore((s) => s.setDialog);
  const setCenter = useStore((s) => s.setCenter);
  const copy = async (t: string, what: string) => {
    await writeText(t);
    toast.success(`Copied ${what}`);
  };
  return (
    <>
      <ContextMenuItem onClick={() => setDialog({ kind: "branch", repo, start: c.sha, startLabel: short(c.sha) })}>New branch here…</ContextMenuItem>
      <ContextMenuItem onClick={() => setDialog({ kind: "tag", repo, target: c.sha, targetLabel: short(c.sha) })}>Tag this commit…</ContextMenuItem>
      <ContextMenuItem onClick={() => run(repo, "Checkout", () => api.checkout(repo, { kind: "detached", rev: c.sha }), { success: `Checked out ${short(c.sha)} (detached)` })}>
        Check out this commit
      </ContextMenuItem>
      <ContextMenuSeparator />
      <ContextMenuItem onClick={() => cherryPick(repo, c.sha)}>Cherry-pick onto {headBranch ?? "HEAD"}</ContextMenuItem>
      <ContextMenuItem onClick={() => revertCommit(repo, c.sha)}>Revert this commit</ContextMenuItem>
      <ContextMenuItem onClick={() => setCenter(repo, { kind: "rebase", base: c.sha })}>Rewrite {headBranch ?? "HEAD"} after this commit…</ContextMenuItem>
      <ContextMenuItem onClick={() => setDialog({ kind: "reset", repo, target: c.sha, targetLabel: short(c.sha) })}>Reset {headBranch ?? "HEAD"} to here…</ContextMenuItem>
      <ContextMenuSeparator />
      <ContextMenuItem onClick={() => setDialog({ kind: "patch", repo, mode: "export", sha: c.sha })}>Save as patch…</ContextMenuItem>
      <ContextMenuItem onClick={() => copy(c.sha, "SHA")}>Copy SHA</ContextMenuItem>
      <ContextMenuItem onClick={() => copy(c.subject, "message")}>Copy message</ContextMenuItem>
      <HostingCommitItems repo={repo} sha={c.sha} />
    </>
  );
}

/** Column widths (saved per repository when a drag ends) and which columns show (app-wide). */
function useColumns(repo: string, lanesWidth: number) {
  const dateFormat = useStore((s) => s.settings?.ui.dateFormat ?? "relative");
  const dateWidth = dateFormat === "datetime" ? 124 : dateFormat === "date" ? 88 : 80;
  const visible = useStore((s) => s.settings?.graph.columns) ?? { refs: true, graph: true, author: true, date: true, sha: true };
  const saved = useRepoSettings(repo).graph.columnWidths;
  const [live, setLive] = useState<Partial<Record<GraphColumn, number>>>({});
  const [dragging, setDragging] = useState<GraphColumn | null>(null);
  const width = (id: GraphColumn) => {
    const def = COLUMNS.find((c) => c.id === id)!;
    const w = live[id] ?? saved[id];
    if (id === "graph") return Math.max(def.min, w ?? lanesWidth);
    if (id === "date") return Math.max(def.min, w ?? dateWidth);
    return Math.max(def.min, w ?? def.width);
  };
  /** Columns right of the message are anchored to the right, so their divider is their left edge and dragging it right narrows them. */
  const startResize = (id: GraphColumn, edge: "left" | "right", e: React.MouseEvent) => {
    e.preventDefault();
    e.stopPropagation();
    const startX = e.clientX;
    const startW = width(id);
    const sign = edge === "left" ? -1 : 1;
    let last = startW;
    setDragging(id);
    document.body.style.cursor = "col-resize";
    const move = (ev: MouseEvent) => {
      last = Math.max(COLUMNS.find((c) => c.id === id)!.min, Math.min(1200, Math.round(startW + sign * (ev.clientX - startX))));
      setLive((l) => ({ ...l, [id]: last }));
    };
    const up = () => {
      window.removeEventListener("mousemove", move);
      window.removeEventListener("mouseup", up);
      document.body.style.cursor = "";
      setDragging(null);
      void patchSettings("repo", { graph: { columnWidths: { [id]: last } } }, repo).then(() => setLive((l) => ({ ...l, [id]: undefined })));
    };
    window.addEventListener("mousemove", move);
    window.addEventListener("mouseup", up);
  };
  const reset = (id: GraphColumn) => patchSettings("repo", { graph: { columnWidths: { [id]: null } } }, repo);
  return { visible, width, startResize, reset, dragging };
}

export function GraphView({ repo }: { repo: string }) {
  const status = useStatus(repo);
  const refs = useRefs(repo);
  const ui = useUi(repo);
  const select = useStore((s) => s.select);
  const updateUi = useStore((s) => s.updateUi);
  const setDialog = useStore((s) => s.setDialog);
  const setCenter = useStore((s) => s.setCenter);
  const graphPrefs = useStore((s) => s.settings?.graph);
  const filters = useRepoSettings(repo).graph;
  const wip = !!status.data && !isClean(status.data);
  const graph = useGraph(repo, ui.graphLimit, wip);
  const parent = useRef<HTMLDivElement>(null);
  const [query, setQuery] = useState("");
  const [matchIdx, setMatchIdx] = useState(0);

  const data = graph.data;
  const headSha = refs.data?.head.sha ?? data?.head ?? null;
  const headBranch = refs.data?.head.branch ?? null;
  const rows = data?.layout.rows ?? [];
  const lanesWidth = Math.min(data?.layout.maxWidth ?? 1, MAX_LANES) * LANE + 10;
  const cols = useColumns(repo, lanesWidth);
  const avatars = graphPrefs?.avatars ?? true;
  const dateFormat = useStore((s) => s.settings?.ui.dateFormat ?? "relative");

  const refsByCommit = useMemo(() => {
    const hidden = new Set(filters.hidden);
    const solo = new Set(filters.solo);
    const m = new Map<string, RefInfo[]>();
    for (const r of refs.data?.refs ?? []) {
      if (r.kind === "remote" && r.short.endsWith("/HEAD")) continue;
      const head = r.kind === "local" && r.isHead;
      if (!head && (solo.size ? !solo.has(r.name) : hidden.has(r.name))) continue;
      m.set(r.commit, [...(m.get(r.commit) ?? []), r]);
    }
    const rank = (r: RefInfo) => (r.isHead ? 0 : r.kind === "local" ? 1 : r.kind === "remote" ? 2 : 3);
    for (const list of m.values()) list.sort((a, b) => rank(a) - rank(b) || a.short.localeCompare(b.short));
    return m;
  }, [refs.data, filters.hidden, filters.solo]);

  const q = query.trim().toLowerCase();
  const matches = useMemo(() => {
    if (!q || !data) return [] as number[];
    const out: number[] = [];
    rows.forEach((row, i) => {
      if (row.kind !== "commit") return;
      const c = data.commits[row.index];
      if (c.subject.toLowerCase().includes(q) || c.authorName.toLowerCase().includes(q) || c.sha.startsWith(q) || (refsByCommit.get(c.sha) ?? []).some((r) => r.short.toLowerCase().includes(q))) out.push(i);
    });
    return out;
  }, [q, data, rows, refsByCommit]);

  const graphSlow = useSlow(graph.isFetching);
  const virt = useVirtualizer({ count: rows.length + (data?.hasMore ? 1 : 0), getScrollElement: () => parent.current, estimateSize: () => ROW, overscan: 12 });
  const items = virt.getVirtualItems();
  const moreVisible = !!data?.hasMore && items.length > 0 && items[items.length - 1].index >= rows.length;
  const loadMore = () => updateUi(repo, { graphLimit: ui.graphLimit + Math.max(2000, ui.graphLimit) });

  useEffect(() => {
    if (moreVisible && (graphPrefs?.lazyLoad ?? true) && !graph.isFetching) loadMore();
  }, [moreVisible, graph.isFetching]);

  const selectRow = (i: number) => {
    const row = rows[i];
    if (!row) return;
    select(repo, row.id, row.kind);
    if (ui.center.kind !== "graph") setCenter(repo, { kind: "graph" });
  };

  /** Ctrl+click on a second commit compares it with the selected one; again on it stops comparing. */
  const pickRow = (i: number, e: React.MouseEvent) => {
    const row = rows[i];
    if (e.button === 0 && (e.ctrlKey || e.metaKey) && row?.kind === "commit" && ui.selectedKind === "commit" && row.id !== ui.selected) {
      useStore.getState().setCompare(repo, ui.compare === row.id ? null : row.id);
      return;
    }
    if (e.button === 2 && (row?.id === ui.compare || row?.id === ui.selected)) return;
    selectRow(i);
  };

  useEffect(() => {
    if (!ui.scrollTo) return;
    const i = rows.findIndex((r) => r.id === ui.scrollTo!.id);
    if (i >= 0) virt.scrollToIndex(i, { align: "center" });
    else if (data?.hasMore) toast.info("That commit is further back than the loaded history", { description: "Load more history to see it." });
  }, [ui.scrollTo?.nonce]);

  // A refetch gives new matches for the same search; only a new query or step may move the selection.
  const search = useRef({ key: "", pending: false });
  useEffect(() => {
    const key = `${q}\0${matchIdx}`;
    if (search.current.key !== key) search.current = { key, pending: true };
    if (search.current.pending && matches.length) {
      search.current.pending = false;
      const i = matches[Math.min(matchIdx, matches.length - 1)];
      virt.scrollToIndex(i, { align: "center" });
      selectRow(i);
    }
  }, [q, matchIdx, matches]);

  const onKey = (e: React.KeyboardEvent) => {
    const i = rows.findIndex((r) => r.id === ui.selected);
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      const n = Math.max(0, Math.min(rows.length - 1, (i < 0 ? -1 : i) + (e.key === "ArrowDown" ? 1 : -1)));
      selectRow(n);
      virt.scrollToIndex(n);
    } else if (e.key === "Home") {
      selectRow(0);
      virt.scrollToIndex(0);
    } else if (e.key === "End") {
      selectRow(rows.length - 1);
      virt.scrollToIndex(rows.length - 1);
    } else if (e.key === "Escape" && ui.compare) {
      useStore.getState().setCompare(repo, null);
    }
  };

  const matchSet = useMemo(() => new Set(matches), [matches]);
  const show = cols.visible;
  const cell = (id: GraphColumn, children: React.ReactNode, className?: string, title?: string) =>
    show[id] ? (
      <span key={id} data-col={id} className={cn("shrink-0 truncate", className)} style={{ width: cols.width(id) }} title={title}>
        {children}
      </span>
    ) : null;
  const graphCell = (row: GraphRow, isHead: boolean, isMerge: boolean) =>
    show.graph ? <Lanes key="graph" row={row} width={cols.width("graph")} isHead={isHead} isMerge={isMerge} /> : null;
  const filtered = filters.solo.length > 0 || filters.hidden.length > 0;

  return (
    <div className="flex h-full min-h-0 flex-col">
      <div className="flex h-9 shrink-0 items-center gap-2 border-b px-2 text-[11.5px] text-muted-foreground">
        <div className="flex h-7 w-80 items-center gap-1.5 rounded-md border bg-app px-2 focus-within:border-brand/50">
          <SearchIcon className="size-3.5 shrink-0" />
          <input
            className="min-w-0 flex-1 bg-transparent text-[12.5px] text-foreground outline-none placeholder:text-muted-foreground"
            placeholder="Find a commit, author, SHA or branch"
            value={query}
            onChange={(e) => {
              setQuery(e.target.value);
              setMatchIdx(0);
            }}
            onKeyDown={(e) => {
              if (e.key === "Enter") setMatchIdx((m) => (matches.length ? (m + (e.shiftKey ? matches.length - 1 : 1)) % matches.length : 0));
              if (e.key === "Escape") setQuery("");
            }}
          />
          {q && (
            <>
              <span className="tabular">{matches.length ? `${Math.min(matchIdx, matches.length - 1) + 1}/${matches.length}` : "0"}</span>
              <button onClick={() => setMatchIdx((m) => (m + matches.length - 1) % Math.max(1, matches.length))}>
                <ChevronUpIcon className="size-3.5" />
              </button>
              <button onClick={() => setMatchIdx((m) => (m + 1) % Math.max(1, matches.length))}>
                <ChevronDownIcon className="size-3.5" />
              </button>
              <button onClick={() => setQuery("")}>
                <XIcon className="size-3.5" />
              </button>
            </>
          )}
        </div>
        {filtered && (
          <span className="flex items-center gap-1.5 rounded-md bg-row-selected px-2 py-0.5 text-foreground">
            <EyeOffIcon className="size-3.5" />
            {filters.solo.length ? `Only ${filters.solo.length === 1 ? filters.solo[0].replace(/^refs\/(heads|remotes|tags)\//, "") : `${filters.solo.length} branches`} and HEAD` : `${filters.hidden.length} hidden`}
            <button className="text-brand hover:underline" onClick={() => patchSettings("repo", { graph: { hidden: [], solo: [] } }, repo)}>
              Show all
            </button>
          </span>
        )}
        {graphSlow && <Spinner className="size-3.5" />}
        <span className="ml-auto tabular">{data ? `${data.commits.length.toLocaleString()} ${data.commits.length === 1 ? "commit" : "commits"}${data.hasMore ? " loaded" : ""}` : ""}</span>
      </div>
      <ContextMenu>
        {/* The same scrollbar gutter as the rows below, so the columns line up whether or not the rows scroll. */}
        <ContextMenuTrigger render={<div className="flex h-6 shrink-0 items-center overflow-hidden border-b px-2 text-[11px] text-muted-foreground select-none [scrollbar-gutter:stable]" />}>
          {COLUMNS.slice(0, 2).map((c) =>
            show[c.id] ? (
              <span key={c.id} data-col={c.id} className={cn("relative flex shrink-0 items-center self-stretch pr-2", c.id === "graph" && "pl-2")} style={{ width: cols.width(c.id) }}>
                <span className="min-w-0 truncate">{c.label}</span>
                <ResizeHandle col={c.id} edge="right" active={cols.dragging === c.id} onMouseDown={(e) => cols.startResize(c.id, "right", e)} onDoubleClick={() => cols.reset(c.id)} />
              </span>
            ) : null,
          )}
          <span className="min-w-0 flex-1 truncate pl-2">Commit message</span>
          {COLUMNS.slice(2).map((c) =>
            show[c.id] ? (
              <span key={c.id} data-col={c.id} className={cn("relative flex shrink-0 items-center self-stretch", c.id === "date" ? "justify-end pr-1" : c.id === "sha" ? "pl-3" : "pl-1")} style={{ width: cols.width(c.id) }}>
                <ResizeHandle col={c.id} edge="left" active={cols.dragging === c.id} onMouseDown={(e) => cols.startResize(c.id, "left", e)} onDoubleClick={() => cols.reset(c.id)} />
                <span className="min-w-0 truncate">{c.label}</span>
              </span>
            ) : null,
          )}
        </ContextMenuTrigger>
        <ContextMenuContent>
          {COLUMNS.map((c) => (
            <ContextMenuItem key={c.id} onClick={() => setSetting("app", `graph.columns.${c.id}`, !show[c.id])}>
              <CheckIcon className={cn("size-3.5", !show[c.id] && "invisible")} /> {c.label}
            </ContextMenuItem>
          ))}
          <ContextMenuSeparator />
          <ContextMenuItem onClick={() => setSetting("app", "graph.avatars", !avatars)}>
            <CheckIcon className={cn("size-3.5", !avatars && "invisible")} /> Author initials
          </ContextMenuItem>
          <ContextMenuItem onClick={() => patchSettings("repo", { graph: { columnWidths: null } }, repo)}>Reset column widths</ContextMenuItem>
        </ContextMenuContent>
      </ContextMenu>
      {graph.isError ? (
        <div className="p-6 text-del">{String((graph.error as { message?: string })?.message ?? graph.error)}</div>
      ) : !data ? (
        <div className="flex flex-1 items-center justify-center text-muted-foreground">
          <Spinner className="mr-2" /> Reading history…
        </div>
      ) : rows.length === 0 ? (
        <div className="flex flex-1 items-center justify-center text-muted-foreground">{filtered ? "Nothing to show with these branches hidden." : "No commits yet. Stage files and make the first commit."}</div>
      ) : (
        <div ref={parent} tabIndex={0} onKeyDown={onKey} className="min-h-0 flex-1 overflow-auto outline-none [scrollbar-gutter:stable]">
          <div style={{ height: virt.getTotalSize(), position: "relative" }}>
            {items.map((v) => {
              if (v.index >= rows.length) {
                return (
                  <div key="more" className="absolute inset-x-0 flex items-center justify-center" style={{ top: v.start, height: ROW }}>
                    {graphPrefs?.lazyLoad ?? true ? (
                      <span className="flex items-center gap-2 text-muted-foreground">
                        <Spinner className="size-3.5" /> Loading more history…
                      </span>
                    ) : (
                      <button className="rounded px-3 py-0.5 text-brand hover:bg-row-hover" onClick={loadMore}>
                        Load more history
                      </button>
                    )}
                  </div>
                );
              }
              const row = rows[v.index];
              const selected = row.id === ui.selected || row.id === ui.compare;
              const dim = !!q && !matchSet.has(v.index) && row.kind === "commit";
              let content: React.ReactNode;
              let menu: React.ReactNode;
              let drop: ReturnType<typeof dropHandlers> | undefined;
              if (row.kind === "wip") {
                const n = status.data ? new Set([...status.data.staged, ...status.data.unstaged, ...status.data.untracked].map((f) => f.path)).size + status.data.conflicted.length : 0;
                content = (
                  <>
                    {cell("refs", null)}
                    {graphCell(row, false, false)}
                    <span className="min-w-0 flex-1 truncate pl-2 text-foreground italic">Work in progress ({n} {n === 1 ? "file" : "files"})</span>
                  </>
                );
                menu = (
                  <>
                    <ContextMenuItem onClick={() => setDialog({ kind: "stash", repo })}>Stash changes…</ContextMenuItem>
                    <ContextMenuItem onClick={() => setCenter(repo, { kind: "compose" })}>Compose into commits…</ContextMenuItem>
                    <ContextMenuItem onClick={() => setDialog({ kind: "patch", repo, mode: "export" })}>Save as patch…</ContextMenuItem>
                    <ContextMenuSeparator />
                    <ContextMenuItem variant="destructive" onClick={() => discardAll(repo)}>
                      Discard all changes
                    </ContextMenuItem>
                  </>
                );
              } else if (row.kind === "stash") {
                const s: StashInfo = data.stashes[row.index];
                content = (
                  <>
                    {cell(
                      "refs",
                      <span className="inline-flex h-[18px] items-center gap-1 rounded-[4px] border border-foreground/25 px-1.5 text-[11px] text-muted-foreground">
                        <ArchiveIcon className="size-3" />
                        {s.name}
                      </span>,
                      "flex items-center gap-1 pr-2",
                    )}
                    {graphCell(row, false, false)}
                    <span className="min-w-0 flex-1 truncate pl-2 text-muted-foreground">{s.message}</span>
                    {cell("author", null)}
                    {cell("date", commitDate(s.time, dateFormat), "text-right text-muted-foreground tabular", fullTime(s.time))}
                    {cell("sha", short(s.sha), "pl-3 font-mono text-[11px] text-muted-foreground")}
                  </>
                );
                menu = (
                  <>
                    <ContextMenuItem onClick={() => run(repo, "Apply stash", () => api.stashApply(repo, s.name, false), { success: "Applied stash" })}>Apply</ContextMenuItem>
                    <ContextMenuItem onClick={() => run(repo, "Pop stash", () => api.stashApply(repo, s.name, true), { success: "Popped stash" })}>Pop</ContextMenuItem>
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
                  </>
                );
              } else {
                const c = data.commits[row.index];
                const labels = refsByCommit.get(c.sha) ?? [];
                const isHead = c.sha === headSha;
                drop = dropHandlers(repo, { kind: "commit", sha: c.sha }, headBranch);
                content = (
                  <>
                    {cell(
                      "refs",
                      <>
                        {labels.slice(0, 2).map((r) => (
                          <RefPill key={r.name} r={r} color={laneColor(row.color)} repo={repo} headBranch={headBranch} />
                        ))}
                        {labels.length > 2 && (
                          <span className="shrink-0 text-[11px] text-muted-foreground" title={labels.slice(2).map((r) => r.short).join("\n")}>
                            +{labels.length - 2}
                          </span>
                        )}
                      </>,
                      "flex items-center gap-1 pr-2",
                    )}
                    {graphCell(row, isHead, c.parents.length > 1)}
                    <span className={cn("min-w-0 flex-1 truncate pl-2", c.parents.length > 1 && "text-muted-foreground")}>{c.subject}</span>
                    {cell(
                      "author",
                      <span className="flex items-center gap-1.5">
                        {avatars && <Avatar name={c.authorName} email={c.authorEmail} />}
                        <span className="truncate">{c.authorName}</span>
                      </span>,
                      "pl-1 text-muted-foreground",
                      c.authorEmail,
                    )}
                    {cell("date", commitDate(c.authorTime, dateFormat), "text-right text-muted-foreground tabular", fullTime(c.authorTime))}
                    {cell("sha", short(c.sha), "pl-3 font-mono text-[11px] text-muted-foreground")}
                  </>
                );
                menu = <CommitMenu repo={repo} c={c} headBranch={headBranch} />;
              }
              return (
                <ContextMenu key={row.id + v.index}>
                  <ContextMenuTrigger
                    render={
                      <div
                        className={cn(
                          "absolute inset-x-0 flex cursor-default items-center px-2 text-[12.5px]",
                          selected ? "bg-row-selected" : "hover:bg-row-hover",
                          dim && "opacity-35",
                        )}
                        style={{ top: v.start, height: ROW }}
                        onMouseDown={(e) => pickRow(v.index, e)}
                        onDragEnter={(e) => carriesRef(e) && e.currentTarget.classList.add("bg-row-hover")}
                        onDragLeave={(e) => e.currentTarget.classList.remove("bg-row-hover")}
                        onDragOver={drop?.onDragOver}
                        onDrop={(e) => {
                          e.currentTarget.classList.remove("bg-row-hover");
                          drop?.onDrop(e);
                        }}
                      />
                    }
                  >
                    {selected && <span className="absolute inset-y-0 left-0 w-0.5 bg-brand" />}
                    {content}
                  </ContextMenuTrigger>
                  <ContextMenuContent>{menu}</ContextMenuContent>
                </ContextMenu>
              );
            })}
          </div>
        </div>
      )}
    </div>
  );
}

/** A visible divider centred on the column's edge, with a grab area a little wider than the line. */
function ResizeHandle({ col, edge, active, onMouseDown, onDoubleClick }: { col: GraphColumn; edge: "left" | "right"; active: boolean; onMouseDown: (e: React.MouseEvent) => void; onDoubleClick: () => void }) {
  return (
    <span
      role="separator"
      aria-orientation="vertical"
      data-col-divider={col}
      title="Drag to resize, double-click to reset"
      className={cn("group absolute inset-y-0 z-10 flex w-2 cursor-col-resize justify-center", edge === "left" ? "-left-1" : "-right-1")}
      onMouseDown={onMouseDown}
      onDoubleClick={onDoubleClick}
    >
      <span className={cn("my-[5px] w-px rounded-full bg-muted-foreground/50 group-hover:w-0.5 group-hover:bg-brand", active && "w-0.5 bg-brand")} />
    </span>
  );
}
