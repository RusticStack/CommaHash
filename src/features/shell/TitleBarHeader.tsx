import { effect, keymap, platform, View } from "nsh";
import { TitleBar } from "nsh/base";
import {
  isAvailable as desktopAvailable,
  Menu as DesktopMenu,
  type MenuItem as DesktopMenuItem,
} from "nsh/desktop";
import {
  activeTabId,
  autosaveEnabled,
  closeSplit,
  closeTab,
  createNewDocument,
  isSplit,
  openBeside,
  openCommandPalette,
  openExportDialog,
  pickAndOpenFiles,
  refreshVault,
  saveActiveTab,
  setAutosaveEnabled,
  setDefaultAppsDialogOpen,
  setGalleryOpen,
  setNewFileDialogOpen,
  setOpenFolderDialogOpen,
  setSettingsDialogOpen,
  setSidebarView,
  setTabViewMode,
  setThemePreference,
  sidebarOpen,
  sidePanel,
  tabIds,
  tabKind,
  tabViewMode,
  themePreference,
  toggleSidebar,
  toggleSidePanel,
  toggleTabViewMode,
  workspaceReady,
} from "../../store";
import { IconButton, Menu, MenuItem, MenuSeparator, Submenu, type IconName } from "../../ui";
import { isOfficeKind } from "../../lib/office";
import { printActiveTab } from "../export/exportTab";
import { TitleBarTabs } from "./TabStrip";

/** Wires the native desktop application menu (macOS global menu bar + OS shortcuts) reactively. */
export function useApplicationMenu(): void {
  effect(() => {
    if (!desktopAvailable || !workspaceReady()) return;
    const id = activeTabId();
    const hasTab = Boolean(id);
    const kind = id ? tabKind(id) : null;
    const viewMode = id ? tabViewMode(id) : null;
    const isMd = kind === "markdown" || kind === "mdx";
    const isText = isMd || kind === "csv";
    const theme = themePreference();
    const auto = autosaveEnabled();
    const sbOpen = sidebarOpen();

    const settingsItem: DesktopMenuItem = {
      label: "Settings…",
      shortcut: "mod+,",
      onSelect: () => setSettingsDialogOpen(true),
    };

    const menus: DesktopMenuItem[] = [];
    if (platform.os === "macos") {
      menus.push({
        label: "CommaHash",
        submenu: [
          { role: "about" },
          { type: "separator" },
          settingsItem,
          { type: "separator" },
          { label: "UI Component Gallery", onSelect: () => setGalleryOpen(true) },
          { type: "separator" },
          { role: "hide" },
          { role: "hideOthers" },
          { role: "showAll" },
          { type: "separator" },
          { role: "quit" },
        ],
      });
    }

    menus.push(
      {
        label: "File",
        submenu: [
          { label: "New Note…", shortcut: "mod+n", onSelect: () => setNewFileDialogOpen(true) },
          { label: "Quick Untitled Note", onSelect: () => void createNewDocument() },
          { type: "separator" },
          { label: "Open Folder…", shortcut: "mod+shift+o", onSelect: () => setOpenFolderDialogOpen(true) },
          { label: "Open File…", shortcut: "mod+o", onSelect: () => void pickAndOpenFiles() },
          { type: "separator" },
          { label: "Save", shortcut: "mod+s", disabled: !hasTab, onSelect: () => void saveActiveTab() },
          {
            label: "Autosave Changes",
            checked: auto,
            onSelect: () => setAutosaveEnabled(!auto),
          },
          {
            label: "Default File Associations…",
            onSelect: () => setDefaultAppsDialogOpen(true),
          },
          ...(platform.os !== "macos" ? [settingsItem] : []),
          { type: "separator" },
          {
            label: "Export to PDF…",
            shortcut: "mod+shift+e",
            disabled: !hasTab,
            onSelect: () => openExportDialog("pdf"),
          },
          {
            label: "Export to DOCX…",
            disabled: !isText,
            onSelect: () => openExportDialog("docx"),
          },
          { label: "Print…", disabled: !hasTab, onSelect: () => void printActiveTab() },
          { type: "separator" },
          {
            label: "Close Tab",
            shortcut: "mod+w",
            disabled: !hasTab,
            onSelect: () => {
              if (id) void closeTab(id);
            },
          },
          ...(platform.os !== "macos"
            ? [{ type: "separator" as const }, { role: "quit" as const, label: "Exit" }]
            : []),
        ],
      },
      {
        label: "Edit",
        submenu: [
          { role: "undo" },
          { role: "redo" },
          { type: "separator" },
          { role: "cut" },
          { role: "copy" },
          { role: "paste" },
          { role: "selectAll" },
        ],
      },
      {
        label: "View",
        submenu: [
          {
            label: sbOpen ? "Hide Sidebar" : "Show Sidebar",
            shortcut: "mod+b",
            onSelect: toggleSidebar,
          },
          {
            label: "Search in All Files",
            shortcut: "mod+shift+f",
            onSelect: () => setSidebarView("search"),
          },
          {
            label: sidePanel() ? "Hide Outline" : "Show Outline",
            shortcut: "mod+shift+l",
            onSelect: () => toggleSidePanel(sidePanel() ?? "outline"),
          },
          {
            label: isSplit() ? "Show One Document" : "Show Two Documents",
            shortcut: "mod+\\",
            disabled: tabIds().length < 2,
            onSelect: () => (isSplit() ? closeSplit() : openBeside()),
          },
          {
            label: "Command Palette…",
            shortcut: "mod+shift+p",
            onSelect: () => openCommandPalette("all"),
          },
          {
            label: "Quick Open File…",
            shortcut: "mod+p",
            onSelect: () => openCommandPalette("files"),
          },
          { type: "separator" },
          {
            label: "Live Editor",
            disabled: !isMd,
            checked: viewMode === "live",
            onSelect: () => {
              if (id && isMd) setTabViewMode(id, "live");
            },
          },
          {
            label: "Reading View",
            disabled: !isMd,
            checked: viewMode === "reading",
            onSelect: () => {
              if (id && isMd) setTabViewMode(id, "reading");
            },
          },
          {
            label: "Source Mode",
            shortcut: "mod+e",
            disabled: !isText,
            checked: viewMode === "source",
            onSelect: () => {
              if (id) toggleTabViewMode(id, "source");
            },
          },
          {
            label: "A4 Page Preview",
            shortcut: "mod+shift+a",
            disabled: !isText,
            checked: viewMode === "a4",
            onSelect: () => {
              if (id) toggleTabViewMode(id, "a4");
            },
          },
          { type: "separator" },
          {
            label: "Appearance",
            submenu: [
              { label: "System", checked: theme === "system", onSelect: () => setThemePreference("system") },
              { label: "Light", checked: theme === "light", onSelect: () => setThemePreference("light") },
              { label: "Dark", checked: theme === "dark", onSelect: () => setThemePreference("dark") },
            ],
          },
          { type: "separator" },
          { label: "Refresh Vault", onSelect: () => void refreshVault() },
          { role: "toggleFullScreen" },
        ],
      },
      {
        label: "Help",
        submenu: [
          { label: "UI Component Gallery", onSelect: () => setGalleryOpen(true) },
          ...(platform.os !== "macos" ? [{ type: "separator" as const }, { role: "about" as const }] : []),
        ],
      },
    );

    DesktopMenu.setApplicationMenu(menus);
  });
}

function themeIcon(pref: "system" | "light" | "dark"): IconName {
  if (pref === "light") return "sun";
  if (pref === "dark") return "moon";
  return "monitor";
}

/**
 * Minimal integrated desktop title bar:
 * sidebar toggle + compact app menu + integrated document tabs + appearance icon + OS window controls.
 * No permanent search bar, no duplicate tab strip, no heavy border line.
 */
export function TitleBarHeader() {
  return (
    <TitleBar class="h-[42px] items-center bg-sidebar">
      <View class="flex-1 flex-row items-center gap-1.5 pl-2.5 pr-1">
        {/* Compact leading controls */}
        <View class="flex-row items-center gap-0.5 shrink-0">
          <IconButton
            icon="panelLeft"
            size="sm"
            selected={sidebarOpen()}
            accessibilityLabel={sidebarOpen() ? "Hide sidebar" : "Show sidebar"}
            tooltip={`Toggle sidebar (${keymap.label("mod+b")})`}
            testID="toggle-sidebar-btn"
            onPress={toggleSidebar}
          />
          <Menu
            align="start"
            trigger={
              <IconButton
                icon="commaHash"
                size="sm"
                accessibilityLabel="CommaHash menu"
                tooltip="CommaHash menu"
                testID="app-menu-trigger"
              />
            }
          >
            <MenuItem
              label="Command Palette…"
              icon="command"
              shortcut={keymap.label("mod+shift+p")}
              onSelect={() => openCommandPalette("all")}
            />
            <MenuSeparator />
            <MenuItem
              label="New document…"
              icon="filePlus"
              shortcut={keymap.label("mod+n")}
              onSelect={() => setNewFileDialogOpen(true)}
            />
            <MenuItem
              label="Open folder…"
              icon="folderOpen"
              shortcut={keymap.label("mod+shift+o")}
              onSelect={() => setOpenFolderDialogOpen(true)}
            />
            <MenuItem
              label="Open file…"
              icon="fileText"
              shortcut={keymap.label("mod+o")}
              onSelect={() => void pickAndOpenFiles()}
            />
            <MenuSeparator />
            <MenuItem
              label="Save"
              icon="save"
              shortcut={keymap.label("mod+s")}
              disabled={!activeTabId()}
              onSelect={() => void saveActiveTab()}
            />
            <MenuItem
              label="Export PDF…"
              icon="download"
              shortcut={keymap.label("mod+shift+e")}
              disabled={!activeTabId()}
              onSelect={() => openExportDialog("pdf")}
            />
            <MenuItem
              label="Export DOCX…"
              icon="fileOutput"
              disabled={!activeTabId() || isOfficeKind(tabKind(activeTabId()!))}
              onSelect={() => openExportDialog("docx")}
            />
            <MenuItem
              label="Print…"
              icon="printer"
              disabled={!activeTabId()}
              onSelect={() => void printActiveTab()}
            />
            <MenuSeparator />
            <Submenu label="Appearance" icon="palette">
              <MenuItem
                label="System"
                icon="monitor"
                checked={themePreference() === "system"}
                onSelect={() => setThemePreference("system")}
              />
              <MenuItem
                label="Light"
                icon="sun"
                checked={themePreference() === "light"}
                onSelect={() => setThemePreference("light")}
              />
              <MenuItem
                label="Dark"
                icon="moon"
                checked={themePreference() === "dark"}
                onSelect={() => setThemePreference("dark")}
              />
            </Submenu>
            <MenuItem
              label="Settings…"
              icon="settings"
              shortcut={keymap.label("mod+,")}
              onSelect={() => setSettingsDialogOpen(true)}
            />
            <MenuItem
              label="UI Component Gallery"
              icon="sparkles"
              onSelect={() => setGalleryOpen(true)}
            />
          </Menu>
        </View>

        {/* Integrated document tabs (single tab bar in the entire app) */}
        <TitleBarTabs />

        {/* Quiet trailing controls (TitleBar automatically clears OS window buttons) */}
        <View class="flex-row items-center gap-0.5 shrink-0 pr-1">
          <IconButton
            icon="columns"
            size="sm"
            selected={isSplit()}
            disabled={tabIds().length < 2}
            accessibilityLabel={isSplit() ? "Show one document" : "Show two documents"}
            tooltip={`${isSplit() ? "Show one document" : "Show two documents"} (${keymap.label("mod+\\")})`}
            testID="toggle-split-btn"
            onPress={() => (isSplit() ? closeSplit() : openBeside())}
          />
          <IconButton
            icon="panelRight"
            size="sm"
            selected={sidePanel() !== null}
            accessibilityLabel={sidePanel() ? "Hide outline" : "Show outline"}
            tooltip={`Outline and links (${keymap.label("mod+shift+l")})`}
            testID="toggle-side-panel-btn"
            onPress={() => toggleSidePanel(sidePanel() ?? "outline")}
          />
          <Menu
            align="end"
            trigger={
              <IconButton
                icon={themeIcon(themePreference())}
                size="sm"
                accessibilityLabel="Theme appearance"
                tooltip="Appearance"
                testID="theme-menu-trigger"
              />
            }
          >
            <MenuItem
              label="System"
              icon="monitor"
              checked={themePreference() === "system"}
              onSelect={() => setThemePreference("system")}
            />
            <MenuItem
              label="Light"
              icon="sun"
              checked={themePreference() === "light"}
              onSelect={() => setThemePreference("light")}
            />
            <MenuItem
              label="Dark"
              icon="moon"
              checked={themePreference() === "dark"}
              onSelect={() => setThemePreference("dark")}
            />
          </Menu>
        </View>
      </View>
    </TitleBar>
  );
}
