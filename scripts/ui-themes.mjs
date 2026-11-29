// The theme picker: one list, shipped themes first and then the themes folder, and picking one applies it.
import { scratch } from "./scratch.mjs";
const S = `window.__gb.useStore.getState()`;
const OUT = process.env.SHOTS || scratch("shots");

export default async function (d) {
  const step = (m) => console.log("•", m);
  const before = await d.eval(`${S}.settings.themeId`);
  await d.eval(`(() => { ${S}.setDialog({ kind: "settings", tab: "ui" }); return true; })()`);

  step("one list of themes without headings, shipped ones first");
  await d.waitFor(`!!document.querySelector("[data-theme-list] button")`, 10000, "theme list");
  await d.sleep(400);
  const listed = await d.eval(`window.__gb.api.themesList()`);
  const shown = await d.eval(`[...document.querySelectorAll("[data-theme-list] button")].map((b) => b.innerText.trim())`);
  if (JSON.stringify(shown) !== JSON.stringify(listed.map((t) => t.name))) throw new Error("shown " + JSON.stringify(shown));
  if (shown[0] !== "Berserker Dark" || shown[1] !== "Berserker Light") throw new Error("shipped themes come first: " + JSON.stringify(shown));
  const around = await d.eval(`document.querySelector("[data-theme-list]").parentElement.innerText`);
  if (/install|custom folder|^imported$/im.test(around)) throw new Error("the picker still has headings or install notes: " + around);
  await d.screenshot(`${OUT}\\130-themes.png`);

  const other = listed.find((t) => t.source === "imported" && t.id !== before);
  if (other) {
    step(`picking ${other.name} from the themes folder applies it and saves it`);
    const want = (await d.eval(`window.__gb.api.themeResolve(${JSON.stringify(other.id)})`)).vars["--app-bg"];
    await d.mouse(other.name, { byText: true, exact: true, tag: "[data-theme-list] button" });
    await d.waitFor(`document.documentElement.style.getPropertyValue("--app-bg") === ${JSON.stringify(want)} && ${S}.settings.themeId === ${JSON.stringify(other.id)}`, 5000, "theme applied");
    const back = listed.find((t) => t.id === before);
    if (back) {
      await d.mouse(back.name, { byText: true, exact: true, tag: "[data-theme-list] button" });
      await d.waitFor(`${S}.settings.themeId === ${JSON.stringify(before)}`, 5000, "theme put back");
    }
  }

  await d.eval(`(() => { ${S}.setDialog(null); return true; })()`);
  console.log("ALL THEME CHECKS PASSED");
}
