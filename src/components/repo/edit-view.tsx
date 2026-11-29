import { useEffect, useRef, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { toast } from "sonner";
import { FileDiffIcon, SaveIcon, XIcon } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Spinner } from "@/components/ui/spinner";
import { api, errorMessage } from "@/lib/api";
import { splitPath } from "@/lib/format";
import { languageNameFor } from "@/lib/highlight";
import { invalidate } from "@/lib/queries";
import { useProfile } from "@/lib/settings";
import { dropDraft, useStore } from "@/lib/store";
import { CodeEditor } from "./code-editor";

/** Edits a working-tree file in place. Saving is one undo step. */
export function EditView({ repo, path }: { repo: string; path: string }) {
  const setCenter = useStore((s) => s.setCenter);
  const lineEnding = useProfile()?.editor.lineEnding ?? "keep";
  const setDraft = useStore((s) => s.setDraft);
  const file = useQuery({ queryKey: ["worktree-file", repo, path], queryFn: () => api.worktreeText(repo, path), staleTime: Infinity, gcTime: 0 });
  const [kept] = useState(() => {
    const d = useStore.getState().drafts[repo];
    return d?.view === "edit" && d.path === path ? d : null;
  });
  const [text, setText] = useState(kept?.text ?? "");
  const [saved, setSaved] = useState(kept?.saved ?? "");
  const [version, setVersion] = useState(0);
  const [busy, setBusy] = useState(false);
  const dirty = text !== saved;
  const dirtyNow = useRef(dirty);
  dirtyNow.current = dirty;
  useEffect(() => {
    // A refresh reads the file again; it must not replace edits that are not saved yet.
    if (!file.data || dirtyNow.current) return;
    setText(file.data.text);
    setSaved(file.data.text);
    setVersion((v) => v + 1);
  }, [file.data]);
  useEffect(() => {
    if (dirty) setDraft(repo, { view: "edit", path, text, saved });
    else dropDraft(repo, "edit", path);
  }, [repo, path, dirty, text, saved]);

  const crlf = lineEnding === "crlf" || (lineEnding === "keep" && !!file.data?.crlf);
  const { dir, name } = splitPath(path);

  const save = async () => {
    if (!dirty || busy) return;
    setBusy(true);
    try {
      await api.worktreeSave(repo, path, text, crlf, file.data?.encoding ?? "utf-8", !!file.data?.bom);
      setSaved(text);
      toast.success(`Saved ${name}`, { description: "Undo brings the previous content back." });
      await invalidate(repo, ["status", "diff", "undo", "graph"]);
    } catch (e) {
      toast.error("The file was not saved", { description: errorMessage(e) });
    } finally {
      setBusy(false);
    }
  };

  const showDiff = () => setCenter(repo, { kind: "diff", source: { kind: "wip", path, oldPath: null, staged: false, untracked: false } });

  return (
    <div className="flex h-full min-h-0 flex-col">
      <div className="flex h-10 shrink-0 items-center gap-2 border-b px-3">
        <span className="min-w-0 truncate">
          <span className="text-muted-foreground">{dir}</span>
          <span className="font-semibold">{name}</span>
          {dirty && <span className="ml-1 text-brand" title="Unsaved changes">●</span>}
        </span>
        <span className="shrink-0 text-[11.5px] text-muted-foreground">
          {languageNameFor(path) ?? "Plain text"} · {crlf ? "CRLF" : "LF"} · {file.data?.encoding ?? "UTF-8"}
          {file.data?.bom ? " with BOM" : ""}
        </span>
        <div className="ml-auto flex shrink-0 items-center gap-1">
          <Button size="xs" disabled={!dirty || busy || !!file.data?.binary} onClick={save}>
            <SaveIcon /> Save
          </Button>
          <button className="rounded p-1 text-muted-foreground hover:text-foreground" title="Show changes" onClick={showDiff}>
            <FileDiffIcon className="size-4" />
          </button>
          <button className="rounded p-1 text-muted-foreground hover:text-foreground" title="Close" onClick={() => setCenter(repo, { kind: "graph" })}>
            <XIcon className="size-4" />
          </button>
        </div>
      </div>
      {file.isLoading ? (
        <div className="flex flex-1 items-center justify-center text-muted-foreground">
          <Spinner className="mr-2" /> Opening…
        </div>
      ) : file.error ? (
        <div className="p-4 text-del">{errorMessage(file.error)}</div>
      ) : file.data?.binary ? (
        <div className="flex flex-1 flex-col items-center justify-center gap-2 text-muted-foreground">
          <p>This file is not {file.data.encoding} text, so it cannot be edited here.</p>
          <p className="text-[12px]">
            If it is text in another encoding, choose that encoding under{" "}
            <button className="text-brand hover:underline" onClick={() => useStore.getState().setDialog({ kind: "settings", tab: "repo-general" })}>
              Repository settings
            </button>
            .
          </p>
        </div>
      ) : (
        <div className="min-h-0 flex-1">
          <CodeEditor value={text} version={version} onChange={setText} path={path} onSave={save} />
        </div>
      )}
    </div>
  );
}
