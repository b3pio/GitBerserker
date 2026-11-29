import { useState } from "react";
import { RefreshCwIcon } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Spinner } from "@/components/ui/spinner";
import { checkForUpdates } from "@/lib/updates";
import { useStore } from "@/lib/store";
import type { UpdateInfo } from "@/lib/types";

/** The running version, and a check on demand. */
export function UpdatesPanel() {
  const version = useStore((s) => s.appInfo?.version ?? "");
  const [busy, setBusy] = useState(false);
  const [last, setLast] = useState<UpdateInfo | null>(null);
  return (
    <div className="mb-2 grid gap-2 text-[12px]">
      <p className="text-muted-foreground">
        GitBerserker {version}. Updates come from the public releases on GitHub: one request to GitHub when it looks, with no account or token needed. A private repository named below uses
        your GitHub connection. Nothing else is sent.
      </p>
      <div className="flex items-center gap-3">
        <Button
          variant="outline"
          disabled={busy}
          onClick={async () => {
            setBusy(true);
            setLast(await checkForUpdates(true));
            setBusy(false);
          }}
        >
          {busy ? <Spinner /> : <RefreshCwIcon />} Check now
        </Button>
        {last && (
          <span className="text-muted-foreground" data-update-result>
            {last.kind === "none" ? "No source set." : last.available ? `${last.version} is ready.` : last.version ? `Newest published: ${last.version}.` : "Nothing published yet."}
          </span>
        )}
      </div>
    </div>
  );
}