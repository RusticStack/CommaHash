import { deflateSync } from "zlib";
import { parseCsv } from "../../lib/csv";
import { parseMarkdownBlocks, resolveCalloutSpec, type ExportBlock } from "../../lib/obsidian";
import type { ExportOptions } from "./docxExporter";
import { loadRasterImageForExport, preparePngForPdfAsync, type LoadedRasterImage } from "./imageBytes";

const A4_WIDTH = 595.28;
const A4_HEIGHT = 841.89;

type PdfFontKey = "F1" | "F2" | "F3" | "F4" | "F5";
// F1 = Helvetica, F2 = Helvetica-Bold, F3 = Helvetica-Oblique, F4 = Courier, F5 = Courier-Bold

interface PdfRgb {
  r: number;
  g: number;
  b: number;
}

const COLORS: Record<string, PdfRgb> = {
  ink: { r: 0.086, g: 0.098, b: 0.122 },
  muted: { r: 0.349, g: 0.384, b: 0.451 },
  border: { r: 0.855, g: 0.875, b: 0.906 },
  card: { r: 0.965, g: 0.973, b: 0.984 },
  codeBg: { r: 0.961, g: 0.969, b: 0.98 },
  primary: { r: 0.114, g: 0.306, b: 0.847 },
  info: { r: 0.114, g: 0.388, b: 0.722 },
  infoSoft: { r: 0.937, g: 0.961, b: 0.988 },
  tip: { r: 0.051, g: 0.478, b: 0.435 },
  tipSoft: { r: 0.925, g: 0.973, b: 0.965 },
  success: { r: 0.102, g: 0.498, b: 0.216 },
  successSoft: { r: 0.929, g: 0.973, b: 0.941 },
  warning: { r: 0.604, g: 0.404, b: 0 },
  warningSoft: { r: 0.992, g: 0.965, b: 0.906 },
  danger: { r: 0.784, g: 0.157, b: 0.161 },
  dangerSoft: { r: 0.992, g: 0.941, b: 0.941 },
  example: { r: 0.431, g: 0.251, b: 0.788 },
  exampleSoft: { r: 0.961, g: 0.941, b: 0.988 },
  quote: { r: 0.349, g: 0.384, b: 0.451 },
  quoteSoft: { r: 0.953, g: 0.961, b: 0.973 },
};

function fmt(n: number): string {
  return Number.isInteger(n) ? String(n) : n.toFixed(2);
}

/** Sanitizes UTF-8 text into WinAnsi-safe PDF string text. */
function pdfText(input: string): string {
  const mapped = input
    .replace(/[\u2018\u2019]/g, "'")
    .replace(/[\u201C\u201D]/g, '"')
    .replace(/\u2014/g, " -- ")
    .replace(/\u2013/g, "-")
    .replace(/\u2026/g, "...")
    .replace(/\u2022/g, "*")
    .replace(/\u00B7/g, " | ")
    .replace(/☑/g, "[x]")
    .replace(/☐/g, "[ ]")
    .replace(/✓/g, "v")
    .replace(/[^\x20-\x7E\xA0-\xFF]/g, "?");
  return mapped.replace(/\\/g, "\\\\").replace(/\(/g, "\\(").replace(/\)/g, "\\)");
}

/** Approximate glyph width in points for proportional Helvetica or monospace Courier. */
function measureWidth(text: string, font: PdfFontKey, size: number): number {
  if (font === "F4" || font === "F5") {
    return text.length * size * 0.6;
  }
  const boldMul = font === "F2" ? 1.05 : 1.0;
  let units = 0;
  for (let i = 0; i < text.length; i++) {
    const ch = text[i];
    if ("ilI1.,:;!|'` ".includes(ch)) units += 0.28;
    else if ("fjrt()-[]".includes(ch)) units += 0.35;
    else if ("mwMW@#%&".includes(ch)) units += 0.82;
    else if (ch >= "A" && ch <= "Z") units += 0.66;
    else units += 0.54;
  }
  return units * size * boldMul;
}

function wrapText(text: string, maxWidth: number, font: PdfFontKey, size: number): string[] {
  const words = text.split(/\s+/).filter(Boolean);
  if (words.length === 0) return [""];
  const lines: string[] = [];
  let current = "";

  for (const word of words) {
    const candidate = current ? `${current} ${word}` : word;
    if (measureWidth(candidate, font, size) <= maxWidth || !current) {
      current = candidate;
    } else {
      lines.push(current);
      current = word;
    }
  }
  if (current) lines.push(current);
  return lines;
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
 */
export async function generatePdfBytes(options: ExportOptions): Promise<Uint8Array> {
  const marginPt = (options.marginMm / 25.4) * 72;
  const contentWidth = A4_WIDTH - marginPt * 2;
  const headerBand = options.showHeader ? 24 : 0;
  const footerBand = options.showFooter ? 24 : 0;
  const topY = A4_HEIGHT - marginPt - headerBand;
  const bottomY = marginPt + footerBand;

  const blocks: ExportBlock[] =
    options.kind === "csv"
      ? (() => {
          const parsed = parseCsv(options.content, undefined, options.docPath);
          return [
            { kind: "heading", level: 1, raw: options.title, runs: [{ text: options.title }] },
            {
              kind: "table",
              headers: parsed.headers,
              rows: parsed.rows,
              alignments: parsed.columns.map((c) => (c.isNumeric ? "right" : "left")),
            },
          ];
        })()
      : parseMarkdownBlocks(options.content, { includeFrontmatter: options.includeFrontmatter });

  const pages: string[][] = [[]];
  const images: PdfImageResource[] = [];
  let cursorY = topY;

  const curPage = () => pages[pages.length - 1];
  const startNewPage = () => {
    pages.push([]);
    cursorY = topY;
  };
  const ensureSpace = (needed: number) => {
    if (cursorY - needed < bottomY && curPage().length > 0) {
      startNewPage();
    }
  };

  const setFill = (c: PdfRgb) => `${fmt(c.r)} ${fmt(c.g)} ${fmt(c.b)} rg`;
  const setStroke = (c: PdfRgb) => `${fmt(c.r)} ${fmt(c.g)} ${fmt(c.b)} RG`;

  const drawRect = (
    x: number,
    yBottom: number,
    w: number,
    h: number,
    fill?: PdfRgb,
    stroke?: PdfRgb,
    lineWidth = 0.6,
  ) => {
    const ops: string[] = ["q"];
    if (fill) ops.push(setFill(fill));
    if (stroke) {
      ops.push(`${fmt(lineWidth)} w`);
      ops.push(setStroke(stroke));
    }
    ops.push(`${fmt(x)} ${fmt(yBottom)} ${fmt(w)} ${fmt(h)} re`);
    ops.push(fill && stroke ? "B" : fill ? "f" : "S");
    ops.push("Q");
    curPage().push(ops.join("\n"));
  };

  const drawLine = (x1: number, y1: number, x2: number, y2: number, stroke: PdfRgb, width = 0.6) => {
    curPage().push(
      `q\n${fmt(width)} w\n${setStroke(stroke)}\n${fmt(x1)} ${fmt(y1)} m ${fmt(x2)} ${fmt(y2)} l S\nQ`,
    );
  };

  const drawTextLine = (
    text: string,
    x: number,
    yBaseline: number,
    font: PdfFontKey,
    size: number,
    color: PdfRgb,
  ) => {
    curPage().push(
      `BT\n/${font} ${fmt(size)} Tf\n${setFill(color)}\n1 0 0 1 ${fmt(x)} ${fmt(yBaseline)} Tm\n(${pdfText(text)}) Tj\nET`,
    );
  };

  const renderTable = (
    headers: string[],
    rows: string[][],
    alignments: ("left" | "center" | "right")[],
  ) => {
    const colCount = Math.max(1, headers.length);
    const colW = contentWidth / colCount;
    const cellPadX = 5;
    const headerH = 22;
    const rowH = 19;
    const fontSize = colCount > 6 ? 8 : 9;

    const drawHeaderRow = () => {
      ensureSpace(headerH + rowH);
      const yTop = cursorY;
      drawRect(marginPt, yTop - headerH, contentWidth, headerH, COLORS.card, COLORS.border, 0.5);
      for (let c = 0; c < colCount; c++) {
        const x = marginPt + c * colW;
        if (c > 0) drawLine(x, yTop, x, yTop - headerH, COLORS.border, 0.5);
        const label = headers[c] ?? "";
        const maxChars = Math.max(3, Math.floor((colW - cellPadX * 2) / (fontSize * 0.55)));
        const clipped = label.length > maxChars ? `${label.slice(0, maxChars - 1)}...` : label;
        const textW = measureWidth(clipped, "F2", fontSize);
        const align = alignments[c] ?? "left";
        const tx =
          align === "right"
            ? x + colW - cellPadX - textW
            : align === "center"
              ? x + (colW - textW) / 2
              : x + cellPadX;
        drawTextLine(clipped, Math.max(x + cellPadX, tx), yTop - 14.5, "F2", fontSize, COLORS.ink);
      }
      cursorY -= headerH;
    };

    drawHeaderRow();

    rows.forEach((row, rIdx) => {
      if (cursorY - rowH < bottomY) {
        startNewPage();
        drawHeaderRow();
      }
      const yTop = cursorY;
      drawRect(
        marginPt,
        yTop - rowH,
        contentWidth,
        rowH,
        rIdx % 2 === 1 ? COLORS.card : undefined,
        COLORS.border,
        0.4,
      );
      for (let c = 0; c < colCount; c++) {
        const x = marginPt + c * colW;
        if (c > 0) drawLine(x, yTop, x, yTop - rowH, COLORS.border, 0.4);
        const val = row[c] ?? "";
        const maxChars = Math.max(3, Math.floor((colW - cellPadX * 2) / (fontSize * 0.55)));
        const clipped = val.length > maxChars ? `${val.slice(0, maxChars - 1)}...` : val;
        const textW = measureWidth(clipped, "F1", fontSize);
        const align = alignments[c] ?? "left";
        const tx =
          align === "right"
            ? x + colW - cellPadX - textW
            : align === "center"
              ? x + (colW - textW) / 2
              : x + cellPadX;
        drawTextLine(clipped, Math.max(x + cellPadX, tx), yTop - 13, "F1", fontSize, COLORS.ink);
      }
      cursorY -= rowH;
    });
    cursorY -= 10;
  };

  // Layout all document blocks across A4 pages
  for (const block of blocks) {
    switch (block.kind) {
      case "frontmatter": {
        const rows = block.properties.map((p) => [
          p.key,
          Array.isArray(p.value) ? p.value.join(", ") : String(p.value),
        ]);
        renderTable(["Property", "Value"], rows, ["left", "left"]);
        break;
      }
      case "heading": {
        const sizes = [20, 15.5, 13, 11.5, 10.5, 10];
        const size = sizes[Math.min(5, Math.max(0, block.level - 1))];
        const leading = size * 1.35;
        const text = block.runs.map((r) => r.text).join("");
        const lines = wrapText(text, contentWidth, "F2", size);
        const spaceBefore = block.level === 1 ? 10 : 8;
        ensureSpace(spaceBefore + lines.length * leading + 8);
        cursorY -= spaceBefore;
        const color = block.level === 3 ? COLORS.primary : COLORS.ink;
        for (const line of lines) {
          drawTextLine(line, marginPt, cursorY - size, "F2", size, color);
          cursorY -= leading;
        }
        if (block.level === 1) {
          drawLine(marginPt, cursorY - 2, marginPt + contentWidth, cursorY - 2, COLORS.border, 0.7);
          cursorY -= 8;
        } else {
          cursorY -= 4;
        }
        break;
      }
      case "paragraph": {
        const size = 10.5;
        const leading = 15.5;
        const plain = block.runs.map((r) => r.text).join("");
        const allBold = block.runs.every((r) => r.bold || !r.text.trim());
        const allItalic = block.runs.every((r) => r.italic || !r.text.trim());
        const font: PdfFontKey = allBold ? "F2" : allItalic ? "F3" : "F1";
        const lines = wrapText(plain, contentWidth, font, size);
        for (const line of lines) {
          ensureSpace(leading);
          drawTextLine(line, marginPt, cursorY - size, font, size, COLORS.ink);
          cursorY -= leading;
        }
        cursorY -= 7;
        break;
      }
      case "blockquote": {
        const size = 10;
        const leading = 14.5;
        const lines = wrapText(block.lines.join(" "), contentWidth - 22, "F3", size);
        const boxH = lines.length * leading + 12;
        ensureSpace(boxH + 8);
        drawRect(marginPt, cursorY - boxH, contentWidth, boxH, COLORS.card);
        drawRect(marginPt, cursorY - boxH, 3, boxH, COLORS.primary);
        let y = cursorY - 6;
        for (const line of lines) {
          drawTextLine(line, marginPt + 12, y - size, "F3", size, COLORS.muted);
          y -= leading;
        }
        cursorY -= boxH + 8;
        break;
      }
      case "callout": {
        const spec = resolveCalloutSpec(block.calloutType);
        const accent = COLORS[spec.tone] ?? COLORS.info;
        const soft = COLORS[`${spec.tone}Soft`] ?? COLORS.infoSoft;
        const size = 9.8;
        const leading = 14;
        const wrappedBody: string[] = [];
        for (const raw of block.lines) {
          wrappedBody.push(...wrapText(raw, contentWidth - 24, "F1", size));
        }
        const boxH = 22 + Math.max(1, wrappedBody.length) * leading + 10;
        ensureSpace(boxH + 10);
        drawRect(marginPt, cursorY - boxH, contentWidth, boxH, soft, COLORS.border, 0.5);
        drawRect(marginPt, cursorY - boxH, 3.5, boxH, accent);
        drawTextLine(block.title, marginPt + 12, cursorY - 15, "F2", 10, accent);
        let y = cursorY - 24;
        for (const line of wrappedBody) {
          drawTextLine(line, marginPt + 12, y - size, "F1", size, COLORS.ink);
          y -= leading;
        }
        cursorY -= boxH + 10;
        break;
      }
      case "code": {
        const size = 8.6;
        const leading = 12.2;
        const maxChars = Math.max(30, Math.floor((contentWidth - 20) / (size * 0.6)));
        const wrapped: string[] = [];
        for (const rawLine of block.code.split("\n")) {
          if (rawLine.length <= maxChars) {
            wrapped.push(rawLine);
          } else {
            for (let s = 0; s < rawLine.length; s += maxChars) {
              wrapped.push(rawLine.slice(s, s + maxChars));
            }
          }
        }
        const headerH = block.language ? 14 : 4;
        const boxH = headerH + wrapped.length * leading + 10;
        ensureSpace(Math.min(boxH + 8, topY - bottomY));
        drawRect(marginPt, cursorY - boxH, contentWidth, boxH, COLORS.codeBg, COLORS.border, 0.5);
        if (block.language) {
          drawTextLine(block.language, marginPt + 10, cursorY - 11, "F5", 7.5, COLORS.muted);
        }
        let y = cursorY - headerH - 4;
        for (const line of wrapped) {
          if (y - leading < bottomY) {
            startNewPage();
            y = cursorY - 8;
          }
          drawTextLine(line, marginPt + 10, y - size, "F4", size, COLORS.ink);
          y -= leading;
        }
        cursorY = y - 10;
        break;
      }
      case "list": {
        const size = 10.2;
        const leading = 15;
        block.items.forEach((item, idx) => {
          const indent = 14 + item.indent * 14;
          const marker =
            item.checked !== undefined
              ? item.checked
                ? "[x] "
                : "[ ] "
              : block.ordered
                ? `${idx + 1}. `
                : "* ";
          const text = item.runs.map((r) => r.text).join("");
          const lines = wrapText(text, contentWidth - indent - 18, "F1", size);
          lines.forEach((line, lIdx) => {
            ensureSpace(leading);
            if (lIdx === 0) {
              drawTextLine(marker, marginPt + indent - 10, cursorY - size, "F2", size, COLORS.muted);
            }
            drawTextLine(line, marginPt + indent + 10, cursorY - size, "F1", size, COLORS.ink);
            cursorY -= leading;
          });
          cursorY -= 2;
        });
        cursorY -= 6;
        break;
      }
      case "table": {
        renderTable(block.headers, block.rows, block.alignments);
        break;
      }
      case "image": {
        const img = await loadRasterImageForExport(
          block.src,
          options.docPath,
          options.vaultRoot,
          options.vaultAssets,
        );
        if (img) {
          const name = `Im${images.length + 1}`;
          images.push({ name, image: img, objId: 0 });
          const drawW = Math.min(contentWidth, block.width ?? Math.min(contentWidth, img.width * 0.72));
          const drawH = Math.min(360, (img.height / img.width) * drawW);
          ensureSpace(drawH + 18);
          const yBottom = cursorY - drawH;
          curPage().push(`q\n${fmt(drawW)} 0 0 ${fmt(drawH)} ${fmt(marginPt)} ${fmt(yBottom)} cm\n/${name} Do\nQ`);
          cursorY -= drawH + 10;
          if (block.alt) {
            drawTextLine(block.alt, marginPt, cursorY - 8, "F3", 8.5, COLORS.muted);
            cursorY -= 14;
          }
        } else {
          ensureSpace(18);
          drawTextLine(`[Image: ${block.alt || block.src}]`, marginPt, cursorY - 10, "F3", 9.5, COLORS.muted);
          cursorY -= 18;
        }
        break;
      }
      case "rule": {
        ensureSpace(16);
        drawLine(marginPt, cursorY - 7, marginPt + contentWidth, cursorY - 7, COLORS.border, 0.7);
        cursorY -= 16;
        break;
      }
      case "pagebreak": {
        if (curPage().length > 0) startNewPage();
        break;
      }
    }
  }

  // Stamp running header and footer across all pages with total page count
  const totalPages = pages.length;
  for (let p = 0; p < totalPages; p++) {
    const stream = pages[p];
    if (options.showHeader) {
      const headerY = A4_HEIGHT - marginPt - 8;
      stream.push(
        `BT\n/F1 8.5 Tf\n${setFill(COLORS.muted)}\n1 0 0 1 ${fmt(marginPt)} ${fmt(headerY)} Tm\n(${pdfText(options.title)}) Tj\nET`,
      );
      stream.push(
        `q\n0.5 w\n${setStroke(COLORS.border)}\n${fmt(marginPt)} ${fmt(headerY - 6)} m ${fmt(A4_WIDTH - marginPt)} ${fmt(headerY - 6)} l S\nQ`,
      );
    }
    if (options.showFooter) {
      const footerY = marginPt + 4;
      const pageLabel = `Page ${p + 1} of ${totalPages}`;
      const pageLabelW = measureWidth(pageLabel, "F1", 8.5);
      stream.push(
        `q\n0.5 w\n${setStroke(COLORS.border)}\n${fmt(marginPt)} ${fmt(footerY + 13)} m ${fmt(A4_WIDTH - marginPt)} ${fmt(footerY + 13)} l S\nQ`,
      );
      stream.push(
        `BT\n/F1 8.5 Tf\n${setFill(COLORS.muted)}\n1 0 0 1 ${fmt(marginPt)} ${fmt(footerY)} Tm\n(${pdfText("CommaHash")}) Tj\nET`,
      );
      stream.push(
        `BT\n/F1 8.5 Tf\n${setFill(COLORS.muted)}\n1 0 0 1 ${fmt(A4_WIDTH - marginPt - pageLabelW)} ${fmt(footerY)} Tm\n(${pdfText(pageLabel)}) Tj\nET`,
      );
    }
  }

  // Assemble PDF objects
  const encoder = new TextEncoder();
  const objects: Uint8Array[] = [];
  const addObj = (body: string | Uint8Array): number => {
    const id = objects.length + 1;
    const raw = typeof body === "string" ? encoder.encode(body) : body;
    objects.push(raw);
    return id;
  };

  // Reserve 1 = Catalog, 2 = Pages, 3..7 = Fonts
  addObj(""); // 1 placeholder
  addObj(""); // 2 placeholder
  const f1 = addObj("<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>");
  const f2 = addObj("<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold /Encoding /WinAnsiEncoding >>");
  const f3 = addObj("<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Oblique /Encoding /WinAnsiEncoding >>");
  const f4 = addObj("<< /Type /Font /Subtype /Type1 /BaseFont /Courier /Encoding /WinAnsiEncoding >>");
  const f5 = addObj("<< /Type /Font /Subtype /Type1 /BaseFont /Courier-Bold /Encoding /WinAnsiEncoding >>");

  const makeStreamObj = (dictEntries: string, rawStreamBytes: Uint8Array): number => {
    const head = encoder.encode(`<< ${dictEntries} /Length ${rawStreamBytes.length} >>\nstream\n`);
    const tail = encoder.encode("\nendstream");
    const combined = new Uint8Array(head.length + rawStreamBytes.length + tail.length);
    combined.set(head, 0);
    combined.set(rawStreamBytes, head.length);
    combined.set(tail, head.length + rawStreamBytes.length);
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

  const pageObjIds: number[] = [];
  for (const pageOps of pages) {
    const rawContent = encoder.encode(pageOps.join("\n"));
    const compressed = deflateSync(rawContent);
    const streamBytes = new Uint8Array(compressed.buffer, compressed.byteOffset, compressed.byteLength);
    const contentId = makeStreamObj("/Filter /FlateDecode", streamBytes);
    const pageId = addObj(
      `<< /Type /Page /Parent 2 0 R /MediaBox [0 0 ${fmt(A4_WIDTH)} ${fmt(A4_HEIGHT)}] /Resources ${resourcesDict} /Contents ${contentId} 0 R >>`,
    );
    pageObjIds.push(pageId);
  }

  objects[0] = encoder.encode("<< /Type /Catalog /Pages 2 0 R >>");
  objects[1] = encoder.encode(
    `<< /Type /Pages /Kids [${pageObjIds.map((id) => `${id} 0 R`).join(" ")}] /Count ${pageObjIds.length} >>`,
  );

  // Write final PDF file with byte-accurate xref table
  const chunks: Uint8Array[] = [];
  const offsets: number[] = [];
  const header = encoder.encode("%PDF-1.4\n%\xE2\xE3\xCF\xD3\n");
  chunks.push(header);
  let bytePos = header.length;

  for (let i = 0; i < objects.length; i++) {
    offsets.push(bytePos);
    const prefix = encoder.encode(`${i + 1} 0 obj\n`);
    const suffix = encoder.encode("\nendobj\n");
    chunks.push(prefix, objects[i], suffix);
    bytePos += prefix.length + objects[i].length + suffix.length;
  }

  const xrefOffset = bytePos;
  const xrefLines = [`xref`, `0 ${objects.length + 1}`, `0000000000 65535 f `];
  for (const off of offsets) {
    xrefLines.push(`${String(off).padStart(10, "0")} 00000 n `);
  }
  const trailer = [
    ...xrefLines,
    "trailer",
    `<< /Size ${objects.length + 1} /Root 1 0 R >>`,
    "startxref",
    String(xrefOffset),
    "%%EOF\n",
  ].join("\n");
  chunks.push(encoder.encode(trailer));

  const totalLen = chunks.reduce((s, c) => s + c.length, 0);
  const output = new Uint8Array(totalLen);
  let pos = 0;
  for (const c of chunks) {
    output.set(c, pos);
    pos += c.length;
  }
  return output;
}
