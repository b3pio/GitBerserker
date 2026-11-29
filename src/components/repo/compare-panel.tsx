import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { writeText } from "@tauri-apps/plugin-clipboard-manager";
import { toast } from "sonner";
import { ArrowDownUpIcon, GitCompareArrowsIcon, XIcon } from "lucide-react";
import { ContextMenuItem, ContextMenuSeparator } from "@/components/ui/context-menu";
import { api, errorMessage } from "@/lib/api";
import { plural, short, whenPhrase } from "@/lib/format";
import { useCommitDetail } from "@/lib/queries";
import { openInEditor } from "@/lib/repo-actions";
import { useStore, useUi } from "@/lib/store";
import type { Commit } from "@/lib/types";
import { FileList } from "./file-list";
import { HostingFileItems } from "./hosting-items";

function Side({ label, c, repo }: { label: string; c: Commit | undefined; repo: string }) {
  const jumpTo = useStore((s) => s.jumpTo);
  const dateFormat = useStore((s) => s.settings?.ui.dateFormat ?? "relative");
  return (
    <div className="flex min-w-0 items-baseline gap-2">
      <span className="w-8 shrink-0 text-[11px] text-muted-foreground">{label}</span>
      {c ? (
        <>
          <button className="shrink-0 font-mono text-[11.5px] text-brand hover:underline" title="Show in the graph" onClick={() => jumpTo(repo, c.sha, "commit")}>
            {short(c.sha)}
          </button>
          <span className="min-w-0 flex-1 truncate" title={c.subject}>
            {c.subject}
          </span>
          <span className="shrink-0 text-[11px] text-muted-foreground">{whenPhrase(c.commitTime, dateFormat)}</span>
        </>
      ) : (
        <span className="text-muted-foreground">…</span>
      )}
    </div>
  );
}

/** Two commits picked in the graph: what changed from the older to the newer one. */
export function ComparePanel({ repo, a, b }: { repo: string; a: string; b: string }) {
  const ui = useUi(repo);
  const setCenter = useStore((s) => s.setCenter);
  const setCompare = useStore((s) => s.setCompare);
  const ca = useCommitDetail(repo, a).data?.commit;
  const cb = useCommitDetail(repo, b).data?.commit;
  const [flipped, setFlipped] = useState(false);
  const aOlder = !ca || !cb || ca.commitTime <= cb.commitTime;
  const [from, to] = aOlder !== flipped ? [a, b] : [b, a];
  const [cFrom, cTo] = from === a ? [ca, cb] : [cb, ca];
  const files = useQuery({ queryKey: ["commit", repo, "range", from, to], queryFn: () => api.rangeFiles(repo, from, to), staleTime: Infinity });
  const src = ui.center.kind === "diff" ? ui.center.source : null;
  const activePath = src?.kind === "range" && src.from === from && src.to === to ? src.path : null;
  const add = (files.data ?? []).reduce((n, f) => n + (f.additions ?? 0), 0);
  const del = (files.data ?? []).reduce((n, f) => n + (f.deletions ?? 0), 0);

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="shrink-0 border-b p-3">
        <div className="mb-2 flex items-center gap-2 text-[11.5px] text-muted-foreground">
          <GitCompareArrowsIcon className="size-3.5" />
          <span>Comparing two commits</span>
          <button className="ml-auto flex items-center gap-1 rounded px-1 hover:bg-row-hover hover:text-foreground" title="Swap the direction" onClick={() => setFlipped(!flipped)}>
            <ArrowDownUpIcon className="size-3.5" /> Swap
          </button>
          <button className="rounded p-0.5 hover:bg-row-hover hover:text-foreground" title="Stop comparing" aria-label="Stop comparing" onClick={() => setCompare(repo, null)}>
            <XIcon className="size-3.5" />
          </button>
        </div>
        <div className="grid gap-1">
          <Side label="from" c={cFrom} repo={repo} />
          <Side label="to" c={cTo} repo={repo} />
        </div>
        <p className="mt-2 text-[11px] text-muted-foreground">Ctrl+click the second commit again to stop comparing.</p>
      </div>
      <div className="flex h-8 shrink-0 items-center gap-2 border-b px-3">
        <span className="font-semibold">{files.data ? plural(files.data.length, "file") : "Files"}</span>
        {files.data && (
          <span className="font-mono text-[11px] tabular">
            <span className="text-add">+{add}</span> <span className="text-del">-{del}</span>
          </span>
        )}
      </div>
      <div className="min-h-0 flex-1 overflow-auto">
        {files.isLoading ? (
          <div className="p-3 text-muted-foreground">Loading files…</div>
        ) : files.error ? (
          <div className="p-3 text-del">{errorMessage(files.error)}</div>
        ) : files.data?.length === 0 ? (
          <div className="p-3 text-muted-foreground">The two commits have the same files.</div>
        ) : (
          <FileList
            files={files.data ?? []}
            activePath={activePath}
            onOpen={(f) => setCenter(repo, { kind: "diff", source: { kind: "range", from, to, path: f.path, oldPath: f.oldPath } })}
            menu={(f) => (
              <>
                <ContextMenuItem onClick={() => setCenter(repo, { kind: "history", path: f.path })}>File history</ContextMenuItem>
                {f.status !== "D" && <ContextMenuItem onClick={() => setCenter(repo, { kind: "blame", path: f.path, rev: to })}>Blame at {short(to)}</ContextMenuItem>}
                <ContextMenuSeparator />
                <ContextMenuItem onClick={() => openInEditor(repo, f.path)}>Open current file in editor</ContextMenuItem>
                <ContextMenuItem
                  onClick={async () => {
                    await writeText(f.path);
                    toast.success("Copied path");
                  }}
                >
                  Copy path
                </ContextMenuItem>
                {f.status !== "D" && <HostingFileItems repo={repo} rev={to} path={f.path} />}
              </>
            )}
          />
        )}
      </div>
    </div>
  );
}
