import { cleanup, ErrorBoundary, keymap, mount, signal, Text, View } from "nsh";
import { Application, isAvailable as desktopAvailable, Window, type WindowRef } from "nsh/desktop";
import path from "path";
import { ExportDialog } from "./src/features/export/ExportDialog";
import { CommandPalette } from "./src/features/shell/CommandPalette";
import { DefaultAppsDialog } from "./src/features/shell/DefaultAppsDialog";
import { DocumentWorkspace } from "./src/features/shell/DocumentWorkspace";
import { SettingsDialog } from "./src/features/shell/SettingsDialog";
import { SidePanel } from "./src/features/shell/SidePanel";
import { StatusBar } from "./src/features/shell/StatusBar";
import { TitleBarHeader, useApplicationMenu } from "./src/features/shell/TitleBarHeader";
import { NewFileDialog, OpenFolderDialog, RenameFileDialog } from "./src/features/vault/VaultDialogs";
import { VaultSidebar } from "./src/features/vault/VaultSidebar";
import { isSupportedDocument } from "./src/lib/files";
import {
  activeTabId,
  closeSplit,
  closeTab,
  commandPaletteOpen,
  defaultAppsDialogOpen,
  exportDialogOpen,
  fileDragOver,
  galleryOpen,
  handleDroppedUris,
  initializeWorkspace,
  isSplit,
  newFileDialogOpen,
  openCommandPalette,
  openExportDialog,
  openBeside,
  openFilesFromDisk,
  openFolderDialogOpen,
  pickAndOpenFiles,
  refreshVault,
  renameTargetPath,
  saveActiveTab,
  setFileDragOver,
  setGalleryOpen,
  setNewFileDialogOpen,
  setOpenFolderDialogOpen,
  setSettingsDialogOpen,
  setSidebarView,
  setSidebarWidth,
  settingsDialogOpen,
  settleAllEdits,
  SIDEBAR_MAX_WIDTH,
  SIDEBAR_MIN_WIDTH,
  sidebarOpen,
  sidebarWidth,
  sidePanel,
  syncTabsWithDisk,
  tabDirty,
  tabTitle,
  toggleSidebar,
  toggleSidePanel,
  toggleTabViewMode,
} from "./src/store";
import {
  Button,
  ResizablePanel,
  ResizablePanelGroup,
  ToastViewport,
  UiGallery,
} from "./src/ui";

const SIDE_PANEL_WIDTH = 260;

function CommaHashShell() {
  useApplicationMenu();

  // The Live editor binds every Ctrl and Cmd key while it has the focus: the app's shortcuts come before it.
  const bindShortcut = (keys: string, run: () => void) => keymap.bind(keys, run, { overFocused: true });
  bindShortcut("mod+p", () => openCommandPalette("files"));
  bindShortcut("mod+shift+p", () => openCommandPalette("all"));
  bindShortcut("mod+k", () => openCommandPalette("all"));
  keymap.bind("mod+b", toggleSidebar); // Bold while writing in Live
  bindShortcut("mod+s", () => void saveActiveTab());
  bindShortcut("mod+n", () => setNewFileDialogOpen(true));
  bindShortcut("mod+o", () => void pickAndOpenFiles());
  bindShortcut("mod+shift+o", () => setOpenFolderDialogOpen(true));
  bindShortcut("mod+w", () => {
    const id = activeTabId();
    if (id) void closeTab(id);
  });
  bindShortcut("mod+e", () => {
    const id = activeTabId();
    if (id) toggleTabViewMode(id, "source");
  });
  bindShortcut("mod+shift+a", () => {
    const id = activeTabId();
    if (id) toggleTabViewMode(id, "a4");
  });
  bindShortcut("mod+shift+f", () => setSidebarView("search"));
  bindShortcut("mod+shift+l", () => toggleSidePanel("outline"));
  bindShortcut("mod+\\", () => (isSplit() ? closeSplit() : openBeside()));
  bindShortcut("mod+,", () => setSettingsDialogOpen(true));
  bindShortcut("mod+shift+e", () => {
    if (activeTabId()) openExportDialog("pdf");
  });

  if (desktopAvailable) {
    const stopOpenFiles = Application.on("openFiles", ({ paths }) => {
      void openFilesFromDisk(paths);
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

      {/* Keep workspace mounted via display:none while Gallery is open so closing Gallery never remounts editors */}
      <View
        style={{ display: galleryOpen() ? "none" : "flex" }}
        class="flex-1 min-h-0 flex-col"
      >
        <ResizablePanelGroup axis="horizontal" class="flex-1 min-h-0">
          <ResizablePanel
            size={sidebarWidth()}
            minSize={SIDEBAR_MIN_WIDTH}
            maxSize={SIDEBAR_MAX_WIDTH}
            fixed
            visible={sidebarOpen()}
            onResize={setSidebarWidth}
            class="min-h-0"
          >
            <VaultSidebar />
          </ResizablePanel>

          <ResizablePanel minSize={420} class="flex-1 min-w-0 min-h-0">
            {/* Elevated Arc/Linear rounded floating document canvas */}
            <View
              class={`flex-1 min-w-0 min-h-0 pb-1 ${sidebarOpen() ? "pl-0.5" : "pl-2"} ${sidePanel() ? "pr-0.5" : "pr-2"}`}
            >
              <View class="flex-1 min-w-0 min-h-0 overflow-hidden rounded-(--radius-lg) border border-border/50 bg-background shadow-xs">
                <DocumentWorkspace />
              </View>
            </View>
          </ResizablePanel>

          <ResizablePanel
            size={SIDE_PANEL_WIDTH}
            minSize={200}
            maxSize={420}
            fixed
            visible={sidePanel() !== null}
            class="min-h-0"
          >
            <If when={sidePanel() !== null}>
              <SidePanel />
            </If>
          </ResizablePanel>
        </ResizablePanelGroup>
      </View>

      <If when={galleryOpen()}>
        <View class="flex-1 min-h-0 px-2 pb-1">
          <View class="flex-1 min-h-0 overflow-hidden rounded-(--radius-lg) border border-border/50 bg-background">
            <UiGallery onClose={() => setGalleryOpen(false)} />
          </View>
        </View>
      </If>

      <StatusBar />

      {/* Window-wide drop overlay feedback */}
      <If when={fileDragOver()}>
        <View class="pointer-events-none absolute inset-3 items-center justify-center rounded-(--radius-lg) border-2 border-dashed border-primary/70 bg-accent/25">
          <View class="rounded-(--radius-lg) border border-border/65 bg-popover px-5 py-3 shadow-xl">
            <Text class="text-sm font-medium text-popover-foreground">
              Drop a folder, document, table or image
            </Text>
          </View>
        </View>
      </If>

      {/* Lazy-mounted Modals, Command Palette & Toasts (zero closed-dialog nodes on startup) */}
      <If when={commandPaletteOpen()}>
        <CommandPalette />
      </If>
      <If when={openFolderDialogOpen()}>
        <OpenFolderDialog />
      </If>
      <If when={newFileDialogOpen()}>
        <NewFileDialog />
      </If>
      <If when={Boolean(renameTargetPath())}>
        <RenameFileDialog />
      </If>
      <If when={exportDialogOpen()}>
        <ExportDialog />
      </If>
      <If when={settingsDialogOpen()}>
        <SettingsDialog />
      </If>
      <If when={defaultAppsDialogOpen()}>
        <DefaultAppsDialog />
      </If>
      <ToastViewport />
    </View>
  );
}

function Root() {
  // Overlap Storage + disk file / vault loading with Win32 window creation & Frame 1 mount
  void initializeWorkspace();

  const mainOpen = signal(true);
  let mainWindowRef: WindowRef | undefined;

  const windowTitle = () => {
    const id = activeTabId();
    if (!id) return "CommaHash";
    const dirtyPrefix = tabDirty(id) ? "• " : "";
    return `${dirtyPrefix}${tabTitle(id)} — CommaHash`;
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
      const files = args
        .filter((arg) => arg && !arg.startsWith("-"))
        .map((arg) => path.resolve(cwd, arg))
        .filter(isSupportedDocument);
      if (files.length > 0) void openFilesFromDisk(files);
    });
    // Exit, the quit key and the system shutting down all ask about unsaved edits first.
    Application.setQuitRequestOptions({ system: true });
    const stopQuitRequest = Application.on("quitRequest", async () => {
      if (await settleAllEdits()) Application.quit();
      else Application.cancelQuitRequest();
    });
    cleanup(() => {
      stopReopen();
      stopSecondInstance();
      stopQuitRequest();
    });
  }

  const closeWindow = async () => {
    if (await settleAllEdits()) mainWindowRef?.close();
  };

  return (
    <Window
      ref={(w) => (mainWindowRef = w)}
      id="main"
      open={mainOpen()}
      onOpenChange={({ open }) => mainOpen.set(open)}
      closeOnPress={false}
      onClosePress={() => void closeWindow()}
      onFocusChange={({ focused }) => {
        if (!focused) return;
        // Other programs may have changed the files meanwhile.
        void syncTabsWithDisk();
        void refreshVault();
      }}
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
