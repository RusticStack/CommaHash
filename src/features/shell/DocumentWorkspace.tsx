import { computed, keymap, View } from "nsh";
import {
  activeTab,
  createNewDocument,
  isTabDirty,
  openCommandPalette,
  openExportDialog,
  openTabs,
  pickAndOpenFiles,
  saveActiveTab,
  setNewFileDialogOpen,
  setOpenFolderDialogOpen,
  setTabViewMode,
  type DocumentTab,
  type DocumentViewMode,
} from "../../store";
import {
  Button,
  EmptyState,
  IconButton,
  SegmentedTab,
  SegmentedTabs,
  StatusDot,
} from "../../ui";
import { MarkdownLiveEditor } from "../editor/MarkdownLiveEditor";
import { SourceEditor } from "../editor/SourceEditor";
import { A4Preview } from "../preview/A4Preview";
import { MarkdownReadingView } from "../preview/MarkdownDocumentView";
import { CsvTableView } from "../table/CsvTableView";

/**
 * Compact, reusable right-side mode switcher + dirty Save + Export trigger.
 * Embedded inside each document surface's single contextual bar (no repeated filename header).
 */
export function DocumentModeControls(props: { tab: DocumentTab; hideExport?: boolean }) {
  const dirty = () => isTabDirty(props.tab);

  return (
    <View class="flex-row items-center gap-1.5 shrink-0">
      <If when={dirty()}>
        <Button
          variant="secondary"
          size="xs"
          tooltip={`Save (${keymap.label("mod+s")})`}
          accessibilityLabel="Save document"
          testID="toolbar-save-btn"
          onPress={() => void saveActiveTab()}
          class="gap-1.5"
        >
          <StatusDot tone="dirty" />
        </Button>
      </If>

      <If when={props.tab.kind !== "csv"}>
        <SegmentedTabs accessibilityLabel="Document view mode">
          <SegmentedTab
            label="Live"
            selected={props.tab.viewMode === "live"}
            testID="mode-live"
            onPress={() => setTabViewMode(props.tab.id, "live")}
          />
          <SegmentedTab
            label="Reading"
            selected={props.tab.viewMode === "reading"}
            testID="mode-reading"
            onPress={() => setTabViewMode(props.tab.id, "reading")}
          />
          <SegmentedTab
            label="Source"
            selected={props.tab.viewMode === "source"}
            testID="mode-source"
            onPress={() => setTabViewMode(props.tab.id, "source")}
          />
          <SegmentedTab
            label="A4"
            selected={props.tab.viewMode === "a4"}
            testID="mode-a4"
            onPress={() => setTabViewMode(props.tab.id, "a4")}
          />
        </SegmentedTabs>
      </If>

      <If when={props.tab.kind === "csv"}>
        <SegmentedTabs accessibilityLabel="CSV view mode">
          <SegmentedTab
            label="Table"
            selected={props.tab.viewMode === "table"}
            testID="mode-table"
            onPress={() => setTabViewMode(props.tab.id, "table")}
          />
          <SegmentedTab
            label="Source"
            selected={props.tab.viewMode === "source"}
            testID="mode-source"
            onPress={() => setTabViewMode(props.tab.id, "source")}
          />
          <SegmentedTab
            label="A4"
            selected={props.tab.viewMode === "a4"}
            testID="mode-a4"
            onPress={() => setTabViewMode(props.tab.id, "a4")}
          />
        </SegmentedTabs>
      </If>

      <If when={!props.hideExport}>
        <IconButton
          icon="download"
          size="sm"
          accessibilityLabel="Export PDF or DOCX"
          tooltip={`Export PDF or DOCX (${keymap.label("mod+shift+e")})`}
          testID="doc-export-btn"
          onPress={() => openExportDialog("pdf")}
        />
      </If>
    </View>
  );
}

function MountedDocumentSurface(props: { tabId: string; mode: DocumentViewMode }) {
  const tab = computed(() => openTabs().find((t) => t.id === props.tabId) ?? null);
  return (
    <If when={tab()}>
      {(current) => {
        if (props.mode === "a4") return <A4Preview tab={current()} />;
        if (props.mode === "source") return <SourceEditor tab={current()} />;
        if (current().kind === "csv") return <CsvTableView tab={current()} />;
        if (props.mode === "reading") return <MarkdownReadingView tab={current()} />;
        return <MarkdownLiveEditor tab={current()} />;
      }}
    </If>
  );
}

/** Central floating document canvas hosting the active surface with zero redundant headers. */
export function DocumentWorkspace() {
  // Key strictly by tabId + viewMode so typing never remounts editors.
  const activeSurfaceKey = computed(() => {
    const t = activeTab();
    if (!t) return null;
    return `${t.id}\u0000${t.viewMode}`;
  });

  return (
    <View class="flex-1 min-w-0 min-h-0 bg-background">
      <If
        when={activeTab()}
        else={
          <View class="flex-1 items-center justify-center bg-background p-10">
            <EmptyState
              icon="commaHash"
              title="Welcome to CommaHash"
              description="Open a Markdown note, MDX document, or CSV sheet from the sidebar — or press Ctrl+P to jump anywhere."
              action={
                <>
                  <Button
                    variant="primary"
                    size="sm"
                    icon="filePlus"
                    label="New document"
                    onPress={() => setNewFileDialogOpen(true)}
                  />
                  <Button
                    variant="secondary"
                    size="sm"
                    icon="folderOpen"
                    label="Open folder"
                    onPress={() => setOpenFolderDialogOpen(true)}
                  />
                  <Button
                    variant="ghost"
                    size="sm"
                    icon="fileText"
                    label="Open file"
                    onPress={() => void pickAndOpenFiles()}
                  />
                  <Button
                    variant="ghost"
                    size="sm"
                    icon="command"
                    label={keymap.label("mod+p")}
                    onPress={() => openCommandPalette("all")}
                  />
                </>
              }
            />
            <View class="mt-3">
              <Button
                variant="ghost"
                size="xs"
                label="Quick untitled note"
                icon="edit"
                onPress={() => void createNewDocument()}
              />
            </View>
          </View>
        }
      >
        {() => (
          <View class="flex-1 min-h-0">
            {(() => {
              const key = activeSurfaceKey();
              if (!key) return null;
              const sep = key.indexOf("\u0000");
              const id = key.slice(0, sep);
              const mode = key.slice(sep + 1) as DocumentViewMode;
              return <MountedDocumentSurface tabId={id} mode={mode} />;
            })()}
          </View>
        )}
      </If>
    </View>
  );
}
