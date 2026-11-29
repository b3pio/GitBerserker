import { useEffect, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { open } from "@tauri-apps/plugin-dialog";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { NativeSelect, NativeSelectOption } from "@/components/ui/native-select";
import { Switch } from "@/components/ui/switch";
import { api, errorMessage } from "@/lib/api";
import { qc } from "@/lib/queries";
import type { GitOptionDef } from "@/lib/settings-registry";
import type { ConfigEntry } from "@/lib/types";

const SCOPE_WORD: Record<string, string> = { system: "system", global: "global", local: "this repository's", worktree: "this worktree's", command: "a command-line" };

/** Which value git uses and where it comes from, plus a warning when a narrower scope hides the one this row edits. */
function originLine(entries: ConfigEntry[], target: ConfigEntry | undefined, scope: string): string | null {
  const winner = entries[entries.length - 1];
  if (!winner) return "Not set anywhere; git's default applies.";
  if (target && winner !== target) return `This repository's ${winner.scope} config overrides it with “${winner.value}”${winner.origin ? ` (${winner.origin})` : ""}.`;
  if (!target) return `Uses “${winner.value}” from the ${SCOPE_WORD[winner.scope] ?? winner.scope} config${winner.origin ? ` (${winner.origin})` : ""}. Setting it here writes the ${scope} config.`;
  return winner.origin ? `Stored in ${winner.origin}.` : null;
}

export function GitConfigRow({ o, repo }: { o: GitOptionDef; repo: string | null }) {
  const target = o.scope === "local" ? repo : null;
  const key = ["gitconfig", target ?? "", o.key];
  const q = useQuery({ queryKey: key, queryFn: () => api.gitConfigGet(target, [o.key]).then((m) => m[o.key] ?? []) });
  const entries = q.data ?? [];
  const mine = [...entries].reverse().find((e) => e.scope === o.scope);
  const value = mine?.value ?? "";
  const [draft, setDraft] = useState(value);
  useEffect(() => setDraft(value), [value]);

  const save = async (v: string | null) => {
    try {
      await api.gitConfigSet(target, o.scope, o.key, v === "" ? null : v);
    } catch (e) {
      toast.error(`${o.key} was not saved`, { description: errorMessage(e) });
    }
    await qc.invalidateQueries({ queryKey: key });
  };

  let control: React.ReactNode;
  const c = o.control;
  if (c.kind === "bool") {
    const on = (mine ? mine.value : (entries[entries.length - 1]?.value ?? "")).toLowerCase();
    control = <Switch checked={["true", "yes", "on", "1"].includes(on)} onCheckedChange={(v) => save(v ? "true" : "false")} aria-label={o.label} />;
  } else if (c.kind === "select") {
    control = (
      <NativeSelect value={value} onChange={(e) => save(e.target.value)} aria-label={o.label}>
        {c.options.map((x) => (
          <NativeSelectOption key={x.value} value={x.value}>
            {x.label}
          </NativeSelectOption>
        ))}
      </NativeSelect>
    );
  } else {
    const commit = () => draft.trim() !== value && save(draft.trim());
    control = (
      <>
        <Input className="font-mono" value={draft} placeholder={c.placeholder} onChange={(e) => setDraft(e.target.value)} onBlur={commit} onKeyDown={(e) => e.key === "Enter" && commit()} />
        <Button
          variant="outline"
          onClick={async () => {
            const f = (await open({ directory: true, title: o.label, defaultPath: repo ?? undefined })) as string | null;
            if (f) await save(f.replace(/\\/g, "/"));
          }}
        >
          Browse
        </Button>
      </>
    );
  }

  const line = q.isLoading ? null : originLine(entries, mine, o.scope);
  return (
    <div className="grid grid-cols-[minmax(0,1fr)_minmax(0,18rem)] items-center gap-6 border-b py-3 last:border-b-0">
      <div className="min-w-0">
        <div className="font-medium">
          {o.label} <span className="font-mono text-[11px] font-normal text-muted-foreground">{o.key}</span>
        </div>
        {o.help && <div className="text-[12px] text-muted-foreground">{o.help}</div>}
        {line && <div className={entries.length && mine && entries[entries.length - 1] !== mine ? "text-[11.5px] text-conflict" : "text-[11.5px] text-muted-foreground"}>{line}</div>}
      </div>
      <div className="flex min-w-0 items-center justify-end gap-2">{control}</div>
    </div>
  );
}
