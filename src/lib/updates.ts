import { useEffect, useRef } from "react";
import { toast } from "sonner";
import { api, errorMessage } from "./api";
import { useStore } from "./store";
import type { UpdateInfo } from "./types";

const EVERY_GITHUB = 24 * 60 * 60 * 1000;
const EVERY_FOLDER = 30 * 60 * 1000;
const RETRY_AFTER_FAILURE = 60 * 60 * 1000;

/** When to look again after a check: `null` (it failed) retries in an hour, a source that names nothing stops. */
export function nextCheckDelay(info: UpdateInfo | null): number | null {
  if (!info) return RETRY_AFTER_FAILURE;
  if (info.kind === "none") return null;
  return info.kind === "folder" ? EVERY_FOLDER : EVERY_GITHUB;
}

/** Asks the update source once; `manual` reports the outcome either way. */
export async function checkForUpdates(manual = false): Promise<UpdateInfo | null> {
  const st = useStore.getState();
  try {
    const info = await api.updateCheck();
    st.setUpdate(info.available ? info : null);
    if (manual) {
      if (info.kind === "none") toast.info("No update source is set", { description: "Check the source under Preferences, Updates: owner/name of a GitHub repository, or a folder." });
      else if (info.available) toast.success(`GitBerserker ${info.version} is ready`, { action: { label: "Update", onClick: () => useStore.getState().setDialog({ kind: "update" }) } });
      else toast.success(`GitBerserker ${info.current} is the newest version`);
    }
    return info;
  } catch (e) {
    if (manual) toast.error("Could not check for updates", { description: errorMessage(e) });
    return null;
  }
}

/**
 * Looks when GitBerserker starts, then once every 24 hours (half an hour for a folder), while the setting allows;
 * a failed check tries again after an hour, and a new update source starts over.
 */
export function useUpdateChecks(ready: boolean) {
  const check = useStore((s) => s.settings?.update.check ?? false);
  const source = useStore((s) => s.settings?.update.source ?? "");
  const first = useRef(true);
  useEffect(() => {
    if (!ready || !check) return;
    let timer: ReturnType<typeof setTimeout> | undefined;
    let stopped = false;
    const run = async () => {
      const delay = nextCheckDelay(await checkForUpdates());
      if (stopped || delay === null) return;
      timer = setTimeout(run, delay);
    };
    // Typing a source changes it on every key; the check waits until the typing stops.
    timer = setTimeout(() => void run(), first.current ? 0 : 2000);
    first.current = false;
    return () => {
      stopped = true;
      if (timer) clearTimeout(timer);
    };
  }, [ready, check, source]);
}