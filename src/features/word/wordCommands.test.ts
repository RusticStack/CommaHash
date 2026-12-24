import { WordDocument } from "commahash-native";
import { selectAll, setCellSelection, setNodeSelection, setTextSelection, undo } from "nsh/base";
import { expect, test } from "nsh/test";
import { paragraphsIn } from "./docWalk";
import { applyStyle, indentParagraphs, setParagraphs } from "./wordCommands";
import { indexStyles } from "./wordLook";
import { createWordSession } from "./wordSchema";

const line = (text: string, attrs: object, type = "paragraph") => ({ type, attrs, content: [{ type: "text", text }] });
const open = () =>
  createWordSession(
    JSON.stringify({
      type: "doc",
      content: [line("one", { src: 1, spaceAfter: 4 }), line("two", { src: 2, textAlign: "right" }), line("three", { src: 3 })],
    }),
  );
const said = (session: ReturnType<typeof open>) =>
  session.doc.content!.map(({ type, attrs }) => {
    const { src, styleId, level, spaceAfter, textAlign, indentLeft } = attrs as Record<string, unknown>;
    return { type, src, styleId, level, spaceAfter, textAlign, indentLeft };
  });

test("a style changes the paragraph the caret is in and keeps the rest of it", async () => {
  const heading = (await WordDocument.createAsync()).styles().find((style) => style.headingLevel === 1)!;
  const session = open();
  const before = said(session);
  session.run(setTextSelection(7));
  expect(applyStyle(session, heading)).toBe(true);
  const [one, two, three] = said(session);
  expect([one, three]).toEqual([before[0], before[2]]);
  expect(two).toMatchObject({ type: "heading", level: 1, styleId: heading.id, src: 2, textAlign: "right" });
  expect((session.selection as { anchor: number }).anchor).toBe(7);

  session.run(undo());
  expect(said(session)).toEqual(before);
});

test("a style changes every selected paragraph, each keeping its own place in the file", async () => {
  const styles = (await WordDocument.createAsync()).styles();
  const session = open();
  session.run(selectAll());
  applyStyle(session, styles.find((style) => style.headingLevel === 2)!);
  expect(said(session).map(({ type, level, src }) => [type, level, src])).toEqual([
    ["heading", 2, 1],
    ["heading", 2, 2],
    ["heading", 2, 3],
  ]);
  session.run(selectAll());
  applyStyle(session, styles[0]);
  expect(said(session).map(({ type, styleId, src }) => [type, styleId ?? null, src])).toEqual([
    ["paragraph", styles[0].id || null, 1],
    ["paragraph", styles[0].id || null, 2],
    ["paragraph", styles[0].id || null, 3],
  ]);
});

test("with a picture or a page break selected, only the paragraph around it changes", () => {
  const session = createWordSession(
    JSON.stringify({
      type: "doc",
      content: [
        line("one", {}),
        { type: "pageBreak" },
        { type: "paragraph", content: [{ type: "image", attrs: { src: "a.png" } }] },
        line("two", {}),
      ],
    }),
  );
  const before = session.doc;
  session.run(setNodeSelection(5));
  expect(session.selection).toEqual({ type: "node", anchor: 5 });
  expect(setParagraphs(session, () => ({ spaceAfter: 12 }))).toBe(false);
  expect(session.doc).toEqual(before);

  session.run(setNodeSelection(7));
  expect(setParagraphs(session, () => ({ spaceAfter: 12 }))).toBe(true);
  expect(session.doc.content!.map(({ attrs }) => attrs?.spaceAfter ?? null)).toEqual([null, null, 12, null]);
  expect(session.selection).toEqual({ type: "node", anchor: 7 });
});

test("with cells selected, the paragraphs in their rectangle change", async () => {
  const heading = (await WordDocument.createAsync()).styles().find((style) => style.headingLevel === 1)!;
  const cell = (text: string, attrs = {}) => ({ type: "tableCell", attrs, content: [line(text, {})] });
  const table = {
    type: "table",
    content: [
      { type: "tableRow", content: [cell("a", { rowspan: 2 }), cell("b"), cell("c")] },
      { type: "tableRow", content: [cell("d"), cell("e")] },
      { type: "tableRow", content: [cell("f"), cell("g"), cell("h")] },
    ],
  };
  const session = createWordSession(JSON.stringify({ type: "doc", content: [line("before", {}), table] }));
  const paragraphs = () => paragraphsIn(session.doc, 0, Number.POSITIVE_INFINITY);
  const cellOf = (text: string) => paragraphs().find(({ node }) => node.content?.[0].text === text)!.from - 1;
  const cells = { type: "cell", anchor: cellOf("g"), head: cellOf("b") };
  session.run(setCellSelection({ anchorCell: cells.anchor, headCell: cells.head }));
  setParagraphs(session, () => ({ lineHeight: 2 }));
  const changed = () => paragraphs().filter(({ node }) => node.attrs?.lineHeight === 2).map(({ node }) => node.content![0].text);
  expect(changed()).toEqual(["b", "d", "g"]);

  applyStyle(session, heading);
  expect(paragraphs().filter(({ node }) => node.type === "heading").map(({ node }) => node.content![0].text)).toEqual(["b", "d", "g"]);
  expect(session.selection).toEqual(cells);
});

test("indents stop at the margin, and spacing is one step to undo", async () => {
  const list = (await WordDocument.createAsync()).styles();
  const styles = indexStyles(list);
  const session = open();
  const before = said(session);
  session.run(setTextSelection(2, 8));
  indentParagraphs(session, styles, 1);
  expect(said(session).map(({ indentLeft }) => indentLeft ?? 0)).toEqual([36, 36, 0]);
  indentParagraphs(session, styles, -1);
  indentParagraphs(session, styles, -1);
  expect(said(session).map(({ indentLeft }) => indentLeft ?? 0)).toEqual([0, 0, 0]);
  // A step goes on from where the style has the paragraph.
  const styled = open();
  styled.run(setTextSelection(2));
  indentParagraphs(styled, indexStyles([{ ...list[0], indentLeft: 20 }]), 1);
  expect(said(styled)[0].indentLeft).toBe(56);

  const other = open();
  other.run(selectAll());
  setParagraphs(other, () => ({ spaceAfter: 12, indentLeft: 18 }));
  expect(said(other).every(({ spaceAfter, indentLeft }) => spaceAfter === 12 && indentLeft === 18)).toBe(true);
  other.run(undo());
  expect(said(other)).toEqual(before);
});
