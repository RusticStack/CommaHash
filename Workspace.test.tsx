import { pathToFileUri } from "./src/lib/files";
import fs from "fs/promises";
import { expect, open, test, type App, type OpenOptions } from "nsh/test";
import path from "path";
import process from "process";

const DESKTOP: OpenOptions = {
  platform: process.platform === "macos" ? "macos" : process.platform === "linux" ? "linux" : "windows",
  width: 1320,
  height: 840,
};
const SLOW = { timeout: 30_000 };

/** A folder of the test's own with these files. */
async function makeVault(name: string, files: Record<string, string>): Promise<string> {
  const dir = path.resolve(".nsh", "test-vaults", `${name}-${Date.now()}`);
  for (const [file, text] of Object.entries(files)) {
    const target = path.join(dir, file);
    await fs.mkdir(path.dirname(target), { recursive: true });
    await fs.writeFile(target, text);
  }
  return dir;
}

/** The app with `launched` double-clicked in the file manager, and the folder as its vault. */
async function openVault(dir: string, launched: string[], options: OpenOptions = {}): Promise<App> {
  const app = await open("./App.tsx", {
    ...DESKTOP,
    ...options,
    storage: { "commahash.vaultRoot": dir, "commahash.autosave": "false", ...options.storage },
    modules: {
      "commahash-native": {
        "SystemNative.launchFileArgs": launched.map((f) => path.join(dir, f)),
        ...options.modules?.["commahash-native"],
      },
    },
  });
  await app.waitFor(`label:Close ${launched[0]}`, SLOW);
  return app;
}

/** A file's row in the sidebar tree. */
const row = (name: string) => `label:Vault files >> text:${name}`;
/** Saves with the keyboard, and waits for the file to say `text`. */
async function saves(app: App, file: string, text: string): Promise<void> {
  await app.keyboard.press("mod+s");
  for (let i = 0; i < 200 && (await fs.readFile(file, "utf8")) !== text; i++) await app.wait(50);
  expect(await fs.readFile(file, "utf8")).toBe(text);
}
const tabsOf = (app: App, title: string) => app.count(`label:Close ${title}`);

test("a file has one tab, however often and wherever it is opened", async () => {
  const dir = await makeVault("tabs", { "Alpha.md": "# Alpha\n", "Beta.md": "# Beta\n", "Gamma.md": "# Gamma\n" });
  const app = await openVault(dir, ["Alpha.md"]);
  await app.waitFor(row("Beta.md"), SLOW);

  await Promise.all([app.press(row("Beta.md")), app.press(row("Beta.md"))]);
  await app.waitFor("label:Close Beta.md", SLOW);
  await app.dropFiles("id:titlebar-tabs", [
    pathToFileUri(path.join(dir, "Beta.md")),
    pathToFileUri(path.join(dir, "beta.md")),
    pathToFileUri(path.join(dir, "Alpha.md")),
  ]);
  await app.wait(300);
  expect(tabsOf(app, "Alpha.md")).toBe(1);
  expect(tabsOf(app, "Beta.md")).toBe(1);
  expect(tabsOf(app, "Gamma.md")).toBe(0);
});

test("arrow keys move through the sidebar without opening files, and Return opens one", async () => {
  const dir = await makeVault("arrows", { "Alpha.md": "a\n", "Beta.md": "b\n", "Gamma.md": "c\n" });
  const app = await openVault(dir, ["Alpha.md"]);
  await app.waitFor(row("Beta.md"), SLOW);
  await app.press(row("Beta.md"));
  await app.waitFor("label:Close Beta.md", SLOW);
  await app.wait(400);
  await app.keyboard.press("down");
  await app.wait(300);
  expect(tabsOf(app, "Gamma.md")).toBe(0);
  await app.keyboard.press("enter");
  await app.waitFor("label:Close Gamma.md", SLOW);
});

test("closing a tab with unsaved edits asks, and does what was answered", async () => {
  const dir = await makeVault("close", { "Note.md": "first\n", "Other.md": "other\n" });
  const file = path.join(dir, "Note.md");
  const app = await openVault(dir, ["Note.md"]);
  await app.press("id:mode-source");
  await app.waitFor("label:Source editor for Note.md", SLOW);
  await app.type("label:Source editor for Note.md", "second");
  await app.waitFor("id:toolbar-save-btn", SLOW);

  let answer = "Cancel";
  app.onDialog(() => answer);
  await app.press("label:Close Note.md");
  await app.wait(200);
  expect(tabsOf(app, "Note.md")).toBe(1);
  expect(await fs.readFile(file, "utf8")).toBe("first\n");

  answer = "Save";
  await app.press("label:Close Note.md");
  await app.waitUntil(() => tabsOf(app, "Note.md") === 0, SLOW);
  expect(await fs.readFile(file, "utf8")).toBe("secondfirst\n");

  await app.press(row("Note.md"));
  await app.waitFor("label:Close Note.md", SLOW);
  await app.press("id:mode-source");
  await app.waitFor("label:Source editor for Note.md", SLOW);
  await app.type("label:Source editor for Note.md", "third");
  await app.waitFor("id:toolbar-save-btn", SLOW);
  answer = "Don't save";
  await app.press("label:Close Note.md");
  await app.waitUntil(() => tabsOf(app, "Note.md") === 0, SLOW);
  expect(await fs.readFile(file, "utf8")).toBe("secondfirst\n");
});

test("closing the window with unsaved edits asks first", async () => {
  const dir = await makeVault("window", { "Note.md": "first\n" });
  const app = await openVault(dir, ["Note.md"]);
  await app.press("id:mode-source");
  await app.waitFor("label:Source editor for Note.md", SLOW);
  await app.type("label:Source editor for Note.md", "second");
  await app.waitFor("id:toolbar-save-btn", SLOW);
  const asked: string[] = [];
  app.onDialog((dialog) => {
    asked.push(dialog.title ?? "");
    return "Cancel";
  });
  await app.window("main").pressClose();
  await app.wait(200);
  expect(asked).toEqual(["Save changes to “Note.md”?"]);
  expect(tabsOf(app, "Note.md")).toBe(1);
});

test("what is typed while a closing tab is saved is saved too", async () => {
  const dir = await makeVault("closing", { "Note.md": "text\n" });
  const file = path.join(dir, "Note.md");
  let finish: (() => void) | undefined;
  const app = await openVault(dir, ["Note.md"], {
    storage: { "commahash.autosave": "true" },
    modules: {
      "commahash-native": {
        "TextNative.saveTextAsync": async (target: string, text: string) => {
          if (!finish) await new Promise<void>((resolve) => (finish = resolve));
          await fs.writeFile(target, text);
          return text.length;
        },
      },
    },
  });
  await app.press("id:mode-source");
  await app.waitFor("label:Source editor for Note.md", SLOW);
  await app.type("label:Source editor for Note.md", "one ");
  await app.press("label:Close Note.md");
  await app.waitUntil(() => finish !== undefined, SLOW);
  await app.type("label:Source editor for Note.md", "two ");
  finish?.();
  await app.waitUntil(() => tabsOf(app, "Note.md") === 0, SLOW);
  expect(await fs.readFile(file, "utf8")).toBe("one two text\n");
});

test("undo in Source mode stays in its own tab", async () => {
  const dir = await makeVault("undo", { "One.md": "one\n", "Two.md": "two\n" });
  const app = await openVault(dir, ["One.md", "Two.md"]);
  await app.waitFor("label:Close Two.md", SLOW);
  for (const name of ["One.md", "Two.md"]) {
    await app.waitFor(row(name), SLOW);
    await app.press(row(name));
    await app.press("id:mode-source");
    await app.waitFor(`label:Source editor for ${name}`, SLOW);
  }
  await app.type("label:Source editor for Two.md", "x");
  await app.keyboard.press("mod+z");
  await app.keyboard.press("mod+z");
  await app.keyboard.press("mod+z");
  await app.keyboard.press("mod+s");
  await app.wait(300);
  expect(await fs.readFile(path.join(dir, "Two.md"), "utf8")).toBe("two\n");
});

test("cells copy, paste, clear and undo with the keyboard", async () => {
  const dir = await makeVault("csv", { "Sheet.csv": "A,B,C\n1,2,3\n4,5,6\n" });
  const file = path.join(dir, "Sheet.csv");
  const app = await openVault(dir, ["Sheet.csv"], { clipboard: "x\ty\nz\t\"two\nlines\"" });
  await app.waitFor("text:5", SLOW);
  await app.press("text:5");
  await app.waitFor("id:csv-cell-editor", SLOW);

  await app.keyboard.press("mod+c");
  expect(app.clipboard()).toBe("5");
  await app.keyboard.press("delete");
  await saves(app, file, "A,B,C\n1,2,3\n4,,6\n");
  await app.keyboard.press("mod+z");
  await saves(app, file, "A,B,C\n1,2,3\n4,5,6\n");
});

test("a cell chosen while another is being typed stays chosen when the sorted rows move", async () => {
  const dir = await makeVault("sorted", { "Sheet.csv": "Name,Note\nalpha,first\nbravo,second\ncharlie,third\n" });
  const app = await openVault(dir, ["Sheet.csv"]);
  await app.waitFor("text:bravo", SLOW);
  await app.rightClick("text:alpha");
  await app.chooseMenuItem("Sort “Name” Ascending");
  await app.press("text:alpha");
  await app.clear("id:csv-cell-editor");
  await app.type("id:csv-cell-editor", "zulu");
  await app.wait(700); // Or the two presses are a double press, which edits the cell.
  await app.press("text:second");
  await app.keyboard.press("delete");
  await saves(app, path.join(dir, "Sheet.csv"), "Name,Note\nzulu,first\nbravo,\ncharlie,third\n");

  // Return applies what was typed and gives the table the keys again.
  await app.type("id:csv-cell-editor", "new\n");
  await saves(app, path.join(dir, "Sheet.csv"), "Name,Note\nzulu,first\nbravo,new\ncharlie,third\n");
  await app.keyboard.press("delete");
  await saves(app, path.join(dir, "Sheet.csv"), "Name,Note\nzulu,first\nbravo,\ncharlie,third\n");
});

test("commands use the row a cell was typed in when that moves it in a sorted table", async () => {
  const dir = await makeVault("moved", { "Sheet.csv": "Name,Note\nalpha,first\nbravo,second\ncharlie,third\n" });
  const file = path.join(dir, "Sheet.csv");
  const app = await openVault(dir, ["Sheet.csv"]);
  await app.waitFor("text:bravo", SLOW);
  await app.rightClick("text:alpha");
  await app.chooseMenuItem("Sort “Name” Ascending");
  await app.press("text:alpha");
  await app.waitFor("id:csv-cell-editor", SLOW);

  // Tab goes to the next cell of the row, wherever the row is now.
  await app.keyboard.press("f2");
  await app.waitFor("id:csv-cell-input", SLOW);
  await app.clear("id:csv-cell-input");
  await app.type("id:csv-cell-input", "bravo2");
  await app.keyboard.press("tab");
  await app.waitFor("R1 · Note", SLOW);

  await app.wait(700); // Or the presses are a double press, which edits the cell.
  await app.press("text:bravo2");
  await app.clear("id:csv-cell-editor");
  await app.type("id:csv-cell-editor", "zulu");
  await app.press("label:Delete selected row");
  await saves(app, file, "Name,Note\nbravo,second\ncharlie,third\n");
});

test("what is typed in a cell stays when the rows are filtered", async () => {
  const dir = await makeVault("filtered", { "Sheet.csv": "Name,Note\nalpha,first\nbravo,second\n" });
  const app = await openVault(dir, ["Sheet.csv"]);
  await app.waitFor("text:first", SLOW);
  await app.press("text:first");
  await app.waitFor("id:csv-cell-editor", SLOW);
  await app.type("id:csv-cell-editor", "1");
  await app.type("id:csv-filter-input", "bravo");
  await app.waitFor("R2 · Note", SLOW);
  await app.type("id:csv-cell-editor", "2");
  await saves(app, path.join(dir, "Sheet.csv"), "Name,Note\nalpha,first1\nbravo,second2\n");
});

test("the right-click menu of a table is for the cell under the pointer", async () => {
  const dir = await makeVault("menu", { "Sheet.csv": "A,B,C\n1,2,3\n4,5,6\n" });
  const app = await openVault(dir, ["Sheet.csv"]);
  await app.waitFor("text:5", SLOW);
  await app.press("text:3");
  await app.waitFor("R1 · C", SLOW);
  await app.rightClick("text:5");
  await app.chooseMenuItem("Clear cells");
  await saves(app, path.join(dir, "Sheet.csv"), "A,B,C\n1,2,3\n4,,6\n");
});

test("autosave leaves alone what is being typed in a cell", async () => {
  const dir = await makeVault("autosave-cell", { "Sheet.csv": "Name,Note\nalpha,first\nbravo,second\n" });
  const file = path.join(dir, "Sheet.csv");
  const app = await openVault(dir, ["Sheet.csv"], { storage: { "commahash.autosave": "true" } });
  const has = async (text: string) => {
    for (let i = 0; i < 200 && (await fs.readFile(file, "utf8")) !== text; i++) await app.wait(50);
    expect(await fs.readFile(file, "utf8")).toBe(text);
  };
  await app.waitFor("text:first", SLOW);
  await app.press("text:first");
  await app.waitFor("id:csv-cell-editor", SLOW);
  await app.keyboard.press("delete");
  await app.press("text:second");
  await app.clear("id:csv-cell-editor");
  await app.type("id:csv-cell-editor", "half");
  await has("Name,Note\nalpha,\nbravo,second\n");
  await app.type("id:csv-cell-editor", " done\n");
  await has("Name,Note\nalpha,\nbravo,half done\n");
});

test("a pasted block fills cells and adds the rows it needs, as one undo step", async () => {
  const dir = await makeVault("paste", { "Sheet.csv": "A,B,C\n1,2,3\n4,5,6\n" });
  const file = path.join(dir, "Sheet.csv");
  const app = await openVault(dir, ["Sheet.csv"], { clipboard: "x\ty\nz\t\"two\nlines\"" });
  await app.waitFor("text:5", SLOW);
  await app.press("text:5");
  await app.waitFor("id:csv-cell-editor", SLOW);
  await app.keyboard.press("mod+v");
  await app.waitFor("3 rows · 3 cols", SLOW);
  await saves(app, file, 'A,B,C\n1,2,3\n4,x,y\n,z,"two\nlines"\n');
  await app.keyboard.press("mod+z");
  await app.waitFor("2 rows · 3 cols", SLOW);
});

test("an edit in Live mode leaves the rest of the note as it was written", async () => {
  const note = [
    "---",
    "tags: [a, b] # mine",
    "---",
    "",
    "Start [[Other Note|alias]] and ==marked==.",
    "",
    "> [!tip] A callout",
    "> with text",
    "",
    "* star list",
    "* second",
    "",
    "%%hidden%%",
    "",
    "End",
    "",
  ].join("\r\n");
  const dir = await makeVault("live", { "Note.md": note });
  const app = await openVault(dir, ["Note.md"]);
  await app.waitFor("label:Rich editor for Note.md", SLOW);
  await app.type("label:Rich editor for Note.md", "Re");
  await app.waitFor("id:toolbar-save-btn", SLOW);
  await app.keyboard.press("mod+s");
  await app.waitFor("Saved", SLOW);
  expect(await fs.readFile(path.join(dir, "Note.md"), "utf8")).toBe(note.replace("Start", "ReStart"));
});

test("a tab's menu renames its file without replacing another, and copies its path", async () => {
  const dir = await makeVault("menu", { "Old.md": "text\n", "Taken.md": "keep\n" });
  const app = await openVault(dir, ["Old.md"]);
  await app.rightClick("label:Close Old.md");
  const labels = (app.menu() ?? []).map((entry) => entry.label);
  expect(labels.includes("Copy path")).toBe(true);
  expect(labels.includes("Rename…")).toBe(true);
  await app.chooseMenuItem("Copy path");
  expect(app.clipboard()).toBe(path.join(dir, "Old.md"));

  const renameTo = async (name: string) => {
    await app.clear("label:New name");
    await app.type("label:New name", name);
    await app.press("label:Rename");
  };
  await app.rightClick("label:Close Old.md");
  await app.chooseMenuItem("Rename…");
  await app.waitFor("label:New name", SLOW);
  await renameTo("Taken.md");
  await app.waitFor("Could not rename file", SLOW);
  expect(await fs.readFile(path.join(dir, "Taken.md"), "utf8")).toBe("keep\n");
  await renameTo("New");
  await app.waitFor("label:Close New.md", SLOW);
  expect(await fs.readFile(path.join(dir, "New.md"), "utf8")).toBe("text\n");
  expect(await fs.exists(path.join(dir, "Old.md"))).toBe(false);
});

test("Highlight in Live mode writes Obsidian's marks around the selection", async () => {
  const dir = await makeVault("highlight", { "Note.md": "word\n\n> [!tip] Title\n> 👍 a ==b== c\n\n- item\n" });
  const app = await openVault(dir, ["Note.md"]);
  await app.waitFor("label:Rich editor for Note.md", SLOW);
  await app.press("id:toggle-format-bar");
  await app.type("label:Rich editor for Note.md", "x");
  await app.keyboard.press("mod+a");
  // In the format bar and in the menu at the selection.
  await app.press("label:Highlight >> nth=0");
  await app.keyboard.press("mod+s");
  await app.waitFor("Saved", SLOW);
  expect(await fs.readFile(path.join(dir, "Note.md"), "utf8")).toBe(
    "==xword==\n\n> [!tip] ==Title==\n> ==👍 a b c==\n\n- ==item==\n",
  );
  await app.press("label:Highlight >> nth=0");
  await app.keyboard.press("mod+s");
  await app.waitFor("Saved", SLOW);
  expect(await fs.readFile(path.join(dir, "Note.md"), "utf8")).toBe("xword\n\n> [!tip] Title\n> 👍 a b c\n\n- item\n");
});

test("an image dropped on a note is copied beside it and linked, a document dropped with it opens", async () => {
  const dir = await makeVault("drop", { "Note.md": "text\n", "Other.md": "other\n" });
  const outside = await makeVault("drop-source", { "my pic.png": "not really a picture" });
  const app = await openVault(dir, ["Note.md"]);
  await app.press("id:mode-source");
  await app.dropFiles("label:Source editor for Note.md", [
    pathToFileUri(path.join(outside, "my pic.png")),
    pathToFileUri(path.join(dir, "Other.md")),
  ]);
  await app.waitFor("label:Close Other.md", SLOW);
  await app.waitUntil(() => app.texts().some((text) => text.startsWith("Added image")), SLOW);
  expect(await fs.readFile(path.join(dir, "assets", "my-pic.png"), "utf8")).toBe("not really a picture");
  await app.press(row("Note.md"));
  await app.keyboard.press("mod+s");
  await app.waitFor("Saved", SLOW);
  expect((await fs.readFile(path.join(dir, "Note.md"), "utf8")).includes("![my pic](assets/my-pic.png)")).toBe(true);
});

test("the app's shortcuts work while the Live editor has the focus, and Ctrl+B stays bold", async () => {
  const dir = await makeVault("shortcuts", { "Note.md": "word\n" });
  const app = await openVault(dir, ["Note.md"]);
  await app.waitFor("label:Rich editor for Note.md", SLOW);
  await app.type("label:Rich editor for Note.md", "x");
  await app.keyboard.press("mod+a");
  await app.keyboard.press("mod+b");
  await app.keyboard.press("mod+s");
  await app.waitFor("Saved", SLOW);
  expect(await fs.readFile(path.join(dir, "Note.md"), "utf8")).toBe("**xword**\n");
  await app.keyboard.press("mod+e");
  await app.waitFor("label:Source editor for Note.md", SLOW);
  await app.keyboard.press("mod+e");
  await app.waitFor("label:Rich editor for Note.md", SLOW);
  await app.type("label:Rich editor for Note.md", "y");
  await app.keyboard.press("mod+s");
  await app.waitFor("Saved", SLOW);
  await app.keyboard.press("mod+w");
  await app.waitUntil(() => app.count("label:Close Note.md") === 0, SLOW);
});

test("links and highlights inside a callout work in Reading view", async () => {
  const dir = await makeVault("callout", {
    "Note.md": "> [!tip] Title\n> See [[Other]].\n>\n> Some ==marked== text.\n",
    "Other.md": "other\n",
  });
  const app = await openVault(dir, ["Note.md"]);
  await app.press("id:mode-reading");
  await app.waitFor("text:Some marked text.", SLOW);
  await app.press("text:Other");
  await app.waitFor("label:Close Other.md", SLOW);
});

test("find in Live mode goes through the matches and leaves the last one selected", async () => {
  const dir = await makeVault("find-live", { "Note.md": "One word\n\na **wo**rd\n\n```\nword\n```\n\nend\n" });
  const app = await openVault(dir, ["Note.md"]);
  await app.waitFor("label:Rich editor for Note.md", SLOW);
  await app.type("label:Rich editor for Note.md", "x");
  await app.keyboard.press("mod+f");
  await app.waitFor("label:Find text", SLOW);
  await app.type("label:Find text", "WORD");
  await app.waitFor("1 / 3", SLOW);
  await app.type("label:Find text", "\n");
  await app.waitFor("2 / 3", SLOW);
  await app.keyboard.press("shift+enter");
  await app.waitFor("1 / 3", SLOW);
  await app.keyboard.press("shift+f3");
  await app.waitFor("3 / 3", SLOW);
  await app.keyboard.press("f3");
  await app.keyboard.press("f3");
  await app.waitFor("2 / 3", SLOW);
  await app.keyboard.press("escape");
  await app.waitUntil(() => app.count("label:Find text") === 0, SLOW);
  await app.type("label:Rich editor for Note.md", "text");
  await saves(app, path.join(dir, "Note.md"), "xOne word\n\na **text**\n\n```\nword\n```\n\nend\n");
});

test("find in Reading view counts and goes through the matches, in short and long notes", async () => {
  const sections = Array.from({ length: 60 }, (_, i) => `## Part ${i + 1}\n\n${"Plain text of this part. ".repeat(12)}\n`);
  sections[55] += "\nThe needle is here.\n";
  const dir = await makeVault("find-reading", {
    "Short.md": "# A word\n\n> [!tip]- Folded\n> another word\n\n==marked words==\n",
    "Long.md": `# Long\n\n${sections.join("\n")}`,
  });
  const app = await openVault(dir, ["Short.md"]);
  await app.press("id:mode-reading");
  await app.waitFor("text:marked words", SLOW);
  expect(app.texts().some((text) => text.includes("another"))).toBe(false);
  await app.keyboard.press("mod+f");
  await app.waitFor("label:Find text", SLOW);
  await app.type("label:Find text", "word");
  await app.waitFor("1 / 3", SLOW);
  await app.press("label:Next match");
  await app.waitFor("2 / 3", SLOW);
  await app.waitUntil(() => app.texts().some((text) => text.includes("another")), SLOW);
  await app.keyboard.press("escape");
  await app.waitUntil(() => app.count("label:Find text") === 0, SLOW);

  await app.waitFor(row("Long.md"), SLOW);
  await app.press(row("Long.md"));
  await app.waitFor("label:Close Long.md", SLOW);
  await app.press("id:mode-reading");
  await app.waitUntil(() => app.texts().some((text) => text.includes("Part 1")), SLOW);
  expect(app.texts().some((text) => text.includes("needle"))).toBe(false);
  await app.keyboard.press("mod+f");
  await app.waitFor("label:Find text", SLOW);
  await app.type("label:Find text", "needle");
  await app.waitFor("1 / 1", SLOW);
  await app.waitUntil(() => app.texts().some((text) => text.includes("needle is here")), SLOW);
});

test("undo in Live mode takes property changes back in turn with the text's", async () => {
  const note = "---\ntags: [a, b] # mine\nstate: draft\n---\n\nStart\n";
  const dir = await makeVault("properties", { "Note.md": note });
  const file = path.join(dir, "Note.md");
  const app = await openVault(dir, ["Note.md"]);
  await app.waitFor("label:Rich editor for Note.md", SLOW);
  await app.type("label:Rich editor for Note.md", "x");
  await app.press("label:Expand properties");
  await app.press("label:Remove property state");
  await saves(app, file, note.replace("state: draft\n", "").replace("Start", "xStart"));
  await app.press("label:Remove property tags");
  await saves(app, file, "xStart\n");

  await app.keyboard.press("mod+z");
  await app.keyboard.press("mod+z");
  await app.waitFor("Properties (2)", SLOW);
  await saves(app, file, note.replace("Start", "xStart"));
  await app.press("label:Undo");
  await saves(app, file, note);
  await app.press("label:Redo");
  await app.press("label:Redo");
  await saves(app, file, note.replace("state: draft\n", "").replace("Start", "xStart"));
});

test("a property is added to a note without any, and more tags join those there are", async () => {
  const dir = await makeVault("add-property", { "Note.md": "Start\n" });
  const file = path.join(dir, "Note.md");
  const app = await openVault(dir, ["Note.md"]);
  await app.waitFor("label:Rich editor for Note.md", SLOW);
  const add = async (tag: string) => {
    await app.waitFor("label:Property key", SLOW);
    await app.type("label:Property key", "tags");
    await app.type("label:Property value", `${tag}\n`);
    await app.waitUntil(() => app.count("label:Property key") === 0, SLOW);
  };
  await app.press("id:live-insert-menu");
  await app.press("Property…");
  await add("one");
  await app.press("label:Expand properties");
  await app.press("Add property");
  await add("two");
  await saves(app, file, "---\ntags:\n  - one\n  - two\n---\n\nStart\n");
});

test("blank lines in a CSV file stay when the table is saved", async () => {
  const sheet = "A,B\nann,one\n\nbob,two\n\n\ncid,three\n";
  const dir = await makeVault("blank", { "Sheet.csv": sheet });
  const file = path.join(dir, "Sheet.csv");
  const app = await openVault(dir, ["Sheet.csv"]);
  await app.waitFor("text:two", SLOW);
  await app.press("text:two");
  await app.waitFor("id:csv-cell-editor", SLOW);
  await app.keyboard.press("delete");
  await saves(app, file, sheet.replace("two", ""));
  await app.rightClick("text:bob");
  await app.chooseMenuItem("Delete Row 2");
  await saves(app, file, "A,B\nann,one\n\n\n\ncid,three\n");
  await app.keyboard.press("mod+z");
  await saves(app, file, sheet.replace("two", ""));
});

test("typing in a cell edits it in its place, as in a spreadsheet", async () => {
  const dir = await makeVault("cells", { "Sheet.csv": "A,B,C\np,q,r\ns,t,u\n" });
  const file = path.join(dir, "Sheet.csv");
  const app = await openVault(dir, ["Sheet.csv"]);
  await app.waitFor("text:q", SLOW);
  await app.press("text:q");
  await app.waitFor("id:csv-cell-editor", SLOW);

  // Return goes down, Tab goes right and Escape leaves the cell as it was.
  await app.keyboard.press("f2");
  await app.waitFor("id:csv-cell-input", SLOW);
  await app.clear("id:csv-cell-input");
  await app.type("id:csv-cell-input", "xy");
  await app.keyboard.press("enter");
  await saves(app, file, "A,B,C\np,xy,r\ns,t,u\n");
  await app.keyboard.press("f2");
  await app.waitFor("id:csv-cell-input", SLOW);
  await app.type("id:csv-cell-input", "0");
  await app.keyboard.press("tab");
  await saves(app, file, "A,B,C\np,xy,r\ns,t0,u\n");
  await app.keyboard.press("f2");
  await app.waitFor("id:csv-cell-input", SLOW);
  await app.type("id:csv-cell-input", "7");
  await app.keyboard.press("escape");
  await app.wait(200);
  expect(await app.count("id:csv-cell-input")).toBe(0);
  await app.keyboard.press("delete");
  await saves(app, file, "A,B,C\np,xy,r\ns,t0,\n");
});

test("columns are inserted, renamed and deleted where the user asks", async () => {
  const dir = await makeVault("columns", { "Sheet.csv": "A,B\np,q\nr,s\n" });
  const file = path.join(dir, "Sheet.csv");
  const app = await openVault(dir, ["Sheet.csv"]);
  await app.waitFor("text:q", SLOW);

  await app.rightClick("text:q");
  await app.chooseMenuItem("Insert Column Left…");
  await app.type("id:csv-column-title", "New\n");
  await saves(app, file, "A,New,B\np,,q\nr,,s\n");
  await app.rightClick("text:q");
  await app.chooseMenuItem("Rename Column…");
  await app.clear("id:csv-column-title");
  await app.type("id:csv-column-title", "Last\n");
  await saves(app, file, "A,New,Last\np,,q\nr,,s\n");
  await app.rightClick("text:p");
  await app.chooseMenuItem("Delete Column “A”");
  await saves(app, file, "New,Last\n,q\n,s\n");
  await app.keyboard.press("mod+z");
  await app.keyboard.press("mod+z");
  await saves(app, file, "A,New,B\np,,q\nr,,s\n");
});

test("an export asks before it replaces a file", async () => {
  const dir = await makeVault("export", { "Note.md": "# Note\n", "Note.pdf": "mine" });
  const file = path.join(dir, "Note.pdf");
  const app = await openVault(dir, ["Note.md"]);
  let answer = "Cancel";
  const asked: string[] = [];
  app.onDialog((dialog) => {
    asked.push(dialog.title ?? "");
    return answer;
  });
  await app.press("id:doc-export-btn");
  await app.waitFor("id:export-dialog", SLOW);
  await app.press("id:confirm-export-btn");
  await app.wait(300);
  expect(asked).toEqual(["Replace “Note.pdf”?"]);
  expect(await fs.readFile(file, "utf8")).toBe("mine");

  answer = "Replace";
  await app.press("id:confirm-export-btn");
  await app.waitFor("id:reveal-export-btn", SLOW);
  expect(new TextDecoder().decode((await fs.readFile(file)).subarray(0, 8))).toBe("%PDF-1.4");
  // The next one asks again.
  await app.press("id:confirm-export-btn");
  await app.waitUntil(() => asked.length === 3, SLOW);
});

test("a checkbox pressed in Reading view is ticked in its own line", async () => {
  const note = "> - [ ] quoted\n\n- [ ]\n\n%%\n- [ ] hidden\n%%\n\n~~~\n- [ ] code\n~~~\n\n1) [ ] numbered\n";
  const dir = await makeVault("tasks", { "Note.md": note });
  const app = await openVault(dir, ["Note.md"]);
  await app.press("id:mode-reading");
  await app.waitFor("text:numbered", SLOW);
  expect(app.count("role:checkbox")).toBe(2);
  await app.press("role:checkbox >> nth=1");
  await saves(app, path.join(dir, "Note.md"), note.replace("1) [ ]", "1) [x]"));
});

test("a checkbox after ones that the note only seems to have is ticked in its own line", async () => {
  const note = "> [!todo] Box\n> - [ ] in a box\n\n<!--\n- [ ] in a comment\n-->\n\n- [ ] first\n- [ ] last\n";
  const dir = await makeVault("seeming-tasks", { "Note.md": note });
  const app = await openVault(dir, ["Note.md"]);
  await app.press("id:mode-reading");
  await app.waitFor("text:last", SLOW);
  await app.press(`role:checkbox >> nth=${app.count("role:checkbox") - 1}`);
  await saves(app, path.join(dir, "Note.md"), note.replace("[ ] last", "[x] last"));
});

test("a note that the editor cannot read opens in Source and leaves the others alone", async () => {
  // The Markdown parser of NSH 0.11 fails on a list in a list like this one.
  const note = "Intro\n\n1. one\n    ```\n- two\n";
  const dir = await makeVault("unreadable", { "Bad.md": note, "Good.md": "Fine\n" });
  const app = await openVault(dir, ["Bad.md", "Good.md"]);
  await app.press("label:Bad.md");
  await app.waitFor("Live cannot show this document", SLOW);
  await app.press("id:mode-reading");
  await app.waitFor("1 min read", SLOW);
  expect(app.count("Live cannot show this document")).toBe(0);
  await app.press("id:mode-live");
  await app.press("Open in Source");
  await app.waitFor("label:Source editor for Bad.md", SLOW);
  expect(await fs.readFile(path.join(dir, "Bad.md"), "utf8")).toBe(note);
  await app.clear("label:Source editor for Bad.md");
  await app.type("label:Source editor for Bad.md", "Good again");
  await app.press("id:mode-live");
  await app.waitFor("label:Rich editor for Bad.md", SLOW);
  expect(app.count("Live cannot show this document")).toBe(0);
});

test("more tags join those of a note where they are", async () => {
  const note = '---\ntags:\n  # work\n  - "007"\n---\n\nText\n';
  const dir = await makeVault("more-tags", { "Note.md": note });
  const app = await openVault(dir, ["Note.md"]);
  await app.press("label:Expand properties");
  await app.press("Add property");
  await app.type("label:Property key", "tags");
  await app.type("label:Property value", "new, 007");
  await app.press("Add");
  await saves(app, path.join(dir, "Note.md"), note.replace('"007"\n', '"007"\n  - new\n'));
});

test("a note embedded in another shows its text, not its properties and marks", async () => {
  const dir = await makeVault("embed", {
    "Note.md": "Before\n\n![[Other]]\n",
    "Other.md": "---\nsecret: yes\n---\n> [!tip] Callout title\n> Inside [[Third]] ![[Note]]\n",
  });
  const app = await openVault(dir, ["Note.md"]);
  await app.press("id:mode-reading");
  await app.waitFor("text:Callout title", SLOW);
  await app.waitFor("text:Third");
  expect(app.count("text:secret")).toBe(0);
  expect(app.count("label:Open note")).toBeLessThanOrEqual(1);
});
