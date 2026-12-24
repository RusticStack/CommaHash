import { CsvSheet, MarkdownDoc, SystemNative, TextNative, type NativeTextFormat } from "commahash-native";
import fs from "fs/promises";
import { batch, Clipboard, computed, effect, Picker, platform, setColorScheme, signal, Storage, untracked, type Signal } from "nsh";
import path from "path";
import {
  classifyDocument,
  decodeMarkdownPath,
  fileUriToPath,
  getFileName,
  isImageFile,
  isInsideFolder,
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
import { findMatches } from "./lib/find";
import { isOfficeKind, type OfficeDocument, type OfficeKind } from "./lib/office";
import { OpenSheet } from "./features/sheet/openSheet";
import { OpenWord } from "./features/word/openWord";
import { loadSettings, settings } from "./settings";
import { animateLayoutChange, chooseAction, confirmAction, showToast } from "./ui";

type MarkdownViewMode = "live" | "reading" | "source" | "a4";
type CsvViewMode = "table" | "source" | "a4";
/** Word and Excel files have one view each. */
type OfficeViewMode = "page" | "sheet";
export type DocumentViewMode = MarkdownViewMode | CsvViewMode | OfficeViewMode;
type ThemePreference = "system" | "light" | "dark";
export type A4MarginPreset = "narrow" | "standard" | "wide";

export const A4_MARGIN_MM: Record<A4MarginPreset, number> = {
  narrow: 15,
  standard: 25,
  wide: 32,
};

/** What the sidebar shows. */
type SidebarView = "files" | "search";
/** What the panel beside the document shows. */
export type SidePanel = "outline" | "links";

/** Folders the user opens together, under a name. */
interface SavedWorkspace {
  name: string;
  folders: string[];
}

interface RecentFileEntry {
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
  | { kind: "csv-add-col"; colIndex: number; header: string }
  | { kind: "csv-del-col"; colIndex: number; header: string; cells: string[] }
  | { kind: "csv-rename-col"; colIndex: number; prev: string; next: string };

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
  /** The text of the file; null while only Rust has it, so that no text passes for it. */
  savedContent: Signal<string | null>;
  dirty: Signal<boolean>;
  viewMode: Signal<DocumentViewMode>;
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
  /** False when a CSV tab was opened directly via CsvSheet.fromFileAsync (avoids 5-10MB QuickJS string). */
  csvContentMaterialized: boolean;
  /** Native Rust arena-backed Markdown document with cached stats, YAML, Reading chunks & A4 pages. */
  mdDoc: MarkdownDoc | null;
  mdVersion: Signal<number>;
  /** False when a large Markdown tab opened via MarkdownDoc.fromFileAsync in Reading View. */
  mdContentMaterialized: boolean;
  /** An open Word or Excel file: the tab has no text then. */
  office: OfficeDocument | null;
  /** What the user agreed to leave out of the file when it is saved. */
  acceptedLosses: string;
  /** Cached debounced Markdown stats for StatusBar (eliminates per-keystroke full-doc word scan). */
  docStats: Signal<DocumentStats | null>;
  statsTimer: ReturnType<typeof setTimeout> | null;
  /** Optional synchronous flush callback registered by the active debounced editor. */
  flushEditor: (() => void) | null;
  /** Whether a flush would end what the user is typing: autosave leaves the editor alone then. */
  isTyping: (() => boolean) | null;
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
const STORAGE_SESSION_KEY = "commahash.session";
const STORAGE_WORKSPACES_KEY = "commahash.workspaces";

export const SIDEBAR_MIN_WIDTH = 196;
export const SIDEBAR_MAX_WIDTH = 380;

/* ── Private Reactive Signals ── */

/** The open folders with what is in them, in the order the sidebar shows them. */
const _folders = signal<VaultScanResult[]>([]);
const _savedWorkspaces = signal<SavedWorkspace[]>([]);
const _expandedFolders = signal<string[]>([]);
const _selectedTreeId = signal<string | null>(null);
const _vaultFilter = signal("");
const _vaultLoading = signal(false);
const _vaultError = signal<string | null>(null);
const _workspaceReady = signal(false);

const tabRuntimes = new Map<string, TabRuntime>();
const _tabIds = signal<string[]>([]);
const _activeTabId = signal<string | null>(null);
/** The document beside the active one, while the window is split. */
const _besideTabId = signal<string | null>(null);
/** The active document is in the right pane. */
const _activeOnRight = signal(false);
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

const _commandPaletteOpen = signal(false);
const _commandPaletteMode = signal<"all" | "files">("all");
const _openFolderDialogOpen = signal(false);
const _newFileDialogOpen = signal(false);
/** The folder the new file goes in; null for the workspace's. */
const _newFileFolder = signal<string | null>(null);
const _renameTargetPath = signal<string | null>(null);
const _exportDialogOpen = signal(false);
const _exportDefaultFormat = signal<"pdf" | "docx">("pdf");
const _defaultAppsDialogOpen = signal(false);
const _settingsDialogOpen = signal(false);
const _sidebarView = signal<SidebarView>("files");
/** Counts how often the search was asked for: its field takes the focus each time. */
const _searchRequests = signal(0);
const _sidePanel = signal<SidePanel | null>(null);
const _fileDragOver = signal(false);

const _isSaving = signal(false);

let nextTabId = 0;
const autosaveTimers = new Map<string, ReturnType<typeof setTimeout>>();

/* ── Tab Runtime Helpers ── */

function createTabRuntime(init: {
  path: string | null;
  identity: string | null;
  title: string;
  kind: DocumentKind;
  content: string;
  savedContent: string | null;
  viewMode: DocumentViewMode;
  csvSheet?: CsvSheet | null;
  csvContentMaterialized?: boolean;
  mdDoc?: MarkdownDoc | null;
  mdContentMaterialized?: boolean;
  initialStats?: DocumentStats | null;
  office?: OfficeDocument | null;
  format?: NativeTextFormat | null;
  diskStamp?: DiskStamp | null;
}): TabRuntime {
  const rt: TabRuntime = {
    id: `tab-${++nextTabId}`,
    path: signal(init.path),
    identity: init.identity,
    title: signal(init.title),
    kind: signal(init.kind),
    content: signal(init.content),
    savedContent: signal(init.savedContent),
    dirty: signal(false),
    viewMode: signal(init.viewMode),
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
    office: init.office ?? null,
    acceptedLosses: "",
    docStats: signal<DocumentStats | null>(init.initialStats ?? null),
    statsTimer: null,
    flushEditor: null,
    isTyping: null,
    format: init.format ?? null,
    diskStamp: init.diskStamp ?? null,
    heldStamp: null,
    revision: 0,
    saving: null,
    closing: null,
    previousMode: null,
  };
  followOffice(rt);
  return rt;
}

/** Counts what the user does in a Word or Excel file as edits of its tab. */
function followOffice(rt: TabRuntime): void {
  rt.office?.onChange(() => {
    markTabDirty(rt.id);
    scheduleAutosave(rt.id);
  });
}

function openOffice(kind: OfficeKind, filePath: string): Promise<OfficeDocument> {
  return kind === "docx" ? OpenWord.open(filePath) : OpenSheet.open(filePath);
}

function blankOffice(kind: OfficeKind): Promise<OfficeDocument> {
  return kind === "docx" ? OpenWord.blank() : OpenSheet.blank();
}

function getRuntime(tabId: string | null | undefined): TabRuntime | null {
  if (!tabId) return null;
  return tabRuntimes.get(tabId) ?? null;
}

function undoCost(entry: UndoEntry): number {
  if (entry.kind === "text") return entry.patch.removed.length + entry.patch.inserted.length;
  if (entry.kind === "csv-cell") return entry.prev.length + entry.next.length;
  if (entry.kind === "group") return entry.entries.reduce((sum, inner) => sum + undoCost(inner), 0);
  if (entry.kind === "csv-del-col") return entry.cells.reduce((sum, cell) => sum + cell.length + 8, 64);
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
  if (rt.kind() === "csv" || rt.office) return;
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
  return _autosaveEnabled() && (rt.path() !== null || _folders().length > 0);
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
function flushTabContent(tabId: string): string {
  const rt = getRuntime(tabId);
  if (!rt) return "";
  rt.flushEditor?.();
  materializeContent(rt);
  return rt.content();
}

/**
 * Registers or clears a synchronous editor flush hook for the given tab. An editor whose flush ends what the user is
 * typing tells with `isTyping` when that is.
 */
export function registerTabFlush(
  tabId: string,
  fn: (() => void) | null,
  isTyping: (() => boolean) | null = null,
): void {
  const rt = getRuntime(tabId);
  if (!rt) return;
  rt.flushEditor = fn;
  rt.isTyping = isTyping;
}

/** Marks a tab dirty immediately (e.g. first keystroke in debounced live editor) without serializing. */
export function markTabDirty(tabId: string): void {
  const rt = getRuntime(tabId);
  if (!rt) return;
  rt.revision++;
  if (!rt.dirty()) rt.dirty.set(true);
}

/* ── Fine-Grained Read-Only Accessors (tracked narrowly where called) ── */

/** The open folders' paths. */
export const workspaceFolders = (): string[] => _folders().map((folder) => folder.rootPath);
export const savedWorkspaces = () => _savedWorkspaces();

function folderOf(filePath: string | null | undefined): VaultScanResult | null {
  if (!filePath) return null;
  return _folders().find((folder) => isInsideFolder(folder.rootPath, filePath)) ?? null;
}

/** The open folder a document belongs to: the one it is in, else the first. */
export const vaultRoot = (docPath?: string | null): string | null =>
  (folderOf(docPath) ?? _folders()[0])?.rootPath ?? null;

/** Several folders with one name are told apart by the folder they are in. */
function folderLabel(folder: VaultScanResult, all: VaultScanResult[]): string {
  const name = path.basename(folder.rootPath) || folder.rootPath;
  const twin = all.some((other) => other !== folder && path.basename(other.rootPath) === name);
  return twin ? `${name} (${path.basename(path.dirname(folder.rootPath))})` : name;
}

/** The sidebar's tree: one folder's content, or every folder as a node of its own. */
export const vaultNodes = computed<VaultNode[]>(() => {
  const folders = _folders();
  if (folders.length === 1) return folders[0].nodes;
  return folders.map((folder) => ({
    id: folder.rootPath,
    name: folderLabel(folder, folders),
    path: folder.rootPath,
    isDirectory: true,
    children: folder.nodes,
  }));
});

export const vaultAllFiles = computed<VaultScanResult["allFiles"]>(() => {
  const folders = _folders();
  if (folders.length === 1) return folders[0].allFiles;
  return folders.flatMap((folder) => {
    const label = folderLabel(folder, folders);
    return folder.allFiles.map((f) => ({ ...f, relativePath: `${label}/${f.relativePath}` }));
  });
});

/** Names to paths: those of the document's own folder come before the same names in the others. */
function mergedIndex(pick: (folder: VaultScanResult) => Map<string, string>): (docPath?: string | null) => Map<string, string> {
  let madeFor: VaultScanResult[] = [];
  let made = new Map<string, Map<string, string>>();
  return (docPath) => {
    const folders = _folders();
    if (folders.length === 0) return new Map();
    if (folders.length === 1) return pick(folders[0]);
    if (madeFor !== folders) {
      madeFor = folders;
      made = new Map();
    }
    const own = folderOf(docPath) ?? folders[0];
    let index = made.get(own.rootPath);
    if (!index) {
      index = new Map();
      for (const folder of [...folders.filter((f) => f !== own).reverse(), own]) {
        for (const [name, filePath] of pick(folder)) index.set(name, filePath);
      }
      made.set(own.rootPath, index);
    }
    return index;
  };
}

/** Every note by its name and path, as a link in the document at `docPath` finds it. */
const vaultNoteIndex = mergedIndex((folder) => folder.noteIndex);
/** Every image by its name and path, as an embed in the document at `docPath` finds it. */
export const vaultAssetIndex = mergedIndex((folder) => folder.assetIndex);
export const expandedFolders = () => _expandedFolders();
export const selectedTreeId = () => _selectedTreeId();
export const vaultFilter = () => _vaultFilter();
export const vaultLoading = () => _vaultLoading();
export const vaultError = () => _vaultError();
export const workspaceReady = () => _workspaceReady();

export const tabIds = () => _tabIds();
export const activeTabId = () => _activeTabId();
/** The document in a pane, null for a pane that does not show. */
export const paneTabId = (side: "left" | "right"): string | null =>
  (side === "right") === _activeOnRight() ? _activeTabId() : _besideTabId();
export const isSplit = () => _besideTabId() !== null;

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
/** The Word or Excel file of a tab; another one after `tabExternalRevision` moves. */
export const tabOffice = (id: string): OfficeDocument | null => {
  const rt = getRuntime(id);
  rt?.externalRevision();
  return rt?.office ?? null;
};
export const tabExternalRevision = (id: string): number => getRuntime(id)?.externalRevision() ?? 0;
export const tabUndoDepth = (id: string): number => getRuntime(id)?.undoDepth() ?? 0;
export const tabRedoDepth = (id: string): number => getRuntime(id)?.redoDepth() ?? 0;

const EMPTY_CSV_SHEET = new CsvSheet("", null);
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
    rt.csvSheet = new CsvSheet(rt.content(), rt.path());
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
  if (!rt || rt.kind() === "csv" || rt.office) return null;
  return tabMarkdownDoc(id).rawFrontmatterYaml();
};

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

export const recentFiles = () => _recentFiles();

export const sidebarOpen = () => _sidebarOpen();
export const sidebarWidth = () => _sidebarWidth();
export const themePreference = () => _themePreference();
export const autosaveEnabled = () => _autosaveEnabled();
export const isSaving = () => _isSaving();

export const a4MarginPreset = () => _a4MarginPreset();
export const a4ShowHeader = () => _a4ShowHeader();
export const a4ShowFooter = () => _a4ShowFooter();
export const a4IncludeFrontmatter = () => _a4IncludeFrontmatter();
export const a4Zoom = () => _a4Zoom();

export const commandPaletteOpen = () => _commandPaletteOpen();
export const commandPaletteMode = () => _commandPaletteMode();
export const openFolderDialogOpen = () => _openFolderDialogOpen();
export const newFileDialogOpen = () => _newFileDialogOpen();
export const newFileFolder = () => _newFileFolder();
export const renameTargetPath = () => _renameTargetPath();
export const exportDialogOpen = () => _exportDialogOpen();
export const exportDefaultFormat = () => _exportDefaultFormat();
export const defaultAppsDialogOpen = () => _defaultAppsDialogOpen();
export const settingsDialogOpen = () => _settingsDialogOpen();
export const sidebarView = () => _sidebarView();
export const searchRequests = () => _searchRequests();
export const sidePanel = () => _sidePanel();
/** Whether something covers the documents and has the keyboard. */
export const dialogOpen = () =>
  _commandPaletteOpen() ||
  _openFolderDialogOpen() ||
  _newFileDialogOpen() ||
  _renameTargetPath() !== null ||
  _exportDialogOpen() ||
  _defaultAppsDialogOpen() ||
  _settingsDialogOpen();
export const fileDragOver = () => _fileDragOver();

/* ── Persistence Helpers ── */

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
  void Storage.setItem(STORAGE_RECENT_KEY, JSON.stringify(next)).catch(() => {});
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
  office: OfficeDocument | null;
  /** Empty while the text stays in Rust: a table, or a large note in Reading View. */
  content: string;
  materialized: boolean;
  format: NativeTextFormat | null;
  diskStamp: DiskStamp | null;
}

/** Reads a document off the UI thread; the stamp is taken first, so a later change is never missed. */
async function readDocument(filePath: string, kind: DocumentKind): Promise<LoadedDocument> {
  const diskStamp = await readDiskStamp(filePath);
  if (isOfficeKind(kind)) {
    const office = await openOffice(kind, filePath);
    return { csvSheet: null, mdDoc: null, office, content: "", materialized: true, format: null, diskStamp };
  }
  if (kind === "csv") {
    const csvSheet = await CsvSheet.fromFileAsync(filePath);
    return { csvSheet, mdDoc: null, office: null, content: "", materialized: false, format: csvSheet.format(), diskStamp };
  }
  const mdDoc = await MarkdownDoc.fromFileAsync(filePath);
  const materialized = mdDoc.len <= LARGE_MARKDOWN_READING_THRESHOLD;
  return {
    csvSheet: null,
    mdDoc,
    office: null,
    content: materialized ? mdDoc.source() : "",
    materialized,
    format: mdDoc.format(),
    diskStamp,
  };
}

/** The views a document of that kind has. */
export function viewModesOf(kind: DocumentKind): DocumentViewMode[] {
  if (kind === "docx") return ["page"];
  if (kind === "xlsx") return ["sheet"];
  return kind === "csv" ? ["table", "source", "a4"] : ["live", "reading", "source", "a4"];
}

function defaultViewMode(kind: DocumentKind, large = false): DocumentViewMode {
  if (kind === "csv" || isOfficeKind(kind)) return viewModesOf(kind)[0];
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
    savedContent: loaded.materialized ? loaded.content : null,
    viewMode: defaultViewMode(kind, !loaded.materialized),
    csvSheet: loaded.csvSheet,
    csvContentMaterialized: kind !== "csv",
    mdDoc: loaded.mdDoc,
    mdContentMaterialized: loaded.materialized,
    office: loaded.office,
    initialStats: loaded.mdDoc?.stats() ?? null,
    format: loaded.format,
    diskStamp: loaded.diskStamp,
  });
}

/** Shows what the file says now, in place of what the tab has. */
async function reloadTab(rt: TabRuntime): Promise<void> {
  const filePath = rt.path();
  if (!filePath) return;
  flushTabEditorOnly(rt.id);
  const revision = rt.revision;
  const kind = rt.kind();
  let loaded: LoadedDocument;
  try {
    loaded = await readDocument(filePath, kind);
  } catch {
    return; // The file went away: the tab keeps the text there is.
  }
  // What was typed meanwhile is an edit of the text it was typed in.
  flushTabEditorOnly(rt.id);
  if (!tabRuntimes.has(rt.id) || rt.revision !== revision) {
    loaded.csvSheet?.dispose();
    loaded.mdDoc?.dispose();
    loaded.office?.dispose();
    return;
  }
  cancelAutosave(rt.id);
  const before = rt.office;
  batch(() => {
    disposeCsvSheet(rt);
    disposeMarkdownDoc(rt);
    rt.office = loaded.office;
    followOffice(rt);
    rt.csvSheet = loaded.csvSheet;
    rt.mdDoc = loaded.mdDoc;
    rt.format = loaded.format;
    rt.diskStamp = loaded.diskStamp;
    rt.heldStamp = null;
    rt.acceptedLosses = "";
    rt.csvSerializationPending = false;
    rt.csvContentMaterialized = kind !== "csv";
    rt.mdContentMaterialized = kind === "csv" || loaded.materialized;
    rt.content.set(loaded.content);
    rt.savedContent.set(loaded.materialized ? loaded.content : null);
    rt.dirty.set(false);
    clearUndo(rt);
    rt.revision++;
    rt.csvVersion.update((v) => v + 1);
    rt.mdVersion.update((v) => v + 1);
    const mode = rt.viewMode();
    if (mode === "source" || mode === "live") materializeContent(rt);
    rt.externalRevision.update((r) => r + 1);
  });
  // Its view is gone now.
  before?.dispose();
  scheduleStatsRefresh(rt, true);
}

/** Takes in what other programs did to the open files. A tab with edits of its own keeps them, and asks when it is saved. */
export async function syncTabsWithDisk(): Promise<void> {
  for (const rt of [...tabRuntimes.values()]) {
    const filePath = rt.path();
    if (!filePath || rt.dirty() || rt.saving) continue;
    const stamp = await readDiskStamp(filePath);
    if (!stamp || sameStamp(stamp, rt.diskStamp) || rt.saving) continue;
    // What is being typed is an edit too, of the text that shows now.
    flushTabEditorOnly(rt.id);
    if (!rt.dirty()) await reloadTab(rt);
  }
}

/* ── Initialization (parallel Storage reads for faster cold boot) ── */

interface StoredPreferences {
  theme: string | null;
  autosave: string | null;
  recent: string | null;
  vault: string | null;
  sidebarWidth: string | null;
  session: string | null;
  workspaces: string | null;
}

async function readPreferences(): Promise<StoredPreferences> {
  const read = (key: string) => Storage.getItem(key).catch(() => null);
  const [theme, autosave, recent, vault, storedWidth, session, workspaces] = await Promise.all([
    read(STORAGE_THEME_KEY),
    read(STORAGE_AUTOSAVE_KEY),
    read(STORAGE_RECENT_KEY),
    read(STORAGE_VAULT_KEY),
    read(STORAGE_SIDEBAR_WIDTH_KEY),
    read(STORAGE_SESSION_KEY),
    read(STORAGE_WORKSPACES_KEY),
  ]);
  return { theme, autosave, recent, vault, sidebarWidth: storedWidth, session, workspaces };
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
    _savedWorkspaces.set(readWorkspaces(stored.workspaces));
  });
}

/* ── The Last Session ── */

interface SessionTab {
  path: string;
  mode: DocumentViewMode;
}

/** The folders and documents of the last time. */
interface Session {
  folders: string[];
  tabs: SessionTab[];
  active: string | null;
  beside: string | null;
  activeOnRight: boolean;
}

/** Older versions stored one folder, under a key of its own. */
function readSession(stored: string | null, onlyFolder: string | null): Session {
  const fallback: Session = {
    folders: onlyFolder ? [onlyFolder] : [],
    tabs: [],
    active: null,
    beside: null,
    activeOnRight: false,
  };
  if (!stored) return fallback;
  try {
    const { folders, tabs, active, beside, activeOnRight } = JSON.parse(stored) as Partial<Session>;
    return {
      folders: Array.isArray(folders) ? folders.filter((f) => typeof f === "string") : fallback.folders,
      tabs: Array.isArray(tabs) ? tabs.filter((t) => typeof t?.path === "string") : [],
      active: typeof active === "string" ? active : null,
      beside: typeof beside === "string" ? beside : null,
      activeOnRight: activeOnRight === true,
    };
  } catch {
    return fallback;
  }
}

/** False until the last session is back, and in a window that a file was opened with: the stored one stays as it was. */
let keepsSession = false;
let sessionTimer: ReturnType<typeof setTimeout> | null = null;

async function storeSession(): Promise<void> {
  if (sessionTimer) clearTimeout(sessionTimer);
  sessionTimer = null;
  if (!keepsSession) return;
  const session: Session = {
    folders: workspaceFolders(),
    tabs: _tabIds().flatMap((id) => {
      const rt = getRuntime(id);
      const filePath = rt?.path();
      return rt && filePath ? [{ path: filePath, mode: rt.viewMode() }] : [];
    }),
    active: getRuntime(_activeTabId())?.path() ?? null,
    beside: getRuntime(_besideTabId())?.path() ?? null,
    activeOnRight: _activeOnRight(),
  };
  await Storage.setItem(STORAGE_SESSION_KEY, JSON.stringify(session)).catch(() => {});
}

function sessionChanged(): void {
  if (!keepsSession) return;
  if (sessionTimer) clearTimeout(sessionTimer);
  sessionTimer = setTimeout(() => void storeSession(), 400);
}

/** Opens the documents of the last time. Those that are gone stay away without a word. */
async function restoreTabs(session: Session): Promise<void> {
  const restored = new Map<string, TabRuntime>();
  for (const { path: filePath, mode } of session.tabs) {
    if (!(await fs.exists(filePath))) continue;
    const rt = await openDocument(filePath, { quiet: true });
    if (!rt) continue;
    if (viewModesOf(rt.kind()).includes(mode)) setTabViewMode(rt.id, mode);
    restored.set(filePath, rt);
  }
  // The user may have opened something meanwhile.
  if (_activeTabId() !== null) return;
  const last = (session.active && restored.get(session.active)) || [...restored.values()].pop();
  if (last) activateTab(last);
  const beside = session.beside ? restored.get(session.beside) : null;
  if (beside && beside !== last) {
    batch(() => {
      _besideTabId.set(beside.id);
      _activeOnRight.set(session.activeOnRight);
    });
  }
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
  preferencesReady = Promise.all([stored, loadSettings()]).then(([preferences]) => applyPreferences(preferences));
  await openFilesFromDisk(SystemNative.launchFileArgs());
  await preferencesReady;

  const { session, vault } = await stored;
  const last = readSession(session, vault);
  const folders: string[] = [];
  for (const folder of last.folders) if (await isFolder(folder)) folders.push(folder);

  const launched = getRuntime(_activeTabId())?.path();
  if (launched) {
    // A file opened from the file manager shows beside its neighbors; the user's workspace stays as it was.
    const known = folders.some((folder) => isInsideFolder(folder, launched));
    await openWorkspace(known ? folders : [path.dirname(launched)]);
    return;
  }

  const tabs = settings().reopenTabs ? last.tabs : [];
  await Promise.all([
    openWorkspace(folders.length > 0 ? folders : [await resolveInitialVaultPath()], { autoOpenFirst: tabs.length === 0 }),
    restoreTabs({ ...last, tabs }),
  ]);
  keepsSession = true;
  sessionChanged();
}

/* ── Workspace Folders ── */

let workspaceRequests = 0;

function messageOf(err: unknown): string {
  return err instanceof Error ? err.message : String(err);
}

async function scanFolder(folderPath: string): Promise<VaultScanResult> {
  const normalized = path.resolve(folderPath);
  if (!(await isFolder(normalized))) throw new Error(`“${normalized}” is not a folder.`);
  return scanVaultDirectory(normalized);
}

/** The first note to show in a workspace nobody opened anything in yet. */
function firstNote(folders: VaultScanResult[]): string | null {
  const files = folders.flatMap((folder) => folder.allFiles);
  const welcome =
    files.find((f) => f.name.toLowerCase() === "welcome.md") ?? files.find((f) => f.kind === "markdown") ?? files[0];
  return welcome?.path ?? null;
}

/** Shows folders in place of those that are open. */
async function openWorkspace(folderPaths: string[], options?: { autoOpenFirst?: boolean }): Promise<boolean> {
  const request = ++workspaceRequests;
  // Delay showing the scanning spinner by 120 ms so fast native Rust scans never flash a throwaway Spinner commit.
  const spinnerTimer = setTimeout(() => {
    if (request === workspaceRequests) _vaultLoading.set(true);
  }, 120);

  try {
    const scans = await Promise.all(folderPaths.map(scanFolder));
    // Not only at the end: the first note opens after this, and the spinner must not come up over the tree then.
    clearTimeout(spinnerTimer);
    if (request !== workspaceRequests) return false;

    batch(() => {
      _vaultError.set(null);
      _folders.set(scans);
      _expandedFolders.set(
        scans.length > 1
          ? scans.map((scan) => scan.rootPath)
          : scans.flatMap((scan) => scan.nodes.filter((n) => n.isDirectory).map((n) => n.id)),
      );
      _vaultLoading.set(false);
      _selectedTreeId.set(treeIdOf(getRuntime(_activeTabId())?.path() ?? null));
    });
    sessionChanged();

    if (options?.autoOpenFirst && _tabIds().length === 0 && opening.size === 0) {
      const first = firstNote(scans);
      if (first) await openFileFromDisk(first);
    }
    return true;
  } catch (err) {
    if (request !== workspaceRequests) return false;
    const description = messageOf(err);
    batch(() => {
      _vaultLoading.set(false);
      // The folders that are open stay open when another one cannot be.
      if (_folders().length === 0) _vaultError.set(description);
    });
    showToast("Could not open folder", { description, tone: "danger" });
    return false;
  } finally {
    clearTimeout(spinnerTimer);
    _workspaceReady.set(true);
  }
}

/** Opens a folder in place of those that are open. */
export async function openVaultFolder(folderPath: string, options?: { autoOpenFirst?: boolean }): Promise<void> {
  // From here on this window is the user's workspace, whatever file it was started with.
  keepsSession = true;
  await openWorkspace([folderPath], options);
}

/** Opens a folder beside those that are open. */
export async function addWorkspaceFolder(folderPath: string): Promise<void> {
  keepsSession = true;
  const open = _folders();
  if (open.length === 0) {
    await openWorkspace([folderPath], { autoOpenFirst: true });
    return;
  }
  try {
    const added = await scanFolder(folderPath);
    const holder = _folders().find(
      (folder) => samePath(folder.rootPath, added.rootPath) || isInsideFolder(folder.rootPath, added.rootPath),
    );
    if (holder) {
      showToast("That folder is already open", { description: holder.rootPath, tone: "info" });
      return;
    }
    batch(() => {
      // A folder that holds an open one takes its place.
      _folders.update((folders) => [...folders.filter((f) => !isInsideFolder(added.rootPath, f.rootPath)), added]);
      _expandedFolders.update((ids) => [...new Set([...ids, ..._folders().map((folder) => folder.rootPath)])]);
    });
    sessionChanged();
  } catch (err) {
    showToast("Could not add folder", { description: messageOf(err), tone: "danger" });
  }
}

/** Takes a folder out of the workspace. The folder on disk and the open documents stay. */
export function removeWorkspaceFolder(rootPath: string): void {
  _folders.update((folders) => folders.filter((folder) => folder.rootPath !== rootPath));
  sessionChanged();
}

export async function refreshVault(): Promise<void> {
  await Promise.all(
    _folders().map(async (folder) => {
      try {
        const scan = await scanVaultDirectory(folder.rootPath);
        // Most checks find nothing new: the tree is left alone then.
        if (scan.signature === folder.signature) return;
        _folders.update((folders) => folders.map((f) => (f.rootPath === folder.rootPath ? scan : f)));
      } catch {
        // The folder may come back: a drive that was unplugged.
      }
    }),
  );
}

/* ── Saved Workspaces ── */

function readWorkspaces(stored: string | null): SavedWorkspace[] {
  try {
    const saved = JSON.parse(stored ?? "[]") as SavedWorkspace[];
    return Array.isArray(saved) ? saved.filter((w) => typeof w?.name === "string" && Array.isArray(w.folders)) : [];
  } catch {
    return [];
  }
}

function setSavedWorkspaces(next: SavedWorkspace[]): void {
  _savedWorkspaces.set(next);
  void Storage.setItem(STORAGE_WORKSPACES_KEY, JSON.stringify(next)).catch(() => {});
}

/** Keeps the open folders under a name; an older workspace of that name gives way. */
export function saveWorkspaceAs(name: string): void {
  const title = name.trim();
  const folders = workspaceFolders();
  if (!title || folders.length === 0) return;
  setSavedWorkspaces([
    ..._savedWorkspaces().filter((w) => w.name.toLowerCase() !== title.toLowerCase()),
    { name: title, folders },
  ]);
  showToast(`Saved workspace “${title}”`, { tone: "success", timeout: 2200 });
}

export async function openSavedWorkspace(name: string): Promise<void> {
  const saved = _savedWorkspaces().find((w) => w.name === name);
  if (!saved) return;
  keepsSession = true;
  const present: string[] = [];
  for (const folder of saved.folders) if (await isFolder(folder)) present.push(folder);
  if (present.length === 0) {
    showToast(`The folders of “${name}” are gone`, { tone: "warning" });
    return;
  }
  await openWorkspace(present, { autoOpenFirst: true });
}

export function forgetWorkspace(name: string): void {
  setSavedWorkspaces(_savedWorkspaces().filter((w) => w.name !== name));
}

/** The tree's own spelling of a path, so its row shows as selected. */
function treeIdOf(filePath: string | null): string | null {
  if (filePath === null) return null;
  return vaultAllFiles().find((f) => samePath(f.path, filePath))?.path ?? filePath;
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
  sessionChanged();
}

function activateTab(rt: TabRuntime): void {
  const currentId = _activeTabId();
  if (currentId && currentId !== rt.id) flushTabEditorOnly(currentId);
  batch(() => {
    if (rt.id === _besideTabId()) {
      // It shows in the other pane already: that pane becomes the active one.
      _besideTabId.set(currentId);
      _activeOnRight.update((right) => !right);
    }
    _activeTabId.set(rt.id);
    _selectedTreeId.set(treeIdOf(rt.path()));
    _workspaceReady.set(true);
  });
  sessionChanged();
}

/* ── Going to a Place in a Document ── */

/** A place in a document its view is to show. */
export interface Reveal {
  tabId: string;
  /** The line in the source, from 1. */
  line: number;
  /** The text to show there. */
  text: string;
  /** How many times the source has that text before it. */
  before: number;
  /** Marks the text and opens the find bar with it; a heading or link is only scrolled to. */
  find: boolean;
}

const _reveal = signal<Reveal | null>(null);

/** Runs `show` with the place the tab is asked to go to, once its view is `showing`. */
export function onReveal(tabId: string, showing: () => boolean, show: (place: Reveal) => void): void {
  effect(() => {
    const place = _reveal();
    if (place?.tabId !== tabId || !showing()) return;
    untracked(() => {
      _reveal.set(null);
      show(place);
    });
  });
}

/** Shows a place of an open document. */
export function revealInTab(tabId: string, line: number, text: string, find = false): void {
  const rt = getRuntime(tabId);
  if (!rt) return;
  flushTabEditorOnly(tabId);
  // The pages show no place of the text: back to the view before them.
  if (rt.viewMode() === "a4") toggleTabViewMode(tabId, "a4");
  const source = rt.kind() === "csv" ? "" : (rt.office?.searchText() ?? tabMarkdownDoc(tabId).source());
  let before = 0;
  for (const passed of source.split("\n", line - 1)) before += findMatches(passed, text).length;
  _reveal.set({ tabId, line, text, before, find });
  selectTab(tabId);
}

/** Opens a document at a place in it. */
export async function openFileAt(filePath: string, line: number, text: string, find = false): Promise<void> {
  const tabId = await openFileFromDisk(filePath);
  if (tabId) revealInTab(tabId, line, text, find);
}

/** A heading as links write it: by its text, or in lower case with hyphens as web pages do. */
function headingKey(text: string): string {
  return text
    .toLowerCase()
    .replace(/[^\p{L}\p{N}\s_-]/gu, "")
    .trim()
    .replace(/[\s-]+/g, "-");
}

/** Goes to the heading a link names. A link to a block (`#^id`) leads to its note only. */
function revealHeading(tabId: string, name: string): void {
  const rt = getRuntime(tabId);
  if (!rt || rt.kind() === "csv" || rt.office || name.startsWith("^")) return;
  flushTabEditorOnly(tabId);
  const key = headingKey(name);
  const heading = tabMarkdownDoc(tabId).headings().find((h) => headingKey(h.text) === key);
  if (heading) revealInTab(tabId, heading.line, heading.text);
  else showToast("This note has no such heading", { description: name, tone: "warning" });
}

/** Opens what a link leads to. Without a file it is a place in the active document, which has none yet. */
async function openLinked(filePath: string | null | undefined, heading: string): Promise<void> {
  const tabId = filePath ? await openFileFromDisk(filePath) : _activeTabId();
  if (tabId && heading) revealHeading(tabId, heading);
}

/* ── Split View ── */

/** Opens a document to the right of the active one. */
export async function openFileBeside(filePath: string): Promise<void> {
  const rt = await openDocument(filePath);
  if (!rt) return;
  if (_activeTabId() === null) activateTab(rt);
  else openBeside(rt.id);
}

/** Shows a document to the right of the active one: the given one, else the tab after it. */
export function openBeside(tabId?: string): void {
  const active = getRuntime(_activeTabId());
  const ids = _tabIds();
  const next = ids[(ids.indexOf(active?.id ?? "") + 1) % ids.length];
  const other = getRuntime(tabId && tabId !== active?.id ? tabId : next);
  if (!active || !other || other === active) {
    showToast("Open a second document to see two side by side", { tone: "info" });
    return;
  }
  flushTabEditorOnly(active.id);
  animateLayoutChange();
  batch(() => {
    _besideTabId.set(active.id);
    _activeOnRight.set(true);
    _activeTabId.set(other.id);
    _selectedTreeId.set(treeIdOf(other.path()));
  });
  sessionChanged();
}

/** Goes back to one document: the active one. */
export function closeSplit(): void {
  if (_besideTabId() === null) return;
  flushTabEditorOnly(_besideTabId()!);
  animateLayoutChange();
  batch(() => {
    _besideTabId.set(null);
    _activeOnRight.set(false);
  });
  sessionChanged();
}

/** Makes a pane the active one, as a press in it does. */
export function focusPane(side: "left" | "right"): void {
  const id = paneTabId(side);
  if (id && id !== _activeTabId()) selectTab(id);
}

async function loadDocument(filePath: string, identity: string, quiet: boolean): Promise<TabRuntime | null> {
  try {
    const rt = await loadTabRuntimeFromDisk(filePath, identity);
    await preferencesReady;
    batch(() => {
      addTab(rt);
      if (!quiet) recordRecentFile(filePath, rt.kind());
    });
    if (rt.viewMode() === "reading" && !quiet) {
      showToast("Opened large note in fast Reading View", {
        description: "Switch to Live or Source anytime from the top bar.",
        tone: "info",
        timeout: 2600,
      });
    }
    return rt;
  } catch (err) {
    if (!(await fs.exists(filePath))) forgetRecentFile(filePath);
    if (quiet) return null;
    showToast(`Could not open “${getFileName(filePath)}”`, {
      description: err instanceof Error ? err.message : String(err),
      tone: "danger",
    });
    return null;
  }
}

/** The tab of a file: the one that is open, or a new one. A file is never open twice. */
async function openDocument(filePath: string, { quiet = false } = {}): Promise<TabRuntime | null> {
  const resolved = path.resolve(filePath);
  const shown = findTab((rt) => samePath(rt.path(), resolved));
  if (shown) return shown;

  const identity = await fileIdentity(resolved);
  const open = findTab((rt) => rt.identity === identity);
  if (open) return open;
  const pending = opening.get(identity);
  if (pending) return pending;

  const loading = loadDocument(resolved, identity, quiet);
  opening.set(identity, loading);
  try {
    return await loading;
  } finally {
    opening.delete(identity);
  }
}

/** Opens files, each in one tab, and shows the last, whose tab it gives. A later request to open something keeps the focus. */
export async function openFilesFromDisk(filePaths: string[]): Promise<string | null> {
  if (filePaths.length === 0) return null;
  const request = ++openRequests;
  let last: TabRuntime | null = null;
  for (const filePath of filePaths) {
    last = (await openDocument(filePath)) ?? last;
  }
  if (!last || !tabRuntimes.has(last.id)) return null;
  if (request === openRequests || _activeTabId() === null) activateTab(last);
  return last.id;
}

export async function openFileFromDisk(filePath: string): Promise<string | null> {
  return openFilesFromDisk([filePath]);
}

let pickingFiles = false;

/** Asks for files to open, starting in the folder of the document at hand. */
export async function pickAndOpenFiles(): Promise<void> {
  if (pickingFiles) return;
  pickingFiles = true;
  try {
    const active = getRuntime(_activeTabId())?.path();
    const start = active ? path.dirname(active) : vaultRoot() ?? safeHomeDir();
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
      { name: "Documents & Tables", extensions: ["md", "mdx", "markdown", "mdown", "mkd", "mkdn", "csv", "tsv", "txt"] },
      { name: "Markdown", extensions: ["md", "mdx", "markdown", "mdown", "mkd", "mkdn"] },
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
function openNewTab(title: string, kind: DocumentKind, content: string, office: OfficeDocument | null = null): string {
  const rt = createTabRuntime({
    path: null,
    identity: null,
    title,
    kind,
    content,
    savedContent: content,
    viewMode: defaultViewMode(kind),
    office,
  });
  openRequests++;
  batch(() => {
    addTab(rt);
    activateTab(rt);
  });
  return rt.id;
}

const EXTENSION_OF_KIND: Record<DocumentKind, string> = {
  markdown: ".md",
  mdx: ".mdx",
  csv: ".csv",
  docx: ".docx",
  xlsx: ".xlsx",
};

/** A new document without a file. */
async function openUntitled(title: string, kind: DocumentKind, heading: string): Promise<string> {
  if (isOfficeKind(kind)) return openNewTab(title, kind, "", await blankOffice(kind));
  return openNewTab(title, kind, newDocumentContent(title, kind, heading));
}

/** Opens a workbook with what a CSV tab has, for formulas, formats and charts. The CSV file stays as it is. */
export async function openCsvAsWorkbook(tabId: string): Promise<void> {
  const rt = getRuntime(tabId);
  if (rt?.kind() !== "csv") return;
  try {
    flushTabEditorOnly(tabId);
    const sheet = tabCsvSheet(tabId);
    const rows = [sheet.headers(), ...sheet.rawRowsRange(0, sheet.rowCount)];
    const { name } = path.parse(rt.title());
    openNewTab(`${name}.xlsx`, "xlsx", "", await OpenSheet.fromRows(rows, name));
  } catch (err) {
    showToast("Could not make a workbook of this table", {
      description: err instanceof Error ? err.message : String(err),
      tone: "danger",
    });
  }
}

/** A new document as a file. */
async function writeNewFile(filePath: string, kind: DocumentKind): Promise<void> {
  if (!isOfficeKind(kind)) {
    await fs.writeFile(filePath, newDocumentContent(filePath, kind, path.parse(filePath).name));
    return;
  }
  const blank = await blankOffice(kind);
  try {
    await blank.save(filePath);
  } finally {
    blank.dispose();
  }
}

function newDocumentContent(fileName: string, kind: DocumentKind, title: string): string {
  if (kind === "csv") {
    const table = "Name,Category,Value,Status\nItem A,Core,120,Active\nItem B,Growth,85,Planned\n";
    return path.extname(fileName).toLowerCase() === ".tsv" ? table.replaceAll(",", "\t") : table;
  }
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

/**
 * Creates a file in `folder` (folders in its name included), else in the folder of the workspace the active document
 * belongs to. Without a name or a workspace it is an untitled tab.
 */
export async function createNewDocument(
  fileName?: string,
  kindOverride?: DocumentKind,
  folder?: string | null,
): Promise<string | null> {
  const root = folder ?? vaultRoot(getRuntime(_activeTabId())?.path());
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
      return openUntitled(typedKind ? typedName : typedName + extension, kind, typedName);
    }
    let n = 1;
    let title = "";
    do {
      title = `Untitled-${n++}${extension}`;
    } while (findTab((rt) => rt.title() === title) || (root && (await fs.exists(path.join(root, title)))));
    return openUntitled(title, kind, "Untitled Note");
  }

  const finalName = typedKind ? typedName : typedName + extension;
  const targetPath = path.join(root, ...parts, finalName);
  try {
    if (await fs.exists(targetPath)) {
      showToast(`“${finalName}” already exists`, { description: "Opened the existing document.", timeout: 2400 });
      return await openFileFromDisk(targetPath);
    }
    await fs.mkdir(path.dirname(targetPath), { recursive: true });
    await writeNewFile(targetPath, kind);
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

/** Saves a tab until the file has every edit, those made during a save too. False when it cannot be saved. */
async function saveAllEdits(rt: TabRuntime): Promise<boolean> {
  do {
    if (!(await saveTab(rt.id, { quiet: true }))) return false;
    flushTabEditorOnly(rt.id);
  } while (rt.dirty() && tabRuntimes.has(rt.id));
  return true;
}

/** Whether the tab can go: its edits are saved, or the user gave them up. */
async function settleEdits(rt: TabRuntime): Promise<boolean> {
  if (rt.saving) await rt.saving;
  flushTabEditorOnly(rt.id);
  if (!rt.dirty()) return true;
  if (savesItself(rt) && (await saveAllEdits(rt))) return true;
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
  if (answer === "save") return saveAllEdits(rt);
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
    const besideId = _besideTabId();
    if (_activeTabId() === rt.id) {
      // Closing one of two panes leaves the other.
      const neighbor = getRuntime(besideId ?? next[Math.min(index, next.length - 1)]);
      _activeTabId.set(neighbor?.id ?? null);
      _selectedTreeId.set(treeIdOf(neighbor?.path() ?? null));
    }
    if (besideId !== null && (besideId === rt.id || besideId === _activeTabId())) {
      _besideTabId.set(null);
      _activeOnRight.set(false);
    }
    _tabIds.set(next);
  });
  sessionChanged();
  disposeCsvSheet(rt);
  disposeMarkdownDoc(rt);
  rt.office?.dispose();
  rt.office = null;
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
    await storeSession();
    return true;
  })().finally(() => {
    leaving = null;
  });
  return leaving;
}

export function setTabViewMode(tabId: string, mode: DocumentViewMode): void {
  const rt = getRuntime(tabId);
  if (!rt) return;
  if (rt.viewMode() === mode || !viewModesOf(rt.kind()).includes(mode)) return;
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
  sessionChanged();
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

/**
 * Updates a tab's text content and schedules debounced autosave. A table's change joins the edits its table view takes
 * back; a note's editors keep a history of their own.
 */
export function updateTabContent(tabId: string, nextContent: string, options?: { external?: boolean }): void {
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
    if (rt.kind() === "csv") {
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

export function insertCsvTabColumn(tabId: string, at: number, title: string): void {
  const rt = getRuntime(tabId);
  if (!rt) return;
  const colIndex = tabCsvSheet(tabId).insertColumn(at, title);
  commitCsvEdit(rt, [{ kind: "csv-add-col", colIndex, header: title }]);
}

/** Deletes a column. False for a table's only one, which stays. */
export function deleteCsvTabColumn(tabId: string, colIndex: number): boolean {
  const rt = getRuntime(tabId);
  if (!rt) return false;
  const sheet = tabCsvSheet(tabId);
  const header = sheet.headerCell(colIndex);
  const cells = sheet.deleteColumn(colIndex);
  if (!cells) return false;
  commitCsvEdit(rt, [{ kind: "csv-del-col", colIndex, header, cells }]);
  return true;
}

export function renameCsvTabColumn(tabId: string, colIndex: number, title: string): void {
  const rt = getRuntime(tabId);
  const prev = rt && tabCsvSheet(tabId).renameColumn(colIndex, title);
  if (rt && typeof prev === "string") commitCsvEdit(rt, [{ kind: "csv-rename-col", colIndex, prev, next: title }]);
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
    disposeCsvSheet(rt);
    rt.csvVersion.update((v) => v + 1);
    return true;
  }
  const sheet = tabCsvSheet(rt.id);
  if (entry.kind === "csv-cell") {
    sheet.updateCell(entry.row, entry.col, undoing ? entry.prev : entry.next);
  } else if (entry.kind === "csv-rename-col") {
    sheet.renameColumn(entry.colIndex, undoing ? entry.prev : entry.next);
  } else if (entry.kind === "csv-add-col" || entry.kind === "csv-del-col") {
    if ((entry.kind === "csv-add-col") === undoing) sheet.deleteColumn(entry.colIndex);
    else sheet.insertColumn(entry.colIndex, entry.header, entry.kind === "csv-del-col" ? entry.cells : null);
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
  const root = vaultRoot();
  if (root) return freeFilePath(root, name);
  const picked = await pickNativeSaveFile(name, path.extname(name).slice(1), safeHomeDir());
  return picked === undefined ? freeFilePath(safeHomeDir(), name) : picked;
}

/** Asks before a save would undo what another program wrote to the file meanwhile. */
async function mayReplaceFile(rt: TabRuntime, filePath: string, background: boolean): Promise<boolean> {
  const stamp = await readDiskStamp(filePath);
  if (!stamp || !rt.diskStamp || sameStamp(stamp, rt.diskStamp)) return true;
  if (background && sameStamp(stamp, rt.heldStamp)) return false;
  if (rt.kind() !== "csv" && !rt.office && rt.mdContentMaterialized) {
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

/** Asks before a save would leave out something the file has. Autosave does not ask: it leaves the file alone. */
async function mayLeaveOut(rt: TabRuntime, filePath: string, background: boolean): Promise<boolean> {
  const losses = rt.office?.losses(filePath) ?? [];
  const key = losses.join("\n");
  if (losses.length === 0 || key === rt.acceptedLosses) return true;
  if (background) return false;
  const answer = await chooseAction({
    title: `Some of “${rt.title()}” would be lost`,
    description: `${losses.join(" ")} The file keeps them if you don't save.`,
    actions: [
      { id: "save", label: "Save without them", role: "destructive" },
      { id: "cancel", label: "Cancel", role: "cancel" },
    ],
  });
  if (answer !== "save") return false;
  rt.acceptedLosses = key;
  return true;
}

async function writeDocument(rt: TabRuntime, filePath: string): Promise<string | null> {
  if (rt.office) {
    await rt.office.save(filePath);
    return null;
  }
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
  if (!background || !rt.isTyping?.()) flushTabEditorOnly(rt.id);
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
    if (!(await mayLeaveOut(rt, targetPath, background))) return false;

    _isSaving.set(true);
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
      rt.savedContent.set(writtenText);
      if (rt.revision === revision) {
        // The table goes on in Rust; its text is made again when Source shows it.
        if (writtenText === null && rt.kind() === "csv") {
          rt.csvSerializationPending = false;
          rt.csvContentMaterialized = false;
        }
        rt.dirty.set(false);
      }
      _isSaving.set(false);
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
    _isSaving.set(false);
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

/** The workspace's note of that name or path, with or without its extension, as the document at `docPath` links to it. */
export function findNote(target: string, docPath?: string | null): string | null {
  const index = vaultNoteIndex(docPath);
  const key = target.replace(/\\/g, "/").replace(/^(\.?\/)+/, "").toLowerCase();
  for (const ext of ["", ".md", ".mdx", ".csv"]) {
    const found = index.get(key + ext);
    if (found) return found;
  }
  return null;
}

/** Files a note links to that are no documents here: a link to one never makes a note. */
const ATTACHMENT =
  /\.(avif|bmp|gif|jpe?g|png|svg|webp|pdf|canvas|base|flac|m4a|mp3|ogg|opus|wav|3gp|avi|mkv|mov|mp4|ogv|webm|7z|rar|zip|doc|xls|pptx?|odt|ods|odp|rtf|epub)$/i;

/** Resolves an Obsidian `[[Wikilink]]` target inside the vault and opens it (creating if missing). */
export async function openWikilink(rawTarget: string, docPath?: string | null): Promise<void> {
  // `Note#Part#Section` leads to the last of them.
  const [target, ...headings] = rawTarget.split("|")[0].split("#");
  const cleanTarget = target.trim();
  const heading = headings.pop()?.trim() ?? "";

  const from = docPath ?? getRuntime(_activeTabId())?.path();
  const found = cleanTarget ? findNote(cleanTarget, from) : from;
  if (found || !cleanTarget) {
    await openLinked(found, heading);
    return;
  }

  const root = vaultRoot(from);
  if (ATTACHMENT.test(cleanTarget)) {
    const places = [from ? path.dirname(from) : null, root].map((folder) => folder && path.resolve(folder, cleanTarget));
    for (const place of [vaultAssetIndex(from).get(cleanTarget.toLowerCase()), ...places]) {
      if (!place || !(await fs.exists(place))) continue;
      await revealFile(place);
      return;
    }
    showToast("The linked file does not exist", { description: cleanTarget, tone: "warning" });
    return;
  }
  if (!root) {
    showToast(`Unresolved link “${cleanTarget}”`, {
      description: "Open a vault folder to resolve or create linked notes.",
      tone: "warning",
    });
    return;
  }

  const created = await createNewDocument(cleanTarget, "markdown", root);
  if (created) {
    showToast(`Created linked note “${tabTitle(created)}”`, { tone: "info", timeout: 2400 });
  }
}

/** Opens a note's ordinary link (`[text](../other.md)`): the file it leads to from the note, else a note of that name. */
export async function openNoteLink(docPath: string | null, href: string): Promise<void> {
  const [address, fragment = ""] = href.split("#");
  const target = decodeMarkdownPath(address);
  const heading = decodeMarkdownPath(fragment);
  if (!target) {
    await openLinked(docPath, heading);
    return;
  }
  const filePath = /^file:/i.test(href)
    ? fileUriToPath(address)
    : path.resolve(docPath ? path.dirname(docPath) : vaultRoot() ?? ".", target);
  for (const candidate of [filePath, `${filePath}.md`]) {
    if (!isSupportedDocument(candidate) || !(await fs.exists(candidate))) continue;
    await openLinked(candidate, heading);
    return;
  }
  if (await fs.exists(filePath)) {
    await revealFile(filePath);
    return;
  }
  const note = findNote(target, docPath);
  if (note) {
    await openLinked(note, heading);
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
    const [before, after] = [oldPath, targetPath].map((file) => path.extname(file).toLowerCase());
    const isOffice = [oldPath, targetPath].some((file) => isOfficeKind(classifyDocument(file) ?? "markdown"));
    if (isOffice && before !== after) {
      throw new Error(`A new name does not change what kind of file this is. Keep “${before}” at its end.`);
    }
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

  const identity = await fileIdentity(targetPath);
  const rt = findTab((tab) => tab.identity === identity);
  try {
    if (rt) {
      // A save still to come would bring the file back.
      cancelAutosave(rt.id);
      if (rt.saving) await rt.saving;
    }
    const canRestore = await SystemNative.trashFile(targetPath);
    if (!canRestore) {
      const forGood = await confirmAction({
        title: `Delete “${name}” for good?`,
        description: `This drive has no ${TRASH_NAME}, so you cannot restore the file.`,
        confirmLabel: "Delete",
        destructive: true,
      });
      if (!forGood) {
        if (rt?.dirty()) scheduleAutosave(rt.id);
        return false;
      }
      await fs.unlink(targetPath);
    }
    if (rt) await closeTab(rt.id, true);
    forgetRecentFile(targetPath);
    await refreshVault();
    showToast(canRestore ? `Moved ${name} to the ${TRASH_NAME}` : `Deleted ${name}`, { tone: "info", timeout: 2200 });
    return true;
  } catch (err) {
    if (rt?.dirty()) scheduleAutosave(rt.id);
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
  const folders: string[] = [];
  for (const uri of uris) {
    const filePath = fileUriToPath(uri);
    if (await isFolder(filePath)) folders.push(filePath);
    else if (isImageFile(filePath)) images.push(filePath);
    else if (isSupportedDocument(filePath)) documents.push(filePath);
    else unsupported.push(getFileName(filePath));
  }
  if (images.length > 0) await takeImages(images);
  await openFilesFromDisk(documents);
  for (const folder of folders) await addWorkspaceFolder(folder);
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
  batch(() => {
    _newFileFolder.set((open && folderPath) || null);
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
    _exportDefaultFormat.set(id && isOfficeKind(getRuntime(id)!.kind()) ? "pdf" : format);
    _exportDialogOpen.set(true);
  });
}
export function closeExportDialog(): void {
  _exportDialogOpen.set(false);
}
export function setDefaultAppsDialogOpen(open: boolean): void {
  _defaultAppsDialogOpen.set(open);
}
export function setSettingsDialogOpen(open: boolean): void {
  _settingsDialogOpen.set(open);
}
/** Shows files or the search in the sidebar, which opens for it. */
export function setSidebarView(view: SidebarView): void {
  batch(() => {
    _sidebarView.set(view);
    _sidebarOpen.set(true);
    if (view === "search") _searchRequests.update((n) => n + 1);
  });
}
/** Opens a panel beside the document; the one that shows closes. */
export function toggleSidePanel(panel: SidePanel): void {
  animateLayoutChange();
  _sidePanel.update((shown) => (shown === panel ? null : panel));
}
export function setFileDragOver(over: boolean): void {
  _fileDragOver.set(over);
}
