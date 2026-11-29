import { useUi } from "@/lib/store";
import { WipPanel } from "./wip-panel";
import { CommitPanel } from "./commit-panel";
import { ComparePanel } from "./compare-panel";

export function RightPanel({ repo }: { repo: string }) {
  const ui = useUi(repo);
  return (
    <div className="flex h-full flex-col bg-panel">
      {ui.selectedKind === "wip" ? (
        <WipPanel repo={repo} />
      ) : ui.compare ? (
        <ComparePanel key={`${ui.selected}:${ui.compare}`} repo={repo} a={ui.selected} b={ui.compare} />
      ) : (
        <CommitPanel key={ui.selected} repo={repo} sha={ui.selected} isStash={ui.selectedKind === "stash"} />
      )}
    </div>
  );
}
