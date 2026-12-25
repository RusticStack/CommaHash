import type { NativeWordStyle } from "commahash-native";
import type { RichNodeJSON } from "nsh/base";
import type { PageBox, Pagination } from "./paginate";
import { paragraphLook, SCREEN_PER_PRINT, styleOf, type Room, type WordStyles } from "./wordLook";

export interface BlockBox {
  y: number;
  height: number;
}

/** A page where the editor shows it. */
export interface ShownPage extends PageBox {
  index: number;
}

/** The lines and padding of a table's cells, and what stands for a page break or a part kept as it is. */
const CELL_PADDING = 14;
const ROW_LINE = 1;
const PAGE_BREAK_HEIGHT = 24;
const KEPT_HEIGHT = 44;

interface GuessedSize {
  height: number;
  above: number;
}

/**
 * About how tall the blocks of a document are on a page this wide, by their text, with the space above and below them:
 * for those that the editor has not laid out.
 */
export function guessHeights(doc: RichNodeJSON, styles: WordStyles, width: number): number[] {
  /** A letter is about half as wide as it is tall. */
  const linesOf = (node: RichNodeJSON, room: number, size: number): number => {
    let lines = 1;
    let used = 0;
    for (const inline of node.content ?? []) {
      if (inline.type === "hardBreak") {
        lines += 1;
        used = 0;
        continue;
      }
      used += (inline.text?.length ?? 0) * size * 0.47;
      if (used > room) {
        lines += Math.floor(used / room);
        used %= room;
      }
    }
    return lines;
  };
  /** The heights of some blocks below each other. The room under the last one is not in it. */
  const stack = (nodes: RichNodeJSON[], room: number): { sizes: GuessedSize[]; end: number } => {
    let below = 0;
    let last: NativeWordStyle | null = null;
    const sizes = nodes.map((node): GuessedSize => {
      if (node.type === "paragraph" || node.type === "heading") {
        const style = styleOf(styles, node);
        const look = paragraphLook(styles, node, style);
        // Paragraphs of one style can have no room between them.
        const isClose = style.contextualSpacing && last?.id === style.id && last.kind === style.kind;
        last = style;
        const free = Math.max(24, room - look.marginLeft);
        const images = (node.content ?? []).filter((inline) => inline.type === "image");
        const tallest = Math.max(0, ...images.map(({ attrs }) => Number(attrs?.height) || 0));
        const lines = linesOf(node, free, look.fontSize);
        const above = isClose ? 0 : Math.max(look.marginTop, below);
        below = look.marginBottom;
        return { height: Math.max(tallest, lines * look.lineHeight * look.fontSize), above };
      }
      const size = { height: 0, above: below };
      below = 0;
      last = null;
      if (node.type === "table") {
        for (const row of node.content ?? []) {
          const cells = row.content ?? [];
          const each = room / Math.max(1, cells.length) - CELL_PADDING;
          size.height += Math.max(20, ...cells.map((cell) => total(cell.content ?? [], each))) + ROW_LINE;
        }
      } else if (node.type === "pageBreak") size.height = PAGE_BREAK_HEIGHT;
      else if (node.content) size.height = total(node.content, room - (node.type.endsWith("List") ? 36 * SCREEN_PER_PRINT : 0));
      else size.height = Number(node.attrs?.height) || KEPT_HEIGHT;
      return size;
    });
    return { sizes, end: below };
  };
  const total = (nodes: RichNodeJSON[], room: number): number => {
    const { sizes, end } = stack(nodes, room);
    return sizes.reduce((sum, { height, above }) => sum + height + above, end);
  };
  // The space between two blocks counts to the upper one here.
  const { sizes, end } = stack(doc.content ?? [], width);
  return sizes.map(({ height, above }, i) => height + (i === 0 ? above : 0) + (sizes[i + 1]?.above ?? end));
}

const holdsText = (type: string | undefined) => type === "paragraph" || type === "heading" || !!type?.endsWith("List");

/**
 * Where the room goes that pages add above the blocks of a long document: inside a block, so that it counts to its
 * height. That is how the editor keeps the place of the blocks it does not lay out; room between them it does not know.
 * The lines of a table lie around all that is in it, so the block before takes its room.
 */
export function roomsOf(types: readonly string[], shifts: readonly number[]): Room[] {
  const rooms = types.map((): Room => ({}));
  shifts.forEach((shift, i) => {
    if (!shift || !rooms[i]) return;
    if (holdsText(types[i])) rooms[i].top = shift;
    else if (holdsText(types[i - 1])) rooms[i - 1].bottom = shift;
    else rooms[i].above = shift;
  });
  return rooms;
}

/** How far the room above a block may be from what it should be, for the two to lie as the editor has them now. */
const LOOSE = 40;
/** The editor mounts blocks in steps of so many. */
const MOUNT_STEP = 16;

/**
 * The blocks around a place that are laid out now. A long document has only the blocks near the window, and what it says
 * of the others is where they were when they last were near. Those that are there now follow each other without a break,
 * and start below as much room as the editor keeps for the ones before them. The first block starts at `first`.
 */
export function laidOutRun(
  count: number,
  boxAt: (index: number) => BlockBox | null,
  aboveAt: (index: number) => number,
  middle: number,
  first: number,
): { from: number; to: number } | null {
  const follows = (index: number) => {
    const [before, box] = [boxAt(index - 1), boxAt(index)];
    if (!before || !box) return false;
    const above = box.y - before.y - before.height;
    return above > -2 && above < aboveAt(index) + LOOSE;
  };
  const runs: { from: number; to: number }[] = [];
  const runAt = (index: number) => {
    let [from, to] = [index, index + 1];
    while (from > 0 && follows(from)) from--;
    while (to < count && follows(to)) to++;
    runs.push({ from, to });
    return to;
  };
  for (let i = 0; i < count; i++) {
    const box = boxAt(i);
    if (!box || box.y > middle) continue;
    const end = i + 1 < count && follows(i + 1) ? boxAt(i + 1)!.y : box.y + box.height;
    if (middle < end) i = runAt(i) - 1;
  }
  // Above the first block, below the last one, or in the room between two that are not laid out yet.
  if (runs.length === 0) {
    const [start, last] = [boxAt(0), boxAt(count - 1)];
    if (start && middle < start.y) runAt(0);
    else if (last && middle > last.y) runAt(count - 1);
  }
  if (runs.length < 2) return runs[0] ?? null;

  let [heights, known] = [0, 0];
  for (let i = 0; i < count; i++) {
    const box = boxAt(i);
    if (box) [heights, known] = [heights + box.height, known + 1];
  }
  /** How far a run is from where the room kept for the blocks before it ends. */
  const error = ({ from, to }: { from: number; to: number }) => {
    const start = Math.min(to - 1, Math.ceil(from / MOUNT_STEP) * MOUNT_STEP);
    let [gaps, pairs] = [0, 0];
    for (let i = from + 1; i < to; i++) {
      const [before, box] = [boxAt(i - 1), boxAt(i)];
      const gap = box!.y - before!.y - before!.height;
      if (gap >= 0 && gap < 200) [gaps, pairs] = [gaps + gap, pairs + 1];
    }
    let kept = 0;
    for (let i = 0; i < start; i++) kept += (boxAt(i)?.height ?? heights / known) + gaps / Math.max(1, pairs);
    return Math.abs(boxAt(start)!.y - first - kept);
  };
  return runs.reduce((best, run) => (error(run) < error(best) ? run : best));
}

/** The pages of a long document near the window, where its blocks that are laid out have them. `above` is the top margin. */
export function shownPages(
  { pages, starts }: Pagination,
  run: { from: number; to: number },
  boxAt: (index: number) => BlockBox | null,
  above: number,
  gap: number,
): ShownPage[] {
  const shown: ShownPage[] = [];
  const topOf = (page: number): number | null => {
    if (page === 0 && run.from === 0) return 0;
    const start = starts[page];
    const box = start !== undefined && start >= run.from && start < run.to ? boxAt(start) : null;
    return box && box.y - above;
  };
  pages.forEach(({ height }, index) => {
    const next = topOf(index + 1);
    const top = topOf(index) ?? (next === null ? null : next - gap - height);
    if (top !== null) shown.push({ index, top, height });
  });
  // One page can be longer than what is laid out.
  if (shown.length === 0) {
    const after = starts.findIndex((start) => start > run.from);
    const index = (after < 0 ? pages.length : after) - 1;
    shown.push({ index, top: boxAt(run.from)!.y - above, height: pages[index].height });
  }
  return shown;
}
