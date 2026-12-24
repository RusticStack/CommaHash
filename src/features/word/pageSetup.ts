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

const inCentimeters = (points: number) => String(Math.round((points / 72) * 254) / 100);

/** The margins of a page as the user reads and types them. */
export function typedMargins(page: Margins): Sides<string> {
  return {
    top: inCentimeters(page.marginTop),
    bottom: inCentimeters(page.marginBottom),
    left: inCentimeters(page.marginLeft),
    right: inCentimeters(page.marginRight),
  };
}

/** Margins typed in centimeters (with a point or a comma), or why they do not work on the page. */
export function marginsFrom(typed: Sides<string>, page: Paper & Margins): { margins: Margins | null; error: string | null } {
  const shown = typedMargins(page);
  const points = (side: keyof Sides<string>, own: number) => {
    // One left as it was stays exactly that, also when the text of the file reaches over the edge.
    if (typed[side] === shown[side]) return own;
    return /^\s*\d+([.,]\d+)?\s*$/.test(typed[side]) ? (Number(typed[side].replace(",", ".")) / 2.54) * 72 : Number.NaN;
  };
  const top = points("top", page.marginTop);
  const bottom = points("bottom", page.marginBottom);
  const left = points("left", page.marginLeft);
  const right = points("right", page.marginRight);
  if ([top, bottom, left, right].some(Number.isNaN)) return { margins: null, error: "Enter the margins as numbers" };
  // An inch is what a line of text needs at least.
  if (left + right > page.widthPt - 72 || top + bottom > page.heightPt - 72) {
    return { margins: null, error: "These margins leave no room for text" };
  }
  return { margins: { marginTop: top, marginBottom: bottom, marginLeft: left, marginRight: right }, error: null };
}
