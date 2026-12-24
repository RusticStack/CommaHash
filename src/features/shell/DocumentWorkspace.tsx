import { computed, effect, ErrorBoundary, keymap, signal, Text, untracked, View, type ViewStyle } from "nsh";
import { isOfficeKind } from "../../lib/office";
import {
  activeTabId,
  closeSplit,
  createNewDocument,
  focusPane,
  isSplit,
  openCommandPalette,
  openExportDialog,
  paneTabId,
  pickAndOpenFiles,
  saveActiveTab,
  setNewFileDialogOpen,
  setOpenFolderDialogOpen,
  setTabViewMode,
  tabContent,
  tabDirty,
  tabExternalRevision,
  tabIds,
  tabKind,
  tabOffice,
  tabTitle,
  tabViewMode,
  viewModesOf,
  workspaceReady,
  type DocumentViewMode,
} from "../../store";
import {
  Button,
  EmptyState,
  IconButton,
  motionClass,
  ResizablePanel,
  ResizablePanelGroup,
  SegmentedTab,
  SegmentedTabs,
  Select,
  StatusDot,
} from "../../ui";
import { MarkdownLiveEditor } from "../editor/MarkdownLiveEditor";
import { SourceEditor } from "../editor/SourceEditor";
import { A4Preview } from "../preview/A4Preview";
import { MarkdownReadingView } from "../preview/MarkdownDocumentView";
import { CsvTableView } from "../table/CsvTableView";
import { OpenSheet } from "../sheet/openSheet";
import { SheetEditor } from "../sheet/SheetEditor";
import { OpenWord } from "../word/openWord";
import { WordEditor } from "../word/WordEditor";

const MODE_LABEL: Record<DocumentViewMode, string> = {
  live: "Live",
  reading: "Reading",
  source: "Source",
  table: "Table",
  a4: "A4",
  page: "Page",
  sheet: "Sheet",
};

/** The size of the document area, and the width of the left of two documents. */
const areaSize = signal<{ width: number; height: number } | null>(null);
const leftPaneWidth = signal<number | null>(null);

/** Below this width a document's toolbar shows its views in a menu and its commands without their names. */
const COMPACT_BELOW = 600;

/** Whether the pane that shows the tab is too narrow for a toolbar with every name in it. */
export function isCompactPane(tabId: string): boolean {
  const total = areaSize()?.width;
  if (!total) return false;
  if (!isSplit()) return total < COMPACT_BELOW;
  const left = leftPaneWidth() ?? total / 2;
  return (paneTabId("right") === tabId ? total - left : left) < COMPACT_BELOW;
}

/**
 * Compact, reusable right-side mode switcher + dirty Save + Export trigger.
 * Subscribes only to per-tab dirty/kind/viewMode signals (zero keystroke churn).
 */
export function DocumentModeControls(props: { tabId: string; hideExport?: boolean }) {
  const modes = () => viewModesOf(tabKind(props.tabId));
  const mode = () => tabViewMode(props.tabId);

  return (
    <View class="flex-row items-center gap-1.5 shrink-0">
      <If when={tabDirty(props.tabId)}>
        <Button
          variant="secondary"
          size="xs"
          tooltip={`Save (${keymap.label("mod+s")})`}
          accessibilityLabel="Save document"
          testID="toolbar-save-btn"
          onPress={() => void saveActiveTab()}
          class="gap-1.5"
        >
          <StatusDot />
        </Button>
      </If>

      <If when={modes().length > 1}>
        <If
          when={isCompactPane(props.tabId)}
          else={
            <SegmentedTabs accessibilityLabel="Document view mode">
              <Each of={modes()}>
                {(item) => (
                  <SegmentedTab
                    label={MODE_LABEL[item()]}
                    selected={mode() === item()}
                    testID={`mode-${item()}`}
                    onPress={() => setTabViewMode(props.tabId, item())}
                  />
                )}
              </Each>
            </SegmentedTabs>
          }
        >
          <Select
            size="xs"
            accessibilityLabel="Document view mode"
            items={modes().map((item) => ({ value: item, label: MODE_LABEL[item] }))}
            value={mode()}
            onChange={(next) => next && setTabViewMode(props.tabId, next as DocumentViewMode)}
          />
        </If>
      </If>

      <If when={!props.hideExport}>
        <IconButton
          icon="download"
          size="sm"
          accessibilityLabel={isOfficeKind(tabKind(props.tabId)) ? "Export PDF" : "Export PDF or DOCX"}
          tooltip={`${isOfficeKind(tabKind(props.tabId)) ? "Export PDF" : "Export PDF or DOCX"} (${keymap.label("mod+shift+e")})`}
          testID="doc-export-btn"
          onPress={() => openExportDialog("pdf")}
        />
      </If>
    </View>
  );
}

/** A Word or Excel file. One that was read again from the disk is another document, with a view of its own. */
function OfficeSurface(props: { tabId: string }) {
  return (
    <Each of={[tabExternalRevision(props.tabId)]} key={(revision: number) => revision}>
      {() => {
        const open = untracked(() => tabOffice(props.tabId));
        const trailing = <DocumentModeControls tabId={props.tabId} />;
        if (open instanceof OpenWord) return <WordEditor tabId={props.tabId} open={open} trailing={trailing} />;
        if (open instanceof OpenSheet) return <SheetEditor tabId={props.tabId} open={open} trailing={trailing} />;
        return <View class="flex-1" />;
      }}
    </Each>
  );
}

function MountedDocumentSurface(props: { tabId: string; mode: DocumentViewMode }) {
  const kind = tabKind(props.tabId);
  if (isOfficeKind(kind)) return <OfficeSurface tabId={props.tabId} />;
  if (props.mode === "a4") return <A4Preview tabId={props.tabId} />;
  if (kind === "csv") return <CsvTableView tabId={props.tabId} />;
  if (props.mode === "reading") return <MarkdownReadingView tabId={props.tabId} />;
  return <MarkdownLiveEditor tabId={props.tabId} />;
}

/** Stands in for a view that failed: the other documents, and this one in its other views, stay usable. */
function FailedSurface(props: { tabId: string; mode: DocumentViewMode; error: unknown; retry: () => void }) {
  const hasSource = viewModesOf(tabKind(props.tabId)).includes("source");
  const failed = hasSource ? untracked(() => tabContent(props.tabId)) : "";
  // Once the text is another one, coming back to this view tries again.
  effect(() => {
    if (!hasSource || tabViewMode(props.tabId) !== props.mode || tabContent(props.tabId) === failed) return;
    const timer = setTimeout(props.retry, 0);
    return () => clearTimeout(timer);
  });

  return (
    <View class="flex-1 min-h-0 bg-background">
      <View class="h-10 flex-row items-center justify-end px-4">
        <DocumentModeControls tabId={props.tabId} />
      </View>
      <View class="flex-1 items-center justify-center">
        <EmptyState
          icon="alertTriangle"
          title={`${MODE_LABEL[props.mode]} cannot show this document`}
          description={hasSource ? "Its text is unchanged. You can read and edit it in Source." : "The file is unchanged."}
          action={
            <>
              <If when={hasSource}>
                <Button
                  variant="primary"
                  size="sm"
                  label="Open in Source"
                  onPress={() => setTabViewMode(props.tabId, "source")}
                />
              </If>
              <Button variant="secondary" size="sm" label="Try again" onPress={props.retry} />
            </>
          }
        />
        <Text class="max-w-lg px-8 text-center font-mono text-xs text-muted-foreground">{String(props.error)}</Text>
      </View>
    </View>
  );
}

type Side = "left" | "right";

/** Half the band between two documents, where the handle is that resizes them. */
const SPLIT_GAP = 3;
const PANE_HEADER_HEIGHT = 28;

/** The name of a pane's document, over it while there are two. */
function PaneHeader(props: { side: Side }) {
  const id = () => paneTabId(props.side);
  const active = () => id() === activeTabId();
  return (
    <View style={{ height: PANE_HEADER_HEIGHT }} class="flex-row items-center justify-between gap-2 bg-card/60 pl-4 pr-1.5">
      <Text
        class={`min-w-0 flex-1 truncate text-xs ${motionClass.row} ${
          active() ? "font-medium text-foreground" : "text-muted-foreground"
        }`}
      >
        {id() ? tabTitle(id()!) : ""}
      </Text>
      <IconButton
        icon="x"
        size="xs"
        accessibilityLabel={`Hide ${id() ? tabTitle(id()!) : "document"}`}
        tooltip="Show one document"
        onPress={() => {
          focusPane(props.side === "left" ? "right" : "left");
          closeSplit();
        }}
      />
    </View>
  );
}

const surfaceKey = (tabId: string, mode: DocumentViewMode) => `${tabId}\u0000${mode}`;

/**
 * Central floating document canvas: one document, or two side by side.
 * Every surface lies in one container and takes the place of its pane, so that a document that changes panes, or a
 * pane that becomes the active one, is not made again.
 * A tab's `<SourceEditor>` is made when Source mode first shows it and stays (hidden via `display: "none"`)
 * until the tab closes: Ctrl+E is near-instant, and no tab can undo into another one's text.
 */
export function DocumentWorkspace() {
  const shown = computed(() => [paneTabId("left"), paneTabId("right")].filter((id) => id !== null));

  const sourceTabs = signal<string[]>([]);
  effect(() => {
    const open = tabIds();
    const showing = shown().filter((id) => tabViewMode(id) === "source");
    const mounted = untracked(sourceTabs);
    const next = mounted.filter((id) => open.includes(id));
    next.push(...showing.filter((id) => !next.includes(id)));
    if (next.length !== mounted.length || next.some((id, i) => id !== mounted[i])) sourceTabs.set(next);
  });

  // A tab's last other surface stays mounted, hidden, while Source shows: Ctrl+E and back does not make it again.
  const surfaces = signal<string[]>([]);
  effect(() => {
    const before = untracked(surfaces);
    const next = shown().flatMap((id) => {
      const mode = tabViewMode(id);
      if (mode !== "source") return [surfaceKey(id, mode)];
      const kept = before.find((key) => key.startsWith(`${id}\u0000`));
      return kept ? [kept] : [];
    });
    if (next.length !== before.length || next.some((key, i) => key !== before[i])) surfaces.set(next);
  });

  /** Where a tab's surface goes. */
  const placeOf = (id: string): ViewStyle => {
    if (!isSplit()) return { left: 0, top: 0, right: 0, bottom: 0 };
    const left = leftPaneWidth() ?? (areaSize()?.width ?? 0) / 2;
    return paneTabId("right") === id
      ? { left: left + SPLIT_GAP, top: PANE_HEADER_HEIGHT, right: 0, bottom: 0 }
      : { left: 0, top: PANE_HEADER_HEIGHT, width: Math.max(0, left - SPLIT_GAP), bottom: 0 };
  };
  const sideOf = (id: string): Side => (paneTabId("right") === id ? "right" : "left");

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
                description={`Open a note, a Word document or a table from the sidebar, or press ${keymap.label("mod+p")} to find one by name.`}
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
          <View class="flex-1 min-h-0" onLayout={({ bounds }) => areaSize.set(bounds.size)}>
            <If when={isSplit()}>
              <ResizablePanelGroup
                handleLabel="Resize the two documents"
                class="absolute inset-0"
              >
                <ResizablePanel minSize={280}>
                  <View class="flex-1" onLayout={({ bounds }) => leftPaneWidth.set(bounds.size.width)}>
                    <PaneHeader side="left" />
                  </View>
                </ResizablePanel>
                <ResizablePanel minSize={280}>
                  <PaneHeader side="right" />
                </ResizablePanel>
              </ResizablePanelGroup>
            </If>

            {/* Live / Reading / Table / A4 */}
            <Each of={surfaces()} key={(key: string) => key}>
              {(key) => {
                const [id, mode] = key().split("\u0000");
                return (
                  <View
                    style={{ ...placeOf(id), display: tabViewMode(id) === "source" ? "none" : "flex" }}
                    class="absolute flex-col"
                    onTouchStartCapture={() => focusPane(sideOf(id))}
                    onFocusIn={() => focusPane(sideOf(id))}
                  >
                    <ErrorBoundary
                      fallback={(error, retry) => (
                        <FailedSurface tabId={id} mode={mode as DocumentViewMode} error={error} retry={retry} />
                      )}
                    >
                      <MountedDocumentSurface tabId={id} mode={mode as DocumentViewMode} />
                    </ErrorBoundary>
                  </View>
                );
              }}
            </Each>

            <Each of={sourceTabs()} key={(id: string) => id}>
              {(id) => {
                const showing = () => shown().includes(id()) && tabViewMode(id()) === "source";
                return (
                  <View
                    style={{ ...placeOf(id()), display: showing() ? "flex" : "none" }}
                    class="absolute flex-col"
                    onTouchStartCapture={() => focusPane(sideOf(id()))}
                    onFocusIn={() => showing() && focusPane(sideOf(id()))}
                  >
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
