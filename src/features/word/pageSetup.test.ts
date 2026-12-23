import { expect, test } from "nsh/test";
import { marginsFrom, orient, PAPERS, paperOf } from "./pageSetup";

test("a page is known by its paper, either way up", () => {
  const a4 = PAPERS[0];
  expect(paperOf({ widthPt: 595, heightPt: 842 })?.name).toBe("A4");
  expect(paperOf(orient(a4, true))?.name).toBe("A4");
  expect(orient(orient(a4, true), false)).toEqual({ widthPt: a4.widthPt, heightPt: a4.heightPt });
  expect(paperOf({ widthPt: 300, heightPt: 300 })).toBe(undefined);
});

test("margins are read in centimeters, with a point or a comma", () => {
  const all = (value: string) => ({ top: value, bottom: value, left: value, right: value });
  expect(Math.round(marginsFrom(all("2,54"), PAPERS[0]).margins!.marginLeft)).toBe(72);
  expect(marginsFrom(all("2.54"), PAPERS[0])).toEqual(marginsFrom(all("2,54"), PAPERS[0]));
  expect(marginsFrom({ ...all("2"), top: "" }, PAPERS[0])).toEqual({ margins: null, error: "Enter the margins as numbers" });
  expect(marginsFrom(all("10"), PAPERS[0]).error).toBe("These margins leave no room for text");
});
