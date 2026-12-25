import { keymap, untracked, View, type JSX } from "nsh";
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
import type { OpenSheet } from "./openSheet";
import { autoSum, changeDecimals, mergeCells, NUMBER_FORMATS, sortTable } from "./sheetCommands";
import { rangeName } from "./sheetGeometry";

const FILL_COLORS: ColorSwatch[] = [
  { value: "#fff2cc", label: "Light yellow" },
  { value: "#fce4d6", label: "Light orange" },
  { value: "#ffd9d9", label: "Light red" },
  { value: "#e2efda", label: "Light green" },
  { value: "#ddebf7", label: "Light blue" },
  { value: "#e4dfec", label: "Light purple" },
  { value: "#ededed", label: "Light gray" },
  { value: "#ffff00", label: "Yellow" },
  { value: "#00b050", label: "Green" },
  { value: "#1f4e79", label: "Dark blue" },
];

const BORDERS = [
  { path: "border.all", value: "thin #000000", label: "All borders" },
  { path: "border.outer", value: "thin #000000", label: "Outside border" },
  { path: "border.outer", value: "medium #000000", label: "Thick outside border" },
  { path: "border.top", value: "thin #000000", label: "Top border" },
  { path: "border.bottom", value: "thin #000000", label: "Bottom border" },
  { path: "border.left", value: "thin #000000", label: "Left border" },
  { path: "border.right", value: "thin #000000", label: "Right border" },
];

const SUMS = [
  { name: "SUM", label: "Sum" },
  { name: "AVERAGE", label: "Average" },
  { name: "COUNT", label: "Count numbers" },
  { name: "MIN", label: "Smallest" },
  { name: "MAX", label: "Largest" },
];

const ALIGNMENTS = [
  { value: "left", icon: "alignLeft", label: "Align left" },
  { value: "center", icon: "alignCenter", label: "Center" },
  { value: "right", icon: "alignRight", label: "Align right" },
] as const;
const HEIGHTS = [
  { value: "top", label: "Top" },
  { value: "center", label: "Middle" },
  { value: "bottom", label: "Bottom" },
];

/** What the selected cells are formatted with, and what is put into the sheet. */
export function SheetToolbar(props: {
  open: OpenSheet;
  onFocusCells: () => void;
  onInsertChart: () => void;
  onInsertLink: () => void;
  isFinding: boolean;
  onFind: (open: boolean) => void;
  trailing?: JSX.Element;
}) {
  const open = untracked(() => props.open);
  const { book } = open;
  const cell = () => open.activeCell();
  const run = (work: () => void) => {
    work();
    props.onFocusCells();
  };
  const style = (path: string, value: string) => run(() => void open.act((_, sheet, range) => book.setStyle(sheet, range, path, value)));
  const toggle = (path: string) => run(() => void open.act((_, sheet, range) => book.toggleStyle(sheet, range, path)));
  const canUndo = () => (void open.version(), book.canUndo);
  const canRedo = () => (void open.version(), book.canRedo);
  const isMerged = () => cell().merged != null;

  const format = () => NUMBER_FORMATS.find(({ code }) => code.toLowerCase() === cell().numberFormat.toLowerCase());
  /** A format of the file that is none of ours keeps its own name. */
  const formats = () => (format() ? NUMBER_FORMATS : [{ value: "own", label: "Custom", code: "" }, ...NUMBER_FORMATS]);

  const frozen = () => open.sheet().frozenRows > 0 || open.sheet().frozenCols > 0;
  const freeze = (rows: number, cols: number) => run(() => void open.act((_, sheet) => book.freeze(sheet, rows, cols)));

  return (
    <Toolbar accessibilityLabel="Formatting" class="flex-wrap gap-y-1 px-3 py-1.5">
      <ToolbarGroup accessibilityLabel="History">
        <IconButton icon="undo" accessibilityLabel="Undo" tooltip={`Undo (${keymap.label("mod+z")})`} disabled={!canUndo()} onPress={() => run(() => open.undo())} />
        <IconButton icon="redo" accessibilityLabel="Redo" tooltip={`Redo (${keymap.label("mod+y")})`} disabled={!canRedo()} onPress={() => run(() => open.redo())} />
      </ToolbarGroup>
      <ToolbarSeparator />

      <ToolbarGroup accessibilityLabel="Font" class="gap-1">
        <Select
          class="w-32"
          accessibilityLabel="Font"
          items={[...new Set([cell().fontName, ...OFFICE_FONTS])].sort().map((name) => ({ value: name, label: name }))}
          value={cell().fontName}
          onChange={(name) => name && style("font.name", name)}
        />
        <Select
          class="w-16"
          accessibilityLabel="Font size"
          items={[...new Set([cell().fontSize, ...FONT_SIZES])].sort((a, b) => a - b).map((size) => ({ value: String(size), label: String(size) }))}
          value={String(cell().fontSize)}
          onChange={(size) => size && style("font.size", size)}
        />
      </ToolbarGroup>
      <ToolbarSeparator />

      <ToolbarGroup accessibilityLabel="Text">
        <Toggle pressed={cell().bold} onChange={() => toggle("font.b")} icon="bold" accessibilityLabel="Bold" tooltip={`Bold (${keymap.label("mod+b")})`} />
        <Toggle pressed={cell().italic} onChange={() => toggle("font.i")} icon="italic" accessibilityLabel="Italic" tooltip={`Italic (${keymap.label("mod+i")})`} />
        <Toggle pressed={cell().underline} onChange={() => toggle("font.u")} icon="underline" accessibilityLabel="Underline" tooltip={`Underline (${keymap.label("mod+u")})`} />
        <Toggle pressed={cell().strike} onChange={() => toggle("font.strike")} icon="strikethrough" accessibilityLabel="Strikethrough" tooltip="Strikethrough" />
        <ColorPicker
          icon="textColor"
          accessibilityLabel="Text color"
          value={cell().color ?? null}
          swatches={TEXT_COLORS}
          clearLabel="Automatic"
          onPick={(color) => style("font.color", color ?? "")}
        />
        <ColorPicker
          icon="fillColor"
          accessibilityLabel="Fill color"
          value={cell().background ?? null}
          swatches={FILL_COLORS}
          clearLabel="No fill"
          onPick={(color) => style("fill.color", color ?? "")}
        />
        <Menu trigger={<IconButton icon="borders" accessibilityLabel="Borders" tooltip="Borders" />}>
          <Each of={BORDERS} key={(one: (typeof BORDERS)[number]) => one.label}>
            {(one) => <MenuItem label={one().label} onSelect={() => style(one().path, one().value)} />}
          </Each>
          <MenuSeparator />
          <MenuItem label="No borders" onSelect={() => style("border.all", "none")} />
        </Menu>
      </ToolbarGroup>
      <ToolbarSeparator />

      <ToolbarGroup accessibilityLabel="Alignment">
        <Each of={ALIGNMENTS} key={(one: (typeof ALIGNMENTS)[number]) => one.value}>
          {(one) => (
            <Toggle
              pressed={cell().align === one().value}
              onChange={() => style("alignment.horizontal", one().value)}
              icon={one().icon}
              accessibilityLabel={one().label}
              tooltip={one().label}
            />
          )}
        </Each>
        <Menu trigger={<IconButton icon="lineSpacing" accessibilityLabel="Vertical alignment" tooltip="Vertical alignment" />}>
          <Each of={HEIGHTS} key={(one: (typeof HEIGHTS)[number]) => one.value}>
            {(one) => (
              <MenuItem label={one().label} checked={cell().vertical === one().value} onSelect={() => style("alignment.vertical", one().value)} />
            )}
          </Each>
        </Menu>
        <Toggle pressed={cell().wrap} onChange={() => toggle("alignment.wrapText")} icon="wrapText" accessibilityLabel="Wrap text" tooltip="Wrap text" />
        <Toggle
          pressed={isMerged()}
          onChange={() => run(() => mergeCells(open))}
          icon="mergeCells"
          accessibilityLabel="Merge cells"
          tooltip={isMerged() ? "Split merged cells" : "Merge and center"}
        />
      </ToolbarGroup>
      <ToolbarSeparator />

      <ToolbarGroup accessibilityLabel="Number" class="gap-1">
        <Select
          class="w-32"
          accessibilityLabel="Number format"
          items={formats().map(({ value, label }) => ({ value, label }))}
          value={format()?.value ?? "own"}
          onChange={(value) => value && value !== "own" && style("numFmt", value)}
        />
        <IconButton icon="fewerDecimals" accessibilityLabel="Fewer decimals" tooltip="Fewer decimals" onPress={() => run(() => changeDecimals(open, -1))} />
        <IconButton icon="moreDecimals" accessibilityLabel="More decimals" tooltip="More decimals" onPress={() => run(() => changeDecimals(open, 1))} />
      </ToolbarGroup>
      <ToolbarSeparator />

      <Menu trigger={<Button variant="ghost" size="sm" icon="sum" label="Sum" accessibilityLabel="Sum and other totals" />}>
        <Each of={SUMS} key={(one: (typeof SUMS)[number]) => one.name}>
          {(one) => <MenuItem label={one().label} onSelect={() => run(() => autoSum(open, one().name))} />}
        </Each>
      </Menu>
      <Menu trigger={<Button variant="ghost" size="sm" icon="plus" label="Insert" accessibilityLabel="Insert" />}>
        <MenuItem label="Chart" icon="chartColumn" onSelect={props.onInsertChart} />
        <MenuItem label="Link…" icon="link" onSelect={props.onInsertLink} />
        <MenuSeparator />
        <MenuItem
          label="Row above"
          icon="rows"
          onSelect={() => run(() => void open.act((_, sheet, { rowStart, rowEnd }) => book.insertRows(sheet, rowStart, rowEnd - rowStart + 1)))}
        />
        <MenuItem
          label="Column left"
          icon="columns"
          onSelect={() => run(() => void open.act((_, sheet, { colStart, colEnd }) => book.insertColumns(sheet, colStart, colEnd - colStart + 1)))}
        />
      </Menu>
      <Menu trigger={<Button variant="ghost" size="sm" icon="table" label="Data" accessibilityLabel="Data and view" />}>
        <MenuItem label="Sort A to Z" icon="sortAscending" onSelect={() => run(() => sortTable(open, true))} />
        <MenuItem label="Sort Z to A" icon="sortDescending" onSelect={() => run(() => sortTable(open, false))} />
        <MenuSeparator />
        <MenuItem label="Freeze top row" icon="pin" onSelect={() => freeze(1, 0)} />
        <MenuItem label="Freeze first column" icon="pin" onSelect={() => freeze(0, 1)} />
        <MenuItem
          label={`Freeze up to ${rangeName({ ...open.selection().range, rowEnd: open.selection().range.rowStart, colEnd: open.selection().range.colStart })}`}
          icon="pin"
          disabled={open.selection().range.rowStart === 0 && open.selection().range.colStart === 0}
          onSelect={() => freeze(untracked(() => open.selection()).range.rowStart, untracked(() => open.selection()).range.colStart)}
        />
        <MenuItem label="Unfreeze" icon="pin" disabled={!frozen()} onSelect={() => freeze(0, 0)} />
        <MenuSeparator />
        <MenuItem
          label="Gridlines"
          icon="table"
          checked={open.sheet().showGrid}
          onSelect={() => run(() => void open.act((_, sheet) => book.setShowGrid(sheet, !untracked(open.sheet).showGrid)))}
        />
      </Menu>
      <View class="ml-auto flex-row items-center">
        <Toggle
          pressed={props.isFinding}
          onChange={props.onFind}
          icon="search"
          accessibilityLabel="Find in workbook"
          tooltip={`Find and replace (${keymap.label("mod+f")})`}
        />
        {props.trailing}
      </View>
    </Toolbar>
  );
}
