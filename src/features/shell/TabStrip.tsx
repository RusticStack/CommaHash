import { Scroll, Text, View } from "nsh";
import { Tab, Tabs } from "nsh/base";
import type { DocumentKind } from "../../lib/files";
import {
  activeTabId,
  closeTab,
  createNewDocument,
  saveTab,
  selectTab,
  tabDirty,
  tabIds,
  tabKind,
  tabTitle,
} from "../../store";
import {
  ContextMenu,
  Icon,
  IconButton,
  MenuItem,
  MenuSeparator,
  StatusDot,
  type IconName,
} from "../../ui";
import { motionClass } from "../../ui/motion";

function tabIcon(kind: DocumentKind): IconName {
  if (kind === "csv") return "table";
  if (kind === "mdx") return "fileCode";
  return "fileText";
}

/**
 * Integrated title-bar tabs (modern VS Code / Arc style).
 * Subscribes only to tab IDs and per-tab title/kind/dirty signals — zero work on keystrokes.
 */
export function TitleBarTabs() {
  const closeOthers = async (keepId: string) => {
    const others = tabIds().filter((id) => id !== keepId);
    for (const id of others) {
      await closeTab(id);
    }
  };

  return (
    <View class="flex-row flex-1 min-w-0 items-center gap-1" testID="titlebar-tabs">
      <If when={tabIds().length > 0}>
        <Scroll
          horizontal
          scrollbar={false}
          class="flex-1 min-w-0"
          contentClass="flex-row items-center gap-1 py-1"
        >
          <Tabs
            orientation="horizontal"
            accessibilityLabel="Open documents"
            indicatorClass="inset-y-0 rounded-(--radius) bg-background shadow-xs"
            class="flex-row items-center gap-1"
          >
            <Each of={tabIds()} key={(id: string) => id}>
              {(id) => {
                const isSelected = () => activeTabId() === id();
                const dirty = () => tabDirty(id());
                const title = () => tabTitle(id());
                const kind = () => tabKind(id());
                return (
                  <ContextMenu
                    trigger={
                      <Tab
                        selected={isSelected()}
                        onPress={() => selectTab(id())}
                        desktop={{ windowDrag: false }}
                        testID={`tab-${id()}`}
                        class={`group h-7 max-w-52 flex-row items-center gap-1.5 rounded-(--radius) pl-2.5 pr-1.5 hover:bg-muted/60 selected:bg-transparent focus-visible:outline-2 focus-visible:outline-ring focus-visible:outline-offset-1 ${motionClass.row}`}
                      >
                        <Icon
                          name={tabIcon(kind())}
                          size="xs"
                          tone={isSelected() ? "foreground" : "muted-foreground"}
                        />
                        <Text
                          class={`flex-1 truncate text-xs ${
                            isSelected()
                              ? "font-medium text-foreground"
                              : "text-muted-foreground group-hover:text-foreground"
                          }`}
                        >
                          {title()}
                        </Text>
                        <If when={dirty()}>
                          <StatusDot tone="dirty" />
                        </If>
                        <IconButton
                          icon="x"
                          size="xs"
                          accessibilityLabel={`Close ${title()}`}
                          onPress={() => void closeTab(id())}
                          class={`size-5 ${isSelected() ? "opacity-75 hover:opacity-100" : "opacity-0 group-hover:opacity-75 hover:opacity-100"}`}
                        />
                      </Tab>
                    }
                  >
                    <MenuItem
                      label="Save"
                      icon="save"
                      disabled={!dirty()}
                      onSelect={() => void saveTab(id())}
                    />
                    <MenuSeparator />
                    <MenuItem
                      label="Close"
                      icon="x"
                      onSelect={() => void closeTab(id())}
                    />
                    <MenuItem
                      label="Close other tabs"
                      disabled={tabIds().length <= 1}
                      onSelect={() => void closeOthers(id())}
                    />
                  </ContextMenu>
                );
              }}
            </Each>
          </Tabs>

          <IconButton
            icon="plus"
            size="xs"
            accessibilityLabel="New note"
            tooltip="New note (Ctrl+N)"
            testID="new-tab-btn"
            onPress={() => void createNewDocument()}
            class="ml-0.5 shrink-0"
          />
        </Scroll>
      </If>

      <If when={tabIds().length === 0}>
        <View class="flex-row items-center gap-2 pl-1">
          <Text class="text-xs font-medium text-muted-foreground">CommaHash</Text>
          <IconButton
            icon="plus"
            size="xs"
            accessibilityLabel="New note"
            tooltip="New note (Ctrl+N)"
            testID="new-tab-btn"
            onPress={() => void createNewDocument()}
          />
        </View>
      </If>
    </View>
  );
}
