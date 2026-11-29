import { useState } from "react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { branchNameProblem } from "@/components/dialogs/branch-tag";
import { run } from "@/lib/actions";
import { api } from "@/lib/api";
import { useGitflow } from "@/lib/queries";
import type { FlowConfig } from "@/lib/types";

type Key = "master" | "develop" | "feature" | "release" | "hotfix" | "versionTag";

const FIELDS: { key: Key; label: string; hint: string }[] = [
  { key: "master", label: "Main/Master", hint: "Production branch. Releases and hotfixes are merged into it." },
  { key: "develop", label: "Develop", hint: "Integration branch. Features start from it and land back in it." },
  { key: "feature", label: "Feature", hint: "Prefix of feature branches." },
  { key: "release", label: "Release", hint: "Prefix of release branches." },
  { key: "hotfix", label: "Hotfix", hint: "Prefix of hotfix branches." },
  { key: "versionTag", label: "Version tag", hint: "Optional prefix for release and hotfix tags, for example v." },
];

const PREFIXES: Key[] = ["feature", "release", "hotfix"];

function problems(c: FlowConfig): Partial<Record<Key, string>> {
  const out: Partial<Record<Key, string>> = {};
  for (const k of ["master", "develop"] as const) {
    const v = c[k].trim();
    const p = v ? branchNameProblem(v) : "Required";
    if (p) out[k] = p;
  }
  if (!out.develop && c.master.trim() === c.develop.trim()) out.develop = "Must differ from the main branch";
  for (const k of PREFIXES) {
    const p = c[k] ? branchNameProblem(`${c[k]}x`) : "Required";
    if (p) out[k] = p;
    else if (PREFIXES.some((o) => o !== k && c[o] === c[k]) || c.support === c[k] || c.bugfix === c[k]) out[k] = "Already used by another kind of branch";
  }
  if (c.versionTag && branchNameProblem(`${c.versionTag}x`)) out.versionTag = "Not allowed in a tag name";
  return out;
}

/** Gitflow settings of one repository, stored in its git config like git-flow does. */
export function RepoGitflow({ repo }: { repo: string }) {
  const status = useGitflow(repo);
  const [edits, setEdits] = useState<Partial<FlowConfig>>({});
  const [checkout, setCheckout] = useState(true);
  const data = status.data;

  if (!data) {
    return <p className="text-muted-foreground">{status.error ? String((status.error as { message?: string }).message ?? status.error) : "Loading…"}</p>;
  }

  const value: FlowConfig = { ...data.config, ...edits };
  const issues = problems(value);
  const blocked = Object.keys(issues).length > 0;
  const changed = FIELDS.some((f) => value[f.key] !== data.config[f.key]);
  const prefixChanged = data.initialized && PREFIXES.some((k) => value[k] !== data.config[k]);
  const missing = [!data.masterExists && `"${data.config.master}"`, !data.developExists && `"${data.config.develop}"`].filter(Boolean);

  const save = async () => {
    const ok = data.initialized
      ? await run(repo, "Update Gitflow", () => api.gitflowConfigure(repo, value), { success: "Gitflow settings saved" })
      : await run(repo, "Initialize Gitflow", () => api.gitflowInit(repo, value, checkout), { success: "Gitflow is ready" });
    if (ok !== undefined) setEdits({});
  };

  return (
    <div className="grid gap-3">
      <p className="text-[12.5px] text-muted-foreground">
        {data.initialized
          ? `Gitflow is on: ${data.branches.length === 0 ? "no open feature, release or hotfix branches." : `${data.branches.length} open ${data.branches.length === 1 ? "branch" : "branches"}.`}`
          : data.configured
            ? `The settings are stored but the branch ${missing.join(" and ") || "setup"} is missing. Initializing creates it.`
            : "Gitflow is not set up in this repository. Initializing stores the settings in its git config and creates the develop branch."}
        {!data.hasCommits && !data.initialized && " The repository has no commits yet, so an empty first commit is made on the main branch."}
      </p>
      <div className="grid gap-2.5">
        {FIELDS.map((f) => (
          <label key={f.key} className="grid grid-cols-[7.5rem_minmax(0,1fr)] items-start gap-x-3 gap-y-0.5">
            <span className="pt-1.5 font-medium">{f.label}</span>
            <span className="grid gap-0.5">
              <Input
                className="font-mono"
                aria-invalid={!!issues[f.key]}
                value={value[f.key]}
                placeholder={f.key === "versionTag" ? "none" : undefined}
                onChange={(e) => setEdits({ ...edits, [f.key]: e.target.value })}
              />
              <span className={issues[f.key] ? "text-[11.5px] text-del" : "text-[11.5px] text-muted-foreground"}>{issues[f.key] ?? f.hint}</span>
            </span>
          </label>
        ))}
      </div>
      {prefixChanged && <p className="text-[12px] text-conflict">Branches that already use an old prefix keep their names but stop counting as feature, release or hotfix branches.</p>}
      <div className="flex items-center justify-between gap-2">
        {data.initialized ? (
          <span />
        ) : (
          <label className="flex items-center gap-2">
            <input type="checkbox" checked={checkout} onChange={(e) => setCheckout(e.target.checked)} />
            Switch to {value.develop.trim() || "develop"} afterwards
          </label>
        )}
        <div className="flex gap-2">
          {Object.keys(edits).length > 0 && (
            <Button variant="ghost" onClick={() => setEdits({})}>
              Reset
            </Button>
          )}
          <Button disabled={blocked || (data.initialized && !changed)} onClick={save}>
            {data.initialized ? "Update configuration" : "Initialize Gitflow"}
          </Button>
        </div>
      </div>
    </div>
  );
}
