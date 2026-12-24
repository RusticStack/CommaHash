import { SystemNative, VaultNative } from "commahash-native";
import fs from "fs/promises";
import { platform } from "nsh";
import os from "os";
import path from "path";
import process from "process";
import {
  encodeMarkdownPath,
  extFromImageMime,
  getBaseNameWithoutExt,
  isInsideFolder,
  isSupportedDocument,
  relativeMarkdownPath,
  type DocumentKind,
} from "./files";

export interface VaultNode {
  id: string;
  name: string;
  path: string;
  isDirectory: boolean;
  kind?: DocumentKind;
  children?: VaultNode[];
}

export interface VaultScanResult {
  rootPath: string;
  nodes: VaultNode[];
  /** All supported documents by lowercase path and name (with and without extension) for [[wikilinks]]. */
  noteIndex: Map<string, string>;
  /** All image assets in the vault by lowercase path and name for ![[embeds]]. */
  assetIndex: Map<string, string>;
  /** Flat list of all supported files for command palette search. */
  allFiles: { path: string; name: string; relativePath: string; kind: DocumentKind }[];
  /** The same for two scans that found the same files and folders. */
  signature: string;
}

/** Files by their lowercase path and by each of their names. A name that several have is the one's nearest the root. */
function indexFiles<T extends { path: string; relativePath: string }>(
  files: T[],
  namesOf: (file: T) => string[],
): Map<string, string> {
  const index = new Map<string, string>();
  const depths = new Map<string, number>();
  for (const file of files) {
    const depth = file.relativePath.split("/").length;
    for (const name of namesOf(file)) {
      const key = name.toLowerCase();
      if (depth >= (depths.get(key) ?? Infinity)) continue;
      depths.set(key, depth);
      index.set(key, file.path);
    }
  }
  for (const file of files) index.set(file.relativePath.toLowerCase(), file.path);
  return index;
}

/** Scans a vault folder recursively off the UI thread in native Rust for Markdown/MDX/CSV documents and image assets. */
export async function scanVaultDirectory(rootPath: string): Promise<VaultScanResult> {
  const native = await VaultNative.scanDirectory(rootPath);
  const noteIndex = indexFiles(native.allFiles, (f) => [f.name, getBaseNameWithoutExt(f.name)]);
  const assetIndex = indexFiles(native.assets, (a) => [a.name]);

  const flatNodes = native.nodes;
  const built = new Array<VaultNode>(flatNodes.length);
  const roots: VaultNode[] = [];

  for (let i = 0; i < flatNodes.length; i++) {
    const n = flatNodes[i];
    const node: VaultNode = n.isDirectory
      ? { id: n.path, name: n.name, path: n.path, isDirectory: true, children: [] }
      : {
          id: n.path,
          name: n.name,
          path: n.path,
          isDirectory: false,
          kind: (n.kind as DocumentKind | null) ?? "markdown",
        };
    built[i] = node;
    if (n.parentIdx < 0) {
      roots.push(node);
    } else {
      built[n.parentIdx].children!.push(node);
    }
  }

  const allFiles: VaultScanResult["allFiles"] = native.allFiles.map((f) => ({
    path: f.path,
    name: f.name,
    relativePath: f.relativePath,
    kind: f.kind as DocumentKind,
  }));

  const signature = [flatNodes.map((n) => n.path), native.assets.map((a) => a.path)]
    .map((paths) => paths.join("\n"))
    .join("\n\n");
  return { rootPath: native.rootPath, nodes: roots, noteIndex, assetIndex, allFiles, signature };
}

/** Lists immediate subdirectories of a directory on a background OS thread for the Folder Browser dialog. */
export async function listSubdirectories(dirPath: string): Promise<{ name: string; path: string }[]> {
  try {
    return await VaultNative.listSubdirectories(dirPath);
  } catch {
    return [];
  }
}

/** An image a note can show: `markdownSrc` is where it is, seen from the note. */
export interface NoteImage {
  savedPath: string;
  markdownSrc: string;
}

/** The folder of a note's images: the vault's `assets`, or one beside a note from outside the vault. */
function assetsFolder(vaultRoot: string | null, docPath: string | null): string {
  if (vaultRoot && (!docPath || isInsideFolder(vaultRoot, docPath))) return path.join(vaultRoot, "assets");
  const base = docPath ? path.dirname(docPath) : process.dataDir ?? os.homedir();
  return path.join(base, "assets");
}

function noteImage(vaultRoot: string | null, docPath: string | null, savedPath: string): NoteImage {
  const fromDir = docPath ? path.dirname(docPath) : vaultRoot ?? path.dirname(path.dirname(savedPath));
  return { savedPath, markdownSrc: encodeMarkdownPath(relativeMarkdownPath(fromDir, savedPath)) };
}

/** A name for the image in `folder` that no other image has; the file itself when the same image is there already. */
async function placeAsset(
  folder: string,
  preferredName: string,
  ext: string,
  isSame: (existing: string) => Promise<boolean>,
): Promise<{ target: string; exists: boolean }> {
  await fs.mkdir(folder, { recursive: true });
  const base = getBaseNameWithoutExt(preferredName).replace(/[^\p{L}\p{N}_-]+/gu, "-") || "image";
  for (let n = 1; ; n++) {
    const target = path.join(folder, `${n === 1 ? base : `${base}-${n}`}${ext}`);
    if (!(await fs.exists(target))) return { target, exists: false };
    if (await isSame(target)) return { target, exists: true };
  }
}

function sameBytes(a: Uint8Array, b: Uint8Array): boolean {
  return a.length === b.length && a.every((byte, i) => byte === b[i]);
}

/** Saves image bytes (a paste, a picked image) among the note's images. */
export async function saveImageAsset(
  vaultRoot: string | null,
  docPath: string | null,
  bytes: Uint8Array,
  mimeOrExt: string,
  preferredName?: string,
): Promise<NoteImage> {
  const ext = mimeOrExt.startsWith(".") ? mimeOrExt : extFromImageMime(mimeOrExt);
  const stamp = new Date().toISOString().replace(/[:.]/g, "-").slice(0, 19);
  const { target, exists } = await placeAsset(
    assetsFolder(vaultRoot, docPath),
    preferredName ?? `image-${stamp}`,
    ext,
    async (existing) =>
      (await fs.stat(existing)).size === bytes.length && sameBytes(await fs.readFile(existing), bytes),
  );
  if (!exists) await fs.writeFile(target, bytes);
  return noteImage(vaultRoot, docPath, target);
}

/** Makes an image file one of the note's: linked where it is inside the vault, copied to its assets otherwise. */
export async function linkImageFile(
  vaultRoot: string | null,
  docPath: string | null,
  imagePath: string,
): Promise<NoteImage> {
  const folder = assetsFolder(vaultRoot, docPath);
  if (isInsideFolder(path.dirname(folder), imagePath)) return noteImage(vaultRoot, docPath, imagePath);
  const { size } = await fs.stat(imagePath);
  const { target, exists } = await placeAsset(
    folder,
    path.basename(imagePath),
    path.extname(imagePath).toLowerCase(),
    async (existing) =>
      (await fs.stat(existing)).size === size && (await SystemNative.sameContents(existing, imagePath)),
  );
  if (!exists) await SystemNative.copyFile(imagePath, target);
  return noteImage(vaultRoot, docPath, target);
}

/* ── System Dialogs ── */

/** How long a dialog may stay open before its helper process is given up. */
const DIALOG_TIMEOUT_MS = 60 * 60 * 1000;

/** Runs the first dialog program there is: what it printed, null when the user cancelled, undefined without any. */
async function runDialog(programs: [command: string, args: string[]][]): Promise<string | null | undefined> {
  for (const [command, args] of programs) {
    try {
      const res = await process.run(command, args, { timeoutMs: DIALOG_TIMEOUT_MS });
      const out = res.stdout.trim();
      return res.code === 0 && out ? out : null;
    } catch {
      // Not installed: try the next one.
    }
  }
  return undefined;
}

function appleScriptString(value: string): string {
  return `"${value.replace(/\\/g, "\\\\").replace(/"/g, '\\"')}"`;
}

/** An AppleScript that asks with `command`, starting in `folder` when it exists. */
function appleDialog(command: string, folder: string, print: string): string[] {
  return [
    "-e",
    [
      "set startFolder to missing value",
      "try",
      `set startFolder to POSIX file ${appleScriptString(folder)} as alias`,
      "end try",
      "if startFolder is missing value then",
      `set picked to ${command}`,
      "else",
      `set picked to ${command} default location startFolder`,
      "end if",
      print,
    ].join("\n"),
  ];
}

/** Asks for documents to open. Undefined where the system has no such dialog. */
export async function pickNativeFiles(initialDir: string): Promise<string[] | undefined> {
  if (SystemNative.hasNativeDialogs()) return SystemNative.pickDocuments(initialDir);
  const out =
    platform.os === "macos"
      ? await runDialog([
          [
            "osascript",
            appleDialog(
              'choose file with prompt "Open files" multiple selections allowed true',
              initialDir,
              'set out to ""\nrepeat with f in picked\nset out to out & POSIX path of f & linefeed\nend repeat\nout',
            ),
          ],
        ])
      : await runDialog([
          ["zenity", ["--file-selection", "--multiple", "--separator=\n", "--title=Open files", `--filename=${initialDir}/`]],
          ["kdialog", ["--getopenfilename", initialDir, "--multiple", "--separate-output", "--title", "Open files"]],
        ]);
  if (out === undefined) return undefined;
  return out ? out.split("\n").filter(Boolean) : [];
}

/** Opens the native OS Folder Picker on Windows, macOS, and Linux. */
export async function pickNativeFolder(initialDir: string = safeHomeDir()): Promise<string | null> {
  if (SystemNative.hasNativeDialogs()) return SystemNative.pickFolder(initialDir);
  if (platform.os === "macos") {
    const picked = await runDialog([
      ["osascript", appleDialog('choose folder with prompt "Open vault folder"', initialDir, "POSIX path of picked")],
    ]);
    return picked?.replace(/(.)\/+$/, "$1") ?? null;
  }
  const picked = await runDialog([
    ["zenity", ["--file-selection", "--directory", "--title=Open vault folder", `--filename=${initialDir}/`]],
    ["kdialog", ["--getexistingdirectory", initialDir, "--title", "Open vault folder"]],
  ]);
  return picked ?? null;
}

/** Asks where to save a file. Null when the user cancelled, undefined where the system has no such dialog. */
export async function pickNativeSaveFile(
  defaultFileName: string,
  extension: string,
  initialDir: string,
): Promise<string | null | undefined> {
  if (SystemNative.hasNativeDialogs()) {
    return SystemNative.pickSavePath(initialDir, defaultFileName, extension);
  }
  if (platform.os === "macos") {
    const command = `choose file name with prompt "Save as" default name ${appleScriptString(defaultFileName)}`;
    return runDialog([["osascript", appleDialog(command, initialDir, "POSIX path of picked")]]);
  }
  const defaultPath = path.join(initialDir, defaultFileName);
  return runDialog([
    [
      "zenity",
      [
        "--file-selection",
        "--save",
        "--confirm-overwrite",
        "--title=Save as",
        `--filename=${defaultPath}`,
        `--file-filter=*.${extension}`,
      ],
    ],
    ["kdialog", ["--getsavefilename", defaultPath, `*.${extension}`]],
  ]);
}

/** Platform-native label for revealing a file in the OS file manager. */
export function revealActionLabel(): string {
  if (platform.os === "macos") return "Reveal in Finder";
  if (platform.os === "linux") return "Show in Folder";
  return "Reveal in File Explorer";
}

/** Shows a file, selected in its folder, in Windows Explorer, macOS Finder, or the Linux file manager. */
export async function revealInExplorer(filePath: string): Promise<void> {
  await SystemNative.revealFile(filePath);
}

/** Safe home directory lookup with fallback. */
export function safeHomeDir(): string {
  try {
    return os.homedir();
  } catch {
    return process.dataDir ?? ".";
  }
}

/** Finds or bootstraps a ready-to-use Sample Vault on disk so CommaHash always launches cleanly. */
export async function resolveInitialVaultPath(): Promise<string> {
  // Check project directory's bundled sample-vault first during development
  const devCandidate = path.resolve("sample-vault");
  try {
    if (await fs.exists(devCandidate)) {
      const st = await fs.stat(devCandidate);
      if (st.isDirectory()) return devCandidate;
    }
  } catch {
    // Ignore
  }

  const targetDir = process.dataDir
    ? path.join(process.dataDir, "sample-vault")
    : path.join(safeHomeDir(), "CommaHash-Vault");
  await ensureSeededVault(targetDir);
  return targetDir;
}

/** Seeds a compact sample vault into `targetDir` if it has no supported documents yet. */
async function ensureSeededVault(targetDir: string): Promise<void> {
  try {
    await fs.mkdir(targetDir, { recursive: true });
    const existing = await fs.readdir(targetDir);
    if (existing.some((n) => isSupportedDocument(n))) return;

    await fs.writeFile(
      path.join(targetDir, "Welcome.md"),
      [
        "---",
        "title: Welcome to CommaHash",
        "date: 2026-12-10",
        "tags:",
        "  - workspace",
        "  - guide",
        "status: active",
        "---",
        "",
        "# Welcome to CommaHash",
        "",
        "CommaHash is a calm, native desktop workspace for reading and authoring **Markdown**, **MDX**, **Obsidian notes**, and **CSV sheets** in one unified visual language.",
        "",
        "> [!tip] Keyboard-first workflow",
        "> Press `Ctrl+P` to jump to any file, `Ctrl+Shift+P` for commands, `Ctrl+E` to switch between Live and Source editing, and `Ctrl+Shift+A` for A4 Page Preview.",
        "",
        "## Linked Vault Documents",
        "",
        "- Review quarterly figures in [[Quarterly Metrics.csv]]",
        "- Explore MDX components in [[Architecture Overview.mdx]]",
        "",
        "## Formatting & Structure",
        "",
        "- [x] Open vault folders and individual files",
        "- [x] Live rich-text editing with Markdown shortcuts",
        "- [x] Unified A4 page preview and PDF / DOCX export",
        "- [ ] Add your own notes or drop images directly into the editor",
        "",
        "| Feature | Shortcut | Mode |",
        "| --- | --- | --- |",
        "| Command Palette | `Ctrl+Shift+P` | Global |",
        "| Quick File Switcher | `Ctrl+P` | Global |",
        "| Toggle Sidebar | `Ctrl+B` | Global |",
        "| A4 Page Preview | `Ctrl+Shift+A` | Document |",
        "| Export PDF / DOCX | `Ctrl+Shift+E` | Document |",
        "",
      ].join("\n"),
    );

    await fs.writeFile(
      path.join(targetDir, "Quarterly Metrics.csv"),
      [
        "Quarter,Region,Active Users,ARR (USD),Retention %,NPS",
        "2026-Q1,North America,18420,1420000,96.4%,64",
        "2026-Q1,Europe,12180,945000,95.8%,61",
        "2026-Q1,Asia-Pacific,9340,688000,94.9%,59",
        "2026-Q2,North America,21650,1695000,97.1%,67",
        "2026-Q2,Europe,14890,1152000,96.3%,63",
        "2026-Q2,Asia-Pacific,11420,842000,95.6%,62",
        "2026-Q3,North America,25110,1980000,97.4%,70",
        "2026-Q3,Europe,17440,1368000,96.9%,66",
        "2026-Q3,Asia-Pacific,13980,1045000,96.2%,65",
        "2026-Q4,North America,29400,2340000,97.8%,72",
        "2026-Q4,Europe,20310,1610000,97.2%,69",
        "2026-Q4,Asia-Pacific,16750,1265000,96.8%,68",
      ].join("\n"),
    );

    await fs.writeFile(
      path.join(targetDir, "Architecture Overview.mdx"),
      [
        "---",
        "title: Architecture Overview",
        "tags:",
        "  - architecture",
        "  - mdx",
        "---",
        "",
        "# Architecture Overview",
        "",
        "CommaHash renders `.md`, `.mdx`, and `.csv` through one shared token system so documents and tables always share the same spacing, typography, and contrast.",
        "",
        "> [!note] Native Windows Rendering",
        "> Built on Native Shell (NSH) with Win32 and Direct2D for crisp text, native scrolling, and instant cold start.",
        "",
        "```ts",
        "export interface WorkspaceDocument {",
        "  id: string;",
        "  kind: 'markdown' | 'mdx' | 'csv';",
        "  content: string;",
        "  dirty: boolean;",
        "}",
        "```",
        "",
        "See [[Welcome]] to return to the guide.",
        "",
      ].join("\n"),
    );
  } catch {
    // Non-fatal if directory is read-only
  }
}
