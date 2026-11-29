import { useEffect, useState } from "react";
import { CheckIcon, CopyIcon, PlusIcon, Trash2Icon } from "lucide-react";
import { cn } from "cn";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { confirmAction } from "@/lib/actions";
import { profileOp } from "@/lib/settings";
import { useStore } from "@/lib/store";
import type { Profile } from "@/lib/types";

function Field({ label, value, onCommit, mono, placeholder }: { label: string; value: string; onCommit: (v: string) => void; mono?: boolean; placeholder?: string }) {
  const [draft, setDraft] = useState(value);
  useEffect(() => setDraft(value), [value]);
  const commit = () => draft.trim() !== value && onCommit(draft.trim());
  return (
    <label className="grid gap-1">
      <span className="text-[11.5px] text-muted-foreground">{label}</span>
      <Input className={cn(mono && "font-mono")} value={draft} placeholder={placeholder} onChange={(e) => setDraft(e.target.value)} onBlur={commit} onKeyDown={(e) => e.key === "Enter" && commit()} />
    </label>
  );
}

function ProfileCard({ p, active, only }: { p: Profile; active: boolean; only: boolean }) {
  const update = (patch: { name?: string; userName?: string; userEmail?: string; signingKey?: string }) => profileOp({ kind: "update", id: p.id, ...patch });
  const remove = async () => {
    const c = await confirmAction({ title: `Delete the profile “${p.name}”?`, body: active ? "It is in use; the first remaining profile takes over." : undefined, confirm: "Delete", destructive: true });
    if (c.ok) await profileOp({ kind: "delete", id: p.id });
  };
  return (
    <div className={cn("rounded-lg border p-3", active && "border-brand/60")}>
      <div className="mb-2 flex items-center gap-2">
        {active ? (
          <span className="flex items-center gap-1 text-[12px] font-medium text-brand">
            <CheckIcon className="size-3.5" /> In use
          </span>
        ) : (
          <Button size="sm" variant="outline" onClick={() => profileOp({ kind: "switch", id: p.id })}>
            Switch to this profile
          </Button>
        )}
        <div className="ml-auto flex gap-1">
          <Button size="icon-sm" variant="ghost" title="Duplicate" onClick={() => profileOp({ kind: "duplicate", id: p.id })}>
            <CopyIcon />
          </Button>
          <Button size="icon-sm" variant="ghost" title={only ? "The last profile cannot be deleted" : "Delete"} disabled={only} onClick={remove}>
            <Trash2Icon />
          </Button>
        </div>
      </div>
      <div className="grid grid-cols-2 gap-2">
        <Field label="Profile name" value={p.name} onCommit={(name) => name && update({ name })} />
        <Field label="Author name" value={p.userName} placeholder="Not set" onCommit={(userName) => update({ userName })} />
        <Field label="Author email" mono value={p.userEmail} placeholder="Not set" onCommit={(userEmail) => update({ userEmail })} />
        <Field label="Signing key" mono value={p.signingKey ?? ""} placeholder="None" onCommit={(signingKey) => update({ signingKey })} />
      </div>
    </div>
  );
}

export function ProfilesPanel() {
  const settings = useStore((s) => s.settings)!;
  const [name, setName] = useState("");
  const [copy, setCopy] = useState(true);
  const create = async () => {
    if (await profileOp({ kind: "create", name: name.trim(), copySettings: copy })) setName("");
  };
  return (
    <div className="grid gap-3">
      <p className="text-[12.5px] text-muted-foreground">
        Each profile keeps its own external tools, start-up choices and last-used folders, plus an author identity that the Identity button applies to a repository. Switching profiles takes effect at once.
      </p>
      {settings.profiles.map((p) => (
        <ProfileCard key={p.id} p={p} active={p.id === settings.activeProfile} only={settings.profiles.length === 1} />
      ))}
      <form
        className="flex flex-wrap items-center gap-2 rounded-lg border border-dashed p-3"
        onSubmit={(e) => {
          e.preventDefault();
          if (name.trim()) void create();
        }}
      >
        <Input className="w-56" placeholder="New profile name" value={name} onChange={(e) => setName(e.target.value)} />
        <label className="flex items-center gap-1.5 text-[12.5px]">
          <input type="checkbox" checked={copy} onChange={(e) => setCopy(e.target.checked)} /> Start from the current profile's settings
        </label>
        <Button type="submit" className="ml-auto" disabled={!name.trim()}>
          <PlusIcon /> Add profile
        </Button>
      </form>
    </div>
  );
}
