// Walks through the main views on the fixture repo and screenshots each. Read-only except the UI state.
// Env: SHOTS (folder). Run: node scripts/cdp-driver.mjs scripts/ui-tour.mjs
import { scratch } from "./scratch.mjs";
const OUT = process.env.SHOTS || scratch("shots");
const S = `window.__gb.useStore.getState()`;

export default async function (d) {
  const shot = async (name) => {
    await d.sleep(700);
    await d.screenshot(`${OUT}\\${name}.png`);
    console.log("shot", name);
  };
  const repo = await d.eval(`(async () => { for (let i = 0; i < 100; i++) { const s = ${S}; if (s.active) return s.active; await new Promise(r => setTimeout(r, 100)); } return null; })()`);
  if (!repo) throw new Error("no active repository");
  const R = JSON.stringify(repo);
  await d.eval(`${S}.setPaletteOpen(false); ${S}.setOplogOpen(false); ${S}.jumpTo(${R}, "WIP", "wip"); true`);
  await d.waitFor(`document.querySelectorAll("svg circle, svg rect").length > 5`, 30000, "graph");
  await shot("02-graph");

  // Real click on a commit row (jump first so the virtualised row exists).
  const merge = await d.eval(`(() => { const g = window.__gb.qc.getQueriesData({ queryKey: ["graph", ${R}] })[0]?.[1]; return g?.commits.find(c => c.subject === "Merge feature/garage")?.sha ?? null; })()`);
  await d.eval(`${S}.jumpTo(${R}, ${JSON.stringify(merge)}, "commit"); true`);
  await d.sleep(400);
  await d.eval(`${S}.select(${R}, "WIP", "wip"); true`);
  await d.mouse("Merge feature/garage", { byText: true, tag: "span" });
  await d.waitFor(`[...document.querySelectorAll("h3")].some(h => h.textContent.includes("Merge feature/garage"))`, 10000, "commit panel");
  await shot("03-commit");

  // Open the first changed file of that commit.
  await d.mouse("garage.lua", { byText: true, tag: "span" });
  await d.waitFor(`document.body.innerText.includes("Open garage") || document.body.innerText.includes("garage:open")`, 10000, "diff");
  await shot("04-commit-diff");

  // Work in progress: unstaged diff of server/main.lua with two hunks.
  await d.eval(`${S}.select(${R}, "WIP", "wip"); ${S}.setCenter(${R}, { kind: "diff", source: { kind: "wip", path: "[core]/server/main.lua", oldPath: null, staged: false, untracked: false } }); true`);
  await d.waitFor(`document.body.innerText.includes("Stage hunk")`, 10000, "wip diff");
  await d.mouse("line 12 (my local edit)", { byText: true, contains: true, tag: "span" });
  await shot("05-wip-diff-select");

  const settings = await d.eval(`${S}.settings.diffView`);
  await d.eval(`(() => { const st = ${S}; st.setSettings({ ...st.settings, diffView: "split" }); return true; })()`);
  await shot("06-split");
  await d.eval(`(() => { const st = ${S}; st.setSettings({ ...st.settings, diffView: ${JSON.stringify(settings)} }); return true; })()`);

  await d.eval(`${S}.setCenter(${R}, { kind: "compose" }); true`);
  await d.waitFor(`document.body.innerText.includes("Compose commits") && document.body.innerText.includes("Add a commit")`, 15000, "composer");
  await shot("07-compose");

  await d.eval(`${S}.setCenter(${R}, { kind: "predict" }); true`);
  await d.waitFor(`document.body.innerText.includes("feature/economy")`, 20000, "prediction");
  await d.sleep(500);
  await shot("08-predict");

  const base = await d.eval(`(() => { const g = window.__gb.qc.getQueriesData({ queryKey: ["graph", ${R}] })[0]?.[1]; return g?.commits.find(c => c.subject === "Module 0 pass 5")?.sha ?? null; })()`);
  await d.eval(`${S}.setCenter(${R}, { kind: "rebase", base: ${JSON.stringify(base)} }); true`);
  await d.waitFor(`document.body.innerText.includes("Start rebase") || document.body.innerText.includes("Nothing changed yet")`, 15000, "rebase editor");
  await shot("09-rebase");

  await d.eval(`${S}.setCenter(${R}, { kind: "graph" }); ${S}.setPaletteOpen(true); true`);
  await d.waitFor(`document.body.innerText.includes("This repository")`, 5000, "palette");
  await shot("10-palette");
  await d.eval(`${S}.setPaletteOpen(false); true`);
  await d.waitFor(`!document.querySelector("[role=dialog]")`, 3000, "palette closed");
  await d.sleep(300);

  await d.mouse("Module 2 pass 4", { byText: true, tag: "span", button: "right" });
  await d.waitFor(`document.body.innerText.includes("Cherry-pick onto")`, 5000, "context menu");
  await shot("11-commit-menu");
  await d.key("Escape");

  await d.eval(`${S}.setOplogOpen(true); true`);
  await shot("12-oplog");
  await d.eval(`${S}.setOplogOpen(false); true`);
}
