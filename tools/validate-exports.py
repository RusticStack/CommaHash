#!/usr/bin/env python3
"""
Independently validates the DOCX and PDF artifacts written by App.test.tsx
to guarantee structural validity across Windows, macOS, and Linux CI runs.
"""

import os
import sys
import xml.etree.ElementTree as ET
import zipfile


def main() -> int:
    out_dir = os.path.join(".nsh", "test-exports")
    docx_path = os.path.join(out_dir, "Welcome-test.docx")
    pdf_path = os.path.join(out_dir, "Welcome-test.pdf")

    if not os.path.isfile(docx_path):
        print(f"error: missing exported DOCX at {docx_path}", file=sys.stderr)
        return 1
    if not os.path.isfile(pdf_path):
        print(f"error: missing exported PDF at {pdf_path}", file=sys.stderr)
        return 1

    with zipfile.ZipFile(docx_path, "r") as zf:
        bad = zf.testzip()
        if bad is not None:
            print(f"error: corrupt ZIP CRC in DOCX entry {bad}", file=sys.stderr)
            return 1
        names = zf.namelist()
        for name in names:
            if name.endswith(".xml") or name.endswith(".rels"):
                ET.fromstring(zf.read(name))

        doc_xml = zf.read("word/document.xml").decode("utf-8")
        for needle in ("Welcome to CommaHash", "Keyboard-First Studio", "<w:tbl>", "<w:drawing>"):
            if needle not in doc_xml:
                print(f"error: DOCX word/document.xml missing expected marker: {needle}", file=sys.stderr)
                return 1
        if not any(n.startswith("word/media/image") for n in names):
            print("error: DOCX archive missing embedded image in word/media/", file=sys.stderr)
            return 1

    with open(pdf_path, "rb") as f:
        raw_pdf = f.read()

    if not raw_pdf.startswith(b"%PDF-1.4"):
        print("error: PDF missing %PDF-1.4 header", file=sys.stderr)
        return 1
    # Names stand with or without a space between them.
    packed_pdf = raw_pdf.replace(b" ", b"")
    for marker in (b"xref", b"startxref", b"%%EOF", b"/Subtype/Image", b"/Filter/FlateDecode"):
        if marker not in packed_pdf:
            print(f"error: PDF missing expected marker: {marker!r}", file=sys.stderr)
            return 1

    print(
        f"Export validation passed: DOCX={os.path.getsize(docx_path)} bytes, "
        f"PDF={len(raw_pdf)} bytes"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
