import { useQuery } from "@tanstack/react-query";
import { writeText } from "@tauri-apps/plugin-clipboard-manager";
import { toast } from "sonner";
import { api, errorMessage } from "./api";
import { run } from "./actions";
import { qc } from "./queries";
import { checkoutBranch } from "./repo-actions";
import { activeProfile } from "./settings";
import { useStore } from "./store";
import type { HostingItem, HostingLink, Profile, Provider, RefInfo, RefsPayload, RepoHosting } from "./types";

export const PROVIDER_NAME: Record<Provider, string> = {
  github: "GitHub",
  gitlab: "GitLab",
  gitlabSelfManaged: "GitLab Self-Managed",
  bitbucket: "Bitbucket",
  bitbucketServer: "Bitbucket Data Center",
  azure: "Azure DevOps",
};

/** The profile setting by which git over HTTPS signs in with the connection. */
export const GIT_AUTH_KEY: Record<Provider, keyof Profile["integrations"] & `${string}GitAuth`> = {
  github: "githubGitAuth",
  gitlab: "gitlabGitAuth",
  gitlabSelfManaged: "gitlabSelfGitAuth",
  bitbucket: "bitbucketGitAuth",
  bitbucketServer: "bitbucketServerGitAuth",
  azure: "azureGitAuth",
};

/** A server as typed: no scheme, the host in lower case, a context path as given. */
export function serverOf(input: string) {
  const s = input.trim().replace(/^https?:\/\//i, "").replace(/\/+$/, "");
  const slash = s.indexOf("/");
  return slash < 0 ? s.toLowerCase() : s.slice(0, slash).toLowerCase() + s.slice(slash);
}

export const isGitlab = (p: Provider) => p === "gitlab" || p === "gitlabSelfManaged";

/** GitLab calls them merge requests. */
export const prWord = (p: Provider) => (isGitlab(p) ? "merge request" : "pull request");
export const prMark = (p: Provider) => (isGitlab(p) || p === "azure" ? "!" : "#");

/** Changes when the profile or a connection's server does, which changes what hosting and connections report. */
function useIntegrationKey() {
  return useStore((s) => {
    const p = activeProfile(s.settings);
    const i = p?.integrations;
    return p && i ? `${p.id}|${i.githubHost}|${i.gitlabSelfHost}|${i.bitbucketServerHost}|${i.azureHost}` : "";
  });
}

/** Which service the remote is on; reads git config and Credential Manager only. */
export function useHosting(repo: string) {
  const key = useIntegrationKey();
  return useQuery({ queryKey: ["hosting", repo, key], queryFn: () => api.repoHosting(repo), staleTime: 60_000 });
}

/** Asks the service, so it never loads by itself: call `refetch()` when the user asks. */
export const usePullRequests = (repo: string) => useQuery({ queryKey: ["pulls", repo], queryFn: () => api.repoPullRequests(repo), enabled: false });

export function useConnections() {
  const key = useIntegrationKey();
  return useQuery({ queryKey: ["connections", key], queryFn: api.integrationsStatus });
}

export const refreshConnections = () => qc.invalidateQueries({ predicate: (q) => q.queryKey[0] === "connections" || q.queryKey[0] === "hosting" });

export async function openUrl(url: string) {
  try {
    await api.openUrl(url);
  } catch (e) {
    toast.error("Could not open the page", { description: errorMessage(e) });
  }
}

export async function openLink(repo: string, link: HostingLink) {
  try {
    await api.openUrl(await api.hostingLink(repo, link));
  } catch (e) {
    toast.error("Could not open the page", { description: errorMessage(e) });
  }
}

export async function copyText(text: string, what = "Link") {
  try {
    await writeText(text);
    toast.success(`${what} copied`);
  } catch (e) {
    toast.error(`Could not copy the ${what.toLowerCase()}`, { description: errorMessage(e) });
  }
}

export async function copyLink(repo: string, link: HostingLink) {
  try {
    await copyText(await api.hostingLink(repo, link));
  } catch (e) {
    toast.error("Could not copy the link", { description: errorMessage(e) });
  }
}

const strip = (name: string, remote: string) => (name.startsWith(remote + "/") ? name.slice(remote.length + 1) : null);

/** The branch's name in the service's repository: a branch of its remote, or a local branch tracking one. */
export function serviceBranch(r: RefInfo, h: RepoHosting): string | null {
  if (r.kind === "remote") return r.short.endsWith("/HEAD") ? null : strip(r.short, h.remote);
  if (r.kind === "local" && r.upstream) return strip(r.upstream, h.remote);
  return null;
}

export function remoteBranches(refs: RefsPayload | undefined, h: RepoHosting): string[] {
  return (refs?.refs ?? [])
    .filter((r) => r.kind === "remote" && !r.short.endsWith("/HEAD"))
    .map((r) => strip(r.short, h.remote))
    .filter((n): n is string => !!n)
    .sort((a, b) => a.localeCompare(b));
}

/** The remote's default branch, else a usual name that exists there. */
export function defaultBase(refs: RefsPayload | undefined, h: RepoHosting): string {
  const head = refs?.refs.find((r) => r.kind === "remote" && r.short === `${h.remote}/HEAD`);
  const target = head?.symbolicTarget ? strip(head.symbolicTarget.replace(/^refs\/remotes\//, ""), h.remote) : null;
  if (target) return target;
  const names = remoteBranches(refs, h);
  return ["main", "master", "develop", "trunk"].find((n) => names.includes(n)) ?? names[0] ?? "main";
}

/**
 * Checks out a pull request: a branch of this repository becomes a local branch tracking it, so pushes go back
 * to the pull request; a fork's branch is fetched into `pr/<number>`.
 */
export async function checkoutPullRequest(repo: string, item: HostingItem, h: RepoHosting) {
  let refs = qc.getQueryData<RefsPayload>(["refs", repo]) ?? (await api.refs(repo));
  if (!item.cross && item.head) {
    const remoteName = `${h.remote}/${item.head}`;
    if (!refs.refs.some((r) => r.kind === "remote" && r.short === remoteName)) {
      await run(repo, "Fetch", () => api.fetch(repo, { remote: h.remote }, `Fetch ${h.remote}`), { quiet: true });
      refs = await api.refs(repo);
    }
    if (refs.refs.some((r) => r.kind === "remote" && r.short === remoteName)) {
      const local = refs.refs.find((r) => r.kind === "local" && r.upstream === remoteName);
      if (local?.isHead) toast.info(`${local.short} is already checked out`);
      else if (local) await checkoutBranch(repo, local.short);
      else await checkoutBranch(repo, remoteName, true);
      return;
    }
  }
  const branch = await run(repo, "Fetch pull request", () => api.pullRequestFetch(repo, item.number, item.head || null, item.headUrl || null), { quiet: true });
  if (branch) await checkoutBranch(repo, branch);
}
