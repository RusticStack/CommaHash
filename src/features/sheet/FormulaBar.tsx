import type { NativeFormulaFunction } from "commahash-native";
import { effect, keymap, signal, Text, untracked, View, type InputRef, type ViewRef } from "nsh";
import { FormulaField, Icon, Input, showToast, SuggestionItem, TypingHint } from "../../ui";
import type { FormulaAssist } from "./formulaAssist";
import type { OpenSheet } from "./openSheet";
import { parseRange, rangeName } from "./sheetGeometry";

/** Where the user is in the sheet, and what is in that cell. Both can be typed into. */
export function FormulaBar(props: {
  open: OpenSheet;
  assist: FormulaAssist;
  onFocusCells: () => void;
  /** Takes the view under which suggestions show while the user types here. */
  viewRef: (view: ViewRef) => void;
}) {
  const open = untracked(() => props.open);
  const nameDraft = signal<string | null>(null);
  const hasFocus = signal(false);
  let input: InputRef | undefined;

  const goToName = () => {
    const name = untracked(nameDraft)?.trim();
    nameDraft.set(null);
    if (name) {
      const range = parseRange(name);
      if (range) open.select({ row: range.rowStart, col: range.colStart }, { row: range.rowEnd, col: range.colEnd });
      else {
        const known = open.book.names().find((one) => one.name.toLowerCase() === name.toLowerCase());
        const place = known && open.book.references(untracked(open.sheetId), 0, 0, `=${known.formula}`)[0];
        if (place) open.goTo(place);
        else showToast(`There is no cell or name “${name}”`, { tone: "warning" });
      }
    }
    props.onFocusCells();
  };

  const leave = (rows: number, cols: number) => {
    if (!open.commit()) return;
    open.next(rows, cols);
    props.onFocusCells();
  };
  effect(() => {
    if (!hasFocus()) return;
    return keymap.bind(
      {
        enter: () => leave(1, 0),
        "shift+enter": () => leave(-1, 0),
        tab: () => {
          if (!props.assist.complete()) leave(0, 1);
          else placeCaret();
        },
        "shift+tab": () => leave(0, -1),
        "alt+enter": () => input?.insertText("\n"),
        escape: () => {
          open.cancel();
          props.onFocusCells();
        },
      },
      { when: "always", forFocus: true, overFocused: true },
    );
  });
  effect(() => {
    // The arrows move the caret unless there are suggestions to go through.
    if (!hasFocus() || props.assist.suggestions().length === 0) return;
    return keymap.bind(
      { up: () => void props.assist.step(-1), down: () => void props.assist.step(1) },
      { when: "always", forFocus: true, overFocused: true, repeat: true },
    );
  });

  const placeCaret = () => {
    const caret = untracked(open.caret);
    input?.setSelection(caret, caret);
  };
  // Pointing at cells changes the text from outside of the field.
  effect(() => {
    const draft = open.draft();
    if (draft?.pointed && draft.place === "bar" && untracked(hasFocus)) placeCaret();
  });

  return (
    <View class="flex-row items-start gap-2 px-3 pb-2">
      <Input
        size="sm"
        variant="soft"
        value={nameDraft() ?? rangeName(open.selection().range)}
        onChange={nameDraft.set}
        onSubmit={goToName}
        onBlur={() => nameDraft.set(null)}
        accessibilityLabel="Selected cells"
        testID="sheet-name"
        autoCorrect={false}
        class="w-28"
      />
      <View class="h-7 justify-center" accessibilityElementsHidden>
        <Icon name="formula" size="sm" tone="muted-foreground" />
      </View>
      <View class="min-w-0 flex-1" ref={(view) => props.viewRef(view)}>
        <FormulaField
          ref={(ref) => (input = ref)}
          value={open.draft()?.text ?? open.activeCell().input}
          onChange={(text) => {
            if (!untracked(open.draft)) {
              // A change that is no typing: the field shows another cell.
              if (!untracked(hasFocus)) return;
              open.edit("bar");
            }
            open.type(text);
          }}
          onSelectionChange={({ start, end }) => {
            if (start === end && untracked(hasFocus)) open.caret.set(end);
          }}
          onFocus={() => {
            hasFocus.set(true);
            const draft = untracked(open.draft);
            if (draft) open.draft.set({ ...draft, place: "bar", isNew: false });
            else open.edit("bar");
          }}
          onBlur={() => hasFocus.set(false)}
          accessibilityLabel="Formula or value"
          testID="sheet-formula"
        />
      </View>
    </View>
  );
}

/** The functions a formula can go on with, or how to fill the one it is in. */
export function FormulaHints(props: { assist: FormulaAssist; anchor: ViewRef | null; onPicked: () => void }) {
  const parts = () => {
    const call = props.assist.call();
    if (!call) return null;
    const names = call.help.arguments.split(",").map((one) => one.trim()).filter(Boolean);
    // The last argument of many functions goes on: `number1, [number2], …`.
    const at = Math.min(call.argument, names.length - 1);
    return {
      before: `${call.help.name}(${names.slice(0, at).map((one) => `${one}, `).join("")}`,
      now: names[at] ?? "",
      after: `${names.slice(at + 1).map((one) => `, ${one}`).join("")})`,
      purpose: call.help.purpose,
    };
  };
  return (
    <If
      when={props.assist.suggestions().length > 0}
      else={
        <If when={parts()}>
          {(help) => (
            <TypingHint anchor={props.anchor} testID="formula-help">
              <View class="gap-0.5 px-1.5 py-1">
                <Text class="font-mono text-xs text-muted-foreground">
                  {help().before}
                  <Text class="font-semibold text-popover-foreground">{help().now}</Text>
                  {help().after}
                </Text>
                <If when={help().purpose}>{(purpose) => <Text class="text-xs text-muted-foreground">{purpose()}</Text>}</If>
              </View>
            </TypingHint>
          )}
        </If>
      }
    >
      <TypingHint anchor={props.anchor} testID="formula-suggestions">
        <Each of={props.assist.suggestions()} key={(one: NativeFormulaFunction) => one.name}>
          {(one, index) => (
            <SuggestionItem
              label={one().name}
              description={one().purpose || one().arguments}
              selected={index() === props.assist.chosen()}
              onPress={() => {
                props.assist.complete(one().name);
                props.onPicked();
              }}
            />
          )}
        </Each>
      </TypingHint>
    </If>
  );
}
