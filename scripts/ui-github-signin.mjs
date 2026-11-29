// GitHub sign-in through the browser, with GitHub's two endpoints stood in so nothing is sent anywhere:
// an OAuth app of the user's own, the code shown and its page opened, then the connection once "approved".
import { scratch } from "./scratch.mjs";
const S = `window.__gb.useStore.getState()`;
const OUT = process.env.SHOTS || scratch("shots");

export default async function (d) {
  const step = (m) => console.log("•", m);
  await d.eval(`(async () => { ${S}.setSettings(await window.__gb.api.settingsPatch("profile", { integrations: { githubClientId: "", githubGitAuth: true } })); ${S}.setDialog({ kind: "settings", tab: "integrations" }); return true; })()`);

  step("under Use my own OAuth app, the GitHub card explains the one-time setup");
  await d.waitFor(`!!document.querySelector('[data-own-app="github"] button')`, 10000, "own app option");
  await d.mouse('[data-own-app="github"] button');
  await d.waitFor(`!!document.querySelector('input[aria-label="GitHub client id"]')`, 5000, "client id field");
  await d.mouse('input[aria-label="GitHub client id"]');
  await d.eval(`document.querySelector('input[aria-label="GitHub client id"]').select()`);
  await d.type("stand-in-client-id-42");
  await d.mouse("Save", { byText: true, exact: true, tag: '[data-own-app="github"] button' });
  await d.waitFor(`[...document.querySelectorAll("button")].some(b => b.textContent.includes("Sign in with GitHub") && !b.disabled)`, 5000, "sign-in button");
  const saved = await d.eval(`(() => { const s = ${S}.settings; return s.profiles.find((p) => p.id === s.activeProfile).integrations.githubClientId; })()`);
  if (saved !== "stand-in-client-id-42") throw new Error("client id not saved: " + saved);

  step("signing in shows the code, opens GitHub's page, and connects once approved");
  await d.eval(`(() => {
    const api = window.__gb.api;
    window.__realApi2 = window.__realApi2 ?? { ...api };
    window.__opened = [];
    window.__polls = 0;
    Object.assign(api, {
      deviceSignInStart: async () => ({ deviceCode: "dc1", userCode: "WDJB-MJHT", verificationUri: "https://github.invalid/login/device", interval: 1, expiresIn: 60 }),
      deviceSignInPoll: async () => (++window.__polls < 2 ? { state: "waiting", interval: 1 } : { state: "done", connection: { provider: "github", host: "github.com", user: "rune", login: "", connected: true, builtInApp: false } }),
      openUrl: async (url) => { window.__opened.push(url); },
    });
    return true;
  })()`);
  await d.mouse("Sign in with GitHub", { byText: true, contains: true, tag: "button" });
  await d.waitFor(`(document.querySelector('[data-sign-in-code="github"]')?.innerText ?? "").includes("WDJB-MJHT")`, 5000, "code shown");
  await d.sleep(300);
  await d.screenshot(`${OUT}\\120-github-code.png`);
  if (!(await d.eval(`window.__opened.includes("https://github.invalid/login/device")`))) throw new Error("GitHub's page was not opened");
  await d.waitFor(`[...document.querySelectorAll("[data-sonner-toast]")].some(t => t.innerText.includes("Connected to GitHub as rune"))`, 10000, "connected toast");
  if ((await d.eval(`window.__polls`)) !== 2) throw new Error("expected two checks");

  step("the connection signs git in to GitHub too, and the switch saves");
  const gitAuth = `(() => { const s = ${S}.settings; return s.profiles.find((p) => p.id === s.activeProfile).integrations.githubGitAuth; })()`;
  const gitSwitch = '[data-git-auth="githubGitAuth"] [role="switch"]';
  if ((await d.eval(`document.querySelector('${gitSwitch}')?.getAttribute("aria-checked")`)) !== "true") throw new Error("the switch does not show git sign-in as on");
  await d.mouse(gitSwitch);
  await d.waitFor(`${gitAuth} === false`, 5000, "switch off saved");
  await d.mouse(gitSwitch);
  await d.waitFor(`${gitAuth} === true`, 5000, "switch on saved");

  await d.eval(`(async () => { Object.assign(window.__gb.api, window.__realApi2); ${S}.setSettings(await window.__gb.api.settingsPatch("profile", { integrations: { githubClientId: "" } })); ${S}.setDialog(null); return true; })()`);
  console.log("ALL GITHUB SIGN-IN CHECKS PASSED");
}
