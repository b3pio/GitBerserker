import { useEffect, useState } from "react";
import { Button } from "@/components/ui/button";
import { Textarea } from "@/components/ui/textarea";
import { confirmAction, run } from "@/lib/actions";
import { api, errorMessage } from "@/lib/api";
import { useSparse } from "@/lib/queries";

const lines = (s: string) => s.split("\n").map((l) => l.trim()).filter(Boolean);

/** Sparse checkout of one repository: which folders (or patterns) are written to the working tree. */
export function RepoSparse({ repo }: { repo: string }) {
  const status = useSparse(repo);
  const data = status.data;
  const [cone, setCone] = useState(true);
  const [text, setText] = useState("");

  useEffect(() => {
    if (!data) return;
    setCone(data.enabled ? data.cone : true);
    setText(data.patterns.join("\n"));
  }, [data]);

  if (!data) return <p className="text-muted-foreground">{status.error ? errorMessage(status.error) : "Loading…"}</p>;

  const wanted = lines(text);
  const changed = !data.enabled || cone !== data.cone || wanted.join("\n") !== data.patterns.join("\n");
  const apply = () =>
    run(repo, "Sparse checkout", () => api.sparseSet(repo, wanted, cone), {
      success: data.enabled ? "Sparse checkout updated" : "Sparse checkout is on",
    });
  const disable = async () => {
    const c = await confirmAction({ title: "Turn sparse checkout off?", body: "Every file of the current commit is written back to the working folder.", confirm: "Turn off" });
    if (c.ok) await run(repo, "Turn off sparse checkout", () => api.sparseDisable(repo), { success: "All files are checked out" });
  };

  return (
    <div className="grid gap-3">
      <p className="text-[12.5px] text-muted-foreground">
        {data.enabled
          ? `Sparse checkout is on: only ${cone ? "the folders" : "the files matching the patterns"} below are in the working folder.`
          : "Sparse checkout is off: every file is checked out. Turn it on to keep only some folders in the working folder; the history stays complete."}
      </p>
      <div className="flex gap-4 text-[12.5px]">
        <label className="flex items-center gap-1.5">
          <input type="radio" checked={cone} onChange={() => setCone(true)} /> Folders (cone mode, fast)
        </label>
        <label className="flex items-center gap-1.5">
          <input type="radio" checked={!cone} onChange={() => setCone(false)} /> Patterns, like .gitignore
        </label>
      </div>
      <Textarea
        className="min-h-32 font-mono text-[12.5px]"
        placeholder={cone ? "client\nshared/lib" : "/*\n!/*/\n*.lua"}
        value={text}
        onChange={(e) => setText(e.target.value)}
        spellCheck={false}
      />
      <p className="text-[11.5px] text-muted-foreground">
        {cone ? "One folder per line. Files directly in the repository root are always kept." : "One pattern per line, in .gitignore syntax; a leading ! excludes."}
      </p>
      <div className="flex items-center gap-2">
        {data.enabled && (
          <>
            <Button variant="outline" onClick={disable}>
              Turn off
            </Button>
            <Button variant="ghost" onClick={() => run(repo, "Reapply sparse checkout", () => api.sparseReapply(repo), { success: "Patterns applied again" })} title="Remove files that a merge or checkout brought back">
              Reapply
            </Button>
          </>
        )}
        <Button className="ml-auto" disabled={!changed || wanted.length === 0} title={wanted.length === 0 ? `Add at least one ${cone ? "folder" : "pattern"}` : undefined} onClick={apply}>
          {data.enabled ? "Apply" : "Turn on"}
        </Button>
      </div>
    </div>
  );
}
