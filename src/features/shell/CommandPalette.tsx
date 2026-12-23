import { computed, effect, keymap, signal, Text, View } from "nsh";
import type { CommandItem } from "nsh/base";
import { revealActionLabel } from "../../lib/vaultFs";
import {
  activeTabId,
  closeCommandPalette,
  closeTab,
  commandPaletteMode,
  commandPaletteOpen,
  copyFilePath,
  createNewDocument,
  openExportDialog,
  openFileFromDisk,
  pickAndOpenFiles,
  recentFiles,
  refreshVault,
  revealFile,
  saveActiveTab,
  setDefaultAppsDialogOpen,
  setGalleryOpen,
  setNewFileDialogOpen,
  setOpenFolderDialogOpen,
  setRenameTargetPath,
  setTabViewMode,
  setThemePreference,
  sidebarOpen,
  tabKind,
  tabPath,
  tabTitle,
  tabViewMode,
  toggleSidebar,
  toggleTabViewMode,
  vaultAllFiles,
} from "../../store";
import { Command, Icon, ModalSurface, type IconName } from "../../ui";

interface PaletteEntryMeta {
  icon: IconName;
  subtitle?: string;
  action: () => void;
}

const EMPTY_PALETTE: { items: CommandItem[]; meta: Map<string, PaletteEntryMeta> } = {
  items: [],
  meta: new Map(),
};

/** Global Command Palette (Ctrl+P for files, Ctrl+Shift+P / Ctrl+K for commands & files). */
export function CommandPalette() {
  const query = signal("");

  effect(() => {
    if (commandPaletteOpen()) {
      query.set("");
    }
  });

  // Zero work while closed: only builds items & maps while the modal is open.
  const paletteData = computed(() => {
    if (!commandPaletteOpen()) return EMPTY_PALETTE;
    const mode = commandPaletteMode();
    const id = activeTabId();
    const title = id ? tabTitle(id) : "";
    const kind = id ? tabKind(id) : null;
    const viewMode = id ? tabViewMode(id) : null;
    const items: CommandItem[] = [];
    const meta = new Map<string, PaletteEntryMeta>();

    // Vault Files
    for (const file of vaultAllFiles()) {
      const id = `file:${file.path}`;
      items.push({
        id,
        label: file.name,
        group: "Vault Files",
        keywords: [file.relativePath, file.kind],
      });
      meta.set(id, {
        icon: file.kind === "csv" ? "table" : file.kind === "mdx" ? "fileCode" : "fileText",
        subtitle: file.relativePath !== file.name ? file.relativePath : undefined,
        action: () => void openFileFromDisk(file.path),
      });
    }

    // Recent files not already in current vault list
    const vaultPaths = new Set(vaultAllFiles().map((f) => f.path.toLowerCase()));
    for (const rec of recentFiles()) {
      if (vaultPaths.has(rec.path.toLowerCase())) continue;
      const id = `recent:${rec.path}`;
      items.push({
        id,
        label: rec.name,
        group: "Recent Files",
        keywords: [rec.path, rec.kind],
      });
      meta.set(id, {
        icon: rec.kind === "csv" ? "table" : "fileText",
        subtitle: rec.path,
        action: () => void openFileFromDisk(rec.path),
      });
    }

    if (mode === "all") {
      const addCmd = (
        id: string,
        label: string,
        group: string,
        icon: IconName,
        action: () => void,
        shortcut?: string,
        keywords?: string[],
        disabled?: boolean,
      ) => {
        items.push({ id, label, group, shortcut, keywords, disabled });
        meta.set(id, { icon, action });
      };

      addCmd("cmd:new-file", "New document…", "Workspace", "filePlus", () => setNewFileDialogOpen(true), keymap.label("mod+n"), ["create", "note", "csv"]);
      addCmd("cmd:quick-note", "Quick untitled note", "Workspace", "edit", () => void createNewDocument(), undefined, ["blank", "scratch"]);
      addCmd("cmd:open-folder", "Open vault folder…", "Workspace", "folderOpen", () => setOpenFolderDialogOpen(true), keymap.label("mod+shift+o"), ["directory", "vault"]);
      addCmd("cmd:open-file", "Open file from disk…", "Workspace", "fileText", () => void pickAndOpenFiles(), keymap.label("mod+o"), ["import", "picker"]);
      addCmd("cmd:refresh", "Refresh vault files", "Workspace", "refresh", () => void refreshVault(), undefined, ["rescan"]);

      if (id && kind) {
        addCmd("cmd:save", `Save “${title}”`, "Document", "save", () => void saveActiveTab(), keymap.label("mod+s"), ["write"]);
        if (kind !== "csv") {
          addCmd("cmd:mode-live", "Switch to Live Editor", "View Mode", "edit", () => setTabViewMode(id, "live"), undefined, ["rich", "wysiwyg"]);
          addCmd("cmd:mode-reading", "Switch to Reading View", "View Mode", "eye", () => setTabViewMode(id, "reading"), undefined, ["preview", "markdown"]);
        } else {
          addCmd("cmd:mode-table", "Switch to Data Table", "View Mode", "table", () => setTabViewMode(id, "table"), undefined, ["grid", "csv"]);
        }
        addCmd(
          "cmd:mode-source",
          viewMode === "source" ? "Exit Source Mode" : "Switch to Source Mode",
          "View Mode",
          "code",
          () => toggleTabViewMode(id, "source"),
          keymap.label("mod+e"),
          ["raw", "markdown"],
        );
        addCmd(
          "cmd:mode-a4",
          viewMode === "a4" ? "Exit A4 Page Preview" : "Open A4 Page Preview",
          "View Mode",
          "printer",
          () => toggleTabViewMode(id, "a4"),
          keymap.label("mod+shift+a"),
          ["print", "pages", "pdf"],
        );
        addCmd("cmd:export-pdf", "Export current document to PDF…", "Export", "printer", () => openExportDialog("pdf"), keymap.label("mod+shift+e"), ["print", "a4"]);
        addCmd("cmd:export-docx", "Export current document to DOCX…", "Export", "fileOutput", () => openExportDialog("docx"), undefined, ["word", "office"]);
        const filePath = tabPath(id);
        if (filePath) {
          addCmd("cmd:rename", `Rename “${title}”…`, "Document", "edit", () => setRenameTargetPath(filePath), undefined, ["file", "name"]);
          addCmd("cmd:reveal", revealActionLabel(), "Document", "externalLink", () => void revealFile(filePath), undefined, ["show", "folder", "explorer", "finder"]);
          addCmd("cmd:copy-path", "Copy file path", "Document", "copy", () => void copyFilePath(filePath), undefined, ["clipboard", "location"]);
        }
        addCmd("cmd:close-tab", `Close “${title}”`, "Document", "x", () => void closeTab(id), keymap.label("mod+w"));
      }

      addCmd(
        "cmd:toggle-sidebar",
        sidebarOpen() ? "Hide sidebar" : "Show sidebar",
        "Appearance",
        "panelLeft",
        toggleSidebar,
        keymap.label("mod+b"),
        ["vault", "panel"],
      );
      addCmd("cmd:theme-system", "Theme: Follow system", "Appearance", "monitor", () => setThemePreference("system"), undefined, ["appearance", "auto"]);
      addCmd("cmd:theme-light", "Theme: Light", "Appearance", "sun", () => setThemePreference("light"), undefined, ["appearance", "day"]);
      addCmd("cmd:theme-dark", "Theme: Dark", "Appearance", "moon", () => setThemePreference("dark"), undefined, ["appearance", "night"]);
      addCmd("cmd:default-apps", "Set CommaHash as Default App…", "Workspace", "checkCircle", () => setDefaultAppsDialogOpen(true), undefined, ["default", "associate", "extensions", "open with", "markdown", "csv", "mdx"]);
      addCmd("cmd:ui-gallery", "Open UI Component Gallery", "Help", "palette", () => setGalleryOpen(true), undefined, ["design", "tokens", "components"]);
    }

    return { items, meta };
  });

  const handleSelect = (id: string) => {
    const entry = paletteData().meta.get(id);
    closeCommandPalette();
    entry?.action();
  };

  return (
    <ModalSurface
      open={commandPaletteOpen()}
      onOpenChange={(open) => {
        if (!open) closeCommandPalette();
      }}
      accessibilityLabel={
        commandPaletteMode() === "files" ? "Quick open file" : "Command palette"
      }
      width="md"
      testID="command-palette-dialog"
    >
      <Command
        items={paletteData().items}
        query={query()}
        onQueryChange={query.set}
        placeholder={
          commandPaletteMode() === "files"
            ? "Jump to a file in the vault…"
            : "Search commands and files…"
        }
        accessibilityLabel="Command palette search"
        onSelect={handleSelect}
        onCancel={closeCommandPalette}
        renderItem={(entry) => {
          const info = paletteData().meta.get(entry.id);
          return (
            <View class="flex-row flex-1 min-w-0 items-center justify-between gap-3">
              <View class="flex-row flex-1 min-w-0 items-center gap-2.5">
                <Icon
                  name={info?.icon ?? "command"}
                  size="sm"
                  tone="muted-foreground"
                />
                <View class="flex-1 min-w-0">
                  <Text class="truncate text-xs font-medium text-popover-foreground group-focus:text-accent-foreground">
                    {entry.label}
                  </Text>
                  <If when={info?.subtitle}>
                    {(sub) => (
                      <Text class="truncate text-xs text-muted-foreground">
                        {sub()}
                      </Text>
                    )}
                  </If>
                </View>
              </View>
              <If when={entry.shortcut}>
                {(sc) => (
                  <Text class="font-mono text-xs text-muted-foreground">{sc()}</Text>
                )}
              </If>
            </View>
          );
        }}
        empty={
          <View class="p-6 items-center gap-1">
            <Text class="text-xs font-medium text-foreground">No matching items</Text>
            <Text class="text-xs text-muted-foreground">
              Try a different keyword or press Escape to close.
            </Text>
          </View>
        }
        footer={
          <View class="flex-row items-center justify-between border-t border-border bg-card px-3.5 py-2">
            <Text class="text-xs text-muted-foreground">
              Arrows to navigate · Enter to run · Esc to close
            </Text>
            <Text class="font-mono text-xs text-muted-foreground">CommaHash</Text>
          </View>
        }
      />
    </ModalSurface>
  );
}
