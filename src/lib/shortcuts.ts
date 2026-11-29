import { useEffect } from "react";
import { useDialogBus } from "./actions";
import { useStore } from "./store";
import { ACTIONS, bindings, comboFor } from "./keymap";

function typing(e: KeyboardEvent) {
  const t = e.target as HTMLElement | null;
  return !!t && (t.tagName === "INPUT" || t.tagName === "TEXTAREA" || t.isContentEditable || !!t.closest(".cm-editor") || !!t.closest(".xterm"));
}

/** While the shortcut editor records a new key, nothing else may react to it. */
let recording = false;
export const setRecordingKeys = (on: boolean) => {
  recording = on;
};

/** A dialog, alert or the palette is open: the repository behind it must not change under the user. */
function modalOpen() {
  const s = useStore.getState();
  const bus = useDialogBus.getState();
  return !!s.dialog || s.paletteOpen || !!bus.confirm || !!bus.prompt || !!document.querySelector('[data-slot="dialog-content"], [data-slot="alert-dialog-content"]');
}

/** Keys that still work over a dialog; the palette key closes the palette itself. */
const OVER_DIALOGS = ["zoomIn", "zoomOut", "zoomReset"];

export function useGlobalShortcuts() {
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (recording) return;
      const s = useStore.getState();
      const repo = s.active;
      const modal = modalOpen();
      const combo = comboFor(e);
      if (combo) {
        const b = bindings(s.settings?.keys);
        const action = ACTIONS.find((a) => b.get(a.id) === combo);
        // The terminal keeps every key except the few that leave it.
        const inTerminal = !!(e.target as HTMLElement | null)?.closest?.(".xterm");
        const allowed = !modal || OVER_DIALOGS.includes(action?.id ?? "") || (action?.id === "palette" && s.paletteOpen && !s.dialog);
        if (action && allowed && (!action.needsRepo || repo) && (action.whileTyping || !typing(e)) && (!inTerminal || ["terminal", "palette", "nextTab", "prevTab"].includes(action.id))) {
          e.preventDefault();
          action.run(repo);
          return;
        }
      }
      if (e.key === "Escape" && repo && !typing(e) && !modal) {
        const ui = s.ui[repo];
        if (ui && ui.center.kind !== "graph") s.setCenter(repo, { kind: "graph" });
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);
}
