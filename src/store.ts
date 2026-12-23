import { MarkdownDoc, SystemNative, TextNative, type NativeTextFormat } from "commahash-native";
import fs from "fs/promises";
import { batch, Clipboard, Picker, platform, setColorScheme, signal, Storage, type Signal } from "nsh";
import path from "path";
import { CsvSheet } from "./lib/csv";
import {
  classifyDocument,
  fileUriToPath,
  getFileName,
  isImageFile,
  isInsideFolder,
  relativeMarkdownPath,
  isSupportedDocument,
  sanitizeFileName,
  type DocumentKind,
} from "./lib/files";
import {
  computeDocumentStats,
  serializeFrontmatter,
  toggleTaskInMarkdown,
  type DocumentStats,
} from "./lib/obsidian";
import {
  pickNativeFiles,
  pickNativeSaveFile,
  resolveInitialVaultPath,
  revealInExplorer,
  safeHomeDir,
  scanVaultDirectory,
  type VaultNode,
  type VaultScanResult,
} from "./lib/vaultFs";
import { animateLayoutChange, chooseAction, confirmAction, showToast } from "./ui";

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
  /** The length of the whole text before the edit, which tells whether the patch still fits it. */
  lengthBefore: number;
}

type UndoEntry =
  | { kind: "group"; entries: UndoEntry[] }
  | { kind: "text"; patch: TextPatch }
  | { kind: "csv-cell"; row: number; col: number; prev: string; next: string }
  | { kind: "csv-add-row"; rowIndex: number; row: string[] }
  | { kind: "csv-del-row"; rowIndex: number; row: string[]; blankAbove: number }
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
    lengthBefore: prevLen,
  };
}

/** Swaps one side of a patch for the other; `null` when the text is no longer the one the patch was made for. */
function applyTextPatch(current: string, patch: TextPatch, direction: "undo" | "redo"): string | null {
  const [from, to] = direction === "undo" ? [patch.inserted, patch.removed] : [patch.removed, patch.inserted];
  const lengthAfter = patch.lengthBefore - patch.removed.length + patch.inserted.length;
  if (current.length !== (direction === "undo" ? lengthAfter : patch.lengthBefore)) return null;
  if (!current.startsWith(from, patch.pos)) return null;
  return current.slice(0, patch.pos) + to + current.slice(patch.pos + from.length);
}

const MAX_UNDO_ENTRIES = 160;
const MAX_UNDO_CHARS = 1_500_000;

/** What a file looked like when it was last read or written, to notice what other programs do to it. */
interface DiskStamp {
  mtimeMs: number;
  size: number;
}

interface TabRuntime {
  /** Names the tab for as long as it is open, whatever its file is called. */
  id: string;
  path: Signal<string | null>;
  /** The file's identity (`fileIdentity`): two paths to one file have the same. */
  identity: string | null;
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
  /** How the file is stored on disk (encoding, byte order mark, line endings); null for a new document. */
  format: NativeTextFormat | null;
  diskStamp: DiskStamp | null;
  /** The version on disk the user chose not to replace: autosave leaves it alone without asking again. */
  heldStamp: DiskStamp | null;
  /** Counts the edits, so that a save knows whether it wrote the last one. */
  revision: number;
  saving: Promise<boolean> | null;
  closing: Promise<boolean> | null;
  /** The view to go back to from Source or A4. */
  previousMode: DocumentViewMode | null;
}

const STORAGE_VAULT_KEY = "commahash.vaultRoot";
const STORAGE_RECENT_KEY = "commahash.recentFiles";
const STORAGE_THEME_KEY = "commahash.theme";
const STORAGE_AUTOSAVE_KEY = "commahash.autosave";
const STORAGE_SIDEBAR_WIDTH_KEY = "commahash.sidebarWidth";

export const SIDEBAR_MIN_WIDTH = 196;
export const SIDEBAR_MAX_WIDTH = 380;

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
/** The folder in the vault the new file goes in, `""` for the vault itself. */
const _newFileFolder = signal("");
const _renameTargetPath = signal<string | null>(null);
const _exportDialogOpen = signal(false);
const _exportDefaultFormat = signal<"pdf" | "docx">("pdf");
const _defaultAppsDialogOpen = signal(false);
const _galleryOpen = signal(false);
const _fileDragOver = signal(false);

const _saveStatus = signal<"idle" | "saving" | "saved" | "error">("idle");

let nextTabId = 0;
const autosaveTimers = new Map<string, ReturnType<typeof setTimeout>>();

/* ── Tab Runtime Helpers ── */

function createTabRuntime(init: {
  path: string | null;
  identity: string | null;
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
  format?: NativeTextFormat | null;
  diskStamp?: DiskStamp | null;
}): TabRuntime {
  return {
    id: `tab-${++nextTabId}`,
    path: signal(init.path),
    identity: init.identity,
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
    format: init.format ?? null,
    diskStamp: init.diskStamp ?? null,
    heldStamp: null,
    revision: 0,
    saving: null,
    closing: null,
    previousMode: null,
  };
}

function getRuntime(tabId: string | null | undefined): TabRuntime | null {
  if (!tabId) return null;
  return tabRuntimes.get(tabId) ?? null;
}

function undoCost(entry: UndoEntry): number {
  if (entry.kind === "text") return entry.patch.removed.length + entry.patch.inserted.length;
  if (entry.kind === "csv-cell") return entry.prev.length + entry.next.length;
  if (entry.kind === "group") return entry.entries.reduce((sum, inner) => sum + undoCost(inner), 0);
  return 64;
}

function pushUndoEntry(rt: TabRuntime, entry: UndoEntry): void {
  rt.undoEntries.push(entry);
  rt.undoChars += undoCost(entry);
  rt.redoEntries.length = 0;
  while (
    rt.undoEntries.length > MAX_UNDO_ENTRIES ||
    (rt.undoEntries.length > 10 && rt.undoChars > MAX_UNDO_CHARS)
  ) {
    rt.undoChars -= undoCost(rt.undoEntries.shift()!);
  }
  rt.undoDepth.set(rt.undoEntries.length);
  rt.redoDepth.set(0);
}

function clearUndo(rt: TabRuntime): void {
  rt.undoEntries.length = 0;
  rt.redoEntries.length = 0;
  rt.undoChars = 0;
  rt.undoDepth.set(0);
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

function cancelAutosave(tabId: string): void {
  const timer = autosaveTimers.get(tabId);
  if (timer) clearTimeout(timer);
  autosaveTimers.delete(tabId);
}

/** Whether autosave takes care of the tab: its document has a file, or a vault to put one in. */
function savesItself(rt: TabRuntime): boolean {
  return _autosaveEnabled() && (rt.path() !== null || _vaultRoot() !== null);
}

function scheduleAutosave(tabId: string): void {
  if (!_autosaveEnabled()) return;
  cancelAutosave(tabId);
  const timer = setTimeout(() => {
    autosaveTimers.delete(tabId);
    const rt = getRuntime(tabId);
    if (rt && rt.dirty() && savesItself(rt)) {
      void saveTab(tabId, { background: true });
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

/** Brings the text over from Rust, where a table or a large note keeps it until an editor needs it. */
function materializeContent(rt: TabRuntime): void {
  if (rt.csvSheet && (rt.csvSerializationPending || !rt.csvContentMaterialized)) {
    const serialized = rt.csvSheet.serialize();
    const wasDirty = rt.dirty();
    rt.csvSerializationPending = false;
    rt.csvContentMaterialized = true;
    rt.content.set(serialized);
    if (!wasDirty) rt.savedContent.set(serialized);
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
}

/** Flushes any debounced live-editor serialization or lazy native Rust arena materialization synchronously. */
export function flushTabContent(tabId: string): string {
  const rt = getRuntime(tabId);
  if (!rt) return "";
  rt.flushEditor?.();
  materializeContent(rt);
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
  rt.revision++;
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
export const newFileFolder = () => _newFileFolder();
export const renameTargetPath = () => _renameTargetPath();
export const exportDialogOpen = () => _exportDialogOpen();
export const exportDefaultFormat = () => _exportDefaultFormat();
export const defaultAppsDialogOpen = () => _defaultAppsDialogOpen();
export const galleryOpen = () => _galleryOpen();
/** Whether something covers the documents and has the keyboard. */
export const dialogOpen = () =>
  _commandPaletteOpen() ||
  _openFolderDialogOpen() ||
  _newFileDialogOpen() ||
  _renameTargetPath() !== null ||
  _exportDialogOpen() ||
  _defaultAppsDialogOpen() ||
  _galleryOpen();
export const fileDragOver = () => _fileDragOver();

/* ── Persistence Helpers ── */

async function persistRecent(entries: RecentFileEntry[]): Promise<void> {
  try {
    await Storage.setItem(STORAGE_RECENT_KEY, JSON.stringify(entries.slice(0, 12)));
  } catch {
    // Non-fatal
  }
}

function samePath(a: string | null, b: string | null): boolean {
  return a !== null && b !== null && pathKey(a) === pathKey(b);
}

/** A path as a key: file names differ by letter case on Linux only. */
function pathKey(filePath: string): string {
  return platform.os === "linux" ? filePath : filePath.toLowerCase();
}

function setRecentFiles(entries: RecentFileEntry[]): void {
  const next = entries.slice(0, 12);
  _recentFiles.set(next);
  void persistRecent(next);
}

function recordRecentFile(filePath: string, kind: DocumentKind): void {
  const entry = { path: filePath, name: getFileName(filePath), kind, openedAt: Date.now() };
  setRecentFiles([entry, ..._recentFiles().filter((r) => !samePath(r.path, filePath))]);
}

function forgetRecentFile(filePath: string): void {
  setRecentFiles(_recentFiles().filter((r) => !samePath(r.path, filePath)));
}

/* ── Reading Documents ── */

/** Markdown documents above 48 KB open directly into virtualized Reading View (<15 ms vs 320+ ms RichEditor mount). */
const LARGE_MARKDOWN_READING_THRESHOLD = 48_000;

async function readDiskStamp(filePath: string): Promise<DiskStamp | null> {
  try {
    const st = await fs.stat(filePath);
    return { mtimeMs: st.mtimeMs, size: st.size };
  } catch {
    return null;
  }
}

function sameStamp(a: DiskStamp | null, b: DiskStamp | null): boolean {
  return a !== null && b !== null && a.mtimeMs === b.mtimeMs && a.size === b.size;
}

/** What two paths to one file have in common, however they are written: letter case, links, mapped drives. */
async function fileIdentity(filePath: string): Promise<string> {
  try {
    return pathKey(await SystemNative.canonicalPathAsync(filePath));
  } catch {
    return pathKey(filePath);
  }
}

interface LoadedDocument {
  csvSheet: CsvSheet | null;
  mdDoc: MarkdownDoc | null;
  /** Empty while the text stays in Rust: a table, or a large note in Reading View. */
  content: string;
  materialized: boolean;
  format: NativeTextFormat;
  diskStamp: DiskStamp | null;
}

/** Reads a document off the UI thread; the stamp is taken first, so a later change is never missed. */
async function readDocument(filePath: string, kind: DocumentKind): Promise<LoadedDocument> {
  const diskStamp = await readDiskStamp(filePath);
  if (kind === "csv") {
    const csvSheet = await CsvSheet.fromFileAsync(filePath);
    return { csvSheet, mdDoc: null, content: "", materialized: false, format: csvSheet.format(), diskStamp };
  }
  const mdDoc = await MarkdownDoc.fromFileAsync(filePath);
  const materialized = mdDoc.len <= LARGE_MARKDOWN_READING_THRESHOLD;
  return {
    csvSheet: null,
    mdDoc,
    content: materialized ? mdDoc.source() : "",
    materialized,
    format: mdDoc.format(),
    diskStamp,
  };
}

function defaultViewMode(kind: DocumentKind, large = false): DocumentViewMode {
  if (kind === "csv") return "table";
  return large ? "reading" : "live";
}

async function loadTabRuntimeFromDisk(filePath: string, identity: string): Promise<TabRuntime> {
  const kind = classifyDocument(filePath) ?? "markdown";
  const loaded = await readDocument(filePath, kind);
  return createTabRuntime({
    path: filePath,
    identity,
    title: getFileName(filePath),
    kind,
    content: loaded.content,
    savedContent: loaded.content,
    viewMode: defaultViewMode(kind, !loaded.materialized),
    lastSavedAt: Date.now(),
    csvSheet: loaded.csvSheet,
    csvContentMaterialized: kind !== "csv",
    mdDoc: loaded.mdDoc,
    mdContentMaterialized: loaded.materialized,
    initialStats: loaded.mdDoc?.stats() ?? null,
    format: loaded.format,
    diskStamp: loaded.diskStamp,
  });
}

/** Shows what the file says now, in place of what the tab has. */
async function reloadTab(rt: TabRuntime): Promise<void> {
  const filePath = rt.path();
  if (!filePath) return;
  const revision = rt.revision;
  const kind = rt.kind();
  let loaded: LoadedDocument;
  try {
    loaded = await readDocument(filePath, kind);
  } catch {
    return; // The file went away: the tab keeps the text there is.
  }
  if (!tabRuntimes.has(rt.id) || rt.revision !== revision) {
    loaded.csvSheet?.dispose();
    loaded.mdDoc?.dispose();
    return;
  }
  cancelAutosave(rt.id);
  batch(() => {
    disposeCsvSheet(rt);
    disposeMarkdownDoc(rt);
    rt.csvSheet = loaded.csvSheet;
    rt.mdDoc = loaded.mdDoc;
    rt.format = loaded.format;
    rt.diskStamp = loaded.diskStamp;
    rt.heldStamp = null;
    rt.csvSerializationPending = false;
    rt.csvContentMaterialized = kind !== "csv";
    rt.mdContentMaterialized = kind === "csv" || loaded.materialized;
    rt.content.set(loaded.content);
    rt.savedContent.set(loaded.content);
    rt.dirty.set(false);
    clearUndo(rt);
    rt.revision++;
    rt.csvVersion.update((v) => v + 1);
    rt.mdVersion.update((v) => v + 1);
    const mode = rt.viewMode();
    if (mode === "source" || mode === "live") materializeContent(rt);
    rt.externalRevision.update((r) => r + 1);
  });
  scheduleStatsRefresh(rt, true);
}

/** Takes in what other programs did to the open files. A tab with edits of its own keeps them, and asks when it is saved. */
export async function syncTabsWithDisk(): Promise<void> {
  for (const rt of [...tabRuntimes.values()]) {
    const filePath = rt.path();
    if (!filePath || rt.dirty() || rt.saving) continue;
    const stamp = await readDiskStamp(filePath);
    if (!stamp || sameStamp(stamp, rt.diskStamp) || rt.dirty() || rt.saving) continue;
    await reloadTab(rt);
  }
}

/* ── Initialization (parallel Storage reads for faster cold boot) ── */

interface StoredPreferences {
  theme: string | null;
  autosave: string | null;
  recent: string | null;
  vault: string | null;
  sidebarWidth: string | null;
}

async function readPreferences(): Promise<StoredPreferences> {
  const read = (key: string) => Storage.getItem(key).catch(() => null);
  const [theme, autosave, recent, vault, storedWidth] = await Promise.all([
    read(STORAGE_THEME_KEY),
    read(STORAGE_AUTOSAVE_KEY),
    read(STORAGE_RECENT_KEY),
    read(STORAGE_VAULT_KEY),
    read(STORAGE_SIDEBAR_WIDTH_KEY),
  ]);
  return { theme, autosave, recent, vault, sidebarWidth: storedWidth };
}

function applyPreferences(stored: StoredPreferences): void {
  batch(() => {
    const { theme } = stored;
    if (theme === "light" || theme === "dark" || theme === "system") {
      _themePreference.set(theme);
      setColorScheme(theme);
    }
    if (stored.autosave === "false") _autosaveEnabled.set(false);
    const width = Number(stored.sidebarWidth);
    if (width) _sidebarWidth.set(clampSidebarWidth(width));
    if (stored.recent) {
      try {
        const parsed = JSON.parse(stored.recent) as RecentFileEntry[];
        if (Array.isArray(parsed)) _recentFiles.set(parsed);
      } catch {
        // Ignore malformed cache
      }
    }
  });
}

let initialized = false;
/** Documents wait for the stored preferences before they show: the theme, and the recent files they join. */
let preferencesReady: Promise<void> = Promise.resolve();

async function isFolder(folderPath: string): Promise<boolean> {
  try {
    return (await fs.stat(folderPath)).isDirectory();
  } catch {
    return false;
  }
}

/**
 * Bootstraps persisted preferences and workspace. Files the app was launched with (`CommaHash.exe <file>`)
 * load at once, in parallel with the preferences, and show before any folder is scanned.
 */
export async function initializeWorkspace(): Promise<void> {
  if (initialized) return;
  initialized = true;

  const stored = readPreferences();
  preferencesReady = stored.then(applyPreferences);
  await openFilesFromDisk(SystemNative.launchFileArgs());
  await preferencesReady;

  const { vault } = await stored;
  const storedVault = vault && (await isFolder(vault)) ? vault : null;
  const launched = getRuntime(_activeTabId())?.path();
  if (launched) {
    // A file opened from the file manager shows beside its neighbors; the user's vault stays their vault.
    const inVault = storedVault !== null && isInsideFolder(storedVault, launched);
    await openVaultFolder(inVault ? storedVault : path.dirname(launched), { remember: false });
    return;
  }
  await openVaultFolder(storedVault ?? (await resolveInitialVaultPath()), { autoOpenFirst: true });
}

/* ── Vault Actions ── */

let vaultRequests = 0;

export async function openVaultFolder(
  folderPath: string,
  options?: { autoOpenFirst?: boolean; remember?: boolean },
): Promise<void> {
  const request = ++vaultRequests;
  const normalized = path.resolve(folderPath);
  // Delay showing the scanning spinner by 120 ms so fast native Rust scans never flash a throwaway Spinner commit.
  const spinnerTimer = setTimeout(() => {
    if (request === vaultRequests) _vaultLoading.set(true);
  }, 120);

  try {
    if (!(await isFolder(normalized))) {
      throw new Error("The selected path is not a folder.");
    }
    const scan = await scanVaultDirectory(normalized);
    // Not only at the end: the first note opens after this, and the spinner must not come up over the tree then.
    clearTimeout(spinnerTimer);
    if (request !== vaultRequests) return;

    batch(() => {
      _vaultError.set(null);
      _vaultRoot.set(scan.rootPath);
      commitVaultScan(scan);
      _expandedFolders.set(scan.nodes.filter((n) => n.isDirectory).map((n) => n.id));
      _vaultLoading.set(false);
      _selectedTreeId.set(treeIdOf(getRuntime(_activeTabId())?.path() ?? null));
    });
    if (options?.remember !== false) {
      void Storage.setItem(STORAGE_VAULT_KEY, scan.rootPath).catch(() => {});
    }

    if (options?.autoOpenFirst && _tabIds().length === 0 && opening.size === 0) {
      const welcome =
        scan.allFiles.find((f) => f.name.toLowerCase() === "welcome.md") ??
        scan.allFiles.find((f) => f.kind === "markdown") ??
        scan.allFiles[0];
      if (welcome) await openFileFromDisk(welcome.path);
    }
  } catch (err) {
    if (request !== vaultRequests) return;
    const description = err instanceof Error ? err.message : String(err);
    batch(() => {
      _vaultLoading.set(false);
      // The folder that is open stays open when another one cannot be.
      if (_vaultRoot() === null) _vaultError.set(description);
    });
    showToast("Could not open folder", { description, tone: "danger" });
  } finally {
    clearTimeout(spinnerTimer);
    _workspaceReady.set(true);
  }
}

/** What the shown scan found (`VaultScanResult.signature`). */
let vaultSignature = "";

function commitVaultScan(scan: VaultScanResult): void {
  vaultSignature = scan.signature;
  _vaultNodes.set(scan.nodes);
  _vaultNoteIndex.set(scan.noteIndex);
  _vaultAssetIndex.set(scan.assetIndex);
  _vaultAllFiles.set(scan.allFiles);
}

export async function refreshVault(): Promise<void> {
  const root = _vaultRoot();
  if (!root) return;
  try {
    const scan = await scanVaultDirectory(root);
    // Most checks find nothing new: the tree is left alone then.
    if (_vaultRoot() === root && scan.signature !== vaultSignature) batch(() => commitVaultScan(scan));
  } catch {
    // Non-fatal
  }
}

/** The tree's own spelling of a path, so its row shows as selected. */
function treeIdOf(filePath: string | null): string | null {
  if (filePath === null) return null;
  return _vaultAllFiles().find((f) => samePath(f.path, filePath))?.path ?? filePath;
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

/** Documents being read, by file identity: whoever asks for one again meanwhile gets the same tab. */
const opening = new Map<string, Promise<TabRuntime | null>>();
let openRequests = 0;

function findTab(matches: (rt: TabRuntime) => boolean): TabRuntime | null {
  for (const rt of tabRuntimes.values()) {
    if (matches(rt)) return rt;
  }
  return null;
}

function addTab(rt: TabRuntime): void {
  tabRuntimes.set(rt.id, rt);
  _tabIds.update((list) => [...list, rt.id]);
}

function activateTab(rt: TabRuntime): void {
  const currentId = _activeTabId();
  if (currentId && currentId !== rt.id) flushTabEditorOnly(currentId);
  batch(() => {
    _activeTabId.set(rt.id);
    _selectedTreeId.set(treeIdOf(rt.path()));
    _galleryOpen.set(false);
    _workspaceReady.set(true);
  });
}

async function loadDocument(filePath: string, identity: string): Promise<TabRuntime | null> {
  try {
    const rt = await loadTabRuntimeFromDisk(filePath, identity);
    await preferencesReady;
    batch(() => {
      addTab(rt);
      recordRecentFile(filePath, rt.kind());
    });
    if (rt.viewMode() === "reading") {
      showToast("Opened large note in fast Reading View", {
        description: "Switch to Live or Source anytime from the top bar.",
        tone: "info",
        timeout: 2600,
      });
    }
    return rt;
  } catch (err) {
    if (!(await fs.exists(filePath))) forgetRecentFile(filePath);
    showToast(`Could not open “${getFileName(filePath)}”`, {
      description: err instanceof Error ? err.message : String(err),
      tone: "danger",
    });
    return null;
  }
}

/** The tab of a file: the one that is open, or a new one. A file is never open twice. */
async function openDocument(filePath: string): Promise<TabRuntime | null> {
  const resolved = path.resolve(filePath);
  const shown = findTab((rt) => samePath(rt.path(), resolved));
  if (shown) return shown;

  const identity = await fileIdentity(resolved);
  const open = findTab((rt) => rt.identity === identity);
  if (open) return open;
  const pending = opening.get(identity);
  if (pending) return pending;

  const loading = loadDocument(resolved, identity);
  opening.set(identity, loading);
  try {
    return await loading;
  } finally {
    opening.delete(identity);
  }
}

/** Opens files, each in one tab, and shows the last. A later request to open something keeps the focus. */
export async function openFilesFromDisk(filePaths: string[]): Promise<DocumentTab | null> {
  if (filePaths.length === 0) return null;
  const request = ++openRequests;
  let last: TabRuntime | null = null;
  for (const filePath of filePaths) {
    last = (await openDocument(filePath)) ?? last;
  }
  if (!last || !tabRuntimes.has(last.id)) return null;
  if (request === openRequests || _activeTabId() === null) activateTab(last);
  return snapshotTab(last);
}

export async function openFileFromDisk(filePath: string): Promise<DocumentTab | null> {
  return openFilesFromDisk([filePath]);
}

let pickingFiles = false;

/** Asks for files to open, starting in the folder of the document at hand. */
export async function pickAndOpenFiles(): Promise<void> {
  if (pickingFiles) return;
  pickingFiles = true;
  try {
    const active = getRuntime(_activeTabId())?.path();
    const start = active ? path.dirname(active) : _vaultRoot() ?? safeHomeDir();
    const picked = await pickNativeFiles(start);
    if (picked) await openFilesFromDisk(picked);
    else await openPickedCopies();
  } catch (err) {
    showToast("File picker unavailable", {
      description: err instanceof Error ? err.message : String(err),
      tone: "warning",
    });
  } finally {
    pickingFiles = false;
  }
}

/** Where the system has no dialog that tells paths: the picked files open as new documents. */
async function openPickedCopies(): Promise<void> {
  const picked = await Picker.pickFiles({
    multiple: true,
    filters: [
      { name: "Documents & Tables", extensions: ["md", "mdx", "markdown", "csv", "tsv", "txt"] },
      { name: "Markdown", extensions: ["md", "mdx", "markdown"] },
      { name: "CSV / TSV", extensions: ["csv", "tsv"] },
    ],
  });
  for (const item of picked) {
    if (item.status !== "read" || !item.file) {
      showToast("File too large to open", { description: item.name, tone: "warning" });
      continue;
    }
    openNewTab(item.name, classifyDocument(item.name) ?? "markdown", await item.file.text());
  }
}

/** Opens a document that has no file yet. It counts as changed once the user edits it. */
function openNewTab(title: string, kind: DocumentKind, content: string): DocumentTab {
  const rt = createTabRuntime({
    path: null,
    identity: null,
    title,
    kind,
    content,
    savedContent: content,
    viewMode: defaultViewMode(kind),
    lastSavedAt: null,
  });
  openRequests++;
  batch(() => {
    addTab(rt);
    activateTab(rt);
  });
  return snapshotTab(rt);
}

const EXTENSION_OF_KIND: Record<DocumentKind, string> = { markdown: ".md", mdx: ".mdx", csv: ".csv" };

function newDocumentContent(kind: DocumentKind, title: string): string {
  if (kind === "csv") return "Name,Category,Value,Status\nItem A,Core,120,Active\nItem B,Growth,85,Planned\n";
  const now = new Date();
  const two = (n: number) => String(n).padStart(2, "0");
  const yaml = serializeFrontmatter([
    { key: "title", value: title },
    { key: "date", value: `${now.getFullYear()}-${two(now.getMonth() + 1)}-${two(now.getDate())}` },
    { key: "tags", value: ["note"] },
  ]);
  return `---\n${yaml}\n---\n\n# ${title}\n\n`;
}

/** The first of `name`, `name 2`, … that `folder` has no file of. */
async function freeFilePath(folder: string, name: string): Promise<string> {
  const { name: base, ext } = path.parse(name);
  let candidate = path.join(folder, name);
  for (let n = 2; await fs.exists(candidate); n++) {
    candidate = path.join(folder, `${base} ${n}${ext}`);
  }
  return candidate;
}

/** Creates a file in the vault (folders in its name included), or an untitled tab without a name or a vault. */
export async function createNewDocument(
  fileName?: string,
  kindOverride?: DocumentKind,
): Promise<DocumentTab | null> {
  const root = _vaultRoot();
  const parts = (fileName ?? "")
    .split(/[\\/]/)
    .map(sanitizeFileName)
    .filter((part) => part !== "" && part !== "." && part !== "..");
  const typedName = parts.pop();
  // An extension the user typed says what the document is; "Version 1.2" has none.
  const typedKind = typedName ? classifyDocument(typedName) : null;
  const kind = typedKind ?? kindOverride ?? "markdown";
  const extension = EXTENSION_OF_KIND[kind];

  if (!typedName || !root) {
    if (typedName) {
      return openNewTab(typedKind ? typedName : typedName + extension, kind, newDocumentContent(kind, typedName));
    }
    let n = 1;
    let title = "";
    do {
      title = `Untitled-${n++}${extension}`;
    } while (findTab((rt) => rt.title() === title) || (root && (await fs.exists(path.join(root, title)))));
    return openNewTab(title, kind, newDocumentContent(kind, "Untitled Note"));
  }

  const finalName = typedKind ? typedName : typedName + extension;
  const targetPath = path.join(root, ...parts, finalName);
  try {
    if (await fs.exists(targetPath)) {
      showToast(`“${finalName}” already exists`, { description: "Opened the existing document.", timeout: 2400 });
      return await openFileFromDisk(targetPath);
    }
    await fs.mkdir(path.dirname(targetPath), { recursive: true });
    await fs.writeFile(targetPath, newDocumentContent(kind, path.parse(finalName).name));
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

export function selectTab(tabId: string): void {
  const rt = getRuntime(tabId);
  if (rt) activateTab(rt);
}

/** Whether the tab can go: its edits are saved, or the user gave them up. */
async function settleEdits(rt: TabRuntime): Promise<boolean> {
  flushTabEditorOnly(rt.id);
  if (rt.saving) await rt.saving;
  if (!rt.dirty()) return true;
  if (savesItself(rt) && (await saveTab(rt.id, { quiet: true }))) return true;
  if (!tabRuntimes.has(rt.id) || !rt.dirty()) return true;

  const answer = await chooseAction({
    title: `Save changes to “${rt.title()}”?`,
    description: "Your edits are lost if you don't save them.",
    actions: [
      { id: "save", label: "Save" },
      { id: "discard", label: "Don't save", role: "destructive" },
      { id: "cancel", label: "Cancel", role: "cancel" },
    ],
  });
  if (answer === "save") return saveTab(rt.id, { quiet: true });
  return answer === "discard";
}

/** Closes a tab, saving its edits or asking about them first. Resolves with whether it closed. */
export async function closeTab(tabId: string, force = false): Promise<boolean> {
  const rt = getRuntime(tabId);
  if (!rt) return true;
  if (!force) {
    // Pressing Close again while the question shows does not ask twice.
    rt.closing ??= settleEdits(rt).finally(() => {
      rt.closing = null;
    });
    if (!(await rt.closing)) return false;
  }
  if (tabRuntimes.has(tabId)) removeTab(rt);
  return true;
}

/** Closes tabs one after another, until the user keeps one. */
export async function closeTabs(ids: string[]): Promise<boolean> {
  for (const id of ids) {
    if (!(await closeTab(id))) return false;
  }
  return true;
}

function removeTab(rt: TabRuntime): void {
  cancelAutosave(rt.id);
  if (rt.statsTimer) {
    clearTimeout(rt.statsTimer);
    rt.statsTimer = null;
  }
  const ids = _tabIds();
  const index = ids.indexOf(rt.id);
  const next = ids.filter((id) => id !== rt.id);
  tabRuntimes.delete(rt.id);
  batch(() => {
    if (_activeTabId() === rt.id) {
      const neighbor = getRuntime(next[Math.min(index, next.length - 1)]);
      _activeTabId.set(neighbor?.id ?? null);
      _selectedTreeId.set(treeIdOf(neighbor?.path() ?? null));
    }
    _tabIds.set(next);
  });
  disposeCsvSheet(rt);
  disposeMarkdownDoc(rt);
}

let leaving: Promise<boolean> | null = null;

/** Whether the app can close: every edit is saved, or the user gave it up. */
export function settleAllEdits(): Promise<boolean> {
  leaving ??= (async () => {
    for (const id of _tabIds()) {
      const rt = getRuntime(id);
      if (!rt) continue;
      flushTabEditorOnly(id);
      if (!rt.dirty() && !rt.saving) continue;
      if (!savesItself(rt)) activateTab(rt);
      if (!(await settleEdits(rt))) return false;
    }
    return true;
  })().finally(() => {
    leaving = null;
  });
  return leaving;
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
    rt.previousMode = rt.viewMode();
    rt.viewMode.set(mode);
    rt.externalRevision.update((r) => r + 1);
  });
}

/** Goes to a view, or back from it to the one before. */
export function toggleTabViewMode(tabId: string, mode: "source" | "a4"): void {
  const rt = getRuntime(tabId);
  if (!rt) return;
  if (rt.viewMode() !== mode) {
    setTabViewMode(tabId, mode);
    return;
  }
  const back = rt.previousMode;
  setTabViewMode(tabId, back && back !== mode ? back : defaultViewMode(rt.kind()));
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
  const isDirty = nextContent !== rt.savedContent();
  if (prev === nextContent && !rt.csvSerializationPending) {
    // An editor marks the tab before it knows whether the text changed at all.
    if (rt.dirty() !== isDirty) rt.dirty.set(isDirty);
    return;
  }

  rt.revision++;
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
    rt.revision++;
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

function commitCsvEdit(rt: TabRuntime, entries: UndoEntry[]): void {
  if (entries.length === 0) return;
  rt.revision++;
  batch(() => {
    for (const entry of entries) pushUndoEntry(rt, entry);
    rt.csvSerializationPending = true;
    rt.csvVersion.update((v) => v + 1);
    if (!rt.dirty()) rt.dirty.set(true);
  });
  scheduleAutosave(rt.id);
}

export function updateCsvTabCell(tabId: string, sourceRow: number, sourceCol: number, nextVal: string): void {
  const rt = getRuntime(tabId);
  if (!rt) return;
  const prev = tabCsvSheet(tabId).updateCell(sourceRow, sourceCol, nextVal);
  if (prev === null) return;
  commitCsvEdit(rt, [{ kind: "csv-cell", row: sourceRow, col: sourceCol, prev, next: nextVal }]);
}

export interface CsvCellEdit {
  row: number;
  col: number;
  value: string;
}

/** Changes many cells as one edit, which one undo takes back. Rows past the end are added. Gives back how many changed. */
export function updateCsvTabCells(tabId: string, edits: CsvCellEdit[]): number {
  const rt = getRuntime(tabId);
  if (!rt || edits.length === 0) return 0;
  const sheet = tabCsvSheet(tabId);
  const entries: UndoEntry[] = [];
  const lastRow = edits.reduce((last, edit) => Math.max(last, edit.row), 0);
  while (sheet.rowCount <= lastRow) {
    const rowIndex = sheet.appendEmptyRow();
    entries.push({ kind: "csv-add-row", rowIndex, row: new Array<string>(sheet.colCount).fill("") });
  }
  let changed = 0;
  for (const { row, col, value } of edits) {
    if (sheet.cellValue(row, col) === value) continue;
    const prev = sheet.updateCell(row, col, value);
    if (prev === null) continue;
    entries.push({ kind: "csv-cell", row, col, prev, next: value });
    changed++;
  }
  if (entries.length > 1) commitCsvEdit(rt, [{ kind: "group", entries }]);
  else commitCsvEdit(rt, entries);
  return changed;
}

export function appendCsvTabRow(tabId: string): number {
  const rt = getRuntime(tabId);
  if (!rt) return -1;
  const sheet = tabCsvSheet(tabId);
  const rowIndex = sheet.appendEmptyRow();
  const row = new Array<string>(sheet.colCount).fill("");
  commitCsvEdit(rt, [{ kind: "csv-add-row", rowIndex, row }]);
  return rowIndex;
}

export function deleteCsvTabRow(tabId: string, sourceRow: number): void {
  const rt = getRuntime(tabId);
  if (!rt) return;
  const sheet = tabCsvSheet(tabId);
  const blankAbove = sheet.blankLinesAbove(sourceRow);
  const row = sheet.deleteRow(sourceRow);
  if (row) commitCsvEdit(rt, [{ kind: "csv-del-row", rowIndex: sourceRow, row, blankAbove }]);
}

export function appendCsvTabColumn(tabId: string, title: string): void {
  const rt = getRuntime(tabId);
  if (!rt) return;
  const colIndex = tabCsvSheet(tabId).appendColumn(title);
  commitCsvEdit(rt, [{ kind: "csv-add-col", colIndex, header: title }]);
}

/** Takes an edit back or makes it again. False when the text is no longer the one it was made in. */
function replayEntry(rt: TabRuntime, entry: UndoEntry, direction: "undo" | "redo"): boolean {
  const undoing = direction === "undo";
  if (entry.kind === "group") {
    const entries = undoing ? [...entry.entries].reverse() : entry.entries;
    return entries.every((inner) => replayEntry(rt, inner, direction));
  }
  if (entry.kind === "text") {
    const next = applyTextPatch(flushTabContent(rt.id), entry.patch, direction);
    if (next === null) return false;
    rt.content.set(next);
    rt.dirty.set(next !== rt.savedContent());
    rt.externalRevision.update((r) => r + 1);
    if (rt.kind() === "csv") {
      disposeCsvSheet(rt);
      rt.csvVersion.update((v) => v + 1);
    } else if (rt.mdDoc?.setSource(next)) {
      rt.mdVersion.update((v) => v + 1);
    }
    scheduleStatsRefresh(rt, true);
    return true;
  }
  const sheet = tabCsvSheet(rt.id);
  if (entry.kind === "csv-cell") {
    sheet.updateCell(entry.row, entry.col, undoing ? entry.prev : entry.next);
  } else if (entry.kind === "csv-add-col") {
    if (undoing) sheet.popColumn();
    else sheet.appendColumn(entry.header);
  } else if ((entry.kind === "csv-add-row") === undoing) {
    sheet.deleteRow(entry.rowIndex);
  } else {
    sheet.insertRow(entry.rowIndex, entry.row, entry.kind === "csv-del-row" ? entry.blankAbove : 0);
  }
  rt.csvSerializationPending = true;
  rt.csvVersion.update((v) => v + 1);
  rt.dirty.set(true);
  return true;
}

function replayLastEdit(tabId: string, direction: "undo" | "redo"): boolean {
  const rt = getRuntime(tabId);
  if (!rt) return false;
  flushTabEditorOnly(tabId);
  const undoing = direction === "undo";
  const entry = (undoing ? rt.undoEntries : rt.redoEntries).pop();
  if (!entry) return false;

  rt.revision++;
  let replayed = false;
  batch(() => {
    replayed = replayEntry(rt, entry, direction);
    if (!replayed) {
      clearUndo(rt);
      return;
    }
    (undoing ? rt.redoEntries : rt.undoEntries).push(entry);
    rt.undoChars += undoing ? -undoCost(entry) : undoCost(entry);
    rt.undoDepth.set(rt.undoEntries.length);
    rt.redoDepth.set(rt.redoEntries.length);
  });
  scheduleAutosave(tabId);
  return replayed;
}

export function undoTabEdit(tabId: string): boolean {
  return replayLastEdit(tabId, "undo");
}

export function redoTabEdit(tabId: string): boolean {
  return replayLastEdit(tabId, "redo");
}

/* ── Saving ── */

interface SaveOptions {
  /** No message when it worked. */
  quiet?: boolean;
  /** Autosave: quiet, and it leaves alone what the user was asked about before. */
  background?: boolean;
}

/** Saves a tab. Saves of one tab follow each other: edits made during one are written by the next. */
export function saveTab(tabId: string, options: SaveOptions = {}): Promise<boolean> {
  const rt = getRuntime(tabId);
  if (!rt) return Promise.resolve(false);
  if (rt.saving) {
    return rt.saving.then((ok) => (ok && tabRuntimes.has(tabId) ? saveTab(tabId, options) : ok));
  }
  rt.saving = writeTab(rt, options).finally(() => {
    rt.saving = null;
  });
  return rt.saving;
}

/** Where a document without a file is saved: in the vault, else where the user says. */
async function chooseNewFilePath(rt: TabRuntime): Promise<string | null> {
  const name = sanitizeFileName(rt.title());
  const root = _vaultRoot();
  if (root) return freeFilePath(root, name);
  const picked = await pickNativeSaveFile(name, path.extname(name).slice(1), safeHomeDir());
  return picked === undefined ? freeFilePath(safeHomeDir(), name) : picked;
}

/** Asks before a save would undo what another program wrote to the file meanwhile. */
async function mayReplaceFile(rt: TabRuntime, filePath: string, background: boolean): Promise<boolean> {
  const stamp = await readDiskStamp(filePath);
  if (!stamp || !rt.diskStamp || sameStamp(stamp, rt.diskStamp)) return true;
  if (background && sameStamp(stamp, rt.heldStamp)) return false;
  if (rt.kind() !== "csv" && rt.mdContentMaterialized) {
    // Backup and sync programs touch files without changing them.
    const onDisk = await MarkdownDoc.fromFileAsync(filePath).catch(() => null);
    const same = onDisk?.source() === rt.savedContent();
    onDisk?.dispose();
    if (same) return true;
  }

  const answer = await chooseAction({
    title: `“${rt.title()}” was changed by another program`,
    description: "The file on disk is newer than the version you started from.",
    actions: [
      { id: "replace", label: "Save mine", role: "destructive" },
      { id: "reload", label: "Load theirs" },
      { id: "cancel", label: "Cancel", role: "cancel" },
    ],
  });
  if (answer === "replace") return true;
  if (answer === "reload") await reloadTab(rt);
  else rt.heldStamp = stamp;
  return false;
}

async function writeDocument(rt: TabRuntime, filePath: string): Promise<string | null> {
  if (rt.kind() === "csv" && rt.csvSheet && (rt.csvSerializationPending || !rt.csvContentMaterialized)) {
    // Stream directly from Rust CsvSheet arena via BufWriter off-thread (0 JS string, no 8 MiB cap!)
    await rt.csvSheet.saveToFileAsync(filePath, rt.format);
    return null;
  }
  if (rt.kind() !== "csv" && !rt.mdContentMaterialized && rt.mdDoc) {
    await rt.mdDoc.saveToFileAsync(filePath, rt.format);
    return null;
  }
  const text = rt.content();
  await TextNative.saveTextAsync(filePath, text, rt.format);
  return text;
}

async function writeTab(rt: TabRuntime, { quiet, background = false }: SaveOptions): Promise<boolean> {
  flushTabEditorOnly(rt.id);
  cancelAutosave(rt.id);
  const currentPath = rt.path();
  try {
    if (currentPath && !(await mayReplaceFile(rt, currentPath, background))) return false;
    const targetPath = currentPath ?? (await chooseNewFilePath(rt));
    if (!targetPath || !tabRuntimes.has(rt.id)) return false;
    if (!currentPath) {
      const target = await fileIdentity(targetPath);
      if (findTab((tab) => tab !== rt && tab.identity === target)) {
        throw new Error("That file is open in another tab. Save under another name.");
      }
    }

    _saveStatus.set("saving");
    const revision = rt.revision;
    const writtenText = await writeDocument(rt, targetPath);
    const diskStamp = await readDiskStamp(targetPath);
    const identity = currentPath ? rt.identity : await fileIdentity(targetPath);

    rt.diskStamp = diskStamp;
    rt.heldStamp = null;
    rt.identity = identity;
    batch(() => {
      rt.path.set(targetPath);
      rt.title.set(getFileName(targetPath));
      if (writtenText !== null) rt.savedContent.set(writtenText);
      if (rt.revision === revision) {
        // The table goes on in Rust; its text is made again when Source shows it.
        if (writtenText === null && rt.kind() === "csv") {
          rt.csvSerializationPending = false;
          rt.csvContentMaterialized = false;
        }
        rt.dirty.set(false);
      }
      rt.lastSavedAt.set(Date.now());
      _saveStatus.set("saved");
      if (!currentPath) recordRecentFile(targetPath, rt.kind());
    });
    if (rt.dirty()) scheduleAutosave(rt.id);

    if (!currentPath) {
      await refreshVault();
      if (_activeTabId() === rt.id) _selectedTreeId.set(treeIdOf(targetPath));
    }
    if (!quiet && !background) {
      showToast(`Saved ${getFileName(targetPath)}`, { tone: "success", timeout: 2200 });
    }
    return true;
  } catch (err) {
    _saveStatus.set("error");
    showToast(`Could not save “${rt.title()}”`, {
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

/** The vault's note of that name or path, with or without its extension. */
function findNote(target: string): string | null {
  const index = _vaultNoteIndex();
  const key = target.replace(/\\/g, "/").replace(/^(\.?\/)+/, "").toLowerCase();
  for (const ext of ["", ".md", ".mdx", ".csv"]) {
    const found = index.get(key + ext);
    if (found) return found;
  }
  return null;
}

/** Resolves an Obsidian `[[Wikilink]]` target inside the vault and opens it (creating if missing). */
export async function openWikilink(rawTarget: string): Promise<void> {
  const cleanTarget = rawTarget.split("|")[0].split("#")[0].trim();
  if (!cleanTarget) return;

  const found = findNote(cleanTarget);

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

/** Opens a note's ordinary link (`[text](../other.md)`): the file it leads to from the note, else a note of that name. */
export async function openNoteLink(docPath: string | null, href: string): Promise<void> {
  let target = href.split("#")[0];
  try {
    target = decodeURIComponent(target);
  } catch {
    // A bare `%` in a file name
  }
  if (!target) return;
  const filePath = /^file:/i.test(href)
    ? fileUriToPath(href.split("#")[0])
    : path.resolve(docPath ? path.dirname(docPath) : _vaultRoot() ?? ".", target);
  for (const candidate of [filePath, `${filePath}.md`]) {
    if (!isSupportedDocument(candidate) || !(await fs.exists(candidate))) continue;
    await openFileFromDisk(candidate);
    return;
  }
  if (await fs.exists(filePath)) {
    await revealFile(filePath);
    return;
  }
  const note = findNote(target);
  if (note) {
    await openFileFromDisk(note);
    return;
  }
  showToast("The linked file does not exist", { description: target, tone: "warning" });
}

export async function renameVaultFile(oldPath: string, newBaseName: string): Promise<boolean> {
  const typed = sanitizeFileName(newBaseName);
  if (!typed) return false;
  // A name without a document's extension keeps the one the file has.
  const name = classifyDocument(typed) ? typed : typed + path.extname(oldPath);
  const targetPath = path.join(path.dirname(oldPath), name);
  if (targetPath === oldPath) return true;

  const identity = await fileIdentity(oldPath);
  const rt = findTab((tab) => tab.identity === identity);
  try {
    // Only the letter case may differ: that is the same file, not one in the way.
    if ((await fs.exists(targetPath)) && (await fileIdentity(targetPath)) !== identity) {
      throw new Error(`This folder already has a file named “${name}”.`);
    }
    if (rt) {
      flushTabEditorOnly(rt.id);
      cancelAutosave(rt.id);
      if (rt.saving) await rt.saving;
    }
    await fs.rename(oldPath, targetPath);
  } catch (err) {
    if (rt?.dirty()) scheduleAutosave(rt.id);
    showToast("Could not rename file", {
      description: err instanceof Error ? err.message : String(err),
      tone: "danger",
    });
    return false;
  }

  const kind = classifyDocument(targetPath) ?? "markdown";
  const newIdentity = await fileIdentity(targetPath);
  batch(() => {
    if (rt && tabRuntimes.has(rt.id)) {
      rt.identity = newIdentity;
      rt.path.set(targetPath);
      rt.title.set(name);
      if ((kind === "csv") !== (rt.kind() === "csv")) changeKind(rt, kind);
      else rt.kind.set(kind);
      if (rt.dirty()) scheduleAutosave(rt.id);
    }
    if (_recentFiles().some((r) => samePath(r.path, oldPath))) {
      setRecentFiles(
        _recentFiles().map((r) => (samePath(r.path, oldPath) ? { ...r, path: targetPath, name, kind } : r)),
      );
    }
  });
  await refreshVault();
  if (rt && _activeTabId() === rt.id) _selectedTreeId.set(treeIdOf(targetPath));
  showToast(`Renamed to ${name}`, { tone: "success", timeout: 2200 });
  return true;
}

/** Shows a table as a note or a note as a table: the text stays, the views of the other kind go. */
function changeKind(rt: TabRuntime, kind: DocumentKind): void {
  materializeContent(rt);
  disposeCsvSheet(rt);
  disposeMarkdownDoc(rt);
  clearUndo(rt);
  rt.previousMode = null;
  rt.docStats.set(null);
  rt.kind.set(kind);
  rt.viewMode.set(defaultViewMode(kind));
  rt.csvVersion.update((v) => v + 1);
  rt.mdVersion.update((v) => v + 1);
  rt.externalRevision.update((r) => r + 1);
}

/** What the system calls the place deleted files go to. */
const TRASH_NAME = platform.os === "windows" ? "Recycle Bin" : "Trash";

export async function deleteVaultFile(targetPath: string): Promise<boolean> {
  const name = getFileName(targetPath);
  const confirmed = await confirmAction({
    title: `Delete “${name}”?`,
    description: `The file moves to the ${TRASH_NAME}, where you can restore it.`,
    confirmLabel: "Delete",
    destructive: true,
  });
  if (!confirmed) return false;

  try {
    const identity = await fileIdentity(targetPath);
    const rt = findTab((tab) => tab.identity === identity);
    if (rt) {
      // A save still to come would bring the file back.
      cancelAutosave(rt.id);
      if (rt.saving) await rt.saving;
    }
    await SystemNative.trashFile(targetPath);
    if (rt) await closeTab(rt.id, true);
    forgetRecentFile(targetPath);
    await refreshVault();
    showToast(`Moved ${name} to the ${TRASH_NAME}`, { tone: "info", timeout: 2200 });
    return true;
  } catch (err) {
    showToast("Could not delete file", {
      description: err instanceof Error ? err.message : String(err),
      tone: "danger",
    });
    return false;
  }
}

export async function revealFile(filePath: string): Promise<void> {
  try {
    await revealInExplorer(filePath);
  } catch (err) {
    showToast("Could not show the file", {
      description: err instanceof Error ? err.message : String(err),
      tone: "warning",
    });
  }
}

export async function copyFilePath(filePath: string): Promise<void> {
  try {
    await Clipboard.writeText(filePath);
    showToast("Copied path", { description: filePath, timeout: 1800 });
  } catch (err) {
    showToast("Could not copy the path", {
      description: err instanceof Error ? err.message : String(err),
      tone: "warning",
    });
  }
}

/** Opens the folder and the documents among dropped or pasted files. The images go to the note at hand first. */
export async function openDroppedFiles(
  uris: string[],
  takeImages: (imagePaths: string[]) => void | Promise<void>,
): Promise<void> {
  const images: string[] = [];
  const documents: string[] = [];
  const unsupported: string[] = [];
  let folder: string | null = null;
  for (const uri of uris) {
    const filePath = fileUriToPath(uri);
    if (await isFolder(filePath)) folder = filePath;
    else if (isImageFile(filePath)) images.push(filePath);
    else if (isSupportedDocument(filePath)) documents.push(filePath);
    else unsupported.push(getFileName(filePath));
  }
  if (images.length > 0) await takeImages(images);
  await openFilesFromDisk(documents);
  if (folder) await openVaultFolder(folder, { autoOpenFirst: true });
  if (unsupported.length > 0) {
    showToast("CommaHash can't open this file type", { description: unsupported.join(", "), tone: "warning" });
  }
}

/** Files dropped where no editor takes them: images need a note open for editing. */
export async function handleDroppedUris(uris: string[]): Promise<void> {
  await openDroppedFiles(uris, () => {
    showToast("Drop images into a note", {
      description: "Open the note in Live or Source, then drop the image where it belongs.",
      tone: "info",
    });
  });
}

/* ── Shell & Preference Setters ── */

export function toggleSidebar(): void {
  animateLayoutChange();
  _sidebarOpen.update((v) => !v);
}

function clampSidebarWidth(w: number): number {
  return Math.max(SIDEBAR_MIN_WIDTH, Math.min(SIDEBAR_MAX_WIDTH, Math.round(w)));
}

let sidebarWidthTimer: ReturnType<typeof setTimeout> | null = null;

export function setSidebarWidth(w: number): void {
  const width = clampSidebarWidth(w);
  if (width === _sidebarWidth()) return;
  _sidebarWidth.set(width);
  if (sidebarWidthTimer) clearTimeout(sidebarWidthTimer);
  sidebarWidthTimer = setTimeout(() => {
    void Storage.setItem(STORAGE_SIDEBAR_WIDTH_KEY, String(width)).catch(() => {});
  }, 400);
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
  for (const rt of tabRuntimes.values()) {
    if (enabled && rt.dirty()) scheduleAutosave(rt.id);
    if (!enabled) cancelAutosave(rt.id);
  }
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
export function setNewFileDialogOpen(open: boolean, folderPath?: string): void {
  const root = _vaultRoot();
  batch(() => {
    const inVault = open && folderPath && root && isInsideFolder(root, folderPath);
    _newFileFolder.set(inVault ? relativeMarkdownPath(root, folderPath) : "");
    _newFileDialogOpen.set(open);
  });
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
