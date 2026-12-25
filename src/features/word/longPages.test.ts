import { WordDocument } from "commahash-native";
import type { RichNodeJSON } from "nsh/base";
import { expect, test } from "nsh/test";
import { guessHeights, laidOutRun, roomsOf, shownPages, type BlockBox } from "./longPages";
import { paginate } from "./paginate";
import { indexStyles } from "./wordLook";
import { fitNumbers } from "./WordPages";

/** Blocks 20 tall with 10 between them, the first of them at `y`. */
const run = (y: number, count: number): BlockBox[] => Array.from({ length: count }, (_, i) => ({ y: y + i * 30, height: 20 }));

test("the blocks near the window are told from those that were there before", () => {
  const boxes: (BlockBox | null)[] = [...run(100, 32), ...Array(32).fill(null), ...run(100 + 64 * 30, 32), ...Array(32).fill(null)];
  const find = (middle: number) => laidOutRun(boxes.length, (i) => boxes[i] ?? null, () => 10, middle, 100);
  expect(find(500)).toEqual({ from: 0, to: 32 });
  expect(find(100 + 70 * 30)).toEqual({ from: 64, to: 96 });
  // Between two blocks, above the first one, and where nothing is.
  expect(find(125)).toEqual({ from: 0, to: 32 });
  expect(find(0)).toEqual({ from: 0, to: 32 });
  expect(find(1500)).toBe(null);

  // The first blocks were laid out where others are now: these start where the room kept for the ones before them ends.
  boxes.splice(0, 32, ...run(100 + 64 * 30, 32));
  expect(find(100 + 70 * 30)).toEqual({ from: 64, to: 96 });
});

test("pages show where the blocks that start them are", () => {
  const boxes = run(100, 40);
  const flow = Array.from({ length: 40 }, (_, i) => ({ top: i * 30, bottom: i * 30 + 20 }));
  const pagination = paginate(flow, 290, 60);
  expect(pagination.starts).toEqual([0, 10, 20, 30]);
  // Only the blocks 15 to 34 are laid out, 1000 further down than was thought.
  const boxAt = (i: number) => (i >= 15 && i < 35 ? { ...boxes[i], y: boxes[i].y + 1000 } : null);
  expect(shownPages(pagination, { from: 15, to: 35 }, boxAt, 100, 60)).toEqual([
    { index: 1, top: 1600 - 60 - 290, height: 290 },
    { index: 2, top: 1600, height: 290 },
    { index: 3, top: 1900, height: 290 },
  ]);
  // One page can be longer than what is laid out.
  expect(shownPages(pagination, { from: 22, to: 25 }, (i) => boxes[i], 100, 60)).toEqual([{ index: 2, top: 660, height: 290 }]);
});

test("a block that is not laid out is about as tall as its text", async () => {
  const styles = indexStyles((await WordDocument.createAsync()).styles());
  const line = (text: string) => ({ type: "paragraph", content: [{ type: "text", text }] }) as RichNodeJSON;
  const table = { type: "table", content: [{ type: "tableRow", content: [{ type: "tableCell", content: [line("a")] }] }] } as RichNodeJSON;
  const doc = { type: "doc", content: [line("short"), line("word ".repeat(200)), table, { type: "pageBreak" }] } as RichNodeJSON;
  const [short, long, cell, pageBreak] = guessHeights(doc, styles, 600);
  expect(short).toBeGreaterThan(10);
  expect(Math.round(long / short)).toBeGreaterThan(4);
  expect(Math.round(long / short)).toBeLessThan(14);
  expect(cell).toBeGreaterThan(short);
  expect(pageBreak).toBe(24);
});

test("the room of a page goes into a block, not between two", () => {
  expect(roomsOf(["paragraph", "bulletList", "table", "table", "heading"], [0, 5, 6, 7, 8])).toEqual([
    {},
    { top: 5, bottom: 6 },
    {},
    { above: 7 },
    { top: 8 },
  ]);
});

test("numbers stay with their headings until a change is numbered", () => {
  expect(fitNumbers(["1", "2", "3"], 3, 1)).toEqual(["1", "2", "3"]);
  expect(fitNumbers(["1", "2", "3"], 4, 1)).toEqual(["1", "", "2", "3"]);
  expect(fitNumbers(["1", "2", "3"], 2, 1)).toEqual(["1", "3"]);
  expect(fitNumbers(["1", "2"], 0, 0)).toEqual([]);
  expect(fitNumbers([], 2, 1)).toEqual(["", ""]);
});
