import { useMemo, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { ChevronRightIcon, RefreshCwIcon, ShieldAlertIcon, ShieldCheckIcon, XIcon } from "lucide-react";
import { cn } from "cn";
import { Button } from "@/components/ui/button";
import { Spinner } from "@/components/ui/spinner";
import { api } from "@/lib/api";
import { useRefs } from "@/lib/queries";
import { useSlow } from "@/lib/hooks";
import { useStore } from "@/lib/store";
import { mergeInto, rebaseOnto } from "@/lib/repo-actions";
import { useRepoSettings } from "@/lib/settings";
import { plural, relTime } from "@/lib/format";
import type { Prediction } from "@/lib/types";

/** Background check after each fetch: committed work only, so it never hashes your working tree. */
export function PredictBadge({ repo }: { repo: string }) {
  const settings = useStore((s) => s.settings);
  const setCenter = useStore((s) => s.setCenter);
  const refs = useRefs(repo);
  const here = useRepoSettings(repo).predict.enabled;
  const enabled = !!settings?.predictEnabled && here && !!refs.data?.head.sha;
  // Keyed on the branch tips themselves: a refresh that finds the same refs must not test-merge again.
  const tips = useMemo(() => (refs.data?.refs ?? []).filter((r) => r.kind !== "tag").map((r) => `${r.name}:${r.commit}`).join("|"), [refs.data]);
  const q = useQuery({
    queryKey: ["predict", repo, "auto", refs.data?.head.sha, tips],
    queryFn: () => api.predict(repo, { includeWip: false, recentDays: settings?.predictRecentDays ?? 21 }),
    enabled,
    staleTime: Infinity,
  });
  const slow = useSlow(q.isFetching);
  if (!enabled) return null;
  const bad = (q.data?.predictions ?? []).filter((p) => p.conflicts.length > 0);
  return (
    <button
      className={cn("flex h-9 items-center gap-1.5 rounded-md px-2 text-[12px] whitespace-nowrap hover:bg-row-hover", bad.length ? "text-conflict" : "text-muted-foreground")}
      title={`${bad.length ? `Your commits would conflict with ${bad.map((b) => b.target).join(", ")}` : "Your commits merge cleanly with the target and recently active branches"}. Uncommitted changes are checked in Conflict watch.`}
      onClick={() => setCenter(repo, { kind: "predict" })}
    >
      {slow ? <Spinner className="size-4" /> : bad.length ? <ShieldAlertIcon className="size-4" /> : <ShieldCheckIcon className="size-4" />}
      {!q.data ? "Checking for conflicts" : bad.length ? `${plural(bad.length, "branch", "branches")} would conflict` : "Commits merge cleanly"}
    </button>
  );
}

function Result({ p, repo, headBranch }: { p: Prediction; repo: string; headBranch: string | null }) {
  const [open, setOpen] = useState(p.conflicts.length > 0);
  const jumpTo = useStore((s) => s.jumpTo);
  const refs = useRefs(repo);
  const target = refs.data?.refs.find((r) => r.short === p.target);
  const tone = p.error ? "text-del" : p.conflicts.length ? "text-conflict" : p.overlaps.length ? "text-mod" : "text-add";
  const verdict = p.error
    ? p.error
    : p.upToDate
      ? "Already part of your branch"
      : p.conflicts.length
        ? `Conflicts in ${plural(p.conflicts.length, "file")}`
        : p.overlaps.length
          ? `No conflicts; ${plural(p.overlaps.length, "file")} changed on both sides`
          : "Merges cleanly";
  return (
    <div className="border-b">
      <button className="flex w-full items-center gap-3 px-3 py-2 text-left hover:bg-row-hover" onClick={() => setOpen(!open)}>
        <ChevronRightIcon className={cn("size-3.5 shrink-0 text-muted-foreground transition-transform", open && "rotate-90")} />
        <div className="min-w-0 flex-1">
          <div className="flex items-center gap-2">
            <span className="font-semibold">{p.target}</span>
            <span className="text-[11px] text-muted-foreground">{p.reason}</span>
          </div>
          <div className="text-[11.5px] text-muted-foreground">
            last change by {p.author || "?"}, {relTime(p.lastCommitTime)} ago
          </div>
        </div>
        <span className={cn("shrink-0", tone)}>{verdict}</span>
      </button>
      {open && (p.conflicts.length > 0 || p.overlaps.length > 0) && (
        <div className="px-10 pb-3">
          {p.conflicts.length > 0 && (
            <>
              <div className="mb-1 text-[11.5px] text-conflict">Would conflict</div>
              <ul className="mb-2 font-mono text-[11.5px]">
                {p.conflicts.map((f) => (
                  <li key={f}>{f}</li>
                ))}
              </ul>
            </>
          )}
          {p.overlaps.length > 0 && (
            <>
              <div className="mb-1 text-[11.5px] text-mod">Changed on both sides, merges cleanly</div>
              <ul className="mb-2 font-mono text-[11.5px] text-muted-foreground">
                {p.overlaps.slice(0, 50).map((f) => (
                  <li key={f}>{f}</li>
                ))}
                {p.overlaps.length > 50 && <li>…and {p.overlaps.length - 50} more</li>}
              </ul>
            </>
          )}
          <div className="flex gap-2">
            {target && (
              <Button size="xs" variant="outline" onClick={() => jumpTo(repo, target.commit, "commit")}>
                Show in graph
              </Button>
            )}
            {headBranch && !p.upToDate && (
              <>
                <Button size="xs" variant="outline" onClick={() => mergeInto(repo, p.target, headBranch)}>
                  Merge it now
                </Button>
                <Button size="xs" variant="outline" onClick={() => rebaseOnto(repo, p.target, headBranch)}>
                  Rebase onto it now
                </Button>
              </>
            )}
          </div>
        </div>
      )}
    </div>
  );
}

export function PredictView({ repo }: { repo: string }) {
  const settings = useStore((s) => s.settings);
  const setCenter = useStore((s) => s.setCenter);
  const refs = useRefs(repo);
  const [includeWip, setIncludeWip] = useState(true);
  const q = useQuery({
    queryKey: ["predict", repo, "full", includeWip],
    queryFn: () => api.predict(repo, { includeWip, recentDays: settings?.predictRecentDays ?? 21, maxTargets: 40 }),
    staleTime: 0,
  });
  const list = q.data?.predictions ?? [];
  const sorted = [...list].sort((a, b) => b.conflicts.length - a.conflicts.length || b.overlaps.length - a.overlaps.length);

  return (
    <div className="flex h-full min-h-0 flex-col">
      <div className="flex h-10 shrink-0 items-center gap-3 border-b px-3">
        <span className="font-semibold">Conflict watch</span>
        <span className="text-muted-foreground">Test-merges your branch with its target and recently active remote branches. Nothing in your repository changes.</span>
        <div className="ml-auto flex items-center gap-2">
          <label className="flex items-center gap-1.5 text-[12px]">
            <input type="checkbox" checked={includeWip} onChange={(e) => setIncludeWip(e.target.checked)} /> Include uncommitted changes
          </label>
          <Button size="xs" variant="ghost" onClick={() => q.refetch()}>
            <RefreshCwIcon /> Check again
          </Button>
          <button className="rounded p-1 text-muted-foreground hover:text-foreground" title="Close (Esc)" onClick={() => setCenter(repo, { kind: "graph" })}>
            <XIcon className="size-4" />
          </button>
        </div>
      </div>
      {q.isError ? (
        <div className="p-6 text-del">{String((q.error as { message?: string })?.message ?? q.error)}</div>
      ) : q.isLoading ? (
        <div className="flex flex-1 items-center justify-center text-muted-foreground">
          <Spinner className="mr-2" /> Test-merging…
        </div>
      ) : sorted.length === 0 ? (
        <div className="flex flex-1 items-center justify-center text-muted-foreground">No other branches to compare with. Fetch first if your teammates pushed recently.</div>
      ) : (
        <div className="min-h-0 flex-1 overflow-auto">
          {sorted.map((p) => (
            <Result key={p.target} p={p} repo={repo} headBranch={refs.data?.head.branch ?? null} />
          ))}
        </div>
      )}
    </div>
  );
}
