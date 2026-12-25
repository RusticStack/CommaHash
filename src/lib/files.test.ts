import { expect, test } from "nsh/test";
import path from "path";
import {
  encodeMarkdownPath,
  fileUriToPath,
  isInsideFolder,
  pathToFileUri,
  resolveImageSource,
  sanitizeFileName,
} from "./files";
import { editYamlProperty, parseYamlProperties, withProperty, type FrontmatterProperty } from "./obsidian";

const WINDOWS = path.sep === "\\";
const root = WINDOWS ? "C:\\Vault" : "/vault";
const at = (...parts: string[]) => path.join(root, ...parts);

test("a path survives the way to a file URL and back", () => {
  const paths = [at("a b (1).md"), at("50% #1.md"), at("日本", "é.md")];
  if (WINDOWS) paths.push("\\\\server\\share\\a b.md");
  for (const p of paths) expect(fileUriToPath(pathToFileUri(p))).toBe(p);
  if (WINDOWS) expect(fileUriToPath("file://server/share/a%20b.md")).toBe("\\\\server\\share\\a b.md");
});

test("a folder holds its own files, not those of one whose name starts the same", () => {
  expect(isInsideFolder(root, at("notes", "a.md"))).toBe(true);
  expect(isInsideFolder(root, `${root}-old${path.sep}a.md`)).toBe(false);
  expect(isInsideFolder(root, root)).toBe(false);
});

test("file names keep every script and lose what Windows refuses", () => {
  expect(sanitizeFileName("Résumé: 日本?. ")).toBe("Résumé- 日本-");
  expect(sanitizeFileName("Version 1.2")).toBe("Version 1.2");
});

test("an image is looked for beside the note first, then by name in the vault", () => {
  const doc = at("notes", "Note.md");
  const assets = new Map([
    ["pic.png", at("assets", "pic.png")],
    ["assets/pic.png", at("assets", "pic.png")],
    ["notes/pic.png", at("notes", "pic.png")],
  ]);
  const find = (src: string) => fileUriToPath(resolveImageSource(src, doc, root, assets));
  expect(find("pic.png")).toBe(at("notes", "pic.png"));
  expect(find("../assets/pic.png")).toBe(at("assets", "pic.png"));
  expect(find("missing/pic.png")).toBe(at("assets", "pic.png"));
  expect(find("my%20img.png")).toBe(at("notes", "my img.png"));
  expect(resolveImageSource("https://example.com/a.png", doc, root, assets)).toBe("https://example.com/a.png");
  expect(encodeMarkdownPath("my img (1).png")).toBe("my%20img%20%281%29.png");
});

test("changing a property leaves the other lines of the YAML alone", () => {
  const yaml = "title: A # the title\ntags:\n  - a\n  - b\nnested:\n  deep: 1 # kept\ntags2: x";
  expect(editYamlProperty(yaml, "tags", ["c"])).toBe(
    "title: A # the title\ntags:\n  - c\nnested:\n  deep: 1 # kept\ntags2: x",
  );
  expect(editYamlProperty(yaml, "tags", null)).toBe("title: A # the title\nnested:\n  deep: 1 # kept\ntags2: x");
  expect(editYamlProperty(yaml, "new", true)).toBe(`${yaml}\nnew: true`);
  // More items join a list where it is, however it is written.
  const list = 'tags:\n  # work\n  - "007"\n  - b\nx: 1';
  expect(editYamlProperty(list, "tags", { add: ["b", "08", "c: d"] })).toBe(
    'tags:\n  # work\n  - "007"\n  - b\n  - "08"\n  - "c: d"\nx: 1',
  );
  expect(editYamlProperty(list, "tags", { add: ["b"] })).toBe(list);
  expect(editYamlProperty("tags: [a]", "tags", { add: ["b", "c"] })).toBe("tags: [a, b, c]");
  expect(editYamlProperty("tags: a", "tags", { add: ["b"] })).toBe("tags:\n  - a\n  - b");
  expect(editYamlProperty("a: 1", "tags", { add: ["b"] })).toBe("a: 1\ntags:\n  - b");
  // What it cannot write again stays.
  expect(editYamlProperty("tags: [\n  a\n]", "tags", { add: ["b"] })).toBeNull();
  expect(editYamlProperty("text: |\n  one\n  two", "text", "three")).toBeNull();
  expect(editYamlProperty("tags: [\n  a\n]\nx: 1", "tags", null)).toBe("x: 1");
  expect(editYamlProperty("tags:\n- a\n# more\n- b\n# x\nx: 1", "tags", null)).toBe("# x\nx: 1");
  expect(withProperty("---\n-\na: 1\n---\nBody", "a", 2)).toBe("---\n-\na: 2\n---\nBody");
  expect(withProperty("---\nBody\n---\n", "a", 2)).toBe("---\na: 2\n---\n\n---\nBody\n---\n");
  expect(withProperty("---\na: 1\n---\n\nBody\n", "a", 2)).toBe("---\na: 2\n---\n\nBody\n");
  expect(withProperty("Body\n", "a", 2)).toBe("---\na: 2\n---\n\nBody\n");
});

test("a property is read as it was written, whatever its text and name look like", () => {
  const edited = (from: string, key: string, value: FrontmatterProperty["value"] | null) =>
    editYamlProperty(from, key, value) ?? "";
  const values = [
    "* star", "& and", "@home", "!now", "| pipe", "> more", "% off", "`code`", '"quoted"', "'single'", "- dash", "-",
    "? what", " spaces ", "two\nlines", "a # b", "a: b", "C:\\Notes", "[x]", "-5 degrees", "plain, text",
    "007", "1.10", "null", "true", "5",
  ];
  for (const value of values) {
    expect(parseYamlProperties(edited("", "key", value))).toEqual([{ key: "key", value }]);
  }
  expect(parseYamlProperties(edited("", "list", values))).toEqual([{ key: "list", value: values }]);

  const yaml = edited(edited("", "due date", "soon"), "größe: netto", 5);
  expect(parseYamlProperties(yaml)).toEqual([
    { key: "due date", value: "soon" },
    { key: "größe: netto", value: 5 },
  ]);
  expect(editYamlProperty(yaml, "größe: netto", null)).toBe("due date: soon");
});
