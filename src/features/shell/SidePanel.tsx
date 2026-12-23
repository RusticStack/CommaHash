import { SearchNative, type NativeSearchFile } from "commahash-native";
import { computed, effect, Scroll, signal, Text, View } from "nsh";
import type { DocumentKind } from "../../lib/files";
import {
  activeTabId,
  openFileAt,
  revealInTab,
  sidePanel,
  tabKind,
  tabMarkdownDoc,
  tabPath,
  toggleSidePanel,
  vaultAllFiles,
  workspaceFolders,
} from "../../store";
import { Button, EmptyState, IconButton, SegmentedTab, SegmentedTabs } from "../../ui";

const isNote = (kind: DocumentKind) => kind === "markdown" || kind === "mdx";

/** The headings of the active note: a press goes to one. */
function Outline() {
  const headings = computed(() => {
    const id = activeTabId();
    return id && isNote(tabKind(id)) ? tabMarkdownDoc(id).headings() : [];
  });
  const top = () => Math.min(...headings().map((heading) => heading.level));

  return (
    <If
      when={headings().length > 0}
      else={<EmptyState icon="list" title="No headings" description="The headings of a note show here." />}
    >
      <Scroll class="flex-1 min-h-0" contentClass="px-2.5 pb-3 gap-0.5" accessibilityLabel="Outline">
        <Each of={headings()} key={(_, i) => i}>
          {(heading) => (
            <Button
              variant="ghost"
              size="xs"
              accessibilityLabel={`Go to ${heading().text}`}
              onPress={() => {
                const id = activeTabId();
                if (id) revealInTab(id, heading().line, heading().text);
              }}
              class="w-full justify-start px-2"
            >
              <Text
                style={{ paddingLeft: (heading().level - top()) * 12 }}
                class={`min-w-0 flex-1 truncate text-xs ${
                  heading().level === top() ? "font-medium text-sidebar-foreground" : "text-muted-foreground"
                }`}
              >
                {heading().text}
              </Text>
            </Button>
          )}
        </Each>
      </Scroll>
    </If>
  );
}

/** The notes that link to the active document. */
function Backlinks() {
  const links = signal<NativeSearchFile[]>([]);
  let latest = 0;

  effect(() => {
    const id = activeTabId();
    const target = id ? tabPath(id) : null;
    const folders = workspaceFolders();
    vaultAllFiles();
    const request = ++latest;
    if (!target || folders.length === 0) {
      links.set([]);
      return;
    }
    SearchNative.backlinks(folders, target).then(
      (found) => {
        if (request === latest) links.set(found);
      },
      () => {
        if (request === latest) links.set([]);
      },
    );
  });

  return (
    <If
      when={links().length > 0}
      else={
        <EmptyState icon="link" title="No links here" description="Notes in the open folders that link to this document show here." />
      }
    >
      <Scroll class="flex-1 min-h-0" contentClass="px-2.5 pb-3 gap-2" accessibilityLabel="Notes that link here">
        <Each of={links()} key={(note) => note.path}>
          {(note) => (
            <View class="gap-0.5">
              <Text class="truncate px-2 py-1 text-xs font-medium text-sidebar-foreground">{note().name}</Text>
              <Each of={note().lines} key={(line) => line.line}>
                {(line) => (
                  <Button
                    variant="ghost"
                    size="xs"
                    accessibilityLabel={`Go to line ${line().line} of ${note().name}`}
                    onPress={() => void openFileAt(note().path, line().line, line().matched)}
                    class="w-full justify-start px-2"
                  >
                    <Text class="min-w-0 flex-1 truncate text-xs text-muted-foreground">
                      {line().before.slice(-24)}
                      <Text class="text-sidebar-foreground">{line().matched}</Text>
                      {line().after}
                    </Text>
                  </Button>
                )}
              </Each>
            </View>
          )}
        </Each>
      </Scroll>
    </If>
  );
}

/** The panel at the right of the documents, about the active one. */
export function SidePanel() {
  return (
    <View class="flex-1 min-h-0 bg-sidebar pt-1" testID="side-panel">
      <View class="flex-row items-center justify-between gap-1 px-2.5 pb-2">
        <SegmentedTabs accessibilityLabel="About this document">
          <SegmentedTab
            label="Outline"
            selected={sidePanel() === "outline"}
            testID="panel-outline"
            onPress={() => sidePanel() !== "outline" && toggleSidePanel("outline")}
          />
          <SegmentedTab
            label="Links"
            selected={sidePanel() === "links"}
            testID="panel-links"
            onPress={() => sidePanel() !== "links" && toggleSidePanel("links")}
          />
        </SegmentedTabs>
        <IconButton
          icon="x"
          size="xs"
          accessibilityLabel="Close panel"
          onPress={() => {
            const shown = sidePanel();
            if (shown) toggleSidePanel(shown);
          }}
        />
      </View>
      <If when={sidePanel() === "links"} else={<Outline />}>
        <Backlinks />
      </If>
    </View>
  );
}
