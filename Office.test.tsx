import { Buffer } from "buffer";
import { WordDocument, type NativeWordPage } from "commahash-native";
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
async function writeWord(file: string, content: object[], page: Partial<NativeWordPage> = {}): Promise<void> {
  const blank = await WordDocument.createAsync();
  await blank.saveToFileAsync(file, JSON.stringify({ type: "doc", content }), { ...blank.page(), ...page });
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
  await app.type("label:Header", "Board letter\nPrivate");
  await app.press("Apply");
  await app.waitUntil(() => app.count("id:word-page-setup") === 0);
  await app.waitFor("Board letter\nPrivate");
  await app.waitFor("label:Save document", SLOW);
  await app.keyboard.press("mod+s");
  await app.waitFor("Saved", SLOW);
  const saved = await WordDocument.fromFileAsync(file);
  const { widthPt, heightPt, headerText } = saved.page();
  saved.dispose();
  expect(widthPt > heightPt).toBe(true);
  expect(headerText).toBe("Board letter\nPrivate");
});

test("a copy from Word pastes its text, a picture alone pastes the picture", async () => {
  const dir = await makeFolder("word-paste");
  const file = path.join(dir, "Paste.docx");
  const picture = path.join(dir, "copy.png");
  await fs.writeFile(
    picture,
    Buffer.from("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==", "base64"),
  );
  await writeWord(file, [paragraph("")]);
  const app = await openFolder(dir, ["Paste.docx"]);
  await app.waitFor("0 words", SLOW);
  const pictures = async () => {
    const saved = await WordDocument.fromFileAsync(file);
    const count = saved.content().split('"type":"image"').length - 1;
    saved.dispose();
    return count;
  };

  await app.paste(page("Paste.docx"), { text: "Pasted words", html: "<p>Pasted <b>words</b></p>", files: [picture] });
  await savesWord(app, file, "Pasted words");
  expect(await pictures()).toBe(0);

  await app.paste(page("Paste.docx"), { files: [picture] });
  await app.waitFor("label:Save document", SLOW);
  await app.keyboard.press("mod+s");
  for (let i = 0; i < 100 && (await pictures()) === 0; i++) await app.wait(100);
  expect(await pictures()).toBe(1);
  expect(await textOf(file)).toContain("Pasted words");
});

test("a very long document is on pages too, from the first to the last", async () => {
  const dir = await makeFolder("word-long");
  const lines = Array.from({ length: 900 }, (_, i) => paragraph(`Line ${i + 1}`));
  await writeWord(path.join(dir, "Long.docx"), lines, { footerText: "Last words" });
  const app = await openFolder(dir, ["Long.docx"]);
  await app.waitFor("1800 words", SLOW);
  const place = () => {
    const [, current, total] = /Page (\d+) of (\d+)/.exec(app.texts().join(" ")) ?? [];
    return { current: Number(current), total: Number(total) };
  };
  await app.waitUntil(() => place().total > 20, SLOW);
  expect(place().current).toBe(1);
  const { total } = place();

  // The pages follow each other at the same distance.
  const distance = () => {
    const [one, two] = [0, 1].map((nth) => app.layout(`text:Last words >> nth=${nth}`)!.y);
    return Math.round(two - one);
  };
  await app.waitUntil(() => distance() > 1000, SLOW);
  const first = distance();
  await app.wheel(page("Long.docx"), { y: first * 10 });
  await app.waitUntil(() => place().current > 8, SLOW);
  await app.waitUntil(() => distance() === first, SLOW);
  expect(Math.abs(place().total - total)).toBeLessThan(2);

  for (let i = 0; i < 6 && place().current < place().total; i++) {
    await app.wheel(page("Long.docx"), { y: first * 10 });
    await app.wait(300);
  }
  await app.waitUntil(() => place().current === place().total, SLOW);
  expect(app.count(page("Long.docx"))).toBe(1);
});

test("numbered headings show their numbers, also after a change", async () => {
  const dir = await makeFolder("word-numbers");
  const file = path.join(dir, "Numbers.docx");
  await fs.writeFile(file, await fs.readFile(path.resolve("tools/test-files/numbered.docx")));
  const app = await openFolder(dir, ["Numbers.docx"]);
  for (const number of ["1", "1.1", "1.2", "2"]) await app.waitFor(`text:${number}`, SLOW);
  // The number stands in front of its heading.
  const [number, first] = [app.layout("text:1.2")!, app.layout("text:Second part")!];
  expect(number.x + number.width).toBeLessThan(first.x + 1);
  expect(Math.abs(number.y - first.y)).toBeLessThan(6);

  // One more main heading: those after it are counted anew.
  await app.press("text:First part");
  await app.press("label:Paragraph style");
  await app.press("Heading 1");
  await app.waitFor("text:2.1", SLOW);
  await app.waitFor("text:3");
  expect(app.count("text:1.1")).toBe(0);
});

test("a page wider than the window starts at its left edge", async () => {
  const dir = await makeFolder("word-zoom");
  await writeWord(path.join(dir, "Wide.docx"), [paragraph("One page.")]);
  const app = await openFolder(dir, ["Wide.docx"]);
  await app.waitFor("Page 1 of 1", SLOW);
  const desk = app.layout("id:word-editor")!;
  const paper = () => app.layout("id:word-paper")!;
  const middle = ({ x, width }: { x: number; width: number }) => Math.round(x + width / 2);
  expect(middle(paper())).toBe(middle(desk));
  for (let i = 0; i < 3; i++) await app.press("label:Zoom in");
  await app.waitFor("200%");
  expect(paper().width).toBeGreaterThan(desk.width);
  expect(paper().x).toBe(desk.x);
  await app.wheel(page("Wide.docx"), { x: 300 });
  expect(paper().x).toBe(desk.x - 300);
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

  // What was saved since is found where it is now.
  await app.clear("id:workspace-search");
  await app.type("id:workspace-search", "braga");
  await app.waitFor("2 matches in 1 file", SLOW);
  await app.press("label:Line 2: Then Braga again, and Porto.");
  await app.waitFor("2 / 2", SLOW);
});
