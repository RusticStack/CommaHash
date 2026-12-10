import { computed, keymap, Text, View } from "nsh";
import { parseCsv } from "../../lib/csv";
import { documentKindLabel } from "../../lib/files";
import { computeDocumentStats } from "../../lib/obsidian";
import {
  activeTab,
  autosaveEnabled,
  isTabDirty,
  openCommandPalette,
  saveActiveTab,
  saveStatus,
  setAutosaveEnabled,
} from "../../store";
import { Button, StatusDot } from "../../ui";

/** Minimal, whisper-quiet bottom status strip integrated into the outer recessed shell. */
export function StatusBar() {
  const summary = computed(() => {
    const tab = activeTab();
    if (!tab) return "Ready";
    const kind = documentKindLabel(tab.kind);
    if (tab.kind === "csv") {
      const parsed = parseCsv(tab.content, undefined, tab.path);
      return `${kind} · ${parsed.rows.length.toLocaleString()} rows · ${parsed.headers.length} cols`;
    }
    const stats = computeDocumentStats(tab.content);
    return `${kind} · ${stats.words.toLocaleString()} words · ${stats.readingMinutes} min read`;
  });

  const dirty = () => {
    const tab = activeTab();
    return tab ? isTabDirty(tab) : false;
  };

  const stateLabel = () => {
    if (!activeTab()) return null;
    if (saveStatus() === "saving") return "Saving…";
    if (dirty()) return "Unsaved";
    return "Saved";
  };

  return (
    <View class="h-7 flex-row items-center justify-between bg-sidebar px-3.5">
      <Text class="truncate text-xs tabular-nums text-muted-foreground/85">
        {summary()}
      </Text>

      <View class="flex-row items-center gap-2">
        <If when={stateLabel()}>
          {(lbl) => (
            <View class="flex-row items-center gap-1.5">
              <If when={dirty()}>
                <StatusDot tone="dirty" />
              </If>
              <Button
                variant="ghost"
                size="xs"
                accessibilityLabel={lbl()}
                onPress={() => {
                  if (dirty()) void saveActiveTab();
                }}
                class="px-1.5"
              >
                <Text class={`text-xs ${dirty() ? "font-medium text-foreground" : "text-muted-foreground/80"}`}>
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
            {keymap.label("mod+p")}
          </Text>
        </Button>
      </View>
    </View>
  );
}
