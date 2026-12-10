import { computed, effect, signal, Text, View } from "nsh";
import type {
  DataTableColumn,
  DataTableRange,
  DataTableRef,
  DataTableSelection,
  DataTableSort,
} from "nsh/base";
import { isAvailable as desktopAvailable, Menu as DesktopMenu } from "nsh/desktop";
import { filterAndSortCsvIndices, type CsvSortSpec } from "../../lib/csv";
import {
  appendCsvTabColumn,
  appendCsvTabRow,
  deleteCsvTabRow,
  redoTabEdit,
  tabParsedCsv,
  tabRedoDepth,
  tabTitle,
  tabUndoDepth,
  undoTabEdit,
  updateCsvTabCell,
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

const WINDOW_THRESHOLD = 320;
const WINDOW_OVERSCAN = 120;

/**
 * High-performance virtualized CSV / TSV Data Table.
 * - Shares cached CsvDocument with StatusBar & A4Preview (zero double parsing).
 * - Mutates rows/cells directly in memory (zero full-file serialize/re-parse per edit).
 * - Bridges only a ~260-row sliding window of raw string[] arrays to DataTable for large CSVs.
 */
export function CsvTableView(props: { tabId: string }) {
  let tableRef: DataTableRef | undefined;

  const filterQuery = signal("");
  const sortState = signal<DataTableSort | null>(null);
  const selection = signal<DataTableSelection | null>(null);
  const columnWidths = signal<Record<string, number>>({});
  const columnOrder = signal<string[] | null>(null);
  const editingDraft = signal("");
  const addingCol = signal(false);
  const newColName = signal("");
  const density = signal<TableDensity>("comfortable");
  const visibleWindow = signal<{ start: number; end: number }>({ start: 0, end: 260 });

  const parsed = () => tabParsedCsv(props.tabId);

  const sortSpec = computed<CsvSortSpec | null>(() => {
    const s = sortState();
    if (!s) return null;
    const idx = parsed().columns.findIndex((c) => c.key === s.key);
    if (idx < 0) return null;
    return { columnIndex: idx, direction: s.direction === "ascending" ? "asc" : "desc" };
  });

  // Zero-wrapper-object Int32Array of matched & sorted source row indices (4 bytes/row!)
  const viewIndices = computed(() =>
    filterAndSortCsvIndices(parsed().rows, filterQuery(), sortSpec(), parsed().columns),
  );

  // Ordered column indices mapping display col -> source col index
  const orderedColIndices = computed<number[]>(() => {
    const baseCols = parsed().columns;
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
    const baseCols = parsed().columns;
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
   * Sliding-window raw array payload for DataTable:
   * - Zero Record<string, string> dictionary allocations (DataTable reads string[] directly by column index!).
   * - Transfers at most ~260 rows across the JS->Rust bridge even for 50,000-row CSVs!
   */
  const windowedData = computed<{ dataStart: number; rowCount: number; rows: string[][] }>(() => {
    const indices = viewIndices();
    const srcRows = parsed().rows;
    const total = indices.length;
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

    const sliceLen = end - start;
    const rows = new Array<string[]>(sliceLen);
    if (isDefaultColumnOrder()) {
      for (let i = 0; i < sliceLen; i++) {
        rows[i] = srcRows[indices[start + i]];
      }
    } else {
      const colOrder = orderedColIndices();
      const colCount = colOrder.length;
      for (let i = 0; i < sliceLen; i++) {
        const src = srcRows[indices[start + i]];
        const reordered = new Array<string>(colCount);
        for (let c = 0; c < colCount; c++) reordered[c] = src[colOrder[c]] ?? "";
        rows[i] = reordered;
      }
    }

    return { dataStart: start, rowCount: total, rows };
  });

  const handleVisibleRowsChange = (range: DataTableRange) => {
    const total = viewIndices().length;
    if (total <= WINDOW_THRESHOLD) return;
    const cur = visibleWindow();
    // Only shift the sliding window when the viewport nears the overscan edges (prevents scroll churn)
    const margin = 40;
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
    const indices = viewIndices();
    if (displayRow < 0 || displayRow >= indices.length) return null;
    const colIndices = orderedColIndices();
    const sourceCol = colIndices[displayCol];
    if (sourceCol === undefined) return null;
    const doc = parsed();
    const colDef = doc.columns[sourceCol];
    if (!colDef) return null;
    const sourceRow = indices[displayRow];
    return {
      displayRow,
      sourceRow,
      sourceCol,
      columnTitle: colDef.title ?? colDef.key,
      value: doc.rows[sourceRow]?.[sourceCol] ?? "",
    };
  });

  effect(() => {
    const cell = activeCell();
    editingDraft.set(cell ? cell.value : "");
  });

  const commitActiveCell = () => {
    const cell = activeCell();
    if (!cell) return;
    const nextVal = editingDraft();
    if (nextVal === cell.value) return;
    updateCsvTabCell(props.tabId, cell.sourceRow, cell.sourceCol, nextVal);
  };

  const addRow = () => {
    appendCsvTabRow(props.tabId);
    showToast("Added empty row", { tone: "info", timeout: 1800 });
  };

  const deleteSelectedRow = (sourceRowIndex?: number) => {
    const targetRow = sourceRowIndex ?? activeCell()?.sourceRow;
    if (targetRow === undefined || targetRow < 0) return;
    deleteCsvTabRow(props.tabId, targetRow);
    selection.set(null);
  };

  const commitNewColumn = () => {
    const title = newColName().trim();
    if (!title) return;
    columnOrder.set(null);
    appendCsvTabColumn(props.tabId, title);
    newColName.set("");
    addingCol.set(false);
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
            variant="soft"
            value={filterQuery()}
            onChange={(q) => {
              filterQuery.set(q);
              visibleWindow.set({ start: 0, end: 260 });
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
                ? `${viewIndices().length.toLocaleString()} / ${parsed().rows.length.toLocaleString()} rows`
                : `${parsed().rows.length.toLocaleString()} rows · ${parsed().headers.length} cols`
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
              onSelect={() => {
                tableRef?.copy();
                showToast("Copied selection to clipboard", { tone: "info", timeout: 1800 });
              }}
            />
            <MenuSeparator />
            <MenuItem
              label="Undo"
              icon="undo"
              disabled={tabUndoDepth(props.tabId) === 0}
              onSelect={() => undoTabEdit(props.tabId)}
            />
            <MenuItem
              label="Redo"
              icon="redo"
              disabled={tabRedoDepth(props.tabId) === 0}
              onSelect={() => redoTabEdit(props.tabId)}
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
              variant="soft"
              value={editingDraft()}
              onChange={editingDraft.set}
              onSubmit={commitActiveCell}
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
              disabled={editingDraft() === cell().value}
              onPress={commitActiveCell}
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
              onPress={() => selection.set(null)}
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
              visibleWindow.set({ start: 0, end: 260 });
            }}
            onSelectionChange={selection.set}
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
              const sourceRow = rowIdx != null && rowIdx < viewIndices().length ? viewIndices()[rowIdx] : undefined;
              void DesktopMenu.popup(
                [
                  { label: "Copy Selection", onSelect: () => tableRef?.copy() },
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
                    onSelect: () => void tableRef?.fitColumn(colDef.key),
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
