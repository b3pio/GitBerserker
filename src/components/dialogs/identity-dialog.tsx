import { useEffect, useState } from "react";
import { CheckIcon, PlusIcon } from "lucide-react";
import { cn } from "cn";
import { Dialog, DialogContent, DialogDescription, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { api } from "@/lib/api";
import { run } from "@/lib/actions";
import { useIdentity } from "@/lib/queries";
import { createProfile } from "@/lib/settings";
import { useStore } from "@/lib/store";
import type { Profile } from "@/lib/types";

/** Profiles carry an author identity; applying one writes user.name/email (and signing key) into this repository only. */
export function IdentityDialog({ repo, onClose }: { repo: string; onClose: () => void }) {
  const settings = useStore((s) => s.settings);
  const setDialog = useStore((s) => s.setDialog);
  const current = useIdentity(repo);
  const [draft, setDraft] = useState({ label: "", userName: "", userEmail: "", signingKey: "" });

  useEffect(() => {
    if (current.data && !draft.userName && !draft.userEmail) setDraft((d) => ({ ...d, userName: current.data.name, userEmail: current.data.email }));
  }, [current.data]);

  const profiles = (settings?.profiles ?? []).filter((p) => p.userName && p.userEmail);
  const apply = (p: Profile) =>
    run(repo, "Set identity", () => api.setIdentity(repo, { name: p.userName, email: p.userEmail, signingKey: p.signingKey || null }), {
      success: `Commits here now use ${p.userName} <${p.userEmail}>`,
      parts: ["identity"],
    });
  const isCurrent = (p: Profile) => current.data?.name === p.userName && current.data?.email === p.userEmail;

  return (
    <Dialog open onOpenChange={(o) => !o && onClose()}>
      <DialogContent className="sm:max-w-xl">
        <DialogHeader>
          <DialogTitle>Commit identity</DialogTitle>
          <DialogDescription>
            This repository commits as <span className="text-foreground">{current.data?.name || "(no name)"}</span>{" "}
            <span className="font-mono text-foreground">&lt;{current.data?.email || "no email"}&gt;</span>. Profiles switch it per repository.
          </DialogDescription>
        </DialogHeader>
        <ul className="flex flex-col">
          {profiles.length === 0 && <li className="text-muted-foreground">No profile has an identity yet. Add one below.</li>}
          {profiles.map((p) => (
            <li key={p.id} className={cn("flex items-center gap-3 rounded-md px-2 py-1.5", isCurrent(p) && "bg-row-selected")}>
              <div className="min-w-0 flex-1">
                <div className="font-semibold">{p.name}</div>
                <div className="truncate font-mono text-[11.5px] text-muted-foreground">
                  {p.userName} &lt;{p.userEmail}&gt;{p.signingKey ? `, signs with ${p.signingKey}` : ""}
                </div>
              </div>
              {isCurrent(p) ? (
                <span className="flex items-center gap-1 text-brand">
                  <CheckIcon className="size-3.5" /> In use
                </span>
              ) : (
                <Button size="sm" variant="outline" onClick={() => apply(p)}>
                  Use here
                </Button>
              )}
            </li>
          ))}
        </ul>
        <div className="grid gap-2 rounded-md border p-3">
          <span className="font-semibold">New profile</span>
          <div className="grid grid-cols-2 gap-2">
            <Input placeholder="Profile name, e.g. Work" value={draft.label} onChange={(e) => setDraft({ ...draft, label: e.target.value })} />
            <Input placeholder="Author name" value={draft.userName} onChange={(e) => setDraft({ ...draft, userName: e.target.value })} />
            <Input className="font-mono" placeholder="Email" value={draft.userEmail} onChange={(e) => setDraft({ ...draft, userEmail: e.target.value })} />
            <Input className="font-mono" placeholder="Signing key (optional)" value={draft.signingKey} onChange={(e) => setDraft({ ...draft, signingKey: e.target.value })} />
          </div>
          <div className="flex items-center justify-between">
            <Button variant="link" className="px-0" onClick={() => setDialog({ kind: "settings", tab: "profiles" })}>
              Manage profiles
            </Button>
            <Button
              disabled={!draft.userName.trim() || !draft.userEmail.trim()}
              onClick={async () => {
                const { label, ...identity } = draft;
                if (await createProfile(label.trim() || identity.userName.trim(), identity)) setDraft({ label: "", userName: "", userEmail: "", signingKey: "" });
              }}
            >
              <PlusIcon /> Save profile
            </Button>
          </div>
        </div>
      </DialogContent>
    </Dialog>
  );
}
