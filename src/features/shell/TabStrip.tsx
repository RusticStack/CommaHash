import { effect, Scroll, Text, View, type ViewRef } from "nsh";
import { Tab, Tabs } from "nsh/base";
import { isAvailable as desktopAvailable, Menu as DesktopMenu } from "nsh/desktop";
import { revealActionLabel } from "../../lib/vaultFs";
import {
  activeTabId,
  closeTab,
  closeTabs,
  copyFilePath,
  createNewDocument,
  openBeside,
  revealFile,
  saveTab,
  selectTab,
  setRenameTargetPath,
  tabDirty,
  tabIds,
  tabKind,
  tabPath,
  tabTitle,
} from "../../store";
import {
  Icon,
  IconButton,
  StatusDot,
} from "../../ui";
import { motionClass } from "../../ui/motion";
import { iconForKind } from "../vault/fileIcon";

/**
 * Integrated title-bar tabs (modern VS Code / Arc style).
 * Subscribes only to tab IDs and per-tab title/kind/dirty signals — zero work on keystrokes.
 */
export function TitleBarTabs() {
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
                let tab: ViewRef | undefined;
                // The strip has no scroll bar: the tab chosen from the files or with a key comes into sight by itself.
                effect(() => {
                  if (isSelected()) tab?.reveal({ vertical: "nearest", horizontal: "nearest" });
                });
                return (
                  <Tab
                    ref={(ref) => (tab = ref)}
                    selected={isSelected()}
                    onPress={() => selectTab(id())}
                    onContextMenu={(e) => {
                      if (!desktopAvailable) return;
                      const currentId = id();
                      const filePath = tabPath(currentId);
                      void DesktopMenu.popup(
                        [
                          {
                            label: "Save",
                            disabled: !dirty(),
                            onSelect: () => void saveTab(currentId),
                          },
                          {
                            label: "Rename…",
                            disabled: !filePath,
                            onSelect: () => setRenameTargetPath(filePath),
                          },
                          { type: "separator" },
                          {
                            label: revealActionLabel(),
                            disabled: !filePath,
                            onSelect: () => {
                              if (filePath) void revealFile(filePath);
                            },
                          },
                          {
                            label: "Copy path",
                            disabled: !filePath,
                            onSelect: () => {
                              if (filePath) void copyFilePath(filePath);
                            },
                          },
                          { type: "separator" },
                          {
                            label: "Open to the side",
                            disabled: tabIds().length <= 1,
                            onSelect: () => openBeside(currentId),
                          },
                          { type: "separator" },
                          { label: "Close", onSelect: () => void closeTab(currentId) },
                          {
                            label: "Close other tabs",
                            disabled: tabIds().length <= 1,
                            onSelect: () => void closeTabs(tabIds().filter((other) => other !== currentId)),
                          },
                          { label: "Close all tabs", onSelect: () => void closeTabs(tabIds()) },
                        ],
                        e.pagePosition,
                      );
                    }}
                    onMouseUp={(e) => {
                      if (e.button === "middle") void closeTab(id());
                    }}
                    desktop={{ windowDrag: false }}
                    testID={`tab-${id()}`}
                    class={`group h-7 max-w-52 flex-row items-center gap-1.5 rounded-(--radius) pl-2.5 pr-1.5 hover:bg-muted/60 selected:bg-transparent focus-visible:outline-2 focus-visible:outline-ring focus-visible:outline-offset-1 ${motionClass.row}`}
                  >
                    <Icon
                      name={iconForKind(kind())}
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
                );
              }}
            </Each>
          </Tabs>

          <IconButton
            icon="plus"
            size="xs"
            accessibilityLabel="New note"
            tooltip="New untitled note"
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
            tooltip="New untitled note"
            testID="new-tab-btn"
            onPress={() => void createNewDocument()}
          />
        </View>
      </If>
    </View>
  );
}
