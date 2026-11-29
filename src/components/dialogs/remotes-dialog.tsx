import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { Trash2Icon } from "lucide-react";
import { Dialog, DialogContent, DialogDescription, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { api } from "@/lib/api";
import { confirmAction, run } from "@/lib/actions";

export function RemotesDialog({ repo, onClose }: { repo: string; onClose: () => void }) {
  const refs = useQuery({ queryKey: ["refs", repo], queryFn: () => api.refs(repo) });
  const [name, setName] = useState("");
  const [url, setUrl] = useState("");
  const [edits, setEdits] = useState<Record<string, string>>({});

  return (
    <Dialog open onOpenChange={(o) => !o && onClose()}>
      <DialogContent className="sm:max-w-2xl">
        <DialogHeader>
          <DialogTitle>Remotes</DialogTitle>
          <DialogDescription>Where fetch, pull and push go.</DialogDescription>
        </DialogHeader>
        <ul className="flex flex-col gap-2">
          {(refs.data?.remotes ?? []).map((r) => (
            <li key={r.name} className="flex items-center gap-2">
              <span className="w-24 shrink-0 truncate font-semibold">{r.name}</span>
              <Input className="font-mono" value={edits[r.name] ?? r.fetchUrl ?? ""} onChange={(e) => setEdits({ ...edits, [r.name]: e.target.value })} />
              <Button
                size="sm"
                variant="outline"
                disabled={edits[r.name] === undefined || edits[r.name] === r.fetchUrl}
                onClick={() => run(repo, "Change URL", () => api.remoteSetUrl(repo, r.name, edits[r.name], false), { success: `Updated ${r.name}`, parts: ["refs"] })}
              >
                Save
              </Button>
              <Button
                size="icon-sm"
                variant="ghost"
                title="Remove remote"
                onClick={async () => {
                  const c = await confirmAction({ title: `Remove remote ${r.name}?`, body: "Its remote-tracking branches go with it.", confirm: "Remove", destructive: true });
                  if (c.ok) await run(repo, "Remove remote", () => api.remoteRemove(repo, r.name), { parts: ["refs", "graph"] });
                }}
              >
                <Trash2Icon />
              </Button>
            </li>
          ))}
        </ul>
        <form
          className="flex items-center gap-2 border-t pt-3"
          onSubmit={async (e) => {
            e.preventDefault();
            const ok = await run(repo, "Add remote", () => api.remoteAdd(repo, name.trim(), url.trim()), { success: `Added ${name}`, parts: ["refs"] });
            if (ok !== undefined) {
              setName("");
              setUrl("");
            }
          }}
        >
          <Input className="w-28 font-mono" placeholder="name" value={name} onChange={(e) => setName(e.target.value)} />
          <Input className="font-mono" placeholder="https://… or git@…" value={url} onChange={(e) => setUrl(e.target.value)} />
          <Button type="submit" disabled={!name.trim() || !url.trim()}>
            Add
          </Button>
        </form>
      </DialogContent>
    </Dialog>
  );
}
