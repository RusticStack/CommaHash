import { Workbook, type NativeCell, type NativeSheetRange, type NativeWorkbookSheet } from "commahash-native";
import { batch, computed, signal, untracked, type Accessor, type Signal } from "nsh";
import type { OfficeDocument } from "../../lib/office";
import { showToast } from "../../ui";
import { CellBlocks } from "./drawSheet";
import { cellReference, closeBrackets, isFormula, takesReference } from "./formulaText";
import { COL_COUNT, growOverMerged, rangeOf, ROW_COUNT, scrollAtZoom, SheetAxis, type CellRange } from "./sheetGeometry";

export const ZOOM_MIN = 0.5;
export const ZOOM_MAX = 2;

export interface Cell {
  row: number;
  col: number;
}

/** The selected cells: `active` is the one that takes what is typed, `head` the corner that Shift moves. */
interface SheetSelection {
  active: Cell;
  head: Cell;
  range: CellRange;
}

/** A cell that is being edited. */
interface CellDraft {
  sheet: number;
  row: number;
  col: number;
  text: string;
  /** Where the user types it. */
  place: "cell" | "bar";
  /** Typed over the cell: the arrows leave it then, as in any spreadsheet. */
  isNew: boolean;
  /** The reference in a formula that the arrows and the pointer are choosing. */
  pointed: PointedReference | null;
}

interface PointedReference {
  /** Where it is in the text. */
  start: number;
  end: number;
  active: Cell;
  head: Cell;
}

interface SheetPlace {
  selection: SheetSelection;
  scroll: { x: number; y: number };
}

const HOME: Cell = { row: 0, col: 0 };
const START: SheetPlace = {
  selection: { active: HOME, head: HOME, range: rangeOf(HOME, HOME) },
  scroll: { x: 0, y: 0 },
};

const listed = (names: string[]) =>
  names.length < 2 ? names.join("") : `${names.slice(0, -1).join(", ")} and ${names[names.length - 1]}`;

/** An Excel workbook that is open: the engine that calculates it, and where the user is in it. */
export class OpenSheet implements OfficeDocument {
  readonly kind = "xlsx";
  readonly book: Workbook;
  readonly sheets: Signal<NativeWorkbookSheet[]>;
  readonly sheetId: Signal<number>;
  /** Moves with every change of the workbook. */
  readonly version = signal(0);
  readonly draft = signal<CellDraft | null>(null);
  /** Where the caret is in the text of the draft. */
  readonly caret = signal(0);
  readonly zoom = signal(1);
  /** The cells that were copied or cut, while pasting them would take their formulas along. */
  readonly copied = signal<(NativeSheetRange & { text: string }) | null>(null);
  /** The chart that is selected: Delete is for it then, not for the cells. */
  readonly chart = signal<number | null>(null);
  readonly #places = signal<ReadonlyMap<number, SheetPlace>>(new Map());
  readonly #listeners: (() => void)[] = [];

  readonly sheet: Accessor<NativeWorkbookSheet>;
  readonly columns: Accessor<SheetAxis>;
  readonly rows: Accessor<SheetAxis>;
  readonly merged: Accessor<CellRange[]>;
  /** What the cells of the sheet show. */
  readonly cells: Accessor<CellBlocks>;
  readonly selection: Accessor<SheetSelection>;
  /** Everything about the active cell. */
  readonly activeCell: Accessor<NativeCell>;

  private constructor(book: Workbook) {
    this.book = book;
    const sheets = book.sheets();
    this.sheets = signal(sheets);
    this.sheetId = signal((sheets.find((one) => !one.hidden) ?? sheets[0]).id);

    // A computed runs at once, so these wait for the workbook and its sheets.
    this.sheet = computed(() => this.sheets().find((one) => one.id === this.sheetId()) ?? this.sheets()[0]);
    this.columns = computed(() => {
      void this.version();
      return new SheetAxis(book.columnWidths(this.sheetId()), this.zoom());
    });
    this.rows = computed(() => {
      void this.version();
      return new SheetAxis(book.rowHeights(this.sheetId()), this.zoom());
    });
    this.merged = computed(() => {
      void this.version();
      return book.merged(this.sheetId());
    });
    this.cells = computed(() => {
      void this.version();
      const sheet = this.sheetId();
      return new CellBlocks((row, rows, col, cols) => book.window(sheet, row, rows, col, cols));
    });
    this.selection = computed(() => this.#place().selection);
    this.activeCell = computed(() => {
      void this.version();
      const { row, col } = this.selection().active;
      return book.cell(this.sheetId(), row, col);
    });
  }

  static async open(filePath: string): Promise<OpenSheet> {
    return new OpenSheet(await Workbook.fromFileAsync(filePath));
  }

  static async blank(): Promise<OpenSheet> {
    return new OpenSheet(await Workbook.createAsync());
  }

  /** The rows of a table as a workbook of one sheet. What the table wrote as a formula is one here, if it is right. */
  static async fromRows(rows: string[][], name: string): Promise<OpenSheet> {
    const sheetName = name.replace(/[[\]:*?/\\]/g, " ").trim().slice(0, 31).trim();
    const book = await Workbook.fromRowsAsync(rows, sheetName || null);
    const { id } = book.sheets()[0];
    rows.forEach((cells, row) =>
      cells.forEach((text, col) => {
        if (!isFormula(text)) return;
        try {
          book.setCell(id, row, col, text);
          if (book.cell(id, row, col).kind === "error") book.setCell(id, row, col, `'${text}`);
        } catch {
          // It stays the text it was.
        }
      }),
    );
    return new OpenSheet(book);
  }

  /* ── Where the user is ── */

  #place(sheet = this.sheetId()): SheetPlace {
    return this.#places().get(sheet) ?? START;
  }
  #setPlace(change: Partial<SheetPlace>): void {
    untracked(() => {
      const next = new Map(this.#places());
      next.set(this.sheetId(), { ...this.#place(), ...change });
      this.#places.set(next);
    });
  }

  scroll(): { x: number; y: number } {
    return this.#place().scroll;
  }
  scrollTo(x: number, y: number): void {
    const now = untracked(() => this.scroll());
    const next = { x: Math.max(0, Math.round(x)), y: Math.max(0, Math.round(y)) };
    if (next.x !== now.x || next.y !== now.y) this.#setPlace({ scroll: next });
  }

  /** Shows the cells a step larger or smaller. The first ones in the view stay there, on every sheet. */
  zoomBy(direction: 1 | -1): void {
    untracked(() => {
      const from = this.zoom();
      const to = Math.round(Math.min(ZOOM_MAX, Math.max(ZOOM_MIN, from + direction * 0.1)) * 10) / 10;
      const places = new Map(this.#places());
      for (const { id, frozenRows, frozenCols } of this.sheets()) {
        const place = places.get(id);
        if (!place) continue;
        const x = scrollAtZoom(this.book.columnWidths(id), frozenCols, place.scroll.x, from, to);
        const y = scrollAtZoom(this.book.rowHeights(id), frozenRows, place.scroll.y, from, to);
        places.set(id, { ...place, scroll: { x, y } });
      }
      batch(() => {
        this.zoom.set(to);
        this.#places.set(places);
      });
    });
  }

  /** The merged cells a cell is part of, or the cell itself. */
  blockAt(cell: Cell): CellRange {
    return growOverMerged(rangeOf(cell, cell), this.merged());
  }

  /** Selects from `active` to `head`, and all of the merged cells on the way. */
  select(active: Cell, head: Cell = active): void {
    untracked(() => {
      const { rowStart, colStart } = this.blockAt(active);
      const range = growOverMerged(rangeOf(active, head), this.merged());
      this.#rowStart = null;
      this.#setPlace({ selection: { active: { row: rowStart, col: colStart }, head, range } });
    });
  }

  selectRange(range: CellRange): void {
    this.#rowStart = null;
    this.#setPlace({
      selection: {
        active: { row: range.rowStart, col: range.colStart },
        head: { row: range.rowEnd, col: range.colEnd },
        range,
      },
    });
  }

  /** Where a step in a direction leads, over hidden and merged cells, or with `toEnd` to the end of the cells in use. */
  #stepFrom(cell: Cell, rows: number, cols: number, toEnd: boolean): Cell {
    const block = this.blockAt(cell);
    const direction = rows + cols > 0 ? 1 : -1;
    const isDown = rows !== 0;
    const axis = isDown ? this.rows() : this.columns();
    const count = isDown ? ROW_COUNT : COL_COUNT;
    const place = (index: number): Cell => (isDown ? { row: index, col: cell.col } : { row: cell.row, col: index });
    const step = (index: number) => axis.step(index, direction, count);
    const from = isDown ? (direction > 0 ? block.rowEnd : block.rowStart) : direction > 0 ? block.colEnd : block.colStart;
    const next = step(from);
    if (!toEnd) return place(next);

    const { usedRows, usedCols } = this.sheet();
    const used = isDown ? usedRows : usedCols;
    const isFilled = (index: number) => {
      const { row, col } = place(index);
      return this.cells().text(row, col) !== "";
    };
    // From inside a run of filled cells to its end; otherwise to the next filled cell.
    const isInRun = isFilled(isDown ? block.rowStart : block.colStart) && isFilled(next);
    let index = next;
    for (;;) {
      if (direction > 0 && index >= used) return place(isInRun ? index : count - 1);
      const after = step(index);
      if (isInRun ? !isFilled(after) || after === index : isFilled(index) || after === index) return place(index);
      index = after;
    }
  }

  /** Moves the selection a step, or its corner with `extend`. */
  move(rows: number, cols: number, how: { extend?: boolean; toEnd?: boolean } = {}): void {
    untracked(() => {
      const { active, head } = this.selection();
      if (how.extend) this.select(active, this.#stepFrom(head, rows, cols, how.toEnd === true));
      else this.select(this.#stepFrom(active, rows, cols, how.toEnd === true));
    });
  }

  /** Where the row began that the user is filling with Tab: Return goes on under it. */
  #rowStart: number | null = null;

  /** Goes on after a cell was filled: through the selected cells, or to the next one. */
  next(rows: number, cols: number): void {
    untracked(() => {
      const { active, range, head } = this.selection();
      const block = this.blockAt(active);
      const isOne = block.rowEnd >= range.rowEnd && block.colEnd >= range.colEnd && block.rowStart <= range.rowStart && block.colStart <= range.colStart;
      if (!isOne) {
        const height = range.rowEnd - range.rowStart + 1;
        const width = range.colEnd - range.colStart + 1;
        const row = active.row - range.rowStart;
        const col = active.col - range.colStart;
        const count = height * width;
        const place = ((cols !== 0 ? row * width + col : col * height + row) + rows + cols + count) % count;
        const next =
          cols !== 0 ? { row: Math.floor(place / width), col: place % width } : { row: place % height, col: Math.floor(place / height) };
        this.#setPlace({
          selection: { active: { row: range.rowStart + next.row, col: range.colStart + next.col }, head, range },
        });
        return;
      }
      const rowStart = cols > 0 ? (this.#rowStart ?? active.col) : null;
      if (rows > 0 && this.#rowStart !== null) this.select(this.#stepFrom({ row: active.row, col: this.#rowStart }, rows, 0, false));
      else this.select(this.#stepFrom(active, rows, cols, false));
      this.#rowStart = rowStart;
    });
  }

  showSheet(id: number): void {
    if (untracked(this.sheets).some((one) => one.id === id && !one.hidden)) this.sheetId.set(id);
  }

  goTo(place: NativeSheetRange | null): void {
    if (!place) return;
    batch(() => {
      this.showSheet(place.sheet);
      // A hidden sheet is not shown.
      if (untracked(this.sheetId) === place.sheet) this.selectRange(place.range);
    });
  }

  /* ── Changes ── */

  /** Changes the workbook. What it does not allow is told to the user, and changes nothing. */
  change<T>(work: (book: Workbook, sheet: number) => T): T | undefined {
    try {
      const before = this.book.revision;
      const result = work(this.book, untracked(this.sheetId));
      if (this.book.revision !== before) this.#changed();
      return result;
    } catch (error) {
      showToast("This can't be done", {
        description: error instanceof Error ? error.message : String(error),
        tone: "warning",
      });
      return undefined;
    }
  }

  undo(): void {
    if (this.book.canUndo) this.goTo(this.change((book) => book.undo()) ?? null);
  }
  redo(): void {
    if (this.book.canRedo) this.goTo(this.change((book) => book.redo()) ?? null);
  }

  #changed(): void {
    batch(() => {
      const sheets = this.book.sheets();
      this.sheets.set(sheets);
      if (!sheets.some((one) => one.id === untracked(this.sheetId) && !one.hidden)) {
        this.sheetId.set((sheets.find((one) => !one.hidden) ?? sheets[0]).id);
      }
      this.version.set(this.book.revision);
    });
    for (const listener of this.#listeners) listener();
  }

  /* ── Editing a cell ── */

  /** Starts to edit the active cell: with `text` in place of what is there, or with what is there. */
  edit(place: "cell" | "bar", text?: string): void {
    untracked(() => {
      const { row, col } = this.selection().active;
      const typed = text ?? this.activeCell().input;
      this.chart.set(null);
      this.caret.set(typed.length);
      this.draft.set({ sheet: this.sheetId(), row, col, text: typed, place, isNew: text !== undefined, pointed: null });
    });
  }

  /** What the user typed so far. */
  type(text: string): void {
    const draft = untracked(this.draft);
    if (!draft) return;
    // Up to where the text is as it was before: the field tells the exact place a moment later.
    let same = 0;
    const most = Math.min(text.length, draft.text.length);
    while (same < most && text[text.length - 1 - same] === draft.text[draft.text.length - 1 - same]) same++;
    this.caret.set(text.length - (text.length > draft.text.length ? Math.min(same, draft.text.length) : same));
    this.draft.set({ ...draft, text, pointed: null });
  }

  /** Whether pointing at a cell names it in the formula that is being typed. */
  canPoint(): boolean {
    const draft = this.draft();
    return draft !== null && (draft.pointed !== null || takesReference(draft.text, this.caret()));
  }

  /** Names cells in the formula that is being typed, in place of those pointed at before. */
  point(active: Cell, head: Cell = active): void {
    untracked(() => {
      const draft = this.draft();
      if (!draft) return;
      const start = draft.pointed?.start ?? this.caret();
      const end = draft.pointed?.end ?? start;
      const range = growOverMerged(rangeOf(active, head), this.merged());
      const name = cellReference(range, this.sheetId() === draft.sheet ? null : this.sheet().name);
      this.caret.set(start + name.length);
      this.draft.set({
        ...draft,
        text: draft.text.slice(0, start) + name + draft.text.slice(end),
        pointed: { start, end: start + name.length, active, head },
      });
    });
  }

  /** Points at the cell beside the one pointed at, or beside the one that is edited. */
  movePoint(rows: number, cols: number, how: { extend?: boolean; toEnd?: boolean } = {}): void {
    untracked(() => {
      const draft = this.draft();
      if (!draft) return;
      const { active, head } = draft.pointed ?? { active: draft, head: draft };
      const next = this.#stepFrom(how.extend ? head : active, rows, cols, how.toEnd === true);
      if (how.extend) this.point({ row: active.row, col: active.col }, next);
      else this.point(next);
    });
  }

  /** Puts what was typed into the cell, or `everywhere` into all that are selected. False when the workbook does not take it: the user goes on typing. */
  commit(everywhere = false): boolean {
    const draft = untracked(this.draft);
    if (!draft) return true;
    const { sheet, row, col } = draft;
    const text = closeBrackets(draft.text);
    const isDone = this.change((book) => {
      if (everywhere) book.setRange(sheet, untracked(() => this.#place(sheet)).selection.range, row, col, text);
      else if (draft.isNew || text !== book.cell(sheet, row, col).input) book.setCell(sheet, row, col, text);
      return true;
    });
    if (isDone) this.#leave(draft);
    return isDone === true;
  }

  cancel(): void {
    const draft = untracked(this.draft);
    if (draft) this.#leave(draft);
  }

  /** Back to the sheet of the cell: the user may have gone to another one for its cells. */
  #leave(draft: CellDraft): void {
    batch(() => {
      this.draft.set(null);
      this.showSheet(draft.sheet);
    });
  }

  /** Changes the workbook after what is being typed is in its cell. */
  act<T>(work: (book: Workbook, sheet: number, range: CellRange) => T): T | undefined {
    if (!this.commit()) return undefined;
    return this.change((book, sheet) => work(book, sheet, untracked(() => this.selection().range)));
  }

  /* ── The file ── */

  async save(filePath: string): Promise<void> {
    this.commit();
    await this.book.saveToFileAsync(filePath, untracked(this.sheetId));
  }

  async exportPdf(filePath: string): Promise<number> {
    this.commit();
    const { bytes, missingCharacters } = await this.book.exportPdfToFileAsync(filePath, untracked(this.sheetId));
    if (missingCharacters > 0) {
      showToast("Some characters are missing in the PDF", {
        description: "Its fonts do not have them. They show as question marks.",
        tone: "warning",
      });
    }
    return bytes;
  }

  searchText(): string {
    // A search result leads to a line, and `placeOfLine` finds its cell.
    return "";
  }

  losses(filePath: string): string[] {
    const names = this.book.losses(filePath);
    return names.length > 0 ? [`The new file would not have ${listed(names)}.`] : [];
  }

  /** What the file has that is not shown and stays in it, as a sentence. */
  notes(): string | null {
    const names = this.book.unseen();
    return names.length > 0 ? `This file has ${listed(names)}. They are not shown here and stay in the file.` : null;
  }

  onChange(listener: () => void): void {
    this.#listeners.push(listener);
  }

  dispose(): void {
    this.#listeners.length = 0;
    this.book.dispose();
  }
}
