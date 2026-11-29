import { useEffect, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { toast } from "sonner";
import { CheckIcon, FolderOpenIcon, MoonIcon, SunIcon, UploadIcon } from "lucide-react";
import { cn } from "cn";
import { Button } from "@/components/ui/button";
import { api, errorMessage } from "@/lib/api";
import { loadTheme } from "@/lib/theme";
import type { ThemeInfo } from "@/lib/types";

/** Picking a theme previews it right away; the caller decides whether to keep it. */
export function ThemePicker({ value, onPick }: { value: string; onPick: (id: string) => void }) {
  const [themes, setThemes] = useState<ThemeInfo[]>([]);

  const refresh = () => api.themesList().then(setThemes).catch((e) => toast.error("Could not list themes", { description: errorMessage(e) }));
  useEffect(() => {
    void refresh();
  }, []);

  const pick = async (id: string) => {
    onPick(id);
    try {
      await loadTheme(id);
    } catch (e) {
      toast.error("Could not apply the theme", { description: errorMessage(e) });
    }
  };

  const importThemes = async () => {
    const picked = await open({ title: "Import themes", multiple: true, filters: [{ name: "Themes and theme archives", extensions: ["jsonc", "json", "asar"] }] });
    const paths = picked === null ? [] : Array.isArray(picked) ? picked : [picked];
    if (paths.length === 0) return;
    try {
      const { imported, errors } = await api.themesImport(paths);
      await refresh();
      if (imported.length === 1) await pick(imported[0].id);
      if (imported.length > 0) toast.success(imported.length === 1 ? `Imported ${imported[0].name}` : `Imported ${imported.length} themes`);
      if (errors.length > 0) toast.error(imported.length > 0 ? "Some files were not imported" : "No theme was imported", { description: errors.join("\n") });
    } catch (e) {
      toast.error("No theme was imported", { description: errorMessage(e) });
    }
  };

  return (
    <div className="flex w-full min-w-0 flex-col gap-3">
      <div className="grid grid-cols-2 gap-1.5" data-theme-list>
        {themes.map((t) => (
          <button
            key={t.id}
            type="button"
            title={t.path ?? t.name}
            className={cn("flex items-center gap-2 rounded-md border px-2.5 py-1.5 text-left", t.id === value ? "border-brand/70 bg-row-selected" : "hover:bg-row-hover")}
            onClick={() => pick(t.id)}
          >
            {t.scheme === "dark" ? <MoonIcon className="size-3.5 shrink-0 text-muted-foreground" /> : <SunIcon className="size-3.5 shrink-0 text-muted-foreground" />}
            <span className="min-w-0 flex-1 truncate">{t.name}</span>
            {t.id === value && <CheckIcon className="size-3.5 shrink-0 text-brand" />}
          </button>
        ))}
      </div>
      <div className="flex flex-wrap items-center gap-2">
        <Button variant="outline" size="sm" onClick={importThemes}>
          <UploadIcon /> Import themes...
        </Button>
        <Button variant="outline" size="sm" onClick={() => api.themesFolderOpen().catch((e) => toast.error("Could not open the folder", { description: errorMessage(e) }))}>
          <FolderOpenIcon /> Open themes folder
        </Button>
      </div>
      <div className="text-[11.5px] text-muted-foreground">Themes are .jsonc files kept in the themes folder. Importing an .asar archive copies every theme inside it.</div>
    </div>
  );
}
