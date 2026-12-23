import fs from "fs/promises";
import { effect, resource, Scroll, signal, Text, View } from "nsh";
import path from "path";
import type { DocumentKind } from "../../lib/files";
import { listSubdirectories, pickNativeFolder, safeHomeDir } from "../../lib/vaultFs";
import {
  activeTabId,
  addWorkspaceFolder,
  createNewDocument,
  newFileDialogOpen,
  newFileFolder,
  openFolderDialogOpen,
  openVaultFolder,
  renameTargetPath,
  renameVaultFile,
  setNewFileDialogOpen,
  setOpenFolderDialogOpen,
  setRenameTargetPath,
  tabPath,
  vaultRoot,
  workspaceFolders,
} from "../../store";
import { Button, Dialog, Field, Icon, SegmentedTab, SegmentedTabs, Surface } from "../../ui";

/** Open Vault Folder dialog with native Windows folder picker + direct in-app directory browser. */
export function OpenFolderDialog() {
  const pathDraft = signal(vaultRoot() ?? safeHomeDir());
  const subdirs = signal<{ name: string; path: string }[]>([]);
  const error = signal<string | null>(null);
  const browsingNative = signal(false);
  // Comes with the source code, not with the installed app.
  const sampleVault = path.resolve("sample-vault");
  const hasSampleVault = resource(() => fs.exists(sampleVault));

  const loadSubdirs = async (dir: string) => {
    const entries = await listSubdirectories(dir);
    subdirs.set(entries);
  };

  effect(() => {
    if (openFolderDialogOpen()) {
      const start = vaultRoot() ?? safeHomeDir();
      pathDraft.set(start);
      error.set(null);
      void loadSubdirs(start);
    }
  });

  const handleBrowseNative = async () => {
    browsingNative.set(true);
    try {
      const picked = await pickNativeFolder(pathDraft());
      if (picked) {
        pathDraft.set(picked);
        error.set(null);
        await loadSubdirs(picked);
      }
    } finally {
      browsingNative.set(false);
    }
  };

  const handleOpen = async (beside = false) => {
    const target = pathDraft().trim();
    if (!target) {
      error.set("Enter a folder path to open.");
      return;
    }
    setOpenFolderDialogOpen(false);
    if (beside) await addWorkspaceFolder(target);
    else await openVaultFolder(target, { autoOpenFirst: true });
  };

  return (
    <Dialog
      open={openFolderDialogOpen()}
      onOpenChange={setOpenFolderDialogOpen}
      title="Open folder"
      description={
        workspaceFolders().length > 0
          ? "Open it in place of the current folders, or add it beside them."
          : "Its documents show in the sidebar."
      }
      width="md"
      testID="open-folder-dialog"
      footer={
        <>
          <Button variant="secondary" label="Cancel" onPress={() => setOpenFolderDialogOpen(false)} />
          <If when={workspaceFolders().length > 0}>
            <Button variant="secondary" label="Add to workspace" onPress={() => void handleOpen(true)} />
          </If>
          <Button variant="primary" label="Open folder" onPress={() => void handleOpen()} />
        </>
      }
    >
      <View class="gap-3">
        <View class="flex-row items-end gap-2">
          <Field
            label="Folder path"
            value={pathDraft()}
            onChange={(v) => {
              pathDraft.set(v);
              error.set(null);
            }}
            onSubmit={() => void handleOpen()}
            error={error()}
            mono
            class="flex-1"
            testID="folder-path-input"
          />
          <Button
            variant="outline"
            size="md"
            label={browsingNative() ? "Waiting…" : "Browse…"}
            icon="folderOpen"
            disabled={browsingNative()}
            onPress={() => void handleBrowseNative()}
          />
        </View>

        <View class="flex-row items-center gap-1.5">
          <Button
            variant="ghost"
            size="xs"
            label="Up"
            icon="chevronLeft"
            onPress={() => {
              const parent = path.dirname(pathDraft());
              if (parent && parent !== pathDraft()) {
                pathDraft.set(parent);
                void loadSubdirs(parent);
              }
            }}
          />
          <Button
            variant="ghost"
            size="xs"
            label="Home"
            icon="folder"
            onPress={() => {
              const home = safeHomeDir();
              pathDraft.set(home);
              void loadSubdirs(home);
            }}
          />
          <If when={hasSampleVault()}>
            <Button
              variant="ghost"
              size="xs"
              label="Sample vault"
              icon="bookOpen"
              onPress={() => {
                pathDraft.set(sampleVault);
                void loadSubdirs(sampleVault);
              }}
            />
          </If>
        </View>

        <Surface variant="card" class="h-44 overflow-hidden">
          <Scroll class="flex-1" contentClass="p-1.5 gap-0.5">
            <If
              when={subdirs().length > 0}
              else={
                <View class="p-4 items-center">
                  <Text class="text-xs text-muted-foreground">No subfolders inside this directory.</Text>
                </View>
              }
            >
              <Each of={subdirs()} key={(d) => d.path}>
                {(dir) => (
                  <Button
                    variant="ghost"
                    size="xs"
                    icon="folder"
                    label={dir().name}
                    class="w-full justify-start"
                    onPress={() => {
                      pathDraft.set(dir().path);
                      void loadSubdirs(dir().path);
                    }}
                  />
                )}
              </Each>
            </If>
          </Scroll>
        </Surface>
      </View>
    </Dialog>
  );
}

const NAME_EXAMPLE: Record<DocumentKind, string> = {
  markdown: "Release Notes.md",
  mdx: "Release Notes.mdx",
  csv: "Quarterly Budget.csv",
  docx: "Letter.docx",
  xlsx: "Quarterly Budget.xlsx",
};

/** Create New File dialog for Markdown, MDX, or CSV inside the current vault. */
export function NewFileDialog() {
  const nameDraft = signal("");
  const kind = signal<DocumentKind>("markdown");
  const tried = signal(false);

  effect(() => {
    if (newFileDialogOpen()) {
      nameDraft.set("");
      kind.set("markdown");
      tried.set(false);
    }
  });

  const error = () => (tried() && !nameDraft().trim() ? "Enter a file name." : null);
  const activePath = () => {
    const id = activeTabId();
    return id ? tabPath(id) : null;
  };

  const submit = async () => {
    tried.set(true);
    if (!nameDraft().trim()) return;
    const folder = newFileFolder();
    setNewFileDialogOpen(false);
    await createNewDocument(nameDraft().trim(), kind(), folder);
  };

  return (
    <Dialog
      open={newFileDialogOpen()}
      onOpenChange={setNewFileDialogOpen}
      title="New document"
      description={`In “${path.basename(newFileFolder() ?? vaultRoot(activePath()) ?? "") || "an unsaved tab"}”.`}
      width="sm"
      testID="new-file-dialog"
      footer={
        <>
          <Button variant="secondary" label="Cancel" onPress={() => setNewFileDialogOpen(false)} />
          <Button variant="primary" label="Create" onPress={() => void submit()} />
        </>
      }
    >
      <View class="gap-3">
        <View class="gap-1.5">
          <Text class="text-xs font-medium text-foreground">Format</Text>
          <SegmentedTabs accessibilityLabel="Document format">
            <SegmentedTab
              label="Markdown"
              icon="fileText"
              selected={kind() === "markdown"}
              onPress={() => kind.set("markdown")}
            />
            <SegmentedTab
              label="Word"
              icon="fileType"
              selected={kind() === "docx"}
              onPress={() => kind.set("docx")}
            />
            <SegmentedTab
              label="Excel"
              icon="fileSpreadsheet"
              selected={kind() === "xlsx"}
              onPress={() => kind.set("xlsx")}
            />
            <SegmentedTab
              label="CSV"
              icon="table"
              selected={kind() === "csv"}
              onPress={() => kind.set("csv")}
            />
            <SegmentedTab
              label="MDX"
              icon="fileCode"
              selected={kind() === "mdx"}
              onPress={() => kind.set("mdx")}
            />
          </SegmentedTabs>
        </View>
        <Field
          label="File name"
          value={nameDraft()}
          onChange={nameDraft.set}
          onSubmit={() => void submit()}
          placeholder={NAME_EXAMPLE[kind()]}
          error={error()}
          testID="new-file-name-input"
        />
      </View>
    </Dialog>
  );
}

/** Rename File dialog triggered from the vault context menu. */
export function RenameFileDialog() {
  const target = () => renameTargetPath();
  const initialTarget = target();
  const nameDraft = signal(initialTarget ? path.basename(initialTarget) : "");
  const tried = signal(false);

  effect(() => {
    const p = target();
    if (p) {
      nameDraft.set(path.basename(p));
      tried.set(false);
    }
  });

  const error = () => (tried() && !nameDraft().trim() ? "Enter a file name." : null);

  const submit = async () => {
    tried.set(true);
    const p = target();
    if (!p || !nameDraft().trim()) return;
    const ok = await renameVaultFile(p, nameDraft().trim());
    if (ok) setRenameTargetPath(null);
  };

  return (
    <Dialog
      open={Boolean(target())}
      onOpenChange={(open) => {
        if (!open) setRenameTargetPath(null);
      }}
      title="Rename document"
      width="sm"
      footer={
        <>
          <Button variant="secondary" label="Cancel" onPress={() => setRenameTargetPath(null)} />
          <Button variant="primary" label="Rename" onPress={() => void submit()} />
        </>
      }
    >
      <View class="gap-2">
        <View class="flex-row items-center gap-1.5">
          <Icon name="fileText" size="xs" tone="muted-foreground" />
          <Text class="text-xs text-muted-foreground truncate">
            {target() ? path.dirname(target()!) : ""}
          </Text>
        </View>
        <Field
          label="New name"
          value={nameDraft()}
          onChange={nameDraft.set}
          onSubmit={() => void submit()}
          error={error()}
        />
      </View>
    </Dialog>
  );
}
