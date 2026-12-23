import { reduceMotion, Text, View, type JSX } from "nsh";
import {
  Command as BaseCommand,
  DataTable as BaseDataTable,
  ResizablePanel as BaseResizablePanel,
  ResizablePanelGroup as BaseResizablePanelGroup,
  Tree as BaseTree,
  type CommandEntry,
  type CommandItem,
  type CommandRef,
  type DataTableColumn,
  type DataTableContextMenu,
  type DataTablePress,
  type DataTableRange,
  type DataTableRef,
  type DataTableSelection,
  type DataTableSort,
  type DataTableTarget,
  type TreeEntry,
  type TreeItem,
  type TreeRef,
} from "nsh/base";
import { Icon } from "./Icon";
import { motionClass } from "./motion";

/** Styled ResizablePanelGroup wrapping `nsh/base`'s ResizablePanelGroup (hover-only subtle handle, no harsh line). */
export function ResizablePanelGroup(props: {
  axis?: "horizontal" | "vertical";
  onResize?: (sizes: number[]) => void;
  class?: string;
  children: JSX.Element;
}) {
  return (
    <BaseResizablePanelGroup
      axis={props.axis ?? "horizontal"}
      handleAccessibilityLabel="Resize pane"
      handleClass="bg-transparent group-hover:bg-primary/25 group-active:bg-primary/45 transition-colors duration-150"
      handleThumbClass="h-8 w-[3px] rounded-(--radius-full) bg-muted-foreground/35 opacity-0 group-hover:opacity-100 group-active:opacity-100 transition-opacity duration-150"
      onResize={({ sizes }) => props.onResize?.(sizes)}
      class={props.class}
    >
      {props.children}
    </BaseResizablePanelGroup>
  );
}

/** Styled ResizablePanel wrapping `nsh/base`'s ResizablePanel. */
export function ResizablePanel(props: {
  size?: number;
  minSize?: number;
  maxSize?: number;
  fixed?: boolean;
  visible?: boolean;
  onResize?: (size: number) => void;
  class?: string;
  children: JSX.Element;
}) {
  return (
    <BaseResizablePanel
      size={props.size}
      minSize={props.minSize}
      maxSize={props.maxSize}
      fixed={props.fixed}
      visible={props.visible}
      onResize={({ size }) => props.onResize?.(size)}
      class={props.class}
    >
      {props.children}
    </BaseResizablePanel>
  );
}

/** Styled virtualized Tree wrapping `nsh/base`'s Tree. */
export function Tree(props: {
  ref?: TreeRef | ((ref: TreeRef) => void);
  items: TreeItem[];
  expanded?: string[];
  selected?: string | null;
  accessibilityLabel: string;
  renderItem: (entry: TreeEntry) => JSX.Element;
  empty?: JSX.Element;
  onExpandedChange?: (expanded: string[]) => void;
  onSelectedChange?: (selected: string) => void;
  onAction?: (id: string) => void;
  /** The pointer went down in the tree, and up again. */
  onTouchStart?: () => void;
  onTouchEnd?: () => void;
  onTouchCancel?: () => void;
  class?: string;
}) {
  return (
    <View
      onTouchStart={() => props.onTouchStart?.()}
      onTouchEnd={() => props.onTouchEnd?.()}
      onTouchCancel={() => props.onTouchCancel?.()}
      class={`flex-1 min-h-0 ${props.class ?? ""}`}
    >
      <BaseTree
        ref={props.ref}
        items={props.items}
        expanded={props.expanded}
        selected={props.selected}
        reveal={!reduceMotion()}
        accessibilityLabel={props.accessibilityLabel}
        listClass="px-2 py-1 gap-0.5"
        itemClass={`group min-h-8 flex-row items-center rounded-(--radius) px-2.5 py-1.5 text-xs text-sidebar-foreground hover:bg-sidebar-accent/65 active:bg-sidebar-accent selected:bg-sidebar-accent selected:text-sidebar-accent-foreground focus-visible:outline-2 focus-visible:outline-ring focus-visible:outline-offset-1 ${motionClass.row}`}
        renderItem={props.renderItem}
        empty={props.empty}
        onExpandedChange={({ expanded }) => props.onExpandedChange?.(expanded)}
        onSelectedChange={({ selected }) => props.onSelectedChange?.(selected)}
        onAction={({ id }) => props.onAction?.(id)}
        class="flex-1 min-h-0"
      />
    </View>
  );
}

/** Styled virtualized Command surface wrapping `nsh/base`'s Command. */
export function Command(props: {
  ref?: CommandRef | ((ref: CommandRef) => void);
  items: CommandItem[];
  query?: string;
  placeholder?: string;
  accessibilityLabel: string;
  empty?: JSX.Element;
  footer?: JSX.Element;
  renderItem?: (entry: CommandEntry) => JSX.Element;
  onQueryChange?: (query: string) => void;
  onSelect: (id: string) => void;
  onCancel?: () => void;
}) {
  return (
    <BaseCommand
      ref={props.ref}
      items={props.items}
      query={props.query}
      autoFocus
      placeholder={props.placeholder ?? "Type a command or file name…"}
      accessibilityLabel={props.accessibilityLabel}
      searchAccessibilityLabel={props.accessibilityLabel}
      searchBarClass="flex-row items-center gap-2.5 border-b border-border/55 px-4 py-3 bg-popover"
      searchClass="flex-1 text-sm text-popover-foreground placeholder:text-muted-foreground"
      searchPrefix={<Icon name="search" size="md" tone="muted-foreground" />}
      listClass="max-h-96 p-2"
      groupClass="px-2.5 pt-2.5 pb-1 text-xs font-medium text-muted-foreground"
      separatorClass="my-1.5 h-px bg-border/50"
      itemClass={`group flex-row items-center justify-between gap-2 rounded-(--radius) px-3 py-2 text-sm text-popover-foreground focus:bg-accent/80 focus:text-accent-foreground hover:bg-muted/70 active:bg-secondary disabled:opacity-40 ${motionClass.row}`}
      renderItem={props.renderItem}
      empty={props.empty}
      footer={props.footer}
      onQueryChange={({ query }) => props.onQueryChange?.(query)}
      onSelect={({ id }) => props.onSelect(id)}
      onCancel={props.onCancel}
    />
  );
}

export type TableDensity = "compact" | "comfortable";

/** Styled virtualized DataTable wrapping `nsh/base`'s DataTable with modern soft Linear/Arc styling. */
export function DataTable<T = Record<string, string | number | boolean> | string[]>(props: {
  ref?: DataTableRef | ((ref: DataTableRef) => void);
  columns: DataTableColumn[];
  data: T[];
  rowCount?: number | null;
  dataStart?: number;
  sort?: DataTableSort | null;
  selection?: DataTableSelection | null;
  rowHeader?: boolean;
  stripe?: boolean;
  density?: TableDensity;
  accessibilityLabel: string;
  empty?: JSX.Element;
  onSortChange?: (sort: DataTableSort | null) => void;
  onSelectionChange?: (selection: DataTableSelection | null) => void;
  onDoublePress?: (target: DataTableTarget) => void;
  onRowPress?: (event: DataTablePress) => void;
  onColumnResize?: (event: { key: string; width: number }) => void;
  onColumnMove?: (order: string[]) => void;
  onVisibleRowsChange?: (range: DataTableRange) => void;
  onContextMenu?: (event: DataTableContextMenu) => void;
  class?: string;
}) {
  const rowHeight = () => (props.density === "compact" ? 30 : 38);
  const headerHeight = () => (props.density === "compact" ? 34 : 38);

  return (
    <BaseDataTable
      ref={props.ref}
      columns={props.columns}
      data={props.data}
      rowCount={props.rowCount}
      dataStart={props.dataStart}
      sort={props.sort}
      selection={props.selection}
      rowHeight={rowHeight()}
      headerHeight={headerHeight()}
      fontSize={13}
      rowHeader={props.rowHeader ?? true}
      stripe={props.stripe ?? false}
      cellSelectable
      cellRangeSelectable
      rowSelectable
      columnSelectable
      resizableColumns
      movableColumns
      accessibilityLabel={props.accessibilityLabel}
      classes={{
        root: "flex-1 bg-transparent",
        header: "bg-card/85 border-b border-border/55",
        headerCell: "px-3.5 text-xs font-medium text-muted-foreground",
        headerCellSorted: "text-foreground",
        headerCellSelected: "bg-accent/50 text-accent-foreground",
        sortIndicator: "text-muted-foreground/70",
        sortAscending: "selected:text-primary",
        sortDescending: "selected:text-primary",
        resizeHandle: "bg-transparent hover:bg-primary/60",
        moveIndicator: "bg-primary",
        row: "border-b border-border/35 bg-background",
        rowOdd: "bg-card/30",
        rowHover: "bg-muted/45",
        rowSelected: "bg-accent/35",
        cell: "px-3.5 text-xs text-foreground",
        cellSelected: "bg-accent/65 text-foreground",
        cellColumnSelected: "bg-accent/25",
        rowHeader: "px-2.5 text-xs font-mono tabular-nums text-muted-foreground/65 bg-background",
        rowHeaderHighlighted: "bg-accent/45 text-accent-foreground",
        rowHeaderCorner: "bg-card/85 border-b border-border/55",
        selectionFill: "bg-primary/10",
        selectionOutline: "border-primary/80",
        empty: "p-10 items-center justify-center",
      }}
      empty={props.empty}
      onSortChange={({ sort }) => props.onSortChange?.(sort)}
      onSelectionChange={({ selection }) => props.onSelectionChange?.(selection)}
      onDoublePress={({ target }) => props.onDoublePress?.(target)}
      onRowPress={props.onRowPress}
      onColumnResize={props.onColumnResize}
      onColumnMove={({ order }) => props.onColumnMove?.(order)}
      onVisibleRowsChange={props.onVisibleRowsChange ? ({ range }) => props.onVisibleRowsChange?.(range) : undefined}
      onContextMenu={props.onContextMenu}
      class={`flex-1 min-h-0 ${props.class ?? ""}`}
    />
  );
}
