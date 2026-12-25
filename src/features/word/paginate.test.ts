import { expect, test } from "nsh/test";
import { pageAt, paginate, type FlowBlock } from "./paginate";

/** Blocks of these heights, one right below the other. */
const flow = (...heights: number[]): FlowBlock[] => {
  let top = 0;
  return heights.map((height) => ({ top, bottom: (top += height) }));
};

test("a block that does not fit goes to the next page whole", () => {
  const { shifts, pages } = paginate(flow(40, 40, 40, 10), 100, 30);
  // The third would end at 120: it starts the second page, at 130.
  expect(shifts).toEqual([0, 0, 50, 0]);
  expect(pages).toEqual([
    { top: 0, height: 100 },
    { top: 130, height: 100 },
  ]);
});

test("a page break starts a page, but none before the first block", () => {
  const blocks = flow(20, 20);
  blocks[0].startsPage = true;
  blocks[1].startsPage = true;
  expect(paginate(blocks, 100, 30)).toEqual({
    shifts: [0, 110],
    starts: [0, 1],
    rest: 80,
    pages: [
      { top: 0, height: 100 },
      { top: 130, height: 100 },
    ],
  });
});

test("a block taller than a page makes its page taller", () => {
  const { shifts, pages } = paginate(flow(20, 250, 20), 100, 30);
  expect(shifts).toEqual([0, 110, 30]);
  expect(pages).toEqual([
    { top: 0, height: 100 },
    { top: 130, height: 250 },
    { top: 410, height: 100 },
  ]);
});

test("an empty document has one page, and every place is on one", () => {
  const { pages } = paginate([], 100, 30);
  expect(pages.length).toBe(1);
  const three = paginate(flow(90, 90, 90), 100, 30).pages;
  expect([-5, 0, 99, 129, 130, 259, 260, 9999].map((y) => pageAt(three, y))).toEqual([0, 0, 0, 0, 1, 1, 2, 2]);
});
