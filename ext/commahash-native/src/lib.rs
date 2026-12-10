//! Native Rust data, Markdown/Obsidian, and export engine for **CommaHash**.
//!
//! Imported from TSX as `commahash-native`. TypeScript declarations are generated
//! automatically into `.nsh/types/commahash-native.d.ts` by `nsh check` / `nsh build`.

mod csv;
mod export;
mod markdown;

use nsh_core::prelude::*;

pub use csv::{CsvNative, CsvSheet, NativeCsvColumnMeta, NativeCsvDocument};
pub use markdown::{
    MarkdownNative, NativeDocumentStats, NativeExportBlock, NativeExtractedFrontmatter,
    NativeFrontmatterProp, NativeHeading, NativeInlineRun, NativeListItem, NativeReadingChunk,
};

/// Native module entrypoint exported to CommaHash TSX as `commahash-native`.
#[native_module("commahash-native")]
fn native(registry: &mut Registry) {
    registry
        .class::<CsvSheet>()
        .module::<CsvNative>()
        .module::<MarkdownNative>();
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
        let md232k = make_markdown(380);

        println!(
            "SIZES | csv25k={:.2}MB csv50k={:.2}MB csv100k={:.2}MB md232k={}KB",
            csv25k.len() as f64 / 1_048_576.0,
            csv50k.len() as f64 / 1_048_576.0,
            csv100k.len() as f64 / 1_048_576.0,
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
            assert!(!s10.serialize().is_empty());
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
            assert!(!s25.serialize().is_empty());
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
    }
}
