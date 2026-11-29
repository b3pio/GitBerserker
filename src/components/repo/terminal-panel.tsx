import { useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { Terminal } from "@xterm/xterm";
import { FitAddon } from "@xterm/addon-fit";
import "@xterm/xterm/css/xterm.css";
import { toast } from "sonner";
import { RotateCwIcon, SquareTerminalIcon, XIcon } from "lucide-react";
import { cn } from "cn";
import { api, errorMessage } from "@/lib/api";
import { patchSettings, useProfile } from "@/lib/settings";
import { useStore } from "@/lib/store";
import { useActiveTheme } from "@/lib/theme";

const css = (name: string) => getComputedStyle(document.documentElement).getPropertyValue(name).trim();

// Installed fonts only: xterm measures its cells once on open, possibly before a web font has loaded.
const TERMINAL_FONTS = `"Cascadia Mono", Consolas, "DejaVu Sans Mono", "Ubuntu Mono", "Liberation Mono", "Courier New", monospace`;
const fontFor = (family: string | undefined) => (family ? `"${family}", ${TERMINAL_FONTS}` : TERMINAL_FONTS);

function xtermTheme() {
  return {
    background: css("--app-bg"),
    foreground: css("--text"),
    cursor: css("--accent"),
    cursorAccent: css("--app-bg"),
    selectionBackground: css("--row-selected"),
  };
}

/** A shell in the repository folder, kept alive while the panel is hidden. One per repository tab. */
export function TerminalPanel({ repo }: { repo: string }) {
  const cli = useProfile()?.cli;
  const scheme = useActiveTheme((s) => s.scheme);
  const host = useRef<HTMLDivElement>(null);
  const term = useRef<Terminal | null>(null);
  const fit = useRef<FitAddon | null>(null);
  const [exited, setExited] = useState(false);
  const [focused, setFocused] = useState(true);
  const [height, setHeight] = useState(cli?.panelHeight ?? 260);
  const [generation, setGeneration] = useState(0);
  useEffect(() => setHeight(cli?.panelHeight ?? 260), [cli?.panelHeight]);

  useEffect(() => {
    const t = new Terminal({
      fontFamily: fontFor(cli?.fontFamily),
      fontSize: cli?.fontSize ?? 12,
      lineHeight: cli?.lineHeight ?? 1.2,
      cursorStyle: cli?.cursorStyle ?? "bar",
      cursorBlink: true,
      allowProposedApi: false,
      scrollback: 5000,
      theme: xtermTheme(),
    });
    const f = new FitAddon();
    t.loadAddon(f);
    t.open(host.current!);
    term.current = t;
    fit.current = f;
    setExited(false);
    let live = true;
    // This run's shell only, so a run that is cleaned up never acts on the next run's.
    let mine: number | null = null;
    const unlisten: Array<() => void> = [];
    // A listener that arrives after cleanup is removed at once instead of outliving this terminal.
    const keep = (u: () => void) => {
      if (live) unlisten.push(u);
      else u();
      return live;
    };
    (async () => {
      if (!keep(await listen<{ id: number; data: string }>("pty-data", (e) => e.payload.id === mine && t.write(e.payload.data)))) return;
      const exitListener = await listen<{ id: number }>("pty-exit", (e) => {
        if (mine === null || e.payload.id !== mine) return;
        mine = null;
        setExited(true);
        t.write("\r\n\x1b[2m[the shell has ended]\x1b[0m\r\n");
      });
      if (!keep(exitListener)) return;
      try {
        if ((host.current?.offsetWidth ?? 0) >= 20) f.fit();
        const id = await api.ptyOpen(repo, t.cols, t.rows);
        if (!live) {
          void api.ptyClose(id);
          return;
        }
        mine = id;
      } catch (e) {
        t.write(`\x1b[31m${errorMessage(e)}\x1b[0m\r\n`);
        setExited(true);
      }
    })();
    const sub = t.onData((d) => mine !== null && void api.ptyWrite(mine, d).catch(() => {}));
    const resize = t.onResize(({ cols, rows }) => mine !== null && void api.ptyResize(mine, cols, rows).catch(() => {}));
    // A hidden panel measures 0 x 0; fitting to that would shrink the real console and garble its screen.
    const observer = new ResizeObserver(() => {
      const el = host.current;
      if (!el || el.offsetWidth < 20 || el.offsetHeight < 10) return;
      try {
        f.fit();
      } catch {
        // not laid out yet
      }
    });
    observer.observe(host.current!);
    t.focus();
    return () => {
      live = false;
      observer.disconnect();
      sub.dispose();
      resize.dispose();
      unlisten.forEach((u) => u());
      if (mine !== null) void api.ptyClose(mine);
      mine = null;
      t.dispose();
    };
  }, [repo, generation]);

  useEffect(() => {
    const t = term.current;
    if (!t || !cli) return;
    t.options.fontFamily = fontFor(cli.fontFamily);
    t.options.fontSize = cli.fontSize;
    t.options.lineHeight = cli.lineHeight;
    t.options.cursorStyle = cli.cursorStyle;
    fit.current?.fit();
  }, [cli?.fontFamily, cli?.fontSize, cli?.lineHeight, cli?.cursorStyle]);

  useEffect(() => {
    if (term.current) term.current.options.theme = xtermTheme();
  }, [scheme]);

  const startDrag = (e: React.MouseEvent) => {
    e.preventDefault();
    const y0 = e.clientY;
    const h0 = height;
    let last = h0;
    const move = (ev: MouseEvent) => {
      last = Math.max(80, Math.min(window.innerHeight - 160, h0 + y0 - ev.clientY));
      setHeight(last);
    };
    const up = () => {
      window.removeEventListener("mousemove", move);
      window.removeEventListener("mouseup", up);
      void patchSettings("profile", { cli: { panelHeight: Math.round(last) } });
    };
    window.addEventListener("mousemove", move);
    window.addEventListener("mouseup", up);
  };

  return (
    <div className="flex shrink-0 flex-col border-t bg-app" style={{ height }} onFocusCapture={() => setFocused(true)} onBlurCapture={() => setFocused(false)}>
      <div className="h-1 shrink-0 cursor-row-resize hover:bg-brand/40" onMouseDown={startDrag} title="Drag to resize" />
      <div className="flex h-7 shrink-0 items-center gap-2 border-b px-3 text-[11.5px] text-muted-foreground">
        <SquareTerminalIcon className="size-3.5" />
        <span className="font-semibold text-foreground">Terminal</span>
        <span className="truncate">{repo}</span>
        {exited && (
          <button className="flex items-center gap-1 text-brand hover:underline" onClick={() => setGeneration((g) => g + 1)}>
            <RotateCwIcon className="size-3" /> Start again
          </button>
        )}
        <button className="ml-auto rounded p-0.5 hover:bg-row-hover hover:text-foreground" title="Hide (Ctrl+`)" onClick={() => useStore.getState().toggleTerminal(repo)}>
          <XIcon className="size-3.5" />
        </button>
      </div>
      <div className={cn("min-h-0 flex-1 px-2 pt-1", cli?.dimWhenUnfocused && !focused && "opacity-60")}>
        <div ref={host} className="h-full w-full" />
      </div>
    </div>
  );
}

export const openExternalTerminal = (repo: string) => api.openTerminal(repo).catch((e) => toast.error("Could not open a terminal", { description: errorMessage(e) }));

/**
 * Every terminal started so far, for all open tabs: only the active tab's shows, the others keep running,
 * and closing a tab ends its shell.
 */
export function TerminalHost() {
  const tabs = useStore((s) => s.tabs);
  const active = useStore((s) => s.active);
  const open = useStore((s) => s.terminals);
  const [started, setStarted] = useState<string[]>([]);
  useEffect(() => {
    setStarted((s) => {
      const next = s.filter((r) => tabs.includes(r));
      for (const r of tabs) if (open[r] && !next.includes(r)) next.push(r);
      return next.length === s.length && next.every((r, i) => r === s[i]) ? s : next;
    });
  }, [tabs, open]);
  return (
    <>
      {started.map((r) => (
        <div key={r} className={r === active && open[r] ? "contents" : "hidden"}>
          <TerminalPanel repo={r} />
        </div>
      ))}
    </>
  );
}
