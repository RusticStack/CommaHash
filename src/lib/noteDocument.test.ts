import type { TextViewInline } from "nsh/base";
import { expect, test } from "nsh/test";
import { findMatches } from "./find";
import { markMatches, parseNote, runTexts, tasksOf, type FindMarks } from "./noteDocument";
import { toggleTaskInMarkdown } from "./obsidian";

const text = (value: string): TextViewInline => ({ type: "text", text: value });
const marks = (query: string, current: number | null): FindMarks => ({
  query,
  current,
  step: 7,
  matchColor: "#111111",
  currentColor: "#222222",
});
const matched = (value: string): TextViewInline => ({ type: "highlight", color: "#111111", content: [text(value)] });
const currentOne = (value: string): TextViewInline => ({ type: "highlight", color: "#222222", content: [text(value)] });
const found: TextViewInline = { type: "custom", name: "found", data: { step: 7, line: 0 } };

test("find ignores case, keeps places in the text and does not overlap", () => {
  expect(findMatches("Foo foo FOO", "foo")).toEqual([0, 4, 8]);
  expect(findMatches("aaaa", "aa")).toEqual([0, 2]);
  expect(findMatches("İstanbul 👍 İzmir", "izmir")).toEqual([]);
  expect(findMatches("İstanbul 👍 zmir", "ZMIR")).toEqual([12]);
  expect(findMatches("a b", " ")).toEqual([]);
  expect(findMatches("a.b", ".")).toEqual([1]);
});

test("a press on a checkbox changes that one or none, whatever is around it", () => {
  const LINES = [
    "- [ ] a", "- [x] a", "- [ ] b", "\t- [ ] c", "  - [ ] d **e**", "    - [ ] f", "1. [ ] g", "- [ ]\u00a0h", "- [ ]", "- ",
    "\t- ", "- text", "> - [ ] a", "> [!note] Title", "> text", "[^1]: - [ ] a", "Text[^1]", "    - [ ] b", "<!--", "-->",
    "<div>", "</div>", "<details>", "</details>", "```", "    ```", "~~~", "%%", "$$", "---", "# Head", "text", "", "", "",
  ];
  let seed = 7;
  const random = (below: number) => (seed = (seed * 48271) % 2147483647) % below;
  const pressed = { changed: 0, refused: 0 };
  for (let round = 0; round < 400; round++) {
    const note = Array.from({ length: 2 + random(9) }, () => LINES[random(LINES.length)]).join("\n");
    const tasks = tasksOf(parseNote(note, false, ""));
    tasks.forEach(({ checked }, index) => {
      const press = { shown: tasks.map((task) => task.text), index, checked: !checked, firstLine: 0 };
      const next = toggleTaskInMarkdown(note, press);
      pressed[next === null ? "refused" : "changed"]++;
      if (next === null) return;
      const after = tasksOf(parseNote(next, false, ""));
      const wanted = tasks.map((task, i) => (i === index ? { ...task, checked: !checked } : task));
      if (JSON.stringify(after) !== JSON.stringify(wanted)) throw new Error(`Task ${index} of ${JSON.stringify(note)}`);
    });
  }
  // It is mostly certain, even here.
  expect(pressed.changed).toBeGreaterThan(pressed.refused * 3);
});

test("==marks== become highlights that keep the text and marks in them", () => {
  const { blocks } = parseNote("## A ==hot **x** y== head\n\n1 == 2, ==[[Note|link]]==\n\n`==code==`\n", false, "#ffff00");
  const [heading, paragraph, code] = blocks;
  expect(heading.type === "heading" && heading.content).toEqual([
    text("A "),
    { type: "highlight", color: "#ffff00", content: [text("hot "), { type: "strong", content: [text("x")] }, text(" y")] },
    text(" head"),
  ]);
  expect(paragraph.type === "paragraph" && paragraph.content.length).toBe(4);
  expect(code.type === "paragraph" && code.content).toEqual([{ type: "code", code: "==code==" }]);
});

test("the text find sees is the text the reader sees", () => {
  const note = [
    "# One **two**",
    "",
    "> [!tip] A title",
    "> in [[Other|the link]]",
    "",
    "- [ ] task",
    "",
    "| a | b |",
    "| - | - |",
    "| 1 | ![pic](p.png) |",
    "",
    "```ts",
    "let x;",
    "```",
    "",
    "%%hidden%% end[^1]",
    "",
    "[^1]: note",
    "",
  ].join("\n");
  expect(runTexts(parseNote(note, false, "#ffff00")).map((run) => run.trim())).toEqual([
    "One two",
    "A title",
    "in the link",
    "task",
    "a",
    "b",
    "1",
    "\uFFFC",
    "let x;",
    "end\uFFFC",
    "note",
  ]);
});

test("a match across marks is marked in every part, and the current one is where the view goes", () => {
  const { blocks } = markMatches(parseNote("foo **ba**r foo bar", false, "#ffff00"), marks("FOO BAR", 1));
  expect(blocks).toEqual([
    {
      type: "paragraph",
      content: [
        matched("foo "),
        { type: "strong", content: [matched("ba")] },
        matched("r"),
        text(" "),
        currentOne("foo bar"),
        found,
      ],
    },
  ]);
});

test("a match in folded text, code or a link can be shown", () => {
  const note = "> [!tip]- Title\n> see [[Note]]\n\n```\nfirst\nsecond\n```\n";
  const [callout] = markMatches(parseNote(note, false, "#ffff00"), marks("note", 0)).blocks;
  expect(callout.type === "custom" && callout.data).toEqual({ holdsCurrent: true });
  const inner = callout.type === "custom" ? callout.children?.[0] : undefined;
  const link = inner?.type === "paragraph" ? inner.content.find((node) => node.type === "custom" && node.name === "wikilink") : undefined;
  expect(link?.type === "custom" && link.data).toEqual({ match: "current" });

  const code = markMatches(parseNote(note, false, "#ffff00"), marks("second", 0)).blocks[1];
  expect(code.type === "custom" && code.name).toBe("found");
  expect(code.type === "custom" && code.data).toEqual({ step: 7, line: 1 });

  const [inline] = markMatches(parseNote("run `the code` now", false, "#ffff00"), marks("code", null)).blocks;
  expect(inline.type === "paragraph" && inline.content[1]).toEqual({
    type: "custom",
    name: "matchedCode",
    text: "the code",
    data: { match: "match" },
  });

  const [titled] = markMatches(parseNote(note, false, "#ffff00"), marks("title", 0)).blocks;
  expect(titled.type === "custom" && titled.data).toEqual({ title: [currentOne("Title"), found], holdsCurrent: true });
});
