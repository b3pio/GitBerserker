import { toast } from "sonner";
import { api, errorMessage } from "./api";
import { useStore } from "./store";
import type { OpenRequest } from "./types";

/** Shows what `berserk open` or `berserk propose-commit` asked for. A proposed message waits for the user. */
export async function handleOpenRequest(req: OpenRequest) {
  const st = useStore.getState();
  try {
    const opened = await api.repoOpen(req.repo);
    const key = opened.key;
    st.openTab(key);
    st.setActive(key);
    await api.setActiveTab(key);
    if (req.commit) {
      const sha = req.commit;
      const full = (await api.commitDetail(key, sha).catch(() => null))?.commit.sha ?? sha;
      st.jumpTo(key, full, "commit");
    }
    if (req.diff) {
      const s = await api.status(key);
      const path = req.diff;
      const untracked = s.untracked.some((f) => f.path === path);
      const staged = !untracked && !s.unstaged.some((f) => f.path === path) && s.staged.some((f) => f.path === path);
      st.select(key, "WIP", "wip");
      st.setCenter(key, { kind: "diff", source: { kind: "wip", path, oldPath: null, staged, untracked } });
    }
    if (req.message) {
      st.setProposal(key, req.message);
      if (!req.commit) st.select(key, "WIP", "wip");
      toast.info("A commit message is waiting in the commit box", { description: req.message.split("\n")[0] });
    }
  } catch (e) {
    toast.error(`Could not open ${req.repo}`, { description: errorMessage(e) });
  }
}