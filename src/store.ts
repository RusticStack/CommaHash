import { MarkdownDoc, SystemNative } from "commahash-native";
import fs from "fs/promises";
import { batch, Picker, setColorScheme, signal, Storage, type Signal } from "nsh";
import path from "path";
import { CsvSheet } from "./lib/csv";
import {
  classifyDocument,
  fileUriToPath,
  getFileName,
  isImageFile,
  isSupportedDocument,
  sanitizeFileName,
  type DocumentKind,
} from "./lib/files";
import { computeDocumentStats, toggleTaskInMarkdown, type DocumentStats } from "./lib/obsidian";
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

/* ── Compact Delta-Compressed Undo Patches (100x-1000x lower RAM than storing full document copies) ── */

interface TextPatch {
  pos: number;
  removed: string;
  inserted: string;
}

type UndoEntry =
  | { kind: "text"; patch: TextPatch }
  | { kind: "csv-cell"; row: number; col: number; prev: string; next: string }
  | { kind: "csv-add-row"; rowIndex: number; row: string[] }
  | { kind: "csv-del-row"; rowIndex: number; row: string[] }
  | { kind: "csv-add-col"; colIndex: number; header: string };

function computeTextPatch(prev: string, next: string): TextPatch {
  const prevLen = prev.length;
  const nextLen = next.length;
  const minLen = prevLen < nextLen ? prevLen : nextLen;
  let prefix = 0;
  while (prefix < minLen && prev.charCodeAt(prefix) === next.charCodeAt(prefix)) {
    prefix++;
  }
  let suffix = 0;
  const maxSuffix = minLen - prefix;
  while (
    suffix < maxSuffix &&
    prev.charCodeAt(prevLen - 1 - suffix) === next.charCodeAt(nextLen - 1 - suffix)
  ) {
    suffix++;
  }
  return {
    pos: prefix,
    removed: prev.slice(prefix, prevLen - suffix),
    inserted: next.slice(prefix, nextLen - suffix),
  };
}

function applyTextPatchUndo(current: string, patch: TextPatch): string {
  return current.slice(0, patch.pos) + patch.removed + current.slice(patch.pos + patch.inserted.length);
}

function applyTextPatchRedo(current: string, patch: TextPatch): string {
  return current.slice(0, patch.pos) + patch.inserted + current.slice(patch.pos + patch.removed.length);
}

const MAX_UNDO_ENTRIES = 160;
const MAX_UNDO_CHARS = 1_500_000;

interface TabRuntime {
  id: string;
  path: Signal<string | null>;
  title: Signal<string>;
  kind: Signal<DocumentKind>;
  content: Signal<string>;
  savedContent: Signal<string>;
  dirty: Signal<boolean>;
  viewMode: Signal<DocumentViewMode>;
  lastSavedAt: Signal<number | null>;
  externalRevision: Signal<number>;
  undoEntries: UndoEntry[];
  redoEntries: UndoEntry[];
  undoChars: number;
  undoDepth: Signal<number>;
  redoDepth: Signal<number>;
  /** Native Rust arena-backed CSV sheet (zero JS row arrays for off-screen rows). */
  csvSheet: CsvSheet | null;
  csvVersion: Signal<number>;
  csvSerializationPending: boolean;
  /** False when a CSV tab was opened directly via CsvSheet.fromFile (avoids 5-10MB QuickJS string). */
  csvContentMaterialized: boolean;
  /** Native Rust arena-backed Markdown document with cached stats, YAML, Reading chunks & A4 pages. */
  mdDoc: MarkdownDoc | null;
  mdVersion: Signal<number>;
  /** False when a large Markdown tab opened via MarkdownDoc.fromFileAsync in Reading View. */
  mdContentMaterialized: boolean;
  /** Cached debounced Markdown stats for StatusBar (eliminates per-keystroke full-doc word scan). */
  docStats: Signal<DocumentStats | null>;
  statsTimer: ReturnType<typeof setTimeout> | null;
  /** Optional synchronous flush callback registered by the active debounced editor. */
  flushEditor: (() => void) | null;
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
const _workspaceReady = signal(false);

const tabRuntimes = new Map<string, TabRuntime>();
const _tabIds = signal<string[]>([]);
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
const _defaultAppsDialogOpen = signal(false);
const _galleryOpen = signal(false);
const _fileDragOver = signal(false);

const _saveStatus = signal<"idle" | "saving" | "saved" | "error">("idle");

let untitledCounter = 0;
const autosaveTimers = new Map<string, ReturnType<typeof setTimeout>>();

/* ── Tab Runtime Helpers ── */

function createTabRuntime(init: {
  id: string;
  path: string | null;
  title: string;
  kind: DocumentKind;
  content: string;
  savedContent: string;
  viewMode: DocumentViewMode;
  lastSavedAt: number | null;
  csvSheet?: CsvSheet | null;
  csvContentMaterialized?: boolean;
  mdDoc?: MarkdownDoc | null;
  mdContentMaterialized?: boolean;
  initialStats?: DocumentStats | null;
}): TabRuntime {
  return {
    id: init.id,
    path: signal(init.path),
    title: signal(init.title),
    kind: signal(init.kind),
    content: signal(init.content),
    savedContent: signal(init.savedContent),
    dirty: signal(init.content !== init.savedContent),
    viewMode: signal(init.viewMode),
    lastSavedAt: signal(init.lastSavedAt),
    externalRevision: signal(1),
    undoEntries: [],
    redoEntries: [],
    undoChars: 0,
    undoDepth: signal(0),
    redoDepth: signal(0),
    csvSheet: init.csvSheet ?? null,
    csvVersion: signal(0),
    csvSerializationPending: false,
    csvContentMaterialized: init.csvContentMaterialized ?? true,
    mdDoc: init.mdDoc ?? null,
    mdVersion: signal(0),
    mdContentMaterialized: init.mdContentMaterialized ?? true,
    docStats: signal<DocumentStats | null>(init.initialStats ?? null),
    statsTimer: null,
    flushEditor: null,
  };
}

function getRuntime(tabId: string | null | undefined): TabRuntime | null {
  if (!tabId) return null;
  return tabRuntimes.get(tabId) ?? null;
}

function pushUndoEntry(rt: TabRuntime, entry: UndoEntry): void {
  const approxCost =
    entry.kind === "text"
      ? entry.patch.removed.length + entry.patch.inserted.length
      : entry.kind === "csv-cell"
        ? entry.prev.length + entry.next.length
        : 64;
  rt.undoEntries.push(entry);
  rt.undoChars += approxCost;
  rt.redoEntries.length = 0;
  while (
    rt.undoEntries.length > MAX_UNDO_ENTRIES ||
    (rt.undoEntries.length > 10 && rt.undoChars > MAX_UNDO_CHARS)
  ) {
    const dropped = rt.undoEntries.shift()!;
    if (dropped.kind === "text") {
      rt.undoChars -= dropped.patch.removed.length + dropped.patch.inserted.length;
    } else if (dropped.kind === "csv-cell") {
      rt.undoChars -= dropped.prev.length + dropped.next.length;
    } else {
      rt.undoChars -= 64;
    }
  }
  rt.undoDepth.set(rt.undoEntries.length);
  rt.redoDepth.set(0);
}

function computeStatsForRuntime(rt: TabRuntime): DocumentStats {
  if (rt.mdDoc) return rt.mdDoc.stats();
  return computeDocumentStats(rt.content());
}

function scheduleStatsRefresh(rt: TabRuntime, immediate = false): void {
  if (rt.kind() === "csv") return;
  if (rt.statsTimer) {
    clearTimeout(rt.statsTimer);
    rt.statsTimer = null;
  }
  if (immediate || rt.docStats() === null) {
    rt.docStats.set(computeStatsForRuntime(rt));
    return;
  }
  rt.statsTimer = setTimeout(() => {
    rt.statsTimer = null;
    if (tabRuntimes.get(rt.id) === rt) {
      rt.docStats.set(computeStatsForRuntime(rt));
    }
  }, 180);
}

function scheduleAutosave(tabId: string): void {
  if (!_autosaveEnabled()) return;
  const prev = autosaveTimers.get(tabId);
  if (prev) clearTimeout(prev);
  const timer = setTimeout(() => {
    autosaveTimers.delete(tabId);
    const rt = getRuntime(tabId);
    if (rt && rt.path() && rt.dirty()) {
      void saveTab(tabId, { quiet: true });
    }
  }, 900);
  autosaveTimers.set(tabId, timer);
}

/** Flushes any active debounced editor without forcing native Rust CSV/Markdown arenas into QuickJS strings. */
export function flushTabEditorOnly(tabId: string): void {
  const rt = getRuntime(tabId);
  if (rt?.flushEditor) {
    rt.flushEditor();
  }
}

/** Flushes any debounced live-editor serialization or lazy native Rust arena materialization synchronously. */
export function flushTabContent(tabId: string): string {
  const rt = getRuntime(tabId);
  if (!rt) return "";
  if (rt.flushEditor) {
    rt.flushEditor();
  }
  if (rt.csvSheet && (rt.csvSerializationPending || !rt.csvContentMaterialized)) {
    const serialized = rt.csvSheet.serialize();
    const wasMaterialized = rt.csvContentMaterialized;
    const wasDirty = rt.dirty();
    rt.csvSerializationPending = false;
    rt.csvContentMaterialized = true;
    rt.content.set(serialized);
    if (!wasMaterialized && !wasDirty) {
      rt.savedContent.set(serialized);
      rt.dirty.set(false);
    } else if (wasMaterialized) {
      rt.dirty.set(serialized !== rt.savedContent());
    }
  }
  if (rt.kind() !== "csv" && !rt.mdContentMaterialized && rt.mdDoc) {
    const text = rt.mdDoc.source();
    const wasDirty = rt.dirty();
    rt.mdContentMaterialized = true;
    rt.content.set(text);
    if (!wasDirty) {
      rt.savedContent.set(text);
      rt.dirty.set(false);
    }
  }
  return rt.content();
}

/** Registers or clears a synchronous editor flush hook for the given tab. */
export function registerTabFlush(tabId: string, fn: (() => void) | null): void {
  const rt = getRuntime(tabId);
  if (rt) rt.flushEditor = fn;
}

/** Marks a tab dirty immediately (e.g. first keystroke in debounced live editor) without serializing. */
export function markTabDirty(tabId: string): void {
  const rt = getRuntime(tabId);
  if (!rt) return;
  if (!rt.dirty()) rt.dirty.set(true);
}

function snapshotTab(rt: TabRuntime): DocumentTab {
  return {
    id: rt.id,
    path: rt.path(),
    title: rt.title(),
    kind: rt.kind(),
    content: rt.content(),
    savedContent: rt.savedContent(),
    viewMode: rt.viewMode(),
    lastSavedAt: rt.lastSavedAt(),
    externalRevision: rt.externalRevision(),
    undoStack: rt.undoDepth() > 0 ? new Array<string>(rt.undoDepth()).fill("") : [],
    redoStack: rt.redoDepth() > 0 ? new Array<string>(rt.redoDepth()).fill("") : [],
  };
}

/* ── Fine-Grained Read-Only Accessors (tracked narrowly where called) ── */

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
export const workspaceReady = () => _workspaceReady();

export const tabIds = () => _tabIds();
export const activeTabId = () => _activeTabId();

export const tabTitle = (id: string): string => getRuntime(id)?.title() ?? "";
export const tabPath = (id: string): string | null => getRuntime(id)?.path() ?? null;
export const tabKind = (id: string): DocumentKind => getRuntime(id)?.kind() ?? "markdown";
export const tabViewMode = (id: string): DocumentViewMode => getRuntime(id)?.viewMode() ?? "live";
export const tabDirty = (id: string): boolean => getRuntime(id)?.dirty() ?? false;
export const tabContent = (id: string): string => {
  const rt = getRuntime(id);
  if (!rt) return "";
  if (rt.kind() !== "csv" && !rt.mdContentMaterialized && rt.mdDoc) {
    rt.mdVersion();
    return rt.mdDoc.source();
  }
  return rt.content();
};
export const tabExternalRevision = (id: string): number => getRuntime(id)?.externalRevision() ?? 0;
export const tabUndoDepth = (id: string): number => getRuntime(id)?.undoDepth() ?? 0;
export const tabRedoDepth = (id: string): number => getRuntime(id)?.redoDepth() ?? 0;

const EMPTY_CSV_SHEET = new CsvSheet("", null, null);
const EMPTY_MARKDOWN_DOC = new MarkdownDoc("");

function disposeCsvSheet(rt: TabRuntime): void {
  if (rt.csvSheet) {
    rt.csvSheet.dispose();
    rt.csvSheet = null;
  }
}

function disposeMarkdownDoc(rt: TabRuntime): void {
  if (rt.mdDoc) {
    rt.mdDoc.dispose();
    rt.mdDoc = null;
  }
}

/** Shared native Rust CsvSheet per tab: parsed once into a flat arena, mutated in-place on edits. */
export const tabCsvSheet = (id: string): CsvSheet => {
  const rt = getRuntime(id);
  if (!rt) return EMPTY_CSV_SHEET;
  // Subscribe callers to CSV version bumps without allocating wrapper objects
  rt.csvVersion();
  if (!rt.csvSheet) {
    rt.csvSheet = new CsvSheet(rt.content(), null, rt.path());
  }
  return rt.csvSheet;
};

/** Shared native Rust MarkdownDoc per tab: owns UTF-8 once with cached stats, YAML, chunks & A4 pages. */
export const tabMarkdownDoc = (id: string): MarkdownDoc => {
  const rt = getRuntime(id);
  if (!rt) return EMPTY_MARKDOWN_DOC;
  rt.mdVersion();
  if (!rt.mdDoc) {
    rt.mdDoc = new MarkdownDoc(rt.content());
  }
  return rt.mdDoc;
};

/** O(1) cached raw YAML frontmatter header slice via native Rust MarkdownDoc. */
export const tabRawFrontmatterYaml = (id: string): string | null => {
  const rt = getRuntime(id);
  if (!rt || rt.kind() === "csv") return null;
  return tabMarkdownDoc(id).rawFrontmatterYaml();
};

/** Reactive CSV revision counter for a tab (triggers downstream computed views). */
export const tabCsvVersion = (id: string): number => getRuntime(id)?.csvVersion() ?? 0;

/** Cached & debounced Markdown DocumentStats per tab (zero per-keystroke full-doc scan). */
export const tabDocStats = (id: string): DocumentStats => {
  const rt = getRuntime(id);
  if (!rt) return { words: 0, characters: 0, lines: 0, readingMinutes: 1 };
  const existing = rt.docStats();
  if (existing) return existing;
  const computed = computeStatsForRuntime(rt);
  rt.docStats.set(computed);
  return computed;
};

/** Backwards-compatible snapshots (prefer fine-grained tab* accessors in hot UI paths). */
export const openTabs = (): DocumentTab[] => {
  const ids = _tabIds();
  const out: DocumentTab[] = [];
  for (let i = 0; i < ids.length; i++) {
    const rt = tabRuntimes.get(ids[i]);
    if (rt) out.push(snapshotTab(rt));
  }
  return out;
};

export const activeTab = (): DocumentTab | null => {
  const rt = getRuntime(_activeTabId());
  return rt ? snapshotTab(rt) : null;
};

export const recentFiles = () => _recentFiles();
export const isTabDirty = (tab: DocumentTab): boolean => {
  const rt = getRuntime(tab.id);
  return rt ? rt.dirty() : tab.content !== tab.savedContent;
};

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
export const defaultAppsDialogOpen = () => _defaultAppsDialogOpen();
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

function buildNextRecent(filePath: string, kind: DocumentKind): RecentFileEntry[] {
  const entry: RecentFileEntry = {
    path: filePath,
    name: getFileName(filePath),
    kind,
    openedAt: Date.now(),
  };
  const lower = filePath.toLowerCase();
  return [entry, ..._recentFiles().filter((r) => r.path.toLowerCase() !== lower)].slice(0, 12);
}

function recordRecentFile(filePath: string, kind: DocumentKind): void {
  const next = buildNextRecent(filePath, kind);
  _recentFiles.set(next);
  void persistRecent(next);
}

/* ── Initialization (parallel Storage reads for faster cold boot) ── */

/** Markdown documents above 48 KB open directly into virtualized Reading View (<15 ms vs 320+ ms RichEditor mount). */
const LARGE_MARKDOWN_READING_THRESHOLD = 48_000;

async function loadTabRuntimeFromDisk(filePath: string): Promise<TabRuntime> {
  const normalized = path.resolve(filePath);
  const kind = classifyDocument(normalized) ?? "markdown";
  if (kind === "csv") {
    const sheet = await CsvSheet.fromFileAsync(normalized);
    return createTabRuntime({
      id: normalized,
      path: normalized,
      title: getFileName(normalized),
      kind,
      content: "",
      savedContent: "",
      viewMode: "table",
      lastSavedAt: Date.now(),
      csvSheet: sheet,
      csvContentMaterialized: false,
    });
  }
  // Load Markdown/MDX directly in Rust off-thread (precomputes stats, YAML & Reading chunks)
  const mdDoc = await MarkdownDoc.fromFileAsync(normalized);
  const isLarge = mdDoc.len > LARGE_MARKDOWN_READING_THRESHOLD;
  const content = isLarge ? "" : mdDoc.source();
  return createTabRuntime({
    id: normalized,
    path: normalized,
    title: getFileName(normalized),
    kind,
    content,
    savedContent: content,
    viewMode: isLarge ? "reading" : "live",
    lastSavedAt: Date.now(),
    mdDoc,
    mdContentMaterialized: !isLarge,
    initialStats: mdDoc.stats(),
  });
}

let initialized = false;

/**
 * Bootstraps persisted preferences and workspace.
 * Fast-path on double-click cold launch (`CommaHash.exe <file>`): starts loading the target file
 * immediately in parallel with Storage, commits it on the first batch with ZERO wait on vault
 * scanning, then populates the parent folder in the sidebar asynchronously in the background.
 */
export async function initializeWorkspace(): Promise<void> {
  if (initialized) return;
  initialized = true;

  const launchFiles = SystemNative.launchFileArgs();

  const prefsPromise = Promise.all([
    Storage.getItem(STORAGE_THEME_KEY).catch(() => null),
    Storage.getItem(STORAGE_AUTOSAVE_KEY).catch(() => null),
    Storage.getItem(STORAGE_RECENT_KEY).catch(() => null),
    Storage.getItem(STORAGE_VAULT_KEY).catch(() => null),
  ]);

  if (launchFiles.length > 0) {
    let releaseLaunch: () => void = () => {};
    const launchDone = new Promise<void>((resolve) => {
      releaseLaunch = resolve;
    });
    for (const filePath of launchFiles) launchCommits.set(path.resolve(filePath).toLowerCase(), launchDone);
    const finishLaunch = () => {
      for (const filePath of launchFiles) launchCommits.delete(path.resolve(filePath).toLowerCase());
      releaseLaunch();
    };
    // Priority #0: load double-clicked document(s) immediately off-thread in parallel with Storage
    const loadedResults = await Promise.allSettled(
      launchFiles.map((filePath) => loadTabRuntimeFromDisk(filePath)),
    );
    const [savedTheme, savedAuto, savedRecent] = await prefsPromise;

    const openedRts: TabRuntime[] = [];
    for (let i = 0; i < loadedResults.length; i++) {
      const res = loadedResults[i];
      if (res.status === "fulfilled") {
        tabRuntimes.set(res.value.id, res.value);
        openedRts.push(res.value);
      }
    }

    let parsedRecent: RecentFileEntry[] = [];
    if (savedRecent) {
      try {
        const parsed = JSON.parse(savedRecent) as RecentFileEntry[];
        if (Array.isArray(parsed)) parsedRecent = parsed;
      } catch {
        // Ignore malformed cache
      }
    }

    const primaryRt = openedRts[0] ?? null;
    if (primaryRt) {
      const primaryPath = primaryRt.path()!;
      const primaryDir = path.dirname(primaryPath);
      const entry: RecentFileEntry = {
        path: primaryPath,
        name: primaryRt.title(),
        kind: primaryRt.kind(),
        openedAt: Date.now(),
      };
      const lower = primaryPath.toLowerCase();
      const nextRecent = [entry, ...parsedRecent.filter((r) => r.path.toLowerCase() !== lower)].slice(0, 12);

      batch(() => {
        if (savedTheme === "light" || savedTheme === "dark" || savedTheme === "system") {
          _themePreference.set(savedTheme);
          setColorScheme(savedTheme);
        }
        if (savedAuto === "false") _autosaveEnabled.set(false);
        _recentFiles.set(nextRecent);
        _vaultRoot.set(primaryDir);
        _tabIds.set(openedRts.map((r) => r.id));
        _activeTabId.set(primaryRt.id);
        _selectedTreeId.set(primaryPath);
        _galleryOpen.set(false);
        _workspaceReady.set(true);
      });

      finishLaunch();
      void persistRecent(nextRecent);
      // Populate sidebar tree asynchronously in the background after document is already interactive
      void openVaultFolder(primaryDir, { autoOpenFirst: false });
      return;
    }
    finishLaunch();
  }

  const [savedTheme, savedAuto, savedRecent, storedVault] = await prefsPromise;

  batch(() => {
    if (savedTheme === "light" || savedTheme === "dark" || savedTheme === "system") {
      _themePreference.set(savedTheme);
      setColorScheme(savedTheme);
    }
    if (savedAuto === "false") _autosaveEnabled.set(false);
    if (savedRecent) {
      try {
        const parsed = JSON.parse(savedRecent) as RecentFileEntry[];
        if (Array.isArray(parsed)) _recentFiles.set(parsed);
      } catch {
        // Ignore malformed cache
      }
    }
  });

  let initialVault: string | null = null;
  if (storedVault) {
    try {
      const st = await fs.stat(storedVault);
      if (st.isDirectory()) initialVault = storedVault;
    } catch {
      // Fall back to sample vault
    }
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
  // Delay showing the scanning spinner by 120 ms so fast native Rust scans never flash a throwaway Spinner commit.
  const spinnerTimer = setTimeout(() => _vaultLoading.set(true), 120);
  if (_vaultError() !== null) _vaultError.set(null);

  try {
    const st = await fs.stat(normalized);
    if (!st.isDirectory()) {
      throw new Error("The selected path is not a folder.");
    }
    const scan = await scanVaultDirectory(normalized);

    // Pre-load the welcome document before committing so vault tree + first tab land in ONE atomic batch().
    let initialRt: TabRuntime | null = null;
    let nextRecent: RecentFileEntry[] | null = null;
    if (options?.autoOpenFirst && _tabIds().length === 0 && scan.allFiles.length > 0) {
      const welcome =
        scan.allFiles.find((f) => f.name.toLowerCase() === "welcome.md") ??
        scan.allFiles.find((f) => f.kind === "markdown") ??
        scan.allFiles[0];
      if (welcome) {
        try {
          initialRt = await loadTabRuntimeFromDisk(welcome.path);
          tabRuntimes.set(initialRt.id, initialRt);
          nextRecent = buildNextRecent(initialRt.path()!, initialRt.kind());
        } catch {
          initialRt = null;
        }
      }
    }

    clearTimeout(spinnerTimer);
    batch(() => {
      _vaultRoot.set(scan.rootPath);
      _vaultNodes.set(scan.nodes);
      _vaultNoteIndex.set(scan.noteIndex);
      _vaultAssetIndex.set(scan.assetIndex);
      _vaultAllFiles.set(scan.allFiles);
      _expandedFolders.set(scan.nodes.filter((n) => n.isDirectory).map((n) => n.id));
      if (_vaultLoading()) _vaultLoading.set(false);
      if (initialRt) {
        _tabIds.set([initialRt.id]);
        _activeTabId.set(initialRt.id);
        _selectedTreeId.set(initialRt.path());
        _galleryOpen.set(false);
        if (nextRecent) _recentFiles.set(nextRecent);
      }
      _workspaceReady.set(true);
    });
    void Storage.setItem(STORAGE_VAULT_KEY, scan.rootPath).catch(() => {});
    if (nextRecent) void persistRecent(nextRecent);
  } catch (err) {
    clearTimeout(spinnerTimer);
    batch(() => {
      if (_vaultLoading()) _vaultLoading.set(false);
      _vaultError.set(err instanceof Error ? err.message : String(err));
      _workspaceReady.set(true);
    });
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

/** Cold-launch documents still being committed; later `openFiles` / second-instance events wait on these instead of opening duplicate tabs. */
const launchCommits = new Map<string, Promise<void>>();

export async function openFileFromDisk(filePath: string): Promise<DocumentTab | null> {
  const normalized = path.resolve(filePath);
  const lower = normalized.toLowerCase();
  const pendingLaunch = launchCommits.get(lower);
  if (pendingLaunch) await pendingLaunch;
  const ids = _tabIds();
  for (let i = 0; i < ids.length; i++) {
    const rt = tabRuntimes.get(ids[i]);
    if (rt && rt.path()?.toLowerCase() === lower) {
      batch(() => {
        _activeTabId.set(rt.id);
        _selectedTreeId.set(rt.path());
        _galleryOpen.set(false);
      });
      return snapshotTab(rt);
    }
  }

  const kind = classifyDocument(normalized) ?? "markdown";
  try {
    const rt = await loadTabRuntimeFromDisk(normalized);
    tabRuntimes.set(rt.id, rt);
    const nextRecent = buildNextRecent(normalized, kind);
    batch(() => {
      _tabIds.update((list) => [...list, rt.id]);
      _activeTabId.set(rt.id);
      _selectedTreeId.set(normalized);
      _galleryOpen.set(false);
      _recentFiles.set(nextRecent);
    });
    void persistRecent(nextRecent);
    if (kind !== "csv" && rt.viewMode() === "reading") {
      showToast("Opened large note in fast Reading View", {
        description: "Switch to Live or Source anytime from the top bar.",
        tone: "info",
        timeout: 2600,
      });
    }
    return snapshotTab(rt);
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
      const rt = createTabRuntime({
        id,
        path: null,
        title: item.name,
        kind,
        content: text,
        savedContent: text,
        viewMode: kind === "csv" ? "table" : "live",
        lastSavedAt: null,
      });
      tabRuntimes.set(rt.id, rt);
      batch(() => {
        _tabIds.update((list) => [...list, rt.id]);
        _activeTabId.set(rt.id);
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
  const rt = createTabRuntime({
    id: `untitled-${num}`,
    path: root ? path.join(root, title) : null,
    title,
    kind,
    content: defaultContent,
    savedContent: "",
    viewMode: kind === "csv" ? "table" : "live",
    lastSavedAt: null,
  });
  tabRuntimes.set(rt.id, rt);
  batch(() => {
    _tabIds.update((list) => [...list, rt.id]);
    _activeTabId.set(rt.id);
    _galleryOpen.set(false);
  });
  return snapshotTab(rt);
}

export function selectTab(tabId: string): void {
  const curId = _activeTabId();
  if (curId && curId !== tabId) {
    const cur = getRuntime(curId);
    if (cur?.flushEditor) cur.flushEditor();
  }
  const found = getRuntime(tabId);
  if (!found) return;
  batch(() => {
    _activeTabId.set(tabId);
    _selectedTreeId.set(found.path());
    _galleryOpen.set(false);
  });
}

export async function closeTab(tabId: string, force = false): Promise<void> {
  const ids = _tabIds();
  const idx = ids.indexOf(tabId);
  if (idx < 0) return;
  const rt = tabRuntimes.get(tabId);
  if (!rt) return;

  if (rt.flushEditor) rt.flushEditor();

  if (!force && rt.dirty()) {
    const discard = await confirmAction({
      title: `Close “${rt.title()}” without saving?`,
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
  if (rt.statsTimer) {
    clearTimeout(rt.statsTimer);
    rt.statsTimer = null;
  }
  disposeCsvSheet(rt);
  disposeMarkdownDoc(rt);

  tabRuntimes.delete(tabId);
  const next = ids.filter((id) => id !== tabId);
  batch(() => {
    _tabIds.set(next);
    if (_activeTabId() === tabId) {
      const fallbackId = next[Math.min(idx, next.length - 1)] ?? null;
      const fallbackRt = getRuntime(fallbackId);
      _activeTabId.set(fallbackId);
      _selectedTreeId.set(fallbackRt?.path() ?? null);
    }
  });
}

export function setTabViewMode(tabId: string, mode: DocumentViewMode): void {
  const rt = getRuntime(tabId);
  if (!rt) return;
  if (rt.viewMode() === mode) return;
  // CSV table <-> a4 reads straight from Rust CsvSheet; Markdown reading <-> a4 reads straight
  // from Rust MarkdownDoc. Only materialize full JS strings when entering Live or Source editors!
  if (mode === "source" || mode === "live") {
    flushTabContent(tabId);
  } else {
    flushTabEditorOnly(tabId);
  }
  batch(() => {
    rt.viewMode.set(mode);
    rt.externalRevision.update((r) => r + 1);
  });
}

/** Updates a tab's text content, pushes a compact delta undo patch, and schedules debounced autosave. */
export function updateTabContent(
  tabId: string,
  nextContent: string,
  options?: { external?: boolean; recordUndo?: boolean },
): void {
  const rt = getRuntime(tabId);
  if (!rt) return;
  if (rt.kind() !== "csv" && !rt.mdContentMaterialized) {
    flushTabContent(tabId);
  }
  const prev = rt.content();
  if (prev === nextContent && !rt.csvSerializationPending) return;

  const isDirty = nextContent !== rt.savedContent();
  batch(() => {
    if (options?.recordUndo !== false) {
      pushUndoEntry(rt, { kind: "text", patch: computeTextPatch(prev, nextContent) });
    }
    rt.content.set(nextContent);
    if (rt.dirty() !== isDirty) rt.dirty.set(isDirty);
    if (options?.external) rt.externalRevision.update((r) => r + 1);
    if (rt.kind() === "csv") {
      // Source edit invalidated native CSV sheet
      disposeCsvSheet(rt);
      rt.csvSerializationPending = false;
      rt.csvVersion.update((v) => v + 1);
    } else if (rt.mdDoc) {
      if (rt.mdDoc.setSource(nextContent)) {
        rt.mdVersion.update((v) => v + 1);
      }
    }
  });

  scheduleStatsRefresh(rt, Boolean(options?.external));
  scheduleAutosave(tabId);
}

/** Toggles a Markdown task checkbox directly in Rust (zero full-doc JS copy for large Reading View notes). */
export function toggleMarkdownTabTask(tabId: string, globalIndex: number, checked: boolean): void {
  const rt = getRuntime(tabId);
  if (!rt || rt.kind() === "csv") return;
  if (!rt.mdContentMaterialized && rt.mdDoc) {
    if (!rt.mdDoc.toggleTask(globalIndex, checked)) return;
    batch(() => {
      rt.mdVersion.update((v) => v + 1);
      if (!rt.dirty()) rt.dirty.set(true);
      rt.docStats.set(rt.mdDoc!.stats());
    });
    scheduleAutosave(tabId);
    return;
  }
  const next = toggleTaskInMarkdown(tabContent(tabId), globalIndex, checked);
  updateTabContent(tabId, next, { external: true });
}

/* ── Direct In-Memory Native Rust CSV Mutations (Zero Full-File Serialize/Re-Parse!) ── */

export function updateCsvTabCell(tabId: string, sourceRow: number, sourceCol: number, nextVal: string): void {
  const rt = getRuntime(tabId);
  if (!rt) return;
  const sheet = tabCsvSheet(tabId);
  const prevVal = sheet.updateCell(sourceRow, sourceCol, nextVal);
  if (prevVal === null) return;

  batch(() => {
    pushUndoEntry(rt, { kind: "csv-cell", row: sourceRow, col: sourceCol, prev: prevVal, next: nextVal });
    rt.csvSerializationPending = true;
    rt.csvVersion.update((v) => v + 1);
    if (!rt.dirty()) rt.dirty.set(true);
  });
  scheduleAutosave(tabId);
}

export function appendCsvTabRow(tabId: string): void {
  const rt = getRuntime(tabId);
  if (!rt) return;
  const sheet = tabCsvSheet(tabId);
  const rowIndex = sheet.appendEmptyRow();
  const emptyRow = new Array<string>(sheet.colCount).fill("");

  batch(() => {
    pushUndoEntry(rt, { kind: "csv-add-row", rowIndex, row: emptyRow });
    rt.csvSerializationPending = true;
    rt.csvVersion.update((v) => v + 1);
    if (!rt.dirty()) rt.dirty.set(true);
  });
  scheduleAutosave(tabId);
}

export function deleteCsvTabRow(tabId: string, sourceRow: number): void {
  const rt = getRuntime(tabId);
  if (!rt) return;
  const sheet = tabCsvSheet(tabId);
  const removed = sheet.deleteRow(sourceRow);
  if (!removed) return;

  batch(() => {
    pushUndoEntry(rt, { kind: "csv-del-row", rowIndex: sourceRow, row: removed });
    rt.csvSerializationPending = true;
    rt.csvVersion.update((v) => v + 1);
    if (!rt.dirty()) rt.dirty.set(true);
  });
  scheduleAutosave(tabId);
}

export function appendCsvTabColumn(tabId: string, title: string): void {
  const rt = getRuntime(tabId);
  if (!rt) return;
  const sheet = tabCsvSheet(tabId);
  const colIndex = sheet.appendColumn(title);

  batch(() => {
    pushUndoEntry(rt, { kind: "csv-add-col", colIndex, header: title });
    rt.csvSerializationPending = true;
    rt.csvVersion.update((v) => v + 1);
    if (!rt.dirty()) rt.dirty.set(true);
  });
  scheduleAutosave(tabId);
}

export function undoTabEdit(tabId: string): boolean {
  const rt = getRuntime(tabId);
  if (!rt || rt.undoEntries.length === 0) return false;
  const entry = rt.undoEntries.pop()!;
  rt.redoEntries.push(entry);

  batch(() => {
    if (entry.kind === "text") {
      const restored = applyTextPatchUndo(rt.content(), entry.patch);
      rt.content.set(restored);
      rt.dirty.set(restored !== rt.savedContent());
      rt.externalRevision.update((r) => r + 1);
      if (rt.kind() === "csv") {
        disposeCsvSheet(rt);
        rt.csvSerializationPending = false;
        rt.csvVersion.update((v) => v + 1);
      } else if (rt.mdDoc && rt.mdDoc.setSource(restored)) {
        rt.mdVersion.update((v) => v + 1);
      }
      scheduleStatsRefresh(rt, true);
    } else {
      const sheet = tabCsvSheet(tabId);
      if (entry.kind === "csv-cell") {
        sheet.updateCell(entry.row, entry.col, entry.prev);
      } else if (entry.kind === "csv-add-row") {
        sheet.deleteRow(entry.rowIndex);
      } else if (entry.kind === "csv-del-row") {
        sheet.insertRow(entry.rowIndex, entry.row);
      } else if (entry.kind === "csv-add-col") {
        sheet.popColumn();
      }
      rt.csvSerializationPending = true;
      rt.csvVersion.update((v) => v + 1);
      rt.dirty.set(true);
    }
    rt.undoDepth.set(rt.undoEntries.length);
    rt.redoDepth.set(rt.redoEntries.length);
  });
  return true;
}

export function redoTabEdit(tabId: string): boolean {
  const rt = getRuntime(tabId);
  if (!rt || rt.redoEntries.length === 0) return false;
  const entry = rt.redoEntries.pop()!;
  rt.undoEntries.push(entry);

  batch(() => {
    if (entry.kind === "text") {
      const next = applyTextPatchRedo(rt.content(), entry.patch);
      rt.content.set(next);
      rt.dirty.set(next !== rt.savedContent());
      rt.externalRevision.update((r) => r + 1);
      if (rt.kind() === "csv") {
        disposeCsvSheet(rt);
        rt.csvSerializationPending = false;
        rt.csvVersion.update((v) => v + 1);
      } else if (rt.mdDoc && rt.mdDoc.setSource(next)) {
        rt.mdVersion.update((v) => v + 1);
      }
      scheduleStatsRefresh(rt, true);
    } else {
      const sheet = tabCsvSheet(tabId);
      if (entry.kind === "csv-cell") {
        sheet.updateCell(entry.row, entry.col, entry.next);
      } else if (entry.kind === "csv-add-row") {
        sheet.insertRow(entry.rowIndex, entry.row);
      } else if (entry.kind === "csv-del-row") {
        sheet.deleteRow(entry.rowIndex);
      } else if (entry.kind === "csv-add-col") {
        sheet.appendColumn(entry.header);
      }
      rt.csvSerializationPending = true;
      rt.csvVersion.update((v) => v + 1);
      rt.dirty.set(true);
    }
    rt.undoDepth.set(rt.undoEntries.length);
    rt.redoDepth.set(rt.redoEntries.length);
  });
  return true;
}

export async function saveTab(tabId: string, options?: { quiet?: boolean }): Promise<boolean> {
  const rt = getRuntime(tabId);
  if (!rt) return false;

  flushTabEditorOnly(tabId);
  let targetPath = rt.path();
  const wasNew = targetPath === null;

  if (!targetPath) {
    const root = _vaultRoot() ?? safeHomeDir();
    targetPath = path.join(root, sanitizeFileName(rt.title()));
  }

  _saveStatus.set("saving");
  try {
    let savedTextSnapshot: string | null = null;
    if (rt.kind() === "csv" && rt.csvSheet) {
      // Stream directly from Rust CsvSheet arena via BufWriter off-thread (0 JS string, no 8 MiB cap!)
      await rt.csvSheet.saveToFileAsync(targetPath);
    } else if (rt.kind() !== "csv") {
      const doc = rt.mdDoc ?? (rt.mdDoc = new MarkdownDoc(rt.content()));
      if (rt.mdContentMaterialized) {
        const text = rt.content();
        doc.setSource(text);
        savedTextSnapshot = text;
      }
      await doc.saveToFileAsync(targetPath);
    } else {
      // CSV edited directly in Source mode without an active CsvSheet
      const text = rt.content();
      savedTextSnapshot = text;
      const tmpDoc = new MarkdownDoc(text);
      try {
        await tmpDoc.saveToFileAsync(targetPath);
      } finally {
        tmpDoc.dispose();
      }
    }

    const savedAt = Date.now();
    const renamedId = targetPath !== tabId;

    batch(() => {
      rt.path.set(targetPath!);
      rt.title.set(getFileName(targetPath!));
      if (rt.kind() === "csv" && rt.csvSheet) {
        rt.csvSerializationPending = false;
        rt.csvContentMaterialized = false;
        rt.dirty.set(false);
      } else if (savedTextSnapshot !== null) {
        rt.savedContent.set(savedTextSnapshot);
        rt.dirty.set(rt.content() !== savedTextSnapshot);
      } else {
        rt.dirty.set(false);
      }
      rt.lastSavedAt.set(savedAt);

      if (renamedId) {
        tabRuntimes.delete(tabId);
        rt.id = targetPath!;
        tabRuntimes.set(targetPath!, rt);
        _tabIds.update((list) => list.map((id) => (id === tabId ? targetPath! : id)));
        if (_activeTabId() === tabId) {
          _activeTabId.set(targetPath!);
        }
      }
      _saveStatus.set("saved");
    });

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
  const id = _activeTabId();
  if (!id) return false;
  return saveTab(id);
}

/** Resolves an Obsidian `[[Wikilink]]` target inside the vault and opens it (creating if missing). */
export async function openWikilink(rawTarget: string): Promise<void> {
  const cleanTarget = rawTarget.split("|")[0].split("#")[0].trim();
  if (!cleanTarget) return;

  const index = _vaultNoteIndex();
  const low = cleanTarget.toLowerCase();
  const found =
    index.get(low) ??
    index.get(`${low}.md`) ??
    index.get(`${low}.mdx`) ??
    index.get(`${low}.csv`);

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
    const lowerOld = oldPath.toLowerCase();

    batch(() => {
      for (const [key, rt] of tabRuntimes.entries()) {
        if (rt.path()?.toLowerCase() === lowerOld) {
          tabRuntimes.delete(key);
          rt.id = targetPath;
          rt.path.set(targetPath);
          rt.title.set(clean);
          rt.kind.set(kind);
          tabRuntimes.set(targetPath, rt);
          _tabIds.update((list) => list.map((id) => (id === key ? targetPath : id)));
          if (_activeTabId()?.toLowerCase() === lowerOld || _activeTabId() === key) {
            _activeTabId.set(targetPath);
          }
          break;
        }
      }
    });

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
    const lower = targetPath.toLowerCase();
    for (const [id, rt] of tabRuntimes.entries()) {
      if (rt.path()?.toLowerCase() === lower) {
        await closeTab(id, true);
        break;
      }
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
        const curId = _activeTabId();
        const saved = await saveImageAsset(
          _vaultRoot(),
          curId ? tabPath(curId) : null,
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
  const id = _activeTabId();
  if (id) flushTabEditorOnly(id);
  batch(() => {
    _exportDefaultFormat.set(format);
    _exportDialogOpen.set(true);
  });
}
export function closeExportDialog(): void {
  _exportDialogOpen.set(false);
}
export function setDefaultAppsDialogOpen(open: boolean): void {
  _defaultAppsDialogOpen.set(open);
}
export function setGalleryOpen(open: boolean): void {
  _galleryOpen.set(open);
}
export function setFileDragOver(over: boolean): void {
  _fileDragOver.set(over);
}
