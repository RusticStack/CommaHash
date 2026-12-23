import type { NativeWorkbookSheet } from "commahash-native";
import { batch, Scroll, signal, untracked, View } from "nsh";
import { Menu as DesktopMenu } from "nsh/desktop";
import { confirmAction, IconButton, Input, SheetTab, UnderlineTabs } from "../../ui";
import type { OpenSheet } from "./openSheet";

const TAB_COLORS = [
  { label: "Red", value: "#C00000" },
  { label: "Orange", value: "#ED7D31" },
  { label: "Yellow", value: "#FFC000" },
  { label: "Green", value: "#00B050" },
  { label: "Blue", value: "#0070C0" },
  { label: "Purple", value: "#7030A0" },
];

/** The tabs of the sheets of a workbook. */
export function SheetTabs(props: { open: OpenSheet; onFocusCells: () => void }) {
  const open = untracked(() => props.open);
  const renaming = signal<{ id: number; name: string } | null>(null);
  const shown = () => open.sheets().filter((sheet) => !sheet.hidden);
  let lastPress = { id: -1, at: 0 };

  const press = (id: number) => {
    const at = Date.now();
    const isDouble = lastPress.id === id && at - lastPress.at < 400;
    lastPress = { id, at };
    if (isDouble) return rename(id);
    // A formula that is being typed can name cells of the other sheet.
    if (!untracked(() => open.canPoint()) && !open.commit()) return;
    open.showSheet(id);
    props.onFocusCells();
  };

  const rename = (id: number) => {
    if (!open.commit()) return;
    const sheet = untracked(open.sheets).find((one) => one.id === id);
    if (sheet) renaming.set({ id, name: sheet.name });
  };
  const finishRenaming = () => {
    const now = untracked(renaming);
    if (!now) return;
    renaming.set(null);
    const name = now.name.trim();
    if (name && name !== untracked(open.sheets).find((one) => one.id === now.id)?.name) {
      open.change((book) => book.renameSheet(now.id, name));
    }
    props.onFocusCells();
  };

  const add = () => {
    if (!open.commit()) return;
    batch(() => {
      const at = untracked(open.sheets).findIndex((one) => one.id === untracked(open.sheetId)) + 1;
      const id = open.change((book) => book.addSheet(null, at));
      if (id !== undefined) open.showSheet(id);
    });
    props.onFocusCells();
  };

  const remove = async (sheet: NativeWorkbookSheet) => {
    const isUsed = sheet.usedRows > 0;
    if (
      isUsed &&
      !(await confirmAction({
        title: `Delete “${sheet.name}”?`,
        description: "Its cells are deleted with it. Undo brings the sheet back.",
        confirmLabel: "Delete sheet",
        destructive: true,
      }))
    ) {
      return;
    }
    open.act((book) => book.deleteSheet(sheet.id));
    props.onFocusCells();
  };

  const menu = (sheet: NativeWorkbookSheet, place: { x: number; y: number }) => {
    const all = untracked(open.sheets);
    const visible = all.filter((one) => !one.hidden);
    const at = visible.findIndex((one) => one.id === sheet.id);
    const hidden = all.filter((one) => one.hidden);
    const moveTo = (neighbor: NativeWorkbookSheet) => () =>
      void open.act((book) => book.moveSheet(sheet.id, all.findIndex((one) => one.id === neighbor.id)));
    void DesktopMenu.popup(
      [
        { label: "Rename", onSelect: () => rename(sheet.id) },
        {
          label: "Duplicate",
          onSelect: () => {
            const id = open.act((book) => book.duplicateSheet(sheet.id));
            if (id !== undefined) open.showSheet(id);
          },
        },
        at > 0 && { label: "Move left", onSelect: moveTo(visible[at - 1]) },
        at < visible.length - 1 && { label: "Move right", onSelect: moveTo(visible[at + 1]) },
        {
          label: "Tab color",
          submenu: [
            ...TAB_COLORS.map(({ label, value }) => ({
              label,
              checked: sheet.color?.toUpperCase() === value,
              onSelect: () => void open.act((book) => book.setSheetColor(sheet.id, value)),
            })),
            { label: "No color", onSelect: () => void open.act((book) => book.setSheetColor(sheet.id, null)) },
          ],
        },
        { type: "separator" },
        visible.length > 1 && { label: "Hide", onSelect: () => void open.act((book) => book.setSheetHidden(sheet.id, true)) },
        hidden.length > 0 && {
          label: "Show hidden sheet",
          submenu: hidden.map((one) => ({
            label: one.name,
            onSelect: () => {
              open.act((book) => book.setSheetHidden(one.id, false));
              open.showSheet(one.id);
            },
          })),
        },
        visible.length > 1 && { label: "Delete", onSelect: () => void remove(sheet) },
      ],
      place,
    );
  };

  return (
    <View class="min-w-0 shrink flex-row items-center gap-1">
      <IconButton icon="plus" size="xs" accessibilityLabel="Add sheet" tooltip="Add sheet" onPress={add} />
      <Scroll horizontal scrollbar={false} class="min-w-0 shrink">
        <UnderlineTabs accessibilityLabel="Sheets">
          <Each of={shown()} key={(sheet: NativeWorkbookSheet) => sheet.id}>
            {(sheet) => (
              <If
                when={renaming()?.id === sheet().id}
                else={
                  <SheetTab
                    label={sheet().name}
                    selected={open.sheetId() === sheet().id}
                    color={sheet().color}
                    onPress={() => press(sheet().id)}
                    onMenu={(place) => menu(sheet(), place)}
                  />
                }
              >
                <Input
                  size="xs"
                  value={renaming()?.name ?? ""}
                  onChange={(name) => renaming.update((now) => now && { ...now, name })}
                  onSubmit={finishRenaming}
                  onBlur={finishRenaming}
                  accessibilityLabel="Sheet name"
                  testID="sheet-rename"
                  autoFocus
                  class="mx-1 w-32"
                />
              </If>
            )}
          </Each>
        </UnderlineTabs>
      </Scroll>
    </View>
  );
}
