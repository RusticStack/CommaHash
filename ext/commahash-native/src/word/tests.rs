use std::fmt::Write as _;

use serde_json::{Value, json};

use super::package::Package;
use super::*;

const DOCUMENT_HEAD: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006" xmlns:wps="http://schemas.microsoft.com/office/word/2010/wordprocessingShape" xmlns:m="http://schemas.openxmlformats.org/officeDocument/2006/math" xmlns:w14="http://schemas.microsoft.com/office/word/2010/wordml" mc:Ignorable="w14"><w:body>"#;
const SECTION: &str = r#"<w:sectPr w:rsidR="0000AB12"><w:headerReference w:type="default" r:id="rId20"/><w:footerReference w:type="default" r:id="rId21"/><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1417" w:right="1701" w:bottom="1417" w:left="1701" w:header="708" w:footer="708" w:gutter="0"/><w:cols w:space="708"/><w:docGrid w:linePitch="360"/></w:sectPr>"#;

const STYLES: &str = r##"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:asciiTheme="minorHAnsi" w:hAnsiTheme="minorHAnsi"/><w:sz w:val="22"/><w:lang w:val="pt-PT"/></w:rPr></w:rPrDefault><w:pPrDefault><w:pPr><w:spacing w:after="160" w:line="259" w:lineRule="auto"/></w:pPr></w:pPrDefault></w:docDefaults>
<w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/><w:qFormat/></w:style>
<w:style w:type="paragraph" w:styleId="Ttulo1"><w:name w:val="heading 1"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:qFormat/><w:pPr><w:numPr><w:numId w:val="5"/></w:numPr><w:spacing w:before="240"/><w:outlineLvl w:val="0"/></w:pPr><w:rPr><w:rFonts w:asciiTheme="majorHAnsi" w:hAnsiTheme="majorHAnsi"/><w:b/><w:color w:val="2F5496" w:themeColor="accent1"/><w:sz w:val="32"/></w:rPr></w:style>
<w:style w:type="paragraph" w:styleId="Ttulo2"><w:name w:val="heading 2"/><w:basedOn w:val="Normal"/><w:pPr><w:numPr><w:ilvl w:val="1"/><w:numId w:val="5"/></w:numPr><w:outlineLvl w:val="1"/></w:pPr><w:rPr><w:i/><w:sz w:val="26"/></w:rPr></w:style>
<w:style w:type="paragraph" w:styleId="PargrafodaLista"><w:name w:val="List Paragraph"/><w:basedOn w:val="Normal"/><w:pPr><w:ind w:left="720"/><w:contextualSpacing/></w:pPr></w:style>
<w:style w:type="paragraph" w:styleId="ListBullet"><w:name w:val="List Bullet"/><w:basedOn w:val="Normal"/><w:pPr><w:numPr><w:numId w:val="7"/></w:numPr></w:pPr></w:style>
<w:style w:type="character" w:styleId="Hiperligao"><w:name w:val="Hyperlink"/><w:rPr><w:color w:val="0563C1"/><w:u w:val="single"/></w:rPr></w:style>
<w:style w:type="character" w:styleId="Forte"><w:name w:val="Strong"/><w:rPr><w:b/></w:rPr></w:style>
<w:style w:type="table" w:default="1" w:styleId="TableNormal"><w:name w:val="Normal Table"/></w:style>
<w:style w:type="table" w:styleId="Accent"><w:name w:val="Grid Accent"/><w:basedOn w:val="TableNormal"/><w:pPr><w:spacing w:after="0"/></w:pPr><w:tblPr><w:tblBorders><w:top w:val="single" w:sz="4" w:color="4472C4"/><w:insideH w:val="single" w:sz="4" w:color="4472C4"/></w:tblBorders></w:tblPr><w:tblStylePr w:type="firstRow"><w:rPr><w:b/><w:color w:val="FFFFFF"/></w:rPr><w:tcPr><w:shd w:val="clear" w:color="auto" w:fill="4472C4"/></w:tcPr></w:tblStylePr></w:style>
</w:styles>"##;

const NUMBERING: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:numbering xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
<w:abstractNum w:abstractNumId="0"><w:lvl w:ilvl="0"><w:start w:val="1"/><w:numFmt w:val="bullet"/><w:lvlText w:val="•"/><w:pPr><w:ind w:left="720" w:hanging="360"/></w:pPr></w:lvl><w:lvl w:ilvl="1"><w:start w:val="1"/><w:numFmt w:val="bullet"/><w:lvlText w:val="o"/><w:pPr><w:ind w:left="1440" w:hanging="360"/></w:pPr></w:lvl></w:abstractNum>
<w:abstractNum w:abstractNumId="1"><w:lvl w:ilvl="0"><w:start w:val="1"/><w:numFmt w:val="decimal"/><w:lvlText w:val="%1."/><w:pPr><w:ind w:left="720" w:hanging="360"/></w:pPr></w:lvl><w:lvl w:ilvl="1"><w:start w:val="1"/><w:numFmt w:val="lowerLetter"/><w:lvlText w:val="%2)"/><w:pPr><w:ind w:left="1440" w:hanging="360"/></w:pPr></w:lvl></w:abstractNum>
<w:abstractNum w:abstractNumId="2"><w:lvl w:ilvl="0"><w:start w:val="1"/><w:numFmt w:val="decimal"/><w:pStyle w:val="Ttulo1"/><w:lvlText w:val="%1"/></w:lvl><w:lvl w:ilvl="1"><w:start w:val="1"/><w:numFmt w:val="decimal"/><w:pStyle w:val="Ttulo2"/><w:lvlText w:val="%1.%2"/></w:lvl></w:abstractNum>
<w:num w:numId="1"><w:abstractNumId w:val="0"/></w:num><w:num w:numId="2"><w:abstractNumId w:val="1"/></w:num><w:num w:numId="3"><w:abstractNumId w:val="1"/><w:lvlOverride w:ilvl="0"><w:startOverride w:val="1"/></w:lvlOverride></w:num><w:num w:numId="5"><w:abstractNumId w:val="2"/></w:num><w:num w:numId="7"><w:abstractNumId w:val="0"/></w:num></w:numbering>"#;

const RELATIONS: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/numbering" Target="numbering.xml"/><Relationship Id="rId3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/theme" Target="theme/theme1.xml"/><Relationship Id="rId4" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/footnotes" Target="footnotes.xml"/><Relationship Id="rId5" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/comments" Target="comments.xml"/><Relationship Id="rId10" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink" Target="https://example.org/a?b=1&amp;c=2" TargetMode="External"/><Relationship Id="rId11" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="media/image1.png"/><Relationship Id="rId20" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/header" Target="header1.xml"/><Relationship Id="rId21" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/footer" Target="footer1.xml"/><Relationship Id="rId30" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/customXml" Target="../customXml/item1.bin"/></Relationships>"#;

const TYPES: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Default Extension="png" ContentType="image/png"/><Default Extension="bin" ContentType="application/octet-stream"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/><Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/><Override PartName="/word/numbering.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.numbering+xml"/><Override PartName="/word/theme/theme1.xml" ContentType="application/vnd.openxmlformats-officedocument.theme+xml"/><Override PartName="/word/footnotes.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.footnotes+xml"/><Override PartName="/word/comments.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.comments+xml"/><Override PartName="/word/header1.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.header+xml"/><Override PartName="/word/footer1.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.footer+xml"/></Types>"#;

const PACKAGE_RELATIONS: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#;

const THEME: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="Office"><a:themeElements><a:clrScheme name="Office"><a:dk1><a:sysClr val="windowText" lastClr="000000"/></a:dk1><a:accent1><a:srgbClr val="4472C4"/></a:accent1></a:clrScheme><a:fontScheme name="Office"><a:majorFont><a:latin typeface="Calibri Light"/></a:majorFont><a:minorFont><a:latin typeface="Calibri"/></a:minorFont></a:fontScheme></a:themeElements></a:theme>"#;

const W: &str = "xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"";

/// A picture of one red pixel by one.
fn pixel() -> Vec<u8> {
    let mut png = Vec::new();
    image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(1, 1, image::Rgb([255, 0, 0])))
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .expect("a picture");
    png
}

const DRAWING: &str = r#"<w:drawing><wp:inline distT="0" distB="0" distL="0" distR="0" wp14:anchorId="1A" xmlns:wp14="http://schemas.microsoft.com/office/word/2010/wordprocessingDrawing"><wp:extent cx="952500" cy="476250"/><wp:effectExtent l="0" t="0" r="0" b="0"/><wp:docPr id="7" name="Imagem 7" descr="Um &quot;gráfico&quot;"/><a:graphic xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/picture"><pic:pic xmlns:pic="http://schemas.openxmlformats.org/drawingml/2006/picture"><pic:nvPicPr><pic:cNvPr id="7" name="x.png"/><pic:cNvPicPr/></pic:nvPicPr><pic:blipFill><a:blip r:embed="rId11"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill><pic:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="952500" cy="476250"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></pic:spPr></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing>"#;

const TEXT_BOX: &str = r#"<mc:AlternateContent><mc:Choice Requires="wps"><w:drawing><wp:anchor behindDoc="0"><wp:extent cx="100" cy="100"/><wp:docPr id="8" name="Caixa"/><a:graphic xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:graphicData uri="http://schemas.microsoft.com/office/word/2010/wordprocessingShape"><wps:wsp><wps:txbx><w:txbxContent><w:p><w:r><w:t>In the box</w:t></w:r></w:p></w:txbxContent></wps:txbx></wps:wsp></a:graphicData></a:graphic></wp:anchor></w:drawing></mc:Choice><mc:Fallback><w:pict><w:txbxContent><w:p><w:r><w:t>In the box</w:t></w:r></w:p></w:txbxContent></w:pict></mc:Fallback></mc:AlternateContent>"#;

#[test]
fn a_chosen_picture_is_ready_for_the_editor() {
    let picture = media::from_bytes(&pixel()).unwrap();
    assert_eq!((picture.width, picture.height), (1, 1));
    assert!(picture.src.starts_with("data:image/png;base64,"));
    assert!(media::from_bytes(b"%PDF-1.7").unwrap_err().contains("PNG"));
}

#[test]
fn a_picture_used_again_does_not_count_as_old() {
    let noise = image::RgbImage::from_fn(200, 200, |x, y| {
        let n = (x * 7919 + y * 104_729).wrapping_mul(2_654_435_761);
        image::Rgb([(n >> 8) as u8, (n >> 16) as u8, (n >> 24) as u8])
    });
    let mut png = std::io::Cursor::new(Vec::new());
    noise
        .write_to(&mut png, image::ImageFormat::Png)
        .expect("a picture");
    let path = media::from_bytes(png.get_ref()).expect("a picture").src;
    let old = std::time::SystemTime::now() - std::time::Duration::from_hours(24 * 10);
    std::fs::File::options()
        .write(true)
        .open(&path)
        .and_then(|file| file.set_modified(old))
        .expect("an older file");

    assert_eq!(media::from_bytes(png.get_ref()).unwrap().src, path);
    let time = std::fs::metadata(&path).and_then(|meta| meta.modified());
    assert!(time.expect("a time") > old + std::time::Duration::from_hours(24));
}

fn item(num: i32, level: i32, text: &str) -> String {
    format!(
        "<w:p><w:pPr><w:pStyle w:val=\"PargrafodaLista\"/><w:numPr><w:ilvl w:val=\"{level}\"/><w:numId w:val=\"{num}\"/></w:numPr></w:pPr><w:r><w:t>{text}</w:t></w:r></w:p>"
    )
}

/// A document with most of what Word writes.
fn rich_body() -> String {
    let mut body = String::new();
    body.push_str(r#"<w:p w14:paraId="0A1B2C3D" w:rsidR="00112233" w:rsidRDefault="00112233"><w:pPr><w:pStyle w:val="Ttulo1"/></w:pPr><w:bookmarkStart w:id="0" w:name="_Toc1"/><w:r><w:t>Introdução</w:t></w:r><w:bookmarkEnd w:id="0"/></w:p>"#);
    body.push_str(r#"<w:p w14:paraId="0A1B2C3E" w:rsidR="00112233"><w:pPr><w:spacing w:before="120" w:line="360" w:lineRule="auto"/><w:ind w:firstLine="708"/><w:jc w:val="both"/><w:rPr><w:lang w:val="en-GB"/></w:rPr></w:pPr><w:r w:rsidRPr="000000AA"><w:rPr><w:lang w:val="en-GB"/></w:rPr><w:t xml:space="preserve">The quick </w:t></w:r><w:proofErr w:type="spellStart"/><w:r><w:rPr><w:b/><w:bCs/><w:color w:val="C00000"/></w:rPr><w:t>brown</w:t></w:r><w:proofErr w:type="spellEnd"/><w:commentRangeStart w:id="1"/><w:r><w:t xml:space="preserve"> fox &amp; the lazy</w:t></w:r><w:commentRangeEnd w:id="1"/><w:r><w:rPr><w:sz w:val="16"/></w:rPr><w:commentReference w:id="1"/></w:r><w:r><w:lastRenderedPageBreak/><w:t xml:space="preserve"> dog</w:t></w:r><w:r><w:rPr><w:vertAlign w:val="superscript"/></w:rPr><w:footnoteReference w:id="2"/></w:r><w:r><w:t>.</w:t></w:r></w:p>"#);
    body.push('\n');
    body.push_str(r#"<w:p><w:r><w:t xml:space="preserve">See </w:t></w:r><w:hyperlink r:id="rId10" w:history="1"><w:r><w:rPr><w:rStyle w:val="Hiperligao"/></w:rPr><w:t>the site</w:t></w:r></w:hyperlink><w:r><w:t xml:space="preserve"> or </w:t></w:r><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> HYPERLINK "https://example.org/field" </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:rPr><w:rStyle w:val="Hiperligao"/></w:rPr><w:t>another</w:t></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r><w:r><w:t xml:space="preserve">, page </w:t></w:r><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> PAGEREF _Toc1 \h </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>4</w:t></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r></w:p>"#);
    body.push_str(r#"<w:p><w:r><w:t xml:space="preserve">Kept </w:t></w:r><w:ins w:id="90" w:author="A" w:date="2024-01-01T00:00:00Z"><w:r><w:t>added</w:t></w:r></w:ins><w:del w:id="91" w:author="A" w:date="2024-01-01T00:00:00Z"><w:r><w:delText>removed</w:delText></w:r></w:del><w:r><w:t xml:space="preserve"> end</w:t></w:r><w:r><w:rPr><w:vanish/></w:rPr><w:t>secret</w:t></w:r></w:p>"#);
    let _ = write!(
        body,
        "<w:p><w:r><w:t xml:space=\"preserve\">Image </w:t></w:r><w:r><w:rPr><w:noProof/></w:rPr>{DRAWING}</w:r><w:r>{TEXT_BOX}</w:r></w:p>"
    );
    body.push_str(r#"<w:p><w:r><w:t xml:space="preserve">Sum </w:t></w:r><m:oMath><m:r><m:t>a+b</m:t></m:r></m:oMath><w:sdt><w:sdtPr><w:id w:val="5"/><w:dropDownList/></w:sdtPr><w:sdtContent><w:r><w:t>Choice A</w:t></w:r></w:sdtContent></w:sdt><w:r><w:tab/><w:t>tabbed</w:t><w:br/><w:t>next line</w:t></w:r></w:p>"#);
    for (num, level, text) in [
        (1, 0, "First bullet"),
        (1, 1, "Nested bullet"),
        (1, 0, "Second bullet"),
        (2, 0, "One"),
        (2, 1, "One a"),
        (2, 1, "One b"),
        (2, 0, "Two"),
    ] {
        body.push_str(&item(num, level, text));
    }
    body.push_str(r#"<w:p><w:pPr><w:pStyle w:val="PargrafodaLista"/></w:pPr><w:r><w:t>Goes on with two</w:t></w:r></w:p>"#);
    body.push_str(&item(2, 0, "Three"));
    body.push_str("<w:p><w:r><w:t>Between lists</w:t></w:r></w:p>");
    body.push_str(&item(2, 0, "Four"));
    body.push_str(&item(3, 0, "Restarted"));
    body.push_str(
        r#"<w:p><w:pPr><w:pStyle w:val="ListBullet"/></w:pPr><w:r><w:t>By style</w:t></w:r></w:p>"#,
    );
    body.push_str(
        r#"<w:p><w:pPr><w:pStyle w:val="Ttulo2"/></w:pPr><w:r><w:t>Data</w:t></w:r></w:p>"#,
    );
    body.push_str(&table());
    body.push_str(r#"<w:p><w:pPr><w:sectPr><w:pgSz w:w="16838" w:h="11906" w:orient="landscape"/><w:pgMar w:top="1417" w:right="1701" w:bottom="1417" w:left="1701" w:header="708" w:footer="708" w:gutter="0"/></w:sectPr></w:pPr></w:p>"#);
    body.push_str(r#"<w:sdt><w:sdtPr><w:docPartObj><w:docPartGallery w:val="Table of Contents"/></w:docPartObj></w:sdtPr><w:sdtContent><w:p><w:r><w:t>Contents</w:t></w:r></w:p><w:p><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText> TOC \o </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>Introdução</w:t></w:r></w:p><w:p><w:r><w:fldChar w:fldCharType="end"/></w:r></w:p></w:sdtContent></w:sdt>"#);
    body.push_str(r#"<w:sdt><w:sdtPr><w:alias w:val="Plain"/><w:id w:val="77"/></w:sdtPr><w:sdtContent><w:p><w:r><w:t>In a control</w:t></w:r></w:p></w:sdtContent></w:sdt>"#);
    body.push_str(r#"<w:p><w:r><w:br w:type="page"/></w:r></w:p>"#);
    body.push_str(r#"<w:p><w:pPr><w:bidi/></w:pPr><w:r><w:rPr><w:rtl/></w:rPr><w:t>مرحبا بالعالم</w:t></w:r></w:p>"#);
    body.push_str(r#"<w:p><w:r><w:t>日本語 😀 naïve</w:t></w:r></w:p>"#);
    body.push_str("<w:p/>");
    body
}

/// Three columns: a heading row, a cell of two rows, one of two columns.
fn table() -> String {
    r#"<w:tbl><w:tblPr><w:tblStyle w:val="Accent"/><w:tblW w:w="0" w:type="auto"/><w:tblLook w:val="0420"/></w:tblPr><w:tblGrid><w:gridCol w:w="3000"/><w:gridCol w:w="2000"/><w:gridCol w:w="1507"/></w:tblGrid><w:tr w:rsidR="00000042"><w:trPr><w:tblHeader/></w:trPr><w:tc><w:tcPr><w:tcW w:w="3000" w:type="dxa"/></w:tcPr><w:p><w:r><w:t>Name</w:t></w:r></w:p></w:tc><w:tc><w:tcPr><w:tcW w:w="3507" w:type="dxa"/><w:gridSpan w:val="2"/></w:tcPr><w:p><w:r><w:t>Values</w:t></w:r></w:p></w:tc></w:tr><w:tr><w:trPr><w:trHeight w:val="600"/></w:trPr><w:tc><w:tcPr><w:tcW w:w="3000" w:type="dxa"/><w:vMerge w:val="restart"/><w:shd w:val="clear" w:color="auto" w:fill="FFF2CC"/><w:vAlign w:val="center"/></w:tcPr><w:p><w:r><w:t>Tall</w:t></w:r></w:p></w:tc><w:tc><w:tcPr><w:tcW w:w="2000" w:type="dxa"/></w:tcPr><w:p><w:r><w:t>1</w:t></w:r></w:p></w:tc><w:tc><w:tcPr><w:tcW w:w="1507" w:type="dxa"/></w:tcPr><w:p><w:r><w:t>2</w:t></w:r></w:p></w:tc></w:tr><w:tr><w:tc><w:tcPr><w:tcW w:w="3000" w:type="dxa"/><w:vMerge/></w:tcPr><w:p/></w:tc><w:tc><w:tcPr><w:tcW w:w="2000" w:type="dxa"/></w:tcPr><w:p><w:r><w:t>3</w:t></w:r></w:p></w:tc><w:tc><w:tcPr><w:tcW w:w="1507" w:type="dxa"/></w:tcPr><w:p><w:r><w:t>4</w:t></w:r></w:p></w:tc></w:tr></w:tbl>"#.to_owned()
}

/// A package around a body.
fn package(body: &str) -> Vec<u8> {
    let text = |name: &str, text: &str| (name.to_owned(), Some(text.as_bytes().to_vec()));
    Package::default()
        .save(&[
            text("[Content_Types].xml", TYPES),
            text("_rels/.rels", PACKAGE_RELATIONS),
            text("word/document.xml", &format!("{DOCUMENT_HEAD}{body}{SECTION}</w:body></w:document>")),
            text("word/_rels/document.xml.rels", RELATIONS),
            text("word/styles.xml", STYLES),
            text("word/numbering.xml", NUMBERING),
            text("word/theme/theme1.xml", THEME),
            text("word/footnotes.xml", &format!("<w:footnotes {W}><w:footnote w:id=\"2\"><w:p><w:r><w:footnoteRef/></w:r><w:r><w:t xml:space=\"preserve\"> A note</w:t></w:r></w:p></w:footnote></w:footnotes>")),
            text("word/comments.xml", &format!("<w:comments {W}><w:comment w:id=\"1\" w:author=\"A\"><w:p><w:r><w:t>Really?</w:t></w:r></w:p></w:comment></w:comments>")),
            text("word/header1.xml", &format!("<w:hdr {W}><w:p><w:pPr><w:jc w:val=\"right\"/></w:pPr><w:r><w:rPr><w:b/></w:rPr><w:t>Relatório</w:t></w:r></w:p></w:hdr>")),
            text("word/footer1.xml", &format!("<w:ftr {W}><w:p><w:r><w:t>Company</w:t></w:r></w:p><w:p><w:r><w:t xml:space=\"preserve\">Page </w:t></w:r><w:r><w:fldChar w:fldCharType=\"begin\"/></w:r><w:r><w:instrText> PAGE </w:instrText></w:r><w:r><w:fldChar w:fldCharType=\"separate\"/></w:r><w:r><w:t>1</w:t></w:r><w:r><w:fldChar w:fldCharType=\"end\"/></w:r></w:p></w:ftr>")),
            ("word/media/image1.png".to_owned(), Some(pixel())),
            ("customXml/item1.bin".to_owned(), Some(vec![0, 1, 2, 3])),
        ])
        .expect("a package")
}

fn open(body: &str) -> WordDocument {
    WordDocument::from_bytes(package(body)).expect("the document opens")
}

fn content(doc: &WordDocument) -> Value {
    serde_json::from_str(&doc.content()).expect("JSON")
}

static COUNT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// Saves; what the tests wrote is also put in COMMAHASH_DOCX_OUT for other programs to check.
fn save(doc: &WordDocument, json: &Value) -> Vec<u8> {
    save_with(doc, None, json)
}

fn save_with(doc: &WordDocument, page: Option<NativeWordPage>, json: &Value) -> Vec<u8> {
    let bytes = doc
        .job(page)
        .docx(&json.to_string())
        .expect("the document saves");
    if let Ok(out) = std::env::var("COMMAHASH_DOCX_OUT") {
        let count = COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let name = std::thread::current()
            .name()
            .unwrap_or_default()
            .replace("word::tests::", "");
        std::fs::write(format!("{out}/{name}-{count}.docx"), &bytes).expect("a file is written");
    }
    bytes
}

fn part(bytes: &[u8], name: &str) -> String {
    let package = Package::open(bytes.to_vec()).expect("a package");
    package
        .text(name)
        .expect("a readable part")
        .unwrap_or_else(|| panic!("no part {name}"))
}

fn main_part(bytes: &[u8]) -> String {
    part(bytes, "word/document.xml")
}

/// The document without what only says where things came from.
fn plain(value: &Value) -> Value {
    // The style of a table is the file's, whatever the editor says.
    let is_table = value["type"] == "table";
    match value {
        Value::Object(object) => Value::Object(
            object
                .iter()
                .filter(|(key, _)| !matches!(key.as_str(), "src" | "id" | "embedId" | "number"))
                .filter(|(key, _)| !(is_table && *key == "attrs"))
                .map(|(key, value)| (key.clone(), plain(value)))
                .filter(|(key, value)| {
                    key != "attrs" || value.as_object().is_some_and(|attrs| !attrs.is_empty())
                })
                .collect(),
        ),
        Value::Array(items) => {
            let mut out: Vec<Value> = Vec::new();
            for item in items.iter().map(plain) {
                // Texts that look the same are one, as in the editor.
                if let Some(last) = out
                    .last_mut()
                    .filter(|last| last["type"] == "text" && item["type"] == "text")
                    && last.get("marks") == item.get("marks")
                {
                    last["text"] = (text_of(last) + &text_of(&item)).into();
                } else {
                    out.push(item);
                }
            }
            Value::Array(out)
        }
        other => other.clone(),
    }
}

/// Calls `visit` with every node of a type.
fn each<'v>(node: &'v mut Value, kind: &str, visit: &mut dyn FnMut(&mut Value)) {
    if node["type"] == kind {
        visit(node);
    }
    if let Some(content) = node.get_mut("content").and_then(Value::as_array_mut) {
        for child in content {
            each(child, kind, visit);
        }
    }
}

fn text_of(node: &Value) -> String {
    let own = node
        .get("text")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    node.get("content")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .fold(own, |text, child| text + &text_of(child))
}

/// The first block of a type whose text has `text`.
fn block_with<'v>(node: &'v mut Value, kind: &str, text: &str) -> &'v mut Value {
    fn find<'v>(node: &'v mut Value, kind: &str, text: &str) -> Option<&'v mut Value> {
        if node["type"] == kind && text_of(node).contains(text) {
            return Some(node);
        }
        node.get_mut("content")?
            .as_array_mut()?
            .iter_mut()
            .find_map(|child| find(child, kind, text))
    }
    find(node, kind, text).unwrap_or_else(|| panic!("no {kind} with {text}"))
}

fn paragraph(text: &str) -> Value {
    json!({ "type": "paragraph", "content": [{ "type": "text", "text": text }] })
}

fn blocks(doc: &mut Value) -> &mut Vec<Value> {
    doc["content"].as_array_mut().expect("blocks")
}

/// Saves, opens again and makes sure that the editor would show the same.
fn round_trip(doc: &WordDocument, json: &Value) -> (Vec<u8>, WordDocument) {
    let bytes = save(doc, json);
    let again = WordDocument::from_bytes(bytes.clone()).expect("the saved document opens");
    if let Some(difference) = difference(&plain(&content(&again)), &plain(json), String::new()) {
        panic!("{difference}");
    }
    (bytes, again)
}

/// Where two values first differ.
fn difference(shown: &Value, wanted: &Value, at: String) -> Option<String> {
    if shown == wanted {
        return None;
    }
    let inner = match (shown, wanted) {
        (Value::Object(a), Value::Object(b)) if a.keys().eq(b.keys()) => a
            .iter()
            .find_map(|(key, value)| difference(value, &b[key], format!("{at}.{key}"))),
        (Value::Array(a), Value::Array(b)) if a.len() == b.len() => a
            .iter()
            .zip(b)
            .enumerate()
            .find_map(|(i, (a, b))| difference(a, b, format!("{at}[{i}]"))),
        _ => None,
    };
    inner.or_else(|| Some(format!("{at}\nshown:  {shown}\nwanted: {wanted}")))
}

#[test]
fn an_unchanged_document_is_saved_byte_for_byte() {
    let original = package(&rich_body());
    let doc = WordDocument::from_bytes(original.clone()).expect("the document opens");
    let saved = save(&doc, &content(&doc));
    assert_eq!(saved, original);
}

#[test]
fn the_editor_gets_the_text_its_looks_and_its_lists() {
    let doc = open(&rich_body());
    let mut json = content(&doc);
    let heading = block_with(&mut json, "heading", "Introdução");
    assert_eq!(heading["attrs"]["level"], 1);
    assert_eq!(heading["attrs"]["styleId"], "Ttulo1");
    assert_eq!(heading["attrs"]["number"], "1");
    // The style's own bold and color are not marks.
    assert!(heading["content"][0].get("marks").is_none());

    let para = block_with(&mut json, "paragraph", "quick").clone();
    assert_eq!(para["attrs"]["textAlign"], "justify");
    assert_eq!(para["attrs"]["spaceBefore"], 6);
    assert_eq!(para["attrs"]["lineHeight"], 1.5);
    assert_eq!(para["attrs"]["indentFirst"], 35.4);
    assert_eq!(
        para["content"][1],
        json!({ "type": "text", "text": "brown", "marks": [
            { "type": "bold" }, { "type": "textStyle", "attrs": { "color": "#c00000" } }] })
    );
    let note = &para["content"][3];
    assert_eq!(
        (&note["type"], &note["attrs"]["label"]),
        (&json!("docxInline"), &json!("Footnote"))
    );
    assert_eq!(note["attrs"]["text"], "A note");

    let links = block_with(&mut json, "paragraph", "See ").clone();
    let link = |href: &str| json!([{ "type": "link", "attrs": { "href": href } }]);
    assert_eq!(
        links["content"][1]["marks"],
        link("https://example.org/a?b=1&c=2")
    );
    assert_eq!(
        links["content"][3]["marks"],
        link("https://example.org/field")
    );
    assert_eq!(links["content"][5]["attrs"]["label"], "Cross-reference");

    assert_eq!(
        text_of(block_with(&mut json, "paragraph", "Kept")),
        "Kept added end"
    );

    let picture = block_with(&mut json, "paragraph", "Image ").clone();
    let image = &picture["content"][1]["attrs"];
    assert_eq!(
        (&image["width"], &image["height"]),
        (&json!(100), &json!(50))
    );
    assert_eq!(image["alt"], "Um \"gráfico\"");
    assert!(
        image["src"]
            .as_str()
            .is_some_and(|src| src.starts_with("data:image/png;base64,"))
    );
    assert_eq!(picture["content"][2]["attrs"]["label"], "Text box");
    assert_eq!(picture["content"][2]["attrs"]["text"], "In the box");

    let sum = block_with(&mut json, "paragraph", "Sum ").clone();
    assert_eq!(sum["content"][1]["attrs"]["label"], "Equation");
    assert_eq!(sum["content"][2]["attrs"]["label"], "Choice");
    assert_eq!(sum["content"][3]["text"], "\ttabbed");
    assert_eq!(sum["content"][4]["type"], "hardBreak");

    let kinds: Vec<(String, Value, String)> = blocks(&mut json)
        .iter()
        .filter(|block| {
            block["type"]
                .as_str()
                .is_some_and(|kind| kind.ends_with("List"))
        })
        .map(|list| {
            let kind = list["type"].as_str().unwrap_or_default().to_owned();
            (kind, list["attrs"]["start"].clone(), text_of(list))
        })
        .collect();
    let list = |kind: &str, start: Value, text: &str| (kind.to_owned(), start, text.to_owned());
    assert_eq!(
        kinds,
        [
            list(
                "bulletList",
                Value::Null,
                "First bulletNested bulletSecond bullet"
            ),
            list(
                "orderedList",
                json!(1),
                "OneOne aOne bTwoGoes on with twoThree"
            ),
            list("orderedList", json!(4), "Four"),
            list("orderedList", json!(1), "Restarted"),
            list("bulletList", Value::Null, "By style"),
        ]
    );
    assert_eq!(
        block_with(&mut json, "heading", "Data")["attrs"]["number"],
        "1.1"
    );

    let labels: Vec<&Value> = json["content"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|block| block["type"] == "docxBlock")
        .map(|block| &block["attrs"]["label"])
        .collect();
    assert_eq!(labels, ["Section break", "Table of contents"]);
    assert_eq!(
        block_with(&mut json, "paragraph", "مرحبا")["attrs"]["textAlign"],
        "right"
    );
    assert!(
        json["content"]
            .as_array()
            .is_some_and(|all| all.iter().any(|b| b["type"] == "pageBreak"))
    );
}

#[test]
fn a_table_is_a_full_grid() {
    let doc = open(&rich_body());
    let json = content(&doc);
    let table = json["content"]
        .as_array()
        .and_then(|all| all.iter().find(|b| b["type"] == "table"));
    let table = table.expect("a table");
    let cell = |row: usize, at: usize| &table["content"][row]["content"][at];
    assert_eq!(cell(0, 0)["type"], "tableHeader");
    assert_eq!(cell(0, 1)["attrs"]["colspan"], 2);
    assert_eq!(cell(0, 1)["attrs"]["colwidth"], json!([133, 100]));
    // The blue comes from the table's style, and so does the white text.
    assert_eq!(cell(0, 0)["attrs"]["background"], "#4472c4");
    let marks = &cell(0, 0)["content"][0]["content"][0]["marks"];
    assert_eq!(
        marks,
        &json!([{ "type": "bold" }, { "type": "textStyle", "attrs": { "color": "#ffffff" } }])
    );
    assert_eq!(cell(1, 0)["attrs"]["rowspan"], 2);
    assert_eq!(cell(1, 0)["attrs"]["background"], "#fff2cc");
    assert_eq!(table["content"][1]["attrs"]["height"], 40);
    assert_eq!(
        table["content"][2]["content"].as_array().map(Vec::len),
        Some(2)
    );
}

/// Changes each text of the document in turn and looks at what else changed.
fn edit_each_text(change: fn(&mut Value)) {
    let body = rich_body();
    let doc = open(&body);
    let original = main_part(&package(&body));
    let json = content(&doc);
    let mut count = 0;
    each(&mut json.clone(), "text", &mut |_| count += 1);
    assert!(count > 30);
    for target in 0..count {
        let mut edited = json.clone();
        let mut at = 0;
        let mut text = String::new();
        each(&mut edited, "text", &mut |node| {
            if at == target {
                text = node["text"].as_str().unwrap_or_default().to_owned();
                change(node);
            }
            at += 1;
        });
        let (bytes, _) = round_trip(&doc, &edited);
        let saved = main_part(&bytes);
        // Everything outside one paragraph is as it was.
        let start = original
            .bytes()
            .zip(saved.bytes())
            .take_while(|(a, b)| a == b)
            .count();
        let end = original
            .bytes()
            .rev()
            .zip(saved.bytes().rev())
            .take_while(|(a, b)| a == b)
            .count();
        let from = original.as_bytes()[..start]
            .windows(4)
            .rposition(|w| w == b"<w:p")
            .unwrap_or(0);
        let changed = &original[from..original.len().saturating_sub(end).max(from)];
        assert!(
            !changed.contains("</w:p>"),
            "{text}: more than one paragraph changed: {changed}"
        );
        // And nothing hidden in it was lost.
        for hidden in [
            "_Toc1",
            "commentRangeStart",
            "commentRangeEnd",
            "commentReference",
            "proofErr",
            "PAGEREF",
            "delText",
            "secret",
            "w14:paraId",
            "footnoteReference",
            "In the box",
            "a+b",
            "dropDownList",
            "w:alias",
        ] {
            assert_eq!(
                original.matches(hidden).count(),
                saved.matches(hidden).count(),
                "{text}: {hidden}"
            );
        }
    }
}

#[test]
fn typing_changes_only_its_paragraph() {
    edit_each_text(|node| {
        let text = node["text"].as_str().unwrap_or_default();
        let half = text
            .char_indices()
            .nth(text.chars().count() / 2)
            .map_or(0, |(at, _)| at);
        node["text"] = format!("{}NEW{}", &text[..half], &text[half..]).into();
    });
}

#[test]
fn replacing_text_changes_only_its_paragraph() {
    edit_each_text(|node| node["text"] = "Other words <here> & there".into());
}

#[test]
fn a_mark_changes_only_its_paragraph() {
    edit_each_text(|node| {
        let mut marks = node["marks"].as_array().cloned().unwrap_or_default();
        marks.retain(|mark| mark["type"] != "underline" && mark["type"] != "strike");
        // The order in which marks are written.
        let at = marks
            .iter()
            .take_while(|mark| mark["type"] == "bold" || mark["type"] == "italic")
            .count();
        marks.insert(at, json!({ "type": "underline" }));
        marks.insert(at + 1, json!({ "type": "strike" }));
        node["marks"] = marks.into();
    });
}

#[test]
fn an_edited_word_keeps_the_settings_of_its_neighbours() {
    let doc = open(&rich_body());
    let mut json = content(&doc);
    let para = block_with(&mut json, "paragraph", "quick");
    para["content"][0]["text"] = "The very quick ".into();
    let (bytes, _) = round_trip(&doc, &json);
    let saved = main_part(&bytes);
    assert!(saved.contains(
        r#"<w:r w:rsidRPr="000000AA"><w:rPr><w:lang w:val="en-GB"/></w:rPr><w:t xml:space="preserve">The </w:t></w:r><w:r><w:rPr><w:lang w:val="en-GB"/></w:rPr><w:t xml:space="preserve">very </w:t></w:r>"#
    ) || saved.contains("The very quick "), "{saved}");
    // The next run was not touched at all.
    assert!(saved.contains(
        r#"<w:r><w:rPr><w:b/><w:bCs/><w:color w:val="C00000"/></w:rPr><w:t>brown</w:t></w:r>"#
    ));
}

#[test]
fn deleting_and_adding_blocks_leaves_the_rest() {
    let body = rich_body();
    let doc = open(&body);
    let mut json = content(&doc);
    let count = blocks(&mut json).len();
    for at in 0..count {
        let mut edited = json.clone();
        blocks(&mut edited).remove(at);
        let bytes = save(&doc, &edited);
        let again = WordDocument::from_bytes(bytes).expect("opens");
        let mut shown = content(&again);
        // Lists before and after what is gone may have become one, and numbers go on.
        let texts = |json: &mut Value| -> String { blocks(json).iter().map(text_of).collect() };
        assert_eq!(texts(&mut shown), texts(&mut edited), "without block {at}");

        let mut edited = json.clone();
        blocks(&mut edited).insert(at, paragraph("Brand new"));
        let bytes = save(&doc, &edited);
        let mut shown = content(&WordDocument::from_bytes(bytes.clone()).expect("opens"));
        assert_eq!(
            texts(&mut shown),
            texts(&mut edited),
            "with a block at {at}"
        );
        let saved = main_part(&bytes).replace(
            "<w:p><w:r><w:t xml:space=\"preserve\">Brand new</w:t></w:r></w:p>",
            "",
        );
        assert_eq!(saved, main_part(&package(&body)), "with a block at {at}");
    }
}

#[test]
fn a_split_paragraph_becomes_two() {
    let doc = open(&rich_body());
    let mut json = content(&doc);
    let at = blocks(&mut json)
        .iter()
        .position(|b| text_of(b).contains("quick"))
        .expect("the block");
    let first = blocks(&mut json)[at].clone();
    let mut second = first.clone();
    let mut first = first;
    // The editor copies the settings, the number of the original too, or leaves it out.
    let rest = first["content"].as_array_mut().expect("text").split_off(2);
    second["content"] = rest.into();
    for with_src in [true, false] {
        let mut second = second.clone();
        if !with_src {
            second["attrs"]
                .as_object_mut()
                .expect("attrs")
                .remove("src");
        }
        let mut json = json.clone();
        blocks(&mut json)[at] = first.clone();
        blocks(&mut json).insert(at + 1, second);
        let (bytes, _) = round_trip(&doc, &json);
        let saved = main_part(&bytes);
        assert_eq!(
            saved.matches("0A1B2C3E").count(),
            1,
            "an id stands for one paragraph"
        );
        assert_eq!(saved.matches("<w:footnoteReference").count(), 1);
    }
}

#[test]
fn a_section_ends_with_the_last_part_of_a_split_paragraph() {
    let section = r#"<w:sectPr><w:cols w:num="2"/></w:sectPr>"#;
    let doc = open(&format!(
        "<w:p><w:pPr>{section}</w:pPr><w:r><w:t>End</w:t></w:r></w:p><w:p><w:r><w:t>Next</w:t></w:r></w:p>"
    ));
    let original = content(&doc);
    for texts in [["End", "more"], ["", "End"], ["En", "d"]] {
        let mut json = original.clone();
        let mut parts = texts.map(|text| {
            let mut part = blocks(&mut json)[0].clone();
            part["content"] = paragraph(text)["content"].clone();
            part
        });
        if texts[0].is_empty() {
            parts[0].as_object_mut().expect("a block").remove("content");
        }
        blocks(&mut json).splice(0..1, parts);
        let saved = main_part(&round_trip(&doc, &json).0);
        let last = saved.find(section).expect("the section");
        assert_eq!(saved.matches(section).count(), 1, "{saved}");
        assert_eq!(saved[..last].matches("<w:p>").count(), 2, "{saved}");
        assert!(saved.find("Next").expect("the next section") > last);
    }
}

#[test]
fn a_new_value_stays_in_its_control() {
    let doc = open(
        r#"<w:p><w:r><w:t xml:space="preserve">Name: </w:t></w:r><w:sdt><w:sdtPr><w:tag w:val="name"/></w:sdtPr><w:sdtContent><w:r><w:t>Bob</w:t></w:r></w:sdtContent></w:sdt></w:p>"#,
    );
    let mut json = content(&doc);
    blocks(&mut json)[0]["content"] = paragraph("Name: Jane")["content"].clone();
    let saved = main_part(&round_trip(&doc, &json).0);
    let (_, control) = saved
        .split_once(r#"<w:tag w:val="name"/></w:sdtPr><w:sdtContent>"#)
        .expect("the control");
    let (value, _) = control.split_once("</w:sdtContent>").expect("its end");
    assert!(value.contains("Jane"), "{saved}");
}

#[test]
fn styles_change_with_the_paragraph() {
    let doc = open(&rich_body());
    let mut json = content(&doc);
    let para = block_with(&mut json, "paragraph", "Between lists");
    para["type"] = "heading".into();
    para["attrs"]["level"] = 2.into();
    let bytes = save(&doc, &json);
    let mut again = content(&WordDocument::from_bytes(bytes).expect("opens"));
    let heading = block_with(&mut again, "heading", "Between lists");
    assert_eq!(heading["attrs"]["styleId"], "Ttulo2");
    assert!(heading["content"][0].get("marks").is_none());

    // And back: the old style's name no longer counts.
    let heading = block_with(&mut json, "heading", "Introdução");
    heading["type"] = "paragraph".into();
    let bytes = save(&doc, &json);
    let mut again = content(&WordDocument::from_bytes(bytes).expect("opens"));
    let para = block_with(&mut again, "paragraph", "Introdução");
    assert!(para["attrs"].get("styleId").is_none());

    // A style only Word knows is added.
    let doc = open(&rich_body());
    let mut json = content(&doc);
    block_with(&mut json, "paragraph", "Between lists")["attrs"]["styleId"] = "Title".into();
    let (bytes, _) = round_trip(&doc, &json);
    assert!(
        part(&bytes, "word/styles.xml")
            .contains(r#"<w:style w:type="paragraph" w:styleId="Title">"#)
    );
}

#[test]
fn paragraph_settings_are_changed_one_by_one() {
    let doc = open(&rich_body());
    let mut json = content(&doc);
    let para = block_with(&mut json, "paragraph", "quick");
    para["attrs"]["textAlign"] = "center".into();
    para["attrs"]["spaceAfter"] = json!(12.5);
    para["attrs"]["indentLeft"] = 36.into();
    para["attrs"]["pageBreakBefore"] = true.into();
    let (bytes, _) = round_trip(&doc, &json);
    let saved = main_part(&bytes);
    assert!(saved.contains(r#"<w:pPr><w:pageBreakBefore/><w:spacing w:before="120" w:after="250" w:line="360" w:lineRule="auto"/><w:ind w:left="720" w:firstLine="708"/><w:jc w:val="center"/><w:rPr><w:lang w:val="en-GB"/></w:rPr></w:pPr>"#), "{saved}");
    // Its runs are the same bytes.
    assert!(saved.contains(r#"<w:r w:rsidRPr="000000AA"><w:rPr><w:lang w:val="en-GB"/></w:rPr><w:t xml:space="preserve">The quick </w:t></w:r><w:proofErr w:type="spellStart"/>"#));

    let mut json = content(&doc);
    block_with(&mut json, "paragraph", "مرحبا")["attrs"]["textAlign"] = "left".into();
    let (bytes, _) = round_trip(&doc, &json);
    assert!(main_part(&bytes).contains(r#"<w:bidi/><w:jc w:val="right"/>"#));
}

#[test]
fn links_are_changed_added_and_removed() {
    let doc = open(&rich_body());
    let mut json = content(&doc);
    let para = block_with(&mut json, "paragraph", "See ");
    let link = |href: &str| json!([{ "type": "link", "attrs": { "href": href } }]);
    para["content"][0]["marks"] = link("https://example.org/new?x=\"1\"&y={q}");
    para["content"][1]["marks"] = link("#_Toc1");
    para["content"][3]
        .as_object_mut()
        .expect("text")
        .remove("marks");
    let (bytes, _) = round_trip(&doc, &json);
    let saved = main_part(&bytes);
    assert!(
        saved.contains(r#"<w:hyperlink w:anchor="_Toc1" w:history="1">"#),
        "{saved}"
    );
    assert!(!saved.contains("example.org/field"));

    // Half of a link.
    let mut json = content(&doc);
    let para = block_with(&mut json, "paragraph", "See ");
    let content = para["content"].as_array_mut().expect("text");
    content[1]["text"] = "the".into();
    content[2]["text"] = " site or ".into();
    round_trip(&doc, &json);
}

#[test]
fn lists_can_be_changed_and_made() {
    let doc = open(&rich_body());
    let mut json = content(&doc);
    // A new item takes its place in the list.
    let list = block_with(&mut json, "orderedList", "Goes on");
    list["content"].as_array_mut().expect("items").insert(
        1,
        json!({ "type": "listItem", "content": [
            { "type": "paragraph", "attrs": { "styleId": "PargrafodaLista" }, "content": [{ "type": "text", "text": "Fresh" }] }] }),
    );
    let bytes = save(&doc, &json);
    let mut again = content(&WordDocument::from_bytes(bytes.clone()).expect("opens"));
    assert_eq!(
        text_of(block_with(&mut again, "orderedList", "Fresh")),
        "OneOne aOne bFreshTwoGoes on with twoThree"
    );
    assert_eq!(
        block_with(&mut again, "orderedList", "Four")["attrs"]["start"],
        5,
        "Word counts on"
    );
    assert_eq!(
        part(&bytes, "word/numbering.xml"),
        NUMBERING,
        "no new list was needed"
    );

    // Lists that are all new, one of them starting at five, in an order of their own.
    let mut json = content(&doc);
    let item = |text: &str, more: Vec<Value>| {
        let mut content = vec![
            json!({ "type": "paragraph", "attrs": { "styleId": "PargrafodaLista" },
            "content": [{ "type": "text", "text": text }] }),
        ];
        content.extend(more);
        json!({ "type": "listItem", "content": content })
    };
    let nested = json!({ "type": "bulletList", "content": [item("inner", Vec::new())] });
    let all = blocks(&mut json);
    all.insert(
        1,
        json!({ "type": "orderedList", "attrs": { "start": 5 }, "content": [
        item("five", vec![nested]), item("six", Vec::new())] }),
    );
    all.insert(2, paragraph("Pause"));
    all.insert(3, json!({ "type": "orderedList", "attrs": { "start": 1 }, "content": [item("one", Vec::new())] }));
    all.insert(4, paragraph("Pause"));
    all.insert(
        5,
        json!({ "type": "bulletList", "content": [item("dot", Vec::new())] }),
    );
    let (bytes, _) = round_trip(&doc, &json);
    let numbering = part(&bytes, "word/numbering.xml");
    let first_num = numbering.find("<w:num ").expect("lists");
    assert!(
        !numbering[first_num..].contains("<w:abstractNum "),
        "definitions come first"
    );
}

#[test]
fn an_item_moves_between_levels_and_out_of_its_list() {
    let doc = open(&rich_body());
    let mut json = content(&doc);
    let list = block_with(&mut json, "bulletList", "First bullet");
    // "Second bullet" goes one level down, under the nested one.
    let second = list["content"]
        .as_array_mut()
        .and_then(Vec::pop)
        .expect("an item");
    list["content"][0]["content"][1]["content"]
        .as_array_mut()
        .expect("items")
        .push(second);
    round_trip(&doc, &json);

    // The one that has its bullet from its style becomes plain text.
    let mut json = content(&doc);
    let at = blocks(&mut json)
        .iter()
        .position(|b| text_of(b) == "By style")
        .expect("the list");
    let mut para = blocks(&mut json)[at]["content"][0]["content"][0].take();
    para["attrs"]["indentLeft"] = Value::Null;
    blocks(&mut json)[at] = para;
    let bytes = save(&doc, &json);
    assert!(
        main_part(&bytes)
            .contains(r#"<w:pStyle w:val="ListBullet"/><w:numPr><w:numId w:val="0"/></w:numPr>"#)
    );
    let mut again = content(&WordDocument::from_bytes(bytes).expect("opens"));
    assert!(
        blocks(&mut again)
            .iter()
            .any(|b| b["type"] == "paragraph" && text_of(b) == "By style")
    );
}

fn the_table(json: &mut Value) -> &mut Value {
    blocks(json)
        .iter_mut()
        .find(|block| block["type"] == "table")
        .expect("a table")
}

fn cell(text: &str, width: i32) -> Value {
    json!({ "type": "tableCell", "attrs": { "colspan": 1, "rowspan": 1, "colwidth": [width] }, "content": [paragraph(text)] })
}

#[test]
fn a_table_keeps_what_was_not_edited() {
    let doc = open(&rich_body());
    let mut json = content(&doc);
    let table = the_table(&mut json);
    table["content"][1]["content"][1]["content"][0]["content"][0]["text"] = "one".into();
    let (bytes, _) = round_trip(&doc, &json);
    let saved = main_part(&bytes);
    let original = super::tests::table();
    assert!(
        saved.contains(&original.replace("<w:t>1</w:t>", "<w:t xml:space=\"preserve\">one</w:t>")),
        "{saved}"
    );
}

#[test]
fn tables_grow_shrink_and_merge() {
    let doc = open(&rich_body());
    let json = content(&doc);

    let mut edited = json.clone();
    let rows = the_table(&mut edited)["content"]
        .as_array_mut()
        .expect("rows");
    rows.push(
        json!({ "type": "tableRow", "content": [cell("a", 200), cell("b", 133), cell("c", 100)] }),
    );
    let (bytes, _) = round_trip(&doc, &edited);
    assert!(main_part(&bytes).contains(r#"<w:vAlign w:val="center"/>"#));

    // A column more.
    let mut edited = json.clone();
    let rows = the_table(&mut edited)["content"]
        .as_array_mut()
        .expect("rows");
    for (at, row) in rows.iter_mut().enumerate() {
        let mut new = cell(&format!("new {at}"), 80);
        if at == 0 {
            new["type"] = "tableHeader".into();
        }
        row["content"].as_array_mut().expect("cells").push(new);
    }
    let bytes = save(&doc, &edited);
    let saved = main_part(&bytes);
    assert!(
        saved.contains(r#"<w:gridCol w:w="1507"/><w:gridCol w:w="1200"/></w:tblGrid>"#),
        "{saved}"
    );
    let again = WordDocument::from_bytes(bytes).expect("opens");
    let mut shown = content(&again);
    assert_eq!(
        text_of(the_table(&mut shown)),
        text_of(the_table(&mut edited))
    );

    // The first row gone, and the tall cell split into two.
    let mut edited = json.clone();
    let rows = the_table(&mut edited)["content"]
        .as_array_mut()
        .expect("rows");
    rows.remove(0);
    rows[0]["content"][0]["attrs"]["rowspan"] = 1.into();
    rows[1]["content"]
        .as_array_mut()
        .expect("cells")
        .insert(0, cell("split", 200));
    let bytes = save(&doc, &edited);
    assert!(!main_part(&bytes).contains("<w:tblHeader/>"));
    // The table's style now gives the look of a first row to this one, as in Word.
    let mut shown = content(&WordDocument::from_bytes(bytes).expect("opens"));
    assert_eq!(
        the_table(&mut shown)["content"][0]["content"][0]["attrs"]["rowspan"],
        1
    );
    assert_eq!(text_of(the_table(&mut shown)), "Tall12split34");

    // Two cells beside each other become one.
    let mut edited = json;
    let rows = the_table(&mut edited)["content"]
        .as_array_mut()
        .expect("rows");
    let gone = rows[2]["content"]
        .as_array_mut()
        .and_then(Vec::pop)
        .expect("a cell");
    rows[2]["content"][0]["attrs"]["colspan"] = 2.into();
    rows[2]["content"][0]["attrs"]["colwidth"] = json!([133, 100]);
    rows[2]["content"][0]["attrs"]["background"] = "#00ff00".into();
    let more = gone["content"][0].clone();
    rows[2]["content"][0]["content"]
        .as_array_mut()
        .expect("text")
        .push(more);
    round_trip(&doc, &edited);
}

#[test]
fn cells_in_form_fields_are_shown_and_kept() {
    let cell = |text: &str| {
        format!(
            "<w:tc><w:tcPr><w:tcW w:w=\"1500\" w:type=\"dxa\"/></w:tcPr><w:p><w:r><w:t>{text}</w:t></w:r></w:p></w:tc>"
        )
    };
    let field = |kind: &str, inner: &str| {
        format!("<w:sdt><w:sdtPr><w:{kind}/></w:sdtPr><w:sdtContent>{inner}</w:sdtContent></w:sdt>")
    };
    let body = format!(
        "<w:tbl><w:tblPr/><w:tblGrid><w:gridCol w:w=\"1500\"/><w:gridCol w:w=\"1500\"/></w:tblGrid><w:tr>{}{}</w:tr>{}</w:tbl><w:p/>",
        cell("When"),
        field("date", &cell("1 May")),
        field(
            "group",
            &format!("<w:tr>{}{}</w:tr>", cell("What"), cell("Pens"))
        ),
    );
    let doc = open(&body);
    assert_eq!(doc.plain_text(), "When\t1 May\nWhat\tPens\n\n");
    assert!(doc.notes().iter().any(|note| note.contains("Form fields")));

    let mut json = content(&doc);
    block_with(&mut json, "paragraph", "When")["content"][0]["text"] = "Date".into();
    let saved = main_part(&round_trip(&doc, &json).0);
    let wanted = body.replace("<w:t>When</w:t>", "<w:t xml:space=\"preserve\">Date</w:t>");
    assert!(saved.contains(&wanted), "{saved}");

    // A column more, before the others.
    for row in the_table(&mut json)["content"]
        .as_array_mut()
        .expect("rows")
    {
        let cells = row["content"].as_array_mut().expect("cells");
        cells.insert(0, self::cell("new", 100));
    }
    let again = WordDocument::from_bytes(save(&doc, &json)).expect("opens");
    assert_eq!(again.plain_text(), "new\tDate\t1 May\nnew\tWhat\tPens\n\n");
}

#[test]
fn columns_without_widths_can_be_resized() {
    let cell = "<w:tc><w:p><w:r><w:t>a</w:t></w:r></w:p></w:tc>";
    let doc = open(&format!(
        "<w:tbl><w:tblPr/><w:tr>{cell}{cell}</w:tr></w:tbl><w:p/>"
    ));
    let mut json = content(&doc);
    let cells = &mut the_table(&mut json)["content"][0]["content"];
    cells[0]["attrs"]["colwidth"] = json!([100]);
    cells[1]["attrs"]["colwidth"] = json!([200]);
    let saved = main_part(&save(&doc, &json));
    assert!(
        saved.contains(r#"<w:gridCol w:w="1500"/><w:gridCol w:w="3000"/>"#),
        "{saved}"
    );
}

#[test]
fn rows_that_leave_columns_out_stay_so() {
    let row = |props: &str, texts: &[&str]| {
        let cells: String = texts
            .iter()
            .map(|t| format!("<w:tc><w:tcPr><w:tcW w:w=\"1500\" w:type=\"dxa\"/></w:tcPr><w:p><w:r><w:t>{t}</w:t></w:r></w:p></w:tc>"))
            .collect();
        format!("<w:tr>{props}{cells}</w:tr>")
    };
    let body = format!(
        "<w:tbl><w:tblPr/><w:tblGrid><w:gridCol w:w=\"1500\"/><w:gridCol w:w=\"1500\"/><w:gridCol w:w=\"1500\"/></w:tblGrid>{}{}{}</w:tbl><w:p/>",
        row("", &["a", "b", "c"]),
        row(
            "<w:trPr><w:gridBefore w:val=\"1\"/><w:wBefore w:w=\"1500\" w:type=\"dxa\"/></w:trPr>",
            &["d", "e"]
        ),
        row("", &["f"]),
    );
    let doc = open(&body);
    let mut json = content(&doc);
    let rows = the_table(&mut json)["content"]
        .as_array_mut()
        .expect("rows");
    let spans: Vec<Vec<i64>> = rows
        .iter()
        .map(|row| {
            let cells = row["content"].as_array().expect("cells");
            cells
                .iter()
                .map(|cell| cell["attrs"]["colspan"].as_i64().unwrap_or(0))
                .collect()
        })
        .collect();
    assert_eq!(spans, [vec![1, 1, 1], vec![1, 1, 1], vec![1, 2]]);
    block_with(&mut json, "paragraph", "e")["content"][0]["text"] = "E".into();
    let (bytes, _) = round_trip(&doc, &json);
    let saved = main_part(&bytes);
    assert!(
        saved.contains(&body.replace("<w:t>e</w:t>", "<w:t xml:space=\"preserve\">E</w:t>")),
        "{saved}"
    );
}

#[test]
fn pictures_are_resized_moved_and_added() {
    let doc = open(&rich_body());
    let mut json = content(&doc);
    let para = block_with(&mut json, "paragraph", "Image ");
    para["content"][1]["attrs"]["width"] = 200.into();
    para["content"][1]["attrs"]["height"] = 100.into();
    para["content"][1]["attrs"]["alt"] = "Other <text>".into();
    let (bytes, _) = round_trip(&doc, &json);
    let saved = main_part(&bytes);
    assert_eq!(saved.matches(r#"cx="1905000" cy="952500""#).count(), 2);
    assert!(saved.contains("wp14:anchorId"));

    let folder = std::env::temp_dir().join("commahash word tests ação");
    std::fs::create_dir_all(&folder).expect("a folder");
    let gif = folder.join("um ícone.gif");
    let picture = image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(
        30,
        20,
        image::Rgba([0, 9, 200, 255]),
    ));
    picture.save(&gif).expect("a GIF");
    let webp = folder.join("w.webp");
    picture.save(&webp).expect("a WebP picture");
    let mut json = content(&doc);
    let copy = block_with(&mut json, "paragraph", "Image ")["content"][1].clone();
    blocks(&mut json).insert(0, json!({ "type": "paragraph", "content": [
        copy,
        { "type": "image", "attrs": { "src": gif.to_string_lossy(), "alt": "Ícone" } },
        { "type": "image", "attrs": { "src": gif.to_string_lossy(), "width": 60, "height": 40 } },
        { "type": "image", "attrs": { "src": webp.to_string_lossy() } },
        { "type": "image", "attrs": { "src": "data:image/png;base64,".to_owned() + &base64_of(&pixel()) } },
    ] }));
    let bytes = save(&doc, &json);
    let names: Vec<String> = Package::open(bytes.clone())
        .expect("a package")
        .names()
        .map(str::to_owned)
        .collect();
    let media: Vec<&str> = names
        .iter()
        .filter_map(|name| name.strip_prefix("word/media/"))
        .collect();
    assert_eq!(
        media,
        ["image1.png", "image1.gif", "image2.png", "image3.png"]
    );
    assert!(
        part(&bytes, "[Content_Types].xml")
            .contains(r#"<Default Extension="gif" ContentType="image/gif"/>"#)
    );
    let shown = content(&WordDocument::from_bytes(bytes.clone()).expect("opens"));
    let sizes: Vec<(&Value, &Value)> = shown["content"][0]["content"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|image| (&image["attrs"]["width"], &image["attrs"]["height"]))
        .collect();
    let size = |w: &'static Value, h: &'static Value| (w, h);
    let numbers: Vec<Value> = [100, 50, 30, 20, 60, 40, 30, 20, 1, 1]
        .iter()
        .map(|n| json!(n))
        .collect();
    let numbers: &'static [Value] = Box::leak(numbers.into_boxed_slice());
    let wanted: Vec<_> = numbers
        .chunks(2)
        .map(|pair| size(&pair[0], &pair[1]))
        .collect();
    assert_eq!(sizes, wanted);
    let saved = main_part(&bytes);
    let ids: Vec<&str> = saved
        .split("<wp:docPr ")
        .skip(1)
        .filter_map(|rest| rest.split('"').nth(1))
        .collect();
    let mut unique = ids.clone();
    unique.sort_unstable();
    unique.dedup();
    assert_eq!(
        ids.len(),
        unique.len(),
        "every drawing has an id of its own"
    );

    // Saving again does not need the files.
    std::fs::remove_dir_all(&folder).expect("the folder goes");
    assert_eq!(save(&doc, &json), bytes);

    for (src, says) in [
        ("missing.png", "cannot be read"),
        ("https://example.org/x.png", "from the web"),
    ] {
        let mut json = content(&doc);
        blocks(&mut json).push(json!({ "type": "paragraph", "content": [{ "type": "image", "attrs": { "src": src } }] }));
        let error = doc
            .job(None)
            .docx(&json.to_string())
            .expect_err("no picture");
        assert!(error.contains(says), "{error}");
    }
}

fn base64_of(bytes: &[u8]) -> String {
    media::base64(bytes)
}

#[test]
fn boxes_can_be_moved_and_deleted() {
    let doc = open(&rich_body());
    let mut json = content(&doc);
    // The table of contents and an equation go to the top.
    let at = blocks(&mut json)
        .iter()
        .position(|b| b["attrs"]["label"] == "Table of contents")
        .expect("contents");
    let contents = blocks(&mut json).remove(at);
    let equation = block_with(&mut json, "paragraph", "Sum ")["content"]
        .as_array_mut()
        .expect("text")
        .remove(1);
    blocks(&mut json).insert(0, contents);
    blocks(&mut json).insert(1, json!({ "type": "paragraph", "content": [equation] }));
    let (bytes, _) = round_trip(&doc, &json);
    let saved = main_part(&bytes);
    assert!(saved.contains("<w:body><w:sdt><w:sdtPr><w:docPartObj>"));
    assert!(saved.contains("<w:p><m:oMath><m:r><m:t>a+b</m:t></m:r></m:oMath></w:p>"));

    // What came from another document only brings its text.
    let other = open(&rich_body());
    let mut json = content(&doc);
    let foreign = content(&other);
    let foreign = foreign["content"]
        .as_array()
        .and_then(|all| all.iter().find(|b| b["type"] == "docxBlock").cloned());
    let mut foreign = foreign.expect("a box");
    foreign["attrs"]["text"] = "just text".into();
    blocks(&mut json).insert(0, foreign);
    let bytes = save(&doc, &json);
    let mut again = content(&WordDocument::from_bytes(bytes).expect("opens"));
    assert_eq!(blocks(&mut again)[0]["type"], "paragraph");
    assert_eq!(text_of(&blocks(&mut again)[0]), "just text");
}

#[test]
fn a_deleted_paragraph_leaves_the_ends_of_others() {
    let body = "<w:p><w:bookmarkStart w:id=\"3\" w:name=\"wide\"/><w:r><w:t>a</w:t></w:r></w:p><w:p><w:bookmarkStart w:id=\"4\" w:name=\"own\"/><w:r><w:t>b</w:t></w:r><w:bookmarkEnd w:id=\"4\"/><w:bookmarkEnd w:id=\"3\"/></w:p><w:p><w:pPr><w:sectPr><w:cols w:num=\"2\"/></w:sectPr></w:pPr><w:r><w:t>c</w:t></w:r></w:p><w:p/>";
    let doc = open(body);
    let mut json = content(&doc);
    blocks(&mut json).drain(1..3);
    let saved = main_part(&save(&doc, &json));
    assert!(saved.contains("<w:bookmarkEnd w:id=\"3\"/>"));
    assert!(!saved.contains("own"));
    assert!(saved.contains("<w:p><w:pPr><w:sectPr><w:cols w:num=\"2\"/></w:sectPr></w:pPr></w:p>"));
}

#[test]
fn the_page_is_read_and_changed() {
    let doc = open(&rich_body());
    let page = doc.page();
    assert_eq!(
        (page.width_pt, page.height_pt),
        (841.9, 595.3),
        "most of the text is on turned pages"
    );
    assert_eq!(page.header_text, "");

    let doc = open("<w:p><w:r><w:t>Hello</w:t></w:r></w:p>");
    let page = doc.page();
    assert_eq!((page.width_pt, page.margin_left), (595.3, 85.05));
    assert_eq!(
        (page.header_text.as_str(), page.footer_text.as_str()),
        ("Relatório", "Company")
    );
    assert!(page.page_numbers);

    let mut new = page.clone();
    new.width_pt = 841.9;
    new.height_pt = 595.3;
    new.margin_top = 36.0;
    new.header_text = "Relatório & contas\nSegunda linha".to_owned();
    new.page_numbers = false;
    let bytes = save_with(&doc, Some(new.clone()), &content(&doc));
    assert_eq!(
        WordDocument::from_bytes(bytes.clone())
            .expect("opens")
            .page(),
        new
    );
    let saved = main_part(&bytes);
    assert!(saved.contains(r#"<w:pgSz w:w="16838" w:h="11906" w:orient="landscape"/><w:pgMar w:top="720" w:right="1701""#), "{saved}");
    let header = part(&bytes, "word/header1.xml");
    assert!(
        header.contains(r#"<w:jc w:val="right"/></w:pPr><w:r><w:rPr><w:b/></w:rPr>"#),
        "{header}"
    );
    let footer = part(&bytes, "word/footer1.xml");
    assert!(
        footer.contains("Company") && !footer.contains("PAGE"),
        "{footer}"
    );

    // Text may reach over the sides of the page, as it does in some files.
    new.margin_left = -18.0;
    let bytes = save_with(&doc, Some(new.clone()), &content(&doc));
    assert_eq!(WordDocument::from_bytes(bytes).expect("opens").page(), new);

    new.margin_left = 800.0;
    assert!(new.check().is_err());
}

#[test]
fn a_header_keeps_its_pictures_and_numbers() {
    let names = DOCUMENT_HEAD.split(['<', '>']).nth(3).expect("a tag");
    let names = names.trim_start_matches("w:document");
    let text = |text: &str| format!("<w:r><w:t xml:space=\"preserve\">{text}</w:t></w:r>");
    let field = |name: &str| {
        format!(
            "<w:r><w:fldChar w:fldCharType=\"begin\"/></w:r><w:r><w:instrText> {name} </w:instrText></w:r><w:r><w:fldChar w:fldCharType=\"separate\"/></w:r><w:r><w:t>1</w:t></w:r><w:r><w:fldChar w:fldCharType=\"end\"/></w:r>"
        )
    };
    // One picture that the text knows as well, and one that only the header has.
    for id in ["rId11", "rId12"] {
        let logo = format!("<w:r>{}</w:r>", DRAWING.replace("rId11", id));
        // What is in the header, what the user makes of its text, and the order things are in then.
        let cases = [
            (
                format!("{logo}{}", text("Contoso")),
                "Contoso Ltd",
                vec!["<w:drawing>", "Contoso", " Ltd"],
            ),
            (
                format!("{}{logo}{}", text("© 2024 "), text(" Contoso")),
                "Contoso © 2025",
                vec!["Contoso", "2025", "<w:drawing>"],
            ),
            (
                format!(
                    "{}{}{}{}",
                    text("Contract 2024 Page "),
                    field("PAGE"),
                    text(" of "),
                    field("NUMPAGES")
                ),
                "Contract 2025 Page  of",
                vec![
                    "Contract ",
                    "2025",
                    " Page ",
                    " PAGE ",
                    " of ",
                    " NUMPAGES ",
                ],
            ),
            (
                format!("{}{}", text("Quarterly "), field("PAGE")),
                "Quarterly report",
                vec!["Quarterly ", "report ", " PAGE "],
            ),
            (
                format!("{}</w:p><w:p>{logo}", text("Contoso")),
                "Contoso Ltd",
                vec!["Contoso", " Ltd", "<w:drawing>"],
            ),
        ];
        for (inner, new, order) in cases {
            let parts = [
                (
                    "word/header1.xml",
                    format!("<w:hdr {names}><w:p>{inner}</w:p></w:hdr>").into_bytes(),
                ),
                (
                    "word/_rels/header1.xml.rels",
                    RELATIONS
                        .replace("rId11", id)
                        .replace("image1", if id == "rId11" { "image1" } else { "image2" })
                        .into_bytes(),
                ),
                ("word/media/image2.png", pixel()),
            ];
            let bytes = Package::open(package("<w:p/>"))
                .and_then(|package| {
                    package.save(&parts.map(|(name, bytes)| (name.to_owned(), Some(bytes))))
                })
                .expect("a package");
            let doc = WordDocument::from_bytes(bytes).expect("opens");
            let mut page = doc.page();
            page.header_text = new.to_owned();
            let bytes = save_with(&doc, Some(page.clone()), &content(&doc));
            assert_eq!(
                WordDocument::from_bytes(bytes.clone())
                    .expect("opens")
                    .page(),
                page
            );
            let saved = part(&bytes, "word/header1.xml");
            let mut rest = saved.as_str();
            for thing in order {
                let found = rest.split_once(thing);
                rest = found
                    .unwrap_or_else(|| panic!("no {thing} in its place: {saved}"))
                    .1;
            }
            assert_eq!(saved.contains(id), inner.contains(id), "{saved}");
        }
    }
}

#[test]
fn a_page_gets_a_header_and_numbers() {
    let doc = WordDocument::create().expect("a new document");
    let mut page = doc.page();
    assert_eq!(
        (page.width_pt, page.height_pt, page.margin_top),
        (595.3, 841.9, 72.0)
    );
    page.header_text = "Título".to_owned();
    page.page_numbers = true;
    page.width_pt = 500.0;
    let bytes = save_with(&doc, Some(page.clone()), &content(&doc));
    let saved = main_part(&bytes);
    assert!(saved.find("Reference") < saved.find("<w:pgSz"), "{saved}");
    let again = WordDocument::from_bytes(bytes).expect("opens");
    assert_eq!(again.page(), page);
}

/// What an editor without any file behind it sends.
fn new_text() -> Value {
    json!({ "type": "doc", "content": [
        { "type": "paragraph", "attrs": { "styleId": "Title" }, "content": [{ "type": "text", "text": "Título" }] },
        { "type": "heading", "attrs": { "level": 1, "styleId": "Heading1" }, "content": [{ "type": "text", "text": "Primeiro" }] },
        { "type": "paragraph", "attrs": { "textAlign": "justify" }, "content": [
            { "type": "text", "text": "Plain, " },
            { "type": "text", "text": "bold", "marks": [{ "type": "bold" }] },
            { "type": "text", "text": ", " },
            { "type": "text", "text": "all", "marks": [
                { "type": "italic" }, { "type": "underline" }, { "type": "strike" },
                { "type": "highlight", "attrs": { "color": "#ffff00" } },
                { "type": "textStyle", "attrs": { "color": "#c00000", "fontFamily": "Georgia", "fontSize": "14.5pt", "backgroundColor": "#ddeeff" } }] },
            { "type": "text", "text": "2", "marks": [{ "type": "superscript" }] },
            { "type": "text", "text": "code", "marks": [{ "type": "code" }] },
            { "type": "text", "text": "link", "marks": [{ "type": "link", "attrs": { "href": "https://example.org/" } }] },
            { "type": "hardBreak" },
            { "type": "text", "text": "after\ttab  two spaces" }] },
        { "type": "bulletList", "content": [
            { "type": "listItem", "content": [
                { "type": "paragraph", "attrs": { "styleId": "ListParagraph" }, "content": [{ "type": "text", "text": "um" }] },
                { "type": "orderedList", "attrs": { "start": 3 }, "content": [
                    { "type": "listItem", "content": [{ "type": "paragraph", "attrs": { "styleId": "ListParagraph" }, "content": [{ "type": "text", "text": "três" }] }] }] }] },
            { "type": "listItem", "content": [{ "type": "paragraph", "attrs": { "styleId": "ListParagraph" }, "content": [{ "type": "text", "text": "dois" }] }] }] },
        { "type": "table", "content": [
            { "type": "tableRow", "content": [
                { "type": "tableHeader", "attrs": { "colspan": 2, "rowspan": 1, "colwidth": [200, 100], "background": "#f2f2f2" }, "content": [paragraph("Cabeça")] }] },
            { "type": "tableRow", "attrs": { "height": 40 }, "content": [
                { "type": "tableCell", "attrs": { "colspan": 1, "rowspan": 2, "colwidth": [200], "background": "#ffeeaa" }, "content": [paragraph("alto")] },
                cell("b", 100)] },
            { "type": "tableRow", "content": [cell("c", 100)] }] },
        { "type": "pageBreak" },
        { "type": "paragraph", "attrs": { "indentLeft": 36, "indentFirst": -18, "spaceBefore": 6, "spaceAfter": 0, "lineHeight": 1.5 },
            "content": [{ "type": "text", "text": "fim" }] }
    ] })
}

#[test]
fn a_new_document_is_made_from_json() {
    let doc = WordDocument::create().expect("a new document");
    round_trip(&doc, &new_text());

    // Without the settings Word needs, they are filled in.
    let bare = json!({ "type": "doc", "content": [
        { "type": "table", "content": [{ "type": "tableRow", "content": [
            { "type": "tableHeader", "content": [{ "type": "paragraph" }] },
            { "type": "tableCell", "content": [{ "type": "paragraph" }] }] }] },
        { "type": "taskList", "content": [
            { "type": "taskItem", "attrs": { "checked": true }, "content": [paragraph("done")] },
            { "type": "taskItem", "attrs": { "checked": false }, "content": [paragraph("open")] }] },
        { "type": "blockquote", "content": [paragraph("said")] },
        { "type": "codeBlock", "content": [{ "type": "text", "text": "a = 1\n  b = 2" }] },
        { "type": "horizontalRule" }
    ] });
    let bytes = save(&doc, &bare);
    let again = WordDocument::from_bytes(bytes).expect("opens");
    assert_eq!(
        again.plain_text(),
        "\t\n☑ done\n☐ open\nsaid\na = 1\n  b = 2\n\n"
    );
    assert_eq!(doc.plain_text_of(bare.to_string()), Ok(again.plain_text()));
    let mut shown = content(&again);
    assert_eq!(
        block_with(&mut shown, "paragraph", "said")["attrs"]["styleId"],
        "Quote"
    );

    let empty = save(&doc, &json!({ "type": "doc", "content": [] }));
    assert_eq!(
        WordDocument::from_bytes(empty).expect("opens").plain_text(),
        ""
    );
}

#[test]
fn styles_tell_how_text_looks() {
    let doc = open(&rich_body());
    let styles = doc.styles();
    assert_eq!(
        (styles[0].id.as_str(), styles[0].kind.as_str()),
        ("", "default")
    );
    assert_eq!(
        (styles[0].font_family.as_str(), styles[0].font_size_pt),
        ("Calibri", 11.0)
    );
    assert_eq!(
        (styles[0].space_after, styles[0].line_height),
        (8.0, 259.0 / 240.0)
    );
    let heading = styles
        .iter()
        .find(|style| style.id == "Ttulo1")
        .expect("the heading");
    assert_eq!(heading.heading_level, 1);
    assert_eq!(heading.font_family, "Calibri Light");
    assert_eq!(heading.color.as_deref(), Some("#2f5496"));
    assert!(heading.bold && heading.quick_style);
    assert_eq!((heading.space_before, heading.space_after), (12.0, 8.0));
}

#[test]
fn styles_tell_the_space_in_lists_and_tables() {
    let styles = WordDocument::create().unwrap().styles();
    let named = |name: &str| styles.iter().find(|style| style.name == name).unwrap();
    assert!(named("List Paragraph").contextual_spacing);
    assert!(!styles[0].contextual_spacing);
    // Text is closer together in a table than around it.
    let grid = named("Table Grid");
    assert_eq!(grid.kind, "table");
    assert_eq!((grid.space_after, grid.line_height), (0.0, 1.0));
}

#[test]
fn notes_say_what_is_not_shown() {
    let notes = open(&rich_body()).notes();
    for word in [
        "Comments",
        "Tracked",
        "Hidden",
        "Footnotes",
        "Text boxes",
        "Equations",
        "sections",
        "letters",
    ] {
        assert!(
            notes.iter().any(|note| note.contains(word)),
            "{word}: {notes:?}"
        );
    }
    assert!(
        WordDocument::create()
            .expect("a new document")
            .notes()
            .is_empty()
    );
}

#[test]
fn damaged_files_are_refused_in_plain_words() {
    let refused = |bytes: Vec<u8>, says: &str| match WordDocument::from_bytes(bytes) {
        Ok(_) => panic!("opened: {says}"),
        Err(error) => assert!(error.contains(says), "{error}"),
    };
    refused(Vec::new(), "not a Word document");
    refused(b"hello".to_vec(), "not a Word document");
    refused(vec![0xD0, 0xCF, 0x11, 0xE0, 0, 0], "password");
    refused(b"PK\x03\x04 and nothing else".to_vec(), "damaged");
    refused(
        Package::default().save(&[]).expect("an empty package"),
        "not a Word document",
    );

    let with = |name: &str, text: &str| {
        Package::open(package("<w:p/>"))
            .and_then(|package| package.save(&[(name.to_owned(), Some(text.as_bytes().to_vec()))]))
            .expect("a package")
    };
    refused(with("word/document.xml", "<w:document"), "damaged");
    refused(with("word/document.xml", "<a><b></a>"), "damaged");
    refused(
        with("word/document.xml", "<workbook/>"),
        "not a Word document",
    );
    refused(
        with("word/document.xml", &format!("<w:document {W}/>")),
        "no text",
    );
    refused(
        with(
            "word/document.xml",
            "<!DOCTYPE x [<!ENTITY a \"b\">]><x>&a;</x>",
        ),
        "must not have",
    );
    refused(with("word/styles.xml", "<w:styles>"), "damaged");
    let deep = format!("<w:document {W}><w:body>{}", "<w:sdt>".repeat(100_000));
    refused(with("word/document.xml", &deep), "too deeply");

    // Every way to cut a file short, and a wrong byte here and there.
    let whole = package(&rich_body());
    for at in (0..whole.len()).step_by(97) {
        let _ = WordDocument::from_bytes(whole[..at].to_vec());
        let mut wrong = whole.clone();
        wrong[at] ^= 0x55;
        if let Ok(doc) = WordDocument::from_bytes(wrong) {
            let _ = doc.job(None).docx(&doc.content());
        }
    }
    // The XML itself, cut and mixed up.
    let xml = main_part(&whole);
    for at in (0..xml.len())
        .step_by(211)
        .filter(|at| xml.is_char_boundary(*at))
    {
        let swapped = format!(
            "{}<w:tbl><w:tr/><w:tr><w:tc/></w:tr></w:tbl>{}",
            &xml[..at],
            &xml[at..]
        );
        if let Ok(doc) = WordDocument::from_bytes(with("word/document.xml", &swapped)) {
            let _ = doc.job(None).docx(&doc.content());
        }
    }
}

#[test]
fn a_bomb_does_not_unpack() {
    let zeros = vec![b' '; 300 * 1024 * 1024];
    let bomb = Package::open(package("<w:p/>"))
        .and_then(|package| package.save(&[("word/styles.xml".to_owned(), Some(zeros))]))
        .expect("a package");
    assert!(bomb.len() < 1024 * 1024);
    let error = WordDocument::from_bytes(bomb).err().expect("refused");
    assert!(error.contains("too large"), "{error}");
}

#[test]
fn json_that_is_no_document_is_refused() {
    let doc = WordDocument::create().expect("a new document");
    for json in ["", "[]", "{\"type\":\"paragraph\"}", "{\"type\":\"doc\""] {
        assert!(doc.job(None).docx(json).is_err());
    }
    // Strange values are taken for what they can mean.
    let odd = json!({ "type": "doc", "content": [
        { "type": "heading", "attrs": { "level": 99, "src": -5, "textAlign": 7 } },
        { "type": "paragraph", "attrs": { "src": 1e300, "indentLeft": 1e300, "lineHeight": -1 }, "content": [
            { "type": "text", "text": "\u{0}\u{1}bell\u{7}", "marks": [{ "type": "textStyle", "attrs": { "fontSize": "huge", "color": "none" } }] },
            { "type": "docxInline", "attrs": { "id": "i999-0-5", "text": "x" } }] },
        { "type": "table" },
        { "type": "table", "content": [{ "type": "tableRow" }, { "type": "tableRow", "content": [
            { "type": "tableCell", "attrs": { "colspan": 0, "rowspan": 900 } }] }] }
    ] });
    let bytes = save(&doc, &odd);
    assert!(
        WordDocument::from_bytes(bytes)
            .expect("opens")
            .plain_text()
            .contains("bellx")
    );
}

#[test]
fn a_part_in_utf_16_is_read() {
    let xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-16\"?><w:document {W}><w:body><w:p><w:r><w:t>Olá</w:t></w:r></w:p></w:body></w:document>"
    );
    let mut wide = vec![0xFF, 0xFE];
    wide.extend(xml.encode_utf16().flat_map(u16::to_le_bytes));
    let bytes = Package::open(package("<w:p/>"))
        .and_then(|package| package.save(&[("word/document.xml".to_owned(), Some(wide))]))
        .expect("a package");
    let doc = WordDocument::from_bytes(bytes).expect("opens");
    assert_eq!(doc.plain_text(), "Olá\n");
    let mut json = content(&doc);
    blocks(&mut json).push(paragraph("Mais"));
    let bytes = save(&doc, &json);
    assert!(main_part(&bytes).starts_with("<?xml version=\"1.0\" encoding=\"UTF-8\"?>"));
}

#[test]
fn another_prefix_for_word_is_understood() {
    let xml = "<ns0:document xmlns:ns0=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"><ns0:body><ns0:p><ns0:r><ns0:t>One two</ns0:t></ns0:r></ns0:p></ns0:body></ns0:document>";
    let bytes = Package::open(package("<w:p/>"))
        .and_then(|package| {
            package.save(&[(
                "word/document.xml".to_owned(),
                Some(xml.as_bytes().to_vec()),
            )])
        })
        .expect("a package");
    let doc = WordDocument::from_bytes(bytes).expect("opens");
    let mut json = content(&doc);
    json["content"][0]["content"][0]["text"] = "One more two".into();
    round_trip(&doc, &json);
}

/// Opens every document in the folder COMMAHASH_DOCX_FOLDER, saves it as it is and again with each
/// text changed, and puts the changed ones in COMMAHASH_DOCX_OUT for other programs to check.
#[test]
#[ignore = "needs a folder of documents"]
fn documents_in_a_folder_survive() {
    let folder = std::env::var("COMMAHASH_DOCX_FOLDER").expect("COMMAHASH_DOCX_FOLDER");
    let out = std::env::var("COMMAHASH_DOCX_OUT").ok();
    let (mut opened, mut refused, mut wrong) = (0, 0, 0);
    let mut files: Vec<_> = std::fs::read_dir(folder)
        .expect("the folder")
        .flatten()
        .map(|entry| entry.path())
        .collect();
    files.sort();
    for path in files {
        let name = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let bytes = std::fs::read(&path).expect("a file");
        let started = std::time::Instant::now();
        let doc = match WordDocument::from_bytes(bytes.clone()) {
            Ok(doc) => doc,
            Err(error) => {
                refused += 1;
                println!("REFUSED {name}: {error}");
                continue;
            }
        };
        opened += 1;
        let read = started.elapsed();
        let mut json = content(&doc);
        let mut problem = |text: String| {
            wrong += 1;
            println!(
                "WRONG {name}: {}",
                text.chars().take(700).collect::<String>()
            );
        };
        match doc.job(None).docx(&json.to_string()) {
            Ok(saved) if saved == bytes => {}
            Ok(_) => problem("saving without a change changed the file".to_owned()),
            Err(error) => problem(format!("unchanged: {error}")),
        }
        let before = started.elapsed();
        let pdf = doc.job(None).pdf(&json.to_string());
        let drawn = started.elapsed() - before;
        match pdf {
            Ok(pdf) => {
                if let Some(out) = &out {
                    std::fs::write(std::path::Path::new(out).join(format!("{name}.pdf")), pdf)
                        .expect("a file is written");
                }
            }
            Err(error) => problem(format!("PDF: {error}")),
        }
        each(&mut json, "text", &mut |node| {
            node["text"] = format!("{}é", text_of(node)).into()
        });
        match doc.job(None).docx(&json.to_string()) {
            Ok(saved) => {
                match WordDocument::from_bytes(saved.clone()) {
                    Ok(again) => {
                        if let Some(text) =
                            difference(&plain(&content(&again)), &plain(&json), String::new())
                        {
                            problem(text);
                        }
                    }
                    Err(error) => problem(format!("does not open again: {error}")),
                }
                if let Some(out) = &out {
                    std::fs::write(std::path::Path::new(out).join(&name), saved)
                        .expect("a file is written");
                }
            }
            Err(error) => problem(format!("changed: {error}")),
        }
        let time = started.elapsed();
        if time.as_secs() >= 2 {
            println!("SLOW {name}: {time:?}, of it opening {read:?}, PDF {drawn:?}");
        }
    }
    println!("{opened} opened, {refused} refused, {wrong} wrong");
}

/// How long a long document takes. Run it with --release.
#[test]
fn headings_have_the_numbers_of_the_saved_file() {
    let doc = WordDocument::from_bytes(package(
        r#"<w:p><w:pPr><w:pStyle w:val="Ttulo1"/></w:pPr><w:r><w:t>One</w:t></w:r></w:p><w:p><w:pPr><w:pStyle w:val="Ttulo2"/></w:pPr><w:r><w:t>Two</w:t></w:r></w:p><w:p><w:pPr><w:pStyle w:val="Ttulo1"/></w:pPr><w:r><w:t>Three</w:t></w:r></w:p>"#,
    ))
    .expect("opens");
    assert!(doc.has_numbered_headings());
    let numbers = heading_numbers(&doc.content());
    assert_eq!(numbers.len(), 3);
    assert!(
        numbers.iter().all(|number| !number.is_empty()),
        "{numbers:?}"
    );

    // One more in front of the last: it takes that one's number.
    let mut json: Value = serde_json::from_str(&doc.content()).unwrap();
    let mut added = json["content"][2].clone();
    added["attrs"]["src"] = Value::Null;
    added["content"][0]["text"] = "New".into();
    json["content"].as_array_mut().unwrap().insert(2, added);
    let saved = Document::open(doc.job(None).docx(&json.to_string()).unwrap()).unwrap();
    let after = heading_numbers(&saved.json);
    assert_eq!(after[..3], numbers[..]);
    assert_ne!(after[3], numbers[2]);
    assert!(!WordDocument::create().unwrap().has_numbered_headings());
}

#[test]
#[ignore = "measures time"]
fn a_long_document_is_quick() {
    let words = "Lorem ipsum dolor sit amet consectetur adipiscing elit sed do eiusmod tempor incididunt ut labore";
    let mut body = String::new();
    // About ten blocks and 450 words a page.
    for page in 0..300 {
        let _ = write!(
            body,
            "<w:p><w:pPr><w:pStyle w:val=\"Ttulo1\"/></w:pPr><w:r><w:t>Page {page}</w:t></w:r></w:p>"
        );
        for para in 0..6 {
            let _ = write!(
                body,
                "<w:p w:rsidR=\"00112233\"><w:pPr><w:jc w:val=\"both\"/></w:pPr><w:r><w:t xml:space=\"preserve\">{words} {words} </w:t></w:r><w:r><w:rPr><w:b/><w:i/></w:rPr><w:t xml:space=\"preserve\">{para} bold </w:t></w:r><w:r><w:t>{words} {words}.</w:t></w:r></w:p>"
            );
        }
        body.push_str(&item(1, 0, words));
        body.push_str(&item(1, 1, words));
        if page % 3 == 0 {
            body.push_str(&table());
        }
    }
    let bytes = package(&body);
    let mut started = std::time::Instant::now();
    let mut lap = |what: &str| {
        println!("{what}: {:?}", started.elapsed());
        started = std::time::Instant::now();
    };
    let doc = WordDocument::from_bytes(bytes).expect("opens");
    lap("open");
    let text = doc.content();
    println!(
        "{} KB of XML, {} KB of JSON",
        body.len() / 1024,
        text.len() / 1024
    );
    let mut json: Value = serde_json::from_str(&text).expect("JSON");
    lap("read JSON (test only)");
    doc.job(None).docx(&text).expect("saves");
    lap("save without a change");
    block_with(&mut json, "paragraph", "3 bold")["content"][0]["text"] = "Changed words ".into();
    let one = json.to_string();
    each(&mut json, "text", &mut |node| {
        node["text"] = format!("{} more", text_of(node)).into()
    });
    let all = json.to_string();
    lap("edit (test only)");
    doc.job(None).docx(&one).expect("saves");
    lap("save one changed paragraph");
    doc.job(None).docx(&all).expect("saves");
    lap("save with every text changed");
    let pdf = doc.job(None).pdf(&text);
    lap("make a PDF");
    println!("PDF: {:?}", pdf.map(|pdf| pdf.len()));
}

/// A PDF of the document; none on a computer without fonts.
fn pdf_of(doc: &WordDocument, page: Option<NativeWordPage>, json: &Value) -> Option<Vec<u8>> {
    let pdf = match doc.job(page).pdf(&json.to_string()) {
        Err(error) if error.contains("no font") => return None,
        pdf => pdf.expect("a PDF"),
    };
    if let Ok(out) = std::env::var("COMMAHASH_DOCX_OUT") {
        let name = std::thread::current()
            .name()
            .unwrap_or_default()
            .replace("word::tests::", "");
        std::fs::write(format!("{out}/{name}.pdf"), &pdf).expect("a file is written");
    }
    Some(pdf)
}

/// Words in a PDF and where they start.
struct Shown {
    x: f32,
    y: f32,
    text: String,
}

/// Reads our own PDFs back: what each page shows, by what its fonts say about their signs.
fn read_pdf(pdf: &[u8]) -> Vec<Vec<Shown>> {
    let text = String::from_utf8_lossy(pdf);
    assert!(pdf.starts_with(b"%PDF-1.4") && pdf.ends_with(b"%%EOF\n"));
    let after = |text: &str, name: &str| -> usize {
        let rest = text
            .split(name)
            .nth(1)
            .unwrap_or_else(|| panic!("{name} in {text}"));
        rest.trim_start()
            .split(|c: char| !c.is_ascii_digit())
            .next()
            .unwrap_or("")
            .parse()
            .expect("a number")
    };
    let table = &pdf[after(&text, "startxref\n")..];
    let table = String::from_utf8_lossy(table);
    let places: Vec<usize> = table
        .lines()
        .filter(|line| line.ends_with(" n "))
        .map(|line| line[..10].parse().expect("a place"))
        .collect();
    let object = |number: usize| {
        let object = &pdf[places[number - 1]..];
        let start = format!("{number} 0 obj\n");
        assert!(object.starts_with(start.as_bytes()), "object {number}");
        &object[start.len()..]
    };
    let words = |number: usize| {
        let object = object(number);
        let end = object
            .windows(7)
            .position(|word| word == b"\nendobj")
            .expect("an end");
        String::from_utf8_lossy(&object[..end.min(1_000_000)]).into_owned()
    };
    let unpacked = |number: usize| {
        let object = object(number);
        let start = object
            .windows(8)
            .position(|word| word == b"\nstream\n")
            .expect("a stream")
            + 8;
        let mut out = String::new();
        std::io::Read::read_to_string(
            &mut flate2::read::ZlibDecoder::new(&object[start..]),
            &mut out,
        )
        .expect("text");
        out
    };
    let hex = |text: &str| -> Vec<u16> {
        let parts = text
            .as_bytes()
            .chunks(4)
            .map(|part| std::str::from_utf8(part).expect("a code"));
        parts
            .map(|part| u16::from_str_radix(part, 16).expect("a code"))
            .collect()
    };

    let mut fonts: std::collections::HashMap<String, std::collections::HashMap<u16, String>> =
        Default::default();
    let resources = words(3);
    for font in resources
        .split("/XObject")
        .next()
        .unwrap_or("")
        .split("/F")
        .skip(2)
    {
        let (name, rest) = font.split_once(' ').expect("a font");
        let number = rest
            .split(' ')
            .next()
            .unwrap_or("")
            .parse()
            .expect("a number");
        let signs = unpacked(after(&words(number), "/ToUnicode"));
        let signs = signs.lines().filter_map(|line| {
            let (code, sign) = line
                .strip_prefix('<')?
                .strip_suffix('>')?
                .split_once("> <")?;
            Some((hex(code)[0], String::from_utf16_lossy(&hex(sign))))
        });
        fonts.insert(name.to_owned(), signs.collect());
    }

    let pages = (1..=places.len())
        .map(words)
        .filter(|object| object.starts_with("<</Type/Page/"));
    pages
        .map(|page| {
            let drawing = unpacked(after(&page, "/Contents"));
            let lines = drawing
                .lines()
                .filter_map(|line| Some(line.split_once("BT /F")?.1));
            lines
                .map(|line| {
                    let words: Vec<&str> = line.split(' ').collect();
                    let at = words
                        .iter()
                        .position(|word| *word == "Tm")
                        .expect("a place");
                    let codes = line
                        .split('<')
                        .skip(1)
                        .flat_map(|part| hex(part.split('>').next().unwrap_or("")));
                    Shown {
                        x: words[at - 2].parse().expect("a length"),
                        y: words[at - 1].parse().expect("a length"),
                        text: codes.map(|code| fonts[words[0]][&code].as_str()).collect(),
                    }
                })
                .collect()
        })
        .collect()
}

fn all_text(page: &[Shown]) -> String {
    page.iter()
        .map(|shown| shown.text.as_str())
        .collect::<Vec<_>>()
        .join("|")
}

#[test]
fn a_rich_document_becomes_a_pdf() {
    let doc = open(&rich_body());
    let Some(pdf) = pdf_of(&doc, None, &content(&doc)) else {
        return;
    };
    let pages = read_pdf(&pdf);
    // A turned section, one that is not turned, and a page break in it.
    assert!(pages.len() >= 3, "{}", pages.len());
    let first = all_text(&pages[0]);
    for words in [
        "1|Introdução",
        "The quick |brown| fox & the lazy dog",
        "the site",
        "In the box",
        "•|First bullet",
        "1.|One",
        "a)|One a",
    ] {
        assert!(first.contains(words), "{words} in {first}");
    }
    assert!(!first.contains("removed") && !first.contains("secret"));
    let lowest = pages[0]
        .iter()
        .min_by(|a, b| a.y.total_cmp(&b.y))
        .expect("text");
    assert!(
        lowest.text.contains("A note"),
        "a footnote is at the foot of the page, not {}",
        lowest.text
    );
    // The first section has no header, the second has one with the number of the page.
    assert!(!first.contains("Relatório"));
    let last = all_text(&pages[pages.len() - 1]);
    for words in [
        "Relatório".to_owned(),
        "Company".to_owned(),
        format!("Page {}", pages.len()),
    ] {
        assert!(last.contains(&words), "{words} in {last}");
    }
    // Without a font that has the letters, as on a bare Linux, each is a question mark.
    let no_font = cfg!(target_os = "linux") && last.contains("???");
    assert!(last.contains("日本語") || no_font, "日本語 in {last}");
    // From right to left, in the shapes the letters have in a word.
    let arabic = pages[pages.len() - 1]
        .iter()
        .find(|shown| shown.text.contains('ﻢ') || shown.text.contains('م'));
    let arabic = arabic.expect("Arabic text");
    assert!(arabic.x > 300.0, "it ends at the right edge");
    let text = String::from_utf8_lossy(&pdf);
    assert!(text.contains("/URI(https://example.org/field)") && text.contains("/Subtype/Image"));
    assert!(
        text.contains("/MediaBox[0 0 841.9 595.3]") && text.contains("/MediaBox[0 0 595.3 841.9]")
    );
}

#[test]
fn a_new_document_becomes_a_pdf() {
    let doc = WordDocument::create().expect("a new document");
    let mut page = doc.page();
    page.header_text = "Relatório".to_owned();
    page.page_numbers = true;
    let Some(pdf) = pdf_of(&doc, Some(page), &new_text()) else {
        return;
    };
    let pages = read_pdf(&pdf);
    assert_eq!(pages.len(), 2);
    let first = all_text(&pages[0]);
    for words in ["Título", "Primeiro", "•|um", "3.|três", "Cabeça", "alto"] {
        assert!(first.contains(words), "{words} in {first}");
    }
    for (at, page) in pages.iter().enumerate() {
        assert_eq!(
            page.iter()
                .filter(|shown| shown.text == "Relatório" && shown.y > 770.0)
                .count(),
            1
        );
        assert_eq!(
            page.iter()
                .filter(|shown| shown.text == (at + 1).to_string() && shown.y < 72.0)
                .count(),
            1
        );
    }
    let empty = json!({ "type": "doc", "content": [] });
    assert_eq!(
        read_pdf(&pdf_of(&doc, None, &empty).expect("a PDF")).len(),
        1
    );
}

#[test]
fn a_long_table_goes_on_with_its_heading() {
    let doc = WordDocument::create().expect("a new document");
    let mut rows = vec![json!({ "type": "tableRow", "content": [
        { "type": "tableHeader", "attrs": { "colwidth": [200] }, "content": [paragraph("Heading")] },
        { "type": "tableHeader", "attrs": { "colwidth": [200] }, "content": [paragraph("Other")] }] })];
    rows.extend((0..120).map(|row| json!({ "type": "tableRow", "content": [cell(&format!("Row {row}"), 200), cell("x", 200)] })));
    // One row is longer than a page.
    let long: Vec<Value> = (0..100)
        .map(|line| paragraph(&format!("Line {line}")))
        .collect();
    rows.push(json!({ "type": "tableRow", "content": [
        { "type": "tableCell", "attrs": { "colwidth": [200] }, "content": long }, cell("beside", 200)] }));
    let Some(pdf) = pdf_of(
        &doc,
        None,
        &json!({ "type": "doc", "content": [{ "type": "table", "content": rows }] }),
    ) else {
        return;
    };
    let pages = read_pdf(&pdf);
    assert!(pages.len() > 3);
    let mut seen = Vec::new();
    for page in &pages {
        assert_eq!(
            page.iter().filter(|shown| shown.text == "Heading").count(),
            1,
            "every page starts with it"
        );
        assert!(
            page.iter().all(|shown| shown.y > 70.0 && shown.y < 771.0),
            "nothing is outside the text"
        );
        let words = page.iter().map(|shown| shown.text.clone());
        seen.extend(words.filter(|text| text.starts_with("Row") || text.starts_with("Line")));
    }
    let wanted = (0..120)
        .map(|row| format!("Row {row}"))
        .chain((0..100).map(|line| format!("Line {line}")));
    assert_eq!(seen, wanted.collect::<Vec<_>>());
}

#[test]
fn text_stands_where_its_paragraph_says() {
    let doc = WordDocument::create().expect("a new document");
    let aligned = |align: &str| json!({ "type": "paragraph", "attrs": { "textAlign": align }, "content": [{ "type": "text", "text": align }] });
    let long = "word ".repeat(60);
    let json = json!({ "type": "doc", "content": [
        aligned("left"), aligned("center"), aligned("right"),
        { "type": "paragraph", "attrs": { "indentLeft": 36, "indentFirst": 18, "spaceBefore": 30 }, "content": [{ "type": "text", "text": long }] }] });
    let Some(pdf) = pdf_of(&doc, None, &json) else {
        return;
    };
    let page = &read_pdf(&pdf)[0];
    let place = |text: &str| {
        page.iter()
            .find(|shown| shown.text == text)
            .map(|shown| shown.x)
            .expect("the text")
    };
    assert_eq!(place("left"), 72.0);
    assert!(place("center") > 250.0 && place("center") < 300.0);
    assert!(place("right") > 480.0 && place("right") < 523.0);
    let lines: Vec<&Shown> = page
        .iter()
        .filter(|shown| shown.text.starts_with("word"))
        .collect();
    assert!(lines.len() > 2);
    assert_eq!((lines[0].x, lines[1].x), (126.0, 108.0));
    let above = page
        .iter()
        .find(|shown| shown.text == "right")
        .expect("the text")
        .y;
    assert!(above - lines[0].y > 30.0);
}

#[test]
fn pictures_go_into_a_pdf() {
    let doc = WordDocument::create().expect("a new document");
    let uri = |kind: &str, bytes: &[u8]| format!("data:image/{kind};base64,{}", base64_of(bytes));
    let picture = |src: String| json!({ "type": "paragraph", "content": [{ "type": "image", "attrs": { "src": src, "width": 40, "height": 20 } }] });
    let mut clear = std::io::Cursor::new(Vec::new());
    image::RgbaImage::from_pixel(4, 2, image::Rgba([10, 20, 30, 128]))
        .write_to(&mut clear, image::ImageFormat::Png)
        .expect("a picture");
    let mut palette = std::io::Cursor::new(Vec::new());
    image::RgbImage::from_pixel(4, 2, image::Rgb([200, 20, 30]))
        .write_to(&mut palette, image::ImageFormat::Gif)
        .expect("a picture");
    // The frame of a JPEG with four colors.
    let jpeg = b"\xFF\xD8\xFF\xEE\x00\x0EAdobe\x00\x64\x00\x00\x00\x00\x00\xFF\xC0\x00\x14\x08\x00\x02\x00\x04\x04\x01\x11\x00\x02\x11\x00\x03\x11\x00\x04\x11\x00\xFF\xD9";
    let json = json!({ "type": "doc", "content": [
        picture(uri("png", clear.get_ref())), picture(uri("gif", palette.get_ref())), picture(uri("jpeg", jpeg)), picture(uri("png", &pixel()))] });
    let Some(pdf) = pdf_of(&doc, None, &json) else {
        return;
    };
    let text = String::from_utf8_lossy(&pdf);
    assert_eq!(
        text.matches("/Subtype/Image").count(),
        5,
        "four pictures and a mask"
    );
    assert_eq!(text.matches("/SMask").count(), 1);
    assert!(text.contains("/DeviceCMYK/Decode[1 0 1 0 1 0 1 0]/Filter/DCTDecode"));
    assert!(
        text.contains("/Predictor 15"),
        "a plain PNG goes in as it is"
    );
}

#[test]
fn a_picture_as_high_as_the_page_comes_right_after_its_break() {
    let doc = WordDocument::create().expect("a new document");
    let src = format!("data:image/png;base64,{}", base64_of(&pixel()));
    let json = json!({ "type": "doc", "content": [
        paragraph("before"), { "type": "pageBreak" },
        { "type": "paragraph", "content": [{ "type": "image", "attrs": { "src": src, "width": 400, "height": 4000 } }] }] });
    let Some(pdf) = pdf_of(&doc, None, &json) else {
        return;
    };
    assert_eq!(read_pdf(&pdf).len(), 2);
}

#[test]
fn arabic_keeps_its_letters_in_a_font_without_them() {
    let doc = WordDocument::create().expect("a new document");
    let text = |marks: Value| json!({ "type": "paragraph", "content": [{ "type": "text", "text": "سلام", "marks": marks }] });
    let json = json!({ "type": "doc", "content": [
        text(json!([{ "type": "textStyle", "attrs": { "fontFamily": "Consolas" } }]))] });
    let Some(pdf) = pdf_of(&doc, None, &json) else {
        return;
    };
    let shown = all_text(&read_pdf(&pdf)[0]);
    // From left to right: meem, lam with alef, seen. Without any font for them, each is a question mark.
    let no_font = cfg!(target_os = "linux") && shown.contains("??");
    assert!(
        shown.contains("\u{FEE1}\u{FEFC}\u{FEB3}") || no_font,
        "{shown}"
    );
}

#[test]
fn odd_numbers_do_not_break_a_pdf() {
    let mut body = String::new();
    for n in [i32::MIN, -1, 0, 1, i32::MAX] {
        let _ = write!(
            body,
            r#"<w:p><w:pPr><w:pBdr><w:top w:val="single" w:sz="{n}"/><w:left w:val="single" w:sz="{n}"/></w:pBdr><w:tabs><w:tab w:val="right" w:leader="dot" w:pos="{n}"/></w:tabs><w:spacing w:before="{n}" w:after="{n}" w:line="{n}"/><w:ind w:left="{n}" w:right="{n}" w:hanging="{n}"/></w:pPr><w:r><w:rPr><w:sz w:val="{n}"/></w:rPr><w:tab/><w:t>odd {n}</w:t></w:r></w:p>"#
        );
        for rule in ["exact", "atLeast"] {
            let _ = write!(
                body,
                r#"<w:p><w:pPr><w:spacing w:line="{n}" w:lineRule="{rule}"/></w:pPr><w:r><w:t>{rule}</w:t></w:r></w:p>"#
            );
        }
        let _ = write!(
            body,
            r#"<w:tbl><w:tblPr><w:tblInd w:w="{n}"/><w:tblCellMar><w:left w:w="{n}"/><w:top w:w="{n}"/></w:tblCellMar></w:tblPr><w:tblGrid><w:gridCol w:w="{n}"/><w:gridCol/></w:tblGrid><w:tr><w:trPr><w:trHeight w:val="{n}"/></w:trPr><w:tc><w:tcPr><w:gridSpan w:val="{n}"/></w:tcPr><w:p><w:r><w:t>cell {n}</w:t></w:r></w:p></w:tc></w:tr></w:tbl>"#
        );
        let _ = write!(
            body,
            r#"<w:p><w:pPr><w:sectPr><w:pgSz w:w="{n}" w:h="{n}"/><w:pgMar w:top="{n}" w:left="{n}" w:right="{n}" w:bottom="{n}" w:header="{n}" w:footer="{n}"/><w:pgNumType w:start="{n}" w:fmt="lowerRoman"/></w:sectPr></w:pPr></w:p>"#
        );
    }
    let doc = open(&body);
    let Some(pdf) = pdf_of(&doc, None, &content(&doc)) else {
        return;
    };
    assert!(pdf.len() < 3_000_000, "{}", pdf.len());
    assert!(!String::from_utf8_lossy(&pdf).contains("NaN") && !read_pdf(&pdf).is_empty());
}
