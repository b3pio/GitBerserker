import { writeText } from "@tauri-apps/plugin-clipboard-manager";
import { toast } from "sonner";
import { CopyIcon } from "lucide-react";
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Button } from "@/components/ui/button";
import { AGENT_NAMES } from "@/lib/agent";
import { useStore } from "@/lib/store";

/** The agent's answer, as it came; nothing in the repository changes. */
export function AgentAnswerDialog({ title, text, onClose }: { title: string; text: string; onClose: () => void }) {
  const provider = useStore((s) => s.settings?.agent.provider ?? "claude");
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()}>
      <DialogContent className="sm:max-w-2xl">
        <DialogHeader>
          <DialogTitle>{title}</DialogTitle>
          <DialogDescription>From your agent, {AGENT_NAMES[provider]}.</DialogDescription>
        </DialogHeader>
        <pre className="selectable max-h-[60vh] overflow-auto rounded-md border bg-app p-3 font-sans text-[13px] leading-relaxed whitespace-pre-wrap" data-agent-answer>
          {text}
        </pre>
        <DialogFooter>
          <Button
            variant="outline"
            onClick={async () => {
              await writeText(text);
              toast.success("Copied the answer");
            }}
          >
            <CopyIcon /> Copy
          </Button>
          <Button onClick={onClose}>Close</Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
