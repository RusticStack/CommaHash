# Changelog

All notable changes to **CommaHash** are documented in this file.

## [v1.1.0] — 2026-12-10

### Performance, Memory & Tracing Overhaul

Full end-to-end CPU, memory, mount-commit (`nsh test --trace`), and native Direct2D (`nsh test --target windows --fps`) profiling and optimization pass — zero removed features, identical UI and UX.

#### Benchmark Results (v1.0.0 → v1.1.0)

| Workload | v1.0.0 | v1.1.0 | Speedup / Reduction |
| --- | ---: | ---: | ---: |
| **CSV 10k rows:** `detectCsvDelimiter` | 146 ms | **1 ms** | **146× faster** |
| **CSV 25k rows:** `detectCsvDelimiter` | 350 ms | **2 ms** | **175× faster** |
| **CSV 10k rows:** `parseCsv` | 505 ms | **42 ms** | **12.0× faster** |
| **CSV 25k rows (2.6 MB):** `parseCsv` | >2,000 ms (killed) | **122 ms** | **>16× faster** |
| **CSV 10k rows:** numeric sort (`ARR desc`) | 984 ms | **67 ms** | **14.7× faster** |
| **CSV 10k rows:** text sort (`Customer asc`) | 121 ms | **62 ms** | **2.0× faster** |
| **CSV 10k / 25k:** `serializeCsv` | 109 / >250 ms | **78 / 154 ms** | **1.4–1.6× faster** |
| **Markdown 232 KB:** `extractFrontmatter` (×20) | 165 ms | **2 ms** | **82.5× faster** |
| **Markdown 232 KB:** `computeDocumentStats` | 172 ms / keystroke | **26 ms** (**0 ms** on keystroke) | **6.6× (debounced)** |
| **Markdown 232 KB:** `preprocessObsidianForPreview` | 128 ms | **12 ms** | **10.7× faster** |
| **Markdown 232 KB:** `parseMarkdownBlocks` | 258 ms | **40 ms** | **6.5× faster** |
| **Markdown 232 KB:** `paginateMarkdownForA4` | 284 ms | **26 ms** | **10.9× faster** |
| **Markdown 232 KB:** `extractHeadings` | 128 ms | **5 ms** | **25.6× faster** |
| **Markdown 232 KB:** `toggleTaskInMarkdown` | 65 ms | **4 ms** | **16.3× faster** |
| **Export:** 75 KB Markdown + PNG → DOCX | 858 ms | **48 ms** | **17.9× faster** |
| **Export:** 75 KB Markdown + PNG → PDF | 766 ms | **145 ms** | **5.3× faster** |
| **Export:** 1,500×12 CSV → PDF | >2,000 ms (killed) | **111 ms** | **>18× faster** |
| **Export:** 1,500×12 CSV → DOCX | ~626 ms | **94 ms** | **~6.7× faster** |
| **Export:** `buildZipArchive` (1.4 MB XML) | 129 ms | **9 ms** | **14.3× faster** |
| **Vault scan:** 400 nested files (20 dirs) | 20 ms | **8 ms** | **2.5× faster** |
| **Live UI:** Open 3,000-row CSV in `DataTable` | 910 ms | **63 ms** | **14.4× faster** |
| **Live UI:** Filter 3,000-row CSV (`Europe`) | 441 ms | **36 ms** | **12.3× faster** |
| **Live UI:** Clear filter + add row (3k CSV) | 1,081 ms | **145 ms** | **7.5× faster** |
| **Live UI:** Switch 3,001-row CSV → A4 Preview (137 pages) | 3,479 ms | **184 ms** | **18.9× faster** |
| **Live UI:** Switch 80 KB Markdown → A4 Preview | 501 ms | **177 ms** | **2.8× faster** |
| **Engine trace:** First-frame total / commit | 98.0 ms / 71.4 ms | **30.3 ms / 16.2 ms** | **3.2× / 4.4× faster** |
| **Engine trace:** Source-mode toggle node leak (5× toggles) | 552 → 1,422 (**+870 leaked**) | **606 → 606 (0 leaked)** | **Leak eliminated** |
| **Engine trace:** Alive view nodes at end of suite | 1,155 nodes | **455 nodes** | **60.6% fewer nodes** |
| **Memory:** 80-edit undo stack (232 KB MD / 2.6 MB CSV) | 37 MB / 416 MB | **< 10 KB** | **>3,000× lower RAM** |
| **Windows portable exe:** Warm launch & idle CPU | 1,340 ms (cold), 0.00% idle | **299 ms** (warm), **0.00% idle**, 91.6 MB WS | **Instant launch** |

#### Key Optimizations
- **Fine-grained per-tab reactivity & delta-compressed undo (`src/store.ts`):** Split monolithic `_tabs` array updates into per-tab reactive signals (`title`, `kind`, `viewMode`, `dirty`, `content`, `externalRevision`, `parsedCsv`, `docStats`) with prefix/suffix text delta patches and structural CSV undo operations. Parallelized startup `Storage.getItem` reads.
- **Zero-leak pooled Source Editor & silent background UI (`DocumentWorkspace.tsx`, `SourceEditor.tsx`, `CommandPalette.tsx`, `TitleBarHeader.tsx`, `TabStrip.tsx`, `StatusBar.tsx`, `MarkdownLiveEditor.tsx`, `FrontmatterBar.tsx`):** Pooled a single lazy-mounted `<SourceEditor>` hidden via `display: "none"` to eliminate the +375 leaked nodes per `Ctrl+E` toggle; short-circuited `CommandPalette` while closed; eliminated per-keystroke OS menu bar rebuilds, tab-strip re-renders, YAML frontmatter re-parses, and synchronous Markdown serialization (140 ms debounce with synchronous flush before save/export/mode-switch).
- **Windowed CSV DataTable & Virtualized A4 Sheets (`CsvTableView.tsx`, `DataViews.tsx`, `A4Preview.tsx`):** Shared cached `CsvDocument` across table, status bar, and A4 preview; direct in-memory CSV cell/row/column mutations with lazy serialization; direct `string[][]` array rows (no per-row dictionary allocations) with sliding-window virtualization (`rowCount` / `dataStart` / `onVisibleRowsChange`); virtualized `<List>` A4 page sheets for both Markdown and CSV.
- **C-native parsers, parallel vault scanning & native Rust export compression (`csv.ts`, `obsidian.ts`, `vaultFs.ts`, `zipBuilder.ts`, `pdfExporter.ts`, `docxExporter.ts`):** O(1) 5-line CSV delimiter detection, QuickJS C-native `split()` unquoted line fast path with full RFC 4180 multiline quote handling, zero-regex `parseNumericCell`, Schwartzian `Float64Array` numeric sorting, cached row search haystacks, zero-alloc `computeDocumentStats`, hoisted module RegExps, parallel `Promise.all` vault walking, single-pass native Rust `zlib.gzipSync` DEFLATE + CRC-32 for `.docx` archives, 128-entry `Float32Array` PDF glyph-width LUT, O(W) incremental line wrapping, batched PDF table row streams, and async yields preventing QuickJS 2,000 ms call-budget interruptions on large exports.

---

## [v1.0.0] — 2026-12-10

- Initial public release of **CommaHash** under **RusticStack** for Windows (Win32 + Direct2D), macOS (AppKit, Apple Silicon & Intel), and Linux (GTK 4).
- Integrated title-bar tabs, floating rounded canvas shell, system-aware neutral Dark/Light themes, Command Palette (`Ctrl+P` / `Ctrl+Shift+P` / `Ctrl+K`), vault explorer with inline filtering, Live Rich-Text Editor, Obsidian Reading View (13 callouts, frontmatter, wikilinks, embeds, tasks, MDX), virtualized Source Editor, interactive CSV/TSV DataTable, A4 Page Preview, and zero-dependency PDF 1.4 & DOCX export.
