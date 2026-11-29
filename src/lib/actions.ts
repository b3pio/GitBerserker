import { toast } from "sonner";
import { create } from "zustand";
import { errorMessage } from "./api";
import { invalidate, type Part } from "./queries";
import { setLeavePrompt, useStore } from "./store";
import type { OpOutcome } from "./types";

interface RunOptions {
  success?: string | null | ((r: unknown) => string | null);
  parts?: Part[];
  quiet?: boolean;
}

/** Runs a repository action: toast on failure (with git's own words), refresh afterwards. */
export async function run<R>(repo: string, label: string, fn: () => Promise<R>, opts: RunOptions = {}): Promise<R | undefined> {
  try {
    const r = await fn();
    const outcome = r as unknown as OpOutcome | undefined;
    if (outcome && typeof outcome === "object" && "conflicts" in outcome && outcome.conflicts) {
      toast.warning(outcome.message, { description: "Resolve the conflicted files, then continue." });
    } else if (!opts.quiet) {
      const msg = typeof opts.success === "function" ? opts.success(r) : opts.success;
      if (msg) toast.success(msg);
    }
    return r;
  } catch (e) {
    const message = errorMessage(e);
    const stderr = (e as { stderr?: string | null })?.stderr;
    toast.error(label + " failed", {
      description: (stderr && stderr.trim() ? stderr.trim() : message).slice(0, 600),
      duration: 9000,
    });
    return undefined;
  } finally {
    await invalidate(repo, opts.parts);
  }
}

// ---------------------------------------------------------------- confirm / prompt dialogs

interface ConfirmRequest {
  title: string;
  body?: string;
  confirm: string;
  destructive?: boolean;
  checkbox?: string;
  resolve: (v: { ok: boolean; checked: boolean }) => void;
}

interface PromptRequest {
  title: string;
  body?: string;
  label: string;
  initial: string;
  confirm: string;
  validate?: (v: string) => string | null;
  resolve: (v: string | null) => void;
}

interface DialogBus {
  confirm: ConfirmRequest | null;
  prompt: PromptRequest | null;
  set: (p: Partial<DialogBus>) => void;
}

export const useDialogBus = create<DialogBus>((set) => ({ confirm: null, prompt: null, set: (p) => set(p) }));

export function confirmAction(o: Omit<ConfirmRequest, "resolve">): Promise<{ ok: boolean; checked: boolean }> {
  const skip = !(useStore.getState().settings?.confirmDestructive ?? true) && !o.checkbox;
  if (skip) return Promise.resolve({ ok: true, checked: false });
  return new Promise((resolve) => useDialogBus.getState().set({ confirm: { ...o, resolve } }));
}

export function promptText(o: Omit<PromptRequest, "resolve">): Promise<string | null> {
  return new Promise((resolve) => useDialogBus.getState().set({ prompt: { ...o, resolve } }));
}

setLeavePrompt(async (d) => {
  const name = d.path.split("/").pop() ?? d.path;
  const what = d.view === "edit" ? `Leave ${name} without saving?` : `Leave the resolution of ${name}?`;
  const body = d.view === "edit" ? "Your edits here will be lost." : "Your edits to the output will be lost.";
  return (await confirmAction({ title: what, body, confirm: "Leave", destructive: true })).ok;
});
