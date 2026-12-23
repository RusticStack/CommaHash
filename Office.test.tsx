import { WordDocument } from "commahash-native";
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

const paragraph = (text: string) => ({ type: "paragraph", content: [{ type: "text", text }] });
const heading = (text: string) => ({ type: "heading", attrs: { level: 1 }, content: [{ type: "text", text }] });

/** A folder of the test's own. */
async function makeFolder(name: string): Promise<string> {
  const dir = path.resolve(".nsh", "test-vaults", `${name}-${Date.now()}`);
  await fs.mkdir(dir, { recursive: true });
  return dir;
}

/** Writes a Word document with these blocks over what is there. */
async function writeWord(file: string, content: object[]): Promise<void> {
  const blank = await WordDocument.createAsync();
  await blank.saveToFileAsync(file, JSON.stringify({ type: "doc", content }));
  blank.dispose();
}

async function textOf(file: string): Promise<string> {
  const saved = await WordDocument.fromFileAsync(file);
  const text = saved.plainText();
  saved.dispose();
  return text;
}

/** The app with the folder open, and with `launched` double-clicked in the file manager. */
async function openFolder(dir: string, launched: string[] = [], storage: Record<string, string> = {}): Promise<App> {
  const app = await open("./App.tsx", {
    ...DESKTOP,
    storage: { "commahash.vaultRoot": dir, "commahash.autosave": "false", ...storage },
    modules: { "commahash-native": { "SystemNative.launchFileArgs": launched.map((file) => path.join(dir, file)) } },
  });
  await app.waitFor(launched[0] ? `label:Close ${launched[0]}` : "label:Vault files", SLOW);
  return app;
}

const page = (name: string) => `label:Document ${name}`;

/** Saves with the keyboard, and waits until the file has `text`. */
async function savesWord(app: App, file: string, text: string): Promise<void> {
  await app.keyboard.press("mod+s");
  for (let i = 0; i < 100 && !(await textOf(file)).includes(text); i++) await app.wait(100);
  expect(await textOf(file)).toContain(text);
}

test("a Word document opens on its pages, is edited, saved and opened again", async () => {
  const dir = await makeFolder("word");
  const file = path.join(dir, "Letter.docx");
  await writeWord(file, [heading("Quarterly letter"), paragraph("The quarter closed ahead of plan.")]);
  const app = await openFolder(dir, ["Letter.docx"]);
  await app.waitFor("Quarterly letter", SLOW);
  await app.waitFor("Page 1 of 1");
  await app.waitFor("8 words");
  // Its own view, and none of a note's.
  expect(app.count("label:Document view mode")).toBe(0);

  await app.type(page("Letter.docx"), "Draft: ");
  await app.waitFor("label:Save document", SLOW);
  await savesWord(app, file, "Draft: ");
  await app.waitFor("Saved");
  expect(await textOf(file)).toContain("The quarter closed ahead of plan.");

  await app.press("label:Close Letter.docx");
  await app.press("label:Vault files >> text:Letter.docx");
  await app.waitFor("label:Close Letter.docx", SLOW);
  await app.waitFor("9 words", SLOW);
});

test("the page setup changes the paper, the header and the pages", async () => {
  const dir = await makeFolder("word-setup");
  const file = path.join(dir, "Setup.docx");
  await writeWord(file, [paragraph("One page.")]);
  const app = await openFolder(dir, ["Setup.docx"]);
  await app.waitFor("Page 1 of 1", SLOW);
  await app.press("label:Insert");
  await app.press("text:Link…");
  await app.waitFor("Insert link");
  await app.press("Cancel");
  await app.waitUntil(() => app.count("Insert link") === 0);

  await app.press("label:Page setup");
  await app.waitFor("id:word-page-setup");
  await app.press("label:Orientation");
  await app.press("Landscape");
  await app.type("label:Header", "Board letter");
  await app.press("Apply");
  await app.waitUntil(() => app.count("id:word-page-setup") === 0);
  await app.waitFor("Board letter");
  await app.waitFor("label:Save document", SLOW);
  await app.keyboard.press("mod+s");
  await app.waitFor("Saved", SLOW);
  const saved = await WordDocument.fromFileAsync(file);
  const { widthPt, heightPt, headerText } = saved.page();
  saved.dispose();
  expect(widthPt > heightPt).toBe(true);
  expect(headerText).toBe("Board letter");
});

test("a new Word document is made in the folder and closing it unsaved asks", async () => {
  const dir = await makeFolder("word-new");
  const app = await openFolder(dir);
  await app.keyboard.press("mod+n");
  await app.waitFor("text:Word", SLOW);
  await app.press("text:Word");
  await app.type("id:new-file-name-input", "Report");
  await app.press("Create");
  await app.waitFor("label:Close Report.docx", SLOW);
  expect(await textOf(path.join(dir, "Report.docx"))).toBe("\n");

  await app.type(page("Report.docx"), "First words");
  await app.waitFor("label:Save document", SLOW);
  app.onDialog(() => "Don't save");
  await app.press("label:Close Report.docx");
  await app.waitUntil(() => app.count("label:Close Report.docx") === 0, SLOW);
  expect(await textOf(path.join(dir, "Report.docx"))).toBe("\n");
});

test("search finds text in Word documents, and find replaces it", async () => {
  const dir = await makeFolder("word-find");
  const file = path.join(dir, "Plan.docx");
  await writeWord(file, [paragraph("Open in Lisbon."), paragraph("Then Lisbon again, and Porto.")]);
  const app = await openFolder(dir);
  await app.keyboard.press("mod+shift+f");
  await app.waitFor("id:workspace-search", SLOW);
  await app.type("id:workspace-search", "lisbon");
  await app.waitFor("2 matches in 1 file", SLOW);
  await app.press("label:Line 2: Then Lisbon again, and Porto.");
  await app.waitFor("2 / 2", SLOW);

  await app.type("label:Replace text", "Braga");
  await app.press("All");
  await app.waitFor("0 matches", SLOW);
  await savesWord(app, file, "Then Braga again, and Porto.");
  expect(await textOf(file)).toContain("Open in Braga.");
});
