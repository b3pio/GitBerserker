import { TerminalSquareIcon, XIcon } from "lucide-react";
import { cn } from "cn";
import { useStore } from "@/lib/store";
import { api } from "@/lib/api";
import { Spinner } from "@/components/ui/spinner";

export function StatusBar() {
  const ops = useStore((s) => s.ops);
  const oplogOpen = useStore((s) => s.oplogOpen);
  const setOplogOpen = useStore((s) => s.setOplogOpen);
  const info = useStore((s) => s.appInfo);
  const lastError = useStore((s) => {
    const l = s.oplog;
    for (let i = l.length - 1; i >= Math.max(0, l.length - 30); i--) if (l[i].error) return l[i];
    return null;
  });

  return (
    <div className="flex h-7 shrink-0 items-center gap-4 border-t bg-toolbar px-3 text-[11.5px] text-muted-foreground">
      <div className="flex min-w-0 flex-1 items-center gap-4">
        {ops.map((o) => (
          <div key={o.op} className="flex min-w-0 items-center gap-2 text-foreground">
            <Spinner className="size-3.5 text-brand" />
            <span className="truncate">{o.label}</span>
            {o.progress?.phase && (
              <span className="truncate text-muted-foreground">
                {o.progress.phase}
                {o.progress.percent != null && ` ${o.progress.percent}%`}
              </span>
            )}
            {o.progress?.percent != null && (
              <span className="relative h-1 w-24 overflow-hidden rounded bg-panel-3">
                <span className="absolute inset-y-0 left-0 bg-brand transition-[width]" style={{ width: `${o.progress.percent}%` }} />
              </span>
            )}
            <button className="rounded p-0.5 hover:bg-row-hover" title="Cancel" onClick={() => api.cancelOp(o.op)}>
              <XIcon className="size-3" />
            </button>
          </div>
        ))}
      </div>
      <button
        className={cn("flex items-center gap-1.5 rounded px-1.5 py-0.5 hover:bg-row-hover hover:text-foreground", oplogOpen && "text-foreground", lastError && "text-del")}
        onClick={() => setOplogOpen(!oplogOpen)}
        title="Every git command GitBerserker ran"
      >
        <TerminalSquareIcon className="size-3.5" />
        Command log
      </button>
      <span>{info?.git ? `git ${info.git.version.replace(/\.windows\.\d+$/, "")}` : "git not found"}</span>
    </div>
  );
}
