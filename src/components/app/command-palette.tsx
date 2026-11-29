import { useQueryClient } from "@tanstack/react-query";
import { Command, CommandDialog, CommandEmpty, CommandGroup, CommandInput, CommandItem, CommandList, CommandShortcut } from "@/components/ui/command";
import { useStore } from "@/lib/store";
import { api } from "@/lib/api";
import { run } from "@/lib/actions";
import type { RefsPayload } from "@/lib/types";
import { openLink } from "@/lib/hosting";
import { checkForUpdates } from "@/lib/updates";
import { activateTab, checkoutBranch, discardAll, fetchAll, newBranch, openInEditor, openRepo, openTerminal, popStash, pull, push, redo, refresh, revealPath, stashQuick, undo } from "@/lib/repo-actions";

export function CommandPalette() {
  const open = useStore((s) => s.paletteOpen);
  const setOpen = useStore((s) => s.setPaletteOpen);
  const repo = useStore((s) => s.active);
  const tabs = useStore((s) => s.tabs);
  const settings = useStore((s) => s.settings);
  const setDialog = useStore((s) => s.setDialog);
  const setCenter = useStore((s) => s.setCenter);
  const setHome = useStore((s) => s.setHome);
  const setOplogOpen = useStore((s) => s.setOplogOpen);
  const qcl = useQueryClient();
  const refs = repo ? qcl.getQueryData<RefsPayload>(["refs", repo]) : undefined;

  const go = (f: () => unknown) => () => {
    setOpen(false);
    setTimeout(() => f(), 0);
  };

  const repoActions = repo
    ? [
        { label: "Fetch all remotes", key: "Ctrl Shift F", run: () => fetchAll(repo) },
        { label: "Pull", run: () => pull(repo) },
        { label: "Push", run: () => push(repo) },
        { label: "Force push with lease", run: () => push(repo, true) },
        { label: "New branch", run: () => newBranch(repo) },
        { label: "Stash all changes", run: () => stashQuick(repo) },
        { label: "Stash with options", run: () => setDialog({ kind: "stash", repo }) },
        { label: "Pop newest stash", run: () => popStash(repo) },
        { label: "Compose commits", run: () => setCenter(repo, { kind: "compose" }) },
        { label: "Conflict watch", run: () => setCenter(repo, { kind: "predict" }) },
        { label: "Worktrees", run: () => setDialog({ kind: "worktrees", repo }) },
        { label: "Gitflow: start feature", run: () => setDialog({ kind: "gitflow-start", repo, flow: "feature" }) },
        { label: "Gitflow: start release", run: () => setDialog({ kind: "gitflow-start", repo, flow: "release" }) },
        { label: "Gitflow: start hotfix", run: () => setDialog({ kind: "gitflow-start", repo, flow: "hotfix" }) },
        { label: "Gitflow: settings", run: () => setDialog({ kind: "gitflow", repo }) },
        { label: "Git LFS", run: () => setDialog({ kind: "lfs", repo }) },
        { label: "Sparse checkout", run: () => setDialog({ kind: "sparse", repo }) },
        { label: "Add submodule", run: () => setDialog({ kind: "submodule-add", repo }) },
        { label: "Update all submodules", run: () => run(repo, "Update submodules", () => api.submoduleUpdate(repo, [], { init: true, recursive: true, remote: false }), { success: "Submodules updated" }) },
        { label: "Create a patch", run: () => setDialog({ kind: "patch", repo, mode: "export" }) },
        { label: "Apply a patch", run: () => setDialog({ kind: "patch", repo, mode: "apply" }) },
        { label: "Undo", key: "Ctrl Z", run: () => undo(repo) },
        { label: "Redo", key: "Ctrl Shift Z", run: () => redo(repo) },
        { label: "Discard all changes", run: () => discardAll(repo) },
        { label: "Commit identity and profiles", run: () => setDialog({ kind: "identity", repo }) },
        { label: "Remotes", run: () => setDialog({ kind: "remotes", repo }) },
        { label: "Create pull request (merge request on GitLab)", run: () => setDialog({ kind: "pull-request", repo }) },
        { label: "Open repository on its hosting service", run: () => openLink(repo, { kind: "repo" }) },
        { label: "Show or hide the terminal", key: "Ctrl `", run: () => useStore.getState().toggleTerminal(repo) },
        { label: "Open external terminal here", run: () => openTerminal(repo) },
        { label: "Open folder", run: () => revealPath(repo) },
        { label: "Open in editor", run: () => openInEditor(repo) },
        { label: "Refresh", key: "F5", run: () => refresh(repo) },
      ]
    : [];

  return (
    <CommandDialog open={open} onOpenChange={setOpen} className="sm:max-w-xl">
      <Command>
      <CommandInput placeholder="Type a command, branch or repository" />
      <CommandList className="max-h-[60vh]">
        <CommandEmpty>Nothing matches.</CommandEmpty>
        {repoActions.length > 0 && (
          <CommandGroup heading="This repository">
            {repoActions.map((a) => (
              <CommandItem key={a.label} value={a.label} onSelect={go(a.run)}>
                {a.label}
                {a.key && <CommandShortcut>{a.key}</CommandShortcut>}
              </CommandItem>
            ))}
          </CommandGroup>
        )}
        {repo && refs && (
          <CommandGroup heading="Check out">
            {refs.refs
              .filter((r) => r.kind === "local" && !r.isHead)
              .map((r) => (
                <CommandItem key={r.name} value={`checkout ${r.short}`} onSelect={go(() => checkoutBranch(repo, r.short))}>
                  {r.short}
                </CommandItem>
              ))}
          </CommandGroup>
        )}
        <CommandGroup heading="Repositories">
          {tabs.map((t) => (
            <CommandItem key={`tab:${t}`} value={`switch ${t}`} onSelect={go(() => activateTab(t))}>
              Switch to {t}
            </CommandItem>
          ))}
          {(settings?.recentRepos ?? [])
            .filter((r) => !tabs.some((t) => t.toLowerCase() === r.toLowerCase()))
            .slice(0, 10)
            .map((r) => (
              <CommandItem key={`recent:${r}`} value={`open ${r}`} onSelect={go(() => openRepo(r))}>
                Open {r}
              </CommandItem>
            ))}
        </CommandGroup>
        <CommandGroup heading="GitBerserker">
          <CommandItem value="open repository" onSelect={go(() => openRepo())}>
            Open a repository<CommandShortcut>Ctrl O</CommandShortcut>
          </CommandItem>
          <CommandItem value="clone repository from account github gitlab bitbucket azure url" onSelect={go(() => setDialog({ kind: "clone" }))}>
            Clone repository…
          </CommandItem>
          <CommandItem value="new repository init" onSelect={go(() => setDialog({ kind: "init" }))}>
            Create a repository
          </CommandItem>
          <CommandItem
            value="workspaces"
            onSelect={go(() => {
              setHome("workspaces");
              activateTab(null);
            })}
          >
            Workspaces
          </CommandItem>
          <CommandItem
            value="launchpad pull requests issues review"
            onSelect={go(() => {
              setHome("launchpad");
              activateTab(null);
            })}
          >
            Launchpad: pull requests and issues
          </CommandItem>
          <CommandItem value="integrations github gitlab bitbucket azure devops token connect" onSelect={go(() => setDialog({ kind: "settings", tab: "integrations" }))}>
            Connect GitHub, GitLab, Bitbucket or Azure DevOps
          </CommandItem>
          <CommandItem value="check for updates upgrade version" onSelect={go(() => void checkForUpdates(true))}>
            Check for updates
          </CommandItem>
          <CommandItem value="command log" onSelect={go(() => setOplogOpen(!useStore.getState().oplogOpen))}>
            Show or hide the command log
          </CommandItem>
          <CommandItem value="settings" onSelect={go(() => setDialog({ kind: "settings" }))}>
            Settings
          </CommandItem>
        </CommandGroup>
      </CommandList>
      </Command>
    </CommandDialog>
  );
}
