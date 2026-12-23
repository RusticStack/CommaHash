import { computed, effect, keymap, signal, untracked, View } from "nsh";
import {
  activeTabId,
  createNewDocument,
  openCommandPalette,
  openExportDialog,
  pickAndOpenFiles,
  saveActiveTab,
  setNewFileDialogOpen,
  setOpenFolderDialogOpen,
  setTabViewMode,
  tabDirty,
  tabIds,
  tabKind,
  tabViewMode,
  workspaceReady,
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
 * Subscribes only to per-tab dirty/kind/viewMode signals (zero keystroke churn).
 */
export function DocumentModeControls(props: { tabId: string; hideExport?: boolean }) {
  const dirty = () => tabDirty(props.tabId);
  const kind = () => tabKind(props.tabId);
  const mode = () => tabViewMode(props.tabId);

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

      <If when={kind() !== "csv"}>
        <SegmentedTabs accessibilityLabel="Document view mode">
          <SegmentedTab
            label="Live"
            selected={mode() === "live"}
            testID="mode-live"
            onPress={() => setTabViewMode(props.tabId, "live")}
          />
          <SegmentedTab
            label="Reading"
            selected={mode() === "reading"}
            testID="mode-reading"
            onPress={() => setTabViewMode(props.tabId, "reading")}
          />
          <SegmentedTab
            label="Source"
            selected={mode() === "source"}
            testID="mode-source"
            onPress={() => setTabViewMode(props.tabId, "source")}
          />
          <SegmentedTab
            label="A4"
            selected={mode() === "a4"}
            testID="mode-a4"
            onPress={() => setTabViewMode(props.tabId, "a4")}
          />
        </SegmentedTabs>
      </If>

      <If when={kind() === "csv"}>
        <SegmentedTabs accessibilityLabel="CSV view mode">
          <SegmentedTab
            label="Table"
            selected={mode() === "table"}
            testID="mode-table"
            onPress={() => setTabViewMode(props.tabId, "table")}
          />
          <SegmentedTab
            label="Source"
            selected={mode() === "source"}
            testID="mode-source"
            onPress={() => setTabViewMode(props.tabId, "source")}
          />
          <SegmentedTab
            label="A4"
            selected={mode() === "a4"}
            testID="mode-a4"
            onPress={() => setTabViewMode(props.tabId, "a4")}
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
  const kind = tabKind(props.tabId);
  if (props.mode === "a4") return <A4Preview tabId={props.tabId} />;
  if (kind === "csv") return <CsvTableView tabId={props.tabId} />;
  if (props.mode === "reading") return <MarkdownReadingView tabId={props.tabId} />;
  return <MarkdownLiveEditor tabId={props.tabId} />;
}

/**
 * Central floating document canvas hosting the active surface.
 * A tab's `<SourceEditor>` is made when Source mode first shows it and stays (hidden via `display: "none"`)
 * until the tab closes: Ctrl+E is near-instant, and no tab can undo into another one's text.
 */
export function DocumentWorkspace() {
  const sourceTabs = signal<string[]>([]);

  const isSourceActive = computed(() => {
    const id = activeTabId();
    return Boolean(id && tabViewMode(id) === "source");
  });

  effect(() => {
    const open = tabIds();
    const showing = isSourceActive() ? activeTabId() : null;
    const mounted = untracked(sourceTabs);
    const next = mounted.filter((id) => open.includes(id));
    if (showing && !next.includes(showing)) next.push(showing);
    if (next.length !== mounted.length || next.some((id, i) => id !== mounted[i])) sourceTabs.set(next);
  });

  // Keep the active tab's last non-source surface mounted (hidden via display:"none") while peeking
  // at Source mode so Ctrl+E round-trips never destroy & re-parse RichEditor or DataTable!
  const preservedNonSourceKey = signal<string | null>(null);
  effect(() => {
    const id = activeTabId();
    if (!id) {
      preservedNonSourceKey.set(null);
      return;
    }
    const mode = tabViewMode(id);
    if (mode !== "source") {
      preservedNonSourceKey.set(`${id}\u0000${mode}`);
    } else {
      // If user switched tabs directly while in source mode, clear stale tab's surface
      const cur = preservedNonSourceKey();
      if (cur && !cur.startsWith(`${id}\u0000`)) {
        preservedNonSourceKey.set(null);
      }
    }
  });

  const nonSourceSurfaceKey = () => preservedNonSourceKey();

  return (
    <View class="flex-1 min-w-0 min-h-0 bg-background">
      <If
        when={activeTabId()}
        else={
          <If
            when={workspaceReady()}
            else={<View class="flex-1 bg-background" />}
          >
            <View class="flex-1 items-center justify-center bg-background p-10">
              <EmptyState
                icon="commaHash"
                title="Welcome to CommaHash"
                description={`Open a Markdown note, MDX document, or CSV sheet from the sidebar, or press ${keymap.label("mod+p")} to find one by name.`}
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
                      onPress={() => openCommandPalette("files")}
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
          </If>
        }
      >
        {() => (
          <View class="flex-1 min-h-0">
            {/* Active non-source surface (Live / Reading / Table / A4) */}
            <View
              style={{ display: isSourceActive() ? "none" : "flex" }}
              class="flex-1 min-h-0 flex-col"
            >
              {(() => {
                const key = nonSourceSurfaceKey();
                if (!key) return null;
                const sep = key.indexOf("\u0000");
                const id = key.slice(0, sep);
                const mode = key.slice(sep + 1) as DocumentViewMode;
                return <MountedDocumentSurface tabId={id} mode={mode} />;
              })()}
            </View>

            <Each of={sourceTabs()} key={(id: string) => id}>
              {(id) => {
                const showing = () => isSourceActive() && activeTabId() === id();
                return (
                  <View style={{ display: showing() ? "flex" : "none" }} class="flex-1 min-h-0 flex-col">
                    <SourceEditor tabId={id()} active={showing()} />
                  </View>
                );
              }}
            </Each>
          </View>
        )}
      </If>
    </View>
  );
}
