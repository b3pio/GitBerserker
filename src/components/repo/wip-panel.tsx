import { useEffect, useMemo, useRef, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { writeText } from "@tauri-apps/plugin-clipboard-manager";
import { toast } from "sonner";
import { CheckIcon, ListTreeIcon, MinusIcon, PlusIcon, ScanSearchIcon, SparklesIcon, Trash2Icon, TriangleAlertIcon } from "lucide-react";
import { cn } from "cn";
import { Button } from "@/components/ui/button";
import { ContextMenuItem, ContextMenuSeparator } from "@/components/ui/context-menu";
import {
  DropdownMenu,
  DropdownMenuCheckboxItem,
  DropdownMenuContent,
  DropdownMenuGroup,
  DropdownMenuLabel,
  DropdownMenuRadioGroup,
  DropdownMenuRadioItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { Spinner } from "@/components/ui/spinner";
import { useIdentity, useRefs, useStatus } from "@/lib/queries";
import { useStore, useUi } from "@/lib/store";
import { api } from "@/lib/api";
import { confirmAction, run } from "@/lib/actions";
import { discardAll, openDiffTool, openInEditor, push, revealPath } from "@/lib/repo-actions";
import { plural } from "@/lib/format";
import { orderedPaths, useFileListPrefs } from "@/lib/file-order";
import { showAnswer, useAgent } from "@/lib/agent";
import { setSetting, useRepoSettings } from "@/lib/settings";
import { FileList, type FileItem } from "./file-list";

const drafts = new Map<string, { summary: string; body: string; amend: boolean }>();

function useSelection(paths: string[]) {
  const [sel, setSel] = useState<Set<string>>(new Set());
  const [anchor, setAnchor] = useState<string | null>(null);
  useEffect(() => {
    setSel((s) => new Set([...s].filter((p) => paths.includes(p))));
  }, [paths.join("\0")]);
  const onSelect = (path: string, e: React.MouseEvent) => {
    if (e.shiftKey && anchor) {
      const a = paths.indexOf(anchor);
      const b = paths.indexOf(path);
      const [lo, hi] = a < b ? [a, b] : [b, a];
      setSel(new Set(paths.slice(lo, hi + 1)));
    } else if (e.ctrlKey || e.metaKey) {
      const n = new Set(sel);
      if (n.has(path)) n.delete(path);
      else n.add(path);
      setSel(n);
      setAnchor(path);
    } else {
      setSel(new Set([path]));
      setAnchor(path);
    }
  };
  return { sel, onSelect, clear: () => setSel(new Set()) };
}

/** Paths or tree, the order, and whether ignored files show; saved in the profile. */
function ListViewMenu() {
  const { sort, view, showIgnored } = useFileListPrefs();
  return (
    <DropdownMenu>
      <DropdownMenuTrigger render={<button className="rounded p-1 text-muted-foreground hover:bg-row-hover hover:text-foreground" title="File list view" aria-label="File list view" />}>
        <ListTreeIcon className="size-3.5" />
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end" className="min-w-52">
        <DropdownMenuGroup>
          <DropdownMenuLabel>Show files as</DropdownMenuLabel>
          <DropdownMenuRadioGroup value={view} onValueChange={(v) => setSetting("profile", "fileList.view", v)}>
            <DropdownMenuRadioItem value="path">Paths</DropdownMenuRadioItem>
            <DropdownMenuRadioItem value="tree">Folder tree</DropdownMenuRadioItem>
          </DropdownMenuRadioGroup>
        </DropdownMenuGroup>
        <DropdownMenuSeparator />
        <DropdownMenuGroup>
          <DropdownMenuLabel>Sort by</DropdownMenuLabel>
          <DropdownMenuRadioGroup value={sort} onValueChange={(v) => setSetting("profile", "fileList.sort", v)}>
            <DropdownMenuRadioItem value="path">Path</DropdownMenuRadioItem>
            <DropdownMenuRadioItem value="name">File name</DropdownMenuRadioItem>
            <DropdownMenuRadioItem value="status">Kind of change</DropdownMenuRadioItem>
          </DropdownMenuRadioGroup>
        </DropdownMenuGroup>
        <DropdownMenuSeparator />
        <DropdownMenuCheckboxItem checked={showIgnored} onCheckedChange={(v) => setSetting("profile", "fileList.showIgnored", v)}>
          Show ignored files
        </DropdownMenuCheckboxItem>
      </DropdownMenuContent>
    </DropdownMenu>
  );
}

function SectionHeader({ title, count, children }: { title: string; count: number; children?: React.ReactNode }) {
  return (
    <div className="flex h-8 shrink-0 items-center gap-2 border-b px-3">
      <span className="font-semibold">{title}</span>
      <span className="text-muted-foreground tabular">{count}</span>
      <div className="ml-auto flex items-center gap-1">{children}</div>
    </div>
  );
}

export function WipPanel({ repo }: { repo: string }) {
  const status = useStatus(repo);
  const identity = useIdentity(repo);
  const ui = useUi(repo);
  const setCenter = useStore((s) => s.setCenter);
  const draft = drafts.get(repo) ?? { summary: "", body: "", amend: false };
  const [summary, setSummary] = useState(draft.summary);
  const [body, setBody] = useState(draft.body);
  const [amend, setAmend] = useState(draft.amend);
  const repoPrefs = useRepoSettings(repo);
  const defaults = repoPrefs.commit;
  const spellcheck = useStore((s) => s.settings?.ui.spellcheck ?? true);
  const [noVerify, setNoVerify] = useState(defaults.skipHooks);
  const [pushAfter, setPushAfter] = useState(defaults.pushAfter);
  useEffect(() => setNoVerify(defaults.skipHooks), [defaults.skipHooks]);
  useEffect(() => setPushAfter(defaults.pushAfter), [defaults.pushAfter]);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    drafts.set(repo, { summary, body, amend });
  }, [repo, summary, body, amend]);

  // Offer git's prepared message once per merge/pick/revert, as soon as the fields are empty.
  const refs = useRefs(repo);
  const state = refs.data?.state;
  const stateKey = state && state.kind !== "clean" ? `${state.kind}:${"head" in state ? (state.head ?? "") : ""}` : null;
  const prefilledFor = useRef<string | null>(null);
  const empty = !summary.trim() && !body.trim();
  useEffect(() => {
    if (!stateKey || !empty || prefilledFor.current === stateKey) return;
    prefilledFor.current = stateKey;
    api.pendingMessage(repo).then((m) => {
      if (!m) return;
      const [first, ...rest] = m.split("\n");
      setSummary((s) => s || first);
      setBody((b) => b || rest.join("\n").trim());
    });
  }, [stateKey, empty]);

  // The commit template fills an empty message when the panel opens and after each commit, never after
  // the user cleared the fields themselves.
  const template = useQuery({ queryKey: ["commit", repo, "template"], queryFn: () => api.commitTemplateGet(repo), enabled: repoPrefs.template.apply, staleTime: 30_000 });
  const wantTemplate = useRef(true);
  useEffect(() => {
    const t = template.data;
    if (!wantTemplate.current || !repoPrefs.template.apply || !t || stateKey || !empty || amend) return;
    wantTemplate.current = false;
    const [first, ...rest] = t.split("\n");
    setSummary(first);
    setBody(rest.join("\n").replace(/^\n/, "").replace(/\n+$/, ""));
  }, [template.data, repoPrefs.template.apply, stateKey, empty, amend]);

  const st = status.data;
  const unstaged: FileItem[] = useMemo(
    () => [...(st?.unstaged ?? []).map((f) => ({ path: f.path, status: f.status })), ...(st?.untracked ?? []).map((f) => ({ path: f.path, status: "?" }))],
    [st],
  );
  const staged: FileItem[] = useMemo(() => (st?.staged ?? []).map((f) => ({ path: f.path, oldPath: f.origPath, status: f.status })), [st]);
  const conflicts = st?.conflicted ?? [];
  const { sort, view, showIgnored } = useFileListPrefs();
  const unSel = useSelection(useMemo(() => orderedPaths(unstaged, sort, view), [unstaged, sort, view]));
  const stSel = useSelection(useMemo(() => orderedPaths(staged, sort, view), [staged, sort, view]));
  const ignoredQ = useQuery({ queryKey: ["status", repo, "ignored"], queryFn: () => api.ignoredFiles(repo), enabled: showIgnored });
  const ignored: FileItem[] = useMemo(() => (showIgnored ? (ignoredQ.data ?? []).map((path) => ({ path, status: "!" })) : []), [showIgnored, ignoredQ.data]);
  const activePath = ui.center.kind === "diff" && ui.center.source.kind === "wip" ? ui.center.source.path : ui.center.kind === "conflict" ? ui.center.path : null;

  const untrackedSet = useMemo(() => new Set((st?.untracked ?? []).map((f) => f.path)), [st]);
  const targetsFor = (sel: Set<string>, f: FileItem) => (sel.has(f.path) && sel.size > 1 ? [...sel] : [f.path]);

  const stage = (paths: string[]) => run(repo, "Stage", () => api.stagePaths(repo, paths), { parts: ["status", "diff", "graph"] });
  const unstage = (paths: string[]) => {
    const withOrig = paths.flatMap((p) => {
      const f = staged.find((s) => s.path === p);
      return f?.oldPath ? [p, f.oldPath] : [p];
    });
    return run(repo, "Unstage", () => api.unstagePaths(repo, withOrig), { parts: ["status", "diff", "graph"] });
  };
  const discard = async (paths: string[]) => {
    const tracked = paths.filter((p) => !untrackedSet.has(p));
    const untracked = paths.filter((p) => untrackedSet.has(p));
    const c = await confirmAction({
      title: paths.length === 1 ? `Discard changes in ${paths[0]}?` : `Discard changes in ${paths.length} files?`,
      body: untracked.length ? `${plural(untracked.length, "new file")} will be deleted. Undo can bring everything back.` : "Undo can bring them back.",
      confirm: "Discard",
      destructive: true,
    });
    if (!c.ok) return;
    await run(repo, "Discard", () => api.discard(repo, tracked, untracked), { success: `Discarded ${plural(paths.length, "file")}` });
  };

  const openDiff = (f: FileItem, isStaged: boolean) =>
    setCenter(repo, { kind: "diff", source: { kind: "wip", path: f.path, oldPath: f.oldPath ?? null, staged: isStaged, untracked: f.status === "?" } });

  const fileMenu = (f: FileItem, isStaged: boolean, sel: Set<string>) => (
    <>
      {isStaged ? (
        <ContextMenuItem onClick={() => unstage(targetsFor(sel, f))}>Unstage</ContextMenuItem>
      ) : (
        <>
          <ContextMenuItem onClick={() => stage(targetsFor(sel, f))}>Stage</ContextMenuItem>
          <ContextMenuItem variant="destructive" onClick={() => discard(targetsFor(sel, f))}>
            Discard changes
          </ContextMenuItem>
        </>
      )}
      <ContextMenuItem onClick={() => run(repo, "Stash", () => api.stashPush(repo, { paths: targetsFor(sel, f), includeUntracked: true, message: `Stash of ${f.path}` }), { success: "Stashed" })}>
        Stash this file
      </ContextMenuItem>
      <ContextMenuSeparator />
      {f.status !== "D" && <ContextMenuItem onClick={() => setCenter(repo, { kind: "edit", path: f.path })}>Edit here</ContextMenuItem>}
      <ContextMenuItem onClick={() => openInEditor(repo, f.path)}>Open in editor</ContextMenuItem>
      <ContextMenuItem onClick={() => openDiffTool(repo, { kind: "wip", path: f.path, oldPath: f.oldPath ?? null, staged: isStaged, untracked: f.status === "?" })}>Open in diff tool</ContextMenuItem>
      <ContextMenuItem onClick={() => revealPath(repo, f.path)}>Show in folder</ContextMenuItem>
      {f.status !== "?" && <ContextMenuItem onClick={() => setCenter(repo, { kind: "history", path: f.path })}>File history</ContextMenuItem>}
      {f.status !== "?" && f.status !== "A" && <ContextMenuItem onClick={() => setCenter(repo, { kind: "blame", path: f.path, rev: null })}>Blame</ContextMenuItem>}
      <ContextMenuItem
        onClick={async () => {
          await writeText(f.path);
          toast.success("Copied path");
        }}
      >
        Copy path
      </ContextMenuItem>
    </>
  );

  const ignoredMenu = (f: FileItem) => {
    const folder = f.path.endsWith("/");
    return (
      <>
        <ContextMenuItem
          onClick={async () => {
            if (folder) {
              const c = await confirmAction({ title: `Stage everything in ${f.path}?`, body: "Its files are ignored by .gitignore; they are added anyway.", confirm: "Stage anyway" });
              if (!c.ok) return;
            }
            await run(repo, "Stage", () => api.stageIgnored(repo, [f.path]), { success: `Staged ${f.path} although it is ignored` });
          }}
        >
          Stage anyway
        </ContextMenuItem>
        <ContextMenuSeparator />
        {!folder && <ContextMenuItem onClick={() => openInEditor(repo, f.path)}>Open in editor</ContextMenuItem>}
        <ContextMenuItem onClick={() => revealPath(repo, f.path)}>Show in folder</ContextMenuItem>
        <ContextMenuItem
          onClick={async () => {
            await writeText(f.path);
            toast.success("Copied path");
          }}
        >
          Copy path
        </ContextMenuItem>
      </>
    );
  };

  const agent = useAgent(repo);
  const proposal = useStore((s) => s.proposals[repo]);
  const setProposal = useStore((s) => s.setProposal);
  const applyProposal = () => {
    if (!proposal) return;
    const [first, ...rest] = proposal.split("\n");
    setSummary(first.trim());
    setBody(rest.join("\n").replace(/^\n+/, "").trimEnd());
    setProposal(repo, null);
  };
  const writeWithAgent = async () => {
    if (summary.trim() || body.trim()) {
      const c = await confirmAction({ title: "Replace your message?", body: "The agent's message takes the place of what is in the boxes now.", confirm: "Replace" });
      if (!c.ok) return;
    }
    const text = await agent.ask({ kind: "commitMessage" });
    if (!text) return;
    const [first, ...rest] = text.split("\n");
    setSummary(first.trim());
    setBody(rest.join("\n").replace(/^\n+/, "").trimEnd());
  };
  const reviewWithAgent = async () => {
    const text = await agent.ask({ kind: "review" });
    if (text) showAnswer("Review of your changes", text);
  };

  const toggleAmend = async (on: boolean) => {
    setAmend(on);
    if (on && !summary.trim() && !body.trim()) {
      const msg = await api.headMessage(repo).catch(() => "");
      const [first, ...rest] = msg.split("\n");
      setSummary(first ?? "");
      setBody(rest.join("\n").replace(/^\n+/, ""));
    }
  };

  const hasStaged = staged.length > 0;
  const hasAny = hasStaged || unstaged.length > 0;
  const canCommit = !!summary.trim() && !busy && conflicts.length === 0 && (hasStaged || amend || hasAny);
  const label = amend ? (hasStaged ? `Amend with ${plural(staged.length, "file")}` : "Amend message") : hasStaged ? `Commit ${plural(staged.length, "file")}` : hasAny ? "Stage all and commit" : "Nothing to commit";

  const commit = async () => {
    if (!canCommit) return;
    setBusy(true);
    try {
      if (!hasStaged && !amend) {
        const ok = await run(repo, "Stage all", () => api.stageAll(repo), { quiet: true });
        if (ok === undefined) return;
      }
      const message = body.trim() ? `${summary.trim()}\n\n${body.trim()}\n` : `${summary.trim()}\n`;
      const sha = await run(repo, amend ? "Amend" : "Commit", () => api.commit(repo, { message, amend, noVerify, stripComments: repoPrefs.template.stripComments }), {
        success: amend ? "Amended the last commit" : `Committed “${summary.trim()}”`,
      });
      if (sha !== undefined) {
        wantTemplate.current = true;
        setSummary("");
        setBody("");
        setAmend(false);
        if (pushAfter && !amend) await push(repo);
      }
    } finally {
      setBusy(false);
    }
  };

  if (!st) {
    return (
      <div className="flex flex-1 items-center justify-center text-muted-foreground">
        <Spinner className="mr-2" /> Reading changes…
      </div>
    );
  }

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="flex h-10 shrink-0 items-center gap-2 border-b px-3">
        <span className="text-[13.5px] font-semibold">Work in progress</span>
        <span className="text-muted-foreground">{plural(new Set([...unstaged, ...staged].map((f) => f.path)).size + conflicts.length, "file")}</span>
        <div className="ml-auto flex items-center gap-1">
          {hasAny && (
            <button className="flex items-center gap-1 rounded px-1.5 py-0.5 text-[11.5px] text-muted-foreground hover:bg-row-hover hover:text-del" onClick={() => discardAll(repo)}>
              <Trash2Icon className="size-3" /> Discard all
            </button>
          )}
          <ListViewMenu />
        </div>
      </div>
      <div className="flex min-h-0 flex-1 flex-col overflow-hidden">
        {conflicts.length > 0 && (
          <div className="flex shrink-0 flex-col border-b">
            <SectionHeader title="Conflicts" count={conflicts.length} />
            {conflicts.map((c) => (
              <button
                key={c.path}
                className={cn("flex h-6 items-center gap-2 px-3 text-left hover:bg-row-hover", activePath === c.path && "bg-row-selected")}
                onClick={() => setCenter(repo, { kind: "conflict", path: c.path, code: c.code })}
                title={c.description}
              >
                <TriangleAlertIcon className="size-3.5 shrink-0 text-conflict" />
                <span className="truncate">{c.path}</span>
                <span className="ml-auto shrink-0 text-[11px] text-muted-foreground">{c.description}</span>
              </button>
            ))}
          </div>
        )}
        <div className="flex min-h-0 flex-[3] flex-col">
          <SectionHeader title="Unstaged" count={unstaged.length}>
            {unSel.sel.size > 1 && (
              <Button size="xs" variant="ghost" onClick={() => stage([...unSel.sel])}>
                Stage {unSel.sel.size}
              </Button>
            )}
            <Button size="xs" variant="ghost" disabled={unstaged.length === 0} onClick={() => run(repo, "Stage all", () => api.stageAll(repo), { parts: ["status", "diff", "graph"] })}>
              Stage all
            </Button>
          </SectionHeader>
          <div className="min-h-0 flex-1 overflow-auto">
            {unstaged.length === 0 ? (
              <p className="px-3 py-2 text-muted-foreground">Nothing unstaged.</p>
            ) : (
              <FileList
                files={unstaged}
                activePath={activePath}
                selected={unSel.sel}
                onSelect={unSel.onSelect}
                onOpen={(f) => openDiff(f, false)}
                actions={(f) => (
                  <>
                    <button className="rounded p-0.5 hover:bg-row-hover hover:text-add" title="Stage" onClick={(e) => (e.stopPropagation(), stage(targetsFor(unSel.sel, f)))}>
                      <PlusIcon className="size-3.5" />
                    </button>
                    <button className="rounded p-0.5 hover:bg-row-hover hover:text-del" title="Discard" onClick={(e) => (e.stopPropagation(), discard(targetsFor(unSel.sel, f)))}>
                      <Trash2Icon className="size-3.5" />
                    </button>
                  </>
                )}
                menu={(f) => fileMenu(f, false, unSel.sel)}
              />
            )}
          </div>
        </div>
        <div className="flex min-h-0 flex-[2] flex-col border-t">
          <SectionHeader title="Staged" count={staged.length}>
            {stSel.sel.size > 1 && (
              <Button size="xs" variant="ghost" onClick={() => unstage([...stSel.sel])}>
                Unstage {stSel.sel.size}
              </Button>
            )}
            <Button size="xs" variant="ghost" disabled={staged.length === 0} onClick={() => run(repo, "Unstage all", () => api.unstageAll(repo), { parts: ["status", "diff", "graph"] })}>
              Unstage all
            </Button>
          </SectionHeader>
          <div className="min-h-0 flex-1 overflow-auto">
            {staged.length === 0 ? (
              <p className="px-3 py-2 text-muted-foreground">Stage files or lines to include them in the next commit.</p>
            ) : (
              <FileList
                files={staged}
                activePath={activePath}
                selected={stSel.sel}
                onSelect={stSel.onSelect}
                onOpen={(f) => openDiff(f, true)}
                actions={(f) => (
                  <button className="rounded p-0.5 hover:bg-row-hover hover:text-conflict" title="Unstage" onClick={(e) => (e.stopPropagation(), unstage(targetsFor(stSel.sel, f)))}>
                    <MinusIcon className="size-3.5" />
                  </button>
                )}
                menu={(f) => fileMenu(f, true, stSel.sel)}
              />
            )}
          </div>
        </div>
        {showIgnored && (
          <div className="flex max-h-[30%] min-h-0 shrink-0 flex-col border-t">
            <SectionHeader title="Ignored" count={ignored.length} />
            <div className="min-h-0 flex-1 overflow-auto">
              {ignored.length === 0 ? (
                <p className="px-3 py-2 text-muted-foreground">{ignoredQ.isLoading ? "Looking…" : "No ignored files."}</p>
              ) : (
                <FileList files={ignored} activePath={activePath} onOpen={(f) => !f.path.endsWith("/") && openDiff({ ...f, status: "?" }, false)} menu={ignoredMenu} />
              )}
            </div>
          </div>
        )}
      </div>
      <div className="shrink-0 border-t p-3">
        {proposal && (
          <div className="mb-2 rounded-md border border-brand/40 bg-brand/10 p-2 text-[12px]" data-proposal>
            <div className="font-medium">Proposed commit message</div>
            <div className="mt-0.5 line-clamp-3 whitespace-pre-wrap text-muted-foreground">{proposal}</div>
            <div className="mt-1.5 flex gap-1.5">
              <Button size="xs" onClick={applyProposal}>
                Use it
              </Button>
              <Button size="xs" variant="ghost" onClick={() => setProposal(repo, null)}>
                Dismiss
              </Button>
            </div>
          </div>
        )}
        <div className="mb-1.5 flex items-center justify-between text-[11.5px] text-muted-foreground">
          <span className="truncate">
            As {identity.data?.name || "?"} &lt;{identity.data?.email || "?"}&gt;
          </span>
          <span className={cn("tabular", summary.length > 72 ? "text-del" : summary.length > 50 ? "text-conflict" : "")}>{summary.length}</span>
        </div>
        <input
          className="h-8 w-full rounded-md border bg-app px-2 text-[13px] outline-none focus:border-brand/50"
          placeholder="Summary"
          spellCheck={spellcheck}
          value={summary}
          onChange={(e) => setSummary(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) commit();
          }}
        />
        <textarea
          className="mt-1.5 h-20 w-full resize-y rounded-md border bg-app px-2 py-1.5 text-[12.5px] outline-none focus:border-brand/50"
          placeholder="Description (why this change was made)"
          spellCheck={spellcheck}
          value={body}
          onChange={(e) => setBody(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) commit();
          }}
        />
        {agent.enabled && (
          <div className="mt-1 flex items-center gap-1">
            {agent.busy ? (
              <>
                <Spinner className="size-3.5" />
                <span className="text-[12px] text-muted-foreground">The agent is working…</span>
                <Button size="xs" variant="ghost" className="ml-auto" onClick={agent.stop}>
                  Stop
                </Button>
              </>
            ) : (
              <>
                <Button size="xs" variant="ghost" disabled={!hasAny} onClick={writeWithAgent} title="Your agent writes the message from your changes">
                  <SparklesIcon /> Write with agent
                </Button>
                <Button size="xs" variant="ghost" disabled={!hasAny} onClick={reviewWithAgent} title="Your agent looks for problems in your changes before you commit">
                  <ScanSearchIcon /> Review with agent
                </Button>
              </>
            )}
          </div>
        )}
        <div className="mt-2 flex items-center gap-3 text-[12px]">
          <label className="flex items-center gap-1.5">
            <input type="checkbox" checked={amend} onChange={(e) => toggleAmend(e.target.checked)} />
            Amend last commit
          </label>
          <label className="flex items-center gap-1.5 text-muted-foreground" title="Runs git commit --no-verify">
            <input type="checkbox" checked={noVerify} onChange={(e) => setNoVerify(e.target.checked)} />
            Skip hooks
          </label>
          <label className={cn("flex items-center gap-1.5", amend ? "text-muted-foreground/50" : "text-muted-foreground")} title={amend ? "Amended commits are not pushed automatically" : "Push the branch after the commit is made"}>
            <input type="checkbox" checked={pushAfter && !amend} disabled={amend} onChange={(e) => setPushAfter(e.target.checked)} />
            Push
          </label>
        </div>
        <Button className="mt-2 w-full" data-commit disabled={!canCommit} onClick={commit}>
          {busy ? <Spinner /> : <CheckIcon />}
          {label}
        </Button>
        {conflicts.length > 0 && <p className="mt-1.5 text-[11.5px] text-conflict">Resolve the conflicts before committing.</p>}
      </div>
    </div>
  );
}
