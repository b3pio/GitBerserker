import { useEffect, useMemo, useRef, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { useVirtualizer } from "@tanstack/react-virtual";
import { Columns2Icon, ExternalLinkIcon, GitCompareIcon, HistoryIcon, MinusIcon, PencilIcon, PilcrowIcon, PlusIcon, RowsIcon, Trash2Icon, WrapTextIcon, XIcon, UserSearchIcon } from "lucide-react";
import { cn } from "cn";
import { Button } from "@/components/ui/button";
import { Spinner } from "@/components/ui/spinner";
import { api } from "@/lib/api";
import { confirmAction, run } from "@/lib/actions";
import { useStore, type DiffSource } from "@/lib/store";
import { plural, splitPath, STATUS_WORD, short } from "@/lib/format";
import { patchSettings, setSetting, useProfile } from "@/lib/settings";
import { openDiffTool, openInEditor } from "@/lib/repo-actions";
import { highlightLines, languageFor, type Span } from "@/lib/highlight";
import type { DiffLine, FileDiff, Hunk, LineAction } from "@/lib/types";
import { ImageDiff, isImagePath } from "./image-diff";

type Range = [number, number];

/** Highlights the changed middle of paired -/+ lines (common prefix and suffix trimmed). */
function wordRanges(hunk: Hunk): Map<number, Range> {
  const out = new Map<number, Range>();
  const lines = hunk.lines;
  let i = 0;
  while (i < lines.length) {
    if (lines[i].kind !== "-") {
      i++;
      continue;
    }
    const dels: number[] = [];
    while (i < lines.length && (lines[i].kind === "-" || lines[i].kind === "\\")) {
      if (lines[i].kind === "-") dels.push(i);
      i++;
    }
    const adds: number[] = [];
    while (i < lines.length && (lines[i].kind === "+" || lines[i].kind === "\\")) {
      if (lines[i].kind === "+") adds.push(i);
      i++;
    }
    const n = Math.min(dels.length, adds.length);
    for (let k = 0; k < n; k++) {
      const a = lines[dels[k]].text;
      const b = lines[adds[k]].text;
      let p = 0;
      while (p < a.length && p < b.length && a[p] === b[p]) p++;
      let s = 0;
      while (s < a.length - p && s < b.length - p && a[a.length - 1 - s] === b[b.length - 1 - s]) s++;
      if (p === 0 && s === 0) continue;
      if (a.length - s - p > 0 || b.length - s - p > 0) {
        out.set(dels[k], [p, a.length - s]);
        out.set(adds[k], [p, b.length - s]);
      }
    }
  }
  return out;
}

/** Syntax spans per `hunk:line`, old-side spans for removed lines and new-side spans for the rest. */
function useSyntax(diff: FileDiff | null, path: string, enabled: boolean) {
  const [spans, setSpans] = useState<Map<string, Span[]>>(new Map());
  useEffect(() => {
    setSpans(new Map());
    if (!diff || !enabled || diff.binary) return;
    let live = true;
    languageFor(path).then((lang) => {
      if (!lang || !live) return;
      const out = new Map<string, Span[]>();
      diff.hunks.forEach((h, hi) => {
        for (const side of ["old", "new"] as const) {
          const idx = h.lines.flatMap((l, li) => (l.kind === "\\" || l.kind === (side === "old" ? "+" : "-") ? [] : [li]));
          const res = highlightLines(
            lang,
            idx.map((li) => h.lines[li].text),
          );
          idx.forEach((li, k) => {
            const kind = h.lines[li].kind;
            if (kind === " " && side === "old") return;
            out.set(`${hi}:${li}`, res[k]);
          });
        }
      });
      setSpans(out);
    });
    return () => {
      live = false;
    };
  }, [diff, path, enabled]);
  return spans;
}

const expand = (s: string, tab: number) => (s.includes("\t") ? s.replace(/\t/g, " ".repeat(tab)) : s);

function Text({ text, range, kind, spans, tab }: { text: string; range?: Range; kind: string; spans?: Span[]; tab: number }) {
  const parts = spans ?? [{ text, cls: "" }];
  const hasRange = !!range && range[0] < range[1];
  if (!text) return <>{" "}</>;
  const out: React.ReactNode[] = [];
  let at = 0;
  parts.forEach((p, i) => {
    const s = at;
    const e = at + p.text.length;
    at = e;
    const cut = hasRange ? [s, Math.max(s, Math.min(e, range![0])), Math.max(s, Math.min(e, range![1])), e] : [s, e, e, e];
    for (let k = 0; k < 3; k++) {
      const [a, b] = [cut[k], cut[k + 1]];
      if (a >= b) continue;
      const chunk = expand(text.slice(a, b), tab);
      const changed = hasRange && k === 1;
      out.push(
        <span key={`${i}:${k}`} className={cn(p.cls, changed && (kind === "+" ? "rounded-[2px] bg-add/30" : "rounded-[2px] bg-del/30"))}>
          {chunk}
        </span>,
      );
    }
  });
  return <>{out}</>;
}

type UnifiedRow = { t: "hunk"; hi: number } | { t: "line"; hi: number; li: number };
type SplitSide = { li: number; line: DiffLine } | null;
type SplitRow = { t: "hunk"; hi: number } | { t: "pair"; hi: number; left: SplitSide; right: SplitSide };

function splitRows(diff: FileDiff): SplitRow[] {
  const rows: SplitRow[] = [];
  diff.hunks.forEach((h, hi) => {
    rows.push({ t: "hunk", hi });
    const L = h.lines;
    let i = 0;
    while (i < L.length) {
      const l = L[i];
      if (l.kind === " ") {
        rows.push({ t: "pair", hi, left: { li: i, line: l }, right: { li: i, line: l } });
        i++;
      } else if (l.kind === "\\") {
        i++;
      } else {
        const dels: SplitSide[] = [];
        const adds: SplitSide[] = [];
        while (i < L.length && L[i].kind !== " ") {
          if (L[i].kind === "-") dels.push({ li: i, line: L[i] });
          else if (L[i].kind === "+") adds.push({ li: i, line: L[i] });
          i++;
        }
        for (let k = 0; k < Math.max(dels.length, adds.length); k++) rows.push({ t: "pair", hi, left: dels[k] ?? null, right: adds[k] ?? null });
      }
    }
  });
  return rows;
}

function sourceKey(s: DiffSource) {
  if (s.kind === "wip") return ["wip", s.path, s.oldPath, s.staged, s.untracked];
  if (s.kind === "range") return ["range", s.from, s.to, s.path, s.oldPath];
  return [s.kind, s.sha, s.path, s.oldPath];
}

export function DiffView({ repo, source }: { repo: string; source: DiffSource }) {
  const settings = useStore((s) => s.settings);
  const setCenter = useStore((s) => s.setCenter);
  const profile = useProfile();
  const editor = profile?.editor;
  const ignoreWs = !!profile?.diff.ignoreWhitespace;
  const wrap = !!profile?.diff.wordWrap;
  const tab = editor?.tabSize ?? 4;
  const fontSize = editor?.fontSize ?? 12;
  const ROW = Math.max(18, Math.round(fontSize * 1.66));
  const [context, setContext] = useState(settings?.diffContext ?? 3);
  const view = settings?.diffView ?? "unified";
  const q = useQuery({
    queryKey: ["diff", repo, ...sourceKey(source), context, ignoreWs],
    queryFn: () =>
      source.kind === "wip"
        ? api.wipFileDiff(repo, source.path, source.oldPath, source.staged, source.untracked, context, ignoreWs)
        : source.kind === "range"
          ? api.rangeFileDiff(repo, source.from, source.to, source.path, source.oldPath, context, ignoreWs)
          : api.commitFileDiff(repo, source.sha, source.path, source.oldPath, context, ignoreWs),
  });
  const diff = q.data ?? null;
  const [sel, setSel] = useState<Record<string, Set<number>>>({});
  const [anchor, setAnchor] = useState<{ hunk: string; li: number } | null>(null);
  useEffect(() => {
    // Keep selections in hunks that survived a refresh; a changed hunk gets a new id.
    const ids = new Set(diff?.hunks.map((h) => h.id) ?? []);
    setSel((s) => Object.fromEntries(Object.entries(s).filter(([id]) => ids.has(id))));
  }, [diff]);

  // Hunks shown without whitespace changes are not the ones git would apply, so picking lines is off then.
  const lineAction: LineAction | null = source.kind === "wip" && !source.untracked && !ignoreWs ? (source.staged ? "unstage" : "stage") : null;
  const ranges = useMemo(() => (diff ? diff.hunks.map(wordRanges) : []), [diff]);
  const syntax = useSyntax(diff, source.path, editor?.syntaxHighlighting ?? true);
  const unified = useMemo<UnifiedRow[]>(() => (diff ? diff.hunks.flatMap((h, hi) => [{ t: "hunk", hi } as UnifiedRow, ...h.lines.map((_, li) => ({ t: "line", hi, li }) as UnifiedRow)]) : []), [diff]);
  const split = useMemo(() => (diff && view === "split" ? splitRows(diff) : []), [diff, view]);
  const rows = view === "split" ? split : unified;
  const longest = useMemo(() => {
    let m = 0;
    for (const h of diff?.hunks ?? []) for (const l of h.lines) m = Math.max(m, l.text.length + (l.text.split("\t").length - 1) * (tab - 1));
    return m;
  }, [diff, tab]);
  const parent = useRef<HTMLDivElement>(null);
  const virt = useVirtualizer({ count: rows.length, getScrollElement: () => parent.current, estimateSize: () => ROW, overscan: 30 });
  useEffect(() => virt.measure(), [wrap, ROW, view]);

  const toggleLine = (h: Hunk, li: number, shift: boolean) => {
    if (!lineAction) return;
    const k = h.lines[li].kind;
    if (k !== "+" && k !== "-") return;
    const cur = new Set(sel[h.id] ?? []);
    if (shift && anchor?.hunk === h.id) {
      const [lo, hi] = anchor.li < li ? [anchor.li, li] : [li, anchor.li];
      for (let i = lo; i <= hi; i++) if (h.lines[i].kind === "+" || h.lines[i].kind === "-") cur.add(i);
    } else if (cur.has(li)) cur.delete(li);
    else cur.add(li);
    setAnchor({ hunk: h.id, li });
    setSel({ ...sel, [h.id]: cur });
  };

  const applyHunk = async (h: Hunk, action: LineAction, lines: number[] | null) => {
    if (action === "discard") {
      const c = await confirmAction({
        title: lines ? `Discard ${plural(lines.length, "selected line")}?` : "Discard this hunk?",
        body: "Undo can bring it back.",
        confirm: "Discard",
        destructive: true,
      });
      if (!c.ok) return;
    }
    const verb = action === "stage" ? "Stage" : action === "unstage" ? "Unstage" : "Discard";
    await run(repo, `${verb} ${lines ? "lines" : "hunk"}`, () => api.applyLines(repo, source.path, action, h.id, lines, context), { parts: ["status", "diff", "graph", "undo"] });
    setSel({});
  };

  const setView = (v: "unified" | "split") => void setSetting("app", "diffView", v);
  const setDiffPref = (key: "ignoreWhitespace" | "wordWrap", v: boolean) => patchSettings("profile", { diff: { [key]: v } });

  const { dir, name } = splitPath(source.path);
  const wholeFile = async (action: "stage" | "unstage" | "discard") => {
    if (source.kind !== "wip") return;
    if (action === "stage") await run(repo, "Stage", () => api.stagePaths(repo, [source.path]), { parts: ["status", "diff", "graph"] });
    if (action === "unstage") await run(repo, "Unstage", () => api.unstagePaths(repo, source.oldPath ? [source.path, source.oldPath] : [source.path]), { parts: ["status", "diff", "graph"] });
    if (action === "discard") {
      const c = await confirmAction({ title: `Discard changes in ${source.path}?`, body: source.untracked ? "The file will be deleted. Undo can bring it back." : "Undo can bring them back.", confirm: "Discard", destructive: true });
      if (c.ok) await run(repo, "Discard", () => api.discard(repo, source.untracked ? [] : [source.path], source.untracked ? [source.path] : []), {});
    }
  };

  const HunkHeader = ({ hi }: { hi: number }) => {
    const h = diff!.hunks[hi];
    const count = sel[h.id]?.size ?? 0;
    const lines = count ? [...sel[h.id]].sort((a, b) => a - b) : null;
    return (
      <div className="flex h-full items-center gap-2 border-y border-border bg-panel-2/70 px-3 font-mono text-[11px] text-muted-foreground">
        <span className="truncate">
          @@ -{h.oldStart},{h.oldLines} +{h.newStart},{h.newLines} @@ <span className="text-foreground/80">{h.section}</span>
        </span>
        {lineAction && (
          <span className="ml-auto flex shrink-0 items-center gap-1 font-sans">
            {lineAction === "stage" ? (
              <>
                <button className="flex items-center gap-1 rounded px-1.5 py-px text-[11px] hover:bg-row-hover hover:text-add" onClick={() => applyHunk(h, "stage", lines)}>
                  <PlusIcon className="size-3" /> {count ? `Stage ${plural(count, "line")}` : "Stage hunk"}
                </button>
                <button className="flex items-center gap-1 rounded px-1.5 py-px text-[11px] hover:bg-row-hover hover:text-del" onClick={() => applyHunk(h, "discard", lines)}>
                  <Trash2Icon className="size-3" /> {count ? `Discard ${plural(count, "line")}` : "Discard hunk"}
                </button>
              </>
            ) : (
              <button className="flex items-center gap-1 rounded px-1.5 py-px text-[11px] hover:bg-row-hover hover:text-conflict" onClick={() => applyHunk(h, "unstage", lines)}>
                <MinusIcon className="size-3" /> {count ? `Unstage ${plural(count, "line")}` : "Unstage hunk"}
              </button>
            )}
          </span>
        )}
      </div>
    );
  };

  const lineCls = (k: string, selected: boolean) =>
    cn(
      "flex min-h-full items-stretch [font-family:var(--code-font)]",
      wrap ? "whitespace-pre-wrap break-all" : "h-full whitespace-pre",
      k === "+" && "bg-add/[0.09]",
      k === "-" && "bg-del/[0.10]",
      selected && (k === "+" ? "bg-add/30" : "bg-del/30"),
    );
  const gutterCls = "w-12 shrink-0 select-none pr-2 text-right text-muted-foreground/60 tabular";
  const codeStyle = { "--code-font": editor?.fontFamily ? `"${editor.fontFamily}", var(--font-mono)` : "var(--font-mono)", fontSize, lineHeight: `${ROW}px` } as React.CSSProperties;
  const rowStyle = (start: number) => (wrap ? { transform: `translateY(${start}px)`, minHeight: ROW } : { top: start, height: ROW });
  const measure = wrap ? virt.measureElement : undefined;
  const image = !!diff?.binary && isImagePath(source.path);
  const editable = source.kind === "wip" && diff?.status !== "D";

  return (
    <div className="flex h-full min-h-0 flex-col">
      <div className="flex h-10 shrink-0 items-center gap-2 border-b px-3">
        <span className="min-w-0 truncate">
          <span className="text-muted-foreground">{dir}</span>
          <span className="font-semibold">{name}</span>
        </span>
        {diff && (
          <span className="shrink-0 text-[11.5px] text-muted-foreground">
            {STATUS_WORD[diff.status] ?? diff.status}
            {diff.oldPath && diff.status === "R" ? ` from ${diff.oldPath}` : ""}
            {diff.oldMode && diff.newMode && diff.oldMode !== diff.newMode ? `, mode ${diff.oldMode} → ${diff.newMode}` : ""}
          </span>
        )}
        {diff && !diff.binary && (
          <span className="shrink-0 font-mono text-[11px] tabular">
            <span className="text-add">+{diff.additions}</span> <span className="text-del">-{diff.deletions}</span>
          </span>
        )}
        <span className="shrink-0 text-[11.5px] text-muted-foreground">
          {source.kind === "wip"
            ? source.untracked
              ? "untracked"
              : source.staged
                ? "staged"
                : "unstaged"
            : source.kind === "range"
              ? `${short(source.from)} to ${short(source.to)}`
              : `${source.kind} ${short(source.sha)}`}
        </span>
        <div className="ml-auto flex shrink-0 items-center gap-1">
          {source.kind === "wip" && !source.staged && (
            <>
              <Button size="xs" variant="outline" onClick={() => wholeFile("stage")}>
                Stage file
              </Button>
              <Button size="xs" variant="ghost" onClick={() => wholeFile("discard")}>
                Discard
              </Button>
            </>
          )}
          {source.kind === "wip" && source.staged && (
            <Button size="xs" variant="outline" onClick={() => wholeFile("unstage")}>
              Unstage file
            </Button>
          )}
          <div className="mx-1 flex items-center rounded-md border">
            <button className="px-1.5 py-1 text-muted-foreground hover:text-foreground" title="Fewer context lines" onClick={() => setContext(Math.max(0, context - 3))}>
              −
            </button>
            <span className="w-6 text-center text-[11px] tabular" title="Context lines">
              {context}
            </span>
            <button className="px-1.5 py-1 text-muted-foreground hover:text-foreground" title="More context lines" onClick={() => setContext(Math.min(99, context + 3))}>
              +
            </button>
          </div>
          <button className={cn("rounded p-1", ignoreWs ? "text-brand" : "text-muted-foreground hover:text-foreground")} title={ignoreWs ? "Showing whitespace-only changes is off" : "Hide whitespace-only changes"} onClick={() => setDiffPref("ignoreWhitespace", !ignoreWs)}>
            <PilcrowIcon className="size-4" />
          </button>
          <button className={cn("rounded p-1", wrap ? "text-brand" : "text-muted-foreground hover:text-foreground")} title={wrap ? "Wrapping long lines" : "Wrap long lines"} onClick={() => setDiffPref("wordWrap", !wrap)}>
            <WrapTextIcon className="size-4" />
          </button>
          <button className={cn("rounded p-1", view === "unified" ? "text-brand" : "text-muted-foreground hover:text-foreground")} title="Unified" onClick={() => setView("unified")}>
            <RowsIcon className="size-4" />
          </button>
          <button className={cn("rounded p-1", view === "split" ? "text-brand" : "text-muted-foreground hover:text-foreground")} title="Side by side" onClick={() => setView("split")}>
            <Columns2Icon className="size-4" />
          </button>
          <button className="rounded p-1 text-muted-foreground hover:text-foreground" title="File history" onClick={() => setCenter(repo, { kind: "history", path: source.path })}>
            <HistoryIcon className="size-4" />
          </button>
          <button className="rounded p-1 text-muted-foreground hover:text-foreground" title="Blame" onClick={() => setCenter(repo, { kind: "blame", path: source.path, rev: source.kind === "wip" ? null : source.kind === "range" ? source.to : source.sha })}>
            <UserSearchIcon className="size-4" />
          </button>
          {editable && (
            <button className="rounded p-1 text-muted-foreground hover:text-foreground" title="Edit the file here" onClick={() => setCenter(repo, { kind: "edit", path: source.path })}>
              <PencilIcon className="size-4" />
            </button>
          )}
          <button className="rounded p-1 text-muted-foreground hover:text-foreground" title="Open in the external diff tool" onClick={() => openDiffTool(repo, source)}>
            <GitCompareIcon className="size-4" />
          </button>
          <button className="rounded p-1 text-muted-foreground hover:text-foreground" title="Open in editor" onClick={() => openInEditor(repo, source.path)}>
            <ExternalLinkIcon className="size-4" />
          </button>
          <button className="rounded p-1 text-muted-foreground hover:text-foreground" title="Close (Esc)" onClick={() => setCenter(repo, { kind: "graph" })}>
            <XIcon className="size-4" />
          </button>
        </div>
      </div>
      {source.kind === "wip" && !source.untracked && ignoreWs && diff && diff.hunks.length > 0 && (
        <div className="shrink-0 border-b bg-app px-3 py-1 text-[11px] text-muted-foreground">Whitespace-only changes are hidden, so lines cannot be picked for staging. Turn the ¶ toggle off to stage lines.</div>
      )}
      {lineAction && diff && diff.hunks.length > 0 && (
        <div className="shrink-0 border-b bg-app px-3 py-1 text-[11px] text-muted-foreground">Click changed lines to pick them (Shift for a range), then use the hunk buttons.</div>
      )}
      {q.isError ? (
        <div className="p-4 text-del">{String((q.error as { message?: string })?.message ?? q.error)}</div>
      ) : q.isLoading ? (
        <div className="flex flex-1 items-center justify-center text-muted-foreground">
          <Spinner className="mr-2" /> Loading diff…
        </div>
      ) : !diff ? (
        <div className="flex flex-1 items-center justify-center text-muted-foreground">{ignoreWs ? "Only whitespace changed in this file." : "No changes in this file any more."}</div>
      ) : image ? (
        <ImageDiff repo={repo} source={source} diff={diff} />
      ) : diff.binary ? (
        <div className="flex flex-1 items-center justify-center text-muted-foreground">Binary file. Its contents are not shown.</div>
      ) : diff.hunks.length === 0 ? (
        <div className="flex flex-1 items-center justify-center text-muted-foreground">
          {diff.oldMode !== diff.newMode ? `Only the file mode changed (${diff.oldMode} → ${diff.newMode}).` : ignoreWs ? "Only whitespace changed in this file." : "Empty file."}
        </div>
      ) : (
        <div ref={parent} className="selectable min-h-0 flex-1 overflow-auto" style={codeStyle}>
          {diff.truncated && <div className="sticky top-0 z-10 bg-conflict/20 px-3 py-1 font-sans text-[11.5px]">Very large diff; the rest is cut off here.</div>}
          <div style={{ height: virt.getTotalSize(), position: "relative", width: view === "unified" && !wrap ? `max(100%, ${140 + Math.ceil(longest * fontSize * 0.62)}px)` : "100%" }}>
            {virt.getVirtualItems().map((v) => {
              const r = rows[v.index];
              const base = cn("absolute inset-x-0", wrap && "top-0");
              if (r.t === "hunk") {
                return (
                  <div key={v.key} ref={measure} data-index={v.index} className={base} style={wrap ? { transform: `translateY(${v.start}px)`, height: ROW } : { top: v.start, height: ROW }}>
                    <HunkHeader hi={r.hi} />
                  </div>
                );
              }
              const h = diff.hunks[r.hi];
              if (r.t === "line") {
                const l = h.lines[r.li];
                if (l.kind === "\\") {
                  return (
                    <div key={v.key} ref={measure} data-index={v.index} className={cn(base, "pl-24 text-[11px] text-muted-foreground italic")} style={rowStyle(v.start)}>
                      {l.text}
                    </div>
                  );
                }
                const selected = !!sel[h.id]?.has(r.li);
                return (
                  <div key={v.key} ref={measure} data-index={v.index} className={base} style={rowStyle(v.start)} onMouseDown={(e) => toggleLine(h, r.li, e.shiftKey)}>
                    <div className={cn(lineCls(l.kind, selected), lineAction && l.kind !== " " && "cursor-pointer")}>
                      <span className={gutterCls}>{l.oldNo ?? ""}</span>
                      <span className={gutterCls}>{l.newNo ?? ""}</span>
                      <span className={cn("w-5 shrink-0 text-center", l.kind === "+" ? "text-add" : l.kind === "-" ? "text-del" : "text-transparent")}>{l.kind}</span>
                      <span className="min-w-0 pr-6">
                        <Text text={l.text} range={ranges[r.hi]?.get(r.li)} kind={l.kind} spans={syntax.get(`${r.hi}:${r.li}`)} tab={tab} />
                      </span>
                    </div>
                  </div>
                );
              }
              const side = (s: SplitSide, which: "l" | "r") => {
                if (!s) return <div className="min-h-full flex-1 bg-panel/50" />;
                const k = s.line.kind;
                const selected = !!sel[h.id]?.has(s.li) && k !== " ";
                return (
                  <div className={cn(lineCls(k, selected), "min-w-0 flex-1 overflow-hidden", lineAction && k !== " " && "cursor-pointer")} onMouseDown={(e) => k !== " " && toggleLine(h, s.li, e.shiftKey)}>
                    <span className={gutterCls}>{which === "l" ? s.line.oldNo : s.line.newNo}</span>
                    <span className={cn("w-4 shrink-0 text-center", k === "+" ? "text-add" : k === "-" ? "text-del" : "text-transparent")}>{k}</span>
                    <span className={cn("min-w-0 pr-3", !wrap && "truncate")}>
                      <Text text={s.line.text} range={ranges[r.hi]?.get(s.li)} kind={k} spans={syntax.get(`${r.hi}:${s.li}`)} tab={tab} />
                    </span>
                  </div>
                );
              };
              return (
                <div key={v.key} ref={measure} data-index={v.index} className={cn(base, "flex divide-x divide-border")} style={{ ...rowStyle(v.start), width: "100%" }}>
                  {side(r.left, "l")}
                  {side(r.right, "r")}
                </div>
              );
            })}
          </div>
        </div>
      )}
    </div>
  );
}
