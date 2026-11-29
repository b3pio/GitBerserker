import { useEffect, useMemo, useRef, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { ChevronRightIcon, ExternalLinkIcon, SparklesIcon, TriangleAlertIcon, XIcon } from "lucide-react";
import { cn } from "cn";
import { Button } from "@/components/ui/button";
import { Spinner } from "@/components/ui/spinner";
import { ResizableHandle, ResizablePanel, ResizablePanelGroup } from "@/components/ui/resizable";
import { api } from "@/lib/api";
import { run } from "@/lib/actions";
import { qc } from "@/lib/queries";
import { openMergeTool } from "@/lib/repo-actions";
import { showAnswer, useAgent } from "@/lib/agent";
import { dropDraft, useStore } from "@/lib/store";
import type { Chunk, ConflictFile, Status } from "@/lib/types";
import { CodeEditor } from "./code-editor";

type Choice = "ours" | "theirs" | "both" | "bothReversed" | "base" | null;

function render(chunks: Chunk[], choices: Choice[]): string {
  const out: string[] = [];
  for (const c of chunks) {
    if (c.kind === "common") out.push(...c.lines);
    else {
      const ch = choices[c.index];
      if (ch === "ours") out.push(...c.ours);
      else if (ch === "theirs") out.push(...c.theirs);
      else if (ch === "base") out.push(...c.base);
      else if (ch === "both") out.push(...c.ours, ...c.theirs);
      else if (ch === "bothReversed") out.push(...c.theirs, ...c.ours);
      else out.push("<<<<<<< ours", ...c.ours, "=======", ...c.theirs, ">>>>>>> theirs");
    }
  }
  return out.join("\n");
}

function Lines({ lines, tone }: { lines: string[]; tone?: "ours" | "theirs" | "base" | "dim" }) {
  return (
    <pre
      className={cn(
        "min-h-5 overflow-x-auto px-3 py-0.5 font-mono text-[12px] leading-[20px] whitespace-pre",
        tone === "ours" && "bg-mod/[0.08]",
        tone === "theirs" && "bg-move/10",
        tone === "base" && "bg-panel-2/60 text-muted-foreground",
        tone === "dim" && "text-muted-foreground",
      )}
    >
      {lines.length ? lines.join("\n") : <span className="text-muted-foreground italic">(nothing)</span>}
    </pre>
  );
}

function Common({ lines }: { lines: string[] }) {
  const [open, setOpen] = useState(false);
  if (lines.length <= 6 || open) return <Lines lines={lines} tone="dim" />;
  return (
    <div className="font-mono text-[12px] leading-[20px] text-muted-foreground">
      <Lines lines={lines.slice(0, 2)} tone="dim" />
      <button className="flex w-full items-center gap-1 bg-panel/60 px-3 py-0.5 text-left font-sans text-[11px] hover:text-foreground" onClick={() => setOpen(true)}>
        <ChevronRightIcon className="size-3" /> {lines.length - 4} unchanged lines
      </button>
      <Lines lines={lines.slice(-2)} tone="dim" />
    </div>
  );
}

function SideToggle({ label, on, onClick, tone }: { label: string; on: boolean; onClick: () => void; tone: "ours" | "theirs" }) {
  return (
    <button
      className={cn(
        "flex h-7 w-full items-center gap-2 border-b px-3 text-left text-[12px]",
        on ? (tone === "ours" ? "bg-mod/20 text-foreground" : "bg-move/20 text-foreground") : "text-muted-foreground hover:bg-row-hover hover:text-foreground",
      )}
      onClick={onClick}
    >
      <input type="checkbox" readOnly checked={on} className="pointer-events-none" />
      {label}
    </button>
  );
}

function ExplainConflict({ repo, path }: { repo: string; path: string }) {
  const agent = useAgent(repo);
  if (!agent.enabled) return null;
  return agent.busy ? (
    <Button size="xs" variant="ghost" onClick={agent.stop}>
      <Spinner /> Stop agent
    </Button>
  ) : (
    <Button
      size="xs"
      variant="ghost"
      onClick={async () => {
        const text = await agent.ask({ kind: "explainConflict", path });
        if (text) showAnswer(`Conflict in ${path}`, text);
      }}
    >
      <SparklesIcon /> Explain with agent
    </Button>
  );
}

export function ConflictView({ repo, path, code }: { repo: string; path: string; code: string }) {
  const setCenter = useStore((s) => s.setCenter);
  const q = useQuery({ queryKey: ["conflict", repo, path, code], queryFn: () => api.conflictLoad(repo, path, code), staleTime: Infinity });
  const cf: ConflictFile | undefined = q.data;
  const setDraft = useStore((s) => s.setDraft);
  const [kept] = useState(() => {
    const d = useStore.getState().drafts[repo];
    return d?.view === "conflict" && d.path === path ? d.text : null;
  });
  const [choices, setChoices] = useState<Choice[]>([]);
  const [showBase, setShowBase] = useState(false);
  const [output, setOutput] = useState(kept ?? "");
  const [edited, setEdited] = useState(kept !== null);
  const [version, setVersion] = useState(0);
  const [inTool, setInTool] = useState(false);
  const editedNow = useRef(edited);
  editedNow.current = edited;

  useEffect(() => {
    if (!cf) return;
    const fresh = Array(cf.conflictCount).fill(null) as Choice[];
    setChoices(fresh);
    if (editedNow.current) return;
    setOutput(render(cf.chunks, fresh));
    setVersion((v) => v + 1);
  }, [cf]);
  useEffect(() => {
    if (edited) setDraft(repo, { view: "conflict", path, text: output, saved: "" });
    else dropDraft(repo, "conflict", path);
  }, [repo, path, edited, output]);

  const rebuilt = useMemo(() => (cf ? render(cf.chunks, choices) : ""), [cf, choices]);
  useEffect(() => {
    if (!edited) {
      setOutput(rebuilt);
      setVersion((v) => v + 1);
    }
  }, [rebuilt]);

  const toggle = (i: number, side: "ours" | "theirs") => {
    const cur = choices[i];
    const has = (s: "ours" | "theirs") => cur === s || cur === "both" || cur === "bothReversed";
    const ours = side === "ours" ? !has("ours") : has("ours");
    const theirs = side === "theirs" ? !has("theirs") : has("theirs");
    const next: Choice = ours && theirs ? (cur === "bothReversed" || (side === "ours" && cur === "theirs") ? "bothReversed" : "both") : ours ? "ours" : theirs ? "theirs" : null;
    const copy = [...choices];
    copy[i] = next;
    setChoices(copy);
  };
  const all = (c: Choice) => setChoices(Array(cf?.conflictCount ?? 0).fill(c));

  const resolved = choices.filter((c) => c !== null).length;
  const markers = /^(<{7}|={7}|>{7})( |$)/m.test(output);
  const canSave = !!cf && (edited ? !markers : resolved === cf.conflictCount);

  /** Moves on to the next conflict, unless the user already went elsewhere while this one was being resolved. */
  const afterSave = async () => {
    dropDraft(repo, "conflict", path);
    await qc.invalidateQueries({ queryKey: ["status", repo] });
    const st = qc.getQueryData<Status>(["status", repo]) ?? (await api.status(repo));
    const here = useStore.getState().ui[repo]?.center;
    if (here?.kind !== "conflict" || here.path !== path) return;
    const next = st.conflicted.find((c) => c.path !== path);
    setCenter(repo, next ? { kind: "conflict", path: next.path, code: next.code } : { kind: "graph" });
  };

  const save = async () => {
    if (!cf) return;
    const ok = await run(repo, "Save resolution", () => api.conflictResolveText(repo, path, output, cf.eol, cf.finalNewline), { success: `Resolved ${path}` });
    if (ok !== undefined) await afterSave();
  };
  const whole = async (choice: "ours" | "theirs" | "keep" | "delete") => {
    const ok = await run(repo, "Resolve", () => api.conflictResolveWhole(repo, path, choice), { success: `Resolved ${path}` });
    if (ok !== undefined) await afterSave();
  };

  return (
    <div className="flex h-full min-h-0 flex-col">
      <div className="flex h-10 shrink-0 items-center gap-3 border-b px-3">
        <TriangleAlertIcon className="size-4 text-conflict" />
        <span className="truncate font-semibold">{path}</span>
        {cf && !cf.wholeFileOnly && (
          <span className="text-muted-foreground tabular">
            {resolved} of {cf.conflictCount} conflicts decided
          </span>
        )}
        <div className="ml-auto flex items-center gap-1.5">
          <ExplainConflict repo={repo} path={path} />
          {cf && (!cf.wholeFileOnly || cf.reason === "binary file" || cf.reason === "not UTF-8 text") && (
            <Button
              size="xs"
              variant="ghost"
              disabled={inTool}
              title="Resolve this file in the merge tool chosen under External Tools in Preferences"
              onClick={async () => {
                setInTool(true);
                const resolved = await openMergeTool(repo, path);
                setInTool(false);
                if (resolved) await afterSave();
              }}
            >
              {inTool ? <Spinner /> : <ExternalLinkIcon />} Merge tool
            </Button>
          )}
          {cf && !cf.wholeFileOnly && (
            <>
              <Button size="xs" variant="ghost" onClick={() => all("ours")}>
                All from {cf.oursLabel}
              </Button>
              <Button size="xs" variant="ghost" onClick={() => all("theirs")}>
                All from {cf.theirsLabel}
              </Button>
              <label className="flex items-center gap-1 text-[12px] text-muted-foreground">
                <input type="checkbox" checked={showBase} onChange={(e) => setShowBase(e.target.checked)} /> Show base
              </label>
            </>
          )}
          <button className="rounded p-1 text-muted-foreground hover:text-foreground" title="Close (Esc)" onClick={() => setCenter(repo, { kind: "graph" })}>
            <XIcon className="size-4" />
          </button>
        </div>
      </div>
      {q.isError ? (
        <div className="p-4 text-del">{String((q.error as { message?: string })?.message ?? q.error)}</div>
      ) : !cf ? (
        <div className="flex flex-1 items-center justify-center text-muted-foreground">
          <Spinner className="mr-2" /> Loading the three versions…
        </div>
      ) : cf.wholeFileOnly ? (
        <div className="flex flex-1 flex-col items-center justify-center gap-4">
          <p className="text-[14px]">This conflict is resolved for the whole file: {cf.reason}.</p>
          <div className="flex gap-2">
            {cf.ours && <Button onClick={() => whole("ours")}>Keep {cf.oursLabel}'s version</Button>}
            {cf.theirs && <Button onClick={() => whole("theirs")}>Take {cf.theirsLabel}'s version</Button>}
            <Button variant="outline" onClick={() => whole("keep")}>
              Use the file as it is now
            </Button>
            <Button variant="destructive" onClick={() => whole("delete")}>
              Delete the file
            </Button>
          </div>
        </div>
      ) : (
        <ResizablePanelGroup orientation="vertical" className="min-h-0 flex-1">
          <ResizablePanel id="sides" defaultSize="58" minSize="20">
            <div className="h-full overflow-auto">
              <div className="sticky top-0 z-10 grid grid-cols-2 border-b bg-panel-2 text-[12px] font-semibold">
                <div className="border-r px-3 py-1.5">
                  Ours <span className="font-normal text-muted-foreground">({cf.oursLabel})</span>
                </div>
                <div className="px-3 py-1.5">
                  Theirs <span className="font-normal text-muted-foreground">({cf.theirsLabel})</span>
                </div>
              </div>
              {cf.chunks.map((c, i) =>
                c.kind === "common" ? (
                  <div key={i} className="border-b border-border/50">
                    <Common lines={c.lines} />
                  </div>
                ) : (
                  <div key={i} className="border-y border-conflict/30">
                    <div className="grid grid-cols-2">
                      <div className="min-w-0 border-r">
                        <SideToggle label={`Use ${cf.oursLabel}`} on={["ours", "both", "bothReversed"].includes(choices[c.index] ?? "")} onClick={() => toggle(c.index, "ours")} tone="ours" />
                        <Lines lines={c.ours} tone="ours" />
                      </div>
                      <div className="min-w-0">
                        <SideToggle label={`Use ${cf.theirsLabel}`} on={["theirs", "both", "bothReversed"].includes(choices[c.index] ?? "")} onClick={() => toggle(c.index, "theirs")} tone="theirs" />
                        <Lines lines={c.theirs} tone="theirs" />
                      </div>
                    </div>
                    {showBase && (
                      <div className="border-t">
                        <button
                          className={cn("flex h-6 w-full items-center gap-2 px-3 text-left text-[11.5px]", choices[c.index] === "base" ? "text-foreground" : "text-muted-foreground hover:text-foreground")}
                          onClick={() => {
                            const copy = [...choices];
                            copy[c.index] = copy[c.index] === "base" ? null : "base";
                            setChoices(copy);
                          }}
                        >
                          <input type="checkbox" readOnly checked={choices[c.index] === "base"} className="pointer-events-none" /> Use the common ancestor (base)
                        </button>
                        <Lines lines={c.base} tone="base" />
                      </div>
                    )}
                  </div>
                ),
              )}
            </div>
          </ResizablePanel>
          <ResizableHandle />
          <ResizablePanel id="output" minSize="20">
            <div className="flex h-full flex-col">
              <div className="flex h-8 shrink-0 items-center gap-2 border-b bg-panel-2 px-3 text-[12px]">
                <span className="font-semibold">Output</span>
                <span className="text-muted-foreground">{edited ? "edited by hand" : "follows your choices; type to edit"}</span>
                {edited && (
                  <button
                    className="text-brand hover:underline"
                    onClick={() => {
                      setEdited(false);
                      setOutput(rebuilt);
                      setVersion((v) => v + 1);
                    }}
                  >
                    Rebuild from choices
                  </button>
                )}
                {markers && <span className="text-conflict">conflict markers left in the output</span>}
                <div className="ml-auto flex items-center gap-2">
                  <Button size="xs" variant="ghost" onClick={() => whole("keep")} title="Stage the file exactly as it is on disk">
                    Mark resolved as on disk
                  </Button>
                  <Button size="sm" disabled={!canSave} onClick={save}>
                    Save and stage
                  </Button>
                </div>
              </div>
              <div className="min-h-0 flex-1">
                <CodeEditor
                  value={output}
                  version={version}
                  onChange={(v) => {
                    setOutput(v);
                    setEdited(true);
                  }}
                />
              </div>
            </div>
          </ResizablePanel>
        </ResizablePanelGroup>
      )}
    </div>
  );
}
