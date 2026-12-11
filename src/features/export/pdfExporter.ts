import { ExportNative, type NativePdfImageInput } from "commahash-native";
import { deflateSync } from "zlib";
import { CsvSheet } from "../../lib/csv";
import type { ExportOptions } from "./docxExporter";
import { loadRasterImageForExport, preparePngForPdfAsync, type LoadedRasterImage } from "./imageBytes";

const A4_WIDTH = 595.28;
const A4_HEIGHT = 841.89;
const SHARED_ENCODER = new TextEncoder();
const yieldTick = () => new Promise<void>((r) => setTimeout(r, 0));

function fmt(n: number): string {
  const rounded = Math.round(n * 100);
  if (rounded % 100 === 0) return String(rounded / 100);
  return (rounded / 100).toFixed(2);
}

interface PdfImageResource {
  name: string;
  image: LoadedRasterImage;
  objId: number;
  smaskObjId?: number;
}

/**
 * Generates a high-quality, print-ready A4 PDF 1.4 document (`Uint8Array`)
 * matching CommaHash's A4 Page Preview margins, running headers, page numbers,
 * typography, Obsidian callouts, code blocks, tables, CSV sheets, and embedded images.
 * Page layout streams and PNG decoding run natively in Rust.
 */
export async function generatePdfBytes(options: ExportOptions): Promise<Uint8Array> {
  const images: PdfImageResource[] = [];
  let pageStreams: string[];

  if (options.kind === "csv") {
    const ownedSheet = options.csvSheet ? null : new CsvSheet(options.content, null, options.docPath);
    try {
      const sheet = options.csvSheet ?? ownedSheet!;
      pageStreams = sheet.renderPdfPageStreams(
        options.title,
        options.marginMm,
        options.showHeader,
        options.showFooter,
      );
    } finally {
      ownedSheet?.dispose();
    }
  } else {
    const imageRefs = ExportNative.extractMarkdownImageRefs(
      options.content,
      options.includeFrontmatter,
    );
    const seenSrc = new Set<string>();
    const nativeImages: NativePdfImageInput[] = [];
    for (let i = 0; i < imageRefs.length; i++) {
      const src = imageRefs[i].src;
      if (seenSrc.has(src)) continue;
      seenSrc.add(src);
      const img = await loadRasterImageForExport(
        src,
        options.docPath,
        options.vaultRoot,
        options.vaultAssets,
      );
      if (!img) continue;
      const xobjName = `Im${images.length + 1}`;
      images.push({ name: xobjName, image: img, objId: 0 });
      nativeImages.push({
        src,
        xobjName,
        imgWidth: img.width,
        imgHeight: img.height,
      });
    }

    pageStreams = ExportNative.renderMarkdownPdfStreams(
      options.content,
      options.title,
      options.marginMm,
      options.showHeader,
      options.showFooter,
      options.includeFrontmatter,
      nativeImages,
    );
  }

  const totalPages = pageStreams.length;

  // Assemble PDF objects
  const objects: Uint8Array[] = [];
  const addObj = (body: string | Uint8Array): number => {
    const id = objects.length + 1;
    objects.push(typeof body === "string" ? SHARED_ENCODER.encode(body) : body);
    return id;
  };

  // Reserve 1 = Catalog, 2 = Pages, 3..7 = Fonts
  addObj("");
  addObj("");
  const f1 = addObj("<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>");
  const f2 = addObj("<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold /Encoding /WinAnsiEncoding >>");
  const f3 = addObj("<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Oblique /Encoding /WinAnsiEncoding >>");
  const f4 = addObj("<< /Type /Font /Subtype /Type1 /BaseFont /Courier /Encoding /WinAnsiEncoding >>");
  const f5 = addObj("<< /Type /Font /Subtype /Type1 /BaseFont /Courier-Bold /Encoding /WinAnsiEncoding >>");

  const STREAM_TAIL = SHARED_ENCODER.encode("\nendstream");
  const makeStreamObj = (dictEntries: string, rawStreamBytes: Uint8Array): number => {
    const head = SHARED_ENCODER.encode(`<< ${dictEntries} /Length ${rawStreamBytes.length} >>\nstream\n`);
    const combined = new Uint8Array(head.length + rawStreamBytes.length + STREAM_TAIL.length);
    combined.set(head, 0);
    combined.set(rawStreamBytes, head.length);
    combined.set(STREAM_TAIL, head.length + rawStreamBytes.length);
    return addObj(combined);
  };

  // Embed image XObjects
  const xObjectEntries: string[] = [];
  for (const res of images) {
    if (res.image.format === "jpeg") {
      res.objId = makeStreamObj(
        `/Type /XObject /Subtype /Image /Width ${res.image.width} /Height ${res.image.height} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /DCTDecode`,
        res.image.bytes,
      );
      xObjectEntries.push(`/${res.name} ${res.objId} 0 R`);
    } else {
      const prepared = await preparePngForPdfAsync(res.image.bytes);
      if (prepared?.mode === "passthrough") {
        const colorSpace = prepared.colors === 3 ? "/DeviceRGB" : "/DeviceGray";
        res.objId = makeStreamObj(
          `/Type /XObject /Subtype /Image /Width ${prepared.width} /Height ${prepared.height} /ColorSpace ${colorSpace} /BitsPerComponent 8 /Filter /FlateDecode /DecodeParms << /Predictor 15 /Colors ${prepared.colors} /BitsPerComponent 8 /Columns ${prepared.width} >>`,
          prepared.idat,
        );
        xObjectEntries.push(`/${res.name} ${res.objId} 0 R`);
      } else if (prepared?.mode === "decoded") {
        let smaskRef = "";
        if (prepared.alpha) {
          const zAlpha = deflateSync(prepared.alpha);
          const alphaBytes = new Uint8Array(zAlpha.buffer, zAlpha.byteOffset, zAlpha.byteLength);
          res.smaskObjId = makeStreamObj(
            `/Type /XObject /Subtype /Image /Width ${prepared.width} /Height ${prepared.height} /ColorSpace /DeviceGray /BitsPerComponent 8 /Filter /FlateDecode`,
            alphaBytes,
          );
          smaskRef = ` /SMask ${res.smaskObjId} 0 R`;
        }
        const zRgb = deflateSync(prepared.rgb);
        const rgbBytes = new Uint8Array(zRgb.buffer, zRgb.byteOffset, zRgb.byteLength);
        res.objId = makeStreamObj(
          `/Type /XObject /Subtype /Image /Width ${prepared.width} /Height ${prepared.height} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /FlateDecode${smaskRef}`,
          rgbBytes,
        );
        xObjectEntries.push(`/${res.name} ${res.objId} 0 R`);
      }
    }
  }

  const xObjDict = xObjectEntries.length > 0 ? ` /XObject << ${xObjectEntries.join(" ")} >>` : "";
  const resourcesDict = `<< /Font << /F1 ${f1} 0 R /F2 ${f2} 0 R /F3 ${f3} 0 R /F4 ${f4} 0 R /F5 ${f5} 0 R >>${xObjDict} >>`;
  const mediaBox = `[0 0 ${fmt(A4_WIDTH)} ${fmt(A4_HEIGHT)}]`;

  const pageObjIds = new Array<number>(totalPages);
  for (let p = 0; p < totalPages; p++) {
    const rawContent = SHARED_ENCODER.encode(pageStreams[p]);
    const compressed = deflateSync(rawContent);
    const streamBytes = new Uint8Array(compressed.buffer, compressed.byteOffset, compressed.byteLength);
    const contentId = makeStreamObj("/Filter /FlateDecode", streamBytes);
    pageObjIds[p] = addObj(
      `<< /Type /Page /Parent 2 0 R /MediaBox ${mediaBox} /Resources ${resourcesDict} /Contents ${contentId} 0 R >>`,
    );
    if ((p + 1) % 30 === 0 && p + 1 < totalPages) {
      await yieldTick();
    }
  }

  objects[0] = SHARED_ENCODER.encode("<< /Type /Catalog /Pages 2 0 R >>");
  objects[1] = SHARED_ENCODER.encode(
    `<< /Type /Pages /Kids [${pageObjIds.map((id) => `${id} 0 R`).join(" ")}] /Count ${pageObjIds.length} >>`,
  );

  // Write final PDF file with byte-accurate xref table
  const header = SHARED_ENCODER.encode("%PDF-1.4\n%\xE2\xE3\xCF\xD3\n");
  const objSuffix = SHARED_ENCODER.encode("\nendobj\n");
  const objCount = objects.length;
  const prefixes = new Array<Uint8Array>(objCount);
  const offsets = new Array<number>(objCount);
  let bytePos = header.length;

  for (let i = 0; i < objCount; i++) {
    offsets[i] = bytePos;
    const prefix = SHARED_ENCODER.encode(`${i + 1} 0 obj\n`);
    prefixes[i] = prefix;
    bytePos += prefix.length + objects[i].length + objSuffix.length;
  }

  const xrefOffset = bytePos;
  const xrefLines = new Array<string>(objCount + 8);
  xrefLines[0] = "xref";
  xrefLines[1] = `0 ${objCount + 1}`;
  xrefLines[2] = "0000000000 65535 f ";
  for (let i = 0; i < objCount; i++) {
    xrefLines[3 + i] = `${String(offsets[i]).padStart(10, "0")} 00000 n `;
  }
  xrefLines[3 + objCount] = "trailer";
  xrefLines[4 + objCount] = `<< /Size ${objCount + 1} /Root 1 0 R >>`;
  xrefLines[5 + objCount] = "startxref";
  xrefLines[6 + objCount] = String(xrefOffset);
  xrefLines[7 + objCount] = "%%EOF\n";

  const trailerBytes = SHARED_ENCODER.encode(xrefLines.join("\n"));
  const output = new Uint8Array(bytePos + trailerBytes.length);
  let pos = 0;
  output.set(header, pos);
  pos += header.length;
  for (let i = 0; i < objCount; i++) {
    output.set(prefixes[i], pos);
    pos += prefixes[i].length;
    output.set(objects[i], pos);
    pos += objects[i].length;
    output.set(objSuffix, pos);
    pos += objSuffix.length;
  }
  output.set(trailerBytes, pos);
  return output;
}
