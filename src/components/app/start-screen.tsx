import { DownloadCloudIcon, FolderGit2Icon, FolderOpenIcon, FolderPlusIcon, GitPullRequestIcon, LayoutGridIcon, XIcon } from "lucide-react";
import { useStore } from "@/lib/store";
import { openRepo } from "@/lib/repo-actions";
import { setSetting } from "@/lib/settings";

function splitDir(p: string) {
  const parts = p.split(/[\\/]/).filter(Boolean);
  return { name: parts[parts.length - 1] ?? p, parent: parts.slice(0, -1).join("\\") };
}

export function StartScreen() {
  const settings = useStore((s) => s.settings);
  const setDialog = useStore((s) => s.setDialog);
  const setHome = useStore((s) => s.setHome);
  const info = useStore((s) => s.appInfo);
  const recent = settings?.recentRepos ?? [];

  const forget = (path: string) => setSetting("app", "recentRepos", recent.filter((r) => r !== path));

  return (
    <div className="flex flex-1 overflow-auto">
      <div className="mx-auto grid w-full max-w-5xl grid-cols-[minmax(0,22rem)_minmax(0,1fr)] gap-14 px-10 py-14">
        <div className="flex flex-col gap-8">
          <div className="flex items-center gap-4">
            <img src="/logo.svg" alt="" className="size-16 object-contain" draggable={false} />
            <div>
              <h1 className="text-[26px] leading-none font-[650] tracking-[-0.01em]">GitBerserker</h1>
              <p className="mt-1.5 text-muted-foreground">Nothing leaves this machine unless you push it.</p>
            </div>
          </div>
          <div className="flex flex-col gap-1">
            {[
              { icon: FolderOpenIcon, label: "Open a repository", hint: "Ctrl+O", act: () => openRepo() },
              { icon: DownloadCloudIcon, label: "Clone a repository", hint: "", act: () => setDialog({ kind: "clone" }) },
              { icon: FolderPlusIcon, label: "Create a new repository", hint: "", act: () => setDialog({ kind: "init" }) },
              { icon: LayoutGridIcon, label: "Workspaces", hint: "", act: () => setHome("workspaces") },
              { icon: GitPullRequestIcon, label: "Launchpad: pull requests and issues", hint: "", act: () => setHome("launchpad") },
            ].map((a) => (
              <button key={a.label} className="flex items-center gap-3 rounded-md px-3 py-2.5 text-left text-[13.5px] hover:bg-row-hover" onClick={a.act}>
                <a.icon className="size-4 text-brand" />
                <span className="flex-1">{a.label}</span>
                {a.hint && <span className="font-mono text-[11px] text-muted-foreground">{a.hint}</span>}
              </button>
            ))}
          </div>
          <div className="mt-auto text-[11.5px] text-muted-foreground">
            {info?.git ? (
              <span>
                git {info.git.version} from {info.git.source}
                {!info.git.meetsMinimum && <span className="text-conflict">; 2.38 or newer is needed for some tools</span>}
              </span>
            ) : (
              <span className="text-del">{info?.gitError ?? "Looking for git…"}</span>
            )}
          </div>
        </div>
        <div className="flex min-w-0 flex-col">
          <h2 className="mb-3 text-[13px] font-semibold text-muted-foreground">Recent</h2>
          {recent.length === 0 ? (
            <p className="text-muted-foreground">Repositories you open show up here.</p>
          ) : (
            <ul className="flex flex-col">
              {recent.map((r) => {
                const { name, parent } = splitDir(r);
                return (
                  <li key={r} className="group flex items-center gap-3 rounded-md px-3 py-2 hover:bg-row-hover">
                    <FolderGit2Icon className="size-4 shrink-0 text-muted-foreground" />
                    <button className="min-w-0 flex-1 text-left" onClick={() => openRepo(r)} title={r}>
                      <div className="truncate text-[13.5px] font-medium">{name}</div>
                      <div className="truncate font-mono text-[11px] text-muted-foreground">{parent}</div>
                    </button>
                    <button className="rounded p-1 opacity-0 group-hover:opacity-60 hover:bg-row-hover hover:opacity-100" title="Remove from recent" onClick={() => forget(r)}>
                      <XIcon className="size-3.5" />
                    </button>
                  </li>
                );
              })}
            </ul>
          )}
        </div>
      </div>
    </div>
  );
}
