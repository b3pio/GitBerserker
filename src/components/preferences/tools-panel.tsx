import { useEffect, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { open } from "@tauri-apps/plugin-dialog";
import { toast } from "sonner";
import { cn } from "cn";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { NativeSelect, NativeSelectOption } from "@/components/ui/native-select";
import { api, errorMessage } from "@/lib/api";
import { IS_WINDOWS, PROGRAM_EXTENSIONS } from "@/lib/platform";
import { patchSettings, useProfile } from "@/lib/settings";
import type { CompareTool, CompareToolKind, KnownCompareTool, KnownTool, ToolKind } from "@/lib/types";

function Draft({ value, onCommit, placeholder, className }: { value: string; onCommit: (v: string) => void; placeholder?: string; className?: string }) {
  const [draft, setDraft] = useState(value);
  useEffect(() => setDraft(value), [value]);
  const commit = () => draft !== value && onCommit(draft);
  return <Input className={cn("font-mono", className)} value={draft} placeholder={placeholder} onChange={(e) => setDraft(e.target.value)} onBlur={commit} onKeyDown={(e) => e.key === "Enter" && commit()} />;
}

const choice = (kind: ToolKind, name: string) => (kind === "detected" ? `detected:${name}` : kind);

function ToolSelect({ known, kind, name, onChange }: { known: KnownTool[]; kind: ToolKind; name: string; onChange: (kind: ToolKind, name?: string) => void }) {
  return (
    <NativeSelect
      className="w-72"
      value={choice(kind, name)}
      onChange={(e) => {
        const v = e.target.value;
        if (v.startsWith("detected:")) onChange("detected", v.slice("detected:".length));
        else onChange(v as ToolKind);
      }}
    >
      <NativeSelectOption value="none">None</NativeSelectOption>
      {known.map((t) => (
        <NativeSelectOption key={t.id} value={`detected:${t.id}`}>
          {t.name}
          {t.found ? "" : " (not found)"}
        </NativeSelectOption>
      ))}
      <NativeSelectOption value="custom">Another program…</NativeSelectOption>
    </NativeSelect>
  );
}

function Line({ label, help, children }: { label: string; help?: string; children: React.ReactNode }) {
  return (
    <div className="grid grid-cols-[10rem_minmax(0,1fr)] items-start gap-4 py-2">
      <div className="pt-1.5">
        <div className="font-medium">{label}</div>
        {help && <div className="text-[11.5px] text-muted-foreground">{help}</div>}
      </div>
      <div className="flex min-w-0 flex-wrap items-center gap-2">{children}</div>
    </div>
  );
}

async function pickExe(title: string) {
  return (await open({ title, filters: PROGRAM_EXTENSIONS.length ? [{ name: "Programs", extensions: PROGRAM_EXTENSIONS }] : undefined })) as string | null;
}

const EDITOR_PATH = IS_WINDOWS ? "C:\\Program Files\\Editor\\editor.exe" : "/usr/bin/editor";
const TERMINAL_PATH = IS_WINDOWS ? "C:\\Program Files\\Terminal\\terminal.exe" : "/usr/bin/terminal";

const attempt = (what: string, p: Promise<void>) => p.catch((e) => toast.error(`Could not open the ${what}`, { description: errorMessage(e) }));

const MERGE_ARGS = '"$BASE" "$LOCAL" "$REMOTE" "$MERGED"';
const DIFF_ARGS = '"$LOCAL" "$REMOTE"';
const TOOL_PATH = IS_WINDOWS ? "C:\\Program Files\\Tool\\tool.exe" : "/usr/bin/tool";

function useGitTool(repo: string | null, keys: string[]) {
  const q = useQuery({ queryKey: ["git-config-tools", repo, ...keys], queryFn: () => api.gitConfigGet(repo, keys), staleTime: 30_000 });
  for (const k of keys) {
    const v = q.data?.[k]?.slice(-1)[0]?.value;
    if (v) return { key: k, value: v };
  }
  return q.data ? null : undefined;
}

function CompareToolSection({
  title,
  blurb,
  purpose,
  tool,
  known,
  repo,
  onSave,
}: {
  title: string;
  blurb: string;
  purpose: "merge" | "diff";
  tool: CompareTool;
  known: KnownCompareTool[];
  repo: string | null;
  onSave: (patch: Partial<CompareTool>) => Promise<unknown>;
}) {
  const gitKeys = purpose === "merge" ? ["merge.tool"] : ["diff.tool", "merge.tool"];
  const fromGit = useGitTool(repo, gitKeys);
  const selected = tool.kind === "detected" ? known.find((t) => t.id === tool.name) : undefined;
  const value = tool.kind === "detected" ? `detected:${tool.name}` : tool.kind;
  const placeholders = purpose === "merge" ? "$BASE, $LOCAL, $REMOTE and $MERGED are replaced." : "$LOCAL (left), $REMOTE (right) and $MERGED (the file in the repository) are replaced.";
  return (
    <section>
      <h3 className="mb-1 font-semibold">{title}</h3>
      <p className="mb-2 text-[12px] text-muted-foreground">{blurb}</p>
      <Line label="Program">
        <NativeSelect
          className="w-72"
          value={value}
          onChange={(e) => {
            const v = e.target.value;
            if (v.startsWith("detected:")) void onSave({ kind: "detected", name: v.slice("detected:".length), args: "" });
            else void onSave({ kind: v as CompareToolKind });
          }}
        >
          {purpose === "diff" && <NativeSelectOption value="mergeTool">{"<Use Merge Tool>"}</NativeSelectOption>}
          <NativeSelectOption value="gitConfig">Git Config Default</NativeSelectOption>
          {known.map((t) => (
            <NativeSelectOption key={t.id} value={`detected:${t.id}`}>
              {t.name}
              {t.found ? "" : " (not found)"}
            </NativeSelectOption>
          ))}
          {tool.kind === "detected" && !selected && <NativeSelectOption value={value}>{tool.name} (unknown)</NativeSelectOption>}
          <NativeSelectOption value="custom">Custom</NativeSelectOption>
          <NativeSelectOption value="none">None</NativeSelectOption>
        </NativeSelect>
        {selected && <span className={cn("truncate text-[11.5px]", selected.found ? "text-muted-foreground" : "text-conflict")}>{selected.path ?? "Not installed"}</span>}
        {tool.kind === "gitConfig" && fromGit !== undefined && (
          <span className={cn("truncate text-[11.5px]", fromGit ? "text-muted-foreground" : "text-conflict")}>{fromGit ? `${fromGit.key} = ${fromGit.value}` : `git config sets no ${gitKeys.join(" or ")}`}</span>
        )}
      </Line>
      {tool.kind === "custom" && (
        <Line label="Executable">
          <Draft className="min-w-64 flex-1" value={tool.path} placeholder={TOOL_PATH} onCommit={(path) => void onSave({ path })} />
          <Button variant="outline" onClick={async () => { const f = await pickExe(title); if (f) await onSave({ path: f }); }}>
            Browse
          </Button>
        </Line>
      )}
      {(tool.kind === "custom" || tool.kind === "detected") && (
        <Line label="Arguments" help={`${placeholders} Blank: the tool's own.`}>
          <Draft className="flex-1" value={tool.args} placeholder={selected?.args ?? (purpose === "merge" ? MERGE_ARGS : DIFF_ARGS)} onCommit={(args) => void onSave({ args })} />
        </Line>
      )}
    </section>
  );
}

export function ToolsPanel({ repo }: { repo: string | null }) {
  const profile = useProfile();
  const detected = useQuery({ queryKey: ["tools-detect"], queryFn: api.toolsDetect, staleTime: 60_000 });
  if (!profile) return null;
  const { editor, terminal, mergeTool, diffTool } = profile.tools;
  const saveEditor = (patch: Record<string, unknown>) => patchSettings("profile", { tools: { editor: patch } });
  const saveTerminal = (patch: Record<string, unknown>) => patchSettings("profile", { tools: { terminal: patch } });
  const knownEditor = detected.data?.editors.find((e) => e.id === editor.name);
  const knownTerminal = detected.data?.terminals.find((t) => t.id === terminal.name);

  return (
    <div className="grid gap-6">
      <section>
        <h3 className="mb-1 font-semibold">Editor</h3>
        <p className="mb-2 text-[12px] text-muted-foreground">Used by “Open in editor” on files and on the repository.</p>
        <Line label="Program">
          <ToolSelect known={detected.data?.editors ?? []} kind={editor.kind} name={editor.name} onChange={(kind, name) => saveEditor(name ? { kind, name } : { kind })} />
          {editor.kind === "detected" && knownEditor && <span className={cn("truncate text-[11.5px]", knownEditor.found ? "text-muted-foreground" : "text-conflict")}>{knownEditor.path ?? "Not installed"}</span>}
        </Line>
        {editor.kind === "custom" && (
          <>
            <Line label="Executable">
              <Draft className="min-w-64 flex-1" value={editor.path} placeholder={EDITOR_PATH} onCommit={(path) => saveEditor({ path })} />
              <Button variant="outline" onClick={async () => { const f = await pickExe("Editor"); if (f) await saveEditor({ path: f }); }}>
                Browse
              </Button>
            </Line>
            <Line label="Open a file" help="$REPO_PATH and $FILE_PATH are replaced.">
              <Draft className="flex-1" value={editor.fileArgs} placeholder="$REPO_PATH $FILE_PATH" onCommit={(fileArgs) => saveEditor({ fileArgs })} />
            </Line>
            <Line label="Open the repository" help="$REPO_PATH is replaced.">
              <Draft className="flex-1" value={editor.repoArgs} placeholder="$REPO_PATH" onCommit={(repoArgs) => saveEditor({ repoArgs })} />
            </Line>
          </>
        )}
        {repo && editor.kind !== "none" && (
          <Button variant="outline" size="sm" className="mt-1" onClick={() => attempt("editor", api.openInEditor(repo))}>
            Try it on this repository
          </Button>
        )}
      </section>

      <section>
        <h3 className="mb-1 font-semibold">Terminal</h3>
        <p className="mb-2 text-[12px] text-muted-foreground">Used by the Terminal button, opened in the repository folder.</p>
        <Line label="Program">
          <ToolSelect known={detected.data?.terminals ?? []} kind={terminal.kind} name={terminal.name} onChange={(kind, name) => saveTerminal(name ? { kind, name } : { kind })} />
          {terminal.kind === "detected" && knownTerminal && <span className={cn("truncate text-[11.5px]", knownTerminal.found ? "text-muted-foreground" : "text-conflict")}>{knownTerminal.path ?? "Not installed"}</span>}
        </Line>
        {terminal.kind === "custom" && (
          <>
            <Line label="Executable">
              <Draft className="min-w-64 flex-1" value={terminal.path} placeholder={TERMINAL_PATH} onCommit={(path) => saveTerminal({ path })} />
              <Button variant="outline" onClick={async () => { const f = await pickExe("Terminal"); if (f) await saveTerminal({ path: f }); }}>
                Browse
              </Button>
            </Line>
            <Line label="Arguments" help="%d is replaced by the folder.">
              <Draft className="flex-1" value={terminal.args} placeholder='--working-directory "%d"' onCommit={(args) => saveTerminal({ args })} />
            </Line>
          </>
        )}
        {repo && terminal.kind !== "none" && (
          <Button variant="outline" size="sm" className="mt-1" onClick={() => attempt("terminal", api.openTerminal(repo))}>
            Try it on this repository
          </Button>
        )}
      </section>

      <CompareToolSection
        title="Merge tool"
        blurb="Used by “Merge tool” in the conflict view. GitBerserker waits for it to close, then stages the file when it was saved without conflict markers."
        purpose="merge"
        tool={mergeTool}
        known={detected.data?.mergeTools ?? []}
        repo={repo}
        onSave={(patch) => patchSettings("profile", { tools: { mergeTool: patch } })}
      />

      <CompareToolSection
        title="Diff tool"
        blurb="Used by “Open in diff tool” on a file's changes."
        purpose="diff"
        tool={diffTool}
        known={detected.data?.diffTools ?? []}
        repo={repo}
        onSave={(patch) => patchSettings("profile", { tools: { diffTool: patch } })}
      />
    </div>
  );
}
