import { useEffect, useRef } from "react";
import { usePanelRef } from "react-resizable-panels";
import { ResizableHandle, ResizablePanel, ResizablePanelGroup } from "@/components/ui/resizable";
import { qc } from "@/lib/queries";
import { patchSettings, useProfile, useRepoSettings } from "@/lib/settings";
import { useStore, useUi } from "@/lib/store";
import { ErrorBoundary } from "@/components/app/error-boundary";
import { Toolbar } from "./toolbar";
import { StateBanner } from "./state-banner";
import { Sidebar } from "./sidebar";
import { GraphView } from "./graph-view";
import { RightPanel } from "./right-panel";
import { DiffView } from "./diff-view";
import { ConflictView } from "./conflict-view";
import { RebaseView } from "./rebase-view";
import { ComposerView } from "./composer-view";
import { PredictView } from "./predict-view";
import { HistoryView, BlameView } from "./history-view";
import { EditView } from "./edit-view";

function Center({ repo }: { repo: string }) {
  const ui = useUi(repo);
  const c = ui.center;
  switch (c.kind) {
    case "diff":
      return <DiffView repo={repo} source={c.source} />;
    case "conflict":
      return <ConflictView key={c.path} repo={repo} path={c.path} code={c.code} />;
    case "rebase":
      return <RebaseView repo={repo} base={c.base} />;
    case "compose":
      return <ComposerView repo={repo} />;
    case "predict":
      return <PredictView repo={repo} />;
    case "history":
      return <HistoryView repo={repo} path={c.path} />;
    case "blame":
      return <BlameView repo={repo} path={c.path} rev={c.rev} />;
    case "edit":
      return <EditView key={c.path} repo={repo} path={c.path} />;
    default:
      return <GraphView repo={repo} />;
  }
}

/** Contents read through the repository's encoding are read again when it changes. */
function useEncodingRefresh(repo: string) {
  const encoding = useRepoSettings(repo).encoding.defaultEncoding;
  const seen = useRef(encoding);
  useEffect(() => {
    if (seen.current === encoding) return;
    seen.current = encoding;
    void qc.invalidateQueries({ predicate: (q) => q.queryKey[1] === repo && ["diff", "blame", "worktree-file"].includes(q.queryKey[0] as string) });
  }, [repo, encoding]);
}

export function RepoView({ repo }: { repo: string }) {
  const ui = useUi(repo);
  const setCenter = useStore((s) => s.setCenter);
  const wide = ui.center.kind === "rebase" || ui.center.kind === "compose" || ui.center.kind === "predict";
  const layout = useProfile()?.layout;
  const sidebarRef = usePanelRef();
  const rightRef = usePanelRef();
  useEncodingRefresh(repo);
  useEffect(() => {
    if (layout?.sidebarCollapsed) sidebarRef.current?.collapse();
  }, []);

  const saveLayout = (_: unknown, meta: { isUserInteraction: boolean }) => {
    if (!meta.isUserInteraction || !layout) return;
    const side = sidebarRef.current;
    const right = rightRef.current;
    const collapsed = !!side?.isCollapsed();
    const next = {
      sidebarCollapsed: collapsed,
      sidebarWidth: side && !collapsed ? Math.round(side.getSize().inPixels) : layout.sidebarWidth,
      rightWidth: right ? Math.round(right.getSize().inPixels) : layout.rightWidth,
    };
    if (next.sidebarCollapsed !== layout.sidebarCollapsed || Math.abs(next.sidebarWidth - layout.sidebarWidth) > 1 || Math.abs(next.rightWidth - layout.rightWidth) > 1) {
      void patchSettings("profile", { layout: next });
    }
  };
  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <ErrorBoundary label="toolbar">
        <Toolbar repo={repo} />
        <StateBanner repo={repo} />
      </ErrorBoundary>
      <ResizablePanelGroup orientation="horizontal" className="min-h-0 flex-1" onLayoutChanged={saveLayout}>
        <ResizablePanel id="sidebar" panelRef={sidebarRef} defaultSize={layout?.sidebarWidth ?? 248} minSize={170} maxSize={480} collapsible>
          <ErrorBoundary label="sidebar">
            <Sidebar repo={repo} />
          </ErrorBoundary>
        </ResizablePanel>
        <ResizableHandle />
        <ResizablePanel id="center" minSize={420}>
          <div className="flex h-full min-w-0 flex-col">
            <ErrorBoundary key={ui.center.kind} label="view" onReset={() => setCenter(repo, { kind: "graph" })}>
              <Center repo={repo} />
            </ErrorBoundary>
          </div>
        </ResizablePanel>
        {!wide && (
          <>
            <ResizableHandle />
            <ResizablePanel id="right" panelRef={rightRef} defaultSize={layout?.rightWidth ?? 380} minSize={300} maxSize={720}>
              <ErrorBoundary key={ui.selected} label="side panel">
                <RightPanel repo={repo} />
              </ErrorBoundary>
            </ResizablePanel>
          </>
        )}
      </ResizablePanelGroup>
    </div>
  );
}
