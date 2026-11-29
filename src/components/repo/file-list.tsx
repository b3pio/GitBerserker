import { useMemo, useRef, useState } from "react";
import { useVirtualizer } from "@tanstack/react-virtual";
import { ChevronRightIcon, FolderIcon } from "lucide-react";
import { cn } from "cn";
import { ContextMenu, ContextMenuContent, ContextMenuTrigger } from "@/components/ui/context-menu";
import { STATUS_COLOR } from "@/lib/format";
import { dirOf, fileRows, nameOf, useFileListPrefs, type FileItem, type FileRow } from "@/lib/file-order";

export type { FileItem };

interface Props<T extends FileItem> {
  files: T[];
  activePath?: string | null;
  selected?: Set<string>;
  onSelect?: (path: string, e: React.MouseEvent) => void;
  onOpen: (f: T) => void;
  actions?: (f: T) => React.ReactNode;
  menu?: (f: T) => React.ReactNode;
  maxHeight?: number;
}

const ROW = 24;

/** Changed files as paths or as a folder tree, sorted the way the profile says. */
export function FileList<T extends FileItem>({ files, activePath, selected, onSelect, onOpen, actions, menu, maxHeight }: Props<T>) {
  const parent = useRef<HTMLDivElement>(null);
  const { sort, view } = useFileListPrefs();
  const [collapsed, setCollapsed] = useState<Set<string>>(new Set());
  const rows = useMemo(() => fileRows(files, sort, view, collapsed), [files, sort, view, collapsed]);
  const virt = useVirtualizer({ count: rows.length, getScrollElement: () => parent.current, estimateSize: () => ROW, overscan: 10 });
  const height = maxHeight ? Math.min(maxHeight, rows.length * ROW) : undefined;
  const tree = view === "tree";

  const toggle = (path: string) =>
    setCollapsed((c) => {
      const n = new Set(c);
      if (n.has(path)) n.delete(path);
      else n.add(path);
      return n;
    });

  const renderFile = (f: T, depth: number) => {
    const isSel = selected?.has(f.path);
    const row = (
      <div
        className={cn(
          "group flex h-6 cursor-default items-center gap-2 pr-3 text-[12.5px] hover:bg-row-hover",
          activePath === f.path && "bg-row-selected",
          isSel && activePath !== f.path && "bg-row-selected/50",
        )}
        style={{ paddingLeft: 12 + depth * 14 }}
        onMouseDown={(e) => {
          if (e.button !== 0) return;
          onSelect?.(f.path, e);
        }}
        onClick={(e) => {
          if (e.ctrlKey || e.metaKey || e.shiftKey) return;
          onOpen(f);
        }}
        title={f.oldPath ? `${f.oldPath} → ${f.path}` : f.path}
      >
        <span className={cn("w-3 shrink-0 text-center font-mono text-[11px] font-bold", STATUS_COLOR[f.status] ?? "text-muted-foreground")}>{f.status === "?" ? "+" : f.status}</span>
        <span className="flex min-w-0 flex-1 items-baseline overflow-hidden whitespace-nowrap">
          {!tree && (
            <span className="truncate text-muted-foreground" style={{ direction: "rtl", textAlign: "left" }}>
              <bdi>{dirOf(f.path)}</bdi>
            </span>
          )}
          <span className={cn("text-foreground", tree ? "truncate" : "shrink-0")}>{nameOf(f.path)}</span>
        </span>
        {f.additions != null || f.deletions != null ? (
          <span className="shrink-0 font-mono text-[10.5px] tabular">
            {f.binary ? (
              <span className="text-muted-foreground">bin</span>
            ) : (
              <>
                <span className="text-add">+{f.additions ?? 0}</span> <span className="text-del">-{f.deletions ?? 0}</span>
              </>
            )}
          </span>
        ) : null}
        {actions && <span className="flex shrink-0 items-center gap-0.5 opacity-0 group-hover:opacity-100">{actions(f)}</span>}
      </div>
    );
    if (!menu) return row;
    return (
      <ContextMenu>
        <ContextMenuTrigger>{row}</ContextMenuTrigger>
        <ContextMenuContent>{menu(f)}</ContextMenuContent>
      </ContextMenu>
    );
  };

  const renderRow = (r: FileRow<T>) =>
    r.kind === "file" ? (
      renderFile(r.file, r.depth)
    ) : (
      <div className="flex h-6 cursor-default items-center gap-1.5 pr-3 text-[12.5px] hover:bg-row-hover" style={{ paddingLeft: 8 + r.depth * 14 }} onClick={() => toggle(r.path)} title={r.path}>
        <ChevronRightIcon className={cn("size-3 shrink-0 text-muted-foreground transition-transform", !collapsed.has(r.path) && "rotate-90")} />
        <FolderIcon className="size-3.5 shrink-0 text-muted-foreground" />
        <span className="truncate">{r.label}</span>
        <span className="ml-auto shrink-0 text-[10.5px] text-muted-foreground tabular">{r.count}</span>
      </div>
    );

  const key = (r: FileRow<T>) => (r.kind === "dir" ? `d:${r.path}` : r.file.path + (r.file.oldPath ?? ""));

  if (rows.length < 200) {
    return (
      <div className="overflow-auto" style={{ maxHeight }}>
        {rows.map((r) => (
          <div key={key(r)}>{renderRow(r)}</div>
        ))}
      </div>
    );
  }
  return (
    <div ref={parent} className="overflow-auto" style={{ height: height ?? "100%" }}>
      <div style={{ height: virt.getTotalSize(), position: "relative" }}>
        {virt.getVirtualItems().map((v) => (
          <div key={key(rows[v.index])} className="absolute inset-x-0" style={{ top: v.start, height: ROW }}>
            {renderRow(rows[v.index])}
          </div>
        ))}
      </div>
    </div>
  );
}
