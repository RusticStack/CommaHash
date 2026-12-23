import { Buffer } from "buffer";
import { WordDocument } from "commahash-native";
import fs from "fs/promises";
import { insertText, setTextSelection, type RichNodeJSON } from "nsh/base";
import { expect, test } from "nsh/test";
import path from "path";
import { createWordSession } from "./wordSchema";

const PIXEL =
  "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";

const text = (value: string, ...marks: RichNodeJSON["marks"] & object) =>
  marks.length ? { type: "text", text: value, marks } : { type: "text", text: value };
const paragraph = (content: unknown[], attrs?: object) => ({ type: "paragraph", ...(attrs && { attrs }), content });

const LETTER = {
  type: "doc",
  content: [
    { type: "heading", attrs: { level: 1 }, content: [text("Quarterly letter")] },
    paragraph(
      [
        text("Plain, "),
        text("bold", { type: "bold" }),
        text(", "),
        text("red and large", { type: "textStyle", attrs: { color: "#c00000", fontSize: "18pt", fontFamily: "Georgia" } }),
        text(", "),
        text("marked", { type: "highlight", attrs: { color: "#ffff00" } }),
        text(" and "),
        text("linked", { type: "link", attrs: { href: "https://example.com/" } }),
        text("."),
      ],
      { textAlign: "justify", indentLeft: 36, indentFirst: 18, spaceBefore: 6, spaceAfter: 12, lineHeight: 1.5 },
    ),
    {
      type: "bulletList",
      content: [
        { type: "listItem", content: [paragraph([text("One")])] },
        { type: "listItem", content: [paragraph([text("Two")])] },
      ],
    },
    {
      type: "table",
      content: ["Name", "Ana"].map((cell) => ({
        type: "tableRow",
        content: [cell, "Total"].map((value) => ({
          type: "tableCell",
          attrs: { colspan: 1, rowspan: 1, colwidth: [200], background: "#eeeeee" },
          content: [paragraph([text(value)])],
        })),
      })),
    },
    { type: "pageBreak" },
    paragraph([text("Picture: "), { type: "image", attrs: { src: PIXEL, alt: "Dot", width: 40, height: 40 } }]),
    paragraph([text("The end.")]),
  ],
};

/** A file on disk with all of that in it, opened again. */
async function openLetter(name: string): Promise<{ file: string; doc: WordDocument }> {
  const dir = path.resolve(".nsh", "test-word");
  await fs.mkdir(dir, { recursive: true });
  const file = path.join(dir, `${name}-${Date.now()}.docx`);
  const blank = await WordDocument.createAsync();
  await blank.saveToFileAsync(file, JSON.stringify(LETTER));
  return { file, doc: await WordDocument.fromFileAsync(file) };
}

const bytes = async (file: string) => Buffer.from(await fs.readFile(file)).toString("base64");

test("a Word document that is only looked at is saved byte for byte", async () => {
  const { file, doc } = await openLetter("same");
  const session = createWordSession(doc.content());
  const before = await bytes(file);
  const copy = file.replace(".docx", "-copy.docx");
  await doc.saveToFileAsync(copy, JSON.stringify(session.getJSON()));
  expect((await bytes(copy)) === before).toBe(true);
});

test("the editor holds everything the engine tells it", async () => {
  const { doc } = await openLetter("held");
  /** Without what is not set, which the engine leaves out and the editor writes as null. */
  const said = (node: RichNodeJSON): unknown => ({
    type: node.type,
    text: node.text,
    marks: node.marks?.map((mark) => ({ type: mark.type, attrs: setOnly(mark.attrs) })),
    attrs: setOnly(node.attrs),
    content: node.content?.map(said),
  });
  const setOnly = (attrs: object | null | undefined) => {
    const set = Object.entries(attrs ?? {}).filter(([, value]) => value !== null && value !== undefined);
    return Object.fromEntries(set.sort(([a], [b]) => (a < b ? -1 : 1)));
  };
  const wanted = JSON.parse(doc.content()) as RichNodeJSON;
  const held = createWordSession(doc.content()).getJSON();
  expect(held.content?.length).toBe(wanted.content?.length);
  wanted.content?.forEach((block, i) => {
    const attrs = said(block) as { attrs: object };
    expect(said(held.content![i])).toMatchObject(attrs);
  });
});

test("typing in a Word document changes its text and keeps the rest", async () => {
  const { file, doc } = await openLetter("typed");
  const session = createWordSession(doc.content());
  session.run(setTextSelection(1));
  session.run(insertText("My "));
  await doc.saveToFileAsync(file, JSON.stringify(session.getJSON()));
  const saved = await WordDocument.fromFileAsync(file);
  expect(saved.plainText().split("\n")[0]).toBe("My Quarterly letter");
  const [first, ...rest] = (JSON.parse(saved.content()) as RichNodeJSON).content!;
  const [, ...before] = (JSON.parse(doc.content()) as RichNodeJSON).content!;
  expect(first.type).toBe("heading");
  // Every opening of a file numbers its paragraphs and pictures anew.
  const said = (blocks: RichNodeJSON[]) =>
    JSON.stringify(blocks).replace(/"src":\d+/g, '"src":0').replace(/"embedId":"[^"]+"/g, '"embedId":""');
  expect(said(rest)).toBe(said(before));
});
