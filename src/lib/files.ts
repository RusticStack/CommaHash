import path from "path";

export type DocumentKind = "markdown" | "mdx" | "csv";

const MARKDOWN_EXTS = new Set([".md", ".markdown", ".mdown", ".mkd", ".mkdn", ".txt"]);
const MDX_EXTS = new Set([".mdx"]);
const CSV_EXTS = new Set([".csv", ".tsv"]);
const IMAGE_EXTS = new Set([".png", ".jpg", ".jpeg", ".gif", ".webp", ".svg", ".bmp"]);

export function getExtension(filePath: string): string {
  return path.extname(filePath).toLowerCase();
}

export function classifyDocument(filePath: string): DocumentKind | null {
  const ext = getExtension(filePath);
  if (MDX_EXTS.has(ext)) return "mdx";
  if (MARKDOWN_EXTS.has(ext)) return "markdown";
  if (CSV_EXTS.has(ext)) return "csv";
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

/** Converts a local filesystem path to a proper `file:///` URI for NSH `<Image>`. */
export function pathToFileUri(filePath: string): string {
  if (/^(https?:|data:|blob:|file:|asset:)/i.test(filePath)) return filePath;
  const normalized = filePath.replace(/\\/g, "/");
  const encoded = normalized
    .split("/")
    .map((seg, idx) => (idx === 0 && /^[A-Za-z]:$/.test(seg) ? seg : encodeURIComponent(seg)))
    .join("/");
  return normalized.startsWith("/") ? `file://${encoded}` : `file:///${encoded}`;
}

/** Converts a `file:///` URI back into a local filesystem path (Windows-safe). */
export function fileUriToPath(uri: string): string {
  if (!uri.startsWith("file:")) return uri;
  let stripped = uri.replace(/^file:\/\//i, "");
  if (/^\/[A-Za-z]:/.test(stripped)) {
    stripped = stripped.slice(1);
  }
  try {
    stripped = decodeURIComponent(stripped);
  } catch {
    // Keep as-is if already decoded
  }
  return stripped.replace(/\//g, path.sep);
}

/** Sanitizes a filename without breaking Unicode characters. */
export function sanitizeFileName(name: string): string {
  return name.replace(/[<>:"/\\|?*\x00-\x1f]/g, "-").trim();
}

/** Computes a clean relative path between two paths using forward slashes for Markdown portability. */
export function relativeMarkdownPath(fromDir: string, targetPath: string): string {
  const a = path.normalize(fromDir).replace(/\\/g, "/").replace(/\/+$/, "").split("/");
  const b = path.normalize(targetPath).replace(/\\/g, "/").split("/");
  let common = 0;
  while (common < a.length && common < b.length && a[common].toLowerCase() === b[common].toLowerCase()) {
    common++;
  }
  const up = a.slice(common).map(() => "..");
  const down = b.slice(common);
  const combined = [...up, ...down].join("/");
  return combined || path.basename(targetPath);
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

  // Check vault asset index first (supports Obsidian ![[image.png]] shorthand).
  if (vaultAssetMap) {
    const byName = vaultAssetMap.get(trimmed.toLowerCase()) ?? vaultAssetMap.get(path.basename(trimmed).toLowerCase());
    if (byName) return pathToFileUri(byName);
  }

  if (path.isAbsolute(trimmed)) {
    return pathToFileUri(trimmed);
  }
  if (docPath) {
    return pathToFileUri(path.resolve(path.dirname(docPath), trimmed));
  }
  if (vaultRoot) {
    return pathToFileUri(path.resolve(vaultRoot, trimmed));
  }
  return trimmed;
}

/** Human-readable format label for badges and status bars. */
export function documentKindLabel(kind: DocumentKind): string {
  switch (kind) {
    case "mdx":
      return "MDX";
    case "csv":
      return "CSV";
    default:
      return "Markdown";
  }
}
