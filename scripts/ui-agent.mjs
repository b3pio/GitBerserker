// Agent buttons on a FIXTURE repository, with stand-in CLIs (in a fake-agent scratch folder, written here) so nothing
// is sent anywhere: a stand-in records the prompt and arguments and answers in its CLI's shape.
// Checks the real Claude Code CLI only for its version, which stays on this machine.
import { scratch } from "./scratch.mjs";
const OUT = process.env.SHOTS || scratch("shots");
const S = `window.__gb.useStore.getState()`;
const FAKE = scratch("fake-agent");

const STAND_INS = {
  "answer.cmd": [
    "@echo off",
    'more > "%~dp0last-prompt.txt"',
    'echo %* > "%~dp0last-args.txt"',
    'echo {"type":"result","subtype":"success","is_error":false,"result":"Tune the oars\\n\\nLonger strokes row faster."}',
  ],
  "codex.cmd": ["@echo off", 'more > "%~dp0last-prompt.txt"', 'echo %* > "%~dp0last-args.txt"', "echo Tune the oars"],
  "slow.cmd": ["@echo off", 'powershell -NoProfile -Command "Start-Sleep -Seconds 60"'],
};

async function writeStandIns() {
  const { mkdirSync, writeFileSync } = await import("node:fs");
  mkdirSync(FAKE, { recursive: true });
  for (const [name, lines] of Object.entries(STAND_INS)) writeFileSync(`${FAKE}\\${name}`, lines.join("\r\n") + "\r\n");
}

async function makeFixture(d) {
  const { execFileSync } = await import("node:child_process");
  const { fileURLToPath } = await import("node:url");
  const root = scratch("agent");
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
  const { readFileSync, existsSync, rmSync } = await import("node:fs");
  const { execFileSync } = await import("node:child_process");
  await writeStandIns();
  const repo = await makeFixture(d);
  if (!repo.includes("[fixture]")) throw new Error("refusing: not the fixture: " + repo);
  const R = JSON.stringify(repo);
  const step = (m) => console.log("•", m);
  const shot = async (name) => {
    await d.sleep(450);
    await d.screenshot(`${OUT}\\${name}.png`);
  };
  const setAgent = (patch) => d.eval(`(async () => { ${S}.setSettings(await window.__gb.api.settingsPatch("app", { agent: ${JSON.stringify(patch)} })); return true; })()`);
  const button = (label) => d.mouse(label, { byText: true, contains: true, tag: "button" });
  const answerText = () => d.eval(`document.querySelector("[data-agent-answer]")?.innerText ?? ""`);
  const closeAnswer = async () => {
    await d.mouse("Close", { byText: true, exact: true, tag: "[role=dialog] button" });
    await d.waitFor(`!document.querySelector("[data-agent-answer]")`, 5000, "answer closed");
    await d.sleep(300);
  };
  for (const f of ["last-prompt.txt", "last-args.txt"]) if (existsSync(`${FAKE}\\${f}`)) rmSync(`${FAKE}\\${f}`);

  step("Preferences, Agent Integrations: the installed Claude Code is found and named");
  await setAgent({ enabled: true, provider: "claude", userSettings: false, claude: { path: "" } });
  await d.eval(`${S}.setDialog({ kind: "settings", tab: "agents" }); true`);
  await d.waitFor(`document.body.innerText.includes("Agent Integrations") && /Using .+ at /.test(document.body.innerText)`, 15000, "agent version shown");
  await shot("100-agent-prefs");

  step("Test asks the chosen agent for one word");
  await setAgent({ claude: { path: `${FAKE}\\answer.cmd` } });
  await button("Test Claude Code");
  await d.waitFor(`(document.querySelector("[data-agent-test]")?.innerText ?? "").includes("Tune the oars")`, 20000, "test answer");

  step("Codex CLI runs read-only and answers through stdout");
  await setAgent({ provider: "codex", codex: { path: `${FAKE}\\codex.cmd` } });
  await d.sleep(600);
  await button("Test Codex CLI");
  await d.waitFor(`(document.querySelector("[data-agent-test]")?.innerText ?? "").includes("Tune the oars")`, 20000, "codex test answer");
  const codexArgs = readFileSync(`${FAKE}\\last-args.txt`, "utf8");
  for (const a of ["exec", "--sandbox read-only", "--skip-git-repo-check", "--ignore-user-config", "--output-last-message"]) if (!codexArgs.includes(a)) throw new Error(`codex argument ${a} missing: ${codexArgs.slice(0, 300)}`);
  if (!readFileSync(`${FAKE}\\last-prompt.txt`, "utf8").includes("ready")) throw new Error("the codex prompt did not come through stdin");
  await shot("101-agent-test");
  await d.eval(`${S}.setDialog(null); true`);
  await setAgent({ provider: "claude" });

  step("Write with agent fills the message from the changes");
  await d.eval(`${S}.jumpTo(${R}, "WIP", "wip"); true`);
  await d.waitFor(`[...document.querySelectorAll("button")].some(b => b.textContent.includes("Write with agent"))`, 10000, "agent buttons");
  // The message boxes keep a draft per repository path, which outlives a rebuilt fixture.
  await d.eval(`(() => { for (const sel of ['input[placeholder="Summary"]', 'textarea[placeholder^="Description"]']) { const el = document.querySelector(sel); const proto = el instanceof HTMLInputElement ? HTMLInputElement.prototype : HTMLTextAreaElement.prototype; Object.getOwnPropertyDescriptor(proto, "value").set.call(el, ""); el.dispatchEvent(new Event("input", { bubbles: true })); } return true; })()`);
  await d.sleep(600);
  await button("Write with agent");
  await d.waitFor(`document.querySelector('input[placeholder="Summary"]').value === "Tune the oars"`, 20000, "summary filled");
  const body = await d.eval(`document.querySelector('textarea[placeholder^="Description"]').value`);
  if (body !== "Longer strokes row faster.") throw new Error("body " + JSON.stringify(body));
  const prompt = readFileSync(`${FAKE}\\last-prompt.txt`, "utf8");
  if (!prompt.includes("Recent commit subjects") || !prompt.includes("my local edit") && !prompt.includes("staged edit")) throw new Error("the prompt lacks the changes: " + prompt.slice(0, 400));
  const args = readFileSync(`${FAKE}\\last-args.txt`, "utf8");
  for (const a of ["-p", "--safe-mode", "--tools", "--no-session-persistence", "--output-format json"]) if (!args.includes(a)) throw new Error(`argument ${a} missing: ${args.slice(0, 300)}`);
  await shot("102-agent-message");

  step("Review and Explain show the agent's answer without changing anything");
  await button("Review with agent");
  await d.waitFor(`(document.querySelector("[data-agent-answer]")?.innerText ?? "").includes("Tune the oars")`, 20000, "review answer");
  await closeAnswer();
  const sha = await d.eval(`(async () => (await window.__gb.api.graph(${R}, { limit: 50, wip: false, remotes: false, tags: false, stashes: false, hidden: [], solo: [] })).commits[0].sha)()`);
  await d.eval(`${S}.jumpTo(${R}, ${JSON.stringify(sha)}, "commit"); true`);
  await d.waitFor(`[...document.querySelectorAll("button")].some(b => b.textContent.includes("Explain with agent"))`, 10000, "explain button");
  await button("Explain with agent");
  await d.waitFor(`(document.querySelector("[data-agent-answer]")?.innerText ?? "").length > 0`, 20000, "explain answer");
  await shot("103-agent-explain");
  if (!(await answerText()).includes("Tune the oars")) throw new Error("explain answer");
  await closeAnswer();
  if (!readFileSync(`${FAKE}\\last-prompt.txt`, "utf8").includes(sha)) throw new Error("explain prompt lacks the commit");

  step("Stop ends a slow agent, including what it started");
  await setAgent({ claude: { path: `${FAKE}\\slow.cmd` } });
  await d.eval(`${S}.jumpTo(${R}, "WIP", "wip"); true`);
  await d.waitFor(`[...document.querySelectorAll("button")].some(b => b.textContent.includes("Write with agent"))`, 10000, "agent buttons again");
  await button("Write with agent");
  await d.waitFor(`!!document.querySelector("[role=dialog]")`, 5000, "replace prompt");
  await d.sleep(300);
  await d.mouse("Replace", { byText: true, exact: true, tag: "[role=dialog] button" });
  await d.waitFor(`document.body.innerText.includes("The agent is working")`, 10000, "working");
  await d.sleep(1500);
  await button("Stop");
  await d.waitFor(`!document.body.innerText.includes("The agent is working")`, 10000, "stopped");
  await d.sleep(800);
  const left = execFileSync("powershell", ["-NoProfile", "-Command", "@(Get-CimInstance Win32_Process -Filter \"Name='powershell.exe'\" | Where-Object { $_.ProcessId -ne $PID -and $_.CommandLine -like '*Start-Sleep -Seconds 60*' }).Count"], { encoding: "utf8" }).trim();
  if (left !== "0") throw new Error(`${left} stand-in process(es) still running after Stop`);
  const errors = await d.eval(`[...document.querySelectorAll("[data-sonner-toast]")].map(t => t.innerText).filter(t => t.includes("did not answer"))`);
  if (errors.length) throw new Error("Stop should be quiet: " + errors.join(" | "));
  if ((await d.eval(`document.querySelector('input[placeholder="Summary"]').value`)) !== "Tune the oars") throw new Error("a stopped run must leave the message alone");

  await setAgent({ claude: { path: "" }, codex: { path: "" } });
  console.log("ALL AGENT CHECKS PASSED");
}
