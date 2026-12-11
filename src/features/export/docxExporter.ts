import { ExportNative, type NativeDocxImageInput } from "commahash-native";
import { CsvSheet } from "../../lib/csv";
import type { DocumentKind } from "../../lib/files";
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

/**
 * Generates a spec-compliant Office Open XML (`.docx`) archive for Markdown, MDX, or CSV documents.
 * All Markdown/CSV `word/document.xml` generation runs natively in Rust (zero QuickJS block AST marshaling).
 */
export async function generateDocxBytes(options: ExportOptions): Promise<Uint8Array> {
  const mediaFiles: { rId: string; fileName: string; ext: string; mime: string; image: LoadedRasterImage }[] = [];
  const hyperlinks: { rId: string; url: string }[] = [];
  let relCounter = 3; // rId1 = styles, rId2 = header, rId3 = footer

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
    const imageRefs = ExportNative.extractMarkdownImageRefs(
      options.content,
      options.includeFrontmatter,
    );
    const seenSrc = new Set<string>();
    const nativeImages: NativeDocxImageInput[] = [];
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
      const rId = `rId${++relCounter}`;
      const picId = mediaFiles.length + 1;
      const fileName = `image${picId}.${img.ext}`;
      mediaFiles.push({ rId, fileName, ext: img.ext, mime: img.mime, image: img });
      nativeImages.push({
        src,
        rId,
        fileName,
        picId,
        imgWidth: img.width,
        imgHeight: img.height,
      });
    }

    const rendered = ExportNative.renderMarkdownDocxXml(
      options.content,
      options.marginMm,
      options.showHeader,
      options.showFooter,
      options.includeFrontmatter,
      nativeImages,
      relCounter,
    );
    documentXml = rendered.documentXml;
    for (let i = 0; i < rendered.hyperlinks.length; i++) {
      hyperlinks.push(rendered.hyperlinks[i]);
    }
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
