import { cleanup, ErrorBoundary, keymap, mount, signal, Text, View } from "nsh";
import { Application, isAvailable as desktopAvailable, Window, type WindowRef } from "nsh/desktop";
import path from "path";
import { ExportDialog } from "./src/features/export/ExportDialog";
import { CommandPalette } from "./src/features/shell/CommandPalette";
import { DocumentWorkspace } from "./src/features/shell/DocumentWorkspace";
import { StatusBar } from "./src/features/shell/StatusBar";
import { TitleBarHeader, useApplicationMenu } from "./src/features/shell/TitleBarHeader";
import { NewFileDialog, OpenFolderDialog, RenameFileDialog } from "./src/features/vault/VaultDialogs";
import { VaultSidebar } from "./src/features/vault/VaultSidebar";
import { isSupportedDocument } from "./src/lib/files";
import {
  activeTab,
  closeTab,
  fileDragOver,
  galleryOpen,
  handleDroppedUris,
  initializeWorkspace,
  isTabDirty,
  openCommandPalette,
  openExportDialog,
  openFileFromDisk,
  pickAndOpenFiles,
  saveActiveTab,
  setFileDragOver,
  setGalleryOpen,
  setNewFileDialogOpen,
  setOpenFolderDialogOpen,
  setSidebarWidth,
  setTabViewMode,
  sidebarOpen,
  sidebarWidth,
  toggleSidebar,
} from "./src/store";
import {
  Button,
  ResizablePanel,
  ResizablePanelGroup,
  ToastViewport,
  UiGallery,
} from "./src/ui";

function CommaHashShell() {
  useApplicationMenu();

  // Bootstrap persisted vault, theme, and sample workspace once on launch
  void initializeWorkspace();

  // Bind desktop keyboard shortcuts once for the shell's lifetime
  keymap.bind("mod+p", () => openCommandPalette("files"));
  keymap.bind("mod+shift+p", () => openCommandPalette("all"));
  keymap.bind("mod+k", () => openCommandPalette("all"));
  keymap.bind("mod+b", toggleSidebar);
  keymap.bind("mod+s", () => void saveActiveTab());
  keymap.bind("mod+n", () => setNewFileDialogOpen(true));
  keymap.bind("mod+o", () => void pickAndOpenFiles());
  keymap.bind("mod+shift+o", () => setOpenFolderDialogOpen(true));
  keymap.bind("mod+w", () => {
    const tab = activeTab();
    if (tab) void closeTab(tab.id);
  });
  keymap.bind("mod+e", () => {
    const tab = activeTab();
    if (!tab) return;
    const next = tab.viewMode === "source" ? (tab.kind === "csv" ? "table" : "live") : "source";
    setTabViewMode(tab.id, next);
  });
  keymap.bind("mod+shift+a", () => {
    const tab = activeTab();
    if (!tab) return;
    const next = tab.viewMode === "a4" ? (tab.kind === "csv" ? "table" : "live") : "a4";
    setTabViewMode(tab.id, next);
  });
  keymap.bind("mod+shift+e", () => {
    if (activeTab()) openExportDialog("pdf");
  });

  if (desktopAvailable) {
    const stopOpenFiles = Application.on("openFiles", ({ paths }) => {
      for (const p of paths) {
        void openFileFromDisk(p);
      }
    });
    cleanup(stopOpenFiles);
  }

  return (
    <View
      class="flex-1 min-h-0 bg-sidebar"
      onFileDragEnter={() => setFileDragOver(true)}
      onFileDragLeave={() => setFileDragOver(false)}
      onFileDrop={(e) => {
        setFileDragOver(false);
        if (e.uris.length > 0) void handleDroppedUris(e.uris);
      }}
    >
      {/* Single integrated title bar with tabs + minimal controls */}
      <TitleBarHeader />

      <If
        when={!galleryOpen()}
        else={
          <View class="flex-1 min-h-0 px-2 pb-1">
            <View class="flex-1 min-h-0 overflow-hidden rounded-(--radius-lg) border border-border/50 bg-background">
              <UiGallery onClose={() => setGalleryOpen(false)} />
            </View>
          </View>
        }
      >
        <View class="flex-1 min-h-0">
          <ResizablePanelGroup axis="horizontal" class="flex-1 min-h-0">
            <ResizablePanel
              size={sidebarWidth()}
              minSize={196}
              maxSize={380}
              fixed
              visible={sidebarOpen()}
              onResize={setSidebarWidth}
              class="min-h-0"
            >
              <VaultSidebar />
            </ResizablePanel>

            <ResizablePanel minSize={420} class="flex-1 min-w-0 min-h-0">
              {/* Elevated Arc/Linear rounded floating document canvas */}
              <View class={`flex-1 min-w-0 min-h-0 pb-1 ${sidebarOpen() ? "pr-2 pl-0.5" : "px-2"}`}>
                <View class="flex-1 min-w-0 min-h-0 overflow-hidden rounded-(--radius-lg) border border-border/50 bg-background shadow-xs">
                  <DocumentWorkspace />
                </View>
              </View>
            </ResizablePanel>
          </ResizablePanelGroup>
        </View>
      </If>

      <StatusBar />

      {/* Window-wide drop overlay feedback */}
      <If when={fileDragOver()}>
        <View class="pointer-events-none absolute inset-3 items-center justify-center rounded-(--radius-lg) border-2 border-dashed border-primary/70 bg-accent/25">
          <View class="rounded-(--radius-lg) border border-border/65 bg-popover px-5 py-3 shadow-xl">
            <Text class="text-sm font-medium text-popover-foreground">
              Drop folder, Markdown, MDX, CSV, or image
            </Text>
          </View>
        </View>
      </If>

      {/* Modals, Command Palette & Toasts */}
      <CommandPalette />
      <OpenFolderDialog />
      <NewFileDialog />
      <RenameFileDialog />
      <ExportDialog />
      <ToastViewport />
    </View>
  );
}

function Root() {
  const mainOpen = signal(true);
  let mainWindowRef: WindowRef | undefined;

  const windowTitle = () => {
    const tab = activeTab();
    if (!tab) return "CommaHash";
    const dirtyPrefix = isTabDirty(tab) ? "• " : "";
    return `${dirtyPrefix}${tab.title} — CommaHash`;
  };

  if (desktopAvailable) {
    const stopReopen = Application.on("reopen", () => {
      mainOpen.set(true);
      mainWindowRef?.show();
      mainWindowRef?.focus();
    });
    const stopSecondInstance = Application.on("secondInstance", ({ args, cwd }) => {
      mainOpen.set(true);
      mainWindowRef?.show();
      mainWindowRef?.focus();
      for (const arg of args) {
        if (!arg || arg.startsWith("-")) continue;
        const resolved = path.isAbsolute(arg) ? arg : path.resolve(cwd, arg);
        if (isSupportedDocument(resolved)) {
          void openFileFromDisk(resolved);
        }
      }
    });
    cleanup(() => {
      stopReopen();
      stopSecondInstance();
    });
  }

  return (
    <Window
      ref={(w) => (mainWindowRef = w)}
      id="main"
      open={mainOpen()}
      onOpenChange={({ open }) => mainOpen.set(open)}
      title={windowTitle()}
      titleBar={{ style: "hidden", height: 42 }}
      backdrop="window"
      defaultSize={{ width: 1320, height: 840 }}
      minSize={{ width: 820, height: 540 }}
      restoreBounds
    >
      <ErrorBoundary
        fallback={(err, reset) => (
          <View class="flex-1 items-center justify-center gap-4 bg-background p-8">
            <Text class="text-base font-semibold text-foreground">
              CommaHash encountered an unexpected error
            </Text>
            <Text class="max-w-lg text-xs font-mono text-destructive text-center">
              {String(err)}
            </Text>
            <Button variant="primary" label="Reload workspace" onPress={reset} />
          </View>
        )}
      >
        <CommaHashShell />
      </ErrorBoundary>
    </Window>
  );
}

mount(Root);
