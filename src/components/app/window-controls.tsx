import { useEffect, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { cn } from "cn";

const BUTTON = "flex w-[46px] items-center justify-center text-muted-foreground transition-colors hover:text-foreground";

/** Minimise, maximise or restore, and close, drawn in the theme's colours since the window has no system title bar. */
export function WindowControls() {
  const [maximized, setMaximized] = useState(false);

  useEffect(() => {
    const win = getCurrentWindow();
    const sync = () => void win.isMaximized().then(setMaximized).catch(() => {});
    sync();
    const off = win.onResized(sync);
    return () => void off.then((f) => f()).catch(() => {});
  }, []);

  const win = getCurrentWindow();
  return (
    <div className="flex shrink-0 items-stretch" data-window-controls>
      <button type="button" className={cn(BUTTON, "hover:bg-row-hover")} aria-label="Minimize" title="Minimize" onClick={() => void win.minimize()}>
        <svg width="10" height="10" viewBox="0 0 10 10" aria-hidden shapeRendering="crispEdges">
          <path d="M0 5.5h10" stroke="currentColor" />
        </svg>
      </button>
      <button type="button" className={cn(BUTTON, "hover:bg-row-hover")} aria-label={maximized ? "Restore" : "Maximize"} title={maximized ? "Restore" : "Maximize"} onClick={() => void win.toggleMaximize()}>
        {maximized ? (
          <svg width="10" height="10" viewBox="0 0 10 10" aria-hidden shapeRendering="crispEdges">
            <path d="M2.5 2.5V.5h7v7h-2M.5 2.5h7v7h-7z" fill="none" stroke="currentColor" />
          </svg>
        ) : (
          <svg width="10" height="10" viewBox="0 0 10 10" aria-hidden shapeRendering="crispEdges">
            <rect x=".5" y=".5" width="9" height="9" fill="none" stroke="currentColor" />
          </svg>
        )}
      </button>
      <button type="button" className={cn(BUTTON, "hover:bg-[#c42b1c] hover:text-white")} aria-label="Close" title="Close" onClick={() => void win.close()}>
        <svg width="10" height="10" viewBox="0 0 10 10" aria-hidden>
          <path d="M.5.5l9 9M9.5.5l-9 9" stroke="currentColor" strokeWidth="1.1" />
        </svg>
      </button>
    </div>
  );
}
