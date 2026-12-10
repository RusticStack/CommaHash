import { deflateSync } from "zlib";
import { CsvSheet } from "../../lib/csv";
import { parseMarkdownBlocks, resolveCalloutSpec, type ExportBlock } from "../../lib/obsidian";
import type { ExportOptions } from "./docxExporter";
import { loadRasterImageForExport, preparePngForPdfAsync, type LoadedRasterImage } from "./imageBytes";

const A4_WIDTH = 595.28;
const A4_HEIGHT = 841.89;
const SHARED_ENCODER = new TextEncoder();
const yieldTick = () => new Promise<void>((r) => setTimeout(r, 0));

type PdfFontKey = "F1" | "F2" | "F3" | "F4" | "F5";
// F1 = Helvetica, F2 = Helvetica-Bold, F3 = Helvetica-Oblique, F4 = Courier, F5 = Courier-Bold

interface PdfColorOps {
  rg: string;
  RG: string;
}

function makeColor(r: number, g: number, b: number): PdfColorOps {
  const s = `${r} ${g} ${b}`;
  return { rg: `${s} rg`, RG: `${s} RG` };
}

const COLORS: Record<string, PdfColorOps> = {
  ink: makeColor(0.09, 0.1, 0.12),
  muted: makeColor(0.35, 0.38, 0.45),
  border: makeColor(0.86, 0.88, 0.91),
  card: makeColor(0.96, 0.97, 0.98),
  codeBg: makeColor(0.96, 0.97, 0.98),
  primary: makeColor(0.11, 0.31, 0.85),
  info: makeColor(0.11, 0.39, 0.72),
  infoSoft: makeColor(0.94, 0.96, 0.99),
  tip: makeColor(0.05, 0.48, 0.44),
  tipSoft: makeColor(0.93, 0.97, 0.96),
  success: makeColor(0.1, 0.5, 0.22),
  successSoft: makeColor(0.93, 0.97, 0.94),
  warning: makeColor(0.6, 0.4, 0),
  warningSoft: makeColor(0.99, 0.96, 0.91),
  danger: makeColor(0.78, 0.16, 0.16),
  dangerSoft: makeColor(0.99, 0.94, 0.94),
  example: makeColor(0.43, 0.25, 0.79),
  exampleSoft: makeColor(0.96, 0.94, 0.99),
  quote: makeColor(0.35, 0.38, 0.45),
  quoteSoft: makeColor(0.95, 0.96, 0.97),
};

// Precomputed 128-entry ASCII width lookup table for proportional Helvetica (O(1) per char, zero .includes())
const HELV_WIDTH_LUT = new Float32Array(128);
(() => {
  HELV_WIDTH_LUT.fill(0.54);
  for (let c = 65; c <= 90; c++) HELV_WIDTH_LUT[c] = 0.66; // A-Z
  const narrow = "ilI1.,:;!|'` ";
  for (let i = 0; i < narrow.length; i++) HELV_WIDTH_LUT[narrow.charCodeAt(i)] = 0.28;
  const med = "fjrt()-[]";
  for (let i = 0; i < med.length; i++) HELV_WIDTH_LUT[med.charCodeAt(i)] = 0.35;
  const wide = "mwMW@#%&";
  for (let i = 0; i < wide.length; i++) HELV_WIDTH_LUT[wide.charCodeAt(i)] = 0.82;
})();

function fmt(n: number): string {
  const rounded = Math.round(n * 100);
  if (rounded % 100 === 0) return String(rounded / 100);
  return (rounded / 100).toFixed(2);
}

/**
 * Sanitizes UTF-8 text into WinAnsi-safe PDF literal text with an O(N) ASCII fast path
 * (zero regexes and zero allocations for clean printable ASCII).
 */
function pdfText(input: string): string {
  const len = input.length;
  let needsTransform = false;
  for (let i = 0; i < len; i++) {
    const c = input.charCodeAt(i);
    if (c < 32 || c > 126 || c === 40 || c === 41 || c === 92) {
      needsTransform = true;
      break;
    }
  }
  if (!needsTransform) return input;

  let out = "";
  let segStart = 0;
  for (let i = 0; i < len; i++) {
    const c = input.charCodeAt(i);
    if (c >= 32 && c <= 126 && c !== 40 && c !== 41 && c !== 92) continue;
    if (i > segStart) out += input.slice(segStart, i);
    if (c === 92) out += "\\\\";
    else if (c === 40) out += "\\(";
    else if (c === 41) out += "\\)";
    else if (c === 0x2018 || c === 0x2019) out += "'";
    else if (c === 0x201c || c === 0x201d) out += '"';
    else if (c === 0x2014) out += " -- ";
    else if (c === 0x2013) out += "-";
    else if (c === 0x2026) out += "...";
    else if (c === 0x2022) out += "*";
    else if (c === 0x00b7) out += " | ";
    else if (c === 0x2611) out += "[x]";
    else if (c === 0x2610) out += "[ ]";
    else if (c === 0x2713) out += "v";
    else if (c >= 0xa0 && c <= 0xff) out += input[i];
    else out += "?";
    segStart = i + 1;
  }
  if (segStart < len) out += input.slice(segStart);
  return out;
}

/** O(N) glyph width estimation using precomputed Float32Array LUT. */
function measureWidth(text: string, font: PdfFontKey, size: number): number {
  const len = text.length;
  if (len === 0) return 0;
  if (font === "F4" || font === "F5") {
    return len * size * 0.6;
  }
  const scale = font === "F2" ? size * 1.05 : size;
  let units = 0;
  for (let i = 0; i < len; i++) {
    const c = text.charCodeAt(i);
    units += c < 128 ? HELV_WIDTH_LUT[c] : 0.54;
  }
  return units * scale;
}

/** O(W) single-pass word wrapper tracking accumulated line width incrementally. */
function wrapText(text: string, maxWidth: number, font: PdfFontKey, size: number): string[] {
  const len = text.length;
  if (len === 0) return [""];
  const spaceW = measureWidth(" ", font, size);
  const lines: string[] = [];
  let lineWords: string[] = [];
  let lineW = 0;

  let i = 0;
  while (i < len) {
    while (i < len && text.charCodeAt(i) <= 32) i++;
    if (i >= len) break;
    const start = i;
    while (i < len && text.charCodeAt(i) > 32) i++;
    const word = text.slice(start, i);
    const wordW = measureWidth(word, font, size);

    if (lineWords.length === 0) {
      lineWords.push(word);
      lineW = wordW;
    } else if (lineW + spaceW + wordW <= maxWidth) {
      lineWords.push(word);
      lineW += spaceW + wordW;
    } else {
      lines.push(lineWords.join(" "));
      lineWords = [word];
      lineW = wordW;
    }
  }
  if (lineWords.length > 0) lines.push(lineWords.join(" "));
  return lines.length > 0 ? lines : [""];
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
    const blocks: ExportBlock[] = parseMarkdownBlocks(options.content, {
      includeFrontmatter: options.includeFrontmatter,
    });

    const pages: string[][] = [[]];
    let cursorY = topY;
    let activePage = pages[0];

  const startNewPage = () => {
    activePage = [];
    pages.push(activePage);
    cursorY = topY;
  };
  const ensureSpace = (needed: number) => {
    if (cursorY - needed < bottomY && activePage.length > 0) {
      startNewPage();
    }
  };

  const drawRect = (
    x: number,
    yBottom: number,
    w: number,
    h: number,
    fill?: PdfColorOps,
    stroke?: PdfColorOps,
    lineWidth = 0.6,
  ) => {
    let s = "q\n";
    if (fill) s += `${fill.rg}\n`;
    if (stroke) s += `${fmt(lineWidth)} w\n${stroke.RG}\n`;
    s += `${fmt(x)} ${fmt(yBottom)} ${fmt(w)} ${fmt(h)} re\n${fill && stroke ? "B" : fill ? "f" : "S"}\nQ`;
    activePage.push(s);
  };

  const drawLine = (x1: number, y1: number, x2: number, y2: number, stroke: PdfColorOps, width = 0.6) => {
    activePage.push(
      `q\n${fmt(width)} w\n${stroke.RG}\n${fmt(x1)} ${fmt(y1)} m ${fmt(x2)} ${fmt(y2)} l S\nQ`,
    );
  };

  const drawTextLine = (
    text: string,
    x: number,
    yBaseline: number,
    font: PdfFontKey,
    size: number,
    color: PdfColorOps,
  ) => {
    activePage.push(
      `BT\n/${font} ${fmt(size)} Tf\n${color.rg}\n1 0 0 1 ${fmt(x)} ${fmt(yBaseline)} Tm\n(${pdfText(text)}) Tj\nET`,
    );
  };

  const renderTableAsync = async (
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
    const fontSizeStr = fmt(fontSize);
    const maxChars = Math.max(3, Math.floor((colW - cellPadX * 2) / (fontSize * 0.55)));
    const marginStr = fmt(marginPt);
    const widthStr = fmt(contentWidth);

    // Precompute column coordinates & alignment codes once
    const colX = new Float64Array(colCount);
    const colXStr = new Array<string>(colCount);
    const colAlign = new Uint8Array(colCount); // 0=left, 1=center, 2=right
    for (let c = 0; c < colCount; c++) {
      colX[c] = marginPt + c * colW;
      colXStr[c] = fmt(colX[c]);
      const a = alignments[c];
      colAlign[c] = a === "right" ? 2 : a === "center" ? 1 : 0;
    }

    const drawHeaderRow = () => {
      ensureSpace(headerH + rowH);
      const yTop = cursorY;
      const yBot = yTop - headerH;
      const yTopStr = fmt(yTop);
      const yBotStr = fmt(yBot);
      const yTextStr = fmt(yTop - 14.5);

      // Single batched path for header box + vertical dividers
      let ops = `q\n${COLORS.card.rg}\n0.5 w\n${COLORS.border.RG}\n${marginStr} ${yBotStr} ${widthStr} ${headerH} re B\n`;
      for (let c = 1; c < colCount; c++) {
        ops += `${colXStr[c]} ${yTopStr} m ${colXStr[c]} ${yBotStr} l `;
      }
      if (colCount > 1) ops += "S\n";
      ops += `Q\nBT\n/F2 ${fontSizeStr} Tf\n${COLORS.ink.rg}\n`;

      for (let c = 0; c < colCount; c++) {
        const label = headers[c] ?? "";
        const clipped = label.length > maxChars ? `${label.slice(0, maxChars - 1)}...` : label;
        const align = colAlign[c];
        let tx = colX[c] + cellPadX;
        if (align !== 0) {
          const textW = measureWidth(clipped, "F2", fontSize);
          tx = align === 2 ? colX[c] + colW - cellPadX - textW : colX[c] + (colW - textW) / 2;
          if (tx < colX[c] + cellPadX) tx = colX[c] + cellPadX;
        }
        ops += `1 0 0 1 ${fmt(tx)} ${yTextStr} Tm (${pdfText(clipped)}) Tj\n`;
      }
      ops += "ET";
      activePage.push(ops);
      cursorY -= headerH;
    };

    drawHeaderRow();

    const rowCount = rows.length;
    for (let rIdx = 0; rIdx < rowCount; rIdx++) {
      if (cursorY - rowH < bottomY) {
        startNewPage();
        drawHeaderRow();
      }
      const row = rows[rIdx];
      const yTop = cursorY;
      const yBot = yTop - rowH;
      const yTopStr = fmt(yTop);
      const yBotStr = fmt(yBot);
      const yTextStr = fmt(yTop - 13);

      // Batch row rect + all column dividers + all cell text into ONE compact PDF stream entry
      let ops =
        rIdx % 2 === 1
          ? `q\n${COLORS.card.rg}\n0.4 w\n${COLORS.border.RG}\n${marginStr} ${yBotStr} ${widthStr} ${rowH} re B\n`
          : `q\n0.4 w\n${COLORS.border.RG}\n${marginStr} ${yBotStr} ${widthStr} ${rowH} re S\n`;
      for (let c = 1; c < colCount; c++) {
        ops += `${colXStr[c]} ${yTopStr} m ${colXStr[c]} ${yBotStr} l `;
      }
      if (colCount > 1) ops += "S\n";
      ops += `Q\nBT\n/F1 ${fontSizeStr} Tf\n${COLORS.ink.rg}\n`;

      for (let c = 0; c < colCount; c++) {
        const val = row[c];
        if (!val) continue;
        const clipped = val.length > maxChars ? `${val.slice(0, maxChars - 1)}...` : val;
        const align = colAlign[c];
        let tx = colX[c] + cellPadX;
        if (align !== 0) {
          const textW = measureWidth(clipped, "F1", fontSize);
          tx = align === 2 ? colX[c] + colW - cellPadX - textW : colX[c] + (colW - textW) / 2;
          if (tx < colX[c] + cellPadX) tx = colX[c] + cellPadX;
        }
        ops += `1 0 0 1 ${fmt(tx)} ${yTextStr} Tm (${pdfText(clipped)}) Tj\n`;
      }
      ops += "ET";
      activePage.push(ops);
      cursorY -= rowH;

      if ((rIdx + 1) % 300 === 0 && rIdx + 1 < rowCount) {
        await yieldTick();
      }
    }
    cursorY -= 10;
  };

  // Layout all document blocks across A4 pages
  for (let bIdx = 0; bIdx < blocks.length; bIdx++) {
    const block = blocks[bIdx];
    switch (block.kind) {
      case "frontmatter": {
        const rows = block.properties.map((p) => [
          p.key,
          Array.isArray(p.value) ? p.value.join(", ") : String(p.value),
        ]);
        await renderTableAsync(["Property", "Value"], rows, ["left", "left"]);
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
        for (let i = 0; i < lines.length; i++) {
          drawTextLine(lines[i], marginPt, cursorY - size, "F2", size, color);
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
        for (let i = 0; i < lines.length; i++) {
          ensureSpace(leading);
          drawTextLine(lines[i], marginPt, cursorY - size, font, size, COLORS.ink);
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
        for (let i = 0; i < lines.length; i++) {
          drawTextLine(lines[i], marginPt + 12, y - size, "F3", size, COLORS.muted);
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
        for (let i = 0; i < block.lines.length; i++) {
          const w = wrapText(block.lines[i], contentWidth - 24, "F1", size);
          for (let k = 0; k < w.length; k++) wrappedBody.push(w[k]);
        }
        const boxH = 22 + Math.max(1, wrappedBody.length) * leading + 10;
        ensureSpace(boxH + 10);
        drawRect(marginPt, cursorY - boxH, contentWidth, boxH, soft, COLORS.border, 0.5);
        drawRect(marginPt, cursorY - boxH, 3.5, boxH, accent);
        drawTextLine(block.title, marginPt + 12, cursorY - 15, "F2", 10, accent);
        let y = cursorY - 24;
        for (let i = 0; i < wrappedBody.length; i++) {
          drawTextLine(wrappedBody[i], marginPt + 12, y - size, "F1", size, COLORS.ink);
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
        const rawLines = block.code.split("\n");
        for (let r = 0; r < rawLines.length; r++) {
          const rawLine = rawLines[r];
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
        for (let i = 0; i < wrapped.length; i++) {
          if (y - leading < bottomY) {
            startNewPage();
            y = cursorY - 8;
          }
          drawTextLine(wrapped[i], marginPt + 10, y - size, "F4", size, COLORS.ink);
          y -= leading;
        }
        cursorY = y - 10;
        break;
      }
      case "list": {
        const size = 10.2;
        const leading = 15;
        for (let idx = 0; idx < block.items.length; idx++) {
          const item = block.items[idx];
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
          for (let lIdx = 0; lIdx < lines.length; lIdx++) {
            ensureSpace(leading);
            if (lIdx === 0) {
              drawTextLine(marker, marginPt + indent - 10, cursorY - size, "F2", size, COLORS.muted);
            }
            drawTextLine(lines[lIdx], marginPt + indent + 10, cursorY - size, "F1", size, COLORS.ink);
            cursorY -= leading;
          }
          cursorY -= 2;
        }
        cursorY -= 6;
        break;
      }
      case "table": {
        await renderTableAsync(block.headers, block.rows, block.alignments);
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
          activePage.push(`q\n${fmt(drawW)} 0 0 ${fmt(drawH)} ${fmt(marginPt)} ${fmt(yBottom)} cm\n/${name} Do\nQ`);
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
        if (activePage.length > 0) startNewPage();
        break;
      }
    }
    if ((bIdx + 1) % 250 === 0 && bIdx + 1 < blocks.length) {
      await yieldTick();
    }
  }

  // Stamp running header and footer across all pages with total page count
  const totalPages = pages.length;
  const escapedTitle = pdfText(options.title);
  const headerY = A4_HEIGHT - marginPt - 8;
  const headerStream = options.showHeader
    ? `BT\n/F1 8.5 Tf\n${COLORS.muted.rg}\n1 0 0 1 ${fmt(marginPt)} ${fmt(headerY)} Tm\n(${escapedTitle}) Tj\nET\nq\n0.5 w\n${COLORS.border.RG}\n${fmt(marginPt)} ${fmt(headerY - 6)} m ${fmt(A4_WIDTH - marginPt)} ${fmt(headerY - 6)} l S\nQ`
    : "";
  const footerY = marginPt + 4;
  const footerPrefix = options.showFooter
    ? `q\n0.5 w\n${COLORS.border.RG}\n${fmt(marginPt)} ${fmt(footerY + 13)} m ${fmt(A4_WIDTH - marginPt)} ${fmt(footerY + 13)} l S\nQ\nBT\n/F1 8.5 Tf\n${COLORS.muted.rg}\n1 0 0 1 ${fmt(marginPt)} ${fmt(footerY)} Tm\n(CommaHash) Tj\n`
    : "";
  const footerYStr = fmt(footerY);

  for (let p = 0; p < totalPages; p++) {
    const stream = pages[p];
    if (headerStream) stream.push(headerStream);
    if (footerPrefix) {
      const pageLabel = `Page ${p + 1} of ${totalPages}`;
      const pageLabelW = measureWidth(pageLabel, "F1", 8.5);
      stream.push(`${footerPrefix}1 0 0 1 ${fmt(A4_WIDTH - marginPt - pageLabelW)} ${footerYStr} Tm\n(${pageLabel}) Tj\nET`);
    }
  }
  pageStreams = pages.map((s) => s.join("\n"));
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
