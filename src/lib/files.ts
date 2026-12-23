import path from "path";

export type DocumentKind = "markdown" | "mdx" | "csv" | "docx" | "xlsx";

const MARKDOWN_EXTS = new Set([".md", ".markdown", ".mdown", ".mkd", ".mkdn", ".txt"]);
const MDX_EXTS = new Set([".mdx"]);
const CSV_EXTS = new Set([".csv", ".tsv"]);
const DOCX_EXTS = new Set([".docx", ".docm"]);
const XLSX_EXTS = new Set([".xlsx", ".xlsm"]);
const IMAGE_EXTS = new Set([".png", ".jpg", ".jpeg", ".gif", ".webp", ".svg", ".bmp"]);

export function getExtension(filePath: string): string {
  return path.extname(filePath).toLowerCase();
}

export function classifyDocument(filePath: string): DocumentKind | null {
  const ext = getExtension(filePath);
  if (MDX_EXTS.has(ext)) return "mdx";
  if (MARKDOWN_EXTS.has(ext)) return "markdown";
  if (CSV_EXTS.has(ext)) return "csv";
  if (DOCX_EXTS.has(ext)) return "docx";
  if (XLSX_EXTS.has(ext)) return "xlsx";
  return null;
}

export function isSupportedDocument(filePath: string): boolean {
  return classifyDocument(filePath) !== null;
}

export function isImageFile(filePath: string): boolean {
  return IMAGE_EXTS.has(getExtension(filePath));
}

export function imageMimeFromExt(extOrPath: string): string {
  const ext = extOrPath.startsWith(".") ? extOrPath.toLowerCase() : getExtension(extOrPath);
  switch (ext) {
    case ".jpg":
    case ".jpeg":
      return "image/jpeg";
    case ".gif":
      return "image/gif";
    case ".webp":
      return "image/webp";
    case ".svg":
      return "image/svg+xml";
    case ".bmp":
      return "image/bmp";
    default:
      return "image/png";
  }
}

export function extFromImageMime(mime: string): string {
  const lower = mime.toLowerCase();
  if (lower.includes("jpeg") || lower.includes("jpg")) return ".jpg";
  if (lower.includes("gif")) return ".gif";
  if (lower.includes("webp")) return ".webp";
  if (lower.includes("svg")) return ".svg";
  return ".png";
}

export function getFileName(filePath: string): string {
  return path.basename(filePath);
}

export function getBaseNameWithoutExt(filePath: string): string {
  const base = path.basename(filePath);
  const ext = path.extname(base);
  return ext ? base.slice(0, -ext.length) : base;
}

/** Whether `filePath` lies in `folder` or a folder under it. */
export function isInsideFolder(folder: string, filePath: string): boolean {
  const key = (p: string) => path.normalize(p).replace(/\\/g, "/").replace(/\/+$/, "").toLowerCase();
  return key(filePath).startsWith(`${key(folder)}/`);
}

/** Converts a local filesystem path to a proper `file:///` URI for NSH `<Image>`. */
export function pathToFileUri(filePath: string): string {
  if (/^(https?:|data:|blob:|file:|asset:)/i.test(filePath)) return filePath;
  const normalized = filePath.replace(/\\/g, "/");
  const encoded = normalized
    .split("/")
    .map((seg, idx) => (idx === 0 && /^[A-Za-z]:$/.test(seg) ? seg : encodeURIComponent(seg)))
    .join("/");
  // A network share (`\\server\share`) names its server as the host.
  if (encoded.startsWith("//")) return `file:${encoded}`;
  return normalized.startsWith("/") ? `file://${encoded}` : `file:///${encoded}`;
}

/** Converts a `file:///` URI back into a local filesystem path (Windows-safe). */
export function fileUriToPath(uri: string): string {
  if (!uri.startsWith("file:")) return uri;
  let stripped = uri.replace(/^file:\/\/(localhost(?=\/))?/i, "");
  if (/^\/[A-Za-z]:/.test(stripped)) {
    stripped = stripped.slice(1);
  } else if (path.sep === "\\" && /^[^/]/.test(stripped) && !/^[A-Za-z]:/.test(stripped)) {
    stripped = `//${stripped}`;
  }
  try {
    stripped = decodeURIComponent(stripped);
  } catch {
    // Keep as-is if already decoded
  }
  return stripped.replace(/\//g, path.sep);
}

/** Sanitizes a filename without breaking Unicode characters. Windows takes no dots or spaces at the end. */
export function sanitizeFileName(name: string): string {
  return name.replace(/[<>:"/\\|?*\x00-\x1f]/g, "-").trim().replace(/[. ]+$/, "");
}

/** Computes a clean relative path between two paths using forward slashes for Markdown portability. */
export function relativeMarkdownPath(fromDir: string, targetPath: string): string {
  const a = path.normalize(fromDir).replace(/\\/g, "/").replace(/\/+$/, "").split("/");
  const b = path.normalize(targetPath).replace(/\\/g, "/").split("/");
  let common = 0;
  while (common < a.length && common < b.length && a[common].toLowerCase() === b[common].toLowerCase()) {
    common++;
  }
  if (common === 0) return b.join("/");
  const up = a.slice(common).map(() => "..");
  const down = b.slice(common);
  const combined = [...up, ...down].join("/");
  return combined || path.basename(targetPath);
}

/** Escapes what would end a Markdown link's destination: spaces and parentheses. */
export function encodeMarkdownPath(relativePath: string): string {
  return relativePath.replace(/[%\s()<>]/g, (c) => `%${c.charCodeAt(0).toString(16).toUpperCase().padStart(2, "0")}`);
}

function decodeMarkdownPath(source: string): string {
  try {
    return decodeURIComponent(source);
  } catch {
    return source; // A bare `%` in a file name
  }
}

/** Resolves an image source (relative to docPath or vaultRoot) to an Image-loadable URI. */
export function resolveImageSource(
  src: string,
  docPath: string | null,
  vaultRoot: string | null,
  vaultAssetMap?: Map<string, string>,
): string {
  const trimmed = src.trim();
  if (!trimmed) return "";
  if (/^(https?:|data:|blob:|file:|asset:)/i.test(trimmed)) return trimmed;

  const target = decodeMarkdownPath(trimmed);
  if (/^([A-Za-z]:|\\\\)/.test(target)) return pathToFileUri(target);

  const besideDoc = docPath ? path.resolve(path.dirname(docPath), target) : null;
  if (vaultAssetMap) {
    // The path the note gives comes first; the bare name (Obsidian's ![[image.png]]) finds it anywhere in the vault.
    const inVault = besideDoc && vaultRoot ? relativeMarkdownPath(vaultRoot, besideDoc) : target;
    const key = (p: string) => p.replace(/\\/g, "/").replace(/^(\.?\/)+/, "").toLowerCase();
    const found =
      vaultAssetMap.get(key(inVault)) ?? vaultAssetMap.get(key(target)) ?? vaultAssetMap.get(key(path.basename(target)));
    if (found) return pathToFileUri(found);
  }

  if (path.isAbsolute(target)) return pathToFileUri(target);
  if (besideDoc) return pathToFileUri(besideDoc);
  if (vaultRoot) return pathToFileUri(path.resolve(vaultRoot, target));
  return trimmed;
}

/** Human-readable format label for badges and status bars. */
export function documentKindLabel(kind: DocumentKind): string {
  switch (kind) {
    case "mdx":
      return "MDX";
    case "csv":
      return "CSV";
    case "docx":
      return "Word";
    case "xlsx":
      return "Excel";
    default:
      return "Markdown";
  }
}
