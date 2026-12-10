import { gzipSync } from "zlib";

export interface ZipEntryInput {
  name: string;
  data: Uint8Array | string;
}

const SHARED_ENCODER = new TextEncoder();

/** Locates the raw DEFLATE payload start offset inside an RFC 1952 gzip stream. */
function gzipDeflateOffset(gz: Uint8Array): number {
  if (gz.length < 18 || gz[0] !== 0x1f || gz[1] !== 0x8b || gz[2] !== 8) return -1;
  const flg = gz[3];
  let off = 10;
  if (flg & 0x04) {
    // FEXTRA
    if (off + 2 > gz.length - 8) return -1;
    const xlen = gz[off] | (gz[off + 1] << 8);
    off += 2 + xlen;
  }
  if (flg & 0x08) {
    // FNAME (zero-terminated)
    while (off < gz.length - 8 && gz[off] !== 0) off++;
    off++;
  }
  if (flg & 0x10) {
    // FCOMMENT (zero-terminated)
    while (off < gz.length - 8 && gz[off] !== 0) off++;
    off++;
  }
  if (flg & 0x02) {
    // FHCRC
    off += 2;
  }
  return off <= gz.length - 8 ? off : -1;
}

function readU32LE(buf: Uint8Array, off: number): number {
  return (buf[off] | (buf[off + 1] << 8) | (buf[off + 2] << 16) | (buf[off + 3] << 24)) >>> 0;
}

function writeU16(view: DataView, offset: number, val: number): void {
  view.setUint16(offset, val & 0xffff, true);
}

function writeU32(view: DataView, offset: number, val: number): void {
  view.setUint32(offset, val >>> 0, true);
}

/**
 * Builds a valid ZIP archive (DEFLATE compressed) used for OOXML `.docx` files.
 * Uses native Rust `zlib.gzipSync` to compute both raw DEFLATE and IEEE CRC-32 in a single native pass.
 */
export function buildZipArchive(entries: ZipEntryInput[]): Uint8Array {
  const localParts: Uint8Array[] = [];
  const centralParts: Uint8Array[] = [];
  let offset = 0;
  let centralSize = 0;

  for (let eIdx = 0; eIdx < entries.length; eIdx++) {
    const entry = entries[eIdx];
    const cleanName = entry.name.indexOf("\\") === -1 ? entry.name : entry.name.replace(/\\/g, "/");
    const nameBytes = SHARED_ENCODER.encode(cleanName);
    const rawBytes = typeof entry.data === "string" ? SHARED_ENCODER.encode(entry.data) : entry.data;

    let crc = 0;
    let compressed: Uint8Array = rawBytes;
    let method = 0;

    if (rawBytes.length > 0) {
      const gzBuf = gzipSync(rawBytes);
      const gz = new Uint8Array(gzBuf.buffer, gzBuf.byteOffset, gzBuf.byteLength);
      const deflateStart = gzipDeflateOffset(gz);
      if (deflateStart >= 10) {
        crc = readU32LE(gz, gz.length - 8);
        const deflatedLen = gz.length - 8 - deflateStart;
        if (deflatedLen < rawBytes.length) {
          compressed = gz.subarray(deflateStart, gz.length - 8);
          method = 8;
        }
      }
    }

    const nameLen = nameBytes.length;
    const compLen = compressed.length;
    const rawLen = rawBytes.length;

    // Local file header (30 bytes + filename)
    const localHeader = new Uint8Array(30 + nameLen);
    const lv = new DataView(localHeader.buffer);
    writeU32(lv, 0, 0x04034b50);
    writeU16(lv, 4, 20);
    writeU16(lv, 6, 0x0800);
    writeU16(lv, 8, method);
    writeU32(lv, 14, crc);
    writeU32(lv, 18, compLen);
    writeU32(lv, 22, rawLen);
    writeU16(lv, 26, nameLen);
    localHeader.set(nameBytes, 30);

    localParts.push(localHeader, compressed);

    // Central directory header (46 bytes + filename)
    const central = new Uint8Array(46 + nameLen);
    const cv = new DataView(central.buffer);
    writeU32(cv, 0, 0x02014b50);
    writeU16(cv, 4, 20);
    writeU16(cv, 6, 20);
    writeU16(cv, 8, 0x0800);
    writeU16(cv, 10, method);
    writeU32(cv, 16, crc);
    writeU32(cv, 20, compLen);
    writeU32(cv, 24, rawLen);
    writeU16(cv, 28, nameLen);
    writeU32(cv, 42, offset);
    central.set(nameBytes, 46);
    centralParts.push(central);

    offset += localHeader.length + compLen;
    centralSize += central.length;
  }

  const eocd = new Uint8Array(22);
  const ev = new DataView(eocd.buffer);
  writeU32(ev, 0, 0x06054b50);
  writeU16(ev, 8, entries.length);
  writeU16(ev, 10, entries.length);
  writeU32(ev, 12, centralSize);
  writeU32(ev, 16, offset);

  const result = new Uint8Array(offset + centralSize + 22);
  let pos = 0;
  for (let i = 0; i < localParts.length; i++) {
    const part = localParts[i];
    result.set(part, pos);
    pos += part.length;
  }
  for (let i = 0; i < centralParts.length; i++) {
    const part = centralParts[i];
    result.set(part, pos);
    pos += part.length;
  }
  result.set(eocd, pos);
  return result;
}
