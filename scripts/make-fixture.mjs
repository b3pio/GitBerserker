// Builds a throwaway repository with enough shape to exercise the UI.
// Usage: node scripts/make-fixture.mjs <empty-or-missing-dir>
import { execFileSync } from "node:child_process";
import { mkdirSync, writeFileSync, rmSync, existsSync } from "node:fs";
import { join } from "node:path";

const root = process.argv[2];
if (!root) throw new Error("usage: make-fixture.mjs <dir>");
if (existsSync(root)) rmSync(root, { recursive: true, force: true });
const work = join(root, "server [fixture]");
const bare = join(root, "origin.git");
mkdirSync(work, { recursive: true });

const git = (args, cwd = work) => execFileSync("git", args, { cwd, encoding: "utf8", env: { ...process.env, GIT_AUTHOR_DATE: date(), GIT_COMMITTER_DATE: date() } });
let t = Date.parse("2026-09-01T10:00:00Z") / 1000;
function date() {
  t += 3600 * 7;
  return `${t} +0000`;
}
const write = (rel, text) => {
  const p = join(work, rel);
  mkdirSync(join(p, ".."), { recursive: true });
  writeFileSync(p, text);
};
const commit = (msg, author = "Rune Dev <dev@fixture.local>") => {
  git(["add", "-A"]);
  git(["-c", `user.name=${author.split(" <")[0]}`, "-c", `user.email=${author.split("<")[1].replace(">", "")}`, "commit", "-q", "-m", msg]);
};

git(["init", "-q", "-b", "main"]);
git(["config", "user.name", "Rune Dev"]);
git(["config", "user.email", "dev@fixture.local"]);
git(["config", "core.autocrlf", "false"]);

const lua = (n) => Array.from({ length: 40 }, (_, i) => `local value${i} = ${i * n} -- line ${i + 1}`).join("\n") + "\n";
write("[core]/server/main.lua", lua(1));
write("[core]/client/main.lua", lua(2));
write("README.md", "# Fixture server\n\nUsed by GitBerserker smoke tests.\n");
commit("Initial resources");
write("[core]/server/main.lua", lua(1).replace("line 5", "line 5 (tuned)"));
commit("Tune server values");
write("[assets]/[maps]/bank/manifest.lua", "name = 'bank'\nkind = 'map'\n");
commit("Add bank map resource", "Ann Mapper <ann@fixture.local>");

git(["switch", "-q", "-c", "feature/garage"]);
write("[core]/client/garage.lua", "RegisterCommand('garage', function()\n  print('open garage')\nend)\n");
commit("Add garage command");
write("[core]/client/garage.lua", "RegisterCommand('garage', function()\n  print('open garage')\n  TriggerEvent('garage:open')\nend)\n");
commit("Open garage through an event");
git(["switch", "-q", "main"]);
write("README.md", "# Fixture server\n\nUsed by GitBerserker smoke tests.\n\nRun with the server script.\n");
commit("Document how to run");
git(["merge", "-q", "--no-ff", "-m", "Merge feature/garage", "feature/garage"]);
git(["tag", "-a", "v1.0", "-m", "First release"]);

git(["switch", "-q", "-c", "hotfix/lua-error", "HEAD~2"]);
write("[core]/server/main.lua", lua(1).replace("line 30", "line 30 (fixed nil)"));
commit("Fix nil value in server main", "Ben Scripter <ben@fixture.local>");
git(["switch", "-q", "main"]);
for (let i = 0; i < 25; i++) {
  write(`[core]/server/module${i % 5}.lua`, lua(i + 3));
  commit(`Module ${i % 5} pass ${Math.floor(i / 5) + 1}`, i % 3 === 0 ? "Ann Mapper <ann@fixture.local>" : "Rune Dev <dev@fixture.local>");
}

execFileSync("git", ["clone", "-q", "--bare", work, bare]);
git(["remote", "add", "origin", bare]);
git(["fetch", "-q", "origin"]);
git(["branch", "-q", "--set-upstream-to=origin/main", "main"]);
git(["branch", "-q", "--set-upstream-to=origin/feature/garage", "feature/garage"]);

// A teammate pushes something that will conflict with local work.
const mate = join(root, "teammate");
execFileSync("git", ["clone", "-q", bare, mate]);
const mgit = (args) => execFileSync("git", args, { cwd: mate, encoding: "utf8" });
mgit(["config", "user.name", "Cara Teammate"]);
mgit(["config", "user.email", "cara@fixture.local"]);
mgit(["switch", "-q", "-c", "feature/economy"]);
writeFileSync(join(mate, "[core]", "server", "main.lua"), lua(1).replace("line 12", "line 12 (economy rebalance)"));
mgit(["commit", "-qam", "Rebalance economy values"]);
mgit(["push", "-q", "origin", "feature/economy"]);
git(["fetch", "-q", "origin"]);

// Local commit not yet pushed, a stash, and work in progress.
write("[core]/client/main.lua", lua(2).replace("line 3", "line 3 (client fix)"));
commit("Client fix not pushed yet");
write("README.md", "# Fixture server\n\nStashed note.\n");
git(["stash", "push", "-q", "-m", "Half-done readme"]);
write("[core]/server/main.lua", lua(1).replace("line 5", "line 5 (tuned)").replace("line 12", "line 12 (my local edit)").replace("line 38", "line 38 (another edit)"));
write("[core]/client/main.lua", lua(2).replace("line 3", "line 3 (client fix)").replace("line 20", "line 20 (staged edit)"));
git(["add", "[core]/client/main.lua"]);
write("[assets]/[maps]/bank/stream/notes [draft].txt", "untracked notes\n");
write("[assets]/[vehicles]/new car.meta", "<vehicles/>\n");

console.log(work);
