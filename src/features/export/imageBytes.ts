import { Buffer } from "buffer";
import fs from "fs/promises";
import path from "path";
import { inflateSync } from "zlib";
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

function extractPngChunks(png: Uint8Array): {
  width: number;
  height: number;
  bitDepth: number;
  colorType: number;
  interlace: number;
  idat: Uint8Array;
  palette: Uint8Array | null;
} | null {
  if (png.length < 33) return null;
  const width = readU32BE(png, 16);
  const height = readU32BE(png, 20);
  const bitDepth = png[24];
  const colorType = png[25];
  const interlace = png[28];
  if (bitDepth !== 8 || interlace !== 0 || width <= 0 || height <= 0) return null;

  const idatChunks: Uint8Array[] = [];
  let palette: Uint8Array | null = null;
  let offset = 8;
  while (offset + 12 <= png.length) {
    const length = readU32BE(png, offset);
    const t0 = png[offset + 4];
    const t1 = png[offset + 5];
    const t2 = png[offset + 6];
    const t3 = png[offset + 7];
    const start = offset + 8;
    // "IDAT" = 73, 68, 65, 84
    if (t0 === 73 && t1 === 68 && t2 === 65 && t3 === 84) {
      idatChunks.push(png.subarray(start, start + length));
    } else if (t0 === 80 && t1 === 76 && t2 === 84 && t3 === 69) {
      // "PLTE"
      palette = png.subarray(start, start + length);
    } else if (t0 === 73 && t1 === 69 && t2 === 78 && t3 === 68) {
      // "IEND"
      break;
    }
    offset = start + length + 4;
  }

  let totalIdat = 0;
  for (let i = 0; i < idatChunks.length; i++) totalIdat += idatChunks[i].length;
  const idat = new Uint8Array(totalIdat);
  let pos = 0;
  for (let i = 0; i < idatChunks.length; i++) {
    idat.set(idatChunks[i], pos);
    pos += idatChunks[i].length;
  }

  return { width, height, bitDepth, colorType, interlace, idat, palette };
}

function unfilterPngRow(
  filter: number,
  inflated: Uint8Array,
  srcPos: number,
  curr: Uint8Array,
  prev: Uint8Array,
  stride: number,
  bpp: number,
): void {
  if (filter === 0) {
    curr.set(inflated.subarray(srcPos, srcPos + stride), 0);
    return;
  }
  if (filter === 1) {
    for (let x = 0; x < bpp; x++) curr[x] = inflated[srcPos + x];
    for (let x = bpp; x < stride; x++) {
      curr[x] = (inflated[srcPos + x] + curr[x - bpp]) & 0xff;
    }
    return;
  }
  if (filter === 2) {
    for (let x = 0; x < stride; x++) {
      curr[x] = (inflated[srcPos + x] + prev[x]) & 0xff;
    }
    return;
  }
  if (filter === 3) {
    for (let x = 0; x < bpp; x++) {
      curr[x] = (inflated[srcPos + x] + (prev[x] >> 1)) & 0xff;
    }
    for (let x = bpp; x < stride; x++) {
      curr[x] = (inflated[srcPos + x] + ((curr[x - bpp] + prev[x]) >> 1)) & 0xff;
    }
    return;
  }
  if (filter === 4) {
    for (let x = 0; x < bpp; x++) {
      curr[x] = (inflated[srcPos + x] + prev[x]) & 0xff;
    }
    for (let x = bpp; x < stride; x++) {
      const a = curr[x - bpp];
      const b = prev[x];
      const c = prev[x - bpp];
      const p = a + b - c;
      let pa = p - a;
      if (pa < 0) pa = -pa;
      let pb = p - b;
      if (pb < 0) pb = -pb;
      let pc = p - c;
      if (pc < 0) pc = -pc;
      const pr = pa <= pb && pa <= pc ? a : pb <= pc ? b : c;
      curr[x] = (inflated[srcPos + x] + pr) & 0xff;
    }
    return;
  }
  curr.set(inflated.subarray(srcPos, srcPos + stride), 0);
}

function unpackPngRow(
  colorType: number,
  curr: Uint8Array,
  width: number,
  y: number,
  rgb: Uint8Array,
  alpha: Uint8Array | undefined,
  palette: Uint8Array | null,
): void {
  const rowPixel = y * width;
  let rgbOut = rowPixel * 3;
  if (colorType === 2) {
    rgb.set(curr, rgbOut);
    return;
  }
  if (colorType === 6) {
    for (let x = 0, src = 0; x < width; x++, src += 4, rgbOut += 3) {
      rgb[rgbOut] = curr[src];
      rgb[rgbOut + 1] = curr[src + 1];
      rgb[rgbOut + 2] = curr[src + 2];
      if (alpha) alpha[rowPixel + x] = curr[src + 3];
    }
    return;
  }
  if (colorType === 0) {
    for (let x = 0; x < width; x++, rgbOut += 3) {
      const g = curr[x];
      rgb[rgbOut] = g;
      rgb[rgbOut + 1] = g;
      rgb[rgbOut + 2] = g;
    }
    return;
  }
  if (colorType === 4) {
    for (let x = 0, src = 0; x < width; x++, src += 2, rgbOut += 3) {
      const g = curr[src];
      rgb[rgbOut] = g;
      rgb[rgbOut + 1] = g;
      rgb[rgbOut + 2] = g;
      if (alpha) alpha[rowPixel + x] = curr[src + 1];
    }
    return;
  }
  if (colorType === 3 && palette) {
    for (let x = 0; x < width; x++, rgbOut += 3) {
      const idx = curr[x] * 3;
      rgb[rgbOut] = palette[idx] ?? 0;
      rgb[rgbOut + 1] = palette[idx + 1] ?? 0;
      rgb[rgbOut + 2] = palette[idx + 2] ?? 0;
    }
  }
}

/** Decodes a standard 8-bit non-interlaced PNG (RGB, RGBA, Gray, Gray+Alpha, or Palette) for PDF embedding. */
export function decodePngForPdf(png: Uint8Array): DecodedPngRgb | null {
  try {
    const info = extractPngChunks(png);
    if (!info) return null;
    const { width, height, colorType, idat, palette } = info;

    const raw = inflateSync(idat);
    const inflated = new Uint8Array(raw.buffer, raw.byteOffset, raw.byteLength);

    const bpp =
      colorType === 6 ? 4 : colorType === 2 ? 3 : colorType === 4 ? 2 : colorType === 0 || colorType === 3 ? 1 : 0;
    if (bpp === 0) return null;

    const stride = width * bpp;
    let prev = new Uint8Array(stride);
    let curr = new Uint8Array(stride);
    const rgb = new Uint8Array(width * height * 3);
    const hasAlpha = colorType === 6 || colorType === 4;
    const alpha = hasAlpha ? new Uint8Array(width * height) : undefined;

    let srcPos = 0;
    for (let y = 0; y < height; y++) {
      const filter = inflated[srcPos++];
      unfilterPngRow(filter, inflated, srcPos, curr, prev, stride, bpp);
      srcPos += stride;
      unpackPngRow(colorType, curr, width, y, rgb, alpha, palette);
      const tmp = prev;
      prev = curr;
      curr = tmp;
    }

    return { width, height, rgb, alpha };
  } catch {
    return null;
  }
}

/**
 * Prepares a PNG for PDF 1.4 embedding without blocking the QuickJS event loop:
 * - Non-alpha RGB/Grayscale PNGs pass their compressed IDAT directly with PDF Predictor 15 (0ms).
 * - Alpha/Palette PNGs decode in small row slices yielding between batches so large images stay responsive.
 */
export async function preparePngForPdfAsync(png: Uint8Array): Promise<PdfPngPayload | null> {
  try {
    const info = extractPngChunks(png);
    if (!info) return null;
    const { width, height, colorType, idat, palette } = info;

    if (colorType === 2 || colorType === 0) {
      return {
        mode: "passthrough",
        width,
        height,
        colors: colorType === 2 ? 3 : 1,
        idat,
      };
    }

    const raw = inflateSync(idat);
    const inflated = new Uint8Array(raw.buffer, raw.byteOffset, raw.byteLength);

    const bpp = colorType === 6 ? 4 : colorType === 4 ? 2 : colorType === 3 ? 1 : 0;
    if (bpp === 0) return null;

    const stride = width * bpp;
    let prev = new Uint8Array(stride);
    let curr = new Uint8Array(stride);
    const rgb = new Uint8Array(width * height * 3);
    const hasAlpha = colorType === 6 || colorType === 4;
    const alpha = hasAlpha ? new Uint8Array(width * height) : undefined;

    // Yield periodically so even 4K RGBA PNGs stay well under QuickJS's 2000ms call budget.
    const rowsPerSlice = Math.max(8, Math.floor(96000 / Math.max(1, stride)));
    let srcPos = 0;
    for (let y = 0; y < height; y++) {
      const filter = inflated[srcPos++];
      unfilterPngRow(filter, inflated, srcPos, curr, prev, stride, bpp);
      srcPos += stride;
      unpackPngRow(colorType, curr, width, y, rgb, alpha, palette);
      const tmp = prev;
      prev = curr;
      curr = tmp;
      if ((y + 1) % rowsPerSlice === 0 && y + 1 < height) {
        await new Promise<void>((resolve) => setTimeout(resolve, 0));
      }
    }

    return { mode: "decoded", width, height, rgb, alpha };
  } catch {
    return null;
  }
}
