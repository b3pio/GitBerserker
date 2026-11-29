import { useEffect, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { cn } from "cn";
import { Spinner } from "@/components/ui/spinner";
import { api, errorMessage } from "@/lib/api";
import type { DiffSource } from "@/lib/store";
import type { FileDiff } from "@/lib/types";

const IMAGE = /\.(png|jpe?g|gif|webp|bmp|ico|svg|avif)$/i;
export const isImagePath = (p: string) => IMAGE.test(p);

/** Where each side of the diff lives, as `file_data_url` takes it. */
function sides(source: DiffSource, diff: FileDiff): { old: [string, string] | null; new: [string, string] | null } {
  const oldPath = diff.oldPath ?? source.path;
  if (source.kind === "wip") {
    if (source.untracked) return { old: null, new: ["worktree", source.path] };
    return source.staged ? { old: diff.status === "A" ? null : ["HEAD", oldPath], new: diff.status === "D" ? null : ["index", source.path] } : { old: ["index", oldPath], new: diff.status === "D" ? null : ["worktree", source.path] };
  }
  const [before, after] = source.kind === "range" ? [source.from, source.to] : [`${source.sha}^`, source.sha];
  return { old: diff.status === "A" ? null : [before, oldPath], new: diff.status === "D" ? null : [after, source.path] };
}

function useImage(repo: string, at: [string, string] | null) {
  return useQuery({ queryKey: ["image", repo, at?.[0], at?.[1]], queryFn: () => api.fileDataUrl(repo, at![0], at![1]), enabled: !!at, staleTime: 60_000 });
}

function Side({ label, q, onSize }: { label: string; q: ReturnType<typeof useImage> | null; onSize: (s: string) => void }) {
  return (
    <figure className="flex min-w-0 flex-1 flex-col items-center gap-2">
      <figcaption className="text-[11.5px] text-muted-foreground">{label}</figcaption>
      <div className="flex min-h-40 w-full flex-1 items-center justify-center rounded-md border bg-[repeating-conic-gradient(var(--panel-bg-2)_0_25%,var(--panel-bg)_0_50%)] bg-[length:16px_16px] p-3">
        {!q ? (
          <span className="text-muted-foreground">None</span>
        ) : q.isLoading ? (
          <Spinner />
        ) : q.error ? (
          <span className="text-del">{errorMessage(q.error)}</span>
        ) : q.data ? (
          <img src={q.data} alt={label} className="max-h-[60vh] max-w-full object-contain" onLoad={(e) => onSize(`${e.currentTarget.naturalWidth} × ${e.currentTarget.naturalHeight}`)} />
        ) : (
          <span className="text-muted-foreground">None</span>
        )}
      </div>
    </figure>
  );
}

/** Before and after side by side, or one over the other with a slider. */
export function ImageDiff({ repo, source, diff }: { repo: string; source: DiffSource; diff: FileDiff }) {
  const s = sides(source, diff);
  const before = useImage(repo, s.old);
  const after = useImage(repo, s.new);
  const [mode, setMode] = useState<"side" | "swipe">("side");
  const [pos, setPos] = useState(50);
  const [sizes, setSizes] = useState<{ before?: string; after?: string }>({});
  useEffect(() => setSizes({}), [diff]);
  const both = !!s.old && !!s.new && !!before.data && !!after.data;

  return (
    <div className="flex min-h-0 flex-1 flex-col gap-3 overflow-auto p-4">
      <div className="flex items-center gap-3 text-[12px]">
        {both && (
          <div className="flex rounded-md border">
            {(["side", "swipe"] as const).map((m) => (
              <button key={m} className={cn("px-2.5 py-1", mode === m ? "bg-row-selected text-foreground" : "text-muted-foreground hover:text-foreground")} onClick={() => setMode(m)}>
                {m === "side" ? "Side by side" : "Swipe"}
              </button>
            ))}
          </div>
        )}
        <span className="text-muted-foreground">
          {sizes.before && `Before ${sizes.before}`}
          {sizes.before && sizes.after && " · "}
          {sizes.after && `After ${sizes.after}`}
        </span>
      </div>
      {mode === "swipe" && both ? (
        <div className="grid gap-2">
          <div className="relative mx-auto inline-block max-w-full overflow-hidden rounded-md border bg-[repeating-conic-gradient(var(--panel-bg-2)_0_25%,var(--panel-bg)_0_50%)] bg-[length:16px_16px]">
            <img src={after.data!} alt="After" className="block max-h-[60vh] max-w-full" />
            <img src={before.data!} alt="Before" className="absolute inset-0 block h-full w-full object-contain" style={{ clipPath: `inset(0 ${100 - pos}% 0 0)` }} />
            <div className="pointer-events-none absolute inset-y-0 w-px bg-brand" style={{ left: `${pos}%` }} />
          </div>
          <input type="range" min={0} max={100} value={pos} onChange={(e) => setPos(Number(e.target.value))} className="mx-auto w-80 [accent-color:var(--accent)]" aria-label="Before and after split" />
        </div>
      ) : (
        <div className="flex min-h-0 flex-1 gap-4">
          <Side label="Before" q={s.old ? before : null} onSize={(v) => setSizes((x) => ({ ...x, before: v }))} />
          <Side label="After" q={s.new ? after : null} onSize={(v) => setSizes((x) => ({ ...x, after: v }))} />
        </div>
      )}
    </div>
  );
}
