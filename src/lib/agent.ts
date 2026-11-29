import { useRef, useState } from "react";
import { toast } from "sonner";
import { api, errorMessage } from "./api";
import { useStore } from "./store";
import type { AgentProvider, AgentTask } from "./types";

export const AGENT_NAMES: Record<AgentProvider, string> = {
  claude: "Claude Code",
  codex: "Codex CLI",
  opencode: "OpenCode",
  copilot: "Copilot CLI",
  ollama: "Ollama",
};

let nextRequest = 0;

/**
 * Asks the agent chosen under Preferences, Agent Integrations. One question at a time per caller; `stop` ends
 * this caller's question only, so another panel's question keeps running (the status bar shows each one).
 */
export function useAgent(repo: string) {
  const enabled = useStore((s) => s.settings?.agent.enabled ?? false);
  const [busy, setBusy] = useState(false);
  const running = useRef(new Set<string>());

  const ask = async (task: AgentTask): Promise<string | undefined> => {
    const request = `agent-${Date.now()}-${++nextRequest}`;
    running.current.add(request);
    setBusy(true);
    try {
      return await api.agentAsk(repo, task, request);
    } catch (e) {
      const message = errorMessage(e);
      if (message !== "stopped") toast.error("The agent did not answer", { description: message, duration: 9000 });
      return undefined;
    } finally {
      running.current.delete(request);
      setBusy(running.current.size > 0);
    }
  };

  const stop = () => {
    for (const request of running.current) void api.agentStop(request);
  };

  return { enabled, busy, ask, stop };
}

export const showAnswer = (title: string, text: string) => useStore.getState().setDialog({ kind: "agent-answer", title, text });
