import { computed, effect, signal, Text, View } from "nsh";
import type {
  DataTableColumn,
  DataTableRef,
  DataTableSelection,
  DataTableSort,
} from "nsh/base";
import { isAvailable as desktopAvailable, Menu as DesktopMenu } from "nsh/desktop";
import {
  filterAndSortCsvRows,
  parseCsv,
  serializeCsv,
  type CsvSortSpec,
} from "../../lib/csv";
import {
  redoTabEdit,
  undoTabEdit,
  updateTabContent,
  type DocumentTab,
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

/**
 * Modern interactive virtualized CSV / TSV Data Table (Linear / Notion / Arc style).
 * Single light context bar, rounded table container, soft row hover, minimal grid lines,
 * toggleable row density (comfortable / compact), and contextual-only cell editor.
 */
export function CsvTableView(props: { tab: DocumentTab }) {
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

  const parsed = computed(() => parseCsv(props.tab.content, undefined, props.tab.path));

  const sortSpec = computed<CsvSortSpec | null>(() => {
    const s = sortState();
    if (!s) return null;
    const idx = parsed().columns.findIndex((c) => c.key === s.key);
    if (idx < 0) return null;
    return { columnIndex: idx, direction: s.direction === "ascending" ? "asc" : "desc" };
  });

  const viewRows = computed(() =>
    filterAndSortCsvRows(parsed().rows, filterQuery(), sortSpec(), parsed().columns),
  );

  const tableColumns = computed<DataTableColumn[]>(() => {
    const baseCols = parsed().columns;
    const widths = columnWidths();
    const order = columnOrder();
    const ordered =
      order && order.length === baseCols.length
        ? order
            .map((k) => baseCols.find((c) => c.key === k))
            .filter((c): c is NonNullable<typeof c> => Boolean(c))
        : baseCols;

    return ordered.map((col) => ({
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
    }));
  });

  const tableData = computed(() => {
    const cols = parsed().columns;
    return viewRows().map((row) => {
      const record: Record<string, string> = {};
      for (let i = 0; i < cols.length; i++) {
        record[cols[i].key] = row.cells[i] ?? "";
      }
      return record;
    });
  });

  const activeCell = computed(() => {
    const sel = selection();
    if (!sel) return null;
    const displayRow = sel.row ?? sel.range?.active?.row ?? sel.range?.start.row ?? -1;
    const displayCol = sel.column ?? sel.range?.active?.column ?? sel.range?.start.column ?? 0;
    if (displayRow < 0 || displayRow >= viewRows().length) return null;
    const colDef = tableColumns()[displayCol];
    if (!colDef) return null;
    const sourceCol = parsed().columns.findIndex((c) => c.key === colDef.key);
    if (sourceCol < 0) return null;
    const indexedRow = viewRows()[displayRow];
    return {
      displayRow,
      sourceRow: indexedRow.sourceIndex,
      sourceCol,
      columnTitle: colDef.title ?? colDef.key,
      value: indexedRow.cells[sourceCol] ?? "",
    };
  });

  effect(() => {
    const cell = activeCell();
    editingDraft.set(cell ? cell.value : "");
  });

  const commitCsv = (nextHeaders: string[], nextRows: string[][]) => {
    const text = serializeCsv(nextHeaders, nextRows, parsed().delimiter);
    updateTabContent(props.tab.id, text);
  };

  const commitActiveCell = () => {
    const cell = activeCell();
    if (!cell) return;
    const nextVal = editingDraft();
    if (nextVal === cell.value) return;
    const doc = parsed();
    const nextRows = doc.rows.map((r, idx) =>
      idx === cell.sourceRow ? r.map((v, c) => (c === cell.sourceCol ? nextVal : v)) : r,
    );
    commitCsv(doc.headers, nextRows);
  };

  const addRow = () => {
    const doc = parsed();
    const emptyRow = doc.headers.map(() => "");
    commitCsv(doc.headers, [...doc.rows, emptyRow]);
    showToast("Added empty row", { tone: "info", timeout: 1800 });
  };

  const deleteSelectedRow = (sourceRowIndex?: number) => {
    const targetRow = sourceRowIndex ?? activeCell()?.sourceRow;
    if (targetRow === undefined || targetRow < 0) return;
    const doc = parsed();
    const nextRows = doc.rows.filter((_, i) => i !== targetRow);
    commitCsv(doc.headers, nextRows);
    selection.set(null);
  };

  const commitNewColumn = () => {
    const title = newColName().trim();
    if (!title) return;
    const doc = parsed();
    const nextHeaders = [...doc.headers, title];
    const nextRows = doc.rows.map((r) => [...r, ""]);
    columnOrder.set(null);
    commitCsv(nextHeaders, nextRows);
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
            onChange={filterQuery.set}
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
                ? `${viewRows().length.toLocaleString()} / ${parsed().rows.length.toLocaleString()} rows`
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
              disabled={props.tab.undoStack.length === 0}
              onSelect={() => undoTabEdit(props.tab.id)}
            />
            <MenuItem
              label="Redo"
              icon="redo"
              disabled={props.tab.redoStack.length === 0}
              onSelect={() => redoTabEdit(props.tab.id)}
            />
          </Menu>
        </View>

        <DocumentModeControls tab={props.tab} />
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
            data={tableData()}
            sort={sortState()}
            selection={selection()}
            density={density()}
            stripe={false}
            accessibilityLabel={`CSV table ${props.tab.title}`}
            onSortChange={sortState.set}
            onSelectionChange={selection.set}
            onColumnResize={({ key, width }) =>
              columnWidths.update((prev) => ({ ...prev, [key]: width }))
            }
            onColumnMove={(order) => columnOrder.set(order)}
            onContextMenu={(ev) => {
              if (!desktopAvailable) return;
              const rowIdx = ev.row;
              const colIdx = ev.column;
              const colDef = colIdx != null ? tableColumns()[colIdx] : undefined;
              const sourceRow = rowIdx != null ? viewRows()[rowIdx]?.sourceIndex : undefined;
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
