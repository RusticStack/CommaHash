import { WordDocument } from "commahash-native";
import { selectAll, setTextSelection, undo } from "nsh/base";
import { expect, test } from "nsh/test";
import { applyStyle, indentParagraphs, setParagraphs } from "./wordCommands";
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

test("indents stop at the margin, and spacing is one step to undo", () => {
  const session = open();
  const before = said(session);
  session.run(setTextSelection(2, 8));
  indentParagraphs(session, 1);
  expect(said(session).map(({ indentLeft }) => indentLeft ?? 0)).toEqual([36, 36, 0]);
  indentParagraphs(session, -1);
  indentParagraphs(session, -1);
  expect(said(session).map(({ indentLeft }) => indentLeft ?? 0)).toEqual([0, 0, 0]);

  const other = open();
  other.run(selectAll());
  setParagraphs(other, () => ({ spaceAfter: 12, indentLeft: 18 }));
  expect(said(other).every(({ spaceAfter, indentLeft }) => spaceAfter === 12 && indentLeft === 18)).toBe(true);
  other.run(undo());
  expect(said(other)).toEqual(before);
});
