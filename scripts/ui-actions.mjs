// End-to-end UI test on the FIXTURE repository only: it stages, commits, undoes, merges, resolves,
// rewrites history and composes through the real UI. Never point it at a real repository.
import { scratch } from "./scratch.mjs";
const OUT = process.env.SHOTS || scratch("shots");
const S = `window.__gb.useStore.getState()`;

async function resetFixture(d) {
  const { execFileSync } = await import("node:child_process");
  const { fileURLToPath } = await import("node:url");
  const root = scratch("fixture");
  const work = `${root}\\server [fixture]`;
  const open = await d.eval(`${S}.tabs`);
  for (const t of open) {
    if (t.includes("[fixture]"))
      await d.eval(`(async () => { await window.__gb.api.repoClose(${JSON.stringify(t)}); ${S}.closeTab(${JSON.stringify(t)}); window.__gb.qc.removeQueries({ predicate: (q) => q.queryKey[1] === ${JSON.stringify(t)} }); return true; })()`);
  }
  await d.sleep(800);
  execFileSync("node", [fileURLToPath(new URL("./make-fixture.mjs", import.meta.url)), root], { stdio: "ignore" });
  const key = await d.eval(`(async () => { const o = await window.__gb.api.repoOpen(${JSON.stringify(work)}); ${S}.openTab(o.key); ${S}.setActive(o.key); return o.key; })()`);
  await d.waitFor(`document.querySelectorAll("svg circle, svg rect").length > 5`, 20000, "graph after reset");
  return key;
}

export default async function (d) {
  const repo = await resetFixture(d);
  if (!repo || !repo.includes("[fixture]")) throw new Error("refusing: active repository is not the fixture: " + repo);
  const R = JSON.stringify(repo);
  const api = (call) => d.eval(`(async () => await window.__gb.api.${call})()`);
  const step = (m) => console.log("•", m);
  const shot = async (name) => {
    await d.sleep(500);
    await d.screenshot(`${OUT}\\${name}.png`);
  };
  const statusOf = () => api(`status(${R})`);
  const headSubject = async () => (await api(`commitDetail(${R}, (await window.__gb.api.repoInfo(${R})).head.sha)`)).commit.subject;

  // 1. Stage one line through the diff view.
  step("stage a single line");
  await d.eval(`${S}.jumpTo(${R}, "WIP", "wip"); ${S}.setCenter(${R}, { kind: "diff", source: { kind: "wip", path: "[core]/server/main.lua", oldPath: null, staged: false, untracked: false } }); true`);
  await d.waitFor(`document.body.innerText.includes("Stage hunk")`, 15000, "wip diff");
  await d.mouse("line 12 (my local edit)", { byText: true, contains: true, tag: "span" });
  await d.waitFor(`document.body.innerText.includes("Stage 1 line")`, 5000, "selection");
  await d.mouse("Stage 1 line", { byText: true, contains: true, tag: "button" });
  await d.waitFor(`(async () => { const s = await window.__gb.api.status(${R}); return s.staged.some(f => f.path === "[core]/server/main.lua") && s.unstaged.some(f => f.path === "[core]/server/main.lua"); })()`, 10000, "partially staged");
  const staged = await api(`wipFileDiff(${R}, "[core]/server/main.lua", null, true, false, 3)`);
  const stagedAdds = staged.hunks.flatMap((h) => h.lines).filter((l) => l.kind === "+").map((l) => l.text);
  if (stagedAdds.length !== 1 || !stagedAdds[0].includes("my local edit")) throw new Error("wrong staged content: " + JSON.stringify(stagedAdds));
  await shot("20-staged-line");

  // 2. Commit with Ctrl+Enter from the summary box.
  step("commit with Ctrl+Enter");
  await d.eval(`(() => { for (const sel of ['input[placeholder="Summary"]', 'textarea[placeholder^="Description"]']) { const el = document.querySelector(sel); const proto = el instanceof HTMLInputElement ? HTMLInputElement.prototype : HTMLTextAreaElement.prototype; Object.getOwnPropertyDescriptor(proto, "value").set.call(el, ""); el.dispatchEvent(new Event("input", { bubbles: true })); } return true; })()`);
  await d.mouse('input[placeholder="Summary"]');
  await d.type("Local tweak to line 12");
  await d.key("Enter", 2);
  await d.waitFor(`(async () => (await window.__gb.api.commitDetail(${R}, (await window.__gb.api.repoInfo(${R})).head.sha)).commit.subject === "Local tweak to line 12")()`, 10000, "commit created");
  await shot("21-committed");

  // 3. Undo with Ctrl+Z (focus outside inputs) and check the change came back staged.
  step("undo with Ctrl+Z");
  await d.eval(`document.activeElement?.blur(); true`);
  await d.key("z", 2);
  await d.waitFor(`(async () => (await window.__gb.api.commitDetail(${R}, (await window.__gb.api.repoInfo(${R})).head.sha)).commit.subject === "Client fix not pushed yet")()`, 10000, "undo commit");
  const afterUndo = await statusOf();
  if (!afterUndo.staged.some((f) => f.path === "[core]/server/main.lua")) throw new Error("undo lost the staged change");
  await shot("22-undone");

  // 7. Rewrite history: drop the "Module 4 pass 5" commit.
  step("rewrite history: drop a commit");
  const g = await api(`graph(${R}, { limit: 200, wip: false, remotes: false, tags: false, stashes: false })`);
  const base = g.commits.find((c) => c.subject === "Module 3 pass 5").sha;
  await d.eval(`window.__gb.qc.invalidateQueries(); true`);
  await d.eval(`${S}.setCenter(${R}, { kind: "rebase", base: ${JSON.stringify(base)} }); true`);
  await d.waitFor(`[...document.querySelectorAll("div[draggable]")].some(r => r.textContent.includes("Module 4 pass 5"))`, 15000, "rebase rows");
  await d.eval(`(() => { const row = [...document.querySelectorAll("div[draggable]")].find(r => r.textContent.includes("Module 4 pass 5")); [...row.querySelectorAll("button")].find(b => b.textContent === "Drop").click(); return true; })()`);
  await shot("26-rebase-plan");
  await d.mouse("Start rebase", { byText: true, contains: true, tag: "button" });
  await d.waitFor(`(async () => { const g = await window.__gb.api.graph(${R}, { limit: 50, wip: false, remotes: false, tags: false, stashes: false }); return !g.commits.some(c => c.subject === "Module 4 pass 5") && g.commits[0].subject === "Client fix not pushed yet"; })()`, 20000, "commit dropped");
  const st2 = await statusOf();
  if (!st2.unstaged.length && !st2.staged.length) throw new Error("autostash lost the work in progress");
  await shot("27-after-rebase");


  // 4. Commit everything again, then merge the teammate branch that edits the same line.
  step("commit all and merge a conflicting branch");
  await d.mouse("Stage all", { byText: true, exact: true, tag: "button" });
  await d.waitFor(`(async () => { const s = await window.__gb.api.status(${R}); return s.unstaged.length === 0 && s.untracked.length === 0; })()`, 10000, "all staged");
  await d.eval(`(() => { for (const sel of ['input[placeholder="Summary"]', 'textarea[placeholder^="Description"]']) { const el = document.querySelector(sel); const proto = el instanceof HTMLInputElement ? HTMLInputElement.prototype : HTMLTextAreaElement.prototype; Object.getOwnPropertyDescriptor(proto, "value").set.call(el, ""); el.dispatchEvent(new Event("input", { bubbles: true })); } return true; })()`);
  await d.mouse('input[placeholder="Summary"]');
  await d.type("Local tweak to line 12");
  await d.mouse("button[data-commit]");
  await d.waitFor(`(async () => (await window.__gb.api.status(${R})).staged.length === 0)()`, 10000, "commit 2");
  const merged = await api(`merge(${R}, "origin/feature/economy", "auto")`);
  if (!merged.conflicts) throw new Error("expected a conflict");
  await d.eval(`window.__gb.qc.invalidateQueries(); true`);
  await d.waitFor(`[...document.querySelectorAll("button")].some(b => b.textContent.trim() === "Resolve")`, 10000, "merge banner with Resolve");
  await d.mouse("Resolve", { byText: true, exact: true, tag: "button" });
  await d.waitFor(`document.body.innerText.includes("conflicts decided")`, 10000, "conflict view");
  await shot("23-conflict");

  // 5. Take both sides and save.
  step("resolve: take ours and theirs");
  await d.mouse("Use main", { byText: true, contains: true, tag: "button" });
  await d.mouse("Use origin/feature/economy", { byText: true, contains: true, tag: "button" });
  await d.waitFor(`document.body.innerText.includes("1 of 1 conflicts decided")`, 5000, "both chosen");
  await shot("24-conflict-chosen");
  await d.mouse("Save and stage", { byText: true, contains: true, tag: "button" });
  await d.waitFor(`(async () => (await window.__gb.api.status(${R})).conflicted.length === 0)()`, 10000, "resolved");
  const content = await api(`fileAt(${R}, ":0", "[core]/server/main.lua")`).catch(() => null);
  void content;

  // 6. The commit box is prefilled with the merge message; commit the merge.
  step("commit the merge");
  await d.waitFor(`document.querySelector('input[placeholder="Summary"]')?.value.startsWith("Merge")`, 10000, "merge message prefilled");
  await d.mouse("button[data-commit]");
  await d.waitFor(`(async () => (await window.__gb.api.refs(${R})).state.kind === "clean")()`, 10000, "merge committed");
  const head = await api(`commitDetail(${R}, (await window.__gb.api.repoInfo(${R})).head.sha)`);
  if (head.commit.parents.length !== 2) throw new Error("merge commit should have two parents");
  await shot("25-merged");

  // 8. Compose: two new changes split into two commits.
  step("compose two commits");
  await d.eval(`${S}.setCenter(${R}, { kind: "graph" }); true`);
  const nodeFs = await import("node:fs");
  const path = await import("node:path");
  nodeFs.writeFileSync(path.join(repo, "[core]", "client", "compose-a.lua"), "print('a')\n");
  nodeFs.writeFileSync(path.join(repo, "[core]", "client", "compose-b.lua"), "print('b')\n");
  await d.eval(`${S}.setCenter(${R}, { kind: "compose" }); true`);
  await d.waitFor(`document.body.innerText.includes("compose-a.lua") && document.body.innerText.includes("compose-b.lua")`, 15000, "composer units");
  await d.mouse("compose-a.lua", { byText: true, contains: true, tag: "button" });
  await d.eval(`(() => { const t = document.querySelector('textarea[placeholder="Commit message"]'); const set = Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, "value").set; set.call(t, "Add compose A"); t.dispatchEvent(new Event("input", { bubbles: true })); return true; })()`);
  await d.mouse("Add a commit", { byText: true, contains: true, tag: "button" });
  await d.mouse("compose-b.lua", { byText: true, contains: true, tag: "button" });
  await d.eval(`(() => { const ts = [...document.querySelectorAll('textarea[placeholder="Commit message"]')]; const t = ts[1]; const set = Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, "value").set; set.call(t, "Add compose B"); t.dispatchEvent(new Event("input", { bubbles: true })); return true; })()`);
  await shot("28-compose-plan");
  await d.mouse("Create 2 commits", { byText: true, contains: true, tag: "button" });
  await d.waitFor(`(async () => (await window.__gb.api.commitDetail(${R}, (await window.__gb.api.repoInfo(${R})).head.sha)).commit.subject === "Add compose B")()`, 15000, "composed");
  const log = await api(`graph(${R}, { limit: 5, wip: false, remotes: false, tags: false, stashes: false })`);
  const subjects = log.commits.slice(0, 2).map((c) => c.subject);
  if (subjects.join("|") !== "Add compose B|Add compose A") throw new Error("compose order wrong: " + subjects.join("|"));
  await shot("29-composed");
  console.log("ALL UI ACTIONS PASSED");
}
