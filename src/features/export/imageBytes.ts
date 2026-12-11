import { Buffer } from "buffer";
import { ExportNative } from "commahash-native";
import fs from "fs/promises";
import path from "path";
import { fileUriToPath } from "../../lib/files";

export interface LoadedRasterImage {
  format: "png" | "jpeg";
  bytes: Uint8Array;
  width: number;
  height: number;
  ext: string;
  mime: string;
}

export interface DecodedPngRgb {
  width: number;
  height: number;
  rgb: Uint8Array;
  alpha?: Uint8Array;
}

export type PdfPngPayload =
  | {
      mode: "passthrough";
      width: number;
      height: number;
      colors: 1 | 3;
      idat: Uint8Array;
    }
  | ({
      mode: "decoded";
    } & DecodedPngRgb);

function readU32BE(buf: Uint8Array, off: number): number {
  return ((buf[off] << 24) | (buf[off + 1] << 16) | (buf[off + 2] << 8) | buf[off + 3]) >>> 0;
}

function readU16BE(buf: Uint8Array, off: number): number {
  return (buf[off] << 8) | buf[off + 1];
}

/** Parses PNG or JPEG dimensions from raw file bytes. */
export function inspectRasterImage(bytes: Uint8Array): LoadedRasterImage | null {
  if (bytes.length < 24) return null;

  // PNG magic: 89 50 4E 47 0D 0A 1A 0A
  if (
    bytes[0] === 0x89 &&
    bytes[1] === 0x50 &&
    bytes[2] === 0x4e &&
    bytes[3] === 0x47
  ) {
    const width = readU32BE(bytes, 16);
    const height = readU32BE(bytes, 20);
    if (width > 0 && height > 0) {
      return { format: "png", bytes, width, height, ext: "png", mime: "image/png" };
    }
  }

  // JPEG magic: FF D8
  if (bytes[0] === 0xff && bytes[1] === 0xd8) {
    let i = 2;
    while (i + 9 < bytes.length) {
      if (bytes[i] !== 0xff) {
        i++;
        continue;
      }
      const marker = bytes[i + 1];
      if (marker === 0xd9 || marker === 0xda) break;
      const segLen = readU16BE(bytes, i + 2);
      if (
        marker === 0xc0 ||
        marker === 0xc1 ||
        marker === 0xc2 ||
        marker === 0xc3
      ) {
        const height = readU16BE(bytes, i + 5);
        const width = readU16BE(bytes, i + 7);
        if (width > 0 && height > 0) {
          return { format: "jpeg", bytes, width, height, ext: "jpg", mime: "image/jpeg" };
        }
      }
      i += 2 + Math.max(2, segLen);
    }
  }

  return null;
}

/** Loads a local/vault/data-URI raster image (PNG or JPEG) for DOCX or PDF embedding. */
export async function loadRasterImageForExport(
  src: string,
  docPath: string | null,
  vaultRoot: string | null,
  vaultAssets?: Map<string, string>,
): Promise<LoadedRasterImage | null> {
  const trimmed = src.trim();
  if (!trimmed) return null;

  try {
    if (trimmed.startsWith("data:image/")) {
      const comma = trimmed.indexOf(",");
      if (comma < 0) return null;
      const meta = trimmed.slice(0, comma);
      const dataPart = trimmed.slice(comma + 1);
      if (!meta.includes(";base64")) return null;
      const bytes = new Uint8Array(Buffer.from(dataPart, "base64"));
      return inspectRasterImage(bytes);
    }

    if (/^https?:/i.test(trimmed)) {
      return null; // Keep offline exports fast and predictable
    }

    let localPath: string | null = null;
    if (trimmed.startsWith("file:")) {
      localPath = fileUriToPath(trimmed);
    } else if (vaultAssets) {
      localPath =
        vaultAssets.get(trimmed.toLowerCase()) ??
        vaultAssets.get(path.basename(trimmed).toLowerCase()) ??
        null;
    }

    if (!localPath) {
      if (path.isAbsolute(trimmed)) localPath = trimmed;
      else if (docPath) localPath = path.resolve(path.dirname(docPath), trimmed);
      else if (vaultRoot) localPath = path.resolve(vaultRoot, trimmed);
    }

    if (!localPath) return null;
    const bytes = await fs.readFile(localPath);
    return inspectRasterImage(bytes);
  } catch {
    return null;
  }
}

/**
 * Prepares a PNG for PDF 1.4 embedding natively in Rust (`ExportNative.preparePngForPdf`):
 * - Non-alpha RGB/Grayscale PNGs pass their compressed IDAT directly with PDF Predictor 15 (0 ms).
 * - Alpha/Palette PNGs inflate and Paeth/Sub/Up/Average-unfilter at native Rust speed.
 */
export async function preparePngForPdfAsync(png: Uint8Array): Promise<PdfPngPayload | null> {
  try {
    const prepared = ExportNative.preparePngForPdf(png);
    if (!prepared) return null;
    if (prepared.mode === "passthrough") {
      return {
        mode: "passthrough",
        width: prepared.width,
        height: prepared.height,
        colors: prepared.colors === 3 ? 3 : 1,
        idat: prepared.idat,
      };
    }
    return {
      mode: "decoded",
      width: prepared.width,
      height: prepared.height,
      rgb: prepared.rgb,
      alpha: prepared.alpha ?? undefined,
    };
  } catch {
    return null;
  }
}
