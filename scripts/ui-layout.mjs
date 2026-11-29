// Layout and file list UI test on a FIXTURE repository: panel sizes and left panel sections persist, file lists
// switch to a tree and sort, ignored files show and stage, and a windows-1252 file reads and saves in its encoding.
import { scratch } from "./scratch.mjs";
const OUT = process.env.SHOTS || scratch("shots");
const S = `window.__gb.useStore.getState()`;

async function makeFixture(d) {
  const { execFileSync } = await import("node:child_process");
  const { fileURLToPath } = await import("node:url");
  const { mkdirSync, writeFileSync } = await import("node:fs");
  const root = scratch("layout");
  const work = `${root}\\server [fixture]`;
  for (const t of await d.eval(`${S}.tabs`)) {
    if (t.includes("[fixture]"))
      await d.eval(`(async () => { await window.__gb.api.repoClose(${JSON.stringify(t)}); ${S}.closeTab(${JSON.stringify(t)}); window.__gb.qc.removeQueries({ predicate: (q) => q.queryKey[1] === ${JSON.stringify(t)} }); return true; })()`);
  }
  await d.sleep(800);
  execFileSync("node", [fileURLToPath(new URL("./make-fixture.mjs", import.meta.url)), root], { stdio: "ignore" });
  const git = (...args) => execFileSync("git", args, { cwd: work, encoding: "utf8" });
  writeFileSync(`${work}\\.gitignore`, "*.log\ncache/\n");
  writeFileSync(`${work}\\menu.txt`, Buffer.from("caf\xe9\r\n", "latin1"));
  git("add", ".gitignore", "menu.txt");
  git("commit", "-q", "-m", "Ignore logs; add the menu", "--", ".gitignore", "menu.txt");
  writeFileSync(`${work}\\menu.txt`, Buffer.from("caf\xe9 cr\xe8me\r\n", "latin1"));
  writeFileSync(`${work}\\server.log`, "log\n");
  mkdirSync(`${work}\\cache`, { recursive: true });
  writeFileSync(`${work}\\cache\\a.tmp`, "tmp\n");
  const key = await d.eval(`(async () => { const o = await window.__gb.api.repoOpen(${JSON.stringify(work)}); ${S}.openTab(o.key); ${S}.setActive(o.key); return o.key; })()`);
  await d.waitFor(`document.querySelectorAll("svg circle, svg rect").length > 5`, 20000, "graph");
  return { key, work };
}

export default async function (d) {
  const { readFileSync } = await import("node:fs");
  const { key: repo, work } = await makeFixture(d);
  if (!repo.includes("[fixture]")) throw new Error("refusing: not the fixture: " + repo);
  const R = JSON.stringify(repo);
  const step = (m) => console.log("•", m);
  const shot = async (name) => {
    await d.sleep(450);
    await d.screenshot(`${OUT}\\${name}.png`);
  };
  const profile = () => d.eval(`(() => { const s = ${S}.settings; return s.profiles.find((p) => p.id === s.activeProfile); })()`);
  const width = (id) => d.eval(`Math.round(document.getElementById(${JSON.stringify(id)}).getBoundingClientRect().width)`);
  const mouseAt = async (x, y, type, buttons = 0) => d.send("Input.dispatchMouseEvent", { type, x, y, button: type === "mouseMoved" && !buttons ? "none" : "left", buttons, clickCount: type === "mouseMoved" ? 0 : 1 });
  const menuItem = async (label) => {
    await d.waitFor(`[...document.querySelectorAll("[role=menuitem], [role=menuitemradio], [role=menuitemcheckbox]")].some(e => e.textContent.trim() === ${JSON.stringify(label)})`, 5000, "menu item " + label);
    await d.sleep(300);
    await d.mouse(label, { byText: true, exact: true, tag: "[role=menuitem], [role=menuitemradio], [role=menuitemcheckbox]" });
  };
  /** Radio and checkbox items keep the menu open, so open it only when it is closed. */
  const viewMenu = async () => {
    if (!(await d.eval(`[...document.querySelectorAll("[role=menu]")].some(m => m.textContent.includes("Show files as"))`))) await d.mouse('button[aria-label="File list view"]');
  };
  const closeMenu = async () => {
    await d.key("Escape");
    await d.waitFor(`!document.querySelector("[role=menu]")`, 3000, "menu closed");
  };
  const WIP_TEXT = `(() => { const h = [...document.querySelectorAll("span")].find(s => s.textContent === "Work in progress"); return h ? h.closest(".flex.min-h-0.flex-1.flex-col").innerText : ""; })()`;
  const ctrlEnd = async () => {
    await d.send("Input.dispatchKeyEvent", { type: "rawKeyDown", key: "End", code: "End", windowsVirtualKeyCode: 35, modifiers: 2 });
    await d.send("Input.dispatchKeyEvent", { type: "keyUp", key: "End", code: "End", windowsVirtualKeyCode: 35, modifiers: 2 });
  };

  step("dragging the left panel's edge saves its width; a reopened tab uses it");
  const before = await width("sidebar");
  const handle = await d.eval(`(() => { const r = document.querySelector('[data-slot="resizable-handle"]').getBoundingClientRect(); return { x: r.left + r.width / 2, y: r.top + r.height / 2 }; })()`);
  await mouseAt(handle.x, handle.y, "mouseMoved");
  await mouseAt(handle.x, handle.y, "mousePressed", 1);
  for (let i = 1; i <= 6; i++) await mouseAt(handle.x + i * 10, handle.y, "mouseMoved", 1);
  await mouseAt(handle.x + 60, handle.y, "mouseReleased");
  await d.waitFor(`(() => { const s = ${S}.settings; const p = s.profiles.find((p) => p.id === s.activeProfile); return Math.abs(p.layout.sidebarWidth - ${before + 60}) <= 3; })()`, 5000, "saved sidebar width");
  await d.eval(`(async () => { await window.__gb.api.repoClose(${R}); ${S}.closeTab(${R}); return true; })()`);
  await d.sleep(500);
  await d.eval(`(async () => { const o = await window.__gb.api.repoOpen(${JSON.stringify(work)}); ${S}.openTab(o.key); ${S}.setActive(o.key); return true; })()`);
  await d.waitFor(`!!document.getElementById("sidebar")`, 10000, "reopened");
  await d.sleep(400);
  const after = await width("sidebar");
  if (Math.abs(after - (before + 60)) > 3) throw new Error(`sidebar width not restored: ${before} -> ${after}`);

  step("graph columns: every divider shows, follows the mouse both ways, and the header lines up with the rows");
  const dividers = () =>
    d.eval(`[...document.querySelectorAll("[data-col-divider]")].map((e) => { const r = e.getBoundingClientRect(); return { col: e.dataset.colDivider, x: r.left + r.width / 2, y: r.top + r.height / 2, line: getComputedStyle(e.firstElementChild).backgroundColor }; })`);
  const found = await dividers();
  if (found.map((v) => v.col).join() !== "refs,graph,author,date,sha") throw new Error("dividers " + JSON.stringify(found));
  if (found.some((v) => /rgba\(0, 0, 0, 0\)|transparent/.test(v.line))) throw new Error("a divider is invisible: " + JSON.stringify(found));
  for (const { col } of found) {
    // Widen first, so the column minimums never stop the drag.
    for (const dx of ["refs", "graph"].includes(col) ? [30, -30] : [-30, 30]) {
      const at = (await dividers()).find((v) => v.col === col);
      await mouseAt(at.x, at.y, "mouseMoved");
      await mouseAt(at.x, at.y, "mousePressed", 1);
      for (let i = 1; i <= 3; i++) await mouseAt(at.x + (dx * i) / 3, at.y, "mouseMoved", 1);
      await mouseAt(at.x + dx, at.y, "mouseReleased");
      await d.sleep(250);
      const moved = (await dividers()).find((v) => v.col === col).x - at.x;
      if (Math.abs(moved - dx) > 2) throw new Error(`the ${col} divider moved ${moved} px for a ${dx} px drag`);
    }
  }
  const offsets = await d.eval(`(() => {
    const out = {};
    for (const col of ["refs", "graph", "author", "date", "sha"]) {
      const [head, cell] = [...document.querySelectorAll('[data-col="' + col + '"]')];
      if (head && cell) out[col] = Math.round(cell.getBoundingClientRect().left - head.getBoundingClientRect().left);
    }
    return out;
  })()`);
  if (Object.keys(offsets).length < 4 || Object.values(offsets).some((o) => Math.abs(o) > 1)) throw new Error("header and rows disagree: " + JSON.stringify(offsets));
  await shot("135-graph-columns");

  step("left panel sections: closed state and hidden sections are kept");
  await d.mouse("Stashes", { byText: true, exact: true, tag: "span" });
  await d.waitFor(`(() => { const s = ${S}.settings; return s.profiles.find((p) => p.id === s.activeProfile).layout.closedSections.includes("stashes"); })()`, 5000, "stashes closed");
  await d.mouse("Branches", { byText: true, exact: true, tag: "span", button: "right" });
  await menuItem("Tags");
  await d.waitFor(`!document.querySelector('[data-section="tags"]')`, 5000, "tags hidden");
  await closeMenu();
  if (!(await profile()).layout.hiddenSections.includes("tags")) throw new Error("hidden section not saved");
  await shot("70-sections");
  await d.mouse("Branches", { byText: true, exact: true, tag: "span", button: "right" });
  await menuItem("Tags");
  await d.waitFor(`!!document.querySelector('[data-section="tags"]')`, 5000, "tags shown again");
  await closeMenu();
  await d.mouse("Stashes", { byText: true, exact: true, tag: "span" });

  step("file lists: folder tree, then sorted by kind of change");
  await viewMenu();
  await menuItem("Folder tree");
  await d.waitFor(`${WIP_TEXT}.includes("[maps]/bank/stream")`, 5000, "compacted folder row");
  await closeMenu();
  await shot("71-tree");
  await viewMenu();
  await menuItem("Kind of change");
  await viewMenu();
  await menuItem("Paths");
  await d.waitFor(`(() => { const s = ${S}.settings; const p = s.profiles.find((p) => p.id === s.activeProfile); return p.fileList.view === "path" && p.fileList.sort === "status"; })()`, 5000, "list prefs saved");
  const order = await d.eval(`[...document.querySelectorAll("[title]")].map(e => e.getAttribute("title")).filter(t => /\\.(lua|meta|txt)$/.test(t))`);
  const firstNew = order.findIndex((p) => p.endsWith("new car.meta"));
  const firstModified = order.findIndex((p) => p === "menu.txt");
  if (!(firstModified >= 0 && firstNew > firstModified)) throw new Error("status sort should put modified before new files: " + order.join(", "));

  step("ignored files show on request and can be staged anyway");
  await viewMenu();
  await menuItem("Show ignored files");
  await d.waitFor(`document.body.innerText.includes("Ignored") && document.body.innerText.includes("server.log") && document.body.innerText.includes("cache/")`, 10000, "ignored section");
  await closeMenu();
  await shot("72-ignored");
  await d.mouse("server.log", { byText: true, exact: true, tag: "span", button: "right" });
  await menuItem("Stage anyway");
  await d.waitFor(`(async () => (await window.__gb.api.status(${R})).staged.some(f => f.path === "server.log"))()`, 10000, "ignored file staged");
  await viewMenu();
  await menuItem("Show ignored files");
  await viewMenu();
  await menuItem("Path");
  await closeMenu();

  step("a windows-1252 file: diff and editor read it, saving keeps the encoding");
  await d.eval(`(async () => { await window.__gb.api.settingsPatch("repo", { encoding: { defaultEncoding: "windows-1252" } }, ${R}).then((s) => ${S}.setSettings(s)); return true; })()`);
  await d.eval(`${S}.setCenter(${R}, { kind: "diff", source: { kind: "wip", path: "menu.txt", oldPath: null, staged: false, untracked: false } }); true`);
  await d.waitFor(`document.body.innerText.includes("café crème")`, 10000, "decoded diff");
  await d.eval(`${S}.setCenter(${R}, { kind: "edit", path: "menu.txt" }); true`);
  await d.waitFor(`document.body.innerText.includes("windows-1252") && !!document.querySelector(".cm-content")`, 10000, "editor in windows-1252");
  await d.mouse(".cm-content");
  await ctrlEnd();
  await d.type("brûlée\n");
  await shot("73-editor-1252");
  await d.mouse("Save", { byText: true, exact: true, tag: "button" });
  await d.waitFor(`[...document.querySelectorAll("[data-sonner-toast]")].some(t => t.innerText.includes("Saved menu.txt"))`, 10000, "saved");
  const bytes = readFileSync(`${work}\\menu.txt`);
  if (bytes.toString("latin1") !== "caf\xe9 cr\xe8me\r\nbr\xfbl\xe9e\r\n") throw new Error("saved bytes are not windows-1252 with CRLF: " + JSON.stringify(bytes.toString("latin1")));

  await d.eval(`(async () => { ${S}.setSettings(await window.__gb.api.settingsPatch("repo", { encoding: { defaultEncoding: "utf-8" } }, ${R})); ${S}.setCenter(${R}, { kind: "graph" }); return true; })()`);
  console.log("ALL LAYOUT CHECKS PASSED");
}
