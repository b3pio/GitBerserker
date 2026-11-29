// Compare two commits on a FIXTURE repository: Ctrl+click picks the second commit, the right panel lists
// the files between them, a file opens its diff, Swap flips the direction, Ctrl+click again stops.
import { scratch } from "./scratch.mjs";
const OUT = process.env.SHOTS || scratch("shots");
const S = `window.__gb.useStore.getState()`;

async function makeFixture(d) {
  const { execFileSync } = await import("node:child_process");
  const { fileURLToPath } = await import("node:url");
  const root = scratch("compare");
  const work = `${root}\\server [fixture]`;
  for (const t of await d.eval(`${S}.tabs`)) {
    if (t.includes("[fixture]"))
      await d.eval(`(async () => { await window.__gb.api.repoClose(${JSON.stringify(t)}); ${S}.closeTab(${JSON.stringify(t)}); window.__gb.qc.removeQueries({ predicate: (q) => q.queryKey[1] === ${JSON.stringify(t)} }); return true; })()`);
  }
  await d.sleep(800);
  execFileSync("node", [fileURLToPath(new URL("./make-fixture.mjs", import.meta.url)), root], { stdio: "ignore" });
  const key = await d.eval(`(async () => { const o = await window.__gb.api.repoOpen(${JSON.stringify(work)}); ${S}.openTab(o.key); ${S}.setActive(o.key); return o.key; })()`);
  await d.waitFor(`document.querySelectorAll("svg circle, svg rect").length > 5`, 20000, "graph");
  return key;
}

export default async function (d) {
  const repo = await makeFixture(d);
  if (!repo.includes("[fixture]")) throw new Error("refusing: not the fixture: " + repo);
  const R = JSON.stringify(repo);
  const step = (m) => console.log("•", m);
  const shot = async (name) => {
    await d.sleep(450);
    await d.screenshot(`${OUT}\\${name}.png`);
  };
  const ui = () => d.eval(`(() => { const u = ${S}.ui[${R}]; return { selected: u.selected, compare: u.compare, center: u.center }; })()`);
  const shaOf = (subject) => d.eval(`(async () => (await window.__gb.api.graph(${R}, { limit: 200, wip: false, remotes: false, tags: false, stashes: false, hidden: [], solo: [] })).commits.find(c => c.subject === ${JSON.stringify(subject)}).sha)()`);
  /** Presses on a graph row by its subject, with Ctrl when asked. */
  const clickRow = async (subject, ctrl = false) => {
    const find = `[...document.querySelectorAll("span")].find(s => s.textContent === ${JSON.stringify(subject)})`;
    await d.eval(`${find}?.scrollIntoView({ block: "center" }); true`);
    await d.sleep(300);
    const box = await d.eval(`(() => { const el = ${find}; if (!el) return null; const r = el.getBoundingClientRect(); return { x: r.left + 20, y: r.top + r.height / 2 }; })()`);
    if (!box) throw new Error("no row " + subject);
    const modifiers = ctrl ? 2 : 0;
    await d.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: box.x, y: box.y, modifiers });
    await d.send("Input.dispatchMouseEvent", { type: "mousePressed", x: box.x, y: box.y, button: "left", buttons: 1, clickCount: 1, modifiers });
    await d.send("Input.dispatchMouseEvent", { type: "mouseReleased", x: box.x, y: box.y, button: "left", buttons: 0, clickCount: 1, modifiers });
  };
  const older = await shaOf("Module 1 pass 3");
  const newer = await shaOf("Module 3 pass 4");

  step("Ctrl+click a second commit compares the two");
  await clickRow("Module 3 pass 4");
  await d.waitFor(`${S}.ui[${R}].selected === ${JSON.stringify(newer)}`, 5000, "first selection");
  await clickRow("Module 1 pass 3", true);
  await d.waitFor(`document.body.innerText.includes("Comparing two commits")`, 5000, "compare panel");
  const files = await d.eval(`window.__gb.api.rangeFiles(${R}, ${JSON.stringify(older)}, ${JSON.stringify(newer)})`);
  await d.waitFor(`document.body.innerText.includes(${JSON.stringify(`${files.length} files`)})`, 10000, "file count");
  const sides = await d.eval(`[...document.querySelectorAll("button[title='Show in the graph']")].map(b => b.textContent)`);
  if (sides[0] !== older.slice(0, 7) || sides[1] !== newer.slice(0, 7)) throw new Error("from should be the older commit: " + sides.join(" "));
  await shot("90-compare");

  step("a file opens the diff between them; Swap flips the direction");
  await d.mouse(files[0].path.split("/").pop(), { byText: true, exact: true, tag: "span" });
  await d.waitFor(`document.body.innerText.includes(${JSON.stringify(`${older.slice(0, 7)} to ${newer.slice(0, 7)}`)})`, 10000, "range diff header");
  await shot("91-compare-diff");
  await d.mouse("Swap", { byText: true, contains: true, tag: "button" });
  await d.waitFor(`[...document.querySelectorAll("button[title='Show in the graph']")].map(b => b.textContent).join(" ") === ${JSON.stringify(`${newer.slice(0, 7)} ${older.slice(0, 7)}`)}`, 5000, "swapped");

  step("Ctrl+click the second commit again stops comparing; Escape does too");
  await d.mouse('button[title="Close (Esc)"]');
  await d.waitFor(`${S}.ui[${R}].center.kind === "graph"`, 5000, "back to the graph");
  await clickRow("Module 1 pass 3", true);
  await d.waitFor(`${S}.ui[${R}].compare === null && !document.body.innerText.includes("Comparing two commits")`, 5000, "stopped");
  await clickRow("Module 1 pass 3", true);
  await d.waitFor(`${S}.ui[${R}].compare !== null`, 5000, "comparing again");
  await d.send("Input.dispatchKeyEvent", { type: "rawKeyDown", key: "Escape", code: "Escape", windowsVirtualKeyCode: 27 });
  await d.send("Input.dispatchKeyEvent", { type: "keyUp", key: "Escape", code: "Escape", windowsVirtualKeyCode: 27 });
  await d.waitFor(`${S}.ui[${R}].compare === null`, 5000, "escape stops comparing");
  const u = await ui();
  if (u.selected !== newer) throw new Error("the first commit should stay selected: " + JSON.stringify(u));
  console.log("ALL COMPARE CHECKS PASSED");
}
