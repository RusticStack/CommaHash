import { CsvNative } from "commahash-native";
import { cleanup, Clipboard, computed, keymap, signal, Text, View, type InputRef } from "nsh";
import type {
  DataTableColumn,
  DataTableRange,
  DataTableRef,
  DataTableSelection,
  DataTableSort,
} from "nsh/base";
import { isAvailable as desktopAvailable, Menu as DesktopMenu } from "nsh/desktop";
import {
  appendCsvTabColumn,
  activeTabId,
  appendCsvTabRow,
  deleteCsvTabRow,
  dialogOpen,
  redoTabEdit,
  registerTabFlush,
  tabCsvSheet,
  tabIds,
  tabRedoDepth,
  tabTitle,
  tabUndoDepth,
  tabViewMode,
  undoTabEdit,
  updateCsvTabCell,
  updateCsvTabCells,
  type CsvCellEdit,
} from "../../store";
import {
  animateLayoutChange,
  Badge,
  Button,
  DataTable,
  EmptyState,
  IconButton,
  Input,
  Menu,
  MenuItem,
  MenuSeparator,
  showToast,
  type TableDensity,
} from "../../ui";
import { DocumentModeControls } from "../shell/DocumentWorkspace";

const WINDOW_THRESHOLD = 160;
const WINDOW_OVERSCAN = 64;
const INITIAL_WINDOW_END = 96;

/**
 * High-performance virtualized CSV / TSV Data Table.
 * - Shares cached CsvDocument with StatusBar & A4Preview (zero double parsing).
 * - Mutates rows/cells directly in memory (zero full-file serialize/re-parse per edit).
 * - Bridges only a ~260-row sliding window of raw string[] arrays to DataTable for large CSVs.
 */
export function CsvTableView(props: { tabId: string }) {
  let tableRef: DataTableRef | undefined;
  let filterRef: InputRef | undefined;
  let cellRef: InputRef | undefined;

  const filterQuery = signal("");
  const sortState = signal<DataTableSort | null>(null);
  const selection = signal<DataTableSelection | null>(null);
  const columnWidths = signal<Record<string, number>>({});
  const columnOrder = signal<string[] | null>(null);
  /** What was typed for a cell and not applied yet. */
  const draft = signal<{ row: number; col: number; text: string } | null>(null);
  const addingCol = signal(false);
  const newColName = signal("");
  const density = signal<TableDensity>("comfortable");
  const visibleWindow = signal<{ start: number; end: number }>({ start: 0, end: INITIAL_WINDOW_END });

  const sheet = () => tabCsvSheet(props.tabId);
  const columnsMeta = computed(() => sheet().columns());

  const sortColIndex = computed<number>(() => {
    const s = sortState();
    if (!s) return -1;
    return columnsMeta().findIndex((c) => c.key === s.key);
  });

  // Native Rust filter & sort inside CsvSheet's contiguous UTF-8 arena (zero JS row arrays!)
  const matchedRowCount = computed<number>(() => {
    const sh = sheet();
    const s = sortState();
    const colIdx = sortColIndex();
    const asc = s ? s.direction === "ascending" : true;
    return sh.queryView(filterQuery(), colIdx, asc);
  });

  // Ordered column indices mapping display col -> source col index
  const orderedColIndices = computed<number[]>(() => {
    const baseCols = columnsMeta();
    const order = columnOrder();
    if (!order || order.length !== baseCols.length) {
      return baseCols.map((_, idx) => idx);
    }
    const map = new Map<string, number>();
    for (let i = 0; i < baseCols.length; i++) map.set(baseCols[i].key, i);
    const out: number[] = [];
    for (let i = 0; i < order.length; i++) {
      const idx = map.get(order[i]);
      if (idx !== undefined) out.push(idx);
    }
    return out.length === baseCols.length ? out : baseCols.map((_, idx) => idx);
  });

  const isDefaultColumnOrder = computed(() => {
    const indices = orderedColIndices();
    for (let i = 0; i < indices.length; i++) {
      if (indices[i] !== i) return false;
    }
    return true;
  });

  const tableColumns = computed<DataTableColumn[]>(() => {
    const baseCols = columnsMeta();
    const widths = columnWidths();
    const indices = orderedColIndices();
    const out = new Array<DataTableColumn>(indices.length);

    for (let i = 0; i < indices.length; i++) {
      const col = baseCols[indices[i]];
      out[i] = {
        key: col.key,
        title: col.title,
        width: widths[col.key] ?? col.suggestedWidth,
        minWidth: 76,
        maxWidth: 560,
        sortable: true,
        resizable: true,
        movable: true,
        align: col.isNumeric ? "end" : "start",
        cellClass: col.isNumeric ? "font-mono tabular-nums" : undefined,
      };
    }
    return out;
  });

  /**
   * Sliding-window raw array payload pulled directly from Rust's CsvSheet arena:
   * - Off-screen rows NEVER cross the Rust -> QuickJS boundary even on 100,000-row CSVs!
   */
  const windowedData = computed<{ dataStart: number; rowCount: number; rows: string[][] }>(() => {
    const total = matchedRowCount();
    if (total === 0) {
      return { dataStart: 0, rowCount: 0, rows: [] };
    }

    let start = 0;
    let end = total;
    if (total > WINDOW_THRESHOLD) {
      const win = visibleWindow();
      start = Math.max(0, Math.min(win.start, Math.max(0, total - 1)));
      end = Math.min(total, Math.max(win.end, start + 120));
    }

    const colOrderArg = isDefaultColumnOrder() ? null : orderedColIndices();
    const rows = sheet().windowRows(start, end - start, colOrderArg);
    return { dataStart: start, rowCount: total, rows };
  });

  const handleVisibleRowsChange = (range: DataTableRange) => {
    const total = matchedRowCount();
    if (total <= WINDOW_THRESHOLD) return;
    const cur = visibleWindow();
    // Only shift the sliding window when the viewport nears the overscan edges (prevents scroll churn)
    const margin = 28;
    if (
      range.start < cur.start + margin &&
      cur.start > 0
    ) {
      const nextStart = Math.max(0, range.start - WINDOW_OVERSCAN);
      const nextEnd = Math.min(total, range.end + WINDOW_OVERSCAN);
      visibleWindow.set({ start: nextStart, end: nextEnd });
    } else if (
      range.end > cur.end - margin &&
      cur.end < total
    ) {
      const nextStart = Math.max(0, range.start - WINDOW_OVERSCAN);
      const nextEnd = Math.min(total, range.end + WINDOW_OVERSCAN);
      visibleWindow.set({ start: nextStart, end: nextEnd });
    }
  };

  const activeCell = computed(() => {
    const sel = selection();
    if (!sel) return null;
    const displayRow = sel.row ?? sel.range?.active?.row ?? sel.range?.start.row ?? -1;
    const displayCol = sel.column ?? sel.range?.active?.column ?? sel.range?.start.column ?? 0;
    const total = matchedRowCount();
    if (displayRow < 0 || displayRow >= total) return null;
    const colIndices = orderedColIndices();
    const sourceCol = colIndices[displayCol];
    if (sourceCol === undefined) return null;
    const colDef = columnsMeta()[sourceCol];
    if (!colDef) return null;
    const sh = sheet();
    const sourceRow = sh.sourceRowIndex(displayRow);
    if (sourceRow < 0) return null;
    return {
      displayRow,
      sourceRow,
      sourceCol,
      columnTitle: colDef.title ?? colDef.key,
      value: sh.cellValue(sourceRow, sourceCol),
    };
  });

  const draftText = () => {
    const cell = activeCell();
    const typed = draft();
    if (!cell) return "";
    return typed && typed.row === cell.sourceRow && typed.col === cell.sourceCol ? typed.text : cell.value;
  };

  const applyDraft = () => {
    const typed = draft();
    if (!typed) return;
    draft.set(null);
    updateCsvTabCell(props.tabId, typed.row, typed.col, typed.text);
  };

  // Saving, closing and leaving the table take what was typed along.
  registerTabFlush(props.tabId, applyDraft);
  cleanup(() => {
    if (tabIds().includes(props.tabId)) applyDraft();
    registerTabFlush(props.tabId, null);
  });

  const select = (next: DataTableSelection | null) => {
    const row = next?.row;
    const sourceRow = draft() && typeof row === "number" ? sheet().sourceRowIndex(row) : -1;
    applyDraft();
    if (next && sourceRow >= 0) {
      // What was typed can move the rows of a sorted or filtered table: the cell the user chose stays chosen.
      const shown = matchedRowCount();
      let at = row ?? 0;
      if (sheet().sourceRowIndex(at) !== sourceRow) {
        at = 0;
        while (at < shown && sheet().sourceRowIndex(at) !== sourceRow) at++;
        selection.set(at < shown ? { row: at, column: next.column } : null);
        return;
      }
    }
    selection.set(next);
  };

  /** The selected cells: the rows and columns the table shows them in, both ends included. */
  const selectedArea = () => {
    const sel = selection();
    const lastRow = matchedRowCount() - 1;
    const lastCol = orderedColIndices().length - 1;
    if (!sel || lastCol < 0) return null;
    if (sel.range) {
      const { start, end } = sel.range;
      return {
        top: Math.min(start.row, end.row),
        bottom: Math.min(lastRow, Math.max(start.row, end.row)),
        left: Math.min(start.column, end.column),
        right: Math.min(lastCol, Math.max(start.column, end.column)),
      };
    }
    return {
      top: sel.row ?? 0,
      bottom: sel.row ?? lastRow,
      left: sel.column ?? 0,
      right: sel.column ?? lastCol,
    };
  };

  const copySelection = async () => {
    applyDraft();
    const area = selectedArea();
    if (!area || area.bottom < area.top) return false;
    // The table itself holds the rows near the view only.
    const text = sheet().copyText(area.top, area.bottom + 1, orderedColIndices().slice(area.left, area.right + 1));
    await Clipboard.writeText(text);
    return true;
  };

  const clearSelection = () => {
    draft.set(null);
    const area = selectedArea();
    if (!area) return;
    const columns = orderedColIndices().slice(area.left, area.right + 1);
    const edits: CsvCellEdit[] = [];
    for (let row = area.top; row <= area.bottom; row++) {
      const sourceRow = sheet().sourceRowIndex(row);
      if (sourceRow < 0) continue;
      for (const col of columns) edits.push({ row: sourceRow, col, value: "" });
    }
    updateCsvTabCells(props.tabId, edits);
  };

  const cutSelection = async () => {
    if (await copySelection()) clearSelection();
  };

  /** Pastes as spreadsheets do: from the selection's first cell on, or one value into every selected cell. */
  const pasteIntoSelection = async () => {
    applyDraft();
    const area = selectedArea();
    if (!area) {
      showToast("Select a cell to paste into", { tone: "info", timeout: 2200 });
      return;
    }
    const text = await Clipboard.readText();
    if (!text) return;
    const cells = CsvNative.parseClipboard(text);
    const single = cells.length === 1 && cells[0].length === 1;
    const height = single ? area.bottom - area.top + 1 : cells.length;
    const width = single ? area.right - area.left + 1 : Math.max(...cells.map((row) => row.length));
    const columns = orderedColIndices().slice(area.left, area.left + width);
    const shown = matchedRowCount();
    const edits: CsvCellEdit[] = [];
    for (let i = 0; i < height; i++) {
      const at = area.top + i;
      // Rows below the last one shown are new.
      const row = at < shown ? sheet().sourceRowIndex(at) : sheet().rowCount + (at - shown);
      columns.forEach((col, j) => {
        const value = single ? cells[0][0] : cells[i][j];
        if (value !== undefined) edits.push({ row, col, value });
      });
    }
    updateCsvTabCells(props.tabId, edits);
    if (columns.length < width) {
      showToast("Some pasted columns did not fit", {
        description: `The table ends ${width - columns.length} column(s) short. Add columns and paste again.`,
        tone: "warning",
      });
    }
  };

  const editSelectedCell = () => {
    if (activeCell()) setTimeout(() => cellRef?.focus(), 0);
  };

  const commitCell = () => {
    applyDraft();
    tableRef?.focus();
  };

  const replay = (step: (tabId: string) => boolean) => {
    applyDraft();
    step(props.tabId);
  };

  const showing = () =>
    activeTabId() === props.tabId && tabViewMode(props.tabId) === "table" && !dialogOpen();
  // The table has the keys while no text input does. It copies by itself, but only the rows near the view.
  const bindKeys = (keys: string[], run: () => void, needsSelection = true) => {
    for (const key of keys) {
      keymap.bind(
        key,
        () => {
          if (showing() && (!needsSelection || selection())) run();
        },
        { when: "notEditing", overFocused: key !== "enter" },
      );
    }
  };
  bindKeys(["mod+c"], () => void copySelection());
  bindKeys(["mod+x"], () => void cutSelection());
  bindKeys(["mod+v"], () => void pasteIntoSelection());
  bindKeys(["delete", "backspace"], clearSelection);
  bindKeys(["enter", "f2"], editSelectedCell);
  bindKeys(["mod+z"], () => replay(undoTabEdit), false);
  bindKeys(["mod+y", "mod+shift+z"], () => replay(redoTabEdit), false);
  bindKeys(["mod+f"], () => filterRef?.focus(), false);

  const addRow = () => {
    applyDraft();
    appendCsvTabRow(props.tabId);
    if (sortState() || filterQuery().trim()) {
      showToast("Added an empty row at the end of the file", { tone: "info", timeout: 1800 });
      return;
    }
    const row = matchedRowCount() - 1;
    selection.set({ row, column: 0 });
    tableRef?.scrollToRow(row);
  };

  const deleteSelectedRow = (sourceRowIndex?: number) => {
    applyDraft();
    const targetRow = sourceRowIndex ?? activeCell()?.sourceRow;
    if (targetRow === undefined || targetRow < 0) return;
    deleteCsvTabRow(props.tabId, targetRow);
    selection.set(null);
  };

  const commitNewColumn = () => {
    const title = newColName().trim();
    if (!title) return;
    applyDraft();
    columnOrder.set(null);
    appendCsvTabColumn(props.tabId, title);
    newColName.set("");
    addingCol.set(false);
  };

  const fitColumn = async (key: string) => {
    if (!tableRef) return;
    const width = await tableRef.fitColumn(key);
    columnWidths.update((widths) => ({ ...widths, [key]: width }));
  };

  const fitAllColumns = async () => {
    if (!tableRef) return;
    const updated: Record<string, number> = { ...columnWidths() };
    for (const col of tableColumns()) {
      try {
        updated[col.key] = await tableRef.fitColumn(col.key);
      } catch {
        // Ignore
      }
    }
    columnWidths.set(updated);
  };

  const toggleDensity = () => {
    density.set(density() === "comfortable" ? "compact" : "comfortable");
  };

  return (
    <View class="flex-1 min-h-0 bg-background">
      {/* Single Unified Top Context Bar */}
      <View class="flex-row flex-wrap items-center justify-between gap-2 px-4 py-2">
        <View class="flex-row flex-wrap items-center gap-1.5">
          <Input
            ref={(r) => (filterRef = r)}
            variant="soft"
            value={filterQuery()}
            onChange={(q) => {
              filterQuery.set(q);
              visibleWindow.set({ start: 0, end: INITIAL_WINDOW_END });
            }}
            leadingIcon="filter"
            placeholder="Filter rows…"
            accessibilityLabel="Filter CSV rows"
            size="xs"
            testID="csv-filter-input"
            class="w-44"
          />

          <Badge
            label={
              filterQuery().trim()
                ? `${matchedRowCount().toLocaleString()} / ${sheet().rowCount.toLocaleString()} rows`
                : `${sheet().rowCount.toLocaleString()} rows · ${sheet().colCount} cols`
            }
            tone="neutral"
            mono
          />

          <If when={sortState()}>
            <Button
              variant="ghost"
              size="xs"
              label="Clear sort"
              icon="x"
              onPress={() => sortState.set(null)}
            />
          </If>

          <Button
            variant="ghost"
            size="xs"
            icon="plus"
            label="Row"
            testID="csv-add-row-btn"
            onPress={addRow}
          />

          <Button
            variant="ghost"
            size="xs"
            icon="alignJustify"
            label={density() === "comfortable" ? "Cozy" : "Compact"}
            tooltip="Toggle table row density"
            testID="csv-density-btn"
            onPress={toggleDensity}
          />

          <Menu
            trigger={
              <IconButton
                icon="moreHorizontal"
                size="xs"
                accessibilityLabel="Table options"
                tooltip="More table actions"
              />
            }
          >
            <MenuItem
              label="Add column…"
              icon="columns"
              onSelect={() => {
                animateLayoutChange();
                addingCol.set(true);
              }}
            />
            <MenuItem
              label="Auto-fit columns"
              icon="sliders"
              onSelect={() => void fitAllColumns()}
            />
            <MenuItem
              label="Copy selection"
              icon="copy"
              shortcut={keymap.label("mod+c")}
              disabled={!selection()}
              onSelect={() => void copySelection()}
            />
            <MenuItem
              label="Paste into selection"
              icon="download"
              shortcut={keymap.label("mod+v")}
              disabled={!selection()}
              onSelect={() => void pasteIntoSelection()}
            />
            <MenuSeparator />
            <MenuItem
              label="Undo"
              icon="undo"
              disabled={tabUndoDepth(props.tabId) === 0}
              shortcut={keymap.label("mod+z")}
              onSelect={() => replay(undoTabEdit)}
            />
            <MenuItem
              label="Redo"
              icon="redo"
              disabled={tabRedoDepth(props.tabId) === 0}
              shortcut={keymap.label("mod+y")}
              onSelect={() => replay(redoTabEdit)}
            />
          </Menu>
        </View>

        <DocumentModeControls tabId={props.tabId} />
      </View>

      {/* Optional Add Column Pill Strip */}
      <If when={addingCol()}>
        <View class="mx-4 mb-2 flex-row items-center gap-2 rounded-(--radius) bg-card/85 px-3 py-2">
          <Text class="text-xs font-medium text-muted-foreground">New column</Text>
          <Input
            variant="soft"
            value={newColName()}
            onChange={newColName.set}
            onSubmit={commitNewColumn}
            placeholder="e.g. Margin %"
            accessibilityLabel="New column title"
            size="xs"
            autoFocus
            class="w-48"
          />
          <Button variant="primary" size="xs" label="Add" onPress={commitNewColumn} />
          <Button variant="ghost" size="xs" label="Cancel" onPress={() => addingCol.set(false)} />
        </View>
      </If>

      {/* Contextual Cell Editor Strip — appears ONLY when a cell is selected */}
      <If when={activeCell()}>
        {(cell) => (
          <View class="mx-4 mb-2 flex-row items-center gap-2 rounded-(--radius) bg-card/85 px-3 py-1.5">
            <Badge label={`R${cell().sourceRow + 1} · ${cell().columnTitle}`} tone="primary" mono />
            <Input
              ref={(r) => (cellRef = r)}
              variant="soft"
              value={draftText()}
              onChange={(text) =>
                draft.set(text === cell().value ? null : { row: cell().sourceRow, col: cell().sourceCol, text })
              }
              onSubmit={commitCell}
              placeholder="Edit value and press Enter…"
              accessibilityLabel="Selected cell value"
              size="xs"
              testID="csv-cell-editor"
              class="flex-1"
            />
            <Button
              variant="secondary"
              size="xs"
              label="Apply"
              disabled={draftText() === cell().value}
              onPress={commitCell}
            />
            <IconButton
              icon="trash"
              size="xs"
              accessibilityLabel="Delete selected row"
              tooltip="Delete row"
              onPress={() => deleteSelectedRow()}
            />
            <IconButton
              icon="x"
              size="xs"
              accessibilityLabel="Clear selection"
              onPress={() => {
                draft.set(null);
                selection.set(null);
              }}
            />
          </View>
        )}
      </If>

      {/* Rounded Soft Table Container */}
      <View class="flex-1 min-h-0 px-4 pb-4 pt-1">
        <View class="flex-1 min-h-0 overflow-hidden rounded-(--radius-lg) border border-border/50 bg-background">
          <DataTable
            ref={(r) => (tableRef = r)}
            columns={tableColumns()}
            data={windowedData().rows}
            rowCount={windowedData().rowCount}
            dataStart={windowedData().dataStart}
            sort={sortState()}
            selection={selection()}
            density={density()}
            stripe={false}
            accessibilityLabel={`CSV table ${tabTitle(props.tabId)}`}
            onSortChange={(s) => {
              sortState.set(s);
              visibleWindow.set({ start: 0, end: INITIAL_WINDOW_END });
            }}
            onSelectionChange={select}
            onDoublePress={(target) => {
              if (target.row != null) editSelectedCell();
            }}
            onVisibleRowsChange={handleVisibleRowsChange}
            onColumnResize={({ key, width }) =>
              columnWidths.update((prev) => ({ ...prev, [key]: width }))
            }
            onColumnMove={(order) => columnOrder.set(order)}
            onContextMenu={(ev) => {
              if (!desktopAvailable) return;
              const rowIdx = ev.row;
              const colIdx = ev.column;
              const colDef = colIdx != null ? tableColumns()[colIdx] : undefined;
              const rawSrc = rowIdx != null && rowIdx < matchedRowCount() ? sheet().sourceRowIndex(rowIdx) : -1;
              const sourceRow = rawSrc >= 0 ? rawSrc : undefined;
              void DesktopMenu.popup(
                [
                  { label: "Cut", disabled: !selection(), onSelect: () => void cutSelection() },
                  { label: "Copy", disabled: !selection(), onSelect: () => void copySelection() },
                  { label: "Paste", disabled: !selection(), onSelect: () => void pasteIntoSelection() },
                  { label: "Clear cells", disabled: !selection(), onSelect: clearSelection },
                  { type: "separator" },
                  colDef && {
                    label: `Sort “${colDef.title}” Ascending`,
                    onSelect: () => sortState.set({ key: colDef.key, direction: "ascending" }),
                  },
                  colDef && {
                    label: `Sort “${colDef.title}” Descending`,
                    onSelect: () => sortState.set({ key: colDef.key, direction: "descending" }),
                  },
                  colDef && {
                    label: `Auto-Fit “${colDef.title}”`,
                    onSelect: () => void fitColumn(colDef.key),
                  },
                  { type: "separator" },
                  { label: "Add Row", onSelect: addRow },
                  sourceRow !== undefined && {
                    label: `Delete Row ${sourceRow + 1}`,
                    destructive: true,
                    onSelect: () => deleteSelectedRow(sourceRow),
                  },
                ],
                { x: ev.x, y: ev.y },
              ).finally(() => tableRef?.clearMenuTarget());
            }}
            empty={
              <EmptyState
                icon="table"
                title={filterQuery().trim() ? "No rows match filter" : "Empty table"}
                description={
                  filterQuery().trim()
                    ? "Clear the filter to show all rows."
                    : "Add a row to begin entering tabular data."
                }
                action={
                  filterQuery().trim() ? (
                    <Button variant="secondary" size="xs" label="Clear filter" onPress={() => filterQuery.set("")} />
                  ) : (
                    <Button variant="primary" size="xs" label="Add first row" icon="plus" onPress={addRow} />
                  )
                }
              />
            }
          />
        </View>
      </View>
    </View>
  );
}
