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
pub use export::{ExportNative, NativeAssetPair, NativeExportOptions, NativePageRows};
pub use markdown::{
    MarkdownDoc, MarkdownNative, NativeDocumentStats, NativeExtractedFrontmatter,
    NativeFrontmatterProp, NativeHeading, NativeReadingChunk,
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
        let folder = std::env::temp_dir().join(format!("commahash-bench-{}", std::process::id()));
        let options = NativeExportOptions {
            title: "Benchmark".to_owned(),
            margin_mm: 25.0,
            show_header: true,
            show_footer: true,
            include_frontmatter: true,
            doc_path: None,
            vault_root: None,
            vault_assets: Vec::new(),
        };
        let paper = export::Paper {
            title: "Benchmark",
            margin_mm: 25.0,
            header: true,
            footer: true,
        };
        let out = |name: &str| folder.join(name).to_string_lossy().into_owned();
        for (name, sheet) in [("csv1500x12", &s1500), ("csv10k", &s10)] {
            run_bench(&format!("{name} PDF"), || {
                export::export_csv_pdf(sheet.data_ref(), paper, &out("csv.pdf")).unwrap();
            });
            run_bench(&format!("{name} DOCX"), || {
                export::export_csv_docx(sheet.data_ref(), paper, &out("csv.docx")).unwrap();
            });
        }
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
                    assert!(md_doc.lay_out_a4(options.clone()) > 500);
                }
            },
        );
        for (name, source) in [("md75k", &md75k), ("md232k", &md232k)] {
            run_bench(&format!("{name} PDF"), || {
                export::export_note_pdf(source, &options, &out("note.pdf")).unwrap();
            });
            run_bench(&format!("{name} DOCX"), || {
                export::export_note_docx(source, &options, &out("note.docx")).unwrap();
            });
        }
        let _ = std::fs::remove_dir_all(&folder);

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
        run_bench("md232k reading chunks and headings", || {
            let mut doc = MarkdownDoc::new(md232k.clone());
            assert!(doc.reading_chunk_count(3200) > 0);
            assert_eq!(doc.headings().len(), 380);
        });
        run_bench("md232k toggle_task_in_markdown", || {
            assert!(!MarkdownNative::toggle_task_in_markdown(md232k.clone(), 50, true).is_empty());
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
}
