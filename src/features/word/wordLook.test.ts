import { WordDocument } from "commahash-native";
import type { RichNodeJSON } from "nsh/base";
import { expect, test } from "nsh/test";
import { indexStyles, paragraphLook, SCREEN_PER_PRINT, wordDecorations } from "./wordLook";
import { createWordSession, WORD_LOOK } from "./wordSchema";

const line = (text: string, attrs?: object, type = "paragraph"): RichNodeJSON =>
  ({ type, ...(attrs && { attrs }), content: text ? [{ type: "text", text }] : undefined }) as RichNodeJSON;

test("a paragraph looks as its style says, and as it says itself over that", async () => {
  const styles = indexStyles((await WordDocument.createAsync()).styles());
  const normal = paragraphLook(styles, line("a"));
  expect(normal.fontSize).toBe(Math.round(styles.base.fontSizePt * SCREEN_PER_PRINT * 100) / 100);
  expect(normal.textIndent).toBe(0);

  const heading = paragraphLook(styles, line("a", { level: 1 }, "heading"));
  expect((heading.fontSize as number) > (normal.fontSize as number)).toBe(true);

  const own = paragraphLook(styles, line("a", { textAlign: "right", indentLeft: 36, indentFirst: -18, spaceAfter: 0 }));
  expect(own).toMatchObject({ textAlign: "right", marginLeft: 48, textIndent: -24, marginBottom: 0 });
});

test("every paragraph is found where the editor has it", async () => {
  const styles = indexStyles((await WordDocument.createAsync()).styles());
  const item = (...content: RichNodeJSON[]) => ({ type: "listItem", content }) as RichNodeJSON;
  const cell = (text: string, rowspan = 1) => ({ type: "tableCell", attrs: { rowspan }, content: [line(text)] }) as RichNodeJSON;
  const session = createWordSession(
    JSON.stringify({
      type: "doc",
      content: [
        line("Title", { level: 1 }, "heading"),
        line(""),
        { type: "bulletList", content: [item(line("one")), item(line("two"))] },
        { type: "pageBreak" },
        { type: "table", content: [{ type: "tableRow", content: [cell("left"), cell("right")] }] },
        // Every cell of the second row goes on from the first.
        { type: "table", content: [{ type: "tableRow", content: [cell("tall", 2)] }, { type: "tableRow" }] },
        line("end"),
      ],
    }),
  );
  const drawn = wordDecorations(session.doc, styles);
  session.setDecorations(WORD_LOOK, drawn);
  const paragraphs = drawn.filter(({ attrs }) => (attrs!.class as string).includes("leading-"));
  const found = paragraphs.map(({ from, to }) => session.textBetween(from + 1, to! - 1));
  expect(found).toEqual(["Title", "", "one", "two", "left", "right", "tall", "end"]);
});

test("two paragraphs share the larger of the spaces between them", async () => {
  const styles = indexStyles((await WordDocument.createAsync()).styles());
  const doc = {
    type: "doc",
    content: [
      line("a", { spaceBefore: 6, spaceAfter: 12 }),
      line("b", { spaceBefore: 18, spaceAfter: 3 }),
      line("c", { spaceBefore: 0, spaceAfter: 0 }),
    ],
  } as RichNodeJSON;
  const spaces = wordDecorations(doc, styles).map(({ attrs }) =>
    ["mt", "mb"].map((side) => Number(new RegExp(`${side}-\\[([\\d.]+)px\\]`).exec(attrs!.class as string)![1])),
  );
  expect(spaces).toEqual([
    [8, 16],
    [8, 4],
    [0, 0],
  ]);
});

test("items of a list and lines of a table lie as close as in the file", async () => {
  const styles = indexStyles((await WordDocument.createAsync()).styles());
  const item = (text: string) => ({ type: "listItem", content: [line(text)] });
  const doc = {
    type: "doc",
    content: [
      line("before"),
      { type: "bulletList", content: [item("one"), item("two")] },
      { type: "table", content: [{ type: "tableRow", content: [{ type: "tableCell", content: [line("cell")] }] }] },
      line("after"),
    ],
  } as RichNodeJSON;
  const spaces = wordDecorations(doc, styles)
    .map(({ attrs }) => attrs!.class as string)
    .filter((look) => look.includes("leading-"))
    .map((look) => ["mt", "mb"].map((side) => Number(new RegExp(`${side}-\\[([\\d.]+)px\\]`).exec(look)![1])));
  const usual = paragraphLook(styles, line("a")).marginBottom;
  expect(spaces).toEqual([
    [0, usual],
    [0, 0],
    [0, usual],
    [0, 0],
    [0, usual],
  ]);
});

test("a run shows the font, size and colors it sets", async () => {
  const styles = indexStyles((await WordDocument.createAsync()).styles());
  const run = (text: string, ...marks: object[]) => ({ type: "text", text, marks });
  const doc = {
    type: "doc",
    content: [
      {
        type: "paragraph",
        content: [
          run("plain "),
          run("own", {
            type: "textStyle",
            attrs: { fontFamily: "Times New Roman", fontSize: "18pt", color: "#c00000", backgroundColor: null },
          }),
          run(" lit", { type: "highlight", attrs: { color: "#ffff00" } }),
        ],
      },
    ],
  } as unknown as RichNodeJSON;
  const runs = wordDecorations(doc, styles).filter(({ kind }) => kind === "inline");
  expect(runs).toEqual([
    {
      from: 7,
      to: 10,
      kind: "inline",
      attrs: { class: "font-[family-name:Times_New_Roman] text-[color:#c00000] text-[length:24px]" },
    },
    { from: 10, to: 14, kind: "inline", attrs: { class: "bg-[#ffff00]" } },
  ]);
});

test("what starts a page gets its room, a paragraph and a table alike", async () => {
  const styles = indexStyles((await WordDocument.createAsync()).styles());
  const table = { type: "table", content: [{ type: "tableRow", content: [{ type: "tableCell", content: [line("c")] }] }] };
  const doc = { type: "doc", content: [line("a", { spaceBefore: 6 }), table] } as RichNodeJSON;
  const drawn = wordDecorations(doc, styles, new Map([[0, { above: 100, bottom: 7 }], [3, { above: 50 }]]));
  const at = (from: number) => drawn.find((one) => one.from === from)!.attrs!.class as string;
  expect(at(0)).toContain("mt-[108px] pb-[7px]");
  expect(at(3)).toBe("mt-[50px]");
});

test("in a long document no room is between the blocks", async () => {
  const styles = indexStyles((await WordDocument.createAsync()).styles());
  const list = { type: "bulletList", content: [{ type: "listItem", content: [line("b", { spaceBefore: 0, spaceAfter: 3 })] }] };
  const doc = { type: "doc", content: [line("a", { spaceBefore: 6, spaceAfter: 12 }), list] } as RichNodeJSON;
  const spaces = new Map<number, { before: number; after: number }>();
  const drawn = wordDecorations(doc, styles, new Map([[0, { top: 100 }]]), new Map(), spaces);
  const at = (from: number) => drawn.filter((one) => one.from === from).map(({ attrs }) => attrs!.class as string).join(" ");
  expect(at(0)).toContain("my-0 pt-[108px] pb-[16px]");
  expect(at(3)).toContain("my-0");
  expect(at(5)).toContain("mb-[4px]");
  expect([...spaces]).toEqual([[0, { before: 8, after: 16 }]]);
});

test("a list is indented once, by what its lines say, and one in it by what is left", async () => {
  const styles = indexStyles((await WordDocument.createAsync()).styles());
  const list = (indentLeft: number | null, ...more: object[]) => ({
    type: "bulletList",
    content: [{ type: "listItem", content: [line("a", { indentLeft, indentFirst: -18 }), ...more] }],
  });
  const paddings = (doc: object) =>
    wordDecorations({ type: "doc", content: [doc] } as RichNodeJSON, styles)
      .map(({ from, attrs }) => ({ from, classes: attrs!.class as string }))
      .filter(({ classes }) => classes.includes("pl-["))
      .sort((a, b) => a.from - b.from)
      .map(({ classes }) => classes);
  expect(paddings(list(36, list(72)))).toEqual(["pl-[48px]", "pl-[48px]"]);
  expect(paddings(list(null))).toEqual(["pl-[48px]"]);
  const [item] = wordDecorations({ type: "doc", content: [list(36)] } as RichNodeJSON, styles).filter(({ attrs }) =>
    (attrs!.class as string).includes("leading-"),
  );
  expect(item.attrs!.class).toContain("ml-[0px]");
});
