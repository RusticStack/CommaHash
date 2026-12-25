import type { NativeWordStyle } from "commahash-native";
import { computed, keymap, View, type JSX } from "nsh";
import {
  addColumnAfter,
  addRowAfter,
  command,
  deleteColumn,
  deleteRow,
  deleteTable,
  insertContent,
  insertTable,
  liftListItem,
  mergeOrSplit,
  redo,
  setMark,
  sinkListItem,
  undo,
  unsetMark,
  type RichCommand,
  type RichEditorSession,
} from "nsh/base";
import {
  Button,
  ColorPicker,
  IconButton,
  Menu,
  MenuItem,
  MenuSeparator,
  Select,
  Toggle,
  Toolbar,
  ToolbarGroup,
  ToolbarSeparator,
  type ColorSwatch,
} from "../../ui";
import { FONT_SIZES, OFFICE_FONTS, TEXT_COLORS } from "../../lib/officeLook";
import { applyStyle, indentParagraphs, setParagraphs } from "./wordCommands";
import { screenSize, SCREEN_PER_PRINT, styleOf, type WordStyles } from "./wordLook";
import type { WordParagraphAttrs } from "./wordSchema";

/** Of the colors a highlight can have in Word, the ones text stays readable on. */
const HIGHLIGHTS: ColorSwatch[] = [
  { value: "#ffff00", label: "Yellow" },
  { value: "#00ff00", label: "Bright green" },
  { value: "#00ffff", label: "Turquoise" },
  { value: "#ff00ff", label: "Pink" },
  { value: "#c0c0c0", label: "Light gray" },
];
const LINE_SPACINGS = [
  { label: "Single", value: 1 },
  { label: "1.15", value: 1.15 },
  { label: "1.5", value: 1.5 },
  { label: "Double", value: 2 },
];
const ALIGNMENTS = [
  { value: "left", icon: "alignLeft", label: "Align left" },
  { value: "center", icon: "alignCenter", label: "Center" },
  { value: "right", icon: "alignRight", label: "Align right" },
  { value: "justify", icon: "alignJustify", label: "Justify" },
] as const;

const styleKey = (style: NativeWordStyle) => style.id || style.name;
/** Files call the built-in ones "heading 1"; Word shows "Heading 1". */
const styleLabel = ({ name }: NativeWordStyle) => name.charAt(0).toUpperCase() + name.slice(1);

/** What a document is formatted with: the styles of the file first, then what single words and paragraphs set. */
export function WordToolbar(props: {
  session: RichEditorSession;
  /** Moves on every change of the document or the selection. */
  revision: number;
  styles: WordStyles;
  /** The styles in the file's own order. */
  styleList: NativeWordStyle[];
  onFocusEditor: () => void;
  onPageSetup: () => void;
  onInsertPicture: () => void;
  onInsertLink: () => void;
  isFinding: boolean;
  onFind: (open: boolean) => void;
  trailing?: JSX.Element;
}) {
  const run = (made: RichCommand) => {
    props.session.run(made);
    props.onFocusEditor();
  };
  const read = <T,>(value: () => T): T => {
    void props.revision;
    return value();
  };
  const isActive = (name: string) => read(() => props.session.isActive(name));

  const paragraph = computed(() =>
    read(() => {
      const type = props.session.isActive("heading") ? "heading" : "paragraph";
      const attrs = (props.session.getAttributes(type) ?? {}) as WordParagraphAttrs & { level?: number };
      return { attrs, style: styleOf(props.styles, { type, attrs } as Parameters<typeof styleOf>[1]) };
    }),
  );
  const text = computed(() =>
    read(() => (props.session.getAttributes("textStyle") ?? {}) as Record<string, string | null | undefined>),
  );
  const highlight = () =>
    read(() => (props.session.isActive("highlight")
      ? (props.session.getAttributes("highlight") as { color?: string | null }).color ?? "#ffff00"
      : null));

  const styles = () => {
    const names = new Set<string>();
    return props.styleList
      .filter((style) => (style.kind === "paragraph" || style.kind === "default") && (style.quickStyle || style.kind === "default" || style.id === paragraph().style.id))
      .filter(({ name }) => !names.has(name) && names.add(name));
  };
  const font = () => text().fontFamily || paragraph().style.fontFamily;
  const size = () => {
    const own = screenSize(text().fontSize);
    return own ? Math.round((own / SCREEN_PER_PRINT) * 2) / 2 : paragraph().style.fontSizePt;
  };
  const align = () => paragraph().attrs.textAlign ?? paragraph().style.textAlign;
  const spacing = () => paragraph().attrs.lineHeight ?? paragraph().style.lineHeight;

  const indent = (direction: 1 | -1) => {
    if (props.session.isActive("listItem")) {
      run(direction > 0 ? sinkListItem("listItem") : liftListItem("listItem"));
      return;
    }
    indentParagraphs(props.session, props.styles, direction);
    props.onFocusEditor();
  };

  return (
    <Toolbar accessibilityLabel="Formatting" class="flex-wrap gap-y-1 px-3 py-1.5">
      <ToolbarGroup accessibilityLabel="History">
        <IconButton
          icon="undo"
          accessibilityLabel="Undo"
          tooltip={`Undo (${keymap.label("mod+z")})`}
          disabled={read(() => props.session.undoDepth) === 0}
          onPress={() => run(undo())}
        />
        <IconButton
          icon="redo"
          accessibilityLabel="Redo"
          tooltip={`Redo (${keymap.label("mod+y")})`}
          disabled={read(() => props.session.redoDepth) === 0}
          onPress={() => run(redo())}
        />
      </ToolbarGroup>
      <ToolbarSeparator />

      <ToolbarGroup accessibilityLabel="Style and font" class="gap-1">
        <Select
          class="w-32"
          accessibilityLabel="Paragraph style"
          items={styles().map((style) => ({ value: styleKey(style), label: styleLabel(style) }))}
          value={styleKey(paragraph().style)}
          onChange={(key) => {
            const style = props.styleList.find((one) => styleKey(one) === key);
            if (style) applyStyle(props.session, style);
            props.onFocusEditor();
          }}
        />
        <Select
          class="w-36"
          accessibilityLabel="Font"
          items={[...new Set([font(), ...OFFICE_FONTS])].sort().map((name) => ({ value: name, label: name }))}
          value={font()}
          onChange={(name) => name && run(command("setTextStyle", { fontFamily: name }))}
        />
        <Select
          class="w-16"
          accessibilityLabel="Font size"
          items={[...new Set([size(), ...FONT_SIZES])].sort((a, b) => a - b).map((points) => ({ value: String(points), label: String(points) }))}
          value={String(size())}
          onChange={(points) => points && run(command("setTextStyle", { fontSize: `${points}pt` }))}
        />
      </ToolbarGroup>
      <ToolbarSeparator />

      <ToolbarGroup accessibilityLabel="Text">
        <Toggle pressed={isActive("bold")} onChange={() => run(command("toggleBold"))} icon="bold" accessibilityLabel="Bold" tooltip={`Bold (${keymap.label("mod+b")})`} />
        <Toggle pressed={isActive("italic")} onChange={() => run(command("toggleItalic"))} icon="italic" accessibilityLabel="Italic" tooltip={`Italic (${keymap.label("mod+i")})`} />
        <Toggle pressed={isActive("underline")} onChange={() => run(command("toggleUnderline"))} icon="underline" accessibilityLabel="Underline" tooltip={`Underline (${keymap.label("mod+u")})`} />
        <Toggle pressed={isActive("strike")} onChange={() => run(command("toggleStrike"))} icon="strikethrough" accessibilityLabel="Strikethrough" tooltip="Strikethrough" />
        <ColorPicker
          icon="textColor"
          accessibilityLabel="Text color"
          value={text().color ?? null}
          swatches={TEXT_COLORS}
          clearLabel="Automatic"
          onPick={(color) => run(command("setTextStyle", { color }))}
        />
        <ColorPicker
          icon="highlighter"
          accessibilityLabel="Highlight"
          value={highlight()}
          swatches={HIGHLIGHTS}
          clearLabel="No highlight"
          onPick={(color) => run(color ? setMark("highlight", { color }) : unsetMark("highlight"))}
        />
      </ToolbarGroup>
      <ToolbarSeparator />

      <ToolbarGroup accessibilityLabel="Alignment">
        <Each of={ALIGNMENTS} key={(one: (typeof ALIGNMENTS)[number]) => one.value}>
          {(one) => (
            <Toggle
              pressed={align() === one().value}
              onChange={() => run(command("setTextAlign", one().value))}
              icon={one().icon}
              accessibilityLabel={one().label}
              tooltip={one().label}
            />
          )}
        </Each>
        <Menu trigger={<IconButton icon="lineSpacing" accessibilityLabel="Line spacing" tooltip="Line spacing" />}>
          <Each of={LINE_SPACINGS} key={(one: (typeof LINE_SPACINGS)[number]) => one.value}>
            {(one) => (
              <MenuItem
                label={one().label}
                checked={Math.abs(spacing() - one().value) < 0.01}
                onSelect={() => {
                  setParagraphs(props.session, () => ({ lineHeight: one().value }));
                  props.onFocusEditor();
                }}
              />
            )}
          </Each>
        </Menu>
      </ToolbarGroup>
      <ToolbarSeparator />

      <ToolbarGroup accessibilityLabel="Lists and indents">
        <Toggle pressed={isActive("bulletList")} onChange={() => run(command("toggleBulletList"))} icon="list" accessibilityLabel="Bulleted list" tooltip="Bulleted list" />
        <Toggle pressed={isActive("orderedList")} onChange={() => run(command("toggleOrderedList"))} icon="listOrdered" accessibilityLabel="Numbered list" tooltip="Numbered list" />
        <IconButton icon="outdent" accessibilityLabel="Decrease indent" tooltip="Decrease indent" onPress={() => indent(-1)} />
        <IconButton icon="indent" accessibilityLabel="Increase indent" tooltip="Increase indent" onPress={() => indent(1)} />
      </ToolbarGroup>
      <ToolbarSeparator />

      <Menu trigger={<Button variant="ghost" size="sm" icon="plus" label="Insert" accessibilityLabel="Insert" />}>
        <MenuItem label="Picture…" icon="image" onSelect={props.onInsertPicture} />
        <MenuItem label="Link…" icon="link" onSelect={props.onInsertLink} />
        <MenuItem label="Table" icon="table" onSelect={() => run(insertTable({ rows: 3, cols: 3, withHeaderRow: false }))} />
        <MenuItem label="Page break" icon="pageBreak" onSelect={() => run(insertContent({ type: "pageBreak" }))} />
        <MenuItem label="Horizontal line" icon="minus" onSelect={() => run(command("setHorizontalRule"))} />
      </Menu>
      <If when={isActive("table")}>
        <Menu trigger={<Button variant="ghost" size="sm" icon="table" label="Table" accessibilityLabel="Table" />}>
          <MenuItem label="Insert row below" icon="rows" onSelect={() => run(addRowAfter())} />
          <MenuItem label="Insert column right" icon="columns" onSelect={() => run(addColumnAfter())} />
          <MenuItem label="Merge or split cells" icon="table" onSelect={() => run(mergeOrSplit())} />
          <MenuSeparator />
          <MenuItem label="Delete row" icon="minus" onSelect={() => run(deleteRow())} />
          <MenuItem label="Delete column" icon="minus" onSelect={() => run(deleteColumn())} />
          <MenuItem label="Delete table" icon="trash" destructive onSelect={() => run(deleteTable())} />
        </Menu>
      </If>
      <View class="ml-auto flex-row items-center">
        <Toggle
          pressed={props.isFinding}
          onChange={props.onFind}
          icon="search"
          accessibilityLabel="Find in document"
          tooltip={`Find and replace (${keymap.label("mod+f")})`}
        />
        <Button variant="ghost" size="sm" icon="fileText" label="Page setup…" accessibilityLabel="Page setup" onPress={props.onPageSetup} />
        {props.trailing}
      </View>
    </Toolbar>
  );
}
