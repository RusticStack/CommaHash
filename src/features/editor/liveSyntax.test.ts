import { createRichEditor, Details, StarterKit, TableKit, type RichNodeJSON } from "nsh/base";
import { expect, test } from "nsh/test";
import { readLiveSyntax, syntaxDecorations } from "./liveSyntax";

const open = (content: string) =>
  createRichEditor({ extensions: [StarterKit, TableKit, Details], content, format: "markdown", editable: true });

/** The text between two places of a document, as the editor counts them. */
function textBetween(doc: RichNodeJSON, from: number, to: number): string {
  let out = "";
  const visit = (node: RichNodeJSON, at: number): number => {
    if (node.type === "text") {
      const text = node.text ?? "";
      out += text.slice(Math.max(0, from - at), Math.max(0, to - at));
      return at + text.length;
    }
    if (!node.content) return at + (node.type === "paragraph" ? 2 : 1);
    let next = at + 1;
    for (const child of node.content) next = visit(child, next);
    return next + 1;
  };
  visit(doc, -1);
  return out;
}

const NOTE = [
  "See [[Plan]], [[Plan#Goals|the goals]] and [[Nowhere]] for ==this **very** thing== #work/now.",
  "",
  "> [!tip]- Pro tip",
  "> Press <u>keys</u>[^1] at $x^2$ and `==code==` %%aside%%",
  "",
  "- item one",
  "- [[Plan]] again",
  "",
  "```",
  "[[not a link]] ==nor a mark==",
  "```",
  "",
  "| [[Plan]] | b |",
  "| --- | --- |",
  "| ==x== | 5 $ and 6 $ |",
].join("\n");

test("the syntax of a note is found where the editor has it", () => {
  const { doc } = open(NOTE);
  const { tokens, blocks } = readLiveSyntax(doc, (target) => target === "Plan");
  const read = tokens.map((token) => ({
    text: textBetween(doc, token.from, token.to),
    marks: token.marks.map((mark) => textBetween(doc, mark.from, mark.to)),
  }));
  const of = (text: string) => read.find((token) => token.text === text)?.marks;
  expect(of("[[Plan]]")).toEqual(["[[", "]]"]);
  expect(of("[[Plan#Goals|the goals]]")).toEqual(["[[Plan#Goals|", "]]"]);
  expect(of("==this very thing==")).toEqual(["==", "=="]);
  expect(of("#work/now")).toEqual([]);
  expect(of("[!tip]-")).toEqual(["[!", "]-"]);
  expect(of("<u>keys</u>")).toEqual(["<u>", "</u>"]);
  expect(of("[^1]")).toEqual(["[^", "]"]);
  expect(of("$x^2$")).toEqual(["$", "$"]);
  expect(of("%%aside%%")).toEqual([]);
  expect(of("==x==")).toEqual(["==", "=="]);
  expect(read.filter((token) => token.text === "[[Plan]]").length).toBe(3);
  // Code and prices stay as they are.
  expect(read.some((token) => /code|not a link|nor a mark|5|and 6/.test(token.text))).toBe(false);

  const quote = blocks.find((block) => block.kind === "node");
  expect(textBetween(doc, quote!.from, quote!.to!)).toContain("Pro tip");
  const missing = tokens.find((token) => token.link === "Nowhere");
  const known = tokens.find((token) => token.link === "Plan");
  expect(missing!.shown[0].class === known!.shown[0].class).toBe(false);
});

test("marks show only while the selection is in them", () => {
  const { doc } = open("a [[Plan]] b ==c== d");
  const syntax = readLiveSyntax(doc, () => true);
  const hidden = (selection: { from: number; to: number } | null) =>
    syntaxDecorations(syntax, selection)
      .filter((drawn) => String(drawn.attrs?.class).includes("text-transparent"))
      .map((drawn) => textBetween(doc, drawn.from, drawn.to!));
  expect(hidden(null)).toEqual(["[[", "]]", "==", "=="]);
  const link = syntax.tokens[0];
  expect(hidden({ from: link.from + 3, to: link.from + 3 })).toEqual(["==", "=="]);
  expect(hidden({ from: link.to, to: link.to })).toEqual(["==", "=="]);
  expect(hidden({ from: 1, to: link.to + 5 })).toEqual([]);
});
