// The window's own title bar: it stays above Preferences and dialogs, clicking it leaves a dialog open, the
// command palette opens just under it, and the window buttons maximise and restore.
import { scratch } from "./scratch.mjs";
const S = `window.__gb.useStore.getState()`;
const OUT = process.env.SHOTS || scratch("shots");

export default async function (d) {
  const step = (m) => console.log("•", m);
  const titleBottom = await d.eval(`document.querySelector("[data-titlebar]").getBoundingClientRect().bottom`);

  step("Preferences opens under the title bar, which stays usable");
  await d.eval(`(() => { ${S}.setDialog({ kind: "settings" }); return true; })()`);
  await d.waitFor(`!!document.querySelector('[aria-label="Preferences"]')`, 5000, "preferences");
  const prefsTop = await d.eval(`document.querySelector('[aria-label="Preferences"]').getBoundingClientRect().top`);
  if (Math.abs(prefsTop - titleBottom) > 1) throw new Error(`preferences starts at ${prefsTop}, the title bar ends at ${titleBottom}`);
  if (!(await d.eval(`!!document.elementFromPoint(innerWidth - 20, 20)?.closest("[data-window-controls]")`))) throw new Error("the window buttons are covered");
  await d.eval(`(() => { ${S}.setDialog(null); return true; })()`);
  await d.sleep(300);

  step("the command palette opens just under the title bar");
  await d.eval(`(() => { ${S}.setPaletteOpen(true); return true; })()`);
  await d.waitFor(`!!document.querySelector('[data-slot="dialog-content"]')`, 5000, "palette");
  await d.sleep(300);
  const paletteTop = await d.eval(`document.querySelector('[data-slot="dialog-content"]').getBoundingClientRect().top`);
  if (paletteTop < titleBottom || paletteTop > titleBottom + 40) throw new Error(`palette top ${paletteTop}`);
  await d.key("Escape");
  await d.waitFor(`!document.querySelector('[data-slot="dialog-content"]')`, 5000, "palette closed");

  step("a dialog stays open when the title bar is clicked");
  await d.eval(`(() => { ${S}.setDialog({ kind: "clone" }); return true; })()`);
  await d.waitFor(`!!document.querySelector('[data-slot="dialog-content"]')`, 5000, "dialog");
  await d.sleep(300);
  const filler = await d.eval(`(() => { const r = document.querySelector("[data-titlebar] > [data-tauri-drag-region]").getBoundingClientRect(); return { x: r.left + r.width / 2, y: r.top + r.height / 2, w: r.width }; })()`);
  if (filler.w < 64) throw new Error("no room left to move the window: " + filler.w);
  for (const type of ["mousePressed", "mouseReleased"]) await d.send("Input.dispatchMouseEvent", { type, x: filler.x, y: filler.y, button: "left", clickCount: 1 });
  await d.sleep(400);
  if (!(await d.eval(`!!document.querySelector('[data-slot="dialog-content"]')`))) throw new Error("clicking the title bar closed the dialog");
  await d.screenshot(`${OUT}\\150-titlebar-dialog.png`);
  await d.eval(`(() => { ${S}.setDialog(null); return true; })()`);
  await d.sleep(300);

  step("maximise and restore from the window buttons");
  const size = () => d.eval(`[outerWidth, outerHeight]`);
  const before = await size();
  await d.mouse('[data-window-controls] button[aria-label="Maximize"]');
  await d.waitFor(`document.querySelectorAll("[data-window-controls] button")[1].getAttribute("aria-label") === "Restore"`, 5000, "maximised");
  const max = await size();
  const area = await d.eval(`[screen.availWidth, screen.availHeight]`);
  if (max[0] > area[0] + 2 || max[1] > area[1] + 2) throw new Error(`maximised past the work area: ${max} vs ${area}`);
  await d.mouse('[data-window-controls] button[aria-label="Restore"]');
  await d.waitFor(`document.querySelectorAll("[data-window-controls] button")[1].getAttribute("aria-label") === "Maximize"`, 5000, "restored");
  const after = await size();
  if (Math.abs(after[0] - before[0]) > 2 || Math.abs(after[1] - before[1]) > 2) throw new Error(`restored to ${after}, was ${before}`);
  console.log("ALL WINDOW CHECKS PASSED");
}
