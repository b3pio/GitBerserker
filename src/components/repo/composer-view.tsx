import { useEffect, useMemo, useRef, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { readText, writeText } from "@tauri-apps/plugin-clipboard-manager";
import { toast } from "sonner";
import { ArrowDownIcon, ArrowUpIcon, ClipboardCopyIcon, ClipboardPasteIcon, PlusIcon, RefreshCwIcon, Trash2Icon, XIcon } from "lucide-react";
import { cn } from "cn";
import { Button } from "@/components/ui/button";
import { Spinner } from "@/components/ui/spinner";
import { api } from "@/lib/api";
import { run } from "@/lib/actions";
import { useStore } from "@/lib/store";
import { laneColor, laneInk, plural, splitPath, STATUS_WORD } from "@/lib/format";
import type { ComposeSnapshot, ComposeUnit } from "@/lib/types";

interface DraftCommit {
  id: string;
  message: string;
  units: number[];
}

const newCommit = (): DraftCommit => ({ id: crypto.randomUUID(), message: "", units: [] });

// Line numbers in the hunk header move when an earlier hunk grows, so they are not part of a unit's identity.
const unitKey = (u: ComposeUnit) => [u.path, u.status, u.wholeFile, u.binary, u.header?.replace(/^@@[^@]*@@/, "") ?? "", ...u.lines.map((l) => l.kind + l.text)].join("\n");

/** Old unit index to new unit index, for the units whose change is still there unchanged. */
function remapUnits(before: ComposeUnit[], after: ComposeUnit[]): Map<number, number> {
  const free = new Map<string, number[]>();
  for (const u of after) {
    const k = unitKey(u);
    free.set(k, [...(free.get(k) ?? []), u.index]);
  }
  const map = new Map<number, number>();
  for (const u of before) {
    const next = free.get(unitKey(u))?.shift();
    if (next !== undefined) map.set(u.index, next);
  }
  return map;
}

/** What the agent gets: the plan contract plus every unit, so it can answer with a plan JSON. */
function agentBrief(snap: ComposeSnapshot): string {
  const units = snap.units.map((u) => ({
    index: u.index,
    path: u.path,
    status: STATUS_WORD[u.status] ?? u.status,
    wholeFile: u.wholeFile,
    header: u.header,
    diff: u.binary ? "(binary)" : u.lines.slice(0, 120).map((l) => `${l.kind}${l.text}`).join("\n"),
  }));
  return [
    "Split these working-tree changes into a few clean, atomic commits.",
    "Every unit index may appear in at most one commit; units you leave out stay uncommitted.",
    "Order commits so each one builds on the previous. Reply with JSON only, in exactly this shape:",
    JSON.stringify({ token: snap.token, commits: [{ message: "Summary line\n\nWhy the change was made.", units: [0, 1] }] }, null, 2),
    "Units:",
    JSON.stringify(units, null, 1),
  ].join("\n\n");
}

function UnitBlock({ u, owner, onToggle }: { u: ComposeUnit; owner: number; onToggle: () => void }) {
  const [open, setOpen] = useState(false);
  const lines = open ? u.lines : u.lines.slice(0, 8);
  return (
    <div className={cn("border-b border-border", owner >= 0 && "bg-panel")}>
      <button className="flex w-full items-center gap-2 px-3 py-1 text-left hover:bg-row-hover" onClick={onToggle}>
        <span
          className={cn("flex size-5 shrink-0 items-center justify-center rounded text-[11px] font-bold", owner < 0 && "border border-foreground/25 text-muted-foreground")}
          style={owner >= 0 ? { backgroundColor: laneColor(owner), color: laneInk(owner) } : undefined}
        >
          {owner >= 0 ? owner + 1 : ""}
        </span>
        <span className="min-w-0 flex-1 truncate font-mono text-[11px] text-muted-foreground">{u.wholeFile ? `whole file, ${STATUS_WORD[u.status] ?? u.status}` : u.header}</span>
        <span className="shrink-0 font-mono text-[10.5px] tabular">
          {u.binary ? "bin" : (
            <>
              <span className="text-add">+{u.additions}</span> <span className="text-del">-{u.deletions}</span>
            </>
          )}
        </span>
      </button>
      {!u.binary && u.lines.length > 0 && (
        <div className="pb-1 pl-10">
          <pre className="overflow-x-auto font-mono text-[11.5px] leading-[18px]">
            {lines.map((l, i) => (
              <div key={i} className={l.kind === "+" ? "text-add" : l.kind === "-" ? "text-del" : "text-muted-foreground"}>
                {l.kind === "\\" ? l.text : `${l.kind}${l.text}`}
              </div>
            ))}
          </pre>
          {u.lines.length > 8 && (
            <button className="text-[11px] text-brand hover:underline" onClick={() => setOpen(!open)}>
              {open ? "Show less" : `Show all ${u.lines.length} lines`}
            </button>
          )}
        </div>
      )}
    </div>
  );
}

export function ComposerView({ repo }: { repo: string }) {
  const setCenter = useStore((s) => s.setCenter);
  const [untracked, setUntracked] = useState(true);
  const snap = useQuery({ queryKey: ["compose", repo, untracked], queryFn: () => api.composeSnapshot(repo, untracked), staleTime: Infinity, gcTime: 0 });
  const [commits, setCommits] = useState<DraftCommit[]>(() => [newCommit()]);
  const [activeId, setActiveId] = useState<string | null>(null);
  const active = Math.max(0, commits.findIndex((c) => c.id === activeId));
  const [busy, setBusy] = useState(false);
  const data = snap.data;

  // Unit numbers shift when a snapshot adds or splits a hunk, so assignments follow each unit's content instead.
  const last = useRef<ComposeSnapshot | undefined>(undefined);
  useEffect(() => {
    if (!data) return;
    const old = last.current;
    last.current = data;
    if (!old || old.token === data.token) return;
    const map = remapUnits(old.units, data.units);
    const next = commits.map((c) => ({ ...c, units: c.units.flatMap((u) => (map.has(u) ? [map.get(u)!] : [])) }));
    const lost = commits.reduce((n, c, i) => n + c.units.length - next[i].units.length, 0);
    setCommits(next);
    if (lost) toast.info("Some assigned changes are no longer in the working tree", { description: "Check the assignments before creating commits." });
  }, [data?.token]);

  const owner = useMemo(() => {
    const m = new Map<number, number>();
    commits.forEach((c, ci) => c.units.forEach((u) => m.set(u, ci)));
    return m;
  }, [commits]);
  const files = useMemo(() => {
    const m = new Map<string, ComposeUnit[]>();
    for (const u of data?.units ?? []) m.set(u.path, [...(m.get(u.path) ?? []), u]);
    return [...m.entries()];
  }, [data]);

  const assign = (indices: number[]) => {
    const allMine = indices.every((i) => owner.get(i) === active);
    setCommits((cs) =>
      cs.map((c, ci) => {
        const without = c.units.filter((u) => !indices.includes(u));
        return ci === active && !allMine ? { ...c, units: [...without, ...indices] } : { ...c, units: without };
      }),
    );
  };
  const used = owner.size;
  const leftover = (data?.units.length ?? 0) - used;
  const ready = commits.filter((c) => c.units.length > 0);
  const problem = ready.length === 0 ? "Assign some changes to a commit." : ready.some((c) => !c.message.trim()) ? "Every commit needs a message." : null;

  const apply = async () => {
    if (!data) return;
    setBusy(true);
    const plan = { token: data.token, commits: ready.map((c) => ({ message: c.message.trim(), units: c.units })) };
    const r = await run(repo, "Compose", () => api.composeApply(repo, plan), {
      success: (x) => {
        const res = x as { commits: string[]; leftoverUnits: number };
        return `Created ${plural(res.commits.length, "commit")}${res.leftoverUnits ? `; ${plural(res.leftoverUnits, "change")} left uncommitted` : ""}`;
      },
    });
    setBusy(false);
    if (r !== undefined) setCenter(repo, { kind: "graph" });
  };

  const copyBrief = async () => {
    if (!data) return;
    await writeText(agentBrief(data));
    toast.success("Copied units and instructions", { description: "Paste them to your agent, then copy its JSON answer and use “Paste plan”." });
  };
  const pastePlan = async () => {
    if (!data) return;
    try {
      const raw = (await readText()) ?? "";
      const json = JSON.parse(raw.slice(raw.indexOf("{"), raw.lastIndexOf("}") + 1));
      if (json.token && json.token !== data.token) toast.warning("That plan was made for a different snapshot", { description: "Check the assignments before creating commits." });
      const seen = new Set<number>();
      const next: DraftCommit[] = (json.commits ?? []).map((c: { message?: string; units?: number[] }) => ({
        id: crypto.randomUUID(),
        message: String(c.message ?? ""),
        units: (c.units ?? []).filter((u) => Number.isInteger(u) && u >= 0 && u < data.units.length && !seen.has(u) && (seen.add(u), true)),
      }));
      if (!next.length) throw new Error("no commits in the plan");
      setCommits(next);
      setActiveId(next[0].id);
      toast.success(`Loaded a plan with ${plural(next.length, "commit")}`);
    } catch (e) {
      toast.error("The clipboard does not hold a plan", { description: String((e as Error).message ?? e) });
    }
  };

  return (
    <div className="flex h-full min-h-0 flex-col">
      <div className="flex h-10 shrink-0 items-center gap-3 border-b px-3">
        <span className="font-semibold">Compose commits</span>
        <span className="text-muted-foreground">{data ? `${plural(data.units.length, "change")} in ${plural(files.length, "file")}` : ""}</span>
        <label className="flex items-center gap-1.5 text-[12px] text-muted-foreground">
          <input type="checkbox" checked={untracked} onChange={(e) => setUntracked(e.target.checked)} /> Include new files
        </label>
        <div className="ml-auto flex items-center gap-1">
          <Button size="xs" variant="ghost" onClick={() => snap.refetch()} title="Read the working tree again">
            <RefreshCwIcon /> Refresh
          </Button>
          <Button size="xs" variant="ghost" onClick={copyBrief} disabled={!data} title="Copies the changes and the plan format for an agent">
            <ClipboardCopyIcon /> Copy for agent
          </Button>
          <Button size="xs" variant="ghost" onClick={pastePlan} disabled={!data} title="Reads a plan JSON from the clipboard">
            <ClipboardPasteIcon /> Paste plan
          </Button>
          <button className="rounded p-1 text-muted-foreground hover:text-foreground" title="Close (Esc)" onClick={() => setCenter(repo, { kind: "graph" })}>
            <XIcon className="size-4" />
          </button>
        </div>
      </div>
      {snap.isError ? (
        <div className="p-6 text-del">{String((snap.error as { message?: string })?.message ?? snap.error)}</div>
      ) : !data ? (
        <div className="flex flex-1 items-center justify-center text-muted-foreground">
          <Spinner className="mr-2" /> Snapshotting your changes…
        </div>
      ) : data.units.length === 0 ? (
        <div className="flex flex-1 items-center justify-center text-muted-foreground">No changes to compose.</div>
      ) : (
        <div className="grid min-h-0 flex-1 grid-cols-[minmax(0,1fr)_24rem]">
          <div className="min-h-0 overflow-auto">
            {files.map(([path, units]) => {
              const { dir, name } = splitPath(path);
              return (
                <div key={path} className="border-b">
                  <button className="sticky top-0 z-[1] flex w-full items-center gap-2 bg-panel-2 px-3 py-1.5 text-left hover:bg-panel-3" onClick={() => assign(units.map((u) => u.index))} title="Assign every change in this file to the selected commit">
                    <span className="min-w-0 flex-1 truncate">
                      <span className="text-muted-foreground">{dir}</span>
                      <span className="font-semibold">{name}</span>
                    </span>
                    <span className="text-[11px] text-muted-foreground">{plural(units.length, "change")}</span>
                  </button>
                  {units.map((u) => (
                    <UnitBlock key={u.index} u={u} owner={owner.get(u.index) ?? -1} onToggle={() => assign([u.index])} />
                  ))}
                </div>
              );
            })}
          </div>
          <div className="flex min-h-0 flex-col border-l bg-panel">
            <div className="flex items-center gap-2 border-b px-3 py-2">
              <span className="font-semibold">Commits</span>
              <span className="text-[11.5px] text-muted-foreground">click changes to assign them to the selected commit</span>
            </div>
            <div className="min-h-0 flex-1 overflow-auto p-2">
              {commits.map((c, ci) => (
                <div
                  key={c.id}
                  className={cn("mb-2 rounded-md border p-2", ci === active ? "border-brand/60 bg-row-selected" : "hover:border-foreground/25")}
                  onMouseDown={() => setActiveId(c.id)}
                >
                  <div className="mb-1.5 flex items-center gap-2">
                    <span className="flex size-5 items-center justify-center rounded text-[11px] font-bold" style={{ backgroundColor: laneColor(ci), color: laneInk(ci) }}>
                      {ci + 1}
                    </span>
                    <span className="text-[11.5px] text-muted-foreground">{plural(c.units.length, "change")}</span>
                    <div className="ml-auto flex items-center">
                      <button className="rounded p-0.5 text-muted-foreground hover:text-foreground disabled:opacity-30" disabled={ci === 0} onClick={() => setCommits((cs) => swap(cs, ci, ci - 1))} title="Earlier">
                        <ArrowUpIcon className="size-3.5" />
                      </button>
                      <button className="rounded p-0.5 text-muted-foreground hover:text-foreground disabled:opacity-30" disabled={ci === commits.length - 1} onClick={() => setCommits((cs) => swap(cs, ci, ci + 1))} title="Later">
                        <ArrowDownIcon className="size-3.5" />
                      </button>
                      <button
                        className="rounded p-0.5 text-muted-foreground hover:text-del disabled:opacity-30"
                        disabled={commits.length === 1}
                        onClick={() => {
                          setCommits((cs) => cs.filter((_, i) => i !== ci));
                          setActiveId(null);
                        }}
                        title="Remove this commit"
                      >
                        <Trash2Icon className="size-3.5" />
                      </button>
                    </div>
                  </div>
                  <textarea
                    className="h-16 w-full resize-y rounded border bg-app px-2 py-1 text-[12.5px] outline-none focus:border-brand/50"
                    placeholder="Commit message"
                    value={c.message}
                    onChange={(e) => setCommits((cs) => cs.map((x, i) => (i === ci ? { ...x, message: e.target.value } : x)))}
                  />
                </div>
              ))}
              <Button
                variant="outline"
                size="sm"
                className="w-full"
                onClick={() => {
                  const c = newCommit();
                  setCommits((cs) => [...cs, c]);
                  setActiveId(c.id);
                }}
              >
                <PlusIcon /> Add a commit
              </Button>
            </div>
            <div className="border-t p-3">
              <p className="mb-2 text-[11.5px] text-muted-foreground">
                {leftover > 0 ? `${plural(leftover, "change")} not assigned; they stay uncommitted.` : "Every change is assigned."} Your files are not touched; Undo removes the commits again.
              </p>
              {problem && <p className="mb-2 text-[12px] text-conflict">{problem}</p>}
              <Button className="w-full" disabled={!!problem || busy} onClick={apply}>
                {busy ? <Spinner /> : null}
                Create {plural(ready.length, "commit")}
              </Button>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}

function swap<T>(a: T[], i: number, j: number): T[] {
  const c = [...a];
  [c[i], c[j]] = [c[j], c[i]];
  return c;
}
