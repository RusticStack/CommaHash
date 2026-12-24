import { computed, keymap, Text, View } from "nsh";
import { documentKindLabel } from "../../lib/files";
import { isOfficeKind } from "../../lib/office";
import {
  activeTabId,
  autosaveEnabled,
  isSaving,
  openCommandPalette,
  saveActiveTab,
  setAutosaveEnabled,
  tabCsvSheet,
  tabDirty,
  tabDocStats,
  tabKind,
  tabPath,
} from "../../store";
import { Button, StatusDot } from "../../ui";
import { openDownloadPage, restartToUpdate, updateState } from "../../updates";

/**
 * Minimal, whisper-quiet bottom status strip integrated into the outer recessed shell.
 * Reads shared cached CSV row/col counts and debounced Markdown stats (zero double-parse).
 */
export function StatusBar() {
  const summary = computed(() => {
    const id = activeTabId();
    if (!id) return "Ready";
    const kind = tabKind(id);
    const label = documentKindLabel(kind);
    if (kind === "csv") {
      const sheet = tabCsvSheet(id);
      return `${label} · ${sheet.rowCount.toLocaleString()} rows · ${sheet.colCount} cols`;
    }
    // The document's own line, over this one, has its pages and words.
    if (isOfficeKind(kind)) return kind === "xlsx" ? "Excel workbook" : `${label} document`;
    const stats = tabDocStats(id);
    return `${label} · ${stats.words.toLocaleString()} words · ${stats.readingMinutes} min read`;
  });

  /** The document has edits, or no file yet. */
  const unsaved = () => {
    const id = activeTabId();
    return id ? tabDirty(id) || tabPath(id) === null : false;
  };

  const stateLabel = () => {
    if (!activeTabId()) return null;
    if (isSaving()) return "Saving…";
    if (unsaved()) return "Unsaved";
    return "Saved";
  };

  return (
    <View class="h-7 flex-row items-center justify-between bg-sidebar px-3.5">
      <Text class="truncate text-xs tabular-nums text-muted-foreground/85">
        {summary()}
      </Text>

      <View class="flex-row items-center gap-2">
        <If when={updateState().step === "ready"}>
          <Button
            variant="ghost"
            size="xs"
            icon="download"
            label="Restart to update"
            testID="status-update"
            onPress={() => void restartToUpdate()}
          />
        </If>
        <If when={updateState().step === "manual"}>
          <Button
            variant="ghost"
            size="xs"
            icon="download"
            label="Update available"
            testID="status-update"
            onPress={openDownloadPage}
          />
        </If>
        <If when={stateLabel()}>
          {(lbl) => (
            <View class="flex-row items-center gap-1.5">
              <If when={unsaved()}>
                <StatusDot tone="dirty" />
              </If>
              <Button
                variant="ghost"
                size="xs"
                accessibilityLabel={lbl()}
                onPress={() => {
                  if (unsaved()) void saveActiveTab();
                }}
                class="px-1.5"
              >
                <Text class={`text-xs ${unsaved() ? "font-medium text-foreground" : "text-muted-foreground/80"}`}>
                  {lbl()}
                </Text>
              </Button>
            </View>
          )}
        </If>

        <Button
          variant="ghost"
          size="xs"
          accessibilityLabel={autosaveEnabled() ? "Disable autosave" : "Enable autosave"}
          onPress={() => setAutosaveEnabled(!autosaveEnabled())}
          class="px-1.5"
        >
          <Text class="text-xs text-muted-foreground/75">
            {autosaveEnabled() ? "Autosave" : "Autosave off"}
          </Text>
        </Button>

        <Button
          variant="ghost"
          size="xs"
          accessibilityLabel="Open command palette"
          onPress={() => openCommandPalette("all")}
          class="px-1.5"
        >
          <Text class="font-mono text-xs text-muted-foreground/70">
            {keymap.label("mod+shift+p")}
          </Text>
        </Button>
      </View>
    </View>
  );
}
