import { Scroll, Text, View } from "nsh";
import { Tab, Tabs } from "nsh/base";
import type { DocumentKind } from "../../lib/files";
import {
  activeTabId,
  closeTab,
  createNewDocument,
  isTabDirty,
  openTabs,
  saveTab,
  selectTab,
  type DocumentTab,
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
 * Lives directly inside `<TitleBar>` — there is no secondary tab bar below the chrome.
 */
export function TitleBarTabs() {
  const closeOthers = async (keepId: string) => {
    const others = openTabs().filter((t) => t.id !== keepId);
    for (const t of others) {
      await closeTab(t.id);
    }
  };

  return (
    <View class="flex-row flex-1 min-w-0 items-center gap-1" testID="titlebar-tabs">
      <If when={openTabs().length > 0}>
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
            <Each of={openTabs()} key={(t: DocumentTab) => t.id}>
              {(tab) => {
                const isSelected = () => activeTabId() === tab().id;
                const dirty = () => isTabDirty(tab());
                return (
                  <ContextMenu
                    trigger={
                      <Tab
                        selected={isSelected()}
                        onPress={() => selectTab(tab().id)}
                        desktop={{ windowDrag: false }}
                        testID={`tab-${tab().id}`}
                        class={`group h-7 max-w-52 flex-row items-center gap-1.5 rounded-(--radius) pl-2.5 pr-1.5 hover:bg-muted/60 selected:bg-transparent focus-visible:outline-2 focus-visible:outline-ring focus-visible:outline-offset-1 ${motionClass.row}`}
                      >
                        <Icon
                          name={tabIcon(tab().kind)}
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
                          {tab().title}
                        </Text>
                        <If when={dirty()}>
                          <StatusDot tone="dirty" />
                        </If>
                        <IconButton
                          icon="x"
                          size="xs"
                          accessibilityLabel={`Close ${tab().title}`}
                          onPress={() => void closeTab(tab().id)}
                          class={`size-5 ${isSelected() ? "opacity-75 hover:opacity-100" : "opacity-0 group-hover:opacity-75 hover:opacity-100"}`}
                        />
                      </Tab>
                    }
                  >
                    <MenuItem
                      label="Save"
                      icon="save"
                      disabled={!dirty()}
                      onSelect={() => void saveTab(tab().id)}
                    />
                    <MenuSeparator />
                    <MenuItem
                      label="Close"
                      icon="x"
                      onSelect={() => void closeTab(tab().id)}
                    />
                    <MenuItem
                      label="Close other tabs"
                      disabled={openTabs().length <= 1}
                      onSelect={() => void closeOthers(tab().id)}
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

      <If when={openTabs().length === 0}>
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
