import fs from "fs/promises";
import { batch, Picker, setColorScheme, signal, Storage } from "nsh";
import path from "path";
import {
  classifyDocument,
  fileUriToPath,
  getFileName,
  isImageFile,
  isSupportedDocument,
  sanitizeFileName,
  type DocumentKind,
} from "./lib/files";
import {
  resolveInitialVaultPath,
  safeHomeDir,
  saveImageAsset,
  scanVaultDirectory,
  type VaultNode,
  type VaultScanResult,
} from "./lib/vaultFs";
import { animateLayoutChange, confirmAction, showToast } from "./ui";

export type MarkdownViewMode = "live" | "reading" | "source" | "a4";
export type CsvViewMode = "table" | "source" | "a4";
export type DocumentViewMode = MarkdownViewMode | CsvViewMode;
export type ThemePreference = "system" | "light" | "dark";
export type A4MarginPreset = "narrow" | "standard" | "wide";

export const A4_MARGIN_MM: Record<A4MarginPreset, number> = {
  narrow: 15,
  standard: 25,
  wide: 32,
};

export interface DocumentTab {
  id: string;
  path: string | null;
  title: string;
  kind: DocumentKind;
  content: string;
  savedContent: string;
  viewMode: DocumentViewMode;
  lastSavedAt: number | null;
  /** Incremented whenever content is replaced externally (reload/undo/task-toggle) so editors re-sync cleanly. */
  externalRevision: number;
  undoStack: string[];
  redoStack: string[];
}

export interface RecentFileEntry {
  path: string;
  name: string;
  kind: DocumentKind;
  openedAt: number;
}

const STORAGE_VAULT_KEY = "commahash.vaultRoot";
const STORAGE_RECENT_KEY = "commahash.recentFiles";
const STORAGE_THEME_KEY = "commahash.theme";
const STORAGE_AUTOSAVE_KEY = "commahash.autosave";

/* ── Private Reactive Signals ── */

const _vaultRoot = signal<string | null>(null);
const _vaultNodes = signal<VaultNode[]>([]);
const _vaultNoteIndex = signal<Map<string, string>>(new Map());
const _vaultAssetIndex = signal<Map<string, string>>(new Map());
const _vaultAllFiles = signal<VaultScanResult["allFiles"]>([]);
const _expandedFolders = signal<string[]>([]);
const _selectedTreeId = signal<string | null>(null);
const _vaultFilter = signal("");
const _vaultLoading = signal(false);
const _vaultError = signal<string | null>(null);

const _tabs = signal<DocumentTab[]>([]);
const _activeTabId = signal<string | null>(null);
const _recentFiles = signal<RecentFileEntry[]>([]);

const _sidebarOpen = signal(true);
const _sidebarWidth = signal(256);
const _themePreference = signal<ThemePreference>("system");
const _autosaveEnabled = signal(true);

const _a4MarginPreset = signal<A4MarginPreset>("standard");
const _a4ShowHeader = signal(true);
const _a4ShowFooter = signal(true);
const _a4IncludeFrontmatter = signal(true);
const _a4Zoom = signal(1);
const _a4PrintPaper = signal(true);

const _commandPaletteOpen = signal(false);
const _commandPaletteMode = signal<"all" | "files">("all");
const _openFolderDialogOpen = signal(false);
const _newFileDialogOpen = signal(false);
const _renameTargetPath = signal<string | null>(null);
const _exportDialogOpen = signal(false);
const _exportDefaultFormat = signal<"pdf" | "docx">("pdf");
const _galleryOpen = signal(false);
const _fileDragOver = signal(false);

const _saveStatus = signal<"idle" | "saving" | "saved" | "error">("idle");

let untitledCounter = 0;
const autosaveTimers = new Map<string, ReturnType<typeof setTimeout>>();

/* ── Read-only Accessors (tracked where called) ── */

export const vaultRoot = () => _vaultRoot();
export const vaultNodes = () => _vaultNodes();
export const vaultNoteIndex = () => _vaultNoteIndex();
export const vaultAssetIndex = () => _vaultAssetIndex();
export const vaultAllFiles = () => _vaultAllFiles();
export const expandedFolders = () => _expandedFolders();
export const selectedTreeId = () => _selectedTreeId();
export const vaultFilter = () => _vaultFilter();
export const vaultLoading = () => _vaultLoading();
export const vaultError = () => _vaultError();

export const openTabs = () => _tabs();
export const activeTabId = () => _activeTabId();
export const activeTab = (): DocumentTab | null => {
  const id = _activeTabId();
  if (!id) return null;
  return _tabs().find((t) => t.id === id) ?? null;
};
export const recentFiles = () => _recentFiles();
export const isTabDirty = (tab: DocumentTab): boolean => tab.content !== tab.savedContent;

export const sidebarOpen = () => _sidebarOpen();
export const sidebarWidth = () => _sidebarWidth();
export const themePreference = () => _themePreference();
export const autosaveEnabled = () => _autosaveEnabled();
export const saveStatus = () => _saveStatus();

export const a4MarginPreset = () => _a4MarginPreset();
export const a4ShowHeader = () => _a4ShowHeader();
export const a4ShowFooter = () => _a4ShowFooter();
export const a4IncludeFrontmatter = () => _a4IncludeFrontmatter();
export const a4Zoom = () => _a4Zoom();
export const a4PrintPaper = () => _a4PrintPaper();

export const commandPaletteOpen = () => _commandPaletteOpen();
export const commandPaletteMode = () => _commandPaletteMode();
export const openFolderDialogOpen = () => _openFolderDialogOpen();
export const newFileDialogOpen = () => _newFileDialogOpen();
export const renameTargetPath = () => _renameTargetPath();
export const exportDialogOpen = () => _exportDialogOpen();
export const exportDefaultFormat = () => _exportDefaultFormat();
export const galleryOpen = () => _galleryOpen();
export const fileDragOver = () => _fileDragOver();

/* ── Persistence Helpers ── */

async function persistRecent(entries: RecentFileEntry[]): Promise<void> {
  try {
    await Storage.setItem(STORAGE_RECENT_KEY, JSON.stringify(entries.slice(0, 12)));
  } catch {
    // Non-fatal
  }
}

function recordRecentFile(filePath: string, kind: DocumentKind): void {
  const entry: RecentFileEntry = {
    path: filePath,
    name: getFileName(filePath),
    kind,
    openedAt: Date.now(),
  };
  const next = [entry, ..._recentFiles().filter((r) => r.path.toLowerCase() !== filePath.toLowerCase())].slice(0, 12);
  _recentFiles.set(next);
  void persistRecent(next);
}

/* ── Initialization ── */

let initialized = false;

/** Bootstraps persisted preferences, opens the last or sample vault, and opens a welcome document. */
export async function initializeWorkspace(): Promise<void> {
  if (initialized) return;
  initialized = true;

  try {
    const savedTheme = await Storage.getItem(STORAGE_THEME_KEY);
    if (savedTheme === "light" || savedTheme === "dark" || savedTheme === "system") {
      setThemePreference(savedTheme);
    }
    const savedAuto = await Storage.getItem(STORAGE_AUTOSAVE_KEY);
    if (savedAuto === "false") _autosaveEnabled.set(false);

    const savedRecent = await Storage.getItem(STORAGE_RECENT_KEY);
    if (savedRecent) {
      const parsed = JSON.parse(savedRecent) as RecentFileEntry[];
      if (Array.isArray(parsed)) _recentFiles.set(parsed);
    }
  } catch {
    // Continue with defaults
  }

  let initialVault: string | null = null;
  try {
    const storedVault = await Storage.getItem(STORAGE_VAULT_KEY);
    if (storedVault && (await fs.exists(storedVault))) {
      const st = await fs.stat(storedVault);
      if (st.isDirectory()) initialVault = storedVault;
    }
  } catch {
    // Fall back to sample vault
  }

  if (!initialVault) {
    initialVault = await resolveInitialVaultPath();
  }

  await openVaultFolder(initialVault, { autoOpenFirst: true });
}

/* ── Vault Actions ── */

export async function openVaultFolder(
  folderPath: string,
  options?: { autoOpenFirst?: boolean },
): Promise<void> {
  const normalized = path.resolve(folderPath);
  _vaultLoading.set(true);
  _vaultError.set(null);

  try {
    const st = await fs.stat(normalized);
    if (!st.isDirectory()) {
      throw new Error("The selected path is not a folder.");
    }
    const scan = await scanVaultDirectory(normalized);
    batch(() => {
      _vaultRoot.set(scan.rootPath);
      _vaultNodes.set(scan.nodes);
      _vaultNoteIndex.set(scan.noteIndex);
      _vaultAssetIndex.set(scan.assetIndex);
      _vaultAllFiles.set(scan.allFiles);
      _expandedFolders.set(scan.nodes.filter((n) => n.isDirectory).map((n) => n.id));
      _vaultLoading.set(false);
    });
    try {
      await Storage.setItem(STORAGE_VAULT_KEY, scan.rootPath);
    } catch {
      // Ignore
    }

    if (options?.autoOpenFirst && _tabs().length === 0 && scan.allFiles.length > 0) {
      const welcome =
        scan.allFiles.find((f) => f.name.toLowerCase() === "welcome.md") ??
        scan.allFiles.find((f) => f.kind === "markdown") ??
        scan.allFiles[0];
      if (welcome) {
        await openFileFromDisk(welcome.path);
      }
    }
  } catch (err) {
    _vaultLoading.set(false);
    _vaultError.set(err instanceof Error ? err.message : String(err));
    showToast("Could not open folder", {
      description: err instanceof Error ? err.message : String(err),
      tone: "danger",
    });
  }
}

export async function refreshVault(): Promise<void> {
  const root = _vaultRoot();
  if (!root) return;
  try {
    const scan = await scanVaultDirectory(root);
    batch(() => {
      _vaultNodes.set(scan.nodes);
      _vaultNoteIndex.set(scan.noteIndex);
      _vaultAssetIndex.set(scan.assetIndex);
      _vaultAllFiles.set(scan.allFiles);
    });
  } catch {
    // Non-fatal
  }
}

export function setExpandedFolders(ids: string[]): void {
  _expandedFolders.set(ids);
}

export function setSelectedTreeId(id: string | null): void {
  _selectedTreeId.set(id);
}

export function setVaultFilter(q: string): void {
  _vaultFilter.set(q);
}

/* ── Document Tab Actions ── */

export async function openFileFromDisk(filePath: string): Promise<DocumentTab | null> {
  const normalized = path.resolve(filePath);
  const existing = _tabs().find((t) => t.path && t.path.toLowerCase() === normalized.toLowerCase());
  if (existing) {
    batch(() => {
      _activeTabId.set(existing.id);
      _selectedTreeId.set(existing.path);
      _galleryOpen.set(false);
    });
    return existing;
  }

  const kind = classifyDocument(normalized) ?? "markdown";
  try {
    const content = await fs.readFile(normalized, "utf8");
    const tab: DocumentTab = {
      id: normalized,
      path: normalized,
      title: getFileName(normalized),
      kind,
      content,
      savedContent: content,
      viewMode: kind === "csv" ? "table" : "live",
      lastSavedAt: Date.now(),
      externalRevision: 1,
      undoStack: [],
      redoStack: [],
    };
    batch(() => {
      _tabs.update((list) => [...list, tab]);
      _activeTabId.set(tab.id);
      _selectedTreeId.set(normalized);
      _galleryOpen.set(false);
    });
    recordRecentFile(normalized, kind);
    return tab;
  } catch (err) {
    showToast("Could not open file", {
      description: err instanceof Error ? err.message : String(err),
      tone: "danger",
    });
    return null;
  }
}

/** Opens files chosen through NSH's native Picker.pickFiles dialog. */
export async function pickAndOpenFiles(): Promise<void> {
  try {
    const picked = await Picker.pickFiles({
      multiple: true,
      filters: [
        { name: "Documents & Tables", extensions: ["md", "mdx", "markdown", "csv", "tsv", "txt"] },
        { name: "Markdown", extensions: ["md", "mdx", "markdown"] },
        { name: "CSV / TSV", extensions: ["csv", "tsv"] },
      ],
    });
    if (picked.length === 0) return;
    for (const item of picked) {
      if (item.status !== "read" || !item.file) {
        showToast("File too large to open", { description: item.name, tone: "warning" });
        continue;
      }
      const text = await item.file.text();
      const kind = classifyDocument(item.name) ?? "markdown";
      const id = `picked-${Date.now()}-${item.name}`;
      const tab: DocumentTab = {
        id,
        path: null,
        title: item.name,
        kind,
        content: text,
        savedContent: text,
        viewMode: kind === "csv" ? "table" : "live",
        lastSavedAt: null,
        externalRevision: 1,
        undoStack: [],
        redoStack: [],
      };
      batch(() => {
        _tabs.update((list) => [...list, tab]);
        _activeTabId.set(tab.id);
        _galleryOpen.set(false);
      });
    }
  } catch (err) {
    showToast("File picker unavailable", {
      description: err instanceof Error ? err.message : String(err),
      tone: "warning",
    });
  }
}

/** Creates a new file inside the active vault (or an untitled tab if no vault is open). */
export async function createNewDocument(
  fileName?: string,
  kindOverride?: DocumentKind,
): Promise<DocumentTab | null> {
  const root = _vaultRoot();
  const kind: DocumentKind =
    kindOverride ?? (fileName ? classifyDocument(fileName) ?? "markdown" : "markdown");

  const defaultContent =
    kind === "csv"
      ? "Name,Category,Value,Status\nItem A,Core,120,Active\nItem B,Growth,85,Planned\n"
      : `---\ntitle: ${fileName ? fileName.replace(/\.[^.]+$/, "") : "Untitled Note"}\ndate: ${new Date().toISOString().slice(0, 10)}\ntags:\n  - note\n---\n\n# ${fileName ? fileName.replace(/\.[^.]+$/, "") : "Untitled Note"}\n\n`;

  if (root && fileName && fileName.trim()) {
    const clean = sanitizeFileName(fileName.trim());
    const hasExt = /\.[a-z0-9]+$/i.test(clean);
    const finalName = hasExt ? clean : `${clean}.${kind === "csv" ? "csv" : kind === "mdx" ? "mdx" : "md"}`;
    const targetPath = path.join(root, finalName);
    try {
      if (await fs.exists(targetPath)) {
        return await openFileFromDisk(targetPath);
      }
      await fs.writeFile(targetPath, defaultContent);
      await refreshVault();
      return await openFileFromDisk(targetPath);
    } catch (err) {
      showToast("Could not create file", {
        description: err instanceof Error ? err.message : String(err),
        tone: "danger",
      });
      return null;
    }
  }

  const num = ++untitledCounter;
  const ext = kind === "csv" ? "csv" : kind === "mdx" ? "mdx" : "md";
  const title = `Untitled-${num}.${ext}`;
  const tab: DocumentTab = {
    id: `untitled-${num}`,
    path: root ? path.join(root, title) : null,
    title,
    kind,
    content: defaultContent,
    savedContent: "",
    viewMode: kind === "csv" ? "table" : "live",
    lastSavedAt: null,
    externalRevision: 1,
    undoStack: [],
    redoStack: [],
  };
  batch(() => {
    _tabs.update((list) => [...list, tab]);
    _activeTabId.set(tab.id);
    _galleryOpen.set(false);
  });
  return tab;
}

export function selectTab(tabId: string): void {
  const found = _tabs().find((t) => t.id === tabId);
  if (!found) return;
  batch(() => {
    _activeTabId.set(tabId);
    _selectedTreeId.set(found.path);
    _galleryOpen.set(false);
  });
}

export async function closeTab(tabId: string, force = false): Promise<void> {
  const list = _tabs();
  const idx = list.findIndex((t) => t.id === tabId);
  if (idx < 0) return;
  const tab = list[idx];

  if (!force && isTabDirty(tab)) {
    const discard = await confirmAction({
      title: `Close “${tab.title}” without saving?`,
      description: "Your unsaved edits to this document will be lost.",
      confirmLabel: "Discard changes",
      destructive: true,
    });
    if (!discard) return;
  }

  const timer = autosaveTimers.get(tabId);
  if (timer) {
    clearTimeout(timer);
    autosaveTimers.delete(tabId);
  }

  const next = list.filter((t) => t.id !== tabId);
  batch(() => {
    _tabs.set(next);
    if (_activeTabId() === tabId) {
      const fallback = next[Math.min(idx, next.length - 1)] ?? null;
      _activeTabId.set(fallback ? fallback.id : null);
      _selectedTreeId.set(fallback?.path ?? null);
    }
  });
}

export function setTabViewMode(tabId: string, mode: DocumentViewMode): void {
  _tabs.update((list) =>
    list.map((t) => {
      if (t.id !== tabId) return t;
      // Bump externalRevision when switching into live/source so editor picks up latest content cleanly
      return { ...t, viewMode: mode, externalRevision: t.externalRevision + 1 };
    }),
  );
}

/** Updates a tab's content, pushes undo history, and schedules debounced autosave when enabled. */
export function updateTabContent(
  tabId: string,
  nextContent: string,
  options?: { external?: boolean; recordUndo?: boolean },
): void {
  let changed = false;
  _tabs.update((list) =>
    list.map((t) => {
      if (t.id !== tabId || t.content === nextContent) return t;
      changed = true;
      const undoStack =
        options?.recordUndo !== false
          ? [...t.undoStack.slice(-79), t.content]
          : t.undoStack;
      return {
        ...t,
        content: nextContent,
        undoStack,
        redoStack: options?.recordUndo !== false ? [] : t.redoStack,
        externalRevision: options?.external ? t.externalRevision + 1 : t.externalRevision,
      };
    }),
  );

  if (!changed) return;

  if (_autosaveEnabled()) {
    const prev = autosaveTimers.get(tabId);
    if (prev) clearTimeout(prev);
    const timer = setTimeout(() => {
      autosaveTimers.delete(tabId);
      const current = _tabs().find((t) => t.id === tabId);
      if (current && current.path && isTabDirty(current)) {
        void saveTab(tabId, { quiet: true });
      }
    }, 900);
    autosaveTimers.set(tabId, timer);
  }
}

export function undoTabEdit(tabId: string): boolean {
  const tab = _tabs().find((t) => t.id === tabId);
  if (!tab || tab.undoStack.length === 0) return false;
  const previous = tab.undoStack[tab.undoStack.length - 1];
  _tabs.update((list) =>
    list.map((t) =>
      t.id === tabId
        ? {
            ...t,
            content: previous,
            undoStack: t.undoStack.slice(0, -1),
            redoStack: [...t.redoStack, t.content],
            externalRevision: t.externalRevision + 1,
          }
        : t,
    ),
  );
  return true;
}

export function redoTabEdit(tabId: string): boolean {
  const tab = _tabs().find((t) => t.id === tabId);
  if (!tab || tab.redoStack.length === 0) return false;
  const next = tab.redoStack[tab.redoStack.length - 1];
  _tabs.update((list) =>
    list.map((t) =>
      t.id === tabId
        ? {
            ...t,
            content: next,
            undoStack: [...t.undoStack, t.content],
            redoStack: t.redoStack.slice(0, -1),
            externalRevision: t.externalRevision + 1,
          }
        : t,
    ),
  );
  return true;
}

export async function saveTab(tabId: string, options?: { quiet?: boolean }): Promise<boolean> {
  const tab = _tabs().find((t) => t.id === tabId);
  if (!tab) return false;
  let targetPath = tab.path;

  if (!targetPath) {
    const root = _vaultRoot() ?? safeHomeDir();
    targetPath = path.join(root, sanitizeFileName(tab.title));
  }

  _saveStatus.set("saving");
  try {
    await fs.mkdir(path.dirname(targetPath), { recursive: true });
    await fs.writeFile(targetPath, tab.content);
    const wasNew = tab.path === null;
    const savedAt = Date.now();
    _tabs.update((list) =>
      list.map((t) =>
        t.id === tabId
          ? {
              ...t,
              id: targetPath!,
              path: targetPath!,
              title: getFileName(targetPath!),
              savedContent: t.content,
              lastSavedAt: savedAt,
            }
          : t,
      ),
    );
    if (_activeTabId() === tabId && targetPath !== tabId) {
      _activeTabId.set(targetPath);
    }
    _saveStatus.set("saved");
    if (wasNew) await refreshVault();
    if (!options?.quiet) {
      showToast(`Saved ${getFileName(targetPath)}`, { tone: "success", timeout: 2200 });
    }
    return true;
  } catch (err) {
    _saveStatus.set("error");
    showToast("Could not save document", {
      description: err instanceof Error ? err.message : String(err),
      tone: "danger",
    });
    return false;
  }
}

export async function saveActiveTab(): Promise<boolean> {
  const tab = activeTab();
  if (!tab) return false;
  return saveTab(tab.id);
}

/** Resolves an Obsidian `[[Wikilink]]` target inside the vault and opens it (creating if missing). */
export async function openWikilink(rawTarget: string): Promise<void> {
  const cleanTarget = rawTarget.split("|")[0].split("#")[0].trim();
  if (!cleanTarget) return;

  const index = _vaultNoteIndex();
  const found =
    index.get(cleanTarget.toLowerCase()) ??
    index.get(`${cleanTarget.toLowerCase()}.md`) ??
    index.get(`${cleanTarget.toLowerCase()}.mdx`) ??
    index.get(`${cleanTarget.toLowerCase()}.csv`);

  if (found) {
    await openFileFromDisk(found);
    return;
  }

  const root = _vaultRoot();
  if (!root) {
    showToast(`Unresolved link “${cleanTarget}”`, {
      description: "Open a vault folder to resolve or create linked notes.",
      tone: "warning",
    });
    return;
  }

  const created = await createNewDocument(cleanTarget, "markdown");
  if (created) {
    showToast(`Created linked note “${created.title}”`, { tone: "info", timeout: 2400 });
  }
}

export async function renameVaultFile(oldPath: string, newBaseName: string): Promise<boolean> {
  const clean = sanitizeFileName(newBaseName.trim());
  if (!clean) return false;
  const dir = path.dirname(oldPath);
  const targetPath = path.join(dir, clean);
  if (targetPath === oldPath) return true;

  try {
    await fs.rename(oldPath, targetPath);
    const kind = classifyDocument(targetPath) ?? "markdown";
    _tabs.update((list) =>
      list.map((t) =>
        t.path?.toLowerCase() === oldPath.toLowerCase()
          ? { ...t, id: targetPath, path: targetPath, title: clean, kind }
          : t,
      ),
    );
    if (_activeTabId()?.toLowerCase() === oldPath.toLowerCase()) {
      _activeTabId.set(targetPath);
    }
    await refreshVault();
    showToast(`Renamed to ${clean}`, { tone: "success", timeout: 2200 });
    return true;
  } catch (err) {
    showToast("Could not rename file", {
      description: err instanceof Error ? err.message : String(err),
      tone: "danger",
    });
    return false;
  }
}

export async function deleteVaultFile(targetPath: string): Promise<boolean> {
  const name = getFileName(targetPath);
  const confirmed = await confirmAction({
    title: `Delete “${name}”?`,
    description: "This removes the file from disk and cannot be undone.",
    confirmLabel: "Delete",
    destructive: true,
  });
  if (!confirmed) return false;

  try {
    await fs.unlink(targetPath);
    const existingTab = _tabs().find((t) => t.path?.toLowerCase() === targetPath.toLowerCase());
    if (existingTab) {
      await closeTab(existingTab.id, true);
    }
    await refreshVault();
    showToast(`Deleted ${name}`, { tone: "info", timeout: 2200 });
    return true;
  } catch (err) {
    showToast("Could not delete file", {
      description: err instanceof Error ? err.message : String(err),
      tone: "danger",
    });
    return false;
  }
}

/** Handles files or images dragged & dropped onto the window or editor. */
export async function handleDroppedUris(uris: string[]): Promise<string[]> {
  const insertedImageMarkdown: string[] = [];
  for (const uri of uris) {
    const filePath = fileUriToPath(uri);
    try {
      const st = await fs.stat(filePath);
      if (st.isDirectory()) {
        await openVaultFolder(filePath, { autoOpenFirst: true });
        continue;
      }
      if (isImageFile(filePath)) {
        const bytes = await fs.readFile(filePath);
        const tab = activeTab();
        const saved = await saveImageAsset(
          _vaultRoot(),
          tab?.path ?? null,
          bytes,
          path.extname(filePath),
          path.basename(filePath),
        );
        insertedImageMarkdown.push(`![${getFileName(filePath)}](${saved.markdownSrc})`);
        await refreshVault();
        continue;
      }
      if (isSupportedDocument(filePath)) {
        await openFileFromDisk(filePath);
      }
    } catch {
      // Skip unreadable entries
    }
  }
  return insertedImageMarkdown;
}

/* ── Shell & Preference Setters ── */

export function toggleSidebar(): void {
  animateLayoutChange();
  _sidebarOpen.update((v) => !v);
}

export function setSidebarWidth(w: number): void {
  _sidebarWidth.set(Math.max(200, Math.min(420, Math.round(w))));
}

export function setThemePreference(pref: ThemePreference): void {
  _themePreference.set(pref);
  setColorScheme(pref);
  void Storage.setItem(STORAGE_THEME_KEY, pref).catch(() => {});
}

export function cycleThemePreference(): void {
  const cur = _themePreference();
  const next: ThemePreference = cur === "system" ? "light" : cur === "light" ? "dark" : "system";
  setThemePreference(next);
}

export function setAutosaveEnabled(enabled: boolean): void {
  _autosaveEnabled.set(enabled);
  void Storage.setItem(STORAGE_AUTOSAVE_KEY, String(enabled)).catch(() => {});
}

export function setA4MarginPreset(preset: A4MarginPreset): void {
  _a4MarginPreset.set(preset);
}
export function setA4ShowHeader(show: boolean): void {
  _a4ShowHeader.set(show);
}
export function setA4ShowFooter(show: boolean): void {
  _a4ShowFooter.set(show);
}
export function setA4IncludeFrontmatter(include: boolean): void {
  _a4IncludeFrontmatter.set(include);
}
export function setA4Zoom(zoom: number): void {
  _a4Zoom.set(Math.max(0.65, Math.min(1.4, Number(zoom.toFixed(2)))));
}
export function setA4PrintPaper(printWhite: boolean): void {
  _a4PrintPaper.set(printWhite);
}

export function openCommandPalette(mode: "all" | "files" = "all"): void {
  batch(() => {
    _commandPaletteMode.set(mode);
    _commandPaletteOpen.set(true);
  });
}
export function closeCommandPalette(): void {
  _commandPaletteOpen.set(false);
}

export function setOpenFolderDialogOpen(open: boolean): void {
  _openFolderDialogOpen.set(open);
}
export function setNewFileDialogOpen(open: boolean): void {
  _newFileDialogOpen.set(open);
}
export function setRenameTargetPath(filePath: string | null): void {
  _renameTargetPath.set(filePath);
}
export function openExportDialog(format: "pdf" | "docx" = "pdf"): void {
  batch(() => {
    _exportDefaultFormat.set(format);
    _exportDialogOpen.set(true);
  });
}
export function closeExportDialog(): void {
  _exportDialogOpen.set(false);
}
export function setGalleryOpen(open: boolean): void {
  _galleryOpen.set(open);
}
export function setFileDragOver(over: boolean): void {
  _fileDragOver.set(over);
}
