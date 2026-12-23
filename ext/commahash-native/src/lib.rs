//! Native Rust data, Markdown/Obsidian, and export engine for **CommaHash**.
//!
//! Imported from TSX as `commahash-native`. TypeScript declarations are generated
//! automatically into `.nsh/types/commahash-native.d.ts` by `nsh check` / `nsh build`.

mod csv;
mod export;
mod markdown;
mod search;
mod system;
mod textio;
mod vault;
mod word;
mod workbook;

use nsh_core::prelude::*;

pub use csv::{CsvNative, CsvSheet, NativeCsvColumnMeta, NativeCsvDocument};
pub use export::{
    ExportNative, NativeAssetPair, NativeDocxHyperlink, NativeDocxImageInput, NativeDocxXmlOutput,
    NativeImageRef, NativePdfImageInput, NativePreparedPng,
};
pub use markdown::{
    MarkdownDoc, MarkdownNative, NativeDocumentStats, NativeExportBlock,
    NativeExtractedFrontmatter, NativeFrontmatterProp, NativeHeading, NativeInlineRun,
    NativeListItem, NativeReadingChunk,
};
pub use search::{NativeSearchFile, NativeSearchLine, NativeSearchResult, SearchNative};
pub use system::{
    NativeDefaultAppsStatus, NativeFileFormatStatus, NativeRegisterResult, SystemNative,
};
pub use textio::{NativeTextFormat, TextNative};
pub use vault::{
    NativeSubdirEntry, NativeVaultAsset, NativeVaultFile, NativeVaultNode, NativeVaultScanResult,
    VaultNative,
};
pub use word::{NativeWordPage, NativeWordStyle, WordDocument};
pub use workbook::{
    NativeBorderLine, NativeBorderStyle, NativeCell, NativeCellAlign, NativeCellBorders,
    NativeCellInput, NativeCellKind, NativeCellLook, NativeCellMatch, NativeCellRange,
    NativeCellVerticalAlign, NativeChart, NativeChartChange, NativeChartData, NativeChartKind,
    NativeChartSeries, NativeDefinedName, NativeFindOptions, NativeFindResult,
    NativeFormulaFunction, NativeFormulaReference, NativePasteMode, NativePrintOptions,
    NativePrintResult, NativeRangeSummary, NativeReplaceResult, NativeSheetRange,
    NativeSheetWindow, NativeSizeSpan, NativeSizes, NativeWorkbookSheet, Workbook,
};

/// Native module entrypoint exported to CommaHash TSX as `commahash-native`.
#[native_module("commahash-native")]
fn native(registry: &mut Registry) {
    registry
        .class::<CsvSheet>()
        .class::<MarkdownDoc>()
        .class::<WordDocument>()
        .class::<Workbook>()
        .module::<CsvNative>()
        .module::<MarkdownNative>()
        .module::<ExportNative>()
        .module::<SearchNative>()
        .module::<SystemNative>()
        .module::<TextNative>()
        .module::<VaultNative>();
}

#[cfg(test)]
mod bench_tests {
    use std::time::Instant;

    use super::*;

    fn make_csv(rows: usize, cols: usize) -> String {
        let regions = ["North America", "Europe", "APAC", "LATAM", "MEA"];
        let hdrs = [
            "ID", "Region", "Customer", "ARR", "Growth", "Seats", "Status", "Notes",
        ];
        let mut out = String::with_capacity(rows * 110);
        for c in 0..cols {
            if c > 0 {
                out.push(',');
            }
            if c < hdrs.len() {
                out.push_str(hdrs[c]);
            } else {
                out.push_str(&format!("Col{}", c + 1));
            }
        }
        out.push('\n');
        for i in 0..rows {
            let arr = ((i * 137) % 95_000 + 1200) as f64;
            let growth = (((i * 19) % 120) as i32 - 20) as f64;
            let seats = (i * 7) % 500 + 5;
            let status = if i % 4 == 0 { "Expanding" } else { "Active" };
            let base = format!(
                "{},{},\"Acme Corp {}, Ltd.\",${arr:.2},{growth:.1}%,{seats},{status},Row note for account {} with summary metrics",
                i + 1,
                regions[i % regions.len()],
                i + 1,
                i + 1,
            );
            out.push_str(&base);
            for k in 8..cols {
                out.push_str(&format!(",{}", (i + k) * 3));
            }
            out.push('\n');
        }
        out
    }

    fn make_markdown(sections: usize) -> String {
        let mut out = String::from(
            "---\ntitle: Benchmark Studio Document\nauthor: RusticStack\ntags: [perf, rust, nshm, benchmark]\nstatus: active\nversion: 1.3\n---\n",
        );
        for s in 0..sections {
            out.push_str(&format!(
                "# Section {}: Architecture & Performance\n\nCommaHash unifies **Markdown**, *MDX*, ==Obsidian highlights==, `inline code`, and [[Quarterly Metrics.csv|linked sheets]] in one calm native desktop workspace. %%hidden comment {s}%%\n\n> [!tip]+ Optimization Note {}\n> Native Rust `CsvSheet` keeps off-screen rows out of QuickJS completely.\n\n- [ ] Benchmark task {} for section {}\n- [x] Completed milestone {} in native Rust\n\n| Metric | v1.0.0 | v1.2.0 | Native Rust |\n| :--- | ---: | ---: | ---: |\n| Parse 25k CSV | 2000ms | 115ms | fast |\n| Sort 10k | 984ms | 14ms | fast |\n\n```rust\npub fn fast_path(x: u32) -> u32 {{ x * 2 }}\n```\n\n",
                s + 1,
                s + 1,
                s * 2,
                s + 1,
                s * 2 + 1
            ));
        }
        out
    }

    fn run_bench<F: FnOnce()>(name: &str, f: F) {
        let t0 = Instant::now();
        f();
        let ms = t0.elapsed().as_secs_f64() * 1000.0;
        println!("REL_BENCH | {name} | {ms:.3} ms");
    }

    #[test]
    #[ignore = "manual release benchmark: cargo gc test --release bench_release -- --ignored --nocapture"]
    fn bench_release() {
        let csv10k = make_csv(10_000, 8);
        let csv25k = make_csv(25_000, 8);
        let csv50k = make_csv(50_000, 8);
        let csv100k = make_csv(100_000, 8);
        let csv1500x12 = make_csv(1_500, 12);
        let md75k = make_markdown(120);
        let md232k = make_markdown(380);

        println!(
            "SIZES | csv25k={:.2}MB csv50k={:.2}MB csv100k={:.2}MB md75k={}KB md232k={}KB",
            csv25k.len() as f64 / 1_048_576.0,
            csv50k.len() as f64 / 1_048_576.0,
            csv100k.len() as f64 / 1_048_576.0,
            md75k.len() / 1024,
            md232k.len() / 1024
        );

        run_bench("csv10k detectDelimiter", || {
            let _ = CsvNative::detect_delimiter(csv10k.clone(), None);
        });
        run_bench("csv25k detectDelimiter", || {
            let _ = CsvNative::detect_delimiter(csv25k.clone(), None);
        });

        let mut s10 = CsvSheet::new(String::new(), None, None);
        run_bench("csv10k CsvSheet::new (arena parse)", || {
            s10 = CsvSheet::new(csv10k.clone(), None, None);
        });
        run_bench("csv10k numeric sort (ARR desc, cold)", || {
            assert_eq!(s10.query_view(String::new(), 3, false), 10_000);
        });
        run_bench("csv10k numeric sort (ARR asc, cached col)", || {
            assert_eq!(s10.query_view(String::new(), 3, true), 10_000);
        });
        run_bench("csv10k text sort (Customer asc)", || {
            assert_eq!(s10.query_view(String::new(), 2, true), 10_000);
        });
        run_bench("csv10k serialize", || {
            assert!(!s10.serialize().unwrap().is_empty());
        });

        let mut s25 = CsvSheet::new(String::new(), None, None);
        run_bench("csv25k CsvSheet::new (2.6MB arena parse)", || {
            s25 = CsvSheet::new(csv25k.clone(), None, None);
        });
        run_bench("csv25k numeric sort (ARR desc)", || {
            assert_eq!(s25.query_view(String::new(), 3, false), 25_000);
        });
        run_bench("csv25k filter 'Europe'", || {
            assert_eq!(s25.query_view("Europe".to_owned(), -1, true), 5_000);
        });
        run_bench("csv25k serialize", || {
            assert!(!s25.serialize().unwrap().is_empty());
        });

        let mut s50 = CsvSheet::new(String::new(), None, None);
        run_bench("csv50k CsvSheet::new (5.3MB arena parse)", || {
            s50 = CsvSheet::new(csv50k.clone(), None, None);
        });
        run_bench("csv50k filter 'E'->'Europe' (6 keystrokes)", || {
            for q in ["E", "Eu", "Eur", "Euro", "Europ", "Europe"] {
                let _ = s50.query_view(q.to_owned(), -1, true);
            }
        });
        run_bench("csv50k numeric sort (ARR desc)", || {
            assert_eq!(s50.query_view(String::new(), 3, false), 50_000);
        });
        run_bench("csv50k window_rows(0, 260)", || {
            assert_eq!(s50.window_rows(0, 260, None).len(), 260);
        });

        let mut s100 = CsvSheet::new(String::new(), None, None);
        run_bench("csv100k CsvSheet::new (10.7MB arena parse)", || {
            s100 = CsvSheet::new(csv100k.clone(), None, None);
        });
        run_bench("csv100k filter 'Europe' + sort ARR desc", || {
            assert_eq!(s100.query_view("Europe".to_owned(), 3, false), 20_000);
        });

        let s1500 = CsvSheet::new(csv1500x12, None, None);
        run_bench("csv1500x12 render_pdf_page_streams", || {
            assert!(
                !s1500
                    .render_pdf_page_streams("Metrics".to_owned(), 25.0, true, true)
                    .is_empty()
            );
        });
        run_bench("csv1500x12 render_docx_document_xml", || {
            assert!(
                !s1500
                    .render_docx_document_xml("Metrics".to_owned(), 25.0, true, true)
                    .is_empty()
            );
        });
        run_bench("csv10k FULL binary PDF (parallel layout+zlib)", || {
            let pdf = s10.export_pdf_bytes("csv10k.csv".to_owned(), 25.0, true, true);
            assert!(pdf.starts_with(b"%PDF-1.4") && pdf.len() > 100_000);
        });
        run_bench("csv10k FULL binary DOCX (parallel XML+ZIP)", || {
            let docx = s10.export_docx_bytes("csv10k.csv".to_owned(), 25.0, true, true);
            assert!(docx.starts_with(b"PK\x03\x04") && docx.len() > 50_000);
        });
        let direct_save_path = std::env::temp_dir().join("commahash-bench-csv50k.csv");
        run_bench("csv50k direct-to-disk Rust BufWriter save", || {
            let written = csv::write_csv_data_to_file(
                s50.data_ref(),
                &direct_save_path.to_string_lossy(),
                &NativeTextFormat::default(),
            )
            .expect("write csv50k");
            assert!(written > 4_000_000);
        });
        let _ = std::fs::remove_file(&direct_save_path);

        let mut md_doc = MarkdownDoc::new(make_markdown(1600));
        run_bench(
            "md497k MarkdownDoc 5x cached queries (stats+fm+chunks+A4)",
            || {
                for _ in 0..5 {
                    assert!(md_doc.stats().words > 50_000);
                    assert!(md_doc.raw_frontmatter_yaml().is_some());
                    assert!(md_doc.reading_chunk_count(3200) > 100);
                    assert!(md_doc.a4_page_count(25.0, true) > 500);
                }
            },
        );
        run_bench("md232k FULL binary PDF (native Rust)", || {
            let pdf = ExportNative::export_markdown_pdf_bytes(
                md232k.clone(),
                "Benchmark".to_owned(),
                None,
                None,
                Vec::new(),
                25.0,
                true,
                true,
                true,
            );
            assert!(pdf.starts_with(b"%PDF-1.4"));
        });
        run_bench("md232k FULL binary DOCX (native Rust)", || {
            let docx = ExportNative::export_markdown_docx_bytes(
                md232k.clone(),
                "Benchmark".to_owned(),
                None,
                None,
                Vec::new(),
                25.0,
                true,
                true,
                true,
            );
            assert!(docx.starts_with(b"PK\x03\x04"));
        });

        run_bench("md232k extract_frontmatter x20", || {
            for _ in 0..20 {
                let _ = MarkdownNative::extract_frontmatter(md232k.clone());
            }
        });
        run_bench("md232k compute_document_stats", || {
            assert!(MarkdownNative::compute_document_stats(md232k.clone()).words > 10_000);
        });
        run_bench("md232k preprocess_obsidian_for_preview", || {
            assert!(!MarkdownNative::preprocess_obsidian_for_preview(md232k.clone()).is_empty());
        });
        run_bench("md232k parse_markdown_blocks", || {
            assert!(!MarkdownNative::parse_markdown_blocks(md232k.clone(), true, true).is_empty());
        });
        run_bench("md232k paginate_markdown_for_a4", || {
            assert!(
                !MarkdownNative::paginate_markdown_for_a4(md232k.clone(), 25.0, true).is_empty()
            );
        });
        run_bench("md232k split_markdown_into_reading_chunks", || {
            assert!(
                !MarkdownNative::split_markdown_into_reading_chunks(md232k.clone(), 3200)
                    .is_empty()
            );
        });
        run_bench("md232k extract_headings", || {
            assert_eq!(MarkdownNative::extract_headings(md232k.clone()).len(), 380);
        });
        run_bench("md232k toggle_task_in_markdown", || {
            assert!(!MarkdownNative::toggle_task_in_markdown(md232k.clone(), 50, true).is_empty());
        });

        run_bench("md75k render_markdown_docx_xml", || {
            let out = ExportNative::render_markdown_docx_xml(
                md75k.clone(),
                25.0,
                true,
                true,
                true,
                Vec::new(),
                4,
            );
            assert!(out.document_xml.contains("<w:document"));
        });
        run_bench("md232k render_markdown_docx_xml", || {
            let out = ExportNative::render_markdown_docx_xml(
                md232k.clone(),
                25.0,
                true,
                true,
                true,
                Vec::new(),
                4,
            );
            assert!(out.document_xml.contains("<w:document"));
        });
        run_bench("md75k render_markdown_pdf_streams", || {
            let pages = ExportNative::render_markdown_pdf_streams(
                md75k.clone(),
                "Benchmark".to_owned(),
                25.0,
                true,
                true,
                true,
                Vec::new(),
            );
            assert!(!pages.is_empty());
        });
        run_bench("md232k render_markdown_pdf_streams", || {
            let pages = ExportNative::render_markdown_pdf_streams(
                md232k.clone(),
                "Benchmark".to_owned(),
                25.0,
                true,
                true,
                true,
                Vec::new(),
            );
            assert!(!pages.is_empty());
        });

        // Synthesize a 1200x800 RGBA PNG (color type 6, Paeth filter 4) to benchmark native PNG decode.
        let rgba_png = make_synthetic_rgba_png(1200, 800);
        run_bench("png 1200x800 RGBA prepare_png_for_pdf", || {
            let decoded = ExportNative::prepare_png_for_pdf(rgba_png.clone())
                .expect("synthetic RGBA PNG must decode");
            assert_eq!(decoded.mode, "decoded");
            assert_eq!(decoded.rgb.len(), 1200 * 800 * 3);
            assert_eq!(decoded.alpha.as_ref().map(Vec::len), Some(1200 * 800));
        });

        // Create a temporary 400-file nested vault to benchmark native directory scanning.
        let bench_vault = std::env::temp_dir().join("commahash-bench-vault-400");
        let _ = std::fs::remove_dir_all(&bench_vault);
        for d in 0..20 {
            let sub = bench_vault.join(format!("Folder-{d:02}"));
            std::fs::create_dir_all(&sub).expect("create bench dir");
            for f in 0..20 {
                let ext = if f % 5 == 0 { "csv" } else { "md" };
                std::fs::write(sub.join(format!("doc-{d:02}-{f:02}.{ext}")), "# Note\n")
                    .expect("write bench file");
            }
        }
        run_bench("vault 400-file nested scan_vault_sync", || {
            let res = vault::scan_vault_sync_internal(bench_vault.to_string_lossy().into_owned());
            assert_eq!(res.all_files.len(), 400);
        });
        let _ = std::fs::remove_dir_all(&bench_vault);
    }

    fn make_synthetic_rgba_png(width: u32, height: u32) -> Vec<u8> {
        use std::io::Write as _;

        let stride = (width as usize) * 4;
        let mut raw = Vec::with_capacity((height as usize) * (1 + stride));
        for y in 0..height as usize {
            raw.push(4); // Paeth filter
            for x in 0..width as usize {
                raw.push(((x + y) & 0xff) as u8);
                raw.push(((x * 3) & 0xff) as u8);
                raw.push(((y * 5) & 0xff) as u8);
                raw.push(if (x + y) % 7 == 0 { 180 } else { 255 });
            }
        }

        let mut encoder = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
        encoder.write_all(&raw).expect("zlib compress");
        let idat_data = encoder.finish().expect("zlib finish");

        fn push_chunk(out: &mut Vec<u8>, tag: &[u8; 4], data: &[u8]) {
            out.extend_from_slice(&(data.len() as u32).to_be_bytes());
            out.extend_from_slice(tag);
            out.extend_from_slice(data);
            // Placeholder CRC (not verified by our parser)
            out.extend_from_slice(&0u32.to_be_bytes());
        }

        let mut png = Vec::with_capacity(idat_data.len() + 64);
        png.extend_from_slice(&[0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);
        let mut ihdr = Vec::with_capacity(13);
        ihdr.extend_from_slice(&width.to_be_bytes());
        ihdr.extend_from_slice(&height.to_be_bytes());
        ihdr.extend_from_slice(&[8, 6, 0, 0, 0]); // 8-bit RGBA
        push_chunk(&mut png, b"IHDR", &ihdr);
        push_chunk(&mut png, b"IDAT", &idat_data);
        push_chunk(&mut png, b"IEND", &[]);
        png
    }
}
