import { useEffect, useMemo, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { GripVerticalIcon, XIcon } from "lucide-react";
import { cn } from "cn";
import { Button } from "@/components/ui/button";
import { Spinner } from "@/components/ui/spinner";
import { api } from "@/lib/api";
import { run } from "@/lib/actions";
import { useRefs } from "@/lib/queries";
import { useStore } from "@/lib/store";
import { relTime, short } from "@/lib/format";
import type { Commit, RebaseAction } from "@/lib/types";

interface Item {
  sha: string;
  commit: Commit;
  original: string;
  action: RebaseAction;
  message: string;
}

const ACTIONS: { a: RebaseAction; label: string; hint: string }[] = [
  { a: "pick", label: "Keep", hint: "Keep the commit as it is" },
  { a: "reword", label: "Reword", hint: "Keep the changes, change the message" },
  { a: "squash", label: "Squash", hint: "Fold into the commit above and combine the messages" },
  { a: "fixup", label: "Fixup", hint: "Fold into the commit above and drop this message" },
  { a: "edit", label: "Stop", hint: "Stop after this commit so you can change it" },
  { a: "drop", label: "Drop", hint: "Remove the commit" },
];

const ACTION_TONE: Record<RebaseAction, string> = {
  pick: "text-foreground",
  reword: "text-mod",
  squash: "text-move",
  fixup: "text-move",
  edit: "text-conflict",
  drop: "text-del line-through",
};

/** The commits the rebase will produce, top = oldest. */
function preview(items: Item[]): { message: string; from: string[]; stops: boolean }[] {
  const out: { message: string; from: string[]; stops: boolean }[] = [];
  for (const it of items) {
    if (it.action === "drop") continue;
    if ((it.action === "squash" || it.action === "fixup") && out.length) {
      const last = out[out.length - 1];
      last.from.push(it.sha);
      continue;
    }
    out.push({ message: it.action === "reword" ? it.message : it.message, from: [it.sha], stops: it.action === "edit" });
  }
  return out;
}

export function RebaseView({ repo, base }: { repo: string; base: string | null }) {
  const setCenter = useStore((s) => s.setCenter);
  const refs = useRefs(repo);
  const plan = useQuery({ queryKey: ["rebasePlan", repo, base], queryFn: () => api.rebasePlan(repo, base), staleTime: 0, gcTime: 0 });
  const [items, setItems] = useState<Item[]>([]);
  const [drag, setDrag] = useState<number | null>(null);
  const [busy, setBusy] = useState(false);
  const branch = refs.data?.head.branch ?? "HEAD";

  useEffect(() => {
    if (plan.data) setItems(plan.data.commits.map((c) => ({ sha: c.commit.sha, commit: c.commit, original: c.message, action: "pick", message: c.message })));
  }, [plan.data]);

  const setAction = (i: number, a: RebaseAction) => {
    const next = [...items];
    next[i] = { ...next[i], action: a };
    // A squash group's message starts as the combined messages of its members.
    if (a === "squash") {
      let head = i - 1;
      while (head >= 0 && ["squash", "fixup", "drop"].includes(next[head].action)) head--;
      if (head >= 0) {
        const members = [next[head], ...next.slice(head + 1, i + 1).filter((m) => m.action === "squash")];
        next[head] = { ...next[head], message: members.map((m) => m.original).join("\n\n") };
      }
    }
    setItems(next);
  };
  const move = (from: number, to: number) => {
    if (to < 0 || to >= items.length || from === to) return;
    const next = [...items];
    const [it] = next.splice(from, 1);
    next.splice(to, 0, it);
    setItems(next);
  };

  const firstKept = items.find((i) => i.action !== "drop");
  const invalid = firstKept && (firstKept.action === "squash" || firstKept.action === "fixup") ? "The first remaining commit cannot be squashed into nothing." : null;
  const result = useMemo(() => preview(items), [items]);
  const changed = items.some((it, idx) => it.action !== "pick" || it.sha !== plan.data?.commits[idx]?.commit.sha || it.message !== it.original);
  const groupHeads = useMemo(() => {
    const heads = new Set<number>();
    items.forEach((it, i) => {
      if (it.action === "squash") {
        let h = i - 1;
        while (h >= 0 && ["squash", "fixup", "drop"].includes(items[h].action)) h--;
        if (h >= 0) heads.add(h);
      }
    });
    return heads;
  }, [items]);

  const start = async () => {
    setBusy(true);
    const steps = items.map((it, i) => ({
      action: it.action,
      sha: it.sha,
      message: it.action === "reword" || groupHeads.has(i) ? it.message : null,
    }));
    const r = await run(repo, "Interactive rebase", () => api.rebaseRun(repo, base, steps), { success: (o) => (o as { message: string }).message });
    setBusy(false);
    if (r !== undefined) setCenter(repo, { kind: "graph" });
  };

  return (
    <div className="flex h-full min-h-0 flex-col">
      <div className="flex h-10 shrink-0 items-center gap-3 border-b px-3">
        <span className="font-semibold">Rewrite {branch}</span>
        <span className="text-muted-foreground">
          {plan.data ? `${items.length} commits after ${base ? short(base) : "the root"}, oldest first` : ""}
        </span>
        <button className="ml-auto rounded p-1 text-muted-foreground hover:text-foreground" title="Close (Esc)" onClick={() => setCenter(repo, { kind: "graph" })}>
          <XIcon className="size-4" />
        </button>
      </div>
      {plan.isError ? (
        <div className="p-6 text-del">{String((plan.error as { message?: string })?.message ?? plan.error)}</div>
      ) : !plan.data ? (
        <div className="flex flex-1 items-center justify-center text-muted-foreground">
          <Spinner className="mr-2" /> Reading commits…
        </div>
      ) : items.length === 0 ? (
        <div className="flex flex-1 items-center justify-center text-muted-foreground">There are no commits after that point on {branch}.</div>
      ) : (
        <div className="grid min-h-0 flex-1 grid-cols-[minmax(0,1fr)_22rem]">
          <div className="min-h-0 overflow-auto">
            {items.map((it, i) => {
              const isHead = groupHeads.has(i);
              return (
                <div
                  key={it.sha}
                  draggable
                  onDragStart={() => setDrag(i)}
                  onDragOver={(e) => e.preventDefault()}
                  onDrop={() => {
                    if (drag !== null) move(drag, i);
                    setDrag(null);
                  }}
                  onKeyDown={(e) => {
                    if (e.altKey && e.key === "ArrowUp") move(i, i - 1);
                    if (e.altKey && e.key === "ArrowDown") move(i, i + 1);
                  }}
                  tabIndex={0}
                  className={cn("border-b outline-none focus:bg-row-hover", drag === i && "opacity-50", (it.action === "squash" || it.action === "fixup") && "pl-6")}
                >
                  <div className="flex items-center gap-2 px-2 py-1.5">
                    <GripVerticalIcon className="size-4 shrink-0 cursor-grab text-muted-foreground" />
                    <span className="w-16 shrink-0 font-mono text-[11px] text-muted-foreground">{short(it.sha)}</span>
                    <span className={cn("min-w-0 flex-1 truncate", ACTION_TONE[it.action])}>{it.commit.subject}</span>
                    <span className="shrink-0 text-[11px] text-muted-foreground">
                      {it.commit.authorName}, {relTime(it.commit.authorTime)}
                    </span>
                    <div className="flex shrink-0 rounded-md border">
                      {ACTIONS.map((a) => (
                        <button
                          key={a.a}
                          title={a.hint}
                          className={cn("px-2 py-0.5 text-[11.5px] first:rounded-l-md last:rounded-r-md", it.action === a.a ? "bg-row-selected text-brand" : "text-muted-foreground hover:text-foreground")}
                          onClick={() => setAction(i, a.a)}
                        >
                          {a.label}
                        </button>
                      ))}
                    </div>
                  </div>
                  {(it.action === "reword" || isHead) && (
                    <div className="px-10 pb-2">
                      <textarea
                        className="h-20 w-full resize-y rounded-md border bg-app px-2 py-1.5 font-mono text-[12px] outline-none focus:border-brand/50"
                        value={it.message}
                        onChange={(e) => {
                          const next = [...items];
                          next[i] = { ...next[i], message: e.target.value };
                          setItems(next);
                        }}
                      />
                      <p className="text-[11px] text-muted-foreground">{isHead ? "Message for the combined commit." : "New message."}</p>
                    </div>
                  )}
                </div>
              );
            })}
            <p className="px-3 py-2 text-[11.5px] text-muted-foreground">Drag rows or use Alt+↑/↓ to reorder. Commits apply from top to bottom.</p>
          </div>
          <div className="flex min-h-0 flex-col border-l bg-panel">
            <div className="border-b px-3 py-2 font-semibold">Result</div>
            <ol className="min-h-0 flex-1 overflow-auto px-3 py-2">
              {result.map((r, i) => (
                <li key={i} className="flex gap-2 py-1">
                  <span className="mt-1.5 size-2 shrink-0 rounded-full bg-brand/80" />
                  <div className="min-w-0">
                    <div className="truncate">{r.message.split("\n")[0] || "(empty message)"}</div>
                    <div className="text-[11px] text-muted-foreground">
                      {r.from.length > 1 ? `${r.from.length} commits combined` : short(r.from[0])}
                      {r.stops && ", stops for editing"}
                    </div>
                  </div>
                </li>
              ))}
            </ol>
            <div className="border-t p-3">
              {invalid && <p className="mb-2 text-[12px] text-del">{invalid}</p>}
              <p className="mb-2 text-[11.5px] text-muted-foreground">If a commit conflicts, the rebase pauses; resolve and continue from the banner. Undo restores the branch.</p>
              <Button className="w-full" disabled={busy || !!invalid || !changed} onClick={start}>
                {busy ? <Spinner /> : null}
                {changed ? "Start rebase" : "Nothing changed yet"}
              </Button>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}
