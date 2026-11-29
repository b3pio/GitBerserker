import { useMemo, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { AlarmClockIcon, ArrowLeftIcon, BookmarkPlusIcon, CircleDotIcon, GitPullRequestIcon, PinIcon, PinOffIcon, PlugIcon, RefreshCwIcon, SearchIcon, XIcon } from "lucide-react";
import { cn } from "cn";
import { Button } from "@/components/ui/button";
import { ContextMenu, ContextMenuContent, ContextMenuItem, ContextMenuSeparator, ContextMenuSub, ContextMenuSubContent, ContextMenuSubTrigger, ContextMenuTrigger } from "@/components/ui/context-menu";
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from "@/components/ui/dropdown-menu";
import { NativeSelect, NativeSelectOption } from "@/components/ui/native-select";
import { Spinner } from "@/components/ui/spinner";
import { promptText } from "@/lib/actions";
import { api, errorMessage } from "@/lib/api";
import { copyText, openUrl, PROVIDER_NAME, prMark, useConnections } from "@/lib/hosting";
import { relTime, whenPhrase } from "@/lib/format";
import { patchSettings } from "@/lib/settings";
import { useStore } from "@/lib/store";
import type { HostingItem, LaunchpadState, Provider } from "@/lib/types";

const itemKey = (i: HostingItem) => `${i.provider}:${i.repo}:${i.kind}:${i.number}`;
const nowSecs = () => Math.floor(Date.now() / 1000);

function tomorrowMorning() {
  const d = new Date();
  d.setDate(d.getDate() + 1);
  d.setHours(8, 0, 0, 0);
  return Math.floor(d.getTime() / 1000);
}

const SNOOZES: { label: string; until: () => number }[] = [
  { label: "For an hour", until: () => nowSecs() + 3600 },
  { label: "Until tomorrow morning", until: tomorrowMorning },
  { label: "For a week", until: () => nowSecs() + 7 * 86400 },
  { label: "Until it changes", until: () => 0 },
];

const EMPTY: LaunchpadState = { pinned: [], snoozed: {}, views: [] };

/** Hidden while the snooze lasts and nothing new happened on the item. */
function snoozedNow(lp: LaunchpadState, i: HostingItem) {
  const s = lp.snoozed[itemKey(i)];
  return !!s && (s.until === 0 || s.until > nowSecs()) && s.updated === i.updated;
}

const saveLaunchpad = (patch: Partial<Record<keyof LaunchpadState, unknown>>) => patchSettings("app", { launchpad: patch });

function togglePin(lp: LaunchpadState, i: HostingItem) {
  const k = itemKey(i);
  return saveLaunchpad({ pinned: lp.pinned.includes(k) ? lp.pinned.filter((p) => p !== k) : [k, ...lp.pinned] });
}

const snooze = (i: HostingItem, until: number) => saveLaunchpad({ snoozed: { [itemKey(i)]: { until, updated: i.updated } } });
const wake = (i: HostingItem) => saveLaunchpad({ snoozed: { [itemKey(i)]: null } });

function snoozeWords(until: number) {
  if (until === 0) return "until it changes";
  return `until ${new Date(until * 1000).toLocaleString(undefined, { weekday: "short", hour: "2-digit", minute: "2-digit" })}`;
}

function ItemRow({ item, lp }: { item: HostingItem; lp: LaunchpadState }) {
  const Icon = item.kind === "issue" ? CircleDotIcon : GitPullRequestIcon;
  const mark = item.kind === "issue" ? "#" : prMark(item.provider);
  const key = itemKey(item);
  const pinned = lp.pinned.includes(key);
  const zz = snoozedNow(lp, item) ? lp.snoozed[key] : null;
  const site = PROVIDER_NAME[item.provider];
  return (
    <ContextMenu>
      <ContextMenuTrigger render={<div className={cn("group flex items-start gap-2.5 border-b px-4 py-2 hover:bg-row-hover", zz && "opacity-55")} data-item={key} />}>
        <Icon className={cn("mt-0.5 size-4 shrink-0", item.draft ? "text-muted-foreground" : item.kind === "issue" ? "text-mod" : "text-add")} />
        <button className="min-w-0 flex-1 text-left" onClick={() => openUrl(item.url)} title={`Open on ${site}`}>
          <span className="block truncate font-medium">
            {item.title}
            {item.draft && <span className="ml-1.5 rounded border px-1 text-[10.5px] font-normal text-muted-foreground">draft</span>}
          </span>
          <span className="block truncate text-[11.5px] text-muted-foreground">
            {item.repo} {mark}
            {item.number} by {item.author}
            {item.head && item.base && (
              <>
                , <span className="font-mono">{item.head}</span> into <span className="font-mono">{item.base}</span>
              </>
            )}
            {zz && <>, snoozed {snoozeWords(zz.until)}</>}
          </span>
        </button>
        <span className="flex shrink-0 items-center gap-1">
          <span className="flex items-center gap-0.5 opacity-0 group-hover:opacity-100 focus-within:opacity-100">
            <button className="rounded p-1 text-muted-foreground hover:text-foreground" title={pinned ? "Unpin" : "Pin to the top"} aria-label={pinned ? "Unpin" : "Pin"} onClick={() => togglePin(lp, item)}>
              {pinned ? <PinOffIcon className="size-3.5" /> : <PinIcon className="size-3.5" />}
            </button>
            {zz ? (
              <button className="rounded p-1 text-muted-foreground hover:text-foreground" title="Wake up" aria-label="Wake up" onClick={() => wake(item)}>
                <XIcon className="size-3.5" />
              </button>
            ) : (
              <DropdownMenu>
                <DropdownMenuTrigger render={<button className="rounded p-1 text-muted-foreground hover:text-foreground" title="Snooze" aria-label="Snooze" />}>
                  <AlarmClockIcon className="size-3.5" />
                </DropdownMenuTrigger>
                <DropdownMenuContent align="end" className="min-w-48">
                  {SNOOZES.map((s) => (
                    <DropdownMenuItem key={s.label} onClick={() => snooze(item, s.until())}>
                      {s.label}
                    </DropdownMenuItem>
                  ))}
                </DropdownMenuContent>
              </DropdownMenu>
            )}
          </span>
          {pinned && <PinIcon className="size-3.5 text-brand" aria-label="Pinned" />}
          <span className="w-8 text-right text-[11px] text-muted-foreground tabular">{relTime(Date.parse(item.updated) / 1000)}</span>
        </span>
      </ContextMenuTrigger>
      <ContextMenuContent>
        <ContextMenuItem onClick={() => openUrl(item.url)}>Open on {site}</ContextMenuItem>
        <ContextMenuItem onClick={() => copyText(item.url)}>Copy link</ContextMenuItem>
        <ContextMenuSeparator />
        <ContextMenuItem onClick={() => togglePin(lp, item)}>{pinned ? "Unpin" : "Pin to the top"}</ContextMenuItem>
        {zz ? (
          <ContextMenuItem onClick={() => wake(item)}>Wake up</ContextMenuItem>
        ) : (
          <ContextMenuSub>
            <ContextMenuSubTrigger>Snooze</ContextMenuSubTrigger>
            <ContextMenuSubContent>
              {SNOOZES.map((s) => (
                <ContextMenuItem key={s.label} onClick={() => snooze(item, s.until())}>
                  {s.label}
                </ContextMenuItem>
              ))}
            </ContextMenuSubContent>
          </ContextMenuSub>
        )}
      </ContextMenuContent>
    </ContextMenu>
  );
}

function Column({ title, items, empty, lp }: { title: string; items: HostingItem[]; empty: string; lp: LaunchpadState }) {
  return (
    <section className="flex min-h-0 min-w-0 flex-1 flex-col border-r last:border-r-0" aria-label={title}>
      <h3 className="flex h-9 shrink-0 items-center gap-2 border-b px-4 font-semibold">
        {title}
        <span className="font-normal text-muted-foreground tabular">{items.length}</span>
      </h3>
      <div className="min-h-0 flex-1 overflow-auto">{items.length === 0 ? <p className="px-4 py-3 text-muted-foreground">{empty}</p> : items.map((i) => <ItemRow key={itemKey(i)} item={i} lp={lp} />)}</div>
    </section>
  );
}

/** Pull requests and issues waiting on you, across every connected service. Loads when opened or refreshed. */
export function LaunchpadView() {
  const setHome = useStore((s) => s.setHome);
  const setDialog = useStore((s) => s.setDialog);
  const lp = useStore((s) => s.settings?.launchpad) ?? EMPTY;
  const conns = useConnections();
  const connected = (conns.data ?? []).filter((c) => c.connected);
  const pad = useQuery({ queryKey: ["launchpad", connected.map((c) => `${c.provider}@${c.host}`).join(",")], queryFn: api.launchpad, enabled: connected.length > 0, staleTime: 5 * 60_000 });
  const data = pad.data;
  const [query, setQuery] = useState("");
  const [provider, setProvider] = useState<"" | Provider>("");
  const [showSnoozed, setShowSnoozed] = useState(false);

  const words = query.trim().toLowerCase().split(/\s+/).filter(Boolean);
  const shown = (list: HostingItem[]) => {
    const keep = list.filter((i) => {
      if (provider && i.provider !== provider) return false;
      if (!showSnoozed && snoozedNow(lp, i)) return false;
      const hay = `${i.title} ${i.repo} ${i.author} ${i.head} ${prMark(i.provider)}${i.number}`.toLowerCase();
      return words.every((w) => hay.includes(w));
    });
    const pinned = (i: HostingItem) => lp.pinned.includes(itemKey(i));
    return [...keep.filter(pinned), ...keep.filter((i) => !pinned(i))];
  };
  const snoozedCount = useMemo(() => (data ? [...data.mine, ...data.review, ...data.issues].filter((i) => snoozedNow(lp, i)).length : 0), [data, lp]);
  const active = lp.views.find((v) => v.query === query.trim() && v.provider === provider);

  const saveView = async () => {
    const name = await promptText({ title: "Save this view", label: "Name", initial: query.trim() || (provider ? PROVIDER_NAME[provider] : ""), confirm: "Save view" });
    if (name) await saveLaunchpad({ views: [...lp.views.filter((v) => v.name.toLowerCase() !== name.toLowerCase()), { name, query: query.trim(), provider }] });
  };

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="flex h-12 shrink-0 items-center gap-3 border-b px-3">
        <button className="flex items-center gap-2 rounded-md px-2 py-1 text-muted-foreground hover:bg-row-hover hover:text-foreground" onClick={() => setHome("start")}>
          <ArrowLeftIcon className="size-4" /> Start page
        </button>
        <span className="text-[15px] font-semibold">Launchpad</span>
        <span className="truncate text-muted-foreground">{connected.map((c) => `${c.user || "?"} on ${c.host}`).join(", ")}</span>
        <div className="ml-auto flex items-center gap-2">
          {pad.dataUpdatedAt > 0 && <span className="text-[11.5px] text-muted-foreground">Updated {whenPhrase(pad.dataUpdatedAt / 1000)}</span>}
          <Button size="sm" variant="outline" disabled={connected.length === 0 || pad.isFetching} onClick={() => pad.refetch()}>
            {pad.isFetching ? <Spinner /> : <RefreshCwIcon />} Refresh
          </Button>
        </div>
      </div>
      {data && (
        <div className="flex shrink-0 flex-wrap items-center gap-2 border-b px-3 py-2">
          <div className="flex h-8 w-72 items-center gap-2 rounded-md border bg-app px-2">
            <SearchIcon className="size-3.5 text-muted-foreground" />
            <input className="min-w-0 flex-1 bg-transparent outline-none placeholder:text-muted-foreground" placeholder="Filter by title, repository, author" value={query} onChange={(e) => setQuery(e.target.value)} aria-label="Filter" />
            {query && (
              <button className="text-muted-foreground hover:text-foreground" aria-label="Clear the filter" onClick={() => setQuery("")}>
                <XIcon className="size-3.5" />
              </button>
            )}
          </div>
          <NativeSelect value={provider} onChange={(e) => setProvider(e.target.value as "" | Provider)} aria-label="Service">
            <NativeSelectOption value="">Every service</NativeSelectOption>
            {(Object.keys(PROVIDER_NAME) as Provider[]).map((p) => (
              <NativeSelectOption key={p} value={p}>
                {PROVIDER_NAME[p]}
              </NativeSelectOption>
            ))}
          </NativeSelect>
          <Button size="sm" variant="ghost" disabled={(!query.trim() && !provider) || !!active} onClick={saveView}>
            <BookmarkPlusIcon /> Save view
          </Button>
          {lp.views.map((v) => (
            <ContextMenu key={v.name}>
              <ContextMenuTrigger
                render={
                  <button
                    className={cn("h-7 rounded-full border px-3 text-[12px]", active?.name === v.name ? "border-brand bg-brand/15 text-foreground" : "text-muted-foreground hover:text-foreground")}
                    title={[v.query && `“${v.query}”`, v.provider && PROVIDER_NAME[v.provider]].filter(Boolean).join(", ")}
                    onClick={() => {
                      setQuery(v.query);
                      setProvider(v.provider);
                    }}
                  />
                }
              >
                {v.name}
              </ContextMenuTrigger>
              <ContextMenuContent>
                <ContextMenuItem variant="destructive" onClick={() => saveLaunchpad({ views: lp.views.filter((x) => x.name !== v.name) })}>
                  Delete view
                </ContextMenuItem>
              </ContextMenuContent>
            </ContextMenu>
          ))}
          {snoozedCount > 0 && (
            <label className="ml-auto flex items-center gap-1.5 text-[12px] text-muted-foreground">
              <input type="checkbox" checked={showSnoozed} onChange={(e) => setShowSnoozed(e.target.checked)} />
              Show {snoozedCount} snoozed
            </label>
          )}
        </div>
      )}
      {conns.isSuccess && connected.length === 0 ? (
        <div className="flex flex-1 flex-col items-center justify-center gap-3 text-center">
          <p className="max-w-md text-muted-foreground">Connect GitHub, GitLab, Bitbucket or Azure DevOps to see your pull requests, the ones waiting for your review and the issues assigned to you, all in one place.</p>
          <Button onClick={() => setDialog({ kind: "settings", tab: "integrations" })}>
            <PlugIcon /> Connect a service
          </Button>
        </div>
      ) : pad.error ? (
        <p className="p-4 text-del">{errorMessage(pad.error)}</p>
      ) : !data ? (
        <div className="flex flex-1 items-center justify-center gap-2 text-muted-foreground">
          <Spinner /> Asking {connected.map((c) => PROVIDER_NAME[c.provider]).join(" and ")}…
        </div>
      ) : (
        <>
          {data.errors.length > 0 && (
            <div className="border-b bg-del/10 px-4 py-2 text-[12.5px] text-del">
              {data.errors.map((e) => (
                <div key={e}>{e}</div>
              ))}
            </div>
          )}
          <div className="flex min-h-0 flex-1">
            <Column title="My pull requests" items={shown(data.mine)} empty="None open." lp={lp} />
            <Column title="Waiting for my review" items={shown(data.review)} empty="Nothing to review." lp={lp} />
            <Column title="Issues assigned to me" items={shown(data.issues)} empty="No open issues." lp={lp} />
          </div>
        </>
      )}
    </div>
  );
}
