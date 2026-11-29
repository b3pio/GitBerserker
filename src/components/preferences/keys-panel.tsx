import { useEffect, useState } from "react";
import { RotateCcwIcon } from "lucide-react";
import { cn } from "cn";
import { Button } from "@/components/ui/button";
import { ACTIONS, bindings, comboFor, conflicts, prettyCombo } from "@/lib/keymap";
import { patchSettings } from "@/lib/settings";
import { setRecordingKeys } from "@/lib/shortcuts";
import { useStore } from "@/lib/store";

/** Every app shortcut, with click-to-record changes. Changes save at once. */
export function KeysPanel() {
  const overrides = useStore((s) => s.settings?.keys ?? {});
  const [recording, setRecording] = useState<string | null>(null);
  const b = bindings(overrides);
  const clash = conflicts(b);

  useEffect(() => {
    setRecordingKeys(!!recording);
    if (!recording) return;
    const onKey = (e: KeyboardEvent) => {
      e.preventDefault();
      e.stopPropagation();
      if (e.key === "Escape") {
        setRecording(null);
        return;
      }
      const combo = comboFor(e);
      if (!combo) return;
      void patchSettings("app", { keys: { [recording]: combo } });
      setRecording(null);
    };
    window.addEventListener("keydown", onKey, true);
    return () => {
      window.removeEventListener("keydown", onKey, true);
      setRecordingKeys(false);
    };
  }, [recording]);

  const groups = [...new Set(ACTIONS.map((a) => a.group))];
  return (
    <div className="grid gap-5">
      <p className="text-[12.5px] text-muted-foreground">Click a shortcut, then press the new keys. Escape cancels. Keys used twice are marked; the first in this list wins.</p>
      {groups.map((g) => (
        <section key={g}>
          <h3 className="mb-1 font-semibold">{g}</h3>
          {ACTIONS.filter((a) => a.group === g).map((a) => {
            const key = b.get(a.id) ?? "";
            const changed = a.id in overrides;
            return (
              <div key={a.id} className="flex items-center gap-3 border-b py-2 last:border-b-0">
                <span className="min-w-0 flex-1">{a.label}</span>
                <button
                  className={cn(
                    "min-w-40 rounded-md border px-2 py-1 text-right font-mono text-[12px]",
                    recording === a.id ? "border-brand text-brand" : "hover:bg-row-hover",
                    clash.has(a.id) && recording !== a.id && "border-conflict text-conflict",
                    !key && "text-muted-foreground",
                  )}
                  onClick={() => setRecording(recording === a.id ? null : a.id)}
                  title={clash.has(a.id) ? "Another action uses these keys" : "Click to change"}
                >
                  {recording === a.id ? "Press the keys…" : key ? prettyCombo(key) : "None"}
                </button>
                <Button size="icon-sm" variant="ghost" title="Back to the default" disabled={!changed} onClick={() => patchSettings("app", { keys: { [a.id]: null } })}>
                  <RotateCcwIcon />
                </Button>
                <Button size="xs" variant="ghost" disabled={!key} onClick={() => patchSettings("app", { keys: { [a.id]: "" } })}>
                  No key
                </Button>
              </div>
            );
          })}
        </section>
      ))}
      <div>
        <Button variant="outline" disabled={Object.keys(overrides).length === 0} onClick={() => patchSettings("app", { keys: null })}>
          Reset all shortcuts
        </Button>
      </div>
    </div>
  );
}
