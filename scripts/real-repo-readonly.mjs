// Opens a real repository read-only and reports load timings. Env: REPO, SHOTS.
// Conflict watch is switched off first because test-merges write tree objects into the repository.
import { scratch } from "./scratch.mjs";
const S = `window.__gb.useStore.getState()`;

export default async function (d) {
  const repo = process.env.REPO;
  if (!repo) throw new Error("set REPO");
  await d.eval(`(async () => { const st = ${S}; const s = { ...st.settings, predictEnabled: false }; st.setSettings(s); await window.__gb.api.saveSettings(s); return true; })()`);
  const t0 = Date.now();
  const key = await d.eval(`(async () => { const o = await window.__gb.api.repoOpen(${JSON.stringify(repo)}); ${S}.openTab(o.key); ${S}.setActive(o.key); return o.key; })()`);
  const K = JSON.stringify(key);
  await d.waitFor(`document.querySelectorAll("svg circle, svg rect").length > 10`, 60000, "graph");
  const tGraph = Date.now() - t0;
  const timings = await d.eval(`(async () => {
    const api = window.__gb.api;
    const time = async (f) => { const t = performance.now(); const r = await f(); return [Math.round(performance.now() - t), r]; };
    const [ts, status] = await time(() => api.status(${K}));
    const [tr, refs] = await time(() => api.refs(${K}));
    const [tg, graph] = await time(() => api.graph(${K}, { limit: 4000, wip: true, remotes: true, tags: true, stashes: true }));
    const first = status.unstaged[0];
    const [td] = first ? await time(() => api.wipFileDiff(${K}, first.path, null, false, false, 3)) : [0];
    const [tc] = await time(() => api.commitFiles(${K}, graph.commits[0].sha));
    return { statusMs: ts, refsMs: tr, graphMs: tg, diffMs: td, commitFilesMs: tc, commits: graph.commits.length, lanes: graph.layout.maxWidth, unstaged: status.unstaged.length, untracked: status.untracked.length, refs: refs.refs.length, submodules: (await api.submodulesList(${K})).length };
  })()`);
  console.log(JSON.stringify({ firstGraphPaintMs: tGraph, ...timings }, null, 2));
  await d.sleep(1200);
  await d.screenshot(`${process.env.SHOTS || scratch("shots")}\\40-real-repo.png`);
}
