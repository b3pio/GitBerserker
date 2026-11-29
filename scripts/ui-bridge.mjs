// Agent bridge on a FIXTURE repository: `berserk open` and `berserk propose-commit` reach the running window
// (a second start hands over its arguments), and a proposed message waits until the user takes it.
// Needs target\release\berserk.exe next to the GitBerserker.exe under test.
import { scratch } from "./scratch.mjs";
const S = `window.__gb.useStore.getState()`;
const OUT = process.env.SHOTS || scratch("shots");

async function makeFixture(d) {
  const { execFileSync } = await import("node:child_process");
  const { fileURLToPath } = await import("node:url");
  const root = scratch("bridge");
  const work = `${root}\\server [fixture]`;
  for (const t of await d.eval(`${S}.tabs`)) {
    if (t.includes("[fixture]"))
      await d.eval(`(async () => { await window.__gb.api.repoClose(${JSON.stringify(t)}); ${S}.closeTab(${JSON.stringify(t)}); window.__gb.qc.removeQueries({ predicate: (q) => q.queryKey[1] === ${JSON.stringify(t)} }); return true; })()`);
  }
  await d.sleep(800);
  execFileSync("node", [fileURLToPath(new URL("./make-fixture.mjs", import.meta.url)), root], { stdio: "ignore" });
  return work;
}

export default async function (d) {
  const { execFileSync } = await import("node:child_process");
  const { fileURLToPath } = await import("node:url");
  const { dirname, join } = await import("node:path");
  const release = join(dirname(fileURLToPath(import.meta.url)), "..", "src-tauri", "target", "release");
  // The second start must name the same scratch folder, or it hands over to an installed copy instead.
  const configDir = (await d.eval(`window.__gb.api.appInfo()`)).configDir;
  if (!configDir.toLowerCase().includes("scratch")) throw new Error("the window under test is not using a scratch config folder: " + configDir);
  const env = { ...process.env, GITBERSERKER_APP: join(release, "GitBerserker.exe"), GITBERSERKER_CONFIG_DIR: configDir };
  const berserk = (...args) => JSON.parse(execFileSync(join(release, "berserk.exe"), args, { encoding: "utf8", env }));
  const work = await makeFixture(d);
  const step = (m) => console.log("•", m);
  const ui = () => d.eval(`(() => { const s = ${S}; const u = s.ui[s.active] ?? {}; return { active: s.active, selected: u.selected, center: u.center }; })()`);

  step("berserk open shows a commit in the running window");
  const sha = execFileSync("git", ["rev-parse", "HEAD~3"], { cwd: work, encoding: "utf8" }).trim();
  berserk("open", "--repo", work, "--commit", "HEAD~3");
  await d.waitFor(`(() => { const s = ${S}; return (s.active ?? "").includes("[fixture]") && s.ui[s.active]?.selected === ${JSON.stringify(sha)}; })()`, 15000, "commit shown");

  step("berserk open --diff shows a file's changes");
  berserk("open", "--repo", work, "--diff", "[core]/server/main.lua");
  await d.waitFor(`(() => { const s = ${S}; const c = s.ui[s.active]?.center; return c?.kind === "diff" && c.source.path === "[core]/server/main.lua"; })()`, 15000, "diff shown");
  await d.waitFor(`document.body.innerText.includes("my local edit")`, 15000, "diff text");

  step("berserk propose-commit waits in the commit box until the user takes it");
  berserk("propose-commit", "--repo", work, "--message", "Tune the oars\n\nLonger strokes row faster.");
  await d.waitFor(`!!document.querySelector("[data-proposal]")`, 15000, "proposal banner");
  if ((await d.eval(`document.querySelector('input[placeholder="Summary"]').value`)) !== "") throw new Error("a proposal must not fill the message by itself");
  await d.sleep(400);
  await d.screenshot(`${OUT}\\110-proposal.png`);
  await d.mouse("Use it", { byText: true, exact: true, tag: "button" });
  await d.waitFor(`document.querySelector('input[placeholder="Summary"]').value === "Tune the oars" && !document.querySelector("[data-proposal]")`, 5000, "proposal used");
  const body = await d.eval(`document.querySelector('textarea[placeholder^="Description"]').value`);
  if (body !== "Longer strokes row faster.") throw new Error("body " + JSON.stringify(body));

  step("berserk stage and unstage");
  let st = berserk("stage", "--repo", work, "--path", "[core]/server/main.lua");
  if (!st.staged.some((f) => f.path === "[core]/server/main.lua")) throw new Error("not staged");
  st = berserk("unstage", "--repo", work, "--path", "[core]/server/main.lua");
  if (st.staged.some((f) => f.path === "[core]/server/main.lua")) throw new Error("still staged");
  let refused = false;
  try {
    berserk("stage", "--repo", work, "--path", "..\\outside.txt");
  } catch {
    refused = true;
  }
  if (!refused) throw new Error("a path outside the repository was staged");
  console.log("state", JSON.stringify(await ui()).slice(0, 160));
  console.log("ALL BRIDGE CHECKS PASSED");
}
