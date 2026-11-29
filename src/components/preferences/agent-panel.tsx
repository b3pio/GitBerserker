import { useEffect, useRef, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { PlugZapIcon } from "lucide-react";
import { Button } from "@/components/ui/button";
import { NativeSelect, NativeSelectOption } from "@/components/ui/native-select";
import { Spinner } from "@/components/ui/spinner";
import { AGENT_NAMES } from "@/lib/agent";
import { errorMessage, api } from "@/lib/api";
import { setSetting } from "@/lib/settings";
import { useStore } from "@/lib/store";
import type { AgentSettings } from "@/lib/types";

const where = (a: AgentSettings) => (a.provider === "ollama" ? a.ollama.address : a[a.provider].path);

/** What the agent buttons send, and to whom. */
export function AgentPanel() {
  const a = useStore((s) => s.settings?.agent);
  if (!a) return null;
  const name = AGENT_NAMES[a.provider];
  return (
    <p className="mb-2 text-[12px] text-muted-foreground">
      GitBerserker has no AI service of its own. The agent buttons ask the agent you choose here, once per press, with the changes, commit or conflict you asked about and nothing else;
      nothing is sent until you press one.{" "}
      {a.provider === "ollama" ? "Ollama answers on this computer, or at the address you give it." : `${name} runs with your own login and sends that to its service.`}
    </p>
  );
}

function OllamaModel({ a }: { a: AgentSettings }) {
  const models = useQuery({ queryKey: ["agent-models", a.ollama.address], queryFn: api.agentModels, retry: false });
  const list = models.data ?? [];
  const current = a.ollama.model;
  const options = current && !list.includes(current) ? [current, ...list] : list;
  return (
    <div className="grid grid-cols-[minmax(0,1fr)_minmax(0,18rem)] items-center gap-6 border-b py-3">
      <div className="min-w-0">
        <div className="font-medium">Model</div>
        <div className={models.error ? "text-[12px] text-del" : "text-[12px] text-muted-foreground"}>
          {models.isLoading ? "Asking Ollama for its models…" : models.error ? errorMessage(models.error) : list.length ? "The models Ollama has pulled." : "Ollama has no models yet; pull one with ollama pull."}
        </div>
      </div>
      <div className="flex min-w-0 items-center justify-end gap-2">
        <NativeSelect value={current} onChange={(e) => void setSetting("app", "agent.ollama.model", e.target.value)} aria-label="Ollama model">
          <NativeSelectOption value="">First model listed</NativeSelectOption>
          {options.map((m) => (
            <NativeSelectOption key={m} value={m}>
              {m}
            </NativeSelectOption>
          ))}
        </NativeSelect>
        <Button variant="outline" onClick={() => void models.refetch()}>
          Refresh
        </Button>
      </div>
    </div>
  );
}

/** Where the chosen agent was found, and a Test that asks it for one word. */
export function AgentStatus() {
  const a = useStore((s) => s.settings?.agent);
  const provider = a?.provider;
  const info = useQuery({ queryKey: ["agent-info", provider, a ? where(a) : ""], queryFn: api.agentInfo, enabled: !!a?.enabled, retry: false });
  const [test, setTest] = useState<{ ok?: boolean; text?: string }>({});
  const [testing, setTesting] = useState(false);
  const shown = useRef(provider);
  useEffect(() => {
    shown.current = provider;
    setTest({});
  }, [provider]);
  if (!a?.enabled) return null;
  const name = AGENT_NAMES[a.provider];

  const runTest = async () => {
    const asked = a.provider;
    setTesting(true);
    setTest({});
    let result: { ok: boolean; text: string };
    try {
      result = { ok: true, text: await api.agentTest() };
    } catch (e) {
      result = { ok: false, text: errorMessage(e) };
    } finally {
      setTesting(false);
    }
    // An answer from the agent chosen before a switch is not this agent's answer.
    if (shown.current === asked) setTest(result);
  };

  return (
    <section className="mt-1 grid gap-2 text-[12px]">
      {a.provider === "ollama" && <OllamaModel a={a} />}
      <p className={info.error ? "text-del" : "text-muted-foreground"}>
        {info.isLoading ? `Looking for ${name}…` : info.error ? errorMessage(info.error) : info.data ? <>Using {info.data.version || name} at <span className="font-mono break-all">{info.data.path}</span>.</> : null}
      </p>
      <div className="flex items-start gap-3">
        <Button variant="outline" disabled={testing} onClick={runTest}>
          {testing ? <Spinner /> : <PlugZapIcon />} Test {name}
        </Button>
        {test.text !== undefined && (
          <p className={test.ok ? "min-w-0 pt-1.5 text-foreground" : "min-w-0 pt-1.5 text-del"} data-agent-test>
            {test.ok ? <>Answered: {test.text}</> : test.text}
          </p>
        )}
      </div>
    </section>
  );
}
