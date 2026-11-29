export const LANE_COUNT = 12;

const laneIndex = (i: number) => ((i % LANE_COUNT) + LANE_COUNT) % LANE_COUNT;

/** Graph lane colour; the active theme defines `--lane-0` to `--lane-11`. */
export const laneColor = (i: number) => `var(--lane-${laneIndex(i)})`;

/** Text colour that reads on top of `laneColor(i)`. */
export const laneInk = (i: number) => `var(--lane-${laneIndex(i)}-ink)`;

export const short = (sha: string | null | undefined, n = 7) => (sha ? sha.slice(0, n) : "");

export function relTime(secs: number): string {
  if (!secs) return "";
  const d = Date.now() / 1000 - secs;
  if (d < 60) return "now";
  if (d < 3600) return `${Math.floor(d / 60)}m`;
  if (d < 86400) return `${Math.floor(d / 3600)}h`;
  if (d < 86400 * 7) return `${Math.floor(d / 86400)}d`;
  const date = new Date(secs * 1000);
  const sameYear = date.getFullYear() === new Date().getFullYear();
  return date.toLocaleDateString(undefined, sameYear ? { month: "short", day: "numeric" } : { year: "numeric", month: "short", day: "numeric" });
}

export function fullTime(secs: number): string {
  return secs ? new Date(secs * 1000).toLocaleString() : "";
}

const pad = (n: number) => String(n).padStart(2, "0");

/** "3h ago", "on Oct 8" or "on 2026-10-08 14:03", for running text. */
export function whenPhrase(secs: number, format: "relative" | "date" | "datetime" = "relative"): string {
  if (!secs) return "";
  if (format === "relative" && Date.now() / 1000 - secs < 86400 * 7) return relTime(secs) === "now" ? "just now" : `${relTime(secs)} ago`;
  return `on ${commitDate(secs, format)}`;
}

/** A commit date in the format chosen under UI Customization. */
export function commitDate(secs: number, format: "relative" | "date" | "datetime" = "relative"): string {
  if (!secs || format === "relative") return relTime(secs);
  const d = new Date(secs * 1000);
  const day = `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
  return format === "date" ? day : `${day} ${pad(d.getHours())}:${pad(d.getMinutes())}`;
}

export function splitPath(p: string): { dir: string; name: string } {
  const i = p.lastIndexOf("/");
  return i < 0 ? { dir: "", name: p } : { dir: p.slice(0, i + 1), name: p.slice(i + 1) };
}

export const STATUS_COLOR: Record<string, string> = {
  A: "text-add",
  "?": "text-add",
  D: "text-del",
  M: "text-mod",
  R: "text-move",
  C: "text-move",
  T: "text-conflict",
  U: "text-conflict",
};

export const STATUS_WORD: Record<string, string> = {
  A: "added",
  "?": "new",
  D: "deleted",
  M: "modified",
  R: "renamed",
  C: "copied",
  T: "type changed",
  U: "conflicted",
};

export function initials(name: string): string {
  const parts = name.trim().split(/\s+/).filter(Boolean);
  if (parts.length === 0) return "?";
  if (parts.length === 1) return parts[0].slice(0, 2).toUpperCase();
  return (parts[0][0] + parts[parts.length - 1][0]).toUpperCase();
}

function authorHash(email: string): number {
  let h = 0;
  for (let i = 0; i < email.length; i++) h = (h * 31 + email.charCodeAt(i)) >>> 0;
  return h;
}

/** Stable colour per author for avatars. */
export const authorColor = (email: string) => laneColor(authorHash(email));
export const authorInk = (email: string) => laneInk(authorHash(email));

export const plural = (n: number, one: string, many = `${one}s`) => `${n} ${n === 1 ? one : many}`;

export function bytes(n: number): string {
  if (n < 1024) return `${n} B`;
  const units = ["KB", "MB", "GB", "TB"];
  let v = n / 1024;
  let i = 0;
  while (v >= 1024 && i < units.length - 1) {
    v /= 1024;
    i++;
  }
  return `${v >= 100 ? v.toFixed(0) : v.toFixed(1)} ${units[i]}`;
}
