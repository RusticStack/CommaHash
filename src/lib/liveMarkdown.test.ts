import { createRichEditor, Details, markdown, StarterKit, TableKit, type RichEditorSession, type RichNodeJSON } from "nsh/base";
import { expect, test } from "nsh/test";
import { LiveMarkdownBridge } from "./liveMarkdown";

const openSession = (content: string): RichEditorSession =>
  createRichEditor({
    extensions: [
      StarterKit.configure({ heading: { levels: [1, 2, 3, 4] } }),
      TableKit.configure({ table: { resizable: true, fullWidth: true } }),
      Details,
    ],
    plugins: [markdown({ blockRules: true, inlineRules: true, paste: true, copyAsMarkdown: true })],
    content,
    format: "markdown",
    editable: true,
  });

const scratch = openSession("");
const canonicalize = (md: string): string => {
  scratch.setContent(md, "markdown");
  return scratch.getMarkdown();
};
const resolveImage = (src: string) => (/^[a-z]+:/i.test(src) ? null : "file:///E:/vault/" + encodeURIComponent(src));

const NOTE = [
  "Intro with [[Quarterly Metrics.csv]] and [[Note|alias]], ![[pic.png|300]] and snake_case_name.",
  "Second line of it[^1]  ",
  "after a hard break.",
  "",
  "> [!tip]+ Pro Tip",
  "> Keep it %%hidden%% **fast**",
  "",
  "",
  "* star",
  "* second [[Link]]",
  "    * nested four",
  "    * nested too",
  "* third",
  "",
  "1) one",
  "2) two",
  "",
  "- [ ] Task with #tag",
  "- [x] Done",
  "",
  "Setext Title",
  "============",
  "",
  '![Arch|520](assets/my-arch.png "Title")',
  "",
  "| Name | Link |",
  "|------|:----:|",
  "| a    | [[x\\|y]] |",
  "| b    | 2 |",
  "",
  "---pagebreak---",
  "",
  '<Callout type="info">',
  "  Hello **x** {value}",
  "</Callout>",
  "",
  "<!-- keep this comment -->",
  "",
  "$$",
  "x_1 * y_2 = \\frac{a}{b}",
  "$$",
  "",
  "~~~python",
  "rows = [[1, 2]]",
  "",
  "    print(rows)",
  "~~~",
  "",
  "    indented code",
  "",
  "See [the site][ref] or <https://example.com/a_b>.",
  "",
  "[ref]: https://example.com",
  "[^1]: The footnote.",
  "",
  "Last paragraph.",
  "",
].join("\n");

/** A note open in Live: its document is edited as the editor edits it, then saved through the bridge. */
class LiveNote {
  readonly bridge: LiveMarkdownBridge;
  readonly session: RichEditorSession;

  constructor(readonly source: string) {
    this.bridge = new LiveMarkdownBridge(source, { canonicalize, resolveImage });
    this.session = openSession(this.bridge.editorText);
  }

  save(): string {
    return this.bridge.merge(this.session.getMarkdown());
  }

  edit(change: (doc: RichNodeJSON) => void): string {
    const doc = this.session.getJSON();
    change(doc);
    this.session.setContent(doc);
    return this.save();
  }

  /** Replaces text in the first text node (or image alt) that has it. */
  replace(find: string, replacement: string): string {
    let done = false;
    const visit = (node: RichNodeJSON): void => {
      if (done) return;
      if (typeof node.text === "string" && node.text.includes(find)) {
        node.text = node.text.replace(find, () => replacement);
        done = true;
      } else if (typeof node.attrs?.alt === "string" && node.attrs.alt.includes(find)) {
        node.attrs = { ...node.attrs, alt: node.attrs.alt.replace(find, () => replacement) };
        done = true;
      }
      node.content?.forEach(visit);
    };
    const saved = this.edit(visit);
    if (!done) throw new Error("the note has no text " + JSON.stringify(find));
    return saved;
  }
}

const blocksOf = (md: string): RichNodeJSON[] => {
  scratch.setContent(md, "markdown");
  return scratch.getJSON().content ?? [];
};
const changedLines = (before: string, after: string): string[] => {
  const kept = new Set(before.split("\n"));
  return after.split("\n").filter((l) => !kept.has(l));
};

test("Live editing keeps every untouched line of an Obsidian note byte for byte", async () => {
  expect(new LiveNote(NOTE).save()).toBe(NOTE);

  const cases: [find: string, replacement: string, expected: string][] = [
    ["Last paragraph.", "Last paragraph, edited.", "Last paragraph, edited."],
    ["Intro with", "Edited intro with", NOTE.split("\n")[0].replace("Intro with", "Edited intro with")],
    ["Keep it", "Really keep it", "> Really keep it %%hidden%% **fast**"],
    ["[!tip]+ Pro", "[!warning]+ Pro", "> [!warning]+ Pro Tip"],
    ["[[Link]]", "[[Other Link]]", "* second [[Other Link]]"],
    ["nested too", "nested as well", "    * nested as well"],
    ["two", "two!", "2) two!"],
    ["Task with", "New task with", "- [ ] New task with #tag"],
    ["Arch", "Diagram", '![Diagram|520](assets/my-arch.png "Title")'],
    ["[[x|y]]", "[[z|w]]", "| [[z\\|w]] |"],
    ["Hello", "Bye", "  Bye **x** {value}"],
    ["keep this comment", "keep that comment", "<!-- keep that comment -->"],
    ["x_1 * y_2", "x_3 * y_4", "x_3 * y_4 = \\frac{a}{b}"],
    ["rows = [[1, 2]]", "rows = [[1, 3]]", "rows = [[1, 3]]"],
    ["The footnote.", "The changed footnote.", "[^1]: The changed footnote."],
    ["Setext Title", "New Title", "# New Title"],
  ];
  for (const [find, replacement, expected] of cases) {
    const note = new LiveNote(NOTE);
    const changed = changedLines(NOTE, note.replace(find, replacement));
    expect(changed.length).toBe(1);
    expect(changed[0]).toContain(expected);
    note.session.dispose();
    await new Promise((resolve) => setTimeout(resolve, 0));
  }
});

test("the spaces and tabs a line starts with stay as they are", () => {
  for (const indent of ["  ", "\t", " "]) {
    const text = "<Box>\n" + indent + "Hello **x** [[Note]]\n" + indent + "and more\n</Box>\n";
    expect(new LiveNote(text).replace("Hello", "Bye")).toBe(text.replace("Hello", "Bye"));
    expect(new LiveNote(text).replace("and more", "and less")).toBe(text.replace("and more", "and less"));
  }
});

test("undoing a Live edit gives the file back", () => {
  const note = new LiveNote(NOTE);
  note.replace("Last paragraph.", "Changed.");
  expect(note.replace("Changed.", "Last paragraph.")).toBe(NOTE);
});

test("Live editing inserts, splits and removes blocks without disturbing their neighbors", () => {
  // A wikilink and a callout typed in Live are saved as Obsidian writes them.
  const typed = new LiveNote("# Title\n\nBody\n");
  expect(typed.edit((doc) => doc.content!.push(...blocksOf("See \\[\\[New Note\\]\\]\n\n> \\[!note\\] Hi\n> there")))).toBe(
    "# Title\n\nBody\n\nSee [[New Note]]\n\n> [!note] Hi\n> there\n",
  );

  // An item added to a nested tight list keeps its bullets, indentation and spacing.
  const list = new LiveNote("* a\n    * b\n        * c\n* d\n");
  const addItem = (doc: RichNodeJSON) => {
    const innermost = (node: RichNodeJSON): RichNodeJSON | null => {
      for (const child of node.content ?? []) {
        const found = innermost(child);
        if (found) return found;
      }
      return node.type === "bulletList" ? node : null;
    };
    const items = innermost(doc)!.content!;
    const copy = JSON.parse(JSON.stringify(items[0]).replace('"c"', '"new"')) as RichNodeJSON;
    items.push(copy);
  };
  expect(list.edit(addItem)).toBe("* a\n    * b\n        * c\n        * new\n* d\n");

  // Definitions the editor never shows survive edits and deletions around them.
  const defs = new LiveNote("One [a][1]\n\n[1]: https://e.com\n\nTwo\n\nThree\n");
  expect(defs.edit((doc) => doc.content!.splice(1, 1))).toBe("One [a][1]\n\n[1]: https://e.com\n\nThree\n");

  // Images inserted with a loadable URI are saved with their relative path.
  const image = new LiveNote("Text\n");
  image.bridge.registerImage("file:///E:/vault/assets/p.png", "assets/p.png");
  expect(image.edit((doc) => doc.content!.push(...blocksOf("![p](file:///E:/vault/assets/p.png)")))).toBe(
    "Text\n\n![p](assets/p.png)\n",
  );

  // Emptying a note, and filling an empty one.
  const emptied = new LiveNote("one two\nthree\n");
  expect(emptied.edit((doc) => (doc.content = [{ type: "paragraph" }])).trim()).toBe("");
  const filled = new LiveNote("");
  expect(filled.edit((doc) => (doc.content = blocksOf("Hello")))).toBe("Hello\n");
});

test("random Live edits never change what the note says", async () => {
  let seed = 20261223;
  const random = (n: number) => {
    seed = (Math.imul(seed, 1103515245) + 12345) & 0x7fffffff;
    return (seed >> 8) % n;
  };
  const reads = (md: string) => md.replace(/\n{2,}/g, "\n\n").trim();
  for (let run = 0; run < 8; run++) {
    const note = new LiveNote(NOTE);
    let saved = NOTE;
    for (let round = 0; round < 8; round++) {
      saved = note.edit((doc) => {
        const blocks = doc.content!;
        const at = random(blocks.length);
        const kind = random(4);
        if (kind === 0 && blocks.length > 2) blocks.splice(at, 1);
        else if (kind === 1) blocks.splice(at, 0, ...blocksOf("Inserted " + round + " \\[\\[n" + round + "\\]\\]"));
        else {
          const texts: RichNodeJSON[] = [];
          const visit = (n: RichNodeJSON): void => {
            if (typeof n.text === "string" && /[A-Za-z]{3}/.test(n.text)) texts.push(n);
            n.content?.forEach(visit);
          };
          visit(doc);
          const node = texts[random(texts.length)];
          node.text = node.text!.replace(/([A-Za-z]{3,})/, "$1x");
        }
      });
      const reopened = new LiveNote(saved);
      expect(reads(reopened.session.getMarkdown())).toBe(reads(note.session.getMarkdown()));
      reopened.session.dispose();
      await new Promise((resolve) => setTimeout(resolve, 0));
    }
    const own = new Set(NOTE.split("\n"));
    expect(saved.split("\n").filter((l) => l.trim() && own.has(l)).length).toBeGreaterThan(15);
    note.session.dispose();
  }
});
