import { computed, keymap, signal, Text, View } from "nsh";
import type { TreeItem } from "nsh/base";
import path from "path";
import type { DocumentKind } from "../../lib/files";
import type { VaultNode } from "../../lib/vaultFs";
import {
  deleteVaultFile,
  expandedFolders,
  openCommandPalette,
  openFileFromDisk,
  recentFiles,
  refreshVault,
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
  vaultRoot,
  workspaceReady,
} from "../../store";
import {
  animateLayoutChange,
  Button,
  ContextMenu,
  EmptyState,
  Icon,
  IconButton,
  Input,
  MenuItem,
  MenuSeparator,
  Spinner,
  Tree,
  type IconName,
} from "../../ui";
import { motionClass } from "../../ui/motion";

function iconForKind(kind?: DocumentKind): IconName {
  if (kind === "csv") return "table";
  if (kind === "mdx") return "fileCode";
  return "fileText";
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

  const vaultName = () => {
    const root = vaultRoot();
    return root ? path.basename(root) || root : "Open folder";
  };

  const toggleFilter = () => {
    animateLayoutChange();
    if (filterOpen()) {
      setVaultFilter("");
      filterOpen.set(false);
    } else {
      filterOpen.set(true);
    }
  };

  return (
    <View class="flex-1 min-h-0 bg-sidebar pt-1">
      {/* Quiet Vault Header */}
      <View class="flex-row items-center justify-between gap-1 px-2.5 pb-1.5">
        <Button
          variant="ghost"
          size="xs"
          icon="folderOpen"
          accessibilityLabel={`Switch vault folder (${vaultName()})`}
          tooltip={`Switch folder (${keymap.label("mod+shift+o")})`}
          testID="sidebar-open-folder"
          onPress={() => setOpenFolderDialogOpen(true)}
          class="flex-1 min-w-0 justify-start px-2"
        >
          <Text class="truncate text-xs font-medium text-sidebar-foreground">
            {vaultName()}
          </Text>
        </Button>

        <View class="flex-row items-center gap-0.5 shrink-0">
          <IconButton
            icon="filter"
            size="xs"
            selected={filterOpen() || vaultFilter().length > 0}
            accessibilityLabel="Filter vault files"
            tooltip="Filter files"
            testID="sidebar-filter-toggle"
            onPress={toggleFilter}
          />
          <IconButton
            icon="command"
            size="xs"
            accessibilityLabel="Open command palette"
            tooltip={`Command palette (${keymap.label("mod+p")})`}
            testID="sidebar-command-btn"
            onPress={() => openCommandPalette("all")}
          />
          <IconButton
            icon="filePlus"
            size="xs"
            accessibilityLabel="New file"
            tooltip={`New file (${keymap.label("mod+n")})`}
            testID="sidebar-new-file"
            onPress={() => setNewFileDialogOpen(true)}
          />
          <IconButton
            icon="refresh"
            size="xs"
            accessibilityLabel="Refresh vault"
            tooltip="Refresh folder"
            onPress={() => void refreshVault()}
          />
        </View>
      </View>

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

      <If when={workspaceReady() && !vaultLoading() && !vaultError()}>
        <Tree
          items={treeItems()}
          expanded={expandedFolders()}
          selected={selectedTreeId()}
          accessibilityLabel="Vault files"
          onExpandedChange={setExpandedFolders}
          onSelectedChange={(id) => {
            setSelectedTreeId(id);
            const node = nodeLookup().get(id);
            if (node && !node.isDirectory) {
              void openFileFromDisk(node.path);
            }
          }}
          onAction={(id) => {
            const node = nodeLookup().get(id);
            if (node && !node.isDirectory) {
              void openFileFromDisk(node.path);
            }
          }}
          renderItem={(entry) => {
            const node = () => nodeLookup().get(entry.id);
            const indentPx = entry.depth * 14;
            return (
              <ContextMenu
                disabled={entry.folder}
                trigger={
                  <View
                    style={{ paddingLeft: indentPx }}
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
                }
              >
                <MenuItem
                  label="Open"
                  icon="fileText"
                  onSelect={() => {
                    const n = node();
                    if (n) void openFileFromDisk(n.path);
                  }}
                />
                <MenuItem
                  label="Rename…"
                  icon="edit"
                  onSelect={() => {
                    const n = node();
                    if (n) setRenameTargetPath(n.path);
                  }}
                />
                <MenuSeparator />
                <MenuItem
                  label="Delete…"
                  icon="trash"
                  destructive
                  onSelect={() => {
                    const n = node();
                    if (n) void deleteVaultFile(n.path);
                  }}
                />
              </ContextMenu>
            );
          }}
          empty={
            <EmptyState
              icon="folder"
              title="No matching files"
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
}
