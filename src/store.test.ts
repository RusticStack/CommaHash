import fs from "fs/promises";
import { expect, test } from "nsh/test";
import path from "path";
import { exportTab } from "./features/export/exportTab";
import {
  openFileFromDisk,
  registerTabFlush,
  setTabViewMode,
  syncTabsWithDisk,
  tabCsvSheet,
  tabDirty,
  updateCsvTabCell,
  updateTabContent,
} from "./store";

/** A table in its tab, with "mine" typed in the note of bravo and not yet applied. */
async function typeInCell(name: string): Promise<{ file: string; tabId: string }> {
  const dir = path.resolve(".nsh", "test-vaults", `${name}-${Date.now()}`);
  await fs.mkdir(dir, { recursive: true });
  const file = path.join(dir, "Sheet.csv");
  await fs.writeFile(file, "Name,Note\nalpha,first\nbravo,second\n");
  const tabId = (await openFileFromDisk(file))!;
  registerTabFlush(tabId, () => {
    registerTabFlush(tabId, null);
    updateCsvTabCell(tabId, 1, 1, "mine");
  });
  return { file, tabId };
}

test("what is typed in a cell stays in its row when another program changes the table", async () => {
  const { file, tabId } = await typeInCell("outside");
  await fs.writeFile(file, "Name,Note\nnew,row\nalpha,first\nbravo,second\n");
  await syncTabsWithDisk();
  expect(tabDirty(tabId)).toBe(true);
  expect(tabCsvSheet(tabId).serialize()).toBe("Name,Note\nalpha,first\nbravo,mine\n");
});

test("an exported table has what is typed in a cell", async () => {
  const { file, tabId } = await typeInCell("export");
  await exportTab(tabId, "pdf", file.replace(".csv", ".pdf"));
  expect(tabCsvSheet(tabId).cellValue(1, 1)).toBe("mine");
});

test("a table emptied in Source after an edit counts as changed", async () => {
  const { tabId } = await typeInCell("emptied");
  setTabViewMode(tabId, "source");
  updateTabContent(tabId, "");
  expect(tabDirty(tabId)).toBe(true);
});
