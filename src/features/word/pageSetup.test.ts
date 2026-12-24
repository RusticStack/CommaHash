import { expect, test } from "nsh/test";
import { marginsFrom, orient, PAPERS, paperOf, typedMargins } from "./pageSetup";

test("a page is known by its paper, either way up", () => {
  const a4 = PAPERS[0];
  expect(paperOf({ widthPt: 595, heightPt: 842 })?.name).toBe("A4");
  expect(paperOf(orient(a4, true))?.name).toBe("A4");
  expect(orient(orient(a4, true), false)).toEqual({ widthPt: a4.widthPt, heightPt: a4.heightPt });
  expect(paperOf({ widthPt: 300, heightPt: 300 })).toBe(undefined);
});

test("margins are read in centimeters, with a point or a comma", () => {
  const all = (value: string) => ({ top: value, bottom: value, left: value, right: value });
  const page = { ...PAPERS[0], marginTop: 50, marginBottom: 50, marginLeft: 50, marginRight: 50 };
  expect(Math.round(marginsFrom(all("2,54"), page).margins!.marginLeft)).toBe(72);
  expect(marginsFrom(all("2.54"), page)).toEqual(marginsFrom(all("2,54"), page));
  expect(marginsFrom({ ...all("2"), top: "" }, page)).toEqual({ margins: null, error: "Enter the margins as numbers" });
  expect(marginsFrom(all("10"), page).error).toBe("These margins leave no room for text");
});

test("margins left as they were do not change by a hair", () => {
  const margins = { marginTop: 70.85, marginBottom: 56.7, marginLeft: -5.4, marginRight: 85.05 };
  const page = { ...PAPERS[0], ...margins };
  expect(marginsFrom(typedMargins(page), page)).toEqual({ margins, error: null });
  expect(marginsFrom({ ...typedMargins(page), top: "2" }, page).margins).toMatchObject({ marginBottom: 56.7, marginLeft: -5.4 });
  expect(marginsFrom({ ...typedMargins(page), left: "-3" }, page).error).toBe("Enter the margins as numbers");
});
