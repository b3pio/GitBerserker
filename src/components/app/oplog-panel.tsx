import { useEffect, useRef } from "react";
import { cn } from "cn";
import { useStore } from "@/lib/store";
import { api } from "@/lib/api";
import { setSetting } from "@/lib/settings";

export function OpLogPanel() {
  const log = useStore((s) => s.oplog);
  const setOplog = useStore((s) => s.setOplog);
  const showReads = useStore((s) => s.settings?.activityLog.includeReads ?? false);
  const setShowReads = (v: boolean) => void setSetting("app", "activityLog.includeReads", v);
  const end = useRef<HTMLDivElement>(null);
  const rows = showReads ? log : log.filter((r) => !r.readOnly);

  useEffect(() => {
    end.current?.scrollIntoView({ block: "end" });
  }, [rows.length]);

  return (
    <div className="flex h-48 shrink-0 flex-col border-t bg-panel">
      <div className="flex h-8 shrink-0 items-center gap-3 border-b px-3 text-[11.5px] text-muted-foreground">
        <span className="font-semibold text-foreground">Command log</span>
        <span>Every git command GitBerserker ran, newest last. Stays on this machine.</span>
        <label className="ml-auto flex items-center gap-1.5">
          <input type="checkbox" checked={showReads} onChange={(e) => setShowReads(e.target.checked)} />
          Include reads
        </label>
        <button
          className="rounded px-2 py-0.5 hover:bg-row-hover hover:text-foreground"
          onClick={async () => {
            await api.oplogClear();
            setOplog([]);
          }}
        >
          Clear
        </button>
      </div>
      <div className="selectable min-h-0 flex-1 overflow-auto px-3 py-1 font-mono text-[11.5px]">
        {rows.map((r, i) => (
          <div key={i} className={cn("flex gap-3 py-px", r.error && "text-del")}>
            <span className="w-16 shrink-0 text-muted-foreground tabular">{new Date(r.time).toLocaleTimeString()}</span>
            <span className="w-14 shrink-0 text-right text-muted-foreground tabular">{r.ms} ms</span>
            <span className="min-w-0 flex-1 break-all">
              git {r.args}
              {r.error && <span className="block whitespace-pre-wrap opacity-90">{r.error}</span>}
            </span>
          </div>
        ))}
        <div ref={end} />
      </div>
    </div>
  );
}
