import fs from "fs/promises";
import { platform } from "nsh";
import os from "os";
import path from "path";
import process from "process";
import {
  classifyDocument,
  extFromImageMime,
  getBaseNameWithoutExt,
  isImageFile,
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
  /** All supported documents indexed by lowercase basename (with and without extension) for [[wikilinks]]. */
  noteIndex: Map<string, string>;
  /** All image assets in the vault indexed by lowercase filename for ![[embeds]]. */
  assetIndex: Map<string, string>;
  /** Flat list of all supported files for command palette search. */
  allFiles: { path: string; name: string; relativePath: string; kind: DocumentKind }[];
}

const IGNORED_DIRS = new Set([
  ".git",
  ".nsh",
  "node_modules",
  "target",
  ".obsidian",
  ".vscode",
  "dist",
  "build",
]);

const NAME_COLLATOR =
  typeof Intl !== "undefined" && typeof Intl.Collator === "function"
    ? new Intl.Collator(undefined, { sensitivity: "base" })
    : null;

function compareNames(a: string, b: string): number {
  return NAME_COLLATOR ? NAME_COLLATOR.compare(a, b) : a.toLowerCase().localeCompare(b.toLowerCase());
}

/** Scans a vault folder recursively in parallel for supported Markdown/MDX/CSV documents and image assets. */
export async function scanVaultDirectory(rootPath: string): Promise<VaultScanResult> {
  const noteIndex = new Map<string, string>();
  const assetIndex = new Map<string, string>();
  const allFiles: VaultScanResult["allFiles"] = [];

  async function walk(dirPath: string, relPrefix: string, depth: number): Promise<VaultNode[]> {
    if (depth > 8) return [];
    let entries;
    try {
      entries = await fs.readdir(dirPath, { withFileTypes: true });
    } catch {
      return [];
    }

    const subDirTasks: Promise<VaultNode | null>[] = [];
    const files: VaultNode[] = [];

    for (let i = 0; i < entries.length; i++) {
      const entry = entries[i];
      const name = entry.name;
      if (name.charCodeAt(0) === 46 && name !== ".md") continue;
      const fullPath = path.join(dirPath, name);
      const relPath = relPrefix ? `${relPrefix}/${name}` : name;

      if (entry.isDirectory()) {
        if (IGNORED_DIRS.has(name)) continue;
        subDirTasks.push(
          walk(fullPath, relPath, depth + 1).then((children) =>
            children.length > 0
              ? {
                  id: fullPath,
                  name,
                  path: fullPath,
                  isDirectory: true,
                  children,
                }
              : null,
          ),
        );
      } else if (isImageFile(fullPath)) {
        assetIndex.set(name.toLowerCase(), fullPath);
        assetIndex.set(relPath.toLowerCase(), fullPath);
      } else if (isSupportedDocument(fullPath)) {
        const kind = classifyDocument(fullPath)!;
        const baseNoExt = getBaseNameWithoutExt(fullPath).toLowerCase();
        noteIndex.set(name.toLowerCase(), fullPath);
        if (!noteIndex.has(baseNoExt)) {
          noteIndex.set(baseNoExt, fullPath);
        }
        noteIndex.set(relPath.toLowerCase(), fullPath);
        allFiles.push({ path: fullPath, name, relativePath: relPath, kind });
        files.push({
          id: fullPath,
          name,
          path: fullPath,
          isDirectory: false,
          kind,
        });
      }
    }

    const resolvedDirs = subDirTasks.length > 0 ? await Promise.all(subDirTasks) : [];
    const dirs: VaultNode[] = [];
    for (let i = 0; i < resolvedDirs.length; i++) {
      const d = resolvedDirs[i];
      if (d) dirs.push(d);
    }

    dirs.sort((a, b) => compareNames(a.name, b.name));
    files.sort((a, b) => compareNames(a.name, b.name));
    return dirs.length === 0 ? files : files.length === 0 ? dirs : [...dirs, ...files];
  }

  const nodes = await walk(rootPath, "", 0);
  return { rootPath, nodes, noteIndex, assetIndex, allFiles };
}

/** Lists immediate subdirectories of a directory for the in-app Folder Browser dialog. */
export async function listSubdirectories(dirPath: string): Promise<{ name: string; path: string }[]> {
  try {
    const entries = await fs.readdir(dirPath, { withFileTypes: true });
    return entries
      .filter((e) => e.isDirectory() && e.name.charCodeAt(0) !== 46 && !IGNORED_DIRS.has(e.name))
      .map((e) => ({ name: e.name, path: path.join(dirPath, e.name) }))
      .sort((a, b) => compareNames(a.name, b.name));
  } catch {
    return [];
  }
}

/** Saves raw image bytes into the vault's `assets/` folder and returns a Markdown-friendly relative path. */
export async function saveImageAsset(
  vaultRoot: string | null,
  docPath: string | null,
  bytes: Uint8Array,
  mimeOrExt: string,
  preferredName?: string,
): Promise<{ savedPath: string; markdownSrc: string }> {
  const ext = mimeOrExt.startsWith(".") ? mimeOrExt : extFromImageMime(mimeOrExt);
  const stamp = new Date().toISOString().replace(/[:.]/g, "-").slice(0, 19);
  const safeBase = preferredName
    ? getBaseNameWithoutExt(preferredName).replace(/[^a-zA-Z0-9_-]/g, "-")
    : `image-${stamp}`;
  const fileName = `${safeBase}${ext}`;

  const baseDir = vaultRoot ?? (docPath ? path.dirname(docPath) : process.dataDir ?? os.homedir());
  const assetsDir = path.join(baseDir, "assets");
  await fs.mkdir(assetsDir, { recursive: true });
  const savedPath = path.join(assetsDir, fileName);
  await fs.writeFile(savedPath, bytes);

  const fromDir = docPath ? path.dirname(docPath) : baseDir;
  const markdownSrc = relativeMarkdownPath(fromDir, savedPath);
  return { savedPath, markdownSrc };
}

function escapeAppleScriptString(value: string): string {
  return value.replace(/\\/g, "\\\\").replace(/"/g, '\\"');
}

/** Opens the native OS Folder Picker on Windows, macOS, and Linux. */
export async function pickNativeFolder(initialDir?: string): Promise<string | null> {
  const start = initialDir ?? safeHomeDir();

  if (platform.os === "windows") {
    try {
      const startDir = start.replace(/'/g, "''");
      const script = [
        "Add-Type -AssemblyName System.Windows.Forms;",
        "$d = New-Object System.Windows.Forms.FolderBrowserDialog;",
        "$d.Description = 'Open Vault Folder in CommaHash';",
        "$d.UseDescriptionForTitle = $true;",
        `if (Test-Path '${startDir}') { $d.SelectedPath = '${startDir}'; }`,
        "if ($d.ShowDialog() -eq [System.Windows.Forms.DialogResult]::OK) { Write-Output $d.SelectedPath }",
      ].join(" ");
      const res = await process.run("powershell.exe", ["-NoProfile", "-STA", "-Command", script], {
        timeoutMs: 120000,
      });
      const out = res.stdout.trim();
      return out.length > 0 ? out : null;
    } catch {
      return null;
    }
  }

  if (platform.os === "macos") {
    try {
      const escaped = escapeAppleScriptString(start);
      const script = `try\nset defaultDir to POSIX file "${escaped}"\nPOSIX path of (choose folder with prompt "Open Vault Folder in CommaHash" default location defaultDir)\non error\nPOSIX path of (choose folder with prompt "Open Vault Folder in CommaHash")\nend try`;
      const res = await process.run("osascript", ["-e", script], { timeoutMs: 120000 });
      if (res.code !== 0) return null;
      const out = res.stdout.trim().replace(/\/+$/, "");
      return out.length > 0 ? out : null;
    } catch {
      return null;
    }
  }

  if (platform.os === "linux") {
    try {
      const res = await process.run(
        "zenity",
        ["--file-selection", "--directory", "--title=Open Vault Folder in CommaHash", `--filename=${start}/`],
        { timeoutMs: 120000 },
      );
      if (res.code === 0 && res.stdout.trim()) return res.stdout.trim();
    } catch {
      // Fall through to kdialog
    }
    try {
      const res = await process.run(
        "kdialog",
        ["--getexistingdirectory", start, "--title", "Open Vault Folder in CommaHash"],
        { timeoutMs: 120000 },
      );
      if (res.code === 0 && res.stdout.trim()) return res.stdout.trim();
    } catch {
      // Non-fatal
    }
    return null;
  }

  return null;
}

/** Opens the native OS Save File dialog for DOCX or PDF export on Windows, macOS, and Linux. */
export async function pickNativeSaveFile(
  defaultFileName: string,
  format: "pdf" | "docx",
  initialDir?: string,
): Promise<string | null> {
  const start = initialDir ?? safeHomeDir();

  if (platform.os === "windows") {
    try {
      const startDir = start.replace(/'/g, "''");
      const safeName = defaultFileName.replace(/'/g, "''");
      const filter =
        format === "pdf"
          ? "PDF Document (*.pdf)|*.pdf|All Files (*.*)|*.*"
          : "Word Document (*.docx)|*.docx|All Files (*.*)|*.*";
      const script = [
        "Add-Type -AssemblyName System.Windows.Forms;",
        "$d = New-Object System.Windows.Forms.SaveFileDialog;",
        `$d.Title = 'Export ${format.toUpperCase()} — CommaHash';`,
        `$d.Filter = '${filter}';`,
        `$d.FileName = '${safeName}';`,
        `if (Test-Path '${startDir}') { $d.InitialDirectory = '${startDir}'; }`,
        "if ($d.ShowDialog() -eq [System.Windows.Forms.DialogResult]::OK) { Write-Output $d.FileName }",
      ].join(" ");
      const res = await process.run("powershell.exe", ["-NoProfile", "-STA", "-Command", script], {
        timeoutMs: 120000,
      });
      const out = res.stdout.trim();
      return out.length > 0 ? out : null;
    } catch {
      return null;
    }
  }

  if (platform.os === "macos") {
    try {
      const escapedDir = escapeAppleScriptString(start);
      const escapedName = escapeAppleScriptString(defaultFileName);
      const script = `try\nset defaultDir to POSIX file "${escapedDir}"\nPOSIX path of (choose file name with prompt "Export ${format.toUpperCase()} — CommaHash" default name "${escapedName}" default location defaultDir)\non error\nPOSIX path of (choose file name with prompt "Export ${format.toUpperCase()} — CommaHash" default name "${escapedName}")\nend try`;
      const res = await process.run("osascript", ["-e", script], { timeoutMs: 120000 });
      if (res.code !== 0) return null;
      const out = res.stdout.trim();
      return out.length > 0 ? out : null;
    } catch {
      return null;
    }
  }

  if (platform.os === "linux") {
    const defaultPath = path.join(start, defaultFileName);
    const filter = format === "pdf" ? "PDF Document | *.pdf" : "Word Document | *.docx";
    try {
      const res = await process.run(
        "zenity",
        [
          "--file-selection",
          "--save",
          "--confirm-overwrite",
          `--title=Export ${format.toUpperCase()} — CommaHash`,
          `--filename=${defaultPath}`,
          `--file-filter=${filter}`,
        ],
        { timeoutMs: 120000 },
      );
      if (res.code === 0 && res.stdout.trim()) return res.stdout.trim();
    } catch {
      // Fall through to kdialog
    }
    try {
      const res = await process.run(
        "kdialog",
        ["--getsavefilename", defaultPath, format === "pdf" ? "*.pdf|PDF Document" : "*.docx|Word Document"],
        { timeoutMs: 120000 },
      );
      if (res.code === 0 && res.stdout.trim()) return res.stdout.trim();
    } catch {
      // Non-fatal
    }
    return null;
  }

  return null;
}

/** Platform-native label for revealing an exported file in the OS file manager. */
export function revealActionLabel(): string {
  if (platform.os === "macos") return "Reveal in Finder";
  if (platform.os === "linux") return "Show in Folder";
  return "Reveal in Explorer";
}

/** Reveals an exported file in Windows Explorer, macOS Finder, or Linux file manager. */
export async function revealInExplorer(filePath: string): Promise<void> {
  try {
    if (platform.os === "windows") {
      await process.run("explorer.exe", [`/select,${filePath}`], { timeoutMs: 5000 });
    } else if (platform.os === "macos") {
      await process.run("open", ["-R", filePath], { timeoutMs: 5000 });
    } else if (platform.os === "linux") {
      await process.run("xdg-open", [path.dirname(filePath)], { timeoutMs: 5000 });
    }
  } catch {
    // Non-fatal
  }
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
  const candidates: string[] = [];
  if (process.dataDir) {
    candidates.push(path.join(process.dataDir, "sample-vault"));
  }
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

  const targetDir = candidates[0] ?? path.join(safeHomeDir(), "CommaHash-Vault");
  await ensureSeededVault(targetDir);
  return targetDir;
}

/** Seeds a compact sample vault into `targetDir` if it has no supported documents yet. */
export async function ensureSeededVault(targetDir: string): Promise<void> {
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
