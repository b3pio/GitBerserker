// Preferences has Git Integrations and Agent Integrations, GitLab Self-Managed has its own card, the Clone dialog
// offers a URL source, and the UI font is Inter. Read-only apart from UI state.
import { scratch } from "./scratch.mjs";
const OUT = process.env.SHOTS || scratch("shots");
const S = `window.__gb.useStore.getState()`;

export default async function (d) {
  const step = (m) => console.log("•", m);

  step("the body font is Inter");
  const font = await d.eval(`getComputedStyle(document.body).fontFamily`);
  if (!/^["']?Inter\b/.test(font)) throw new Error("body font-family " + font);

  step("Preferences lists Git Integrations and Agent Integrations");
  await d.eval(`${S}.setDialog({ kind: "settings", tab: "integrations" }); true`);
  await d.waitFor(`!!document.querySelector('section[aria-label="GitLab"]')`, 10000, "integrations panel");
  const labels = await d.eval(`[...document.querySelectorAll("button, a, [role=tab]")].map((e) => e.textContent.trim())`);
  for (const want of ["Git Integrations", "Agent Integrations"]) if (!labels.includes(want)) throw new Error(`no ${want} tab: ` + JSON.stringify(labels.slice(0, 40)));

  step("GitLab Self-Managed has its own card");
  if (!(await d.eval(`!!document.querySelector('section[aria-label="GitLab Self-Managed"]')`))) throw new Error("no GitLab Self-Managed card");
  await d.sleep(400);
  await d.screenshot(`${OUT}\\140-preferences-integrations.png`);
  await d.eval(`${S}.setDialog(null); true`);
  await d.waitFor(`!document.querySelector("[role=dialog]")`, 5000, "preferences closed");

  step("the Clone dialog opens with a source list that includes URL");
  await d.eval(`${S}.setDialog({ kind: "clone" }); true`);
  await d.waitFor(`[...document.querySelectorAll("[role=dialog] h2")].some((h) => h.textContent.includes("Clone a repository"))`, 5000, "clone dialog");
  const sources = await d.eval(`[...document.querySelectorAll("[role=dialog] select option")].map((o) => o.textContent.trim())`);
  if (!sources.includes("URL")) throw new Error("clone sources " + JSON.stringify(sources));
  await d.sleep(400);
  await d.screenshot(`${OUT}\\141-clone-dialog.png`);
  await d.eval(`${S}.setDialog(null); true`);

  console.log("ALL INTEGRATION CHECKS PASSED");
}
