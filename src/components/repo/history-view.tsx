import { useMemo, useRef, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { useVirtualizer } from "@tanstack/react-virtual";
import { XIcon } from "lucide-react";
import { cn } from "cn";
import { Spinner } from "@/components/ui/spinner";
import { api } from "@/lib/api";
import { useStore } from "@/lib/store";
import { authorColor, commitDate, fullTime, short } from "@/lib/format";
import { DiffView } from "./diff-view";

export function HistoryView({ repo, path }: { repo: string; path: string }) {
  const dateFormat = useStore((s) => s.settings?.ui.dateFormat ?? "relative");
  const setCenter = useStore((s) => s.setCenter);
  const jumpTo = useStore((s) => s.jumpTo);
  const q = useQuery({ queryKey: ["history", repo, path], queryFn: () => api.fileHistory(repo, path, 500) });
  const [pick, setPick] = useState(0);
  const revs = q.data ?? [];
  const cur = revs[pick];

  return (
    <div className="flex h-full min-h-0 flex-col">
      <div className="flex h-10 shrink-0 items-center gap-3 border-b px-3">
        <span className="font-semibold">History of {path}</span>
        <span className="text-muted-foreground">{q.data ? `${revs.length} commits, following renames` : ""}</span>
        <button className="ml-auto rounded p-1 text-muted-foreground hover:text-foreground" title="Close (Esc)" onClick={() => setCenter(repo, { kind: "graph" })}>
          <XIcon className="size-4" />
        </button>
      </div>
      {q.isLoading ? (
        <div className="flex flex-1 items-center justify-center text-muted-foreground">
          <Spinner className="mr-2" /> Walking history…
        </div>
      ) : q.isError ? (
        <div className="p-6 text-del">{String((q.error as { message?: string })?.message ?? q.error)}</div>
      ) : (
        <div className="grid min-h-0 flex-1 grid-cols-[20rem_minmax(0,1fr)]">
          <div className="min-h-0 overflow-auto border-r">
            {revs.map((r, i) => (
              <button
                key={r.commit.sha}
                className={cn("flex w-full flex-col items-start gap-0.5 border-b px-3 py-1.5 text-left hover:bg-row-hover", i === pick && "bg-row-selected")}
                onClick={() => setPick(i)}
                onDoubleClick={() => jumpTo(repo, r.commit.sha, "commit")}
                title="Double-click to show it in the graph"
              >
                <span className="w-full truncate">{r.commit.subject}</span>
                <span className="flex w-full gap-2 text-[11px] text-muted-foreground">
                  <span className="font-mono">{short(r.commit.sha)}</span>
                  <span className="truncate">{r.commit.authorName}</span>
                  <span className="ml-auto shrink-0">{commitDate(r.commit.authorTime, dateFormat)}</span>
                </span>
                {r.path !== path && <span className="text-[11px] text-move">as {r.path}</span>}
              </button>
            ))}
          </div>
          <div className="min-h-0">{cur && <DiffView key={cur.commit.sha} repo={repo} source={{ kind: "commit", sha: cur.commit.sha, path: cur.path, oldPath: null }} />}</div>
        </div>
      )}
    </div>
  );
}

const ROW = 20;

export function BlameView({ repo, path, rev }: { repo: string; path: string; rev: string | null }) {
  const dateFormat = useStore((s) => s.settings?.ui.dateFormat ?? "relative");
  const setCenter = useStore((s) => s.setCenter);
  const jumpTo = useStore((s) => s.jumpTo);
  const q = useQuery({ queryKey: ["blame", repo, path, rev], queryFn: () => api.blame(repo, path, rev) });
  const parent = useRef<HTMLDivElement>(null);
  const lines = q.data?.lines ?? [];
  const virt = useVirtualizer({ count: lines.length, getScrollElement: () => parent.current, estimateSize: () => ROW, overscan: 30 });
  const ages = useMemo(() => {
    const times = Object.values(q.data?.commits ?? {}).map((c) => c.authorTime);
    return { min: Math.min(...times, Date.now() / 1000), max: Math.max(...times, 0) };
  }, [q.data]);

  return (
    <div className="flex h-full min-h-0 flex-col">
      <div className="flex h-10 shrink-0 items-center gap-3 border-b px-3">
        <span className="font-semibold">Blame {path}</span>
        <span className="text-muted-foreground">{rev ? `at ${short(rev)}` : "working copy"}</span>
        <button className="ml-auto rounded p-1 text-muted-foreground hover:text-foreground" title="Close (Esc)" onClick={() => setCenter(repo, { kind: "graph" })}>
          <XIcon className="size-4" />
        </button>
      </div>
      {q.isLoading ? (
        <div className="flex flex-1 items-center justify-center text-muted-foreground">
          <Spinner className="mr-2" /> Running blame…
        </div>
      ) : q.isError ? (
        <div className="p-6 text-del">{String((q.error as { message?: string })?.message ?? q.error)}</div>
      ) : (
        <div ref={parent} className="selectable min-h-0 flex-1 overflow-auto">
          <div style={{ height: virt.getTotalSize(), position: "relative" }}>
            {virt.getVirtualItems().map((v) => {
              const l = lines[v.index];
              const c = q.data!.commits[l.sha];
              const prev = v.index > 0 ? lines[v.index - 1].sha : null;
              const first = prev !== l.sha;
              const age = ages.max > ages.min ? (c.authorTime - ages.min) / (ages.max - ages.min) : 1;
              return (
                <div key={v.key} className="absolute inset-x-0 flex font-mono text-[12px] leading-[20px]" style={{ top: v.start, height: ROW }}>
                  <button
                    className={cn("flex w-72 shrink-0 items-center gap-2 border-r px-2 text-left font-sans text-[11.5px] hover:bg-row-hover", !first && "text-transparent")}
                    style={{ boxShadow: `inset 3px 0 0 ${authorColor(l.sha)}` }}
                    onClick={() => jumpTo(repo, l.sha, "commit")}
                    title={`${c?.summary}\n${c?.author}, ${fullTime(c?.authorTime ?? 0)}`}
                  >
                    <span className="w-14 shrink-0 font-mono">{short(l.sha)}</span>
                    <span className="truncate" style={{ opacity: first ? 0.45 + age * 0.55 : 0 }}>
                      {c?.author}, {commitDate(c?.authorTime ?? 0, dateFormat)}
                    </span>
                  </button>
                  <span className="w-12 shrink-0 pr-2 text-right text-muted-foreground/60 tabular">{l.line}</span>
                  <span className="pr-6 whitespace-pre">{l.text.replace(/\t/g, "    ") || " "}</span>
                </div>
              );
            })}
          </div>
        </div>
      )}
    </div>
  );
}
