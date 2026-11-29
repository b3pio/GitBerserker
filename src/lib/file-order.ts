import { useProfile } from "./settings";

export interface FileItem {
  path: string;
  oldPath?: string | null;
  status: string;
  additions?: number | null;
  deletions?: number | null;
  binary?: boolean;
}

export type FileSort = "path" | "name" | "status";
export type FileView = "path" | "tree";

export type FileRow<T> = { kind: "dir"; path: string; label: string; depth: number; count: number } | { kind: "file"; file: T; depth: number };

/** Conflicts first, then what was added, deleted, moved, changed, and new files last; ignored after everything. */
const STATUS_RANK = "UADRCMT?!";
const rank = (s: string) => {
  const i = STATUS_RANK.indexOf(s);
  return i < 0 ? STATUS_RANK.length : i;
};
const cmp = (a: string, b: string) => a.localeCompare(b, undefined, { numeric: true, sensitivity: "base" });

/** An ignored folder is listed as `dir/`; it sorts and nests like a file named `dir/`. */
const bare = (p: string) => p.replace(/\/$/, "");

export function nameOf(path: string) {
  const p = bare(path);
  return p.slice(p.lastIndexOf("/") + 1) + (path.endsWith("/") ? "/" : "");
}

export function dirOf(path: string) {
  const p = bare(path);
  return p.slice(0, p.lastIndexOf("/") + 1);
}

function compareBy(sort: FileSort) {
  return (a: FileItem, b: FileItem) => {
    if (sort === "name") return cmp(nameOf(a.path), nameOf(b.path)) || cmp(a.path, b.path);
    if (sort === "status") return rank(a.status) - rank(b.status) || cmp(a.path, b.path);
    return cmp(a.path, b.path);
  };
}

interface Dir<T> {
  path: string;
  name: string;
  dirs: Map<string, Dir<T>>;
  files: T[];
}

function buildTree<T extends FileItem>(files: T[]): Dir<T> {
  const root: Dir<T> = { path: "", name: "", dirs: new Map(), files: [] };
  for (const f of files) {
    const parts = bare(f.path).split("/");
    let dir = root;
    for (const part of parts.slice(0, -1)) {
      let next = dir.dirs.get(part);
      if (!next) {
        next = { path: dir.path ? `${dir.path}/${part}` : part, name: part, dirs: new Map(), files: [] };
        dir.dirs.set(part, next);
      }
      dir = next;
    }
    dir.files.push(f);
  }
  return root;
}

const countFiles = <T>(d: Dir<T>): number => d.files.length + [...d.dirs.values()].reduce((n, c) => n + countFiles(c), 0);

/** Rows to draw. In the tree, folders come before files and a folder holding only one folder shares its row. */
export function fileRows<T extends FileItem>(files: T[], sort: FileSort, view: FileView, collapsed: ReadonlySet<string> = new Set()): FileRow<T>[] {
  const by = compareBy(sort);
  if (view === "path") return [...files].sort(by).map((file) => ({ kind: "file", file, depth: 0 }));
  const rows: FileRow<T>[] = [];
  const walk = (dir: Dir<T>, depth: number) => {
    for (const sub of [...dir.dirs.values()].sort((a, b) => cmp(a.name, b.name))) {
      let node = sub;
      let label = sub.name;
      while (node.files.length === 0 && node.dirs.size === 1) {
        node = node.dirs.values().next().value as Dir<T>;
        label += `/${node.name}`;
      }
      rows.push({ kind: "dir", path: node.path, label, depth, count: countFiles(node) });
      if (!collapsed.has(node.path)) walk(node, depth + 1);
    }
    for (const file of [...dir.files].sort(by)) rows.push({ kind: "file", file, depth });
  };
  walk(buildTree(files), 0);
  return rows;
}

/** The profile's file list layout. */
export function useFileListPrefs(): { sort: FileSort; view: FileView; showIgnored: boolean } {
  const fl = useProfile()?.fileList;
  return { sort: fl?.sort ?? "path", view: fl?.view ?? "path", showIgnored: !!fl?.showIgnored };
}

/** Files in the order the list draws them, so Shift-click ranges follow what is on screen. */
export function orderedPaths<T extends FileItem>(files: T[], sort: FileSort, view: FileView): string[] {
  return fileRows(files, sort, view).flatMap((r) => (r.kind === "file" ? [r.file.path] : []));
}
