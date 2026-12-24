/** As many as an .xlsx sheet has. */
export const ROW_COUNT = 1_048_576;
export const COL_COUNT = 16_384;

/** The sizes of a sheet's columns or rows: most have the usual one, and spans of them their own. */
interface AxisSizes {
  usual: number;
  /** In order, without overlaps; both ends included. A size of 0 hides them. */
  spans: { first: number; last: number; size: number }[];
}

/** Where the columns (or rows) of a sheet lie, one after the other from 0, at a zoom. */
export class SheetAxis {
  readonly #usual: number;
  readonly #spans: { first: number; last: number; size: number; start: number }[];

  constructor(sizes: AxisSizes, zoom: number) {
    // Whole points: lines between cells stay sharp, and what is drawn agrees with what is pressed.
    const scaled = (size: number) => (size <= 0 ? 0 : Math.max(1, Math.round(size * zoom)));
    this.#usual = scaled(sizes.usual);
    let start = 0;
    let next = 0;
    this.#spans = sizes.spans.map(({ first, last, size }) => {
      start += (first - next) * this.#usual;
      const span = { first, last, size: scaled(size), start };
      start += (last - first + 1) * span.size;
      next = last + 1;
      return span;
    });
  }

  /** The last span that starts at or before what `isAfter` rules out. */
  #spanBefore(isAfter: (span: { first: number; start: number }) => boolean) {
    let low = 0;
    let high = this.#spans.length;
    while (low < high) {
      const middle = (low + high) >> 1;
      if (isAfter(this.#spans[middle])) high = middle;
      else low = middle + 1;
    }
    return low > 0 ? this.#spans[low - 1] : undefined;
  }

  sizeOf(index: number): number {
    const span = this.#spanBefore(({ first }) => first > index);
    return span && index <= span.last ? span.size : this.#usual;
  }

  /** Where one starts. */
  startOf(index: number): number {
    const span = this.#spanBefore(({ first }) => first > index);
    if (!span) return index * this.#usual;
    if (index <= span.last) return span.start + (index - span.first) * span.size;
    return span.start + (span.last - span.first + 1) * span.size + (index - span.last - 1) * this.#usual;
  }

  endOf(index: number): number {
    return this.startOf(index) + this.sizeOf(index);
  }

  /** Which one is at a place; a hidden one never is. */
  at(place: number): number {
    if (place <= 0) return this.#firstShown(0);
    const span = this.#spanBefore(({ start }) => start > place);
    if (!span) return this.#usual > 0 ? Math.floor(place / this.#usual) : 0;
    const end = span.start + (span.last - span.first + 1) * span.size;
    if (place < end) return span.first + Math.floor((place - span.start) / span.size);
    return span.last + 1 + (this.#usual > 0 ? Math.floor((place - end) / this.#usual) : 0);
  }

  #firstShown(index: number): number {
    let shown = index;
    for (const span of this.#spans) if (span.first <= shown && shown <= span.last && span.size === 0) shown = span.last + 1;
    return shown;
  }

  /** The hidden ones around one, or nothing when it shows. Files hide thousands at once: those are stepped over together. */
  #hiddenAt(index: number): { first: number; last: number } | undefined {
    const span = this.#spanBefore(({ first }) => first > index);
    return span && index <= span.last && span.size === 0 ? span : undefined;
  }

  /** The next one in a direction that is not hidden, or `index` when there is none before the sheet's edge. */
  step(index: number, direction: 1 | -1, count: number): number {
    let next = index + direction;
    for (let hidden = this.#hiddenAt(next); hidden; hidden = this.#hiddenAt(next)) {
      next = direction > 0 ? hidden.last + 1 : hidden.first - 1;
    }
    return next >= 0 && next < count ? next : index;
  }

  /** Those from one to another that are not hidden. */
  shown({ first, last }: { first: number; last: number }): number[] {
    const shown: number[] = [];
    for (let index = first; index <= last; index++) {
      const hidden = this.#hiddenAt(index);
      if (hidden) index = hidden.last;
      else shown.push(index);
    }
    return shown;
  }

  /** What shows between two places, with some more on both sides. */
  range(from: number, to: number, count: number, more = 0): { first: number; last: number } {
    return {
      first: Math.max(0, this.at(from) - more),
      last: Math.min(count - 1, this.at(Math.max(from, to - 1)) + more),
    };
  }
}

/** How far to scroll at another zoom for the view to start at the same cell. The frozen ones before it do not scroll. */
export function scrollAtZoom(sizes: AxisSizes, frozen: number, scroll: number, from: number, to: number): number {
  const before = new SheetAxis(sizes, from);
  const after = new SheetAxis(sizes, to);
  const place = before.startOf(frozen) + scroll;
  const first = before.at(place);
  const part = (place - before.startOf(first)) / Math.max(1, before.sizeOf(first));
  return Math.round(after.startOf(first) + part * after.sizeOf(first)) - after.startOf(frozen);
}

/** The letters of a column: A, B, …, Z, AA. */
export function columnName(index: number): string {
  let name = "";
  for (let rest = index + 1; rest > 0; rest = Math.floor((rest - 1) / 26)) {
    name = String.fromCharCode(65 + ((rest - 1) % 26)) + name;
  }
  return name;
}

export interface CellRange {
  rowStart: number;
  colStart: number;
  rowEnd: number;
  colEnd: number;
}

export const isWholeColumns = ({ rowStart, rowEnd }: CellRange): boolean => rowStart === 0 && rowEnd >= ROW_COUNT - 1;
export const isWholeRows = ({ colStart, colEnd }: CellRange): boolean => colStart === 0 && colEnd >= COL_COUNT - 1;

/** The range between two cells, whichever comes first. */
export function rangeOf(a: { row: number; col: number }, b: { row: number; col: number }): CellRange {
  return {
    rowStart: Math.min(a.row, b.row),
    colStart: Math.min(a.col, b.col),
    rowEnd: Math.max(a.row, b.row),
    colEnd: Math.max(a.col, b.col),
  };
}

/** A range grown until no merged cell is cut by its edge. */
export function growOverMerged(range: CellRange, merged: CellRange[]): CellRange {
  let grown = range;
  for (let hasGrown = true; hasGrown; ) {
    hasGrown = false;
    for (const one of merged) {
      const touches =
        one.rowStart <= grown.rowEnd && one.rowEnd >= grown.rowStart && one.colStart <= grown.colEnd && one.colEnd >= grown.colStart;
      const isInside =
        one.rowStart >= grown.rowStart && one.rowEnd <= grown.rowEnd && one.colStart >= grown.colStart && one.colEnd <= grown.colEnd;
      if (!touches || isInside) continue;
      grown = {
        rowStart: Math.min(grown.rowStart, one.rowStart),
        colStart: Math.min(grown.colStart, one.colStart),
        rowEnd: Math.max(grown.rowEnd, one.rowEnd),
        colEnd: Math.max(grown.colEnd, one.colEnd),
      };
      hasGrown = true;
    }
  }
  return grown;
}

/** How a range is called: `B2`, or `B2:D9`. */
export function rangeName({ rowStart, colStart, rowEnd, colEnd }: CellRange): string {
  const first = `${columnName(colStart)}${rowStart + 1}`;
  return rowStart === rowEnd && colStart === colEnd ? first : `${first}:${columnName(colEnd)}${rowEnd + 1}`;
}

/** The range a name typed by the user means (`b2`, `B2:D9`), or null when it is no place of a sheet. */
export function parseRange(name: string): CellRange | null {
  const cell = (text: string) => {
    const [, letters, digits] = /^\$?([a-z]{1,3})\$?([1-9]\d{0,6})$/i.exec(text.trim()) ?? [];
    if (!letters) return null;
    const col = [...letters.toUpperCase()].reduce((sum, letter) => sum * 26 + letter.charCodeAt(0) - 64, 0) - 1;
    const row = Number(digits) - 1;
    return col < COL_COUNT && row < ROW_COUNT ? { row, col } : null;
  };
  const [a, b, ...rest] = name.split(":").map(cell);
  return a && b !== null && rest.length === 0 ? rangeOf(a, b ?? a) : null;
}
