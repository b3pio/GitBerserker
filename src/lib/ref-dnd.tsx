import { useEffect, useRef } from "react";
import { create } from "zustand";
import { api } from "./api";
import { run } from "./actions";
import { mergeInto, rebaseOnto } from "./repo-actions";
import { useStore } from "./store";
import { short } from "./format";
import type { RefInfo } from "./types";

const MIME = "application/x-gitberserker-ref";

export interface DraggedRef {
  name: string;
  short: string;
  kind: "local" | "remote";
  isHead: boolean;
}

/** Branches can be dragged; tags cannot. */
export function startRefDrag(e: React.DragEvent, r: RefInfo) {
  if (r.kind === "tag") {
    e.preventDefault();
    return;
  }
  const payload: DraggedRef = { name: r.name, short: r.short, kind: r.kind, isHead: r.kind === "local" && r.isHead };
  e.dataTransfer.setData(MIME, JSON.stringify(payload));
  e.dataTransfer.setData("text/plain", r.short);
  e.dataTransfer.effectAllowed = "move";
}

export const carriesRef = (e: React.DragEvent) => e.dataTransfer.types.includes(MIME);

function readRef(e: React.DragEvent): DraggedRef | null {
  try {
    return JSON.parse(e.dataTransfer.getData(MIME)) as DraggedRef;
  } catch {
    return null;
  }
}

export type DropTarget = { kind: "ref"; ref: RefInfo } | { kind: "commit"; sha: string };

interface DropItem {
  label: string;
  run: () => unknown;
}

interface DropMenuState {
  menu: { x: number; y: number; title: string; items: DropItem[] } | null;
  set: (menu: DropMenuState["menu"]) => void;
}

export const useDropMenu = create<DropMenuState>((set) => ({ menu: null, set: (menu) => set({ menu }) }));

/** What dropping `src` on `target` can do. Only operations on the checked-out branch, plus push. */
function actions(repo: string, src: DraggedRef, target: DropTarget, headBranch: string | null): DropItem[] {
  const setDialog = useStore.getState().setDialog;
  const setCenter = useStore.getState().setCenter;
  const items: DropItem[] = [];
  if (target.kind === "ref") {
    const t = target.ref;
    if (t.name === src.name) return [];
    const tHead = t.kind === "local" && t.isHead;
    if (tHead && headBranch) {
      items.push({ label: `Merge ${src.short} into ${headBranch}`, run: () => mergeInto(repo, src.short, headBranch) });
      items.push({ label: `Rebase ${headBranch} onto ${src.short}`, run: () => rebaseOnto(repo, src.short, headBranch) });
    }
    if (src.isHead && headBranch && t.kind !== "tag") {
      items.push({ label: `Merge ${t.short} into ${headBranch}`, run: () => mergeInto(repo, t.short, headBranch) });
      items.push({ label: `Rebase ${headBranch} onto ${t.short}`, run: () => rebaseOnto(repo, t.short, headBranch) });
      items.push({ label: `Rewrite ${headBranch} onto ${t.short} step by step…`, run: () => setCenter(repo, { kind: "rebase", base: t.name }) });
    }
    if (src.kind === "local" && t.kind === "remote") {
      const [remote, ...rest] = t.short.split("/");
      const branch = rest.join("/");
      items.push({
        label: `Push ${src.short} to ${t.short}`,
        run: () => run(repo, "Push", () => api.push(repo, { remote, source: src.short, target: branch }, `Push ${src.short}`), { success: `Pushed ${src.short} to ${t.short}` }),
      });
    }
  } else if (src.isHead && headBranch) {
    items.push({ label: `Rebase ${headBranch} onto ${short(target.sha)}`, run: () => rebaseOnto(repo, target.sha, headBranch) });
    items.push({ label: `Reset ${headBranch} to ${short(target.sha)}…`, run: () => setDialog({ kind: "reset", repo, target: target.sha, targetLabel: short(target.sha) }) });
  }
  return items;
}

/** Drag-over and drop handlers for anything a branch can be dropped on. */
export function dropHandlers(repo: string, target: DropTarget, headBranch: string | null) {
  return {
    onDragOver: (e: React.DragEvent) => {
      if (!carriesRef(e)) return;
      e.preventDefault();
      e.dataTransfer.dropEffect = "move";
    },
    onDrop: (e: React.DragEvent) => {
      const src = readRef(e);
      if (!src) return;
      e.preventDefault();
      e.stopPropagation();
      const items = actions(repo, src, target, headBranch);
      const onto = target.kind === "ref" ? target.ref.short : short(target.sha);
      useDropMenu.getState().set({
        x: e.clientX,
        y: e.clientY,
        title: `${src.short} → ${onto}`,
        items: items.length ? items : [{ label: "Nothing to do here: drop onto or from the checked-out branch", run: () => {} }],
      });
    },
  };
}

export function DropMenuHost() {
  const menu = useDropMenu((s) => s.menu);
  const close = () => useDropMenu.getState().set(null);
  const box = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!menu) return;
    const onDown = (e: MouseEvent) => {
      if (box.current && !box.current.contains(e.target as Node)) close();
    };
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && close();
    window.addEventListener("mousedown", onDown);
    window.addEventListener("keydown", onKey);
    return () => {
      window.removeEventListener("mousedown", onDown);
      window.removeEventListener("keydown", onKey);
    };
  }, [menu]);
  if (!menu) return null;
  const left = Math.min(menu.x, window.innerWidth - 320);
  const top = Math.min(menu.y, window.innerHeight - 40 - menu.items.length * 30);
  return (
    <div ref={box} role="menu" className="fixed z-50 min-w-64 rounded-lg border bg-popover p-1 text-[12.5px] text-popover-foreground shadow-lg" style={{ left, top }}>
      <div className="truncate px-2 py-1 text-[11px] text-muted-foreground">{menu.title}</div>
      {menu.items.map((it) => (
        <button
          key={it.label}
          role="menuitem"
          className="flex w-full items-center rounded-md px-2 py-1.5 text-left hover:bg-row-hover"
          onClick={() => {
            close();
            void it.run();
          }}
        >
          {it.label}
        </button>
      ))}
    </div>
  );
}
