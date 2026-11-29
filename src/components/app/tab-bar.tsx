import { DownloadIcon, PlusIcon, Redo2Icon, SearchIcon, SettingsIcon, Undo2Icon, XIcon } from "lucide-react";
import { cn } from "cn";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuSeparator, DropdownMenuShortcut, DropdownMenuTrigger } from "@/components/ui/dropdown-menu";
import { useStore } from "@/lib/store";
import { useUndo } from "@/lib/queries";
import { bindings, prettyCombo } from "@/lib/keymap";
import { activateTab, closeTab, openRepo, redo, undo } from "@/lib/repo-actions";
import { WindowControls } from "./window-controls";

/** The app's main menu, in the title bar. */
function FileMenu() {
  const setDialog = useStore((s) => s.setDialog);
  const setHome = useStore((s) => s.setHome);
  const keys = bindings(useStore((s) => s.settings?.keys));
  const key = (id: string) => (keys.get(id) ? <DropdownMenuShortcut>{prettyCombo(keys.get(id)!)}</DropdownMenuShortcut> : null);
  const home = (h: "workspaces" | "launchpad") => {
    setHome(h);
    activateTab(null);
  };
  return (
    <DropdownMenu>
      <DropdownMenuTrigger render={<button className="flex shrink-0 items-center px-2.5 text-[12.5px] text-muted-foreground hover:bg-row-hover hover:text-foreground aria-expanded:bg-row-hover aria-expanded:text-foreground" />}>
        File
      </DropdownMenuTrigger>
      <DropdownMenuContent className="min-w-60">
        <DropdownMenuItem onClick={() => setDialog({ kind: "init" })}>New repository…</DropdownMenuItem>
        <DropdownMenuItem onClick={() => openRepo()}>
          Open repository…{key("openRepo")}
        </DropdownMenuItem>
        <DropdownMenuItem onClick={() => setDialog({ kind: "clone" })}>Clone repository…</DropdownMenuItem>
        <DropdownMenuSeparator />
        <DropdownMenuItem onClick={() => home("workspaces")}>Workspaces</DropdownMenuItem>
        <DropdownMenuItem onClick={() => home("launchpad")}>Launchpad</DropdownMenuItem>
        <DropdownMenuSeparator />
        <DropdownMenuItem onClick={() => setDialog({ kind: "settings" })}>
          Preferences…{key("preferences")}
        </DropdownMenuItem>
      </DropdownMenuContent>
    </DropdownMenu>
  );
}

function tabName(key: string) {
  const parts = key.split(/[\\/]/).filter(Boolean);
  return parts[parts.length - 1] ?? key;
}

function UndoPill({ repo }: { repo: string }) {
  const { data } = useUndo(repo);
  return (
    <div className="flex items-center gap-0.5">
      <Tooltip>
        <TooltipTrigger
          render={
            <button
              className="flex h-7 max-w-64 items-center gap-1.5 rounded-md px-2 text-muted-foreground hover:bg-row-hover hover:text-foreground disabled:opacity-40"
              disabled={!data?.undoId}
              onClick={() => undo(repo)}
            />
          }
        >
          <Undo2Icon className="size-3.5 shrink-0" />
          <span className="truncate">{data?.undo ?? "Undo"}</span>
        </TooltipTrigger>
        <TooltipContent>Undo (Ctrl+Z)</TooltipContent>
      </Tooltip>
      {data?.redoId && (
        <Tooltip>
          <TooltipTrigger render={<button className="flex h-7 items-center rounded-md px-1.5 text-muted-foreground hover:bg-row-hover hover:text-foreground" onClick={() => redo(repo)} />}>
            <Redo2Icon className="size-3.5" />
          </TooltipTrigger>
          <TooltipContent>Redo {data.redo} (Ctrl+Shift+Z)</TooltipContent>
        </Tooltip>
      )}
    </div>
  );
}

export function TabBar() {
  const tabs = useStore((s) => s.tabs);
  const active = useStore((s) => s.active);
  const setPaletteOpen = useStore((s) => s.setPaletteOpen);
  const setDialog = useStore((s) => s.setDialog);
  const setHome = useStore((s) => s.setHome);
  const update = useStore((s) => s.update);

  // The window's title bar: empty parts move the window (double-click maximises), and it stays above dialogs so
  // the window can always be moved, minimised or closed.
  return (
    <div className="relative z-[45] flex h-10 shrink-0 items-stretch gap-1 border-b bg-toolbar select-none" data-titlebar data-tauri-drag-region>
      <button
        className="flex w-11 shrink-0 items-center justify-center hover:bg-row-hover"
        title="Start page"
        onClick={() => {
          setHome("start");
          activateTab(null);
        }}
      >
        <img src="/logo.svg" alt="GitBerserker" className="size-10 object-contain" draggable={false} />
      </button>
      <FileMenu />
      <div className="flex min-w-0 items-stretch overflow-x-auto">
        {tabs.map((t) => (
          <div
            key={t}
            className={cn(
              "group relative flex max-w-56 min-w-28 cursor-default items-center gap-2 border-r px-3 text-[12.5px]",
              t === active ? "bg-app text-foreground" : "text-muted-foreground hover:bg-row-hover hover:text-foreground",
            )}
            title={t}
            onMouseDown={(e) => {
              if (e.button === 1) {
                e.preventDefault();
                closeTab(t);
              }
            }}
            onClick={() => activateTab(t)}
          >
            {t === active && <span className="absolute inset-x-0 bottom-0 h-0.5 bg-brand" />}
            <span className="truncate font-medium">{tabName(t)}</span>
            <button
              className="ml-auto rounded p-0.5 opacity-0 group-hover:opacity-70 hover:bg-row-hover hover:opacity-100"
              onClick={(e) => {
                e.stopPropagation();
                closeTab(t);
              }}
              aria-label={`Close ${tabName(t)}`}
            >
              <XIcon className="size-3" />
            </button>
          </div>
        ))}
        <button
          className="flex w-9 shrink-0 items-center justify-center text-muted-foreground hover:bg-row-hover hover:text-foreground"
          title="Open, clone or create a repository"
          onClick={() => {
            setHome("start");
            activateTab(null);
          }}
        >
          <PlusIcon className="size-4" />
        </button>
      </div>
      <div className="min-w-16 flex-1" data-tauri-drag-region />
      <div className="flex shrink-0 items-center gap-1 pr-2">
        {update && (
          <button className="flex h-7 items-center gap-1.5 rounded-md bg-brand px-2.5 text-[12px] font-medium text-brand-ink hover:opacity-90" onClick={() => setDialog({ kind: "update" })} title={`GitBerserker ${update.version} is ready`}>
            <DownloadIcon className="size-3.5" /> Update to {update.version}
          </button>
        )}
        {active && tabs.includes(active) && <UndoPill repo={active} />}
        <button
          className="flex h-7 items-center gap-2 rounded-md border px-2 text-muted-foreground hover:bg-row-hover hover:text-foreground"
          onClick={() => setPaletteOpen(true)}
        >
          <SearchIcon className="size-3.5" />
          <span>Commands</span>
          <kbd className="font-mono text-[10.5px] opacity-70">Ctrl K</kbd>
        </button>
        <button className="flex size-7 items-center justify-center rounded-md text-muted-foreground hover:bg-row-hover hover:text-foreground" title="Settings" onClick={() => setDialog({ kind: "settings" })}>
          <SettingsIcon className="size-4" />
        </button>
      </div>
      <WindowControls />
    </div>
  );
}
