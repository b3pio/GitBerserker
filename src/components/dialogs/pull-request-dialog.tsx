import { useEffect, useMemo, useState } from "react";
import { toast } from "sonner";
import { ExternalLinkIcon, GitPullRequestIcon, SparklesIcon } from "lucide-react";
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { NativeSelect, NativeSelectOptGroup, NativeSelectOption } from "@/components/ui/native-select";
import { Spinner } from "@/components/ui/spinner";
import { Textarea } from "@/components/ui/textarea";
import { api, errorMessage } from "@/lib/api";
import { run } from "@/lib/actions";
import { defaultBase, openLink, openUrl, PROVIDER_NAME, prMark, prWord, remoteBranches, serviceBranch, useHosting } from "@/lib/hosting";
import { qc, useRefs } from "@/lib/queries";
import { useAgent } from "@/lib/agent";
import { useStore, type PrHead } from "@/lib/store";
import type { HostingItem } from "@/lib/types";

const headKey = (h: PrHead) => ("local" in h ? `local:${h.local}` : `remote:${h.remote}`);
const parseKey = (k: string): PrHead => (k.startsWith("local:") ? { local: k.slice(6) } : { remote: k.slice(7) });

export function PullRequestDialog({ repo, head: initial, onClose }: { repo: string; head?: PrHead; onClose: () => void }) {
  const hosting = useHosting(repo);
  const h = hosting.data;
  const refs = useRefs(repo).data;
  const setDialog = useStore((s) => s.setDialog);
  const locals = useMemo(() => (refs?.refs ?? []).filter((r) => r.kind === "local"), [refs]);
  const onService = useMemo(() => (h ? remoteBranches(refs, h) : []), [refs, h]);
  const [key, setKey] = useState(() => (initial ? headKey(initial) : refs?.head.branch ? `local:${refs.head.branch}` : ""));
  const [base, setBase] = useState("");
  const [title, setTitle] = useState("");
  const [body, setBody] = useState("");
  const [draft, setDraft] = useState(false);
  const [pushFirst, setPushFirst] = useState(true);
  const [busy, setBusy] = useState(false);
  const agent = useAgent(repo);

  useEffect(() => {
    if (!key && refs?.head.branch) setKey(`local:${refs.head.branch}`);
  }, [refs, key]);
  useEffect(() => {
    if (h && refs && !base) setBase(defaultBase(refs, h));
  }, [h, refs, base]);

  const head = key ? parseKey(key) : null;
  const local = head && "local" in head ? locals.find((r) => r.short === head.local) : undefined;
  const tracked = h && local ? serviceBranch(local, h) : null;
  const headName = !head ? "" : "remote" in head ? head.remote : (tracked ?? head.local);
  const notPushed = !!local && !tracked;
  const sameNameThere = notPushed && onService.includes(headName);
  const unpushed = local && tracked ? local.ahead : 0;
  const tip = local?.subject ?? refs?.refs.find((r) => r.kind === "remote" && h && r.short === `${h.remote}/${headName}`)?.subject ?? "";

  useEffect(() => {
    setTitle(tip);
  }, [key, tip]);

  if (hosting.isLoading) return null;
  if (!h) {
    return (
      <Dialog open onOpenChange={(o) => !o && onClose()}>
        <DialogContent className="sm:max-w-md">
          <DialogHeader>
            <DialogTitle>Create pull request</DialogTitle>
            <DialogDescription>This repository has no remote on GitHub, GitLab, Bitbucket or Azure DevOps.</DialogDescription>
          </DialogHeader>
        </DialogContent>
      </Dialog>
    );
  }

  const name = PROVIDER_NAME[h.provider];
  const word = prWord(h.provider);
  const sameBranch = headName === base;

  const writeWithAgent = async () => {
    const headRev = local ? local.short : `${h.remote}/${headName}`;
    const baseRev = onService.includes(base) ? `${h.remote}/${base}` : base;
    const text = await agent.ask({ kind: "pullRequest", head: headRev, base: baseRev });
    if (!text) return;
    const [first, ...rest] = text.split("\n");
    setTitle(first.replace(/^#+\s*/, "").trim());
    setBody(rest.join("\n").replace(/^\n+/, "").trimEnd());
  };

  const create = async () => {
    if (!head) return;
    setBusy(true);
    try {
      if (local && (notPushed || (unpushed > 0 && pushFirst))) {
        const pushed = await run(repo, "Push", () => api.push(repo, { remote: h.remote, source: local.short, target: headName, setUpstream: notPushed }, `Push ${local.short}`), { quiet: true });
        if (pushed === undefined) return;
      }
      const made = await api.pullRequestCreate(repo, { title, body, head: headName, base, draft });
      qc.setQueryData<HostingItem[]>(["pulls", repo], (old) => (old ? [made, ...old] : old));
      toast.success(`Opened ${word} ${prMark(h.provider)}${made.number}`, { description: made.title, action: { label: `Open on ${name}`, onClick: () => openUrl(made.url) } });
      onClose();
    } catch (e) {
      toast.error(`The ${word} was not created`, { description: errorMessage(e), duration: 9000 });
    } finally {
      setBusy(false);
    }
  };

  return (
    <Dialog open onOpenChange={(o) => !o && !busy && onClose()}>
      <DialogContent className="sm:max-w-xl">
        <DialogHeader>
          <DialogTitle>Create {word}</DialogTitle>
          <DialogDescription>
            On {name}, in {h.owner}/{h.name}.
          </DialogDescription>
        </DialogHeader>
        <form
          className="grid gap-3"
          onSubmit={(e) => {
            e.preventDefault();
            if (h.connected && head && base && title.trim() && !sameBranch && !busy) void create();
          }}
        >
          <div className="grid grid-cols-2 gap-3">
            <label className="grid gap-1">
              <span className="text-[12px] text-muted-foreground">From</span>
              <NativeSelect className="w-full" value={key} onChange={(e) => setKey(e.target.value)} aria-label="From branch">
                <NativeSelectOptGroup label="Local branches">
                  {locals.map((r) => (
                    <NativeSelectOption key={r.name} value={`local:${r.short}`}>
                      {r.short}
                    </NativeSelectOption>
                  ))}
                </NativeSelectOptGroup>
                <NativeSelectOptGroup label={`On ${h.remote}`}>
                  {onService.map((b) => (
                    <NativeSelectOption key={b} value={`remote:${b}`}>
                      {h.remote}/{b}
                    </NativeSelectOption>
                  ))}
                </NativeSelectOptGroup>
              </NativeSelect>
            </label>
            <label className="grid gap-1">
              <span className="text-[12px] text-muted-foreground">Into</span>
              <NativeSelect className="w-full" value={base} onChange={(e) => setBase(e.target.value)} aria-label="Into branch">
                {onService.map((b) => (
                  <NativeSelectOption key={b} value={b}>
                    {b}
                  </NativeSelectOption>
                ))}
              </NativeSelect>
            </label>
          </div>
          {sameBranch && <p className="text-[12px] text-del">Pick two different branches.</p>}
          {notPushed && (
            <p className="text-[12px] text-muted-foreground">
              {sameNameThere ? `${local!.short} does not track ${h.remote}/${headName} yet` : `${local!.short} is not on ${h.remote} yet`}; it is pushed to {h.remote}/{headName} first and tracks it from then on.
            </p>
          )}
          {unpushed > 0 && (
            <label className="flex items-center gap-2 text-[12.5px]">
              <input type="checkbox" checked={pushFirst} onChange={(e) => setPushFirst(e.target.checked)} />
              Push {unpushed} new {unpushed === 1 ? "commit" : "commits"} to {h.remote}/{headName} first
            </label>
          )}
          <label className="grid gap-1">
            <span className="flex items-center text-[12px] text-muted-foreground">
              Title
              {agent.enabled &&
                (agent.busy ? (
                  <button type="button" className="ml-auto flex items-center gap-1 text-foreground" onClick={agent.stop}>
                    <Spinner className="size-3" /> Stop agent
                  </button>
                ) : (
                  <button type="button" className="ml-auto flex items-center gap-1 text-brand hover:underline disabled:opacity-50" disabled={!headName || !base || sameBranch} onClick={writeWithAgent}>
                    <SparklesIcon className="size-3" /> Write title and description with agent
                  </button>
                ))}
            </span>
            <Input value={title} onChange={(e) => setTitle(e.target.value)} autoFocus />
          </label>
          <label className="grid gap-1">
            <span className="text-[12px] text-muted-foreground">Description</span>
            <Textarea className="min-h-28" value={body} onChange={(e) => setBody(e.target.value)} placeholder="What changes and why (Markdown)" />
          </label>
          <label className="flex items-center gap-2 text-[12.5px]">
            <input type="checkbox" checked={draft} onChange={(e) => setDraft(e.target.checked)} />
            Open as a draft
          </label>
          {!h.connected && (
            <p className="text-[12px] text-muted-foreground">
              {name} is not connected, so it cannot be created from here.{" "}
              <button type="button" className="text-brand hover:underline" onClick={() => setDialog({ kind: "settings", tab: "integrations" })}>
                Connect {name}
              </button>{" "}
              or finish it on {name}&rsquo;s own page.
            </p>
          )}
          <DialogFooter className="mt-1">
            <Button type="button" variant="ghost" className="mr-auto" disabled={!headName || !base || notPushed} onClick={() => openLink(repo, { kind: "newPr", head: headName, base })} title={notPushed ? "Push the branch first" : undefined}>
              <ExternalLinkIcon /> Continue on {name}
            </Button>
            <Button type="button" variant="outline" disabled={busy} onClick={onClose}>
              Cancel
            </Button>
            <Button type="submit" disabled={!h.connected || !head || !base || !title.trim() || sameBranch || busy}>
              {busy ? <Spinner /> : <GitPullRequestIcon />} Create {word}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}
