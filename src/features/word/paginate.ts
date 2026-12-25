/** A block of the document as it lies without any pages: one below the other. */
export interface FlowBlock {
  top: number;
  bottom: number;
  /** It starts a page, whatever room is left on the one before. */
  startsPage?: boolean;
}

export interface PageBox {
  /** Where the page's text starts, in the document's points. */
  top: number;
  /** How tall the room for text is: a page's, or more when one block needs it. */
  height: number;
}

export interface Pagination {
  /** The room to add above each block, so that it starts where its page does. */
  shifts: number[];
  pages: PageBox[];
  /** The first block of each page. */
  starts: number[];
  /** What is left free at the end of the last page. */
  rest: number;
}

/**
 * Lays blocks on pages. A block that does not fit in what is left of a page goes to the next one whole; one taller
 * than a page makes its page taller. `gap` is what lies between the text of two pages: their margins and the desk.
 */
export function paginate(blocks: FlowBlock[], pageHeight: number, gap: number): Pagination {
  const shifts: number[] = [];
  const pages: PageBox[] = [{ top: 0, height: pageHeight }];
  const starts = [0];
  let shift = 0;
  let isEmpty = true;
  let end = 0;
  for (const [index, { top, bottom, startsPage }] of blocks.entries()) {
    let page = pages[pages.length - 1];
    const overflows = bottom + shift > page.top + page.height + 0.5;
    let added = 0;
    if (!isEmpty && (startsPage || overflows)) {
      page = { top: page.top + page.height + gap, height: pageHeight };
      pages.push(page);
      starts.push(index);
      added = Math.max(0, page.top - (top + shift));
      shift += added;
    }
    shifts.push(added);
    page.height = Math.max(page.height, bottom + shift - page.top);
    isEmpty = false;
    end = bottom + shift - page.top;
  }
  return { shifts, pages, starts, rest: pages[pages.length - 1].height - end };
}

/** The page a place of the document is on, from 0. */
export function pageAt(pages: PageBox[], y: number): number {
  const after = pages.findIndex((page) => page.top > y);
  return after < 0 ? pages.length - 1 : Math.max(0, after - 1);
}
