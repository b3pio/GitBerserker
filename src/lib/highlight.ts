import { LanguageDescription, type Language } from "@codemirror/language";
import { languages } from "@codemirror/language-data";
import { classHighlighter, highlightTree } from "@lezer/highlight";

/** A run of text in one line with the highlighter's class (`tok-keyword` and so on), or none. */
export interface Span {
  text: string;
  cls: string;
}

const cache = new Map<string, Promise<Language | null>>();

/** The language for a file name, loaded on first use; null when none is known. */
export function languageFor(path: string): Promise<Language | null> {
  const name = path.split(/[\\/]/).pop() ?? path;
  const desc = LanguageDescription.matchFilename(languages, name);
  if (!desc) return Promise.resolve(null);
  let p = cache.get(desc.name);
  if (!p) {
    p = desc.load().then((s) => s.language, () => null);
    cache.set(desc.name, p);
  }
  return p;
}

export const languageNameFor = (path: string) => LanguageDescription.matchFilename(languages, path.split(/[\\/]/).pop() ?? path)?.name ?? null;

/**
 * Highlights `lines` as one piece of code. Diff hunks are fragments, so a construct that starts outside the
 * hunk can colour a few lines wrongly; whole lines never shift.
 */
export function highlightLines(lang: Language, lines: string[]): Span[][] {
  const text = lines.join("\n");
  const starts: number[] = [];
  let pos = 0;
  for (const l of lines) {
    starts.push(pos);
    pos += l.length + 1;
  }
  const marks: { from: number; to: number; cls: string }[] = [];
  try {
    highlightTree(lang.parser.parse(text), classHighlighter, (from, to, cls) => marks.push({ from, to, cls }));
  } catch {
    return lines.map((l) => [{ text: l, cls: "" }]);
  }
  const out: Span[][] = lines.map(() => []);
  let m = 0;
  lines.forEach((line, i) => {
    const s = starts[i];
    const e = s + line.length;
    let at = s;
    while (m < marks.length && marks[m].to <= s) m++;
    for (let k = m; k < marks.length && marks[k].from < e; k++) {
      const from = Math.max(marks[k].from, s);
      const to = Math.min(marks[k].to, e);
      if (from > at) out[i].push({ text: text.slice(at, from), cls: "" });
      if (to > from) out[i].push({ text: text.slice(from, to), cls: marks[k].cls });
      at = Math.max(at, to);
    }
    if (at < e) out[i].push({ text: text.slice(at, e), cls: "" });
  });
  return out;
}
