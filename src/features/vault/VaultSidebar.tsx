import { computed, keymap, signal, Text, View } from "nsh";
import type { TreeItem } from "nsh/base";
import {
  isAvailable as desktopAvailable,
  Menu as DesktopMenu,
  type MenuItem as DesktopMenuItem,
} from "nsh/desktop";
import path from "path";
import { revealActionLabel, type VaultNode } from "../../lib/vaultFs";
import {
  copyFilePath,
  deleteVaultFile,
  forgetWorkspace,
  openFileBeside,
  openSavedWorkspace,
  removeWorkspaceFolder,
  savedWorkspaces,
  saveWorkspaceAs,
  setSidebarView,
  sidebarView,
  workspaceFolders,
  expandedFolders,
  openFileFromDisk,
  recentFiles,
  refreshVault,
  revealFile,
  selectedTreeId,
  setExpandedFolders,
  setNewFileDialogOpen,
  setOpenFolderDialogOpen,
  setRenameTargetPath,
  setSelectedTreeId,
  setVaultFilter,
  vaultError,
  vaultFilter,
  vaultLoading,
  vaultNodes,
} from "../../store";
import {
  animateLayoutChange,
  Button,
  Dialog,
  EmptyState,
  Field,
  Icon,
  IconButton,
  Input,
  Menu,
  MenuItem,
  MenuSeparator,
  SegmentedTab,
  SegmentedTabs,
  Spinner,
  Submenu,
  Tree,
} from "../../ui";
import { motionClass } from "../../ui/motion";
import { iconForKind } from "./fileIcon";
import { SearchPanel } from "./SearchPanel";

/** The open folders and the workspaces kept under a name. */
function WorkspaceMenu() {
  const naming = signal(false);
  const name = signal("");

  const current = () => {
    const open = workspaceFolders().join("\n");
    return savedWorkspaces().find((workspace) => workspace.folders.join("\n") === open) ?? null;
  };
  const title = () => {
    const folders = workspaceFolders();
    if (folders.length === 0) return "Open folder";
    const saved = current();
    if (saved) return saved.name;
    return folders.length === 1 ? path.basename(folders[0]) || folders[0] : `${folders.length} folders`;
  };
  const save = () => {
    if (!name().trim()) return;
    saveWorkspaceAs(name());
    naming.set(false);
  };

  return (
    <>
      <Menu
        trigger={
          <Button
            variant="ghost"
            size="xs"
            icon={workspaceFolders().length > 1 ? "layers" : "folderOpen"}
            accessibilityLabel={`Workspace: ${title()}`}
            testID="workspace-menu"
            class="w-full justify-start px-2"
          >
            <Text class="min-w-0 flex-1 truncate text-xs font-medium text-sidebar-foreground">{title()}</Text>
            <Icon name="chevronDown" size="xs" tone="muted-foreground" />
          </Button>
        }
      >
        <MenuItem
          label="Open folder…"
          icon="folderOpen"
          shortcut={keymap.label("mod+shift+o")}
          onSelect={() => setOpenFolderDialogOpen(true)}
        />
        <MenuItem
          label="Save workspace as…"
          icon="layers"
          disabled={workspaceFolders().length === 0}
          onSelect={() => {
            name.set(current()?.name ?? "");
            naming.set(true);
          }}
        />
        <If when={workspaceFolders().length > 1}>
          <Submenu label="Remove folder" icon="minus">
            <Each of={workspaceFolders()} key={(folder) => folder}>
              {(folder) => (
                <MenuItem label={path.basename(folder()) || folder()} onSelect={() => removeWorkspaceFolder(folder())} />
              )}
            </Each>
          </Submenu>
        </If>
        <MenuItem label="Refresh files" icon="refresh" onSelect={() => void refreshVault()} />
        <If when={savedWorkspaces().length > 0}>
          <MenuSeparator />
          <Each of={savedWorkspaces()} key={(workspace) => workspace.name}>
            {(workspace) => (
              <MenuItem
                label={workspace().name}
                checked={current()?.name === workspace().name}
                onSelect={() => void openSavedWorkspace(workspace().name)}
              />
            )}
          </Each>
          <Submenu label="Forget workspace" icon="trash">
            <Each of={savedWorkspaces()} key={(workspace) => workspace.name}>
              {(workspace) => (
                <MenuItem label={workspace().name} onSelect={() => forgetWorkspace(workspace().name)} />
              )}
            </Each>
          </Submenu>
        </If>
      </Menu>

      <If when={naming()}>
        <Dialog
          open={naming()}
          onOpenChange={naming.set}
          title="Save workspace"
          description="Opens these folders together again from the menu above the files."
          width="sm"
          testID="save-workspace-dialog"
          footer={
            <>
              <Button variant="secondary" label="Cancel" onPress={() => naming.set(false)} />
              <Button variant="primary" label="Save" disabled={!name().trim()} onPress={save} />
            </>
          }
        >
          <Field
            label="Name"
            value={name()}
            onChange={name.set}
            onSubmit={save}
            placeholder="Work"
            testID="workspace-name"
          />
        </Dialog>
      </If>
    </>
  );
}

function filterVaultNodes(nodes: VaultNode[], query: string): VaultNode[] {
  const q = query.trim().toLowerCase();
  if (!q) return nodes;
  const result: VaultNode[] = [];
  for (const node of nodes) {
    if (node.isDirectory) {
      const filteredChildren = filterVaultNodes(node.children ?? [], q);
      if (filteredChildren.length > 0 || node.name.toLowerCase().includes(q)) {
        result.push({ ...node, children: filteredChildren });
      }
    } else if (node.name.toLowerCase().includes(q)) {
      result.push(node);
    }
  }
  return result;
}

function toTreeItems(nodes: VaultNode[]): TreeItem[] {
  return nodes.map((n) => ({
    id: n.id,
    label: n.name,
    expandable: n.isDirectory ? true : undefined,
    children: n.children ? toTreeItems(n.children) : undefined,
  }));
}

function indexNodeKinds(nodes: VaultNode[], out: Map<string, VaultNode>): void {
  for (const n of nodes) {
    out.set(n.id, n);
    if (n.children) indexNodeKinds(n.children, out);
  }
}

/**
 * Calm, low-weight sidebar explorer (Linear / Arc style).
 * No permanent search box, no heavy divider lines, soft hover/selection pills.
 */
export function VaultSidebar() {
  const filterOpen = signal(false);
  const filteredNodes = computed(() => filterVaultNodes(vaultNodes(), vaultFilter()));
  const treeItems = computed(() => toTreeItems(filteredNodes()));
  const nodeLookup = computed(() => {
    const map = new Map<string, VaultNode>();
    indexNodeKinds(vaultNodes(), map);
    return map;
  });

  const toggleFilter = () => {
    animateLayoutChange();
    if (filterOpen()) {
      setVaultFilter("");
      filterOpen.set(false);
    } else {
      filterOpen.set(true);
    }
  };

  const openNode = (id: string) => {
    const node = nodeLookup().get(id);
    if (node && !node.isDirectory) void openFileFromDisk(node.path);
  };

  // A press opens a file. The arrow keys only move the selection, and Return opens what they reached:
  // the tree reports both as a new selection, so the pointer tells them apart.
  let pressing = false;
  let releasedAt = 0;
  const isPress = () => pressing || Date.now() - releasedAt < 300;
  const release = () => {
    pressing = false;
    releasedAt = Date.now();
  };

  const showNodeMenu = (node: VaultNode, position: { x: number; y: number }) => {
    const locate: DesktopMenuItem[] = [
      { label: revealActionLabel(), onSelect: () => void revealFile(node.path) },
      { label: "Copy path", onSelect: () => void copyFilePath(node.path) },
    ];
    const isWorkspaceFolder = workspaceFolders().includes(node.path);
    void DesktopMenu.popup(
      node.isDirectory
        ? [
            { label: "New file here…", onSelect: () => setNewFileDialogOpen(true, node.path) },
            { type: "separator" },
            ...locate,
            ...(isWorkspaceFolder
              ? [
                  { type: "separator" as const },
                  { label: "Remove from workspace", onSelect: () => removeWorkspaceFolder(node.path) },
                ]
              : []),
          ]
        : [
            { label: "Open", onSelect: () => void openFileFromDisk(node.path) },
            { label: "Open to the side", onSelect: () => void openFileBeside(node.path) },
            { label: "Rename…", onSelect: () => setRenameTargetPath(node.path) },
            { type: "separator" },
            ...locate,
            { type: "separator" },
            {
              label: "Delete…",
              destructive: true,
              onSelect: () => void deleteVaultFile(node.path),
            },
          ],
      position,
    );
  };

  const files = () => (
    <View class="flex-1 min-h-0">
      {/* Collapsible inline filter (hidden by default — zero permanent search chrome) */}
      <If when={filterOpen() || vaultFilter().length > 0}>
        <View class="px-2.5 pb-2">
          <Input
            variant="soft"
            value={vaultFilter()}
            onChange={setVaultFilter}
            leadingIcon="search"
            placeholder="Filter files…"
            accessibilityLabel="Filter vault files"
            size="xs"
            autoFocus
            testID="sidebar-filter"
          />
        </View>
      </If>

      {/* Vault Tree */}
      <If when={vaultLoading()}>
        <View class="flex-1 items-center justify-center p-6">
          <Spinner label="Scanning folder…" />
        </View>
      </If>

      <If when={!vaultLoading() ? vaultError() : null}>
        {(err) => (
          <EmptyState
            icon="alertTriangle"
            title="Folder could not be read"
            description={err()}
            action={
              <Button
                variant="secondary"
                size="sm"
                label="Choose another folder…"
                onPress={() => setOpenFolderDialogOpen(true)}
              />
            }
          />
        )}
      </If>

      <If when={workspaceFolders().length > 0 && !vaultLoading() && !vaultError()}>
        <Tree
          items={treeItems()}
          expanded={expandedFolders()}
          selected={selectedTreeId()}
          accessibilityLabel="Vault files"
          onExpandedChange={setExpandedFolders}
          onTouchStart={() => (pressing = true)}
          onTouchEnd={release}
          onTouchCancel={release}
          onSelectedChange={(id) => {
            setSelectedTreeId(id);
            if (isPress()) openNode(id);
          }}
          onAction={openNode}
          renderItem={(entry) => {
            const node = () => nodeLookup().get(entry.id);
            const indentPx = entry.depth * 14;
            return (
              <View
                style={{ paddingLeft: indentPx }}
                // The tree reports no new selection for the row that has it already.
                onTouchEnd={() => {
                  if (selectedTreeId() === entry.id) openNode(entry.id);
                }}
                onContextMenu={(e) => {
                  const target = node();
                  if (target && desktopAvailable) showNodeMenu(target, e.pagePosition);
                }}
                class="flex-row flex-1 min-w-0 items-center gap-2"
              >
                <View class="size-3.5 items-center justify-center">
                  <If when={entry.folder}>
                    <Icon
                      name="chevronRight"
                      size="xs"
                      tone="muted-foreground"
                      class={`${motionClass.chevron} group-aria-expanded:rotate-90`}
                    />
                  </If>
                </View>
                <Icon
                  name={entry.folder ? "folder" : iconForKind(node()?.kind)}
                  size="xs"
                  tone={selectedTreeId() === entry.id ? "foreground" : "muted-foreground"}
                />
                <Text class="flex-1 truncate text-xs text-sidebar-foreground group-selected:font-medium group-selected:text-sidebar-accent-foreground">
                  {entry.label}
                </Text>
              </View>
            );
          }}
          empty={
            <EmptyState
              icon="folder"
              title={vaultFilter().trim() ? "No matching files" : "No documents yet"}
              description={
                vaultFilter().trim()
                  ? "Try clearing the filter or creating a new note."
                  : "This folder has no Markdown or CSV files yet."
              }
              action={
                <Button
                  variant="secondary"
                  size="xs"
                  label="New note"
                  icon="filePlus"
                  onPress={() => setNewFileDialogOpen(true)}
                />
              }
            />
          }
        />
      </If>

      {/* Quiet Recent Files (spaced gently, no heavy box divider) */}
      <If when={recentFiles().length > 0}>
        <View class="px-2.5 pt-3 pb-2 gap-1">
          <Text class="px-2 pb-0.5 text-xs font-medium text-muted-foreground/80">
            Recent
          </Text>
          <View class="gap-0.5">
            <Each of={recentFiles().slice(0, 3)} key={(r) => r.path}>
              {(rec) => (
                <Button
                  variant="ghost"
                  size="xs"
                  icon={iconForKind(rec().kind)}
                  accessibilityLabel={`Open recent file ${rec().name}`}
                  onPress={() => void openFileFromDisk(rec().path)}
                  class="justify-start w-full px-2"
                >
                  <Text class="truncate text-xs text-muted-foreground">
                    {rec().name}
                  </Text>
                </Button>
              )}
            </Each>
          </View>
        </View>
      </If>
    </View>
  );

  return (
    <View class="flex-1 min-h-0 bg-sidebar pt-1">
      <View class="gap-1.5 px-2.5 pb-2">
        <WorkspaceMenu />
        <View class="flex-row items-center justify-between gap-1">
          <SegmentedTabs accessibilityLabel="Sidebar view">
            <SegmentedTab
              label="Files"
              selected={sidebarView() === "files"}
              testID="sidebar-files"
              onPress={() => setSidebarView("files")}
            />
            <SegmentedTab
              label="Search"
              selected={sidebarView() === "search"}
              testID="sidebar-search"
              onPress={() => setSidebarView("search")}
            />
          </SegmentedTabs>
          <View class="flex-row items-center gap-0.5 shrink-0">
            <If when={sidebarView() === "files"}>
              <IconButton
                icon="filter"
                size="xs"
                selected={filterOpen() || vaultFilter().length > 0}
                accessibilityLabel="Filter files by name"
                tooltip="Filter files by name"
                testID="sidebar-filter-toggle"
                onPress={toggleFilter}
              />
            </If>
            <IconButton
              icon="filePlus"
              size="xs"
              accessibilityLabel="New file"
              tooltip={`New file (${keymap.label("mod+n")})`}
              testID="sidebar-new-file"
              onPress={() => setNewFileDialogOpen(true)}
            />
          </View>
        </View>
      </View>

      <If when={sidebarView() === "search"} else={files()}>
        <SearchPanel />
      </If>
    </View>
  );
}
