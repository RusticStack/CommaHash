import { Canvas, cleanup, computed, effect, keymap, signal, token, untracked, View, type InputRef, type JSX, type TextStyle, type ViewRef } from "nsh";
import { CellField, ScrollTrack } from "../../ui";
import { drawSelection, handleBox, HANDLE_SIZE } from "./drawSelection";
import { PIXELS_PER_POINT, SheetPainter } from "./drawSheet";
import { nextFixed } from "./formulaText";
import type { Cell, OpenSheet } from "./openSheet";
import { copyCells, pasteCells } from "./sheetClipboard";
import { COL_COUNT, isWholeColumns, isWholeRows, rangeName, rangeOf, ROW_COUNT, type CellRange } from "./sheetGeometry";
import { HEAD_HEIGHT, SheetView } from "./sheetView";

/** What one line of a mouse wheel scrolls. */
const WHEEL_LINE = 20;
const DOUBLE_PRESS_MS = 450;
/** How often a selection goes on growing while the pointer is held outside of the cells. */
const DRAG_SCROLL_MS = 40;

type Drag =
  | { kind: "cells" | "columns" | "rows" | "point"; from: Cell }
  | { kind: "fill"; from: CellRange }
  | { kind: "columnEdge" | "rowEdge"; index: number; start: number };

/** The cells of a sheet: drawn on a canvas, with one field over the selected cell that everything is typed into. */
export function SheetGrid(props: {
  open: OpenSheet;
  /** Takes the function that gives the cells the keyboard focus. */
  onReady: (focus: () => void) => void;
  /** Opens the menu of the cells where the pointer is. */
  onMenu: (place: { x: number; y: number }) => void;
  onFind: () => void;
  /** Takes the view under which suggestions show while the user types in a cell. */
  fieldRef: (view: ViewRef) => void;
  /** Asks for a name of a function to complete: true when there was one. */
  onComplete: () => boolean;
  /** Moves through the suggested functions: true when some are shown. */
  onSuggestion: (direction: 1 | -1) => boolean;
  /** What lies on the sheet, for where it is scrolled to. */
  children?: (view: () => SheetView) => JSX.Element;
}) {
  const open = untracked(() => props.open);
  const { book } = open;
  const size = signal({ width: 0, height: 0 });
  const hasFocus = signal(false);
  const cursor = signal<"cell" | "crosshair" | "col-resize" | "row-resize" | "default">("cell");
  const filling = signal<CellRange | null>(null);
  const resizing = signal<{ isColumn: boolean; place: number } | null>(null);
  const textHeight = signal(0);
  const painter = new SheetPainter();
  let field: InputRef | undefined;

  const view = computed(() => {
    const { frozenRows, frozenCols } = open.sheet();
    return new SheetView(open.columns(), open.rows(), { rows: frozenRows, cols: frozenCols }, open.scroll(), size());
  });

  const scrollBy = (x: number, y: number) => {
    const now = untracked(view);
    const most = {
      x: now.columns.endOf(COL_COUNT - 1) - now.frozenWidth - now.scrollWidth,
      y: now.rows.endOf(ROW_COUNT - 1) - now.frozenHeight - now.scrollHeight,
    };
    open.scrollTo(Math.min(most.x, now.scroll.x + x), Math.min(most.y, now.scroll.y + y));
  };

  /** Brings the cell that the user moved to into the view. */
  const show = (cell: Cell) => {
    const now = untracked(view);
    if (now.size.width === 0) return;
    const { x, y } = now.scrollFor(cell.row, cell.col);
    open.scrollTo(x, y);
  };
  effect(() => {
    const { active, head, range } = open.selection();
    void size();
    // A whole column or row is selected where the user is: there is no end to go to.
    if (range.rowEnd >= ROW_COUNT - 1 || range.colEnd >= COL_COUNT - 1) return;
    untracked(() => show(head.row === active.row && head.col === active.col ? active : head));
  });

  const focus = () => {
    field?.focus();
  };
  untracked(() => props.onReady)(focus);

  /** Puts the caret of the field where pointing at cells left it. */
  const placeCaret = () => {
    const caret = untracked(open.caret);
    if (untracked(open.draft)?.place === "cell") field?.setSelection(caret, caret);
  };

  /* ── Pointer ── */

  let drag: Drag | null = null;
  let pointer = { x: 0, y: 0 };
  let lastPress = { at: 0, row: -1, col: -1, part: "" };
  let scrolling: ReturnType<typeof setInterval> | null = null;

  const isInRange = ({ row, col }: Cell, range: CellRange) =>
    row >= range.rowStart && row <= range.rowEnd && col >= range.colStart && col <= range.colEnd;

  const isOnHandle = (x: number, y: number) => {
    const box = untracked(() => (open.draft() ? null : handleBox(view(), open.selection().range)));
    return box !== null && Math.abs(x - box.x - HANDLE_SIZE / 2) <= HANDLE_SIZE && Math.abs(y - box.y - HANDLE_SIZE / 2) <= HANDLE_SIZE;
  };

  /** The cells dragging the handle to a cell fills: down or to the side, whichever is farther. */
  const fillRange = (from: CellRange, { row, col }: Cell): CellRange => {
    const down = row > from.rowEnd ? row - from.rowEnd : row < from.rowStart ? row - from.rowStart : 0;
    const across = col > from.colEnd ? col - from.colEnd : col < from.colStart ? col - from.colStart : 0;
    if (Math.abs(down) >= Math.abs(across)) {
      return { ...from, rowStart: Math.min(from.rowStart, from.rowStart + down), rowEnd: Math.max(from.rowEnd, from.rowEnd + down) };
    }
    return { ...from, colStart: Math.min(from.colStart, from.colStart + across), colEnd: Math.max(from.colEnd, from.colEnd + across) };
  };

  const press = (x: number, y: number, how: { extend: boolean; at: number }) => {
    const now = untracked(view);
    const { part, row, col } = now.partAt(x, y);
    const cell = { row, col };
    const isDouble =
      how.at - lastPress.at < DOUBLE_PRESS_MS && lastPress.row === row && lastPress.col === col && lastPress.part === part;
    lastPress = { at: how.at, row, col, part };

    if (part === "cell" && untracked(() => open.canPoint())) {
      const from = how.extend ? (untracked(open.draft)?.pointed?.active ?? cell) : cell;
      drag = { kind: "point", from };
      open.point(from, cell);
      return;
    }
    if (!open.commit()) return;

    const { active, range } = untracked(() => open.selection());
    if (isOnHandle(x, y)) {
      if (isDouble) fillToNeighbor(range);
      else drag = { kind: "fill", from: range };
      return;
    }
    switch (part) {
      case "corner":
        open.selectRange({ rowStart: 0, colStart: 0, rowEnd: ROW_COUNT - 1, colEnd: COL_COUNT - 1 });
        break;
      case "columnHead":
        drag = { kind: "columns", from: how.extend ? active : cell };
        dragTo(cell);
        break;
      case "rowHead":
        drag = { kind: "rows", from: how.extend ? active : cell };
        dragTo(cell);
        break;
      case "columnEdge":
        if (isDouble) resizeColumns(col, null);
        else drag = { kind: "columnEdge", index: col, start: now.x(col) };
        break;
      case "rowEdge":
        if (isDouble) resizeRows(row, null);
        else drag = { kind: "rowEdge", index: row, start: now.y(row) };
        break;
      case "cell":
        if (isDouble && !how.extend) {
          open.edit("cell");
          open.caret.set(untracked(open.draft)?.text.length ?? 0);
          break;
        }
        drag = { kind: "cells", from: how.extend ? active : cell };
        open.select(drag.from, cell);
        break;
    }
  };

  const dragTo = (cell: Cell) => {
    if (!drag) return;
    switch (drag.kind) {
      case "cells":
        open.select(drag.from, cell);
        break;
      case "point":
        open.point(drag.from, cell);
        break;
      case "columns":
        open.selectRange({ ...rangeOf(drag.from, cell), rowStart: 0, rowEnd: ROW_COUNT - 1 });
        break;
      case "rows":
        open.selectRange({ ...rangeOf(drag.from, cell), colStart: 0, colEnd: COL_COUNT - 1 });
        break;
      case "fill":
        filling.set(fillRange(drag.from, cell));
        break;
    }
  };

  /** The cell at the pointer, or the nearest one when it is outside of the cells. */
  const cellAtPointer = (): Cell => {
    const now = untracked(view);
    const x = Math.min(now.size.width - 1, Math.max(now.headWidth, pointer.x));
    const y = Math.min(now.size.height - 1, Math.max(HEAD_HEIGHT, pointer.y));
    return { row: now.rowAt(y), col: now.columnAt(x) };
  };

  const stopScrolling = () => {
    if (scrolling !== null) clearInterval(scrolling);
    scrolling = null;
  };
  /** Scrolls while the pointer is held outside of the cells. */
  const scrollWithDrag = () => {
    const now = untracked(view);
    const past = (place: number, from: number, to: number) => (place < from ? place - from : place > to ? place - to : 0);
    const isAcross = drag?.kind !== "rows";
    const isDown = drag?.kind !== "columns";
    const x = isAcross ? past(pointer.x, now.headWidth, now.size.width) : 0;
    const y = isDown ? past(pointer.y, HEAD_HEIGHT, now.size.height) : 0;
    if (x === 0 && y === 0) {
      stopScrolling();
      return;
    }
    scrolling ??= setInterval(scrollWithDrag, DRAG_SCROLL_MS);
    scrollBy(Math.sign(x) * Math.min(80, Math.abs(x)), Math.sign(y) * Math.min(80, Math.abs(y)));
    dragTo(cellAtPointer());
  };

  const move = (x: number, y: number) => {
    pointer = { x, y };
    if (!drag) return;
    if (drag.kind === "columnEdge" || drag.kind === "rowEdge") {
      const isColumn = drag.kind === "columnEdge";
      resizing.set({ isColumn, place: Math.max(drag.start, isColumn ? x : y) });
      return;
    }
    dragTo(cellAtPointer());
    scrollWithDrag();
  };

  /** All the selected columns take the new width when the resized one is among them. */
  const resizeColumns = (col: number, width: number | null) => {
    const { range } = untracked(() => open.selection());
    const isWhole = isWholeColumns(range) && col >= range.colStart && col <= range.colEnd;
    const [first, last] = isWhole ? [range.colStart, range.colEnd] : [col, col];
    open.change((_, sheet) => (width === null ? book.fitColumns(sheet, first, last) : book.setColumnWidth(sheet, first, last, width)));
  };
  const resizeRows = (row: number, height: number | null) => {
    const { range } = untracked(() => open.selection());
    const isWhole = isWholeRows(range) && row >= range.rowStart && row <= range.rowEnd;
    const [first, last] = isWhole ? [range.rowStart, range.rowEnd] : [row, row];
    open.change((_, sheet) => book.setRowHeight(sheet, first, last, height));
  };

  /** Fills down as far as the cells beside the selection go. */
  const fillToNeighbor = (range: CellRange) => {
    const cells = untracked(open.cells);
    const beside = [range.colStart - 1, range.colEnd + 1].find((col) => col >= 0 && cells.text(range.rowEnd + 1, col) !== "");
    if (beside === undefined) return;
    let last = range.rowEnd;
    while (last + 1 < ROW_COUNT && cells.text(last + 1, beside) !== "" && cells.text(last + 1, range.colStart) === "") last++;
    if (last > range.rowEnd) fillCells(range, { ...range, rowEnd: last });
  };
  const fillCells = (from: CellRange, to: CellRange) => {
    open.act((_, sheet) => book.fill(sheet, from, to));
    open.selectRange(to);
  };

  const release = () => {
    stopScrolling();
    const ended = drag;
    drag = null;
    const zoom = untracked(open.zoom);
    if (ended?.kind === "fill") {
      const to = untracked(filling);
      if (to && rangeName(to) !== rangeName(ended.from)) fillCells(ended.from, to);
    } else if (ended?.kind === "columnEdge" || ended?.kind === "rowEdge") {
      const to = untracked(resizing);
      if (to) {
        const next = Math.round((to.place - ended.start) / zoom);
        if (to.isColumn) resizeColumns(ended.index, next);
        else resizeRows(ended.index, next);
      }
    }
    filling.set(null);
    resizing.set(null);
    focus();
    if (ended?.kind === "point") placeCaret();
  };
  cleanup(stopScrolling);

  const hover = (x: number, y: number) => {
    if (drag) return;
    const { part } = untracked(view).partAt(x, y);
    cursor.set(
      isOnHandle(x, y)
        ? "crosshair"
        : part === "columnEdge"
          ? "col-resize"
          : part === "rowEdge"
            ? "row-resize"
            : part === "cell"
              ? "cell"
              : "default",
    );
  };

  /* ── Keys ── */

  const own = { when: "always", forFocus: true, overFocused: true } as const;
  const ARROWS = { up: [-1, 0], down: [1, 0], left: [0, -1], right: [0, 1] } as const;

  /** Keeps what was typed and goes on to the next cell. */
  const enter = (rows: number, cols: number) => {
    if (open.commit()) open.next(rows, cols);
  };
  const page = (direction: 1 | -1, extend: boolean) => {
    const now = untracked(view);
    const { active, head } = untracked(() => open.selection());
    const from = extend ? head : active;
    const place = now.rows.startOf(from.row) + direction * now.scrollHeight;
    const next = { row: Math.min(ROW_COUNT - 1, Math.max(0, now.rows.at(place))), col: from.col };
    scrollBy(0, direction * now.scrollHeight);
    open.select(extend ? active : next, next);
  };
  const goTo = (cell: Cell, extend: boolean) => open.select(extend ? untracked(() => open.selection()).active : cell, cell);
  const lastUsed = (): Cell => {
    const { usedRows, usedCols } = untracked(open.sheet);
    return { row: Math.max(0, usedRows - 1), col: Math.max(0, usedCols - 1) };
  };
  const toggle = (path: string) => () => void open.act((_, sheet, range) => book.toggleStyle(sheet, range, path));
  const now = (what: "date" | "time") => () => {
    const at = new Date();
    const two = (value: number) => String(value).padStart(2, "0");
    const text =
      what === "date"
        ? `${at.getFullYear()}-${two(at.getMonth() + 1)}-${two(at.getDate())}`
        : `${two(at.getHours())}:${two(at.getMinutes())}`;
    open.act((_, sheet) => {
      const { row, col } = untracked(() => open.selection()).active;
      book.setCell(sheet, row, col, text);
    });
  };

  /** Deletes the selected chart: false when cells are selected. */
  const deleteChart = () => {
    const chart = untracked(open.chart);
    if (chart === null) return false;
    open.act((book) => book.deleteChart(chart));
    open.chart.set(null);
    return true;
  };

  const idleKeys = (): Record<string, () => void> => {
    const keys: Record<string, () => void> = {
      enter: () => open.next(1, 0),
      "shift+enter": () => open.next(-1, 0),
      tab: () => open.next(0, 1),
      "shift+tab": () => open.next(0, -1),
      f2: () => {
        open.edit("cell");
        open.caret.set(untracked(open.draft)?.text.length ?? 0);
      },
      delete: () => {
        if (!deleteChart()) open.act((_, sheet, range) => book.clearRange(sheet, range));
      },
      backspace: () => {
        if (!deleteChart()) open.edit("cell", "");
      },
      escape: () => (untracked(open.chart) === null ? open.copied : open.chart).set(null),
      home: () => goTo({ row: untracked(() => open.selection()).active.row, col: 0 }, false),
      "shift+home": () => goTo({ row: untracked(() => open.selection()).head.row, col: 0 }, true),
      "mod+home": () => goTo({ row: 0, col: 0 }, false),
      "mod+shift+home": () => goTo({ row: 0, col: 0 }, true),
      "mod+end": () => goTo(lastUsed(), false),
      "mod+shift+end": () => goTo(lastUsed(), true),
      pageup: () => page(-1, false),
      pagedown: () => page(1, false),
      "shift+pageup": () => page(-1, true),
      "shift+pagedown": () => page(1, true),
      "mod+a": () => {
        const last = lastUsed();
        const { range } = untracked(() => open.selection());
        const isAll = range.rowStart === 0 && range.colStart === 0 && range.rowEnd >= last.row && range.colEnd >= last.col;
        open.selectRange(rangeOf({ row: 0, col: 0 }, isAll ? { row: ROW_COUNT - 1, col: COL_COUNT - 1 } : last));
      },
      "mod+space": () => {
        const { range } = untracked(() => open.selection());
        open.selectRange({ ...range, rowStart: 0, rowEnd: ROW_COUNT - 1 });
      },
      "shift+space": () => {
        const { range } = untracked(() => open.selection());
        open.selectRange({ ...range, colStart: 0, colEnd: COL_COUNT - 1 });
      },
      "mod+c": () => void copyCells(open),
      "mod+x": () => void copyCells(open, true),
      "mod+v": () => void pasteCells(open),
      "mod+shift+v": () => void pasteCells(open, "values"),
      "mod+z": () => open.undo(),
      "mod+y": () => open.redo(),
      "mod+shift+z": () => open.redo(),
      "mod+b": toggle("font.b"),
      "mod+i": toggle("font.i"),
      "mod+u": toggle("font.u"),
      "mod+d": () => void open.act((_, sheet, range) => book.fillDown(sheet, range)),
      "mod+r": () => void open.act((_, sheet, range) => book.fillRight(sheet, range)),
      "mod+f": () => props.onFind(),
      "mod+;": now("date"),
      "mod+shift+;": now("time"),
    };
    for (const [key, [rows, cols]] of Object.entries(ARROWS)) {
      keys[key] = () => open.move(rows, cols);
      keys[`shift+${key}`] = () => open.move(rows, cols, { extend: true });
      keys[`mod+${key}`] = () => open.move(rows, cols, { toEnd: true });
      keys[`mod+shift+${key}`] = () => open.move(rows, cols, { extend: true, toEnd: true });
    }
    return keys;
  };

  const editKeys = (arrowsLeave: boolean, arrowsPoint: boolean): Record<string, () => void> => {
    const keys: Record<string, () => void> = {
      enter: () => enter(1, 0),
      "shift+enter": () => enter(-1, 0),
      tab: () => {
        if (!props.onComplete()) enter(0, 1);
        else placeCaret();
      },
      "shift+tab": () => enter(0, -1),
      "mod+enter": () => void open.commit(true),
      "alt+enter": () => field?.insertText("\n"),
      escape: () => open.cancel(),
      f4: () => {
        const draft = untracked(open.draft);
        const caret = untracked(open.caret);
        if (!draft) return;
        const at = book.references(draft.sheet, draft.row, draft.col, draft.text).find(({ start, end }) => caret >= start && caret <= end);
        if (!at) return;
        const fixed = nextFixed(draft.text.slice(at.start, at.end));
        open.type(draft.text.slice(0, at.start) + fixed + draft.text.slice(at.end));
        open.caret.set(at.start + fixed.length);
        placeCaret();
      },
    };
    for (const [key, [rows, cols]] of Object.entries(ARROWS)) {
      if (arrowsPoint) {
        const point = (how: { extend?: boolean; toEnd?: boolean }) => () => {
          open.movePoint(rows, cols, how);
          const head = untracked(open.draft)?.pointed?.head;
          if (head) show(head);
          placeCaret();
        };
        keys[key] = point({});
        keys[`shift+${key}`] = point({ extend: true });
        keys[`mod+${key}`] = point({ toEnd: true });
        keys[`mod+shift+${key}`] = point({ extend: true, toEnd: true });
      } else if (arrowsLeave) keys[key] = () => (rows !== 0 && props.onSuggestion(rows > 0 ? 1 : -1) ? undefined : enter(rows, cols));
      else if (rows !== 0) keys[key] = () => void props.onSuggestion(rows > 0 ? 1 : -1);
    }
    return keys;
  };

  const keyMode = computed(() => {
    if (!hasFocus()) return "none";
    const draft = open.draft();
    if (!draft) return "idle";
    if (draft.isNew && open.canPoint()) return "point";
    return draft.isNew ? "new" : "edit";
  });
  effect(() => {
    const mode = keyMode();
    if (mode === "none") return;
    const keys = mode === "idle" ? idleKeys() : editKeys(mode === "new", mode === "point");
    return keymap.bind(keys, { ...own, repeat: true });
  });

  /* ── The field ── */

  const isShown = () => {
    const draft = open.draft();
    return draft !== null && draft.place === "cell" && draft.sheet === open.sheetId();
  };
  const fieldBox = computed(() => {
    const now = view();
    const { active } = open.selection();
    const box = now.boxOf(open.blockAt(active));
    if (!isShown()) {
      // Out of sight it stays in the view: a field outside of it would have to be scrolled to.
      return {
        left: Math.min(Math.max(now.headWidth, box.x), Math.max(now.headWidth, now.size.width - 24)),
        top: Math.min(Math.max(HEAD_HEIGHT, box.y), Math.max(HEAD_HEIGHT, now.size.height - 24)),
        width: Math.max(24, box.width - 1),
        height: Math.max(16, box.height - 1),
      };
    }
    const draft = open.draft()!;
    const { fontSize } = open.activeCell();
    const letter = fontSize * PIXELS_PER_POINT * open.zoom() * 0.62;
    const longest = Math.max(...draft.text.split("\n").map((line) => line.length));
    const room = Math.max(box.width, now.size.width - box.x - 16);
    return {
      left: box.x,
      top: box.y,
      width: Math.min(room, Math.max(box.width - 1, longest * letter + 16)),
      height: Math.min(Math.max(box.height - 1, now.size.height - box.y - 16), Math.max(box.height - 1, textHeight())),
    };
  });
  const look = (): TextStyle => {
    const cell = open.activeCell();
    return {
      fontFamily: cell.fontName,
      fontSize: cell.fontSize * PIXELS_PER_POINT * open.zoom(),
      fontWeight: cell.bold ? "700" : "400",
      fontStyle: cell.italic ? "italic" : "normal",
      ...(cell.color ? { color: cell.color } : {}),
    };
  };
  const label = () => {
    const { active, range } = open.selection();
    const cell = open.activeCell();
    const name = rangeName(open.blockAt(active));
    const all = rangeName(range);
    return [all === name ? name : `${name}, ${all} selected`, cell.error ?? cell.text].filter(Boolean).join(", ");
  };

  /* ── What is drawn ── */

  const references = computed(() => {
    const draft = open.draft();
    if (!draft?.text.startsWith("=")) return [];
    try {
      return book.references(draft.sheet, draft.row, draft.col, draft.text);
    } catch {
      return [];
    }
  });

  const content = () => {
    const now = view();
    const { usedRows, usedCols } = open.sheet();
    return {
      width: Math.max(now.scroll.x + now.scrollWidth, now.columns.startOf(usedCols) - now.frozenWidth + 200),
      height: Math.max(now.scroll.y + now.scrollHeight, now.rows.startOf(usedRows) - now.frozenHeight + 200),
    };
  };

  return (
    <View
      class="relative min-h-0 flex-1 overflow-hidden bg-page"
      testID="sheet-grid"
      onLayout={({ bounds }) => size.set({ width: bounds.size.width, height: bounds.size.height })}
      onWheel={(event) => {
        const unit = event.deltaMode === "lines" ? WHEEL_LINE : 1;
        if (event.modifiers.control) open.zoomBy(event.delta.y > 0 ? -1 : 1);
        else if (event.modifiers.shift && event.delta.x === 0) scrollBy(event.delta.y * unit, 0);
        else scrollBy(event.delta.x * unit, event.delta.y * unit);
      }}
    >
      <Canvas
        class="pointer-events-none absolute inset-0"
        accessibilityElementsHidden
        draw={(cx) => {
          const shown = view();
          if (shown.size.width === 0) return;
          painter.draw(cx, shown, {
            cells: open.cells(),
            merged: open.merged(),
            showGrid: open.sheet().showGrid,
            zoom: open.zoom(),
            usualFont: { name: book.fontName, size: book.fontSize },
            colors: {
              page: token("page"),
              text: token("page-foreground"),
              line: token("page-border"),
              link: token("page-wikilink"),
              error: token("page-danger"),
              comment: token("page-warning"),
            },
          });
        }}
      />
      <Canvas
        class="pointer-events-none absolute inset-0"
        accessibilityElementsHidden
        draw={(cx) => {
          const shown = view();
          if (shown.size.width === 0) return;
          const sheet = open.sheetId();
          const { active, range } = open.selection();
          const copied = open.copied();
          const colors = [
            token("page-info"),
            token("page-danger"),
            token("page-example"),
            token("page-success"),
            token("page-warning"),
            token("page-tip"),
          ];
          drawSelection(cx, shown, {
            selection: range,
            active: open.blockAt(active),
            filling: filling(),
            copied: copied?.sheet === sheet ? copied.range : null,
            references: references()
              .map((one, index) => ({ ...one, color: colors[index % colors.length] }))
              .filter((one) => one.sheet === sheet),
            hasHandle: open.draft() === null,
            resizing: resizing(),
            colors: {
              head: token("page-card"),
              headText: token("page-muted-foreground"),
              headSelected: token("page-accent"),
              headSelectedText: token("page-accent-foreground"),
              line: token("page-border"),
              frozenLine: token("page-input"),
              primary: token("page-primary"),
              onPrimary: token("page-primary-foreground"),
            },
          });
        }}
      />
      <View
        testID="sheet-cells"
        accessibilityElementsHidden
        class="absolute inset-0"
        style={{ cursor: cursor() }}
        onStartShouldSetResponder={() => true}
        onResponderTerminationRequest={() => false}
        onResponderGrant={(event) => {
          pointer = { x: event.locationX, y: event.locationY };
          press(event.locationX, event.locationY, { extend: event.modifiers.shift, at: event.timestamp });
          return true;
        }}
        onResponderMove={(event) => move(event.locationX, event.locationY)}
        onResponderRelease={release}
        onResponderTerminate={release}
        onMouseMove={({ position }) => hover(position.x, position.y)}
        onContextMenu={(event) => {
          const { part, row, col } = untracked(view).partAt(event.position.x, event.position.y);
          if (!open.commit()) return;
          const isIn = isInRange({ row, col }, untracked(() => open.selection()).range);
          if (!isIn) {
            if (part === "columnHead" || part === "columnEdge") {
              open.selectRange({ rowStart: 0, rowEnd: ROW_COUNT - 1, colStart: col, colEnd: col });
            } else if (part === "rowHead" || part === "rowEdge") {
              open.selectRange({ rowStart: row, rowEnd: row, colStart: 0, colEnd: COL_COUNT - 1 });
            } else if (part === "cell") open.select({ row, col });
          }
          props.onMenu({ x: event.pagePosition.x, y: event.pagePosition.y });
        }}
      />
      {props.children?.(view)}
      <View class={`absolute ${isShown() ? "" : "pointer-events-none"}`} style={fieldBox()} ref={(view) => props.fieldRef(view)}>
        <CellField
          ref={(input) => {
            field = input;
            setTimeout(focus, 0);
          }}
          value={isShown() ? open.draft()!.text : ""}
          onChange={(text) => {
            if (untracked(open.draft)) open.type(text);
            else if (text !== "") {
              open.edit("cell", text);
              open.caret.set(text.length);
              show(untracked(() => open.selection()).active);
            }
          }}
          onSelectionChange={({ start, end }) => {
            if (start === end && untracked(open.draft)?.place === "cell") open.caret.set(end);
          }}
          onHeightChange={textHeight.set}
          onFocus={() => {
            hasFocus.set(true);
            if (untracked(open.draft)?.place === "bar") open.draft.update((draft) => draft && { ...draft, place: "cell" });
          }}
          onBlur={() => hasFocus.set(false)}
          shown={isShown()}
          look={look()}
          background={open.activeCell().background ?? undefined}
          accessibilityLabel={label()}
          testID="sheet-field"
        />
      </View>
      <ScrollTrack
        axis="vertical"
        offset={view().scroll.y}
        viewport={view().scrollHeight}
        content={content().height}
        onScroll={(y) => open.scrollTo(untracked(view).scroll.x, y)}
        class="absolute bottom-3 right-0 top-6"
      />
      <ScrollTrack
        axis="horizontal"
        offset={view().scroll.x}
        viewport={view().scrollWidth}
        content={content().width}
        onScroll={(x) => open.scrollTo(x, untracked(view).scroll.y)}
        class="absolute bottom-0 left-10 right-3"
      />
    </View>
  );
}
