import fs from "fs/promises";
import { expect, open, test } from "nsh/test";
import path from "path";
import process from "process";

const DESKTOP_PLATFORM: "windows" | "macos" | "linux" =
  process.platform === "macos" ? "macos" : process.platform === "linux" ? "linux" : "windows";
const DESKTOP = { platform: DESKTOP_PLATFORM, width: 1320, height: 840 };

test("launches CommaHash, loads sample vault, and switches Markdown view modes", async () => {
  const app = await open("./App.tsx", DESKTOP);
  await app.waitFor("id:mode-reading");

  // Format bar is collapsed by default; verify it toggles open cleanly
  await app.press("id:toggle-format-bar");
  await app.waitFor("role:button[Bold]");
  await app.press("id:toggle-format-bar");

  // Switch to Reading view and verify Obsidian callouts & wikilinks render
  await app.press("id:mode-reading");
  await app.waitFor("Keyboard-First Studio");
  await app.waitFor("Quarterly Metrics.csv");

  // Switch to Source mode
  await app.press("id:mode-source");
  await app.waitFor("Wrap");

  // Switch to A4 Pages preview mode and verify multi-page virtualized layout
  await app.press("id:mode-a4");
  await app.waitFor("3 pages");
  await app.waitFor("Page 1 of 3");
  await app.waitFor("Page 2 of 3");

  // Toggle back to Live editor and verify keyboard shortcut for Source mode
  await app.press("id:mode-live");
  await app.waitFor("Properties (5)");
  await app.keyboard.press("mod+e");
  await app.waitFor("Wrap");
  await app.keyboard.press("mod+e");
  await app.waitFor("Properties (5)");
});

test("opens CSV sheet, filters rows, toggles density, adds a row, and previews CSV in A4 mode", async () => {
  const csvPath = path.resolve("sample-vault", "Quarterly Metrics.csv");
  const originalCsv = await fs.readFile(csvPath, "utf8");
  try {
    const app = await open("./App.tsx", {
      ...DESKTOP,
      storage: { "commahash.autosave": "false" },
    });
    await app.waitFor("Quarterly Metrics.csv");

    // Open CSV from vault sidebar tree
    await app.press("Quarterly Metrics.csv");
    await app.waitFor("id:csv-filter-input");
    await app.waitFor("22 rows · 8 cols");

    // Toggle table density between Cozy and Compact
    await app.press("id:csv-density-btn");
    await app.waitFor("Compact");
    await app.press("id:csv-density-btn");
    await app.waitFor("Cozy");

    // Filter rows to Europe only
    await app.type("id:csv-filter-input", "Europe");
    await app.waitFor("6 / 22 rows");

    // Clear filter and add a row (autosave disabled so sample-vault stays clean)
    await app.clear("id:csv-filter-input");
    await app.press("id:csv-add-row-btn");
    await app.waitFor("23 rows · 8 cols");

    // Switch CSV to A4 Page Preview
    await app.press("id:mode-a4");
    await app.waitFor("CommaHash · Tabular Sheet");
  } finally {
    await fs.writeFile(csvPath, originalCsv);
  }
});

test("command palette, theme menu, sidebar toggle, and dialogs work end-to-end", async () => {
  const app = await open("./App.tsx", DESKTOP);
  await app.waitFor("id:mode-reading");

  // Toggle collapsible sidebar filter while the sidebar layout is settled
  await app.waitFor("id:sidebar-filter-toggle");
  await app.press("id:sidebar-filter-toggle");
  await app.waitFor("id:sidebar-filter");
  await app.press("id:sidebar-filter-toggle");

  // Toggle sidebar closed and open again
  await app.press("id:toggle-sidebar-btn");
  await app.press("id:toggle-sidebar-btn");
  await app.waitFor("id:sidebar-filter-toggle");

  // Open Command Palette via keyboard shortcut (no permanent search bar in title bar)
  await app.keyboard.press("mod+k");
  await app.waitFor("id:command-palette-dialog");
  await app.type("id:command-palette-dialog", "Theme: Light");
  await app.press("Theme: Light");
  await app.waitFor("id:mode-reading");

  // Open Theme menu and switch to Dark then Light
  await app.press("id:theme-menu-trigger");
  await app.waitFor("Dark");
  await app.press("Dark");
  await app.press("id:theme-menu-trigger");
  await app.waitFor("Light");
  await app.press("Light");

  // Open Export dialog and export a real PDF and DOCX to .nsh/test-exports/
  const outDir = path.resolve(".nsh", "test-exports");
  const pdfOut = path.join(outDir, "Welcome-test.pdf");
  const docxOut = path.join(outDir, "Welcome-test.docx");
  // The dialog asks before it replaces a file.
  await fs.unlink(pdfOut).catch(() => {});
  await fs.unlink(docxOut).catch(() => {});

  await app.press("id:doc-export-btn");
  await app.waitFor("id:export-dialog");
  await app.clear("id:export-path-input");
  await app.type("id:export-path-input", pdfOut);
  await app.press("id:confirm-export-btn");
  await app.waitFor("id:reveal-export-btn");

  // Switch format to Word (.docx) and export DOCX
  await app.press("Word (.docx)");
  await app.clear("id:export-path-input");
  await app.type("id:export-path-input", docxOut);
  await app.press("id:confirm-export-btn");

  const pdfBytes = await fs.readFile(pdfOut);
  // The button of the PDF export is still there, so only the file says that this export is done.
  let docxBytes = await fs.readFile(docxOut).catch(() => null);
  for (let tries = 0; !docxBytes?.length && tries < 200; tries++) {
    await app.wait(50);
    docxBytes = await fs.readFile(docxOut).catch(() => null);
  }
  if (!docxBytes?.length) throw new Error(`${docxOut} was not written`);
  expect(new TextDecoder().decode(pdfBytes.subarray(0, 8))).toBe("%PDF-1.4");
  expect(docxBytes[0]).toBe(0x50);
  expect(docxBytes[1]).toBe(0x4b);

  await app.press("role:button[Close]");

  // Open Default File Associations dialog via Command Palette and verify format checklist renders
  await app.keyboard.press("mod+k");
  await app.waitFor("id:command-palette-dialog");
  await app.type("id:command-palette-dialog", "Default App");
  await app.waitFor("Set CommaHash as Default App…");
  await app.press("Set CommaHash as Default App…");
  await app.waitFor("id:default-apps-dialog");
  await app.waitFor("Markdown (.md)");
  await app.waitFor("CSV Table (.csv)");
  await app.press("role:button[Close]");
});
