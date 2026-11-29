import { useState } from "react";
import { CheckIcon, ChevronDownIcon, CloudIcon, GitBranchIcon } from "lucide-react";
import { Popover, PopoverContent, PopoverTrigger } from "@/components/ui/popover";
import { Command, CommandEmpty, CommandGroup, CommandInput, CommandItem, CommandList } from "@/components/ui/command";
import { useRefs } from "@/lib/queries";
import { checkoutBranch, newBranch } from "@/lib/repo-actions";
import { short } from "@/lib/format";

export function BranchSwitcher({ repo }: { repo: string }) {
  const refs = useRefs(repo);
  const [open, setOpen] = useState(false);
  const head = refs.data?.head;
  const locals = (refs.data?.refs ?? []).filter((r) => r.kind === "local");
  const remotes = (refs.data?.refs ?? []).filter((r) => r.kind === "remote" && !r.short.endsWith("/HEAD"));
  const current = locals.find((r) => r.isHead);
  const label = head?.branch ?? (head?.detached ? `detached ${short(head.sha)}` : "…");

  return (
    <Popover open={open} onOpenChange={setOpen}>
      <PopoverTrigger render={<button className="flex h-10 max-w-72 min-w-40 items-center gap-2 rounded-md px-2.5 text-left hover:bg-row-hover" />}>
        <GitBranchIcon className="size-4 shrink-0 text-brand" />
        <div className="min-w-0 flex-1">
          <div className="truncate text-[13.5px] font-semibold">{label}</div>
          <div className="truncate text-[11px] text-muted-foreground">
            {current?.upstream ? (
              <>
                {current.upstream}
                {current.upstreamGone ? " (gone)" : current.ahead || current.behind ? ` · ↑${current.ahead} ↓${current.behind}` : " · up to date"}
              </>
            ) : head?.unborn ? (
              "no commits yet"
            ) : (
              "no upstream"
            )}
          </div>
        </div>
        <ChevronDownIcon className="size-3.5 shrink-0 text-muted-foreground" />
      </PopoverTrigger>
      <PopoverContent align="start" className="w-80 p-0">
        <Command>
          <CommandInput placeholder="Switch to branch…" />
          <CommandList className="max-h-96">
            <CommandEmpty>No branch matches.</CommandEmpty>
            <CommandGroup heading="Local">
              {locals.map((r) => (
                <CommandItem
                  key={r.name}
                  value={`local ${r.short}`}
                  onSelect={async () => {
                    setOpen(false);
                    if (!r.isHead) await checkoutBranch(repo, r.short);
                  }}
                >
                  <GitBranchIcon className="text-muted-foreground" />
                  <span className="truncate">{r.short}</span>
                  {r.isHead && <CheckIcon className="ml-auto text-brand" />}
                </CommandItem>
              ))}
            </CommandGroup>
            {remotes.length > 0 && (
              <CommandGroup heading="Remote">
                {remotes.map((r) => (
                  <CommandItem
                    key={r.name}
                    value={`remote ${r.short}`}
                    onSelect={async () => {
                      setOpen(false);
                      await checkoutBranch(repo, r.short, true);
                    }}
                  >
                    <CloudIcon className="text-muted-foreground" />
                    <span className="truncate">{r.short}</span>
                  </CommandItem>
                ))}
              </CommandGroup>
            )}
            <CommandGroup>
              <CommandItem
                value="new branch create"
                onSelect={() => {
                  setOpen(false);
                  newBranch(repo);
                }}
              >
                New branch from HEAD…
              </CommandItem>
            </CommandGroup>
          </CommandList>
        </Command>
      </PopoverContent>
    </Popover>
  );
}
