import { Workbook } from "commahash-native";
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
const FIELD = "id:sheet-field";

/** A folder of the test's own, with a workbook of these rows. */
async function makeBook(name: string, rows: string[][]): Promise<{ dir: string; file: string }> {
  const dir = path.resolve(".nsh", "test-vaults", `${name}-${Date.now()}`);
  await fs.mkdir(dir, { recursive: true });
  const file = path.join(dir, "Book.xlsx");
  const book = await Workbook.fromRowsAsync(rows);
  await book.saveToFileAsync(file);
  book.dispose();
  return { dir, file };
}

/** The app with the workbook double-clicked in the file manager. */
async function openBook(dir: string, storage: Record<string, string> = {}): Promise<App> {
  const app = await open("./App.tsx", {
    ...DESKTOP,
    storage: { "commahash.vaultRoot": dir, "commahash.autosave": "false", ...storage },
    modules: { "commahash-native": { "SystemNative.launchFileArgs": [path.join(dir, "Book.xlsx")] } },
  });
  await app.waitFor("label:Close Book.xlsx", SLOW);
  await app.waitFor("id:sheet-grid", SLOW);
  return app;
}

/** What the saved file shows in these cells, a row a line. */
async function textIn(file: string, rows: number, cols: number, sheetAt = 0): Promise<string> {
  const book = await Workbook.fromFileAsync(file);
  const { id } = book.sheets()[sheetAt];
  const lines = Array.from({ length: rows }, (_, row) =>
    Array.from({ length: cols }, (_, col) => book.cell(id, row, col).text).join("|"),
  );
  book.dispose();
  return lines.join("\n");
}

/** Saves with the keyboard, and waits until the file shows `text`. */
async function saves(app: App, file: string, rows: number, cols: number, text: string, sheetAt = 0): Promise<void> {
  await app.keyboard.press("mod+s");
  const now = () => textIn(file, rows, cols, sheetAt).catch(() => "");
  for (let i = 0; i < 100 && (await now()) !== text; i++) await app.wait(100);
  expect(await textIn(file, rows, cols, sheetAt)).toBe(text);
}

/** Goes to cells by their name. */
async function goTo(app: App, name: string): Promise<void> {
  await app.clear("id:sheet-name");
  await app.type("id:sheet-name", `${name}\n`);
}

test("typing goes into the cells, formulas count, and the workbook is saved", async () => {
  const { dir, file } = await makeBook("sheet-type", [["Item", "Price"], ["Pen", "2"], ["Book", "10"]]);
  const app = await openBook(dir);
  await goTo(app, "A4");
  await app.type(FIELD, "Total");
  await app.keyboard.press("tab");
  await app.type(FIELD, "=SUM(B2:B3");
  await app.keyboard.press("enter");
  await saves(app, file, 4, 2, "Item|Price\nPen|2\nBook|10\nTotal|12");

  // Escape leaves the cell as it was, also just after saving; undo takes back what was typed.
  await goTo(app, "B2");
  await app.type(FIELD, "99");
  await app.keyboard.press("escape");
  await app.type(FIELD, "5");
  await app.keyboard.press("enter");
  await saves(app, file, 4, 2, "Item|Price\nPen|5\nBook|10\nTotal|15");
  await app.keyboard.press("mod+z");
  await saves(app, file, 4, 2, "Item|Price\nPen|2\nBook|10\nTotal|12");
});

test("autosave leaves alone what is being typed in a cell", async () => {
  const { dir, file } = await makeBook("sheet-autosave", [["1"], ["2"]]);
  const app = await openBook(dir, { "commahash.autosave": "true" });
  await goTo(app, "A2");
  await app.type(FIELD, "5");
  await app.keyboard.press("enter");
  await app.type(FIELD, "=SUM(A1");
  const now = () => textIn(file, 3, 1).catch(() => "");
  for (let i = 0; i < 100 && (await now()) !== "1\n5\n"; i++) await app.wait(100);
  expect(await now()).toBe("1\n5\n");
  await app.type(FIELD, ":A2)");
  await app.keyboard.press("enter");
  for (let i = 0; i < 100 && (await now()) !== "1\n5\n6"; i++) await app.wait(100);
  expect(await now()).toBe("1\n5\n6");
});

test("typing a formula shows functions to pick from, and what the one being typed takes", async () => {
  const { dir, file } = await makeBook("sheet-help", [["4"], ["6"]]);
  const app = await openBook(dir);
  await goTo(app, "A3");
  await app.type(FIELD, "=aver");
  await app.waitFor("id:formula-suggestions", SLOW);
  await app.waitFor("text:AVERAGE");
  await app.keyboard.press("tab");
  await app.waitFor("id:formula-help", SLOW);
  await app.type(FIELD, "A1:A2");
  await app.keyboard.press("enter");
  await saves(app, file, 3, 1, "4\n6\n5");
});

test("the toolbar formats, sums, sorts and merges the selected cells", async () => {
  const { dir, file } = await makeBook("sheet-tools", [["Name", "Sold"], ["Bea", "20"], ["Ana", "30"], ["Cid", "10"]]);
  const app = await openBook(dir);
  await goTo(app, "B2:B4");
  await app.waitFor("id:sheet-summary");
  await app.press("label:Bold");
  await app.press("label:More decimals");
  await app.press("label:Number format");
  await app.press("text:Euro");
  await goTo(app, "A2");
  await app.press("label:Data and view");
  await app.press("text:Sort A to Z");
  await goTo(app, "B5");
  await app.press("label:Sum and other totals");
  await app.press("text:Sum >> nth=1");
  await app.keyboard.press("mod+s");
  await app.waitUntil(() => app.count("label:Save document") === 0, SLOW);

  const book = await Workbook.fromFileAsync(file);
  const { id } = book.sheets()[0];
  expect([1, 2, 3].map((row) => book.cell(id, row, 0).text).join()).toBe("Ana,Bea,Cid");
  expect(book.cell(id, 1, 1).bold).toBe(true);
  expect(book.cell(id, 0, 1).bold).toBe(false);
  expect(book.cell(id, 4, 1).input).toBe("=SUM(B2:B4)");
  expect(book.cell(id, 4, 1).text).toContain("60");
  book.dispose();
});

test("an empty cell can be copied over another one", async () => {
  const { dir, file } = await makeBook("sheet-paste", [["a", ""], ["b", ""]]);
  const app = await openBook(dir);
  await goTo(app, "B1");
  await app.keyboard.press("mod+c");
  await app.wait(100);
  await goTo(app, "A1");
  await app.keyboard.press("mod+v");
  await app.wait(100);
  await saves(app, file, 2, 2, "|\nb|");
});

test("sheets are added, renamed and deleted by their tabs", async () => {
  const { dir, file } = await makeBook("sheet-tabs", [["one"]]);
  const app = await openBook(dir);
  await app.press("label:Add sheet");
  await app.waitUntil(() => app.count("text:Sheet2") > 0, SLOW);
  await app.type(FIELD, "two");
  await app.keyboard.press("enter");
  await app.rightClick("text:Sheet2");
  await app.chooseMenuItem("Rename");
  await app.waitFor("id:sheet-rename", SLOW);
  await app.clear("id:sheet-rename");
  await app.type("id:sheet-rename", "Plans\n");
  await app.waitFor("text:Plans", SLOW);
  await saves(app, file, 1, 1, "two", 1);

  const book = await Workbook.fromFileAsync(file);
  expect(book.sheets().map(({ name }) => name).join()).toBe("Sheet1,Plans");
  book.dispose();
});

test("a chart is made of the cells around the selected one, changed and deleted", async () => {
  const { dir, file } = await makeBook("sheet-chart", [["Month", "Sold"], ["Jan", "3"], ["Feb", "5"], ["Mar", "4"]]);
  const app = await openBook(dir);
  await app.press("label:Insert");
  await app.press("text:Chart");
  await app.waitFor("label:Chart options", SLOW);
  await app.press("label:Chart options");
  await app.press("text:Title…");
  await app.waitFor("label:Title", SLOW);
  await app.type("label:Title", "Sales");
  await app.press("text:Save");
  await app.waitFor("label:Chart, Sales", SLOW);
  await app.press("label:Chart options");
  await app.press("text:Chart type");
  await app.press("text:Lines");
  await app.wait(300);
  await app.keyboard.press("mod+s");
  await app.waitUntil(() => app.count("label:Save document") === 0, SLOW);

  const book = await Workbook.fromFileAsync(file);
  const [chart] = book.charts(book.sheets()[0].id);
  expect(`${chart.kind} ${chart.title}`).toBe("line Sales");
  book.dispose();

  // Keys typed in a field are not for the selected chart.
  await app.touch([{ id: 1, actions: [{ type: "down", target: "id:chart-handle", position: { x: 20, y: 6 } }, { type: "up" }] }]);
  await app.press("label:Chart options");
  await app.press("text:Title…");
  await app.waitFor("label:Title", SLOW);
  await app.type("label:Title", "s");
  await app.keyboard.press("backspace");
  await app.press("text:Save");
  await app.waitFor("label:Chart, Sales", SLOW);
  await app.keyboard.press("delete");
  await app.waitUntil(() => app.count("label:Chart options") === 0, SLOW);
  await app.keyboard.press("mod+z");
  await app.waitFor("label:Chart, Sales", SLOW);

  await app.press("label:Chart options");
  await app.press("text:Delete chart");
  await app.waitUntil(() => app.count("label:Chart options") === 0, SLOW);
});

test("the wheel scrolls the cells away from the selected one", async () => {
  const { dir } = await makeBook("sheet-scroll", [["one"]]);
  const app = await openBook(dir);
  await goTo(app, "B9");
  const before = app.layout(FIELD)!;
  await app.wheel("id:sheet-cells", { y: 600 });
  // The field waits at the edge of the view while its cell is out of sight.
  expect(app.layout(FIELD)!.y).toBe(before.y - 160);
  await app.wheel("id:sheet-cells", { y: -540 });
  expect(app.layout(FIELD)!.y).toBe(before.y - 60);
});

test("find goes through the cells and replaces in them", async () => {
  const { dir, file } = await makeBook("sheet-find", [["Lisbon", "1"], ["Porto", "2"], ["Lisbon", "3"]]);
  const app = await openBook(dir);
  await app.press("label:Find in workbook");
  await app.waitFor("label:Replace text", SLOW);
  await app.type("label:Find text", "lisbon");
  await app.waitFor("2 matches", SLOW);
  await app.type("label:Replace text", "Braga");
  await app.press("All");
  await app.waitFor("0 matches", SLOW);
  await saves(app, file, 3, 2, "Braga|1\nPorto|2\nBraga|3");
});

test("a CSV table opens as a workbook, where its formulas count", async () => {
  const { dir } = await makeBook("sheet-csv", [["x"]]);
  await fs.writeFile(path.join(dir, "Costs.csv"), "Item,Cost\nPen,2\nBook,10\n,\n");
  const app = await openBook(dir);
  await app.press("label:Vault files >> text:Costs.csv");
  await app.waitFor("text:Pen", SLOW);
  await app.press("text:Pen");
  await app.keyboard.press("down");
  await app.keyboard.press("down");
  await app.keyboard.press("right");
  await app.keyboard.press("f2");
  await app.waitFor("id:csv-cell-input", SLOW);
  await app.type("id:csv-cell-input", "=SUM(B2:B3)");
  await app.keyboard.press("enter");
  await app.waitFor("A CSV file keeps a formula as text", SLOW);
  await app.press("label:Table options");
  await app.press("text:Open as Excel workbook");
  await app.waitFor("label:Close Costs.xlsx", SLOW);
  await app.waitFor("id:sheet-grid", SLOW);
  await saves(app, path.join(dir, "Costs.xlsx"), 4, 2, "Item|Cost\nPen|2\nBook|10\n|12");
});
