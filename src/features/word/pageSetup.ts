import type { NativeWordPage } from "commahash-native";

export interface Paper {
  widthPt: number;
  heightPt: number;
}

/** The papers people print on, upright, in points. */
export const PAPERS: (Paper & { name: string })[] = [
  { name: "A4", widthPt: 595.3, heightPt: 841.9 },
  { name: "Letter", widthPt: 612, heightPt: 792 },
  { name: "Legal", widthPt: 612, heightPt: 1008 },
  { name: "A3", widthPt: 841.9, heightPt: 1190.55 },
  { name: "A5", widthPt: 419.55, heightPt: 595.3 },
];

/** A paper turned to stand or to lie. */
export function orient({ widthPt, heightPt }: Paper, isLandscape: boolean): Paper {
  const [short, long] = widthPt < heightPt ? [widthPt, heightPt] : [heightPt, widthPt];
  return isLandscape ? { widthPt: long, heightPt: short } : { widthPt: short, heightPt: long };
}

/** Which of the papers a page is, either way up; files round their sizes differently. */
export function paperOf(page: Paper): (typeof PAPERS)[number] | undefined {
  const upright = orient(page, false);
  return PAPERS.find(
    ({ widthPt, heightPt }) => Math.abs(widthPt - upright.widthPt) < 2 && Math.abs(heightPt - upright.heightPt) < 2,
  );
}

type Sides<T> = { top: T; bottom: T; left: T; right: T };
type Margins = Pick<NativeWordPage, "marginTop" | "marginBottom" | "marginLeft" | "marginRight">;

/** Margins typed in centimeters (with a point or a comma), or why they do not work on the paper. */
export function marginsFrom(typed: Sides<string>, paper: Paper): { margins: Margins | null; error: string | null } {
  const points = (value: string) => (/^\s*\d+([.,]\d+)?\s*$/.test(value) ? (Number(value.replace(",", ".")) / 2.54) * 72 : Number.NaN);
  const [top, bottom, left, right] = [typed.top, typed.bottom, typed.left, typed.right].map(points);
  if ([top, bottom, left, right].some(Number.isNaN)) return { margins: null, error: "Enter the margins as numbers" };
  // An inch is what a line of text needs at least.
  if (left + right > paper.widthPt - 72 || top + bottom > paper.heightPt - 72) {
    return { margins: null, error: "These margins leave no room for text" };
  }
  return { margins: { marginTop: top, marginBottom: bottom, marginLeft: left, marginRight: right }, error: null };
}
