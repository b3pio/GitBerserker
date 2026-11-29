import { useEffect, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { toast } from "sonner";
import { cn } from "cn";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Textarea } from "@/components/ui/textarea";
import { api, errorMessage } from "@/lib/api";
import { qc } from "@/lib/queries";

const split = (t: string) => {
  const [summary = "", ...rest] = t.replace(/\r\n/g, "\n").split("\n");
  return { summary, body: rest.join("\n").replace(/^\n/, "").replace(/\n+$/, "") };
};

/** The repository's commit template, as a summary line and a description. */
export function TemplateEditor({ repo }: { repo: string }) {
  const key = ["commit", repo, "template"];
  const q = useQuery({ queryKey: key, queryFn: () => api.commitTemplateGet(repo) });
  const [summary, setSummary] = useState("");
  const [body, setBody] = useState("");
  useEffect(() => {
    const t = split(q.data ?? "");
    setSummary(t.summary);
    setBody(t.body);
  }, [q.data]);

  const text = body.trim() ? `${summary}\n\n${body}` : summary;
  const changed = text.trim() !== (q.data ?? "").trim();
  const save = async (value: string) => {
    try {
      await api.commitTemplateSet(repo, value);
      toast.success(value.trim() ? "Commit template saved" : "Commit template removed");
    } catch (e) {
      toast.error("The template was not saved", { description: errorMessage(e) });
    }
    await qc.invalidateQueries({ queryKey: key });
  };

  return (
    <section className="mt-4 grid gap-2">
      <div className="font-medium">Commit template</div>
      <p className="text-[12px] text-muted-foreground">Stored in the repository's git folder and set as its commit.template, so git on the command line uses it too.</p>
      <div className="grid gap-1">
        <div className="flex justify-between text-[11.5px] text-muted-foreground">
          <span>Summary</span>
          <span className={cn("tabular", summary.length > 72 ? "text-del" : summary.length > 50 ? "text-conflict" : "")}>{summary.length}</span>
        </div>
        <Input value={summary} placeholder="feat: " onChange={(e) => setSummary(e.target.value)} />
      </div>
      <div className="grid gap-1">
        <span className="text-[11.5px] text-muted-foreground">Description</span>
        <Textarea className="min-h-28 font-mono text-[12.5px]" value={body} placeholder={"# Why is this change needed?\n# How was it tested?"} onChange={(e) => setBody(e.target.value)} />
      </div>
      <div className="flex justify-end gap-2">
        {q.data && (
          <Button variant="ghost" onClick={() => save("")}>
            Remove template
          </Button>
        )}
        <Button disabled={!changed} onClick={() => save(text)}>
          Save template
        </Button>
      </div>
    </section>
  );
}
