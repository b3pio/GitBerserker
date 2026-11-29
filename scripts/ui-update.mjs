// Updates from a release folder: a newer release shows the Update button and its notes, and an installer
// that fails its checksum is refused before anything runs. Nothing is installed by this test.
import { scratch } from "./scratch.mjs";
const S = `window.__gb.useStore.getState()`;
const OUT = process.env.SHOTS || scratch("shots");
const DIR = scratch("releases-test");

export default async function (d) {
  const { mkdirSync, writeFileSync } = await import("node:fs");
  const step = (m) => console.log("•", m);
  mkdirSync(DIR, { recursive: true });
  writeFileSync(`${DIR}\\GitBerserker_9.9.9_x64-setup.exe`, "not really an installer");
  writeFileSync(`${DIR}\\latest.json`, JSON.stringify({ version: "9.9.9", date: "2026-10-20T10:00:00Z", notes: "- Faster graph\n- No more refresh loop", installer: "GitBerserker_9.9.9_x64-setup.exe", sha256: "0".repeat(64) }));
  const setUpdate = (patch) => d.eval(`(async () => { ${S}.setSettings(await window.__gb.api.settingsPatch("app", { update: ${JSON.stringify(patch)} })); return true; })()`);

  step("Check now finds a newer release in the folder and the title bar offers it");
  await setUpdate({ source: DIR, check: true });
  await d.eval(`${S}.setDialog({ kind: "settings", tab: "updates" }); true`);
  await d.waitFor(`[...document.querySelectorAll("button")].some(b => b.textContent.includes("Check now"))`, 10000, "updates tab");
  await d.mouse("Check now", { byText: true, contains: true, tag: "button" });
  await d.waitFor(`(document.querySelector("[data-update-result]")?.innerText ?? "").includes("9.9.9 is ready")`, 10000, "check result");
  await d.eval(`${S}.setDialog(null); true`);
  await d.waitFor(`[...document.querySelectorAll("button")].some(b => b.textContent.includes("Update to 9.9.9"))`, 5000, "update button");

  step("the dialog shows the notes, and a bad installer is refused before it runs");
  await d.mouse("Update to 9.9.9", { byText: true, contains: true, tag: "button" });
  await d.waitFor(`(document.querySelector("[data-update-notes]")?.innerText ?? "").includes("No more refresh loop")`, 5000, "notes");
  await d.sleep(300);
  await d.screenshot(`${OUT}\\130-update-dialog.png`);
  await d.mouse("Update and restart", { byText: true, contains: true, tag: "button" });
  await d.waitFor(`[...document.querySelectorAll("[data-sonner-toast]")].some(t => t.innerText.includes("does not match its checksum"))`, 15000, "checksum refusal");
  await d.mouse("Later", { byText: true, exact: true, tag: "button" });

  await setUpdate({ source: "" });
  await d.eval(`${S}.setUpdate(null); true`);
  console.log("ALL UPDATE CHECKS PASSED");
}
