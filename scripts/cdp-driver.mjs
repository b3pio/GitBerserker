// Minimal Chrome DevTools Protocol driver for the running app (WebView2 started with --remote-debugging-port).
// Usage: node cdp-driver.mjs <script.mjs>   (the script default-exports async (d) => {...})
import { mkdirSync, writeFileSync } from "node:fs";
import { dirname } from "node:path";

const PORT = process.env.CDP_PORT || 9340;

async function connect() {
  let list;
  for (let i = 0; i < 60; i++) {
    try {
      list = await (await fetch(`http://127.0.0.1:${PORT}/json`)).json();
      if (list.some((t) => t.type === "page")) break;
    } catch {}
    await new Promise((r) => setTimeout(r, 500));
  }
  const page = list?.find((t) => t.type === "page" && !t.url.startsWith("devtools"));
  if (!page) throw new Error("no page target on port " + PORT);
  const ws = new WebSocket(page.webSocketDebuggerUrl);
  await new Promise((res, rej) => {
    ws.onopen = res;
    ws.onerror = rej;
  });
  let id = 0;
  const pending = new Map();
  ws.onmessage = (ev) => {
    const msg = JSON.parse(ev.data);
    if (msg.id && pending.has(msg.id)) {
      const { resolve, reject } = pending.get(msg.id);
      pending.delete(msg.id);
      msg.error ? reject(new Error(JSON.stringify(msg.error))) : resolve(msg.result);
    }
  };
  const send = (method, params = {}) =>
    new Promise((resolve, reject) => {
      const mid = ++id;
      pending.set(mid, { resolve, reject });
      ws.send(JSON.stringify({ id: mid, method, params }));
    });
  await send("Runtime.enable");
  await send("Page.enable");
  return { ws, send };
}

export async function makeDriver() {
  const { ws, send } = await connect();
  const d = {
    close: () => ws.close(),
    send,
    async eval(expression) {
      const r = await send("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true });
      if (r.exceptionDetails) throw new Error(r.exceptionDetails.text + " " + JSON.stringify(r.exceptionDetails.exception?.description ?? ""));
      return r.result.value;
    },
    async click(selector) {
      const ok = await d.eval(`(() => { const el = document.querySelector(${JSON.stringify(selector)}); if (!el) return false; el.click(); return true; })()`);
      if (!ok) throw new Error("no element: " + selector);
    },
    async clickText(text, tag = "button") {
      const ok = await d.eval(`(() => { const els = [...document.querySelectorAll(${JSON.stringify(tag)})]; const el = els.find(e => e.textContent.trim().startsWith(${JSON.stringify(text)})); if (!el) return false; el.click(); return true; })()`);
      if (!ok) throw new Error("no element with text: " + text);
    },
    /** Real mouse events at an element's centre (base-ui menus listen to pointer events). */
    async mouse(selectorOrText, { button = "left", byText = false, contains = false, exact = false, tag = "*" } = {}) {
      const t = JSON.stringify(selectorOrText);
      const test = exact ? `e.textContent.trim() === ${t}` : contains ? `e.textContent.includes(${t})` : `e.textContent.trim().startsWith(${t})`;
      const box = await d.eval(`(() => {
        const el = ${byText ? `[...document.querySelectorAll(${JSON.stringify(tag)})].filter(e => ${test}).pop()` : `document.querySelector(${JSON.stringify(selectorOrText)})`};
        if (!el) return null; el.scrollIntoView({block: "center"}); const r = el.getBoundingClientRect(); return { x: r.left + r.width / 2, y: r.top + r.height / 2 };
      })()`);
      if (!box) throw new Error("no element: " + selectorOrText);
      for (const type of ["mouseMoved", "mousePressed", "mouseReleased"]) {
        await send("Input.dispatchMouseEvent", { type, x: box.x, y: box.y, button, clickCount: 1 });
      }
    },
    async key(key, modifiers = 0) {
      await send("Input.dispatchKeyEvent", { type: "keyDown", key, modifiers });
      await send("Input.dispatchKeyEvent", { type: "keyUp", key, modifiers });
    },
    async type(text) {
      await send("Input.insertText", { text });
    },
    async waitFor(expression, timeoutMs = 30000, label = expression) {
      const t0 = Date.now();
      while (Date.now() - t0 < timeoutMs) {
        if (await d.eval(expression)) return;
        await new Promise((r) => setTimeout(r, 150));
      }
      throw new Error("timeout waiting for: " + label);
    },
    async sleep(ms) {
      await new Promise((r) => setTimeout(r, ms));
    },
    async screenshot(path) {
      const r = await send("Page.captureScreenshot", { format: "png" });
      mkdirSync(dirname(path), { recursive: true });
      writeFileSync(path,Buffer.from(r.data, "base64"));
      return path;
    },
  };
  return d;
}

const scriptPath = process.argv[2];
if (scriptPath) {
  const { pathToFileURL } = await import("node:url");
  const { resolve } = await import("node:path");
  const mod = await import(pathToFileURL(resolve(scriptPath)).href);
  const d = await makeDriver();
  try {
    // A suite that failed may have left a dialog or Preferences open over the next one.
    await d.eval(`(() => { const s = window.__gb?.useStore.getState(); s?.setDialog(null); s?.setPaletteOpen(false); return true; })()`);
    await d.sleep(200);
    await mod.default(d);
  } finally {
    d.close();
  }
}
