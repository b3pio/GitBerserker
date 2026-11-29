// GitHub/GitLab UI test on a FIXTURE repository whose origin points at github.invalid, so nothing can reach a
// real service: connecting fails at DNS, and the lists come from a stand-in for the app's own commands.
// Run with the release build started by scripts/launch.ps1 and a scratch config folder.
import { scratch } from "./scratch.mjs";
const OUT = process.env.SHOTS || scratch("shots");
const S = `window.__gb.useStore.getState()`;
const HOST = "github.invalid";

async function makeFixture(d) {
  const { execFileSync } = await import("node:child_process");
  const { fileURLToPath } = await import("node:url");
  const root = scratch("hosting");
  const work = `${root}\\server [fixture]`;
  for (const t of await d.eval(`${S}.tabs`)) {
    if (t.includes("[fixture]"))
      await d.eval(`(async () => { await window.__gb.api.repoClose(${JSON.stringify(t)}); ${S}.closeTab(${JSON.stringify(t)}); window.__gb.qc.removeQueries({ predicate: (q) => q.queryKey[1] === ${JSON.stringify(t)} }); return true; })()`);
  }
  await d.sleep(800);
  execFileSync("node", [fileURLToPath(new URL("./make-fixture.mjs", import.meta.url)), root], { stdio: "ignore" });
  const git = (...args) => execFileSync("git", args, { cwd: work, encoding: "utf8" });
  git("reset", "-q", "--hard");
  git("clean", "-fdq");
  git("branch", "pr/9", "hotfix/lua-error");
  git("remote", "set-url", "origin", `https://${HOST}/rune/saga.git`);
  const key = await d.eval(`(async () => { const o = await window.__gb.api.repoOpen(${JSON.stringify(work)}); ${S}.openTab(o.key); ${S}.setActive(o.key); return o.key; })()`);
  await d.waitFor(`document.querySelectorAll("svg circle, svg rect").length > 5`, 20000, "graph");
  return key;
}

const item = (o) => ({ provider: "github", kind: "pr", repo: "rune/saga", head: "", base: "", draft: false, cross: false, updated: "2026-10-14T09:00:00Z", ...o, url: `https://${HOST}/rune/saga/${o.kind === "issue" ? "issues" : "pull"}/${o.number}` });
const PULLS = [
  item({ number: 7, title: "Rebalance economy values", author: "cara", head: "feature/economy", base: "main" }),
  item({ number: 9, title: "Fix nil value in server main", author: "ben", head: "patch-1", base: "main", draft: true, cross: true, updated: "2026-10-13T09:00:00Z" }),
];
const LAUNCHPAD = {
  mine: [
    item({ number: 22, title: "Tidy the saga index", author: "rune", head: "chore/index", base: "main", updated: "2026-10-15T08:00:00Z" }),
    item({ number: 21, title: "Open garage through an event", author: "rune", head: "feature/garage", base: "main" }),
  ],
  review: [PULLS[0]],
  issues: [item({ kind: "issue", number: 3, title: "Garage door sticks", author: "ann" })],
  errors: ["GitLab: the token was refused"],
};

/**
 * Stands in for the app's calls that would talk to GitHub; everything else reaches the app. Pages are recorded,
 * not opened. (Tauri's own invoke cannot be replaced, so this swaps entries of the app's api object.)
 */
const MOCK = `(() => {
  const api = window.__gb.api;
  if (!window.__realApi) window.__realApi = { ...api };
  const real = window.__realApi;
  window.__opened = [];
  window.__created = null;
  const PULLS = ${JSON.stringify(PULLS)};
  const LAUNCHPAD = ${JSON.stringify(LAUNCHPAD)};
  Object.assign(api, {
    integrationsStatus: async () => [{ provider: "github", host: "${HOST}", user: "rune", connected: true, builtInApp: false }, { provider: "gitlab", host: "gitlab.com", user: "", connected: false, builtInApp: false }],
    repoHosting: async (repo) => { const h = await real.repoHosting(repo); return h && { ...h, connected: true }; },
    repoPullRequests: async () => PULLS,
    launchpad: async () => LAUNCHPAD,
    pullRequestFetch: async (repo, n) => "pr/" + n,
    pullRequestCreate: async (repo, o) => { window.__created = o; return { ...PULLS[0], number: 21, title: o.title, head: o.head, base: o.base, draft: o.draft, url: "https://${HOST}/rune/saga/pull/21" }; },
    openUrl: async (url) => { window.__opened.push(url); },
  });
  window.__gb.qc.invalidateQueries({ predicate: (q) => q.queryKey[0] === "hosting" || q.queryKey[0] === "connections" });
  return true;
})()`;
export default async function (d) {
  const repo = await makeFixture(d);
  if (!repo.includes("[fixture]")) throw new Error("refusing: not the fixture: " + repo);
  const R = JSON.stringify(repo);
  const step = (m) => console.log("•", m);
  const shot = async (name) => {
    await d.sleep(450);
    await d.screenshot(`${OUT}\\${name}.png`);
  };
  const text = () => d.eval(`document.body.innerText`);
  const toasts = () => d.eval(`[...document.querySelectorAll("[data-sonner-toast]")].map(t => t.innerText).join("\\n")`);
  const menu = async (label) => {
    await d.waitFor(`[...document.querySelectorAll("[role=menuitem]")].some(e => e.textContent.trim().startsWith(${JSON.stringify(label)}))`, 5000, "menu item " + label);
    await d.mouse(label, { byText: true, tag: "[role=menuitem]" });
  };
  /** Right-clicks the first span with exactly this text: in the sidebar when `side`, else anywhere (the graph comes before the details panel). */
  const rightClick = async (label, side = true) => {
    const scope = side ? `document.querySelector('input[placeholder="Filter branches, tags, stashes"]').parentElement.parentElement` : "document";
    const box = await d.eval(`(() => { const el = [...${scope}.querySelectorAll("span")].find(e => e.textContent.trim() === ${JSON.stringify(label)}); if (!el) return null; el.scrollIntoView({ block: "center" }); const r = el.getBoundingClientRect(); return { x: r.left + r.width / 2, y: r.top + r.height / 2 }; })()`);
    if (!box) throw new Error("nothing to right-click: " + label);
    for (const type of ["mouseMoved", "mousePressed", "mouseReleased"]) await d.send("Input.dispatchMouseEvent", { type, x: box.x, y: box.y, button: "right", clickCount: 1 });
  };
  const headBranch = () => d.eval(`(async () => (await window.__gb.api.refs(${R})).head.branch)()`);
  const lastOpened = () => d.eval(`window.__opened.at(-1) ?? ""`);

  step("the remote on a GitHub server is recognised; nothing is connected yet");
  await d.eval(`(async () => { ${S}.setSettings(await window.__gb.api.settingsPatch("profile", { integrations: { githubHost: "${HOST}" } })); return true; })()`);
  await d.waitFor(`document.body.innerText.includes("Pull requests") && document.body.innerText.includes("Connect GitHub")`, 10000, "pull request section");
  await shot("60-pr-section-unconnected");

  step("Preferences, Git Integrations: a token for an unreachable server is refused with the reason");
  await d.mouse("Connect GitHub", { byText: true, exact: true, tag: "button" });
  await d.waitFor(`!!document.querySelector("#github-token")`, 5000, "integrations panel");
  await d.mouse("#github-token");
  await d.type("not-a-real-token");
  await d.mouse('section[aria-label="GitHub"] button[type=submit]');
  await d.waitFor(`[...document.querySelectorAll("[data-sonner-toast]")].some(t => t.innerText.includes("GitHub was not connected"))`, 30000, "connect error toast");
  await shot("61-integrations-error");
  const status = await d.eval(`window.__gb.api.integrationsStatus()`);
  if (status.some((c) => c.connected)) throw new Error("a refused token was kept: " + JSON.stringify(status));
  await d.eval(`${S}.setDialog(null); true`);

  step("connected: load the open pull requests on request");
  await d.eval(MOCK);
  await d.waitFor(`document.body.innerText.includes("Load open pull requests of rune/saga")`, 10000, "load button");
  await d.mouse("Load open pull requests of rune/saga", { byText: true, tag: "button" });
  await d.waitFor(`document.body.innerText.includes("Rebalance economy values") && document.body.innerText.includes("Fix nil value in server main")`, 10000, "pull request rows");
  await shot("62-pr-list");

  step("check out a pull request from this repository: a local branch tracking it");
  await d.eval(`(() => { const el = [...document.querySelectorAll("span")].find(s => s.textContent === "Rebalance economy values"); el.parentElement.dispatchEvent(new MouseEvent("dblclick", { bubbles: true })); return true; })()`);
  await d.waitFor(`(async () => (await window.__gb.api.refs(${R})).head.branch === "feature/economy")()`, 15000, "feature/economy checked out");
  const tracking = await d.eval(`(async () => (await window.__gb.api.refs(${R})).refs.find(r => r.kind === "local" && r.short === "feature/economy").upstream)()`);
  if (tracking !== "origin/feature/economy") throw new Error("checked-out pull request does not track its branch: " + tracking);

  step("check out a pull request from a fork: fetched into pr/9");
  await rightClick("Fix nil value in server main");
  await menu("Check out as pr/9");
  await d.waitFor(`(async () => (await window.__gb.api.refs(${R})).head.branch === "pr/9")()`, 15000, "pr/9 checked out");

  step("open a pull request on the service");
  await rightClick("Fix nil value in server main");
  await menu("Open on GitHub");
  await d.waitFor(`window.__opened.length > 0`, 5000, "opened page");
  if ((await lastOpened()) !== PULLS[1].url) throw new Error("opened " + (await lastOpened()));

  step("branch menu: open the branch, create a pull request from it");
  await rightClick("garage");
  await menu("Open feature/garage on GitHub");
  await d.waitFor(`(window.__opened.at(-1) ?? "").endsWith("/tree/feature/garage")`, 5000, "branch page " + (await lastOpened()));
  if ((await lastOpened()) !== `https://${HOST}/rune/saga/tree/feature/garage`) throw new Error("branch page " + (await lastOpened()));
  await rightClick("garage");
  await menu("Create pull request from feature/garage");
  await d.waitFor(`document.body.innerText.includes("On GitHub, in rune/saga.")`, 5000, "pull request dialog");
  const title = await d.eval(`[...document.querySelectorAll("[role=dialog] input")].find(i => !i.type || i.type === "text").value`);
  if (title !== "Open garage through an event") throw new Error("title should start as the tip's subject: " + title);
  const into = await d.eval(`document.querySelector('[aria-label="Into branch"]').value`);
  if (into !== "main") throw new Error("base should default to main: " + into);
  await d.mouse('[role=dialog] textarea');
  await d.type("Garage opens through an event now.");
  await shot("63-pr-dialog");
  await d.mouse("Create pull request", { byText: true, exact: true, tag: "button" });
  await d.waitFor(`!!window.__created`, 10000, "create called");
  const created = await d.eval(`window.__created`);
  if (created.head !== "feature/garage" || created.base !== "main" || created.body !== "Garage opens through an event now." || created.draft) throw new Error("created with " + JSON.stringify(created));
  await d.waitFor(`[...document.querySelectorAll("[data-sonner-toast]")].some(t => t.innerText.includes("Opened pull request #21"))`, 5000, "created toast");
  await d.waitFor(`document.body.innerText.includes("#21")`, 5000, "new pull request listed");

  step("a branch that is not on the remote yet says it will be pushed first");
  await rightClick("lua-error");
  await menu("Create pull request from hotfix/lua-error");
  await d.waitFor(`document.body.innerText.includes("hotfix/lua-error does not track origin/hotfix/lua-error yet; it is pushed to origin/hotfix/lua-error first")`, 5000, "push-first note");
  await shot("64-pr-dialog-unpushed");
  await d.mouse("Cancel", { byText: true, exact: true, tag: "button" });
  await d.sleep(400);

  step("commit and file menus link to the service");
  const sha = await d.eval(`(async () => (await window.__gb.api.graph(${R}, { limit: 100, wip: false, remotes: false, tags: false, stashes: false, hidden: [], solo: [] })).commits.find(c => c.subject === "Document how to run").sha)()`);
  await d.eval(`${S}.jumpTo(${R}, ${JSON.stringify(sha)}, "commit"); true`);
  await d.sleep(600);
  await rightClick("Document how to run", false);
  await menu("Open commit on GitHub");
  await d.waitFor(`(window.__opened.at(-1) ?? "").includes("/commit/")`, 5000, "commit page");
  if ((await lastOpened()) !== `https://${HOST}/rune/saga/commit/${sha}`) throw new Error("commit page " + (await lastOpened()));
  await d.waitFor(`[...document.querySelectorAll("span")].some(s => s.textContent.trim() === "README.md")`, 10000, "commit files");
  await rightClick("README.md", false);
  await menu("Open file on GitHub");
  await d.waitFor(`(window.__opened.at(-1) ?? "").includes("/blob/")`, 5000, "file page");
  if ((await lastOpened()) !== `https://${HOST}/rune/saga/blob/${sha}/README.md`) throw new Error("file page " + (await lastOpened()));

  step("Launchpad: three lists, and a failed service is named");
  await d.mouse('button[title="Start page"]');
  await d.mouse("Launchpad: pull requests and issues", { byText: true, contains: true, tag: "button" });
  await d.waitFor(`document.body.innerText.includes("Waiting for my review") && document.body.innerText.includes("Garage door sticks")`, 10000, "launchpad lists");
  if (!(await text()).includes("GitLab: the token was refused")) throw new Error("launchpad error not shown");
  await shot("65-launchpad");
  await d.mouse("Garage door sticks", { byText: true, contains: true, tag: "button" });
  await d.waitFor(`(window.__opened.at(-1) ?? "").endsWith("/issues/3")`, 5000, "issue page");

  step("Launchpad: pin, snooze and saved views stay on this machine");
  const mineOrder = () => d.eval(`[...document.querySelector('section[aria-label="My pull requests"]').querySelectorAll("[data-item]")].map(e => e.getAttribute("data-item").split(":").pop())`);
  if ((await mineOrder()).join() !== "22,21") throw new Error("unexpected order " + (await mineOrder()));
  await d.mouse('[data-item="github:rune/saga:pr:21"] button[aria-label="Pin"]');
  await d.waitFor(`[...document.querySelector('section[aria-label="My pull requests"]').querySelectorAll("[data-item]")][0]?.getAttribute("data-item").endsWith(":21")`, 5000, "pinned first");
  await d.mouse('[data-item="github:rune/saga:pr:22"] button[aria-label="Snooze"]');
  await d.sleep(300);
  await d.mouse("Until it changes", { byText: true, exact: true, tag: "[role=menuitem]" });
  await d.waitFor(`!document.querySelector('[data-item="github:rune/saga:pr:22"]') && document.body.innerText.includes("Show 1 snoozed")`, 5000, "snoozed away");
  await d.mouse("Show 1 snoozed", { byText: true, contains: true, tag: "label" });
  await d.waitFor(`(document.querySelector('[data-item="github:rune/saga:pr:22"]')?.innerText ?? "").includes("snoozed until it changes")`, 5000, "snoozed shown");
  await d.mouse('[data-item="github:rune/saga:pr:22"] button[aria-label="Wake up"]');
  await d.waitFor(`!document.body.innerText.includes("snoozed until it changes")`, 5000, "woken");
  await d.mouse('input[aria-label="Filter"]');
  await d.type("garage");
  await d.waitFor(`document.body.innerText.includes("Nothing to review.") && !document.querySelector('[data-item="github:rune/saga:pr:22"]')`, 5000, "filtered");
  await d.mouse("Save view", { byText: true, contains: true, tag: "button" });
  await d.waitFor(`!!document.querySelector("[role=dialog] input")`, 5000, "name prompt");
  await d.sleep(300);
  await d.eval(`(() => { const el = document.querySelector("[role=dialog] input"); Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value").set.call(el, "Garage"); el.dispatchEvent(new Event("input", { bubbles: true })); return true; })()`);
  await d.mouse("Save view", { byText: true, exact: true, tag: "[role=dialog] button" });
  await d.waitFor(`[...document.querySelectorAll("button")].some(b => b.textContent === "Garage")`, 5000, "view chip");
  await d.waitFor(`!document.querySelector("[role=dialog]")`, 5000, "prompt closed");
  await d.sleep(300);
  await d.mouse('button[aria-label="Clear the filter"]');
  await d.waitFor(`!!document.querySelector('[data-item="github:rune/saga:pr:22"]')`, 5000, "filter cleared");
  await d.mouse("Garage", { byText: true, exact: true, tag: "button" });
  await d.waitFor(`document.querySelector('input[aria-label="Filter"]').value === "garage"`, 5000, "view applied");
  await shot("66-launchpad-pins");
  const lp = await d.eval(`${S}.settings.launchpad`);
  if (!lp.pinned.includes("github:rune/saga:pr:21") || lp.views[0]?.name !== "Garage" || Object.keys(lp.snoozed).length) throw new Error("launchpad state " + JSON.stringify(lp));
  await d.eval(`(async () => { ${S}.setSettings(await window.__gb.api.settingsPatch("app", { launchpad: { pinned: [], views: [] } })); return true; })()`);
  console.log("toasts seen:", (await toasts()).split("\n").filter(Boolean).slice(-3).join(" | "));

  await d.eval(`(() => { if (window.__realApi) Object.assign(window.__gb.api, window.__realApi); return true; })()`);
  await d.eval(`(async () => { ${S}.setSettings(await window.__gb.api.settingsPatch("profile", { integrations: { githubHost: "github.com" } })); ${S}.setActive(${R}); return true; })()`);
  step("Bitbucket and Azure DevOps remotes are recognised and linked, with nothing sent anywhere");
  const { execFileSync } = await import("node:child_process");
  const setOrigin = async (url) => {
    execFileSync("git", ["remote", "set-url", "origin", url], { cwd: repo });
    await d.eval(`window.__gb.qc.invalidateQueries({ predicate: (q) => q.queryKey[0] === "hosting" }); true`);
  };
  const link = (sha) => d.eval(`window.__gb.api.hostingLink(${R}, { kind: "commit", sha: ${JSON.stringify(sha)} })`);
  await setOrigin("git@bitbucket.org:vikings/saga.git");
  await d.waitFor(`document.body.innerText.includes("Connect Bitbucket")`, 10000, "bitbucket section");
  if ((await link(sha)) !== `https://bitbucket.org/vikings/saga/commits/${sha}`) throw new Error("bitbucket link " + (await link(sha)));
  await setOrigin("https://dev.azure.com/vikings/Saga%20Project/_git/longship");
  await d.waitFor(`document.body.innerText.includes("Connect Azure DevOps")`, 10000, "azure section");
  if ((await link(sha)) !== `https://dev.azure.com/vikings/Saga%20Project/_git/longship/commit/${sha}`) throw new Error("azure link " + (await link(sha)));
  await d.eval(`${S}.setDialog({ kind: "settings", tab: "integrations" }); true`);
  await d.waitFor(`["GitHub", "GitLab", "GitLab Self-Managed", "Bitbucket", "Bitbucket Data Center", "Azure DevOps"].every(n => !!document.querySelector('section[aria-label="' + n + '"]'))`, 10000, "six services");
  await d.mouse("#azure-host");
  await d.type("dev.azure.com");
  await d.mouse("#azure-token");
  await d.type("not-a-real-token");
  await d.mouse('section[aria-label="Azure DevOps"] button[type=submit]');
  await d.waitFor(`[...document.querySelectorAll("[data-sonner-toast]")].some(t => t.innerText.includes("give the organization too"))`, 10000, "organization asked for before any request");
  await shot("67-five-services");
  await d.eval(`${S}.setDialog(null); true`);
  await setOrigin(`https://${HOST}/rune/saga.git`);
  console.log("ALL HOSTING CHECKS PASSED");
}
