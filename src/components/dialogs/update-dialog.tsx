import { useState } from "react";
import { toast } from "sonner";
import { DownloadIcon } from "lucide-react";
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Button } from "@/components/ui/button";
import { Spinner } from "@/components/ui/spinner";
import { api, errorMessage } from "@/lib/api";
import { useStore } from "@/lib/store";

export function UpdateDialog({ onClose }: { onClose: () => void }) {
  const update = useStore((s) => s.update);
  const ops = useStore((s) => s.ops);
  const [busy, setBusy] = useState(false);
  if (!update) return null;
  const when = update.date ? new Date(update.date).toLocaleDateString(undefined, { year: "numeric", month: "short", day: "numeric" }) : "";

  const viaPackage = update.package === "deb" || update.package === "rpm";
  const install = async () => {
    setBusy(true);
    try {
      const message = await api.updateInstall();
      if (message) {
        toast.success(message, { duration: 12000 });
        onClose();
      }
    } catch (e) {
      toast.error("The update did not start", { description: errorMessage(e), duration: 9000 });
      setBusy(false);
    }
  };

  return (
    <Dialog open onOpenChange={(o) => !o && !busy && onClose()}>
      <DialogContent className="sm:max-w-lg">
        <DialogHeader>
          <DialogTitle>Update GitBerserker</DialogTitle>
          <DialogDescription>
            Version {update.version}
            {when ? `, published ${when},` : ""} is ready; you have {update.current}.{" "}
            {viaPackage ? `GitBerserker downloads the .${update.package} package and opens it in your software installer.` : "GitBerserker closes, installs it, and opens again."}
          </DialogDescription>
        </DialogHeader>
        {update.notes.trim() && <pre className="selectable max-h-64 overflow-auto rounded-md border bg-app p-3 font-sans text-[12.5px] leading-relaxed whitespace-pre-wrap" data-update-notes>{update.notes.trim()}</pre>}
        {ops.length > 0 && <p className="text-[12px] text-conflict">Still running: {ops.map((o) => o.label).join(", ")}. Updating now stops {ops.length === 1 ? "it" : "them"}.</p>}
        <DialogFooter>
          <Button variant="outline" disabled={busy} onClick={onClose}>
            Later
          </Button>
          <Button disabled={busy} onClick={install}>
            {busy ? <Spinner /> : <DownloadIcon />} {busy ? "Getting the update…" : viaPackage ? "Download and open" : "Update and restart"}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}