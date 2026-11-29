import { useEffect, useState } from "react";
import { toast } from "sonner";
import { Toaster } from "@/components/ui/sonner";
import { TooltipProvider } from "@/components/ui/tooltip";
import { TabBar } from "@/components/app/tab-bar";
import { StartScreen } from "@/components/app/start-screen";
import { StatusBar } from "@/components/app/status-bar";
import { DialogHost } from "@/components/app/dialog-host";
import { DropMenuHost } from "@/lib/ref-dnd";
import { TerminalHost } from "@/components/repo/terminal-panel";
import { CommandPalette } from "@/components/app/command-palette";
import { OpLogPanel } from "@/components/app/oplog-panel";
import { WorkspacesView } from "@/components/app/workspaces-view";
import { LaunchpadView } from "@/components/app/launchpad-view";
import { RepoView } from "@/components/repo/repo-view";
import { ErrorBoundary } from "@/components/app/error-boundary";
import { api, errorMessage } from "@/lib/api";
import { wireEvents } from "@/lib/queries";
import { useStore } from "@/lib/store";
import { DEFAULT_THEME, loadTheme, useActiveTheme } from "@/lib/theme";
import { useGlobalShortcuts } from "@/lib/shortcuts";
import { handleOpenRequest } from "@/lib/bridge";
import { useUpdateChecks } from "@/lib/updates";

export function App() {
  const [ready, setReady] = useState(false);
  const tabs = useStore((s) => s.tabs);
  const active = useStore((s) => s.active);
  const home = useStore((s) => s.home);
  const oplogOpen = useStore((s) => s.oplogOpen);
  const scheme = useActiveTheme((s) => s.scheme);
  const toastPosition = useStore((s) => s.settings?.ui.toastPosition ?? "bottom-left");
  const zoom = useStore((s) => s.settings?.ui.zoom);
  useGlobalShortcuts();
  useUpdateChecks(ready);

  useEffect(() => {
    if (zoom !== undefined) api.applyZoom().catch(() => {});
  }, [zoom]);

  useEffect(() => {
    (async () => {
      await wireEvents();
      const st = useStore.getState();
      const [settings, info, log] = await Promise.all([api.getSettings(), api.appInfo(), api.oplog()]);
      st.setSettings(settings);
      st.setAppInfo(info);
      st.setOplog(log);
      loadTheme(settings.themeId).catch((e) => {
        toast.error(`Theme ${settings.themeId} is not available`, { description: `${errorMessage(e)} Using Berserker Dark until you pick another in Settings.` });
        return loadTheme(DEFAULT_THEME);
      });
      const wanted = settings.activeTab;
      for (const tab of settings.openTabs) {
        try {
          const opened = await api.repoOpen(tab);
          st.openTab(opened.key);
        } catch (e) {
          toast.error(`Could not reopen ${tab}`, { description: errorMessage(e) });
        }
      }
      const tabsNow = useStore.getState().tabs;
      const pick = tabsNow.find((t) => t.toLowerCase() === (wanted ?? "").toLowerCase()) ?? tabsNow[0] ?? null;
      st.setActive(pick);
      if (pick) await api.setActiveTab(pick);
      setReady(true);
      const asked = await api.takeOpenRequest();
      if (asked) await handleOpenRequest(asked);
    })().catch((e) => {
      toast.error("Startup failed", { description: errorMessage(e) });
      setReady(true);
    });
  }, []);

  return (
    <TooltipProvider delay={400}>
      <div className="flex h-full flex-col bg-app">
        <TabBar />
        <div className="relative flex min-h-0 flex-1 flex-col">
          {!ready ? null : active && tabs.includes(active) ? (
            <RepoView key={active} repo={active} />
          ) : home === "workspaces" ? (
            <WorkspacesView />
          ) : home === "launchpad" ? (
            <LaunchpadView />
          ) : (
            <StartScreen />
          )}
        </div>
        <ErrorBoundary label="terminal">
          <TerminalHost />
        </ErrorBoundary>
        {oplogOpen && <OpLogPanel />}
        <StatusBar />
      </div>
      <ErrorBoundary label="dialog" onReset={() => useStore.getState().setDialog(null)}>
        <DialogHost />
      </ErrorBoundary>
      <ErrorBoundary label="command palette" onReset={() => useStore.getState().setPaletteOpen(false)}>
        <CommandPalette />
      </ErrorBoundary>
      <DropMenuHost />
      {/* The default, bottom-left, keeps clear of the right-hand panels' primary buttons; offsets clear the status bar and toolbar. */}
      <Toaster theme={scheme} position={toastPosition} offset={{ bottom: 36, top: 104, left: 16, right: 16 }} />
    </TooltipProvider>
  );
}
