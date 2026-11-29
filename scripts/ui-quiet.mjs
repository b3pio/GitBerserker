// A repository nobody touches must stay quiet: a FIXTURE with a modified Git LFS file (whose `git status`
// runs LFS's clean filter, which writes temp files under .git\lfs) and a submodule. Counts the app's
// fetches over ten idle seconds.
import { scratch } from "./scratch.mjs";
const S = `window.__gb.useStore.getState()`;

async function makeFixture(d) {
  const { execFileSync } = await import("node:child_process");
  const { fileURLToPath } = await import("node:url");
  const { writeFileSync } = await import("node:fs");
  const root = scratch("quiet");
  const work = `${root}\\server [fixture]`;
  for (const t of await d.eval(`${S}.tabs`)) {
    if (t.includes("[fixture]"))
      await d.eval(`(async () => { await window.__gb.api.repoClose(${JSON.stringify(t)}); ${S}.closeTab(${JSON.stringify(t)}); window.__gb.qc.removeQueries({ predicate: (q) => q.queryKey[1] === ${JSON.stringify(t)} }); return true; })()`);
  }
  await d.sleep(800);
  execFileSync("node", [fileURLToPath(new URL("./make-fixture.mjs", import.meta.url)), root], { stdio: "ignore" });
  const git = (...args) => execFileSync("git", args, { cwd: work, encoding: "utf8", env: { ...process.env, GIT_LITERAL_PATHSPECS: "0" } });
  git("lfs", "install", "--local");
  git("lfs", "track", "*.bin");
  writeFileSync(`${work}\\asset.bin`, Buffer.alloc(4096, 7));
  git("add", ".gitattributes", "asset.bin");
  git("commit", "-q", "-m", "Add an LFS asset", "--", ".gitattributes", "asset.bin");
  writeFileSync(`${work}\\asset.bin`, Buffer.alloc(4096, 9));
  const key = await d.eval(`(async () => { const o = await window.__gb.api.repoOpen(${JSON.stringify(work)}); ${S}.openTab(o.key); ${S}.setActive(o.key); return o.key; })()`);
  await d.waitFor(`document.querySelectorAll("svg circle, svg rect").length > 5`, 20000, "graph");
  return key;
}

export default async function (d) {
  const repo = await makeFixture(d);
  if (!repo.includes("[fixture]")) throw new Error("refusing: not the fixture: " + repo);
  await d.sleep(4000);
  await d.eval(`(() => {
    window.__fetches = [];
    if (window.__quietOff) window.__quietOff();
    window.__quietOff = window.__gb.qc.getQueryCache().subscribe((e) => {
      if (e.type === "updated" && e.action?.type === "fetch") window.__fetches.push(e.query.queryKey[0]);
    });
    return true;
  })()`);
  await d.sleep(10000);
  const fetches = await d.eval(`window.__fetches`);
  const counts = fetches.reduce((m, k) => ((m[k] = (m[k] ?? 0) + 1), m), {});
  console.log("fetches in 10 idle seconds:", fetches.length, JSON.stringify(counts));
  if (fetches.length > 3) throw new Error("the idle repository keeps refreshing");

  // Real changes from outside still show up: a branch made by another tool and an edited file.
  const { execFileSync } = await import("node:child_process");
  const { appendFileSync } = await import("node:fs");
  execFileSync("git", ["branch", "made-elsewhere"], { cwd: repo });
  await d.waitFor(`document.body.innerText.includes("made-elsewhere")`, 10000, "outside branch shown");
  appendFileSync(`${repo}\\README.md`, "edited elsewhere\n");
  await d.waitFor(`(async () => (await window.__gb.qc.getQueryData(["status", ${JSON.stringify(repo)}]))?.unstaged.some((f) => f.path === "README.md"))()`, 10000, "outside edit shown");
  console.log("QUIET CHECK PASSED");
}
