import { CsvSheet } from "../../lib/csv";
import type { DocumentKind } from "../../lib/files";
import { parseMarkdownBlocks, resolveCalloutSpec, type ExportBlock, type InlineRun } from "../../lib/obsidian";
import { loadRasterImageForExport, type LoadedRasterImage } from "./imageBytes";
import { buildZipArchive, type ZipEntryInput } from "./zipBuilder";

export interface ExportOptions {
  title: string;
  kind: DocumentKind;
  content: string;
  docPath: string | null;
  vaultRoot: string | null;
  vaultAssets?: Map<string, string>;
  marginMm: number;
  showHeader: boolean;
  showFooter: boolean;
  includeFrontmatter: boolean;
  /** Optional live native Rust CsvSheet (avoids re-parsing or copying rows for CSV exports). */
  csvSheet?: CsvSheet | null;
}

const RE_XML_SPECIAL = /[&<>"']/;
const RE_XML_REPLACE = /[&<>"']/g;
const XML_ENTITY_MAP: Record<string, string> = {
  "&": "&amp;",
  "<": "&lt;",
  ">": "&gt;",
  '"': "&quot;",
  "'": "&apos;",
};

function xmlEscape(text: string): string {
  if (!RE_XML_SPECIAL.test(text)) return text;
  return text.replace(RE_XML_REPLACE, (ch) => XML_ENTITY_MAP[ch] ?? ch);
}

const RE_EXTERNAL_LINK = /^https?:|^mailto:/i;

function mmToTwips(mm: number): number {
  return Math.round((mm / 25.4) * 1440);
}

const yieldTick = () => new Promise<void>((r) => setTimeout(r, 0));

const CALLOUT_HEX: Record<string, { fill: string; border: string; title: string }> = {
  info: { fill: "EFF5FC", border: "1D63B8", title: "1D63B8" },
  tip: { fill: "ECF8F6", border: "0D7A6F", title: "0D7A6F" },
  success: { fill: "EDF8F0", border: "1A7F37", title: "1A7F37" },
  warning: { fill: "FDF6E7", border: "9A6700", title: "9A6700" },
  danger: { fill: "FDF0F0", border: "C82829", title: "C82829" },
  example: { fill: "F5F0FC", border: "6E40C9", title: "6E40C9" },
  quote: { fill: "F3F5F8", border: "596273", title: "596273" },
};

const TBL_BORDERS_XML =
  '<w:tblBorders><w:top w:val="single" w:sz="4" w:space="0" w:color="D4D9E2"/><w:bottom w:val="single" w:sz="4" w:space="0" w:color="D4D9E2"/><w:left w:val="single" w:sz="4" w:space="0" w:color="D4D9E2"/><w:right w:val="single" w:sz="4" w:space="0" w:color="D4D9E2"/><w:insideH w:val="single" w:sz="4" w:space="0" w:color="E2E5EC"/><w:insideV w:val="single" w:sz="4" w:space="0" w:color="E2E5EC"/></w:tblBorders>';

/**
 * Generates a spec-compliant Office Open XML (`.docx`) archive for Markdown, MDX, or CSV documents.
 * Preserves headings, inline formatting, links, lists, Obsidian callouts, code blocks, tables,
 * embedded PNG/JPEG images, A4 page layout, running header, and page numbering.
 */
export async function generateDocxBytes(options: ExportOptions): Promise<Uint8Array> {
  const mediaFiles: { rId: string; fileName: string; ext: string; mime: string; image: LoadedRasterImage }[] = [];
  const hyperlinks: { rId: string; url: string }[] = [];
  let relCounter = 3; // rId1 = styles, rId2 = header/footer

  let documentXml = "";

  if (options.kind === "csv") {
    const ownedSheet = options.csvSheet ? null : new CsvSheet(options.content, null, options.docPath);
    try {
      const sheet = options.csvSheet ?? ownedSheet!;
      documentXml = sheet.renderDocxDocumentXml(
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

  const allocLinkRel = (url: string): string => {
    const rId = `rId${++relCounter}`;
    hyperlinks.push({ rId, url });
    return rId;
  };

  const renderRuns = (runs: InlineRun[]): string => {
    const n = runs.length;
    if (n === 1) {
      const run = runs[0];
      if (!run.bold && !run.italic && !run.strike && !run.highlight && !run.code && !run.link) {
        return `<w:r><w:t xml:space="preserve">${xmlEscape(run.text)}</w:t></w:r>`;
      }
    }
    const parts = new Array<string>(n);
    for (let i = 0; i < n; i++) {
      const run = runs[i];
      let pr = "";
      if (run.bold) pr += "<w:b/>";
      if (run.italic) pr += "<w:i/>";
      if (run.strike) pr += "<w:strike/>";
      if (run.highlight) pr += '<w:shd w:val="clear" w:color="auto" w:fill="FEF08A"/>';
      if (run.code) {
        pr += '<w:rFonts w:ascii="Consolas" w:hAnsi="Consolas"/><w:sz w:val="19"/><w:shd w:val="clear" w:color="auto" w:fill="F1F5F9"/>';
      }
      if (run.link && RE_EXTERNAL_LINK.test(run.link)) {
        pr += '<w:color w:val="1D4ED8"/><w:u w:val="single"/>';
        const rId = allocLinkRel(run.link);
        parts[i] = `<w:hyperlink r:id="${rId}"><w:r><w:rPr>${pr}</w:rPr><w:t xml:space="preserve">${xmlEscape(run.text)}</w:t></w:r></w:hyperlink>`;
        continue;
      }
      if (run.link) pr += '<w:color w:val="1D4ED8"/>';
      parts[i] = pr
        ? `<w:r><w:rPr>${pr}</w:rPr><w:t xml:space="preserve">${xmlEscape(run.text)}</w:t></w:r>`
        : `<w:r><w:t xml:space="preserve">${xmlEscape(run.text)}</w:t></w:r>`;
    }
    return parts.join("");
  };

  const renderTableXmlAsync = async (
    headers: string[],
    rows: string[][],
    alignments: ("left" | "center" | "right")[],
  ): Promise<string> => {
    const colCount = Math.max(1, headers.length);
    const usableTwips = 11906 - mmToTwips(options.marginMm) * 2;
    const colWidth = Math.max(800, Math.floor(usableTwips / colCount));

    // Precompute cell open/close templates once per column (eliminates O(R*C) template rebuilds)
    const hdrCellOpen = new Array<string>(colCount);
    const bodyCellOpen = new Array<string>(colCount);
    const cellClose = "</w:t></w:r></w:p></w:tc>";
    const tcMar = `<w:tcW w:w="${colWidth}" w:type="dxa"/>`;
    const tcPad = '<w:tcMar><w:top w:w="90" w:type="dxa"/><w:bottom w:w="90" w:type="dxa"/><w:left w:w="120" w:type="dxa"/><w:right w:w="120" w:type="dxa"/></w:tcMar>';

    for (let c = 0; c < colCount; c++) {
      const align = alignments[c] ?? "left";
      const jc = align === "right" ? "right" : align === "center" ? "center" : "left";
      hdrCellOpen[c] =
        `<w:tc><w:tcPr>${tcMar}<w:shd w:val="clear" w:color="auto" w:fill="F4F6F9"/>${tcPad}</w:tcPr><w:p><w:pPr><w:jc w:val="${jc}"/><w:spacing w:before="0" w:after="0"/></w:pPr><w:r><w:rPr><w:b/><w:sz w:val="19"/></w:rPr><w:t xml:space="preserve">`;
      bodyCellOpen[c] =
        `<w:tc><w:tcPr>${tcMar}${tcPad}</w:tcPr><w:p><w:pPr><w:jc w:val="${jc}"/><w:spacing w:before="0" w:after="0"/></w:pPr><w:r><w:rPr><w:sz w:val="19"/></w:rPr><w:t xml:space="preserve">`;
    }

    const out: string[] = [
      `<w:tbl><w:tblPr><w:tblW w:w="${usableTwips}" w:type="dxa"/>${TBL_BORDERS_XML}</w:tblPr>`,
      "<w:tr><w:trPr><w:tblHeader/></w:trPr>",
    ];
    for (let c = 0; c < colCount; c++) {
      out.push(hdrCellOpen[c], xmlEscape(headers[c] ?? ""), cellClose);
    }
    out.push("</w:tr>");

    const rowCount = rows.length;
    for (let r = 0; r < rowCount; r++) {
      const row = rows[r];
      out.push("<w:tr>");
      for (let c = 0; c < colCount; c++) {
        const val = row[c];
        out.push(bodyCellOpen[c], val ? xmlEscape(val) : "", cellClose);
      }
      out.push("</w:tr>");
      if ((r + 1) % 600 === 0 && r + 1 < rowCount) {
        await yieldTick();
      }
    }

    out.push('</w:tbl><w:p><w:pPr><w:spacing w:before="0" w:after="120"/></w:pPr></w:p>');
    return out.join("");
  };

  const bodyParts: string[] = [];

  for (let bIdx = 0; bIdx < blocks.length; bIdx++) {
    const block = blocks[bIdx];
    switch (block.kind) {
      case "frontmatter": {
        const rows = block.properties.map((p) => [
          p.key,
          Array.isArray(p.value) ? p.value.join(", ") : String(p.value),
        ]);
        bodyParts.push(await renderTableXmlAsync(["Property", "Value"], rows, ["left", "left"]));
        break;
      }
      case "heading": {
        const level = Math.min(6, Math.max(1, block.level));
        bodyParts.push(
          `<w:p><w:pPr><w:pStyle w:val="Heading${level}"/></w:pPr>${renderRuns(block.runs)}</w:p>`,
        );
        break;
      }
      case "paragraph": {
        bodyParts.push(
          `<w:p><w:pPr><w:spacing w:before="0" w:after="140" w:line="276" w:lineRule="auto"/></w:pPr>${renderRuns(block.runs)}</w:p>`,
        );
        break;
      }
      case "blockquote": {
        const text = block.lines.join(" ");
        bodyParts.push(
          `<w:p><w:pPr><w:pBdr><w:left w:val="single" w:sz="18" w:space="12" w:color="1D4ED8"/></w:pBdr><w:shd w:val="clear" w:color="auto" w:fill="F8F9FB"/><w:ind w:left="360"/><w:spacing w:before="80" w:after="140"/></w:pPr><w:r><w:rPr><w:i/><w:color w:val="596273"/></w:rPr><w:t xml:space="preserve">${xmlEscape(text)}</w:t></w:r></w:p>`,
        );
        break;
      }
      case "callout": {
        const spec = resolveCalloutSpec(block.calloutType);
        const palette = CALLOUT_HEX[spec.tone] ?? CALLOUT_HEX.info;
        const bodyText = block.lines.join("\n");
        bodyParts.push(
          `<w:p><w:pPr><w:pBdr><w:left w:val="single" w:sz="24" w:space="12" w:color="${palette.border}"/><w:top w:val="single" w:sz="4" w:space="6" w:color="E2E5EC"/><w:right w:val="single" w:sz="4" w:space="8" w:color="E2E5EC"/><w:bottom w:val="single" w:sz="4" w:space="6" w:color="E2E5EC"/></w:pBdr><w:shd w:val="clear" w:color="auto" w:fill="${palette.fill}"/><w:ind w:left="200" w:right="120"/><w:spacing w:before="100" w:after="140"/></w:pPr><w:r><w:rPr><w:b/><w:color w:val="${palette.title}"/></w:rPr><w:t xml:space="preserve">${xmlEscape(block.title)}</w:t></w:r><w:r><w:br/></w:r><w:r><w:t xml:space="preserve">${xmlEscape(bodyText)}</w:t></w:r></w:p>`,
        );
        break;
      }
      case "code": {
        const codeLines = block.code.split("\n");
        const runs = new Array<string>(codeLines.length);
        for (let i = 0; i < codeLines.length; i++) {
          const br = i > 0 ? "<w:br/>" : "";
          runs[i] = `<w:r><w:rPr><w:rFonts w:ascii="Consolas" w:hAnsi="Consolas"/><w:sz w:val="18"/><w:color w:val="16191F"/></w:rPr>${br}<w:t xml:space="preserve">${xmlEscape(codeLines[i])}</w:t></w:r>`;
        }
        bodyParts.push(
          `<w:p><w:pPr><w:pBdr><w:top w:val="single" w:sz="4" w:space="6" w:color="E2E5EC"/><w:bottom w:val="single" w:sz="4" w:space="6" w:color="E2E5EC"/><w:left w:val="single" w:sz="4" w:space="8" w:color="E2E5EC"/><w:right w:val="single" w:sz="4" w:space="8" w:color="E2E5EC"/></w:pBdr><w:shd w:val="clear" w:color="auto" w:fill="F6F8FA"/><w:spacing w:before="80" w:after="140" w:line="240" w:lineRule="auto"/></w:pPr>${runs.join("")}</w:p>`,
        );
        break;
      }
      case "list": {
        const items = block.items;
        for (let idx = 0; idx < items.length; idx++) {
          const item = items[idx];
          const indent = 360 + item.indent * 320;
          const bullet =
            item.checked !== undefined
              ? item.checked
                ? "☑ "
                : "☐ "
              : block.ordered
                ? `${idx + 1}. `
                : "• ";
          bodyParts.push(
            `<w:p><w:pPr><w:ind w:left="${indent}" w:hanging="240"/><w:spacing w:before="0" w:after="80"/></w:pPr><w:r><w:t xml:space="preserve">${bullet}</w:t></w:r>${renderRuns(item.runs)}</w:p>`,
          );
        }
        break;
      }
      case "table": {
        bodyParts.push(await renderTableXmlAsync(block.headers, block.rows, block.alignments));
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
          const rId = `rId${++relCounter}`;
          const fileName = `image${mediaFiles.length + 1}.${img.ext}`;
          mediaFiles.push({ rId, fileName, ext: img.ext, mime: img.mime, image: img });
          const maxPt = 440;
          const targetPt = Math.min(maxPt, block.width ?? Math.min(maxPt, img.width * 0.75));
          const scale = targetPt / img.width;
          const cx = Math.round(targetPt * 12700);
          const cy = Math.round(img.height * scale * 12700);
          const picId = mediaFiles.length;
          bodyParts.push(
            `<w:p><w:pPr><w:spacing w:before="80" w:after="120"/></w:pPr><w:r><w:drawing><wp:inline distT="0" distB="0" distL="0" distR="0" xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing"><wp:extent cx="${cx}" cy="${cy}"/><wp:docPr id="${picId}" name="${xmlEscape(block.alt || fileName)}"/><a:graphic xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/picture"><pic:pic xmlns:pic="http://schemas.openxmlformats.org/drawingml/2006/picture"><pic:nvPicPr><pic:cNvPr id="${picId}" name="${xmlEscape(fileName)}"/><pic:cNvPicPr/></pic:nvPicPr><pic:blipFill><a:blip r:embed="${rId}"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill><pic:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="${cx}" cy="${cy}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></pic:spPr></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p>`,
          );
        } else {
          bodyParts.push(
            `<w:p><w:r><w:rPr><w:i/><w:color w:val="596273"/></w:rPr><w:t>[Image: ${xmlEscape(block.alt || block.src)}]</w:t></w:r></w:p>`,
          );
        }
        break;
      }
      case "rule": {
        bodyParts.push(
          '<w:p><w:pPr><w:pBdr><w:bottom w:val="single" w:sz="6" w:space="1" w:color="D4D9E2"/></w:pBdr><w:spacing w:before="80" w:after="160"/></w:pPr></w:p>',
        );
        break;
      }
      case "pagebreak": {
        bodyParts.push('<w:p><w:r><w:br w:type="page"/></w:r></w:p>');
        break;
      }
    }
    if ((bIdx + 1) % 300 === 0 && bIdx + 1 < blocks.length) {
      await yieldTick();
    }
  }

  const marginTwips = mmToTwips(options.marginMm);
  const headerRef = options.showHeader
    ? '<w:headerReference w:type="default" r:id="rId2"/>'
    : "";
  const footerRef = options.showFooter
    ? '<w:footerReference w:type="default" r:id="rId3"/>'
    : "";

  documentXml = `<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
  <w:body>
    ${bodyParts.join("\n    ")}
    <w:sectPr>
      ${headerRef}
      ${footerRef}
      <w:pgSz w:w="11906" w:h="16838"/>
      <w:pgMar w:top="${marginTwips}" w:right="${marginTwips}" w:bottom="${marginTwips}" w:left="${marginTwips}" w:header="708" w:footer="708" w:gutter="0"/>
    </w:sectPr>
  </w:body>
</w:document>`;
  }

  const stylesXml = `<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:docDefaults>
    <w:rPrDefault>
      <w:rPr>
        <w:rFonts w:ascii="Segoe UI" w:hAnsi="Segoe UI" w:cs="Segoe UI"/>
        <w:sz w:val="21"/>
        <w:color w:val="16191F"/>
      </w:rPr>
    </w:rPrDefault>
  </w:docDefaults>
  <w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/></w:style>
  <w:style w:type="paragraph" w:styleId="Heading1"><w:name w:val="heading 1"/><w:pPr><w:spacing w:before="240" w:after="120"/><w:keepNext/></w:pPr><w:rPr><w:b/><w:sz w:val="36"/><w:color w:val="16191F"/></w:rPr></w:style>
  <w:style w:type="paragraph" w:styleId="Heading2"><w:name w:val="heading 2"/><w:pPr><w:spacing w:before="220" w:after="100"/><w:keepNext/></w:pPr><w:rPr><w:b/><w:sz w:val="28"/><w:color w:val="16191F"/></w:rPr></w:style>
  <w:style w:type="paragraph" w:styleId="Heading3"><w:name w:val="heading 3"/><w:pPr><w:spacing w:before="180" w:after="80"/><w:keepNext/></w:pPr><w:rPr><w:b/><w:sz w:val="24"/><w:color w:val="1D4ED8"/></w:rPr></w:style>
  <w:style w:type="paragraph" w:styleId="Heading4"><w:name w:val="heading 4"/><w:pPr><w:spacing w:before="140" w:after="60"/></w:pPr><w:rPr><w:b/><w:sz w:val="22"/><w:color w:val="16191F"/></w:rPr></w:style>
  <w:style w:type="paragraph" w:styleId="Heading5"><w:name w:val="heading 5"/><w:rPr><w:b/><w:sz w:val="21"/></w:rPr></w:style>
  <w:style w:type="paragraph" w:styleId="Heading6"><w:name w:val="heading 6"/><w:rPr><w:b/><w:sz w:val="20"/><w:color w:val="596273"/></w:rPr></w:style>
</w:styles>`;

  const headerXml = `<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:hdr xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:p><w:pPr><w:jc w:val="left"/><w:pBdr><w:bottom w:val="single" w:sz="4" w:space="4" w:color="E2E5EC"/></w:pBdr></w:pPr><w:r><w:rPr><w:sz w:val="17"/><w:color w:val="596273"/></w:rPr><w:t>${xmlEscape(options.title)}</w:t></w:r></w:p>
</w:hdr>`;

  const footerXml = `<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:ftr xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:p><w:pPr><w:jc w:val="right"/><w:pBdr><w:top w:val="single" w:sz="4" w:space="4" w:color="E2E5EC"/></w:pBdr></w:pPr><w:r><w:rPr><w:sz w:val="17"/><w:color w:val="596273"/></w:rPr><w:t xml:space="preserve">CommaHash · Page </w:t></w:r><w:r><w:rPr><w:sz w:val="17"/><w:color w:val="596273"/></w:rPr><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> PAGE </w:instrText></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r><w:r><w:rPr><w:sz w:val="17"/><w:color w:val="596273"/></w:rPr><w:t xml:space="preserve"> of </w:t></w:r><w:r><w:rPr><w:sz w:val="17"/><w:color w:val="596273"/></w:rPr><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> NUMPAGES </w:instrText></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r></w:p>
</w:ftr>`;

  const docRels: string[] = [
    '<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/>',
  ];
  if (options.showHeader) {
    docRels.push(
      '<Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/header" Target="header1.xml"/>',
    );
  }
  if (options.showFooter) {
    docRels.push(
      '<Relationship Id="rId3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/footer" Target="footer1.xml"/>',
    );
  }
  for (const link of hyperlinks) {
    docRels.push(
      `<Relationship Id="${link.rId}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink" Target="${xmlEscape(link.url)}" TargetMode="External"/>`,
    );
  }
  for (const media of mediaFiles) {
    docRels.push(
      `<Relationship Id="${media.rId}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="media/${media.fileName}"/>`,
    );
  }

  const docRelsXml = `<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  ${docRels.join("\n  ")}
</Relationships>`;

  const rootRelsXml = `<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/>
</Relationships>`;

  const contentTypeDefaults = [
    '<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>',
    '<Default Extension="xml" ContentType="application/xml"/>',
    '<Default Extension="png" ContentType="image/png"/>',
    '<Default Extension="jpg" ContentType="image/jpeg"/>',
  ];
  const contentTypeOverrides = [
    '<Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>',
    '<Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/>',
  ];
  if (options.showHeader) {
    contentTypeOverrides.push(
      '<Override PartName="/word/header1.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.header+xml"/>',
    );
  }
  if (options.showFooter) {
    contentTypeOverrides.push(
      '<Override PartName="/word/footer1.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.footer+xml"/>',
    );
  }

  const contentTypesXml = `<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  ${contentTypeDefaults.join("\n  ")}
  ${contentTypeOverrides.join("\n  ")}
</Types>`;

  const entries: ZipEntryInput[] = [
    { name: "[Content_Types].xml", data: contentTypesXml },
    { name: "_rels/.rels", data: rootRelsXml },
    { name: "word/document.xml", data: documentXml },
    { name: "word/styles.xml", data: stylesXml },
    { name: "word/_rels/document.xml.rels", data: docRelsXml },
  ];
  if (options.showHeader) entries.push({ name: "word/header1.xml", data: headerXml });
  if (options.showFooter) entries.push({ name: "word/footer1.xml", data: footerXml });
  for (const media of mediaFiles) {
    entries.push({ name: `word/media/${media.fileName}`, data: media.image.bytes });
  }

  return buildZipArchive(entries);
}
