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

async function makeFolder(name: string, files: Record<string, string>): Promise<string> {
  const dir = path.resolve(".nsh", "test-vaults", `${name}-${Date.now()}`);
  for (const [file, text] of Object.entries(files)) {
    const target = path.join(dir, file);
    await fs.mkdir(path.dirname(target), { recursive: true });
    await fs.writeFile(target, text);
  }
  return dir;
}

/** The app as it starts without a file, with what an earlier run stored. */
function start(storage: Record<string, string>, options: OpenOptions = {}): Promise<App> {
  return open("./App.tsx", {
    ...DESKTOP,
    ...options,
    storage: { "commahash.autosave": "false", ...storage },
    modules: { "commahash-native": { "SystemNative.launchFileArgs": [], ...options.modules?.["commahash-native"] } },
  });
}

const session = (folders: string[], tabs: { path: string; mode: string }[] = [], more: object = {}) =>
  JSON.stringify({ folders, tabs, active: null, beside: null, ...more });
const row = (name: string) => `label:Vault files >> text:${name}`;
const tabsOf = (app: App, title: string) => app.count(`label:Close ${title}`);

test("the last documents and folders open again, without those that are gone", async () => {
  const one = await makeFolder("again-one", { "Alpha.md": "# Alpha\n", "Beta.md": "# Beta\n" });
  const two = await makeFolder("again-two", { "Gamma.md": "# Gamma\n" });
  const app = await start({
    "commahash.session": session(
      [one, two, path.join(one, "gone")],
      [
        { path: path.join(one, "Beta.md"), mode: "source" },
        { path: path.join(one, "Lost.md"), mode: "live" },
        { path: path.join(two, "Gamma.md"), mode: "reading" },
      ],
      { active: path.join(one, "Beta.md") },
    ),
  });
  await app.waitFor("label:Source editor for Beta.md", SLOW);
  await app.waitFor("label:Close Gamma.md", SLOW);
  expect(tabsOf(app, "Lost.md")).toBe(0);
  expect(tabsOf(app, "Alpha.md")).toBe(0);
  await app.waitFor(row(path.basename(one)), SLOW);
  await app.waitFor(row(path.basename(two)), SLOW);
});

test("the stored session stays whole while the last documents still open", async () => {
  const dir = await makeFolder("again-slow", { "Alpha.md": "a\n", "Beta.md": "b\n" });
  const tabs = ["Alpha.md", "Beta.md"].map((name) => ({ path: path.join(dir, name), mode: "live" }));
  let openBeta = () => {};
  const app = await start(
    { "commahash.session": session([dir], tabs) },
    {
      modules: {
        "commahash-native": {
          "SystemNative.canonicalPathAsync": async (file: string) => {
            if (file.endsWith("Beta.md")) await new Promise<void>((resolve) => (openBeta = resolve));
            return file;
          },
        },
      },
    },
  );
  const stored = () =>
    (JSON.parse(app.storage()["commahash.session"]) as { tabs: { path: string }[] }).tabs.map((tab) => tab.path);
  await app.waitFor("label:Close Alpha.md", SLOW);
  await app.wait(900); // A change is stored after 400 ms.
  expect(stored()).toEqual(tabs.map((tab) => tab.path));
  openBeta();
  await app.waitFor("label:Close Beta.md", SLOW);
  await app.wait(900);
  expect(stored()).toEqual(tabs.map((tab) => tab.path));
});

test("a dialog keeps the shortcuts away from the document under it", async () => {
  const dir = await makeFolder("under-dialog", { "Alpha.md": "a\n" });
  const app = await start({ "commahash.vaultRoot": dir });
  await app.waitFor("label:Close Alpha.md", SLOW);
  await app.keyboard.press("mod+,");
  await app.waitFor("id:settings-dialog", SLOW);
  await app.keyboard.press("mod+e");
  await app.keyboard.press("mod+w");
  await app.wait(200);
  expect(tabsOf(app, "Alpha.md")).toBe(1);
  expect(app.count("label:Source editor for Alpha.md")).toBe(0);
  await app.press("Done");
  await app.waitUntil(() => app.count("id:settings-dialog") === 0, SLOW);

  // From the files to the commands and on to a tab.
  await app.keyboard.press("mod+p");
  await app.waitFor("id:command-palette-dialog", SLOW);
  await app.keyboard.press("mod+shift+p");
  await app.waitFor("Refresh files", SLOW);
  await app.keyboard.press("escape");
  await app.waitUntil(() => app.count("id:command-palette-dialog") === 0, SLOW);
  await app.keyboard.press("mod+w");
  await app.waitUntil(() => tabsOf(app, "Alpha.md") === 0, SLOW);
});

test("Escape closes a dialog before the find bar under it", async () => {
  const dir = await makeFolder("escape", { "Note.md": "first\n" });
  const app = await start({ "commahash.vaultRoot": dir });
  await app.waitFor("label:Close Note.md", SLOW);
  await app.keyboard.press("mod+f");
  await app.waitFor("label:Find text", SLOW);
  for (const open of [() => app.keyboard.press("mod+n"), () => app.press("label:Insert block or media").then(() => app.press("Link…"))]) {
    await open();
    await app.waitFor("Cancel", SLOW);
    await app.keyboard.press("escape");
    await app.waitUntil(() => app.count("Cancel") === 0, SLOW);
    expect(app.count("label:Find text")).toBe(1);
  }
  await app.keyboard.press("escape");
  await app.waitUntil(() => app.count("label:Find text") === 0, SLOW);
});

test("the active tab comes into sight in a full tab strip", async () => {
  const names = Array.from({ length: 14 }, (_, i) => `A document with a long name ${i + 10}.md`);
  const dir = await makeFolder("strip", Object.fromEntries(names.map((name) => [name, "text\n"])));
  const app = await start({
    "commahash.session": session(
      [dir],
      names.map((name) => ({ path: path.join(dir, name), mode: "source" })),
      { active: path.join(dir, names[13]) },
    ),
  });
  const inSight = (name: string) => app.layout(`label:Close ${name}`)?.clipped === false;
  await app.waitFor(`label:Source editor for ${names[13]}`, SLOW);
  await app.waitUntil(() => inSight(names[13]), SLOW);
  expect(inSight(names[0])).toBe(false);
  await app.press(row(names[0]));
  await app.waitUntil(() => inSight(names[0]), SLOW);
  expect(inSight(names[13])).toBe(false);
});

test("a link to a heading goes to it, and the outline leaves the pages for the text", async () => {
  const dir = await makeFolder("headings", {
    "Note.md": "[[Plan#Next goals|the goals]]\n",
    "Plan.md": "# Plan\n\ntext\n\n## Next goals\n\nmore\n",
  });
  const app = await start({
    "commahash.session": session(
      [dir],
      [
        { path: path.join(dir, "Plan.md"), mode: "source" },
        { path: path.join(dir, "Note.md"), mode: "reading" },
      ],
    ),
  });
  await app.waitFor("text:the goals", SLOW);
  await app.waitFor(row("Plan.md"), SLOW);
  await app.press("text:the goals");
  await app.waitFor("label:Source editor for Plan.md", SLOW);
  await app.wait(200);
  await app.type("label:Source editor for Plan.md", "#");
  await app.keyboard.press("mod+s");
  for (let i = 0; i < 100 && !(await fs.readFile(path.join(dir, "Plan.md"), "utf8")).includes("###"); i++) await app.wait(50);
  expect(await fs.readFile(path.join(dir, "Plan.md"), "utf8")).toBe("# Plan\n\ntext\n\n### Next goals\n\nmore\n");

  await app.press("id:mode-a4");
  await app.waitUntil(() => app.count("label:Source editor for Plan.md") === 0, SLOW);
  await app.keyboard.press("mod+shift+l");
  await app.press("label:Go to Next goals");
  await app.waitFor("label:Source editor for Plan.md", SLOW);
});

test("a link to a file that is no document shows it, and never makes a note", async () => {
  const dir = await makeFolder("attachments", {
    "Note.md": "[[paper.pdf]] and [[lost.pdf]]\n",
    "paper.pdf": "not really a PDF",
  });
  const shown: string[] = [];
  const app = await start(
    { "commahash.session": session([dir], [{ path: path.join(dir, "Note.md"), mode: "reading" }]) },
    { modules: { "commahash-native": { "SystemNative.revealFile": (file: string) => void shown.push(file) } } },
  );
  await app.waitFor("text:lost.pdf", SLOW);
  await app.waitFor(row("Note.md"), SLOW);
  await app.press("text:paper.pdf");
  await app.waitUntil(() => shown.length > 0, SLOW);
  expect(shown).toEqual([path.join(dir, "paper.pdf")]);
  await app.press("text:lost.pdf");
  await app.waitFor("The linked file does not exist", SLOW);
  expect((await fs.readdir(dir)).sort()).toEqual(["Note.md", "paper.pdf"]);
});

test("a folder is added beside the open one, and the set is saved as a workspace", async () => {
  const one = await makeFolder("set-one", { "Alpha.md": "a\n" });
  const two = await makeFolder("set-two", { "Gamma.md": "c\n" });
  const app = await start({ "commahash.vaultRoot": one });
  await app.waitFor(row("Alpha.md"), SLOW);

  await app.press("id:workspace-menu");
  await app.press("Open folder…");
  await app.waitFor("id:folder-path-input", SLOW);
  await app.clear("id:folder-path-input");
  await app.type("id:folder-path-input", two);
  await app.press("Add to workspace");
  await app.waitFor(row(path.basename(two)), SLOW);
  await app.waitFor("text:2 folders", SLOW);
  expect(tabsOf(app, "Alpha.md")).toBe(1);

  await app.press("id:workspace-menu");
  await app.press("Save workspace as…");
  await app.waitFor("id:workspace-name", SLOW);
  await app.type("id:workspace-name", "Work");
  await app.press("role:button[Save]");
  await app.waitFor("label:Workspace: Work", SLOW);

  await app.press("id:workspace-menu");
  await app.press("Remove folder");
  await app.press(`role:menuitem[${path.basename(two)}]`);
  await app.waitUntil(() => app.count(row(path.basename(two))) === 0, SLOW);

  await app.press("id:workspace-menu");
  await app.press("text:Work");
  await app.waitFor(row(path.basename(two)), SLOW);
});

test("a link leads to the note of its own folder before one of the same name in another", async () => {
  const one = await makeFolder("own-one", { "Plan.md": "the plan of one\n", "Start.md": "[[Plan]]\n" });
  const two = await makeFolder("own-two", { "Plan.md": "the plan of two\n", "Begin.md": "[[Plan]]\n" });
  const app = await start({
    "commahash.session": session([one, two], [{ path: path.join(two, "Begin.md"), mode: "reading" }]),
  });
  await app.waitFor("label:Close Begin.md", SLOW);
  await app.press("id:mode-reading");
  await app.waitFor("text:Plan", SLOW);
  await app.waitFor(row(path.basename(one)), SLOW);
  await app.press("text:Plan");
  await app.waitFor("label:Close Plan.md", SLOW);
  await app.press("id:mode-reading");
  await app.waitFor("the plan of two", SLOW);
});

test("search finds text in every folder and goes to it", async () => {
  const one = await makeFolder("find-one", { "Alpha.md": "first line\n\nthe Budget is here\n" });
  const two = await makeFolder("find-two", { "Sheet.csv": "Name,Note\na,x\nb,budget\n", "Other.md": "nothing\n" });
  const app = await start({ "commahash.session": session([one, two]) });
  await app.waitFor(row(path.basename(two)), SLOW);
  await app.keyboard.press("mod+shift+f");
  await app.waitFor("id:workspace-search", SLOW);
  await app.type("id:workspace-search", "budget");
  await app.waitFor("2 matches in 2 files", SLOW);

  await app.press("label:Line 3: b,budget");
  await app.waitFor("label:Close Sheet.csv", SLOW);
  await app.waitFor("R2 · Note", SLOW);

  await app.press("label:Line 3: the Budget is here");
  await app.waitFor("label:Close Alpha.md", SLOW);
  await app.waitFor("1 / 1", SLOW);

  await app.press("label:Match case");
  await app.waitFor("1 match in 1 file", SLOW);

  // The shortcut goes to the field again, also from a hidden sidebar.
  await app.press("id:toggle-sidebar-btn");
  await app.keyboard.press("mod+shift+f");
  await app.keyboard.press("mod+a");
  await app.keyboard.press("backspace");
  await app.waitUntil(() => app.count("1 match in 1 file") === 0, SLOW);
});

test("two documents show side by side, and each keeps its own view", async () => {
  const dir = await makeFolder("split", { "Alpha.md": "alpha text\n", "Beta.md": "beta text\n" });
  const app = await start({
    "commahash.session": session(
      [dir],
      [
        { path: path.join(dir, "Alpha.md"), mode: "source" },
        { path: path.join(dir, "Beta.md"), mode: "live" },
      ],
      { active: path.join(dir, "Alpha.md") },
    ),
  });
  await app.waitFor("label:Source editor for Alpha.md", SLOW);
  await app.waitFor("label:Close Beta.md", SLOW);
  await app.press("id:toggle-split-btn");
  await app.waitFor("label:Rich editor for Beta.md", SLOW);
  await app.waitFor("label:Hide Alpha.md", SLOW);

  // What is typed goes to the document it is typed in.
  await app.type("label:Source editor for Alpha.md", "new ");
  await app.keyboard.press("mod+s");
  for (let i = 0; i < 100 && !(await fs.readFile(path.join(dir, "Alpha.md"), "utf8")).startsWith("new "); i++) await app.wait(50);
  expect(await fs.readFile(path.join(dir, "Alpha.md"), "utf8")).toBe("new alpha text\n");
  expect(await fs.readFile(path.join(dir, "Beta.md"), "utf8")).toBe("beta text\n");

  await app.press("label:Hide Beta.md");
  await app.waitUntil(() => app.count("label:Hide Alpha.md") === 0, SLOW);
  await app.waitFor("label:Source editor for Alpha.md", SLOW);

  await app.press("id:toggle-split-btn");
  await app.waitFor("label:Hide Beta.md", SLOW);
  await app.press("label:Close Alpha.md");
  await app.waitUntil(() => app.count("label:Hide Beta.md") === 0, SLOW);
  await app.waitFor("label:Rich editor for Beta.md", SLOW);
});

test("the keys go to the document the user works in, not to the one beside it", async () => {
  const dir = await makeFolder("keys", { "Alpha.md": "word and word\n", "Beta.md": "a word\n", "Sheet.csv": "A,B\np,q\n" });
  const app = await start({
    "commahash.session": session(
      [dir],
      ["Alpha.md", "Beta.md", "Sheet.csv"].map((name) => ({ path: path.join(dir, name), mode: name === "Alpha.md" ? "source" : "live" })),
      { active: path.join(dir, "Alpha.md"), beside: path.join(dir, "Beta.md") },
    ),
  });
  await app.waitFor("label:Source editor for Alpha.md", SLOW);
  await app.waitFor("label:Close Beta.md", SLOW);
  await app.waitFor("label:Rich editor for Beta.md", SLOW);

  // Find is open in both.
  await app.type("label:Source editor for Alpha.md", "");
  await app.keyboard.press("mod+f");
  await app.waitFor("label:Find text", SLOW);
  await app.type("label:Find text", "word");
  await app.waitFor("2 matches", SLOW);
  await app.type("label:Rich editor for Beta.md", "");
  await app.keyboard.press("mod+f");
  await app.waitUntil(() => app.count("label:Find text") === 2, SLOW);
  await app.type("label:Source editor for Alpha.md", "");
  await app.keyboard.press("escape");
  await app.waitUntil(() => app.count("label:Find text") === 1, SLOW);
  expect(app.count("2 matches")).toBe(0);

  // Return belongs to the note, also while a cell of the table is being edited.
  await app.press("label:Hide Beta.md");
  await app.press("label:Close Beta.md");
  await app.press(row("Sheet.csv"));
  await app.waitFor("text:q", SLOW);
  await app.press("id:toggle-split-btn");
  await app.waitFor("label:Source editor for Alpha.md", SLOW);
  await app.press("text:q");
  await app.keyboard.press("f2");
  await app.waitFor("id:csv-cell-input", SLOW);
  await app.type("id:csv-cell-input", "1");
  await app.type("label:Source editor for Alpha.md", "");
  await app.keyboard.press("enter");
  await app.keyboard.press("mod+s");
  for (let i = 0; i < 100 && (await fs.readFile(path.join(dir, "Alpha.md"), "utf8")) === "word and word\n"; i++) await app.wait(50);
  expect((await fs.readFile(path.join(dir, "Alpha.md"), "utf8")).replace("\n", "")).toBe("word and word\n");
  await app.waitFor("text:q1", SLOW);
  expect(app.count("id:csv-cell-input")).toBe(0);
});

test("the side panel lists the headings and the notes that link here", async () => {
  const dir = await makeFolder("panel", {
    "Plan.md": "# Plan\n\ntext\n\n## Goals\n\nmore\n",
    "Diary.md": "yesterday\n\nsee [[Plan]] today\n",
  });
  const app = await start({ "commahash.session": session([dir], [{ path: path.join(dir, "Plan.md"), mode: "live" }]) });
  await app.waitFor("label:Close Plan.md", SLOW);
  await app.press("id:toggle-side-panel-btn");
  await app.waitFor("label:Go to Goals", SLOW);
  await app.press("label:Go to Goals");
  await app.press("id:panel-links");
  await app.press("label:Go to line 3 of Diary.md");
  await app.waitFor("label:Close Diary.md", SLOW);
  await app.press("label:Close panel");
  await app.waitUntil(() => app.count("id:side-panel") === 0, SLOW);
});

test("settings change the page, the text and what opens at startup", async () => {
  const dir = await makeFolder("settings", { "Alpha.md": "alpha\n" });
  const app = await start({ "commahash.session": session([dir]) });
  await app.waitFor("label:Close Alpha.md", SLOW);
  await app.keyboard.press("mod+,");
  await app.waitFor("id:settings-dialog", SLOW);
  await app.press("id:page-app");
  await app.press("label:Text size");
  await app.press("18 pt");
  await app.press("label:Line width");
  await app.press("Wide");
  await app.press("label:Reopen the last documents at startup");
  await app.press("Done");
  await app.waitUntil(() => app.count("id:settings-dialog") === 0, SLOW);
  await app.waitUntil(() => app.storage()["commahash.settings"] !== undefined, SLOW);
  expect(JSON.parse(app.storage()["commahash.settings"])).toEqual({
    pageStyle: "app",
    textWidth: "wide",
    textSize: 18,
    reopenTabs: false,
    autoUpdate: true,
  });
});
