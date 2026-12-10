# Changelog

All notable changes to **CommaHash** are documented in this file.

## [v1.3.0] — 2026-12-10

### Native Rust Engine (`ext/commahash-native`)

Moved the CSV/TSV data engine, Markdown/Obsidian processing pipeline, and tabular PDF/DOCX export generators out of QuickJS into a zero-`unsafe` native Rust `nshm` extension crate (`ext/commahash-native`) compiled directly into CommaHash's native binary — zero removed features, identical UI and UX, and a 40 KB smaller JS bundle (`344 KB`).

#### Cumulative Benchmark Results (`v1.0.0` → `v1.1.0` → `v1.2.0` → `v1.3.0`)

| Workload | `v1.0.0` | `v1.1.0` | `v1.2.0` | **`v1.3.0` (Rust `--release`)** | **Total Gain vs `v1.0.0`** |
| --- | ---: | ---: | ---: | ---: | ---: |
| **CSV 10k / 25k:** `detectDelimiter` | 146 / 350 ms | 1 / 2 ms | 1 / 2 ms | **`0.48 / 0.71 ms`** | **304× – 490×** |
| **CSV 10k rows:** parse | 505 ms | 42 ms | ~38 ms | **`2.47 ms`** | **204× faster** |
| **CSV 25k rows (2.6 MB):** parse | >2,000 ms (killed) | 122 ms | 115 ms | **`6.17 ms`** | **>324× faster** |
| **CSV 50k rows (5.3 MB):** parse | unusable | — | ~186 ms | **`11.20 ms`** | **~17× vs v1.2** |
| **CSV 100k rows (10.7 MB):** parse | unusable | — | ~380 ms | **`22.92 ms`** | **467 MB/s native** |
| **CSV 10k rows:** numeric sort (`cold` / `cached`) | 984 ms | 67 ms | 14 ms | **`2.45 / 0.72 ms`** | **402× – 1,367×** |
| **CSV 10k rows:** text sort (`Customer asc`) | 121 ms | 62 ms | ~60 ms | **`0.50 ms`** | **244× faster** |
| **CSV 10k / 25k:** serialize | 109 / >250 ms | 78 / 154 ms | 78 / 154 ms | **`2.29 / 4.46 ms`** | **48× – >56×** |
| **CSV 50k rows:** 6-keystroke filter (`E`→`Europe`) | unusable | — | 137 ms | **`9.64 ms`** | **14.2× vs v1.2** |
| **CSV 50k rows:** `windowRows(0, 260)` | — | — | — | **`0.44 ms`** | **0 off-screen JS allocs** |
| **CSV 100k rows:** filter + sort (`ARR desc`) | unusable | — | — | **`18.20 ms`** | **Instant at 100k rows** |
| **CSV 1,500×12:** PDF page streams / DOCX XML | >2,000 / ~626 ms | 111 / 94 ms | 111 / 94 ms | **`6.53 / 4.61 ms`** | **>306× / ~136×** |
| **Markdown 232 KB:** `computeDocumentStats` | 172 ms | 26 ms | 10 ms | **`0.18 ms`** | **972× faster** |
| **Markdown 232 KB:** `preprocessObsidianForPreview` | 128 ms | 12 ms | 12 ms | **`1.02 ms`** | **125× faster** |
| **Markdown 232 KB:** `parseMarkdownBlocks` | 258 ms | 40 ms | 40 ms | **`5.34 ms`** | **48× faster** |
| **Markdown 232 KB:** `paginateMarkdownForA4` | 284 ms | 26 ms | 26 ms | **`3.51 ms`** | **81× faster** |
| **Markdown 232 KB:** `splitMarkdownIntoReadingChunks` | — | — | ~15 ms | **`0.79 ms`** | **~19× vs v1.2** |
| **Markdown 232 KB:** `extractHeadings` | 128 ms | 5 ms | 5 ms | **`0.99 ms`** | **130× faster** |
| **Markdown 232 KB:** `toggleTaskInMarkdown` | 65 ms | 4 ms | 4 ms | **`0.28 ms`** | **232× faster** |

#### What's New in `v1.3.0`
- **Flat-arena native CSV engine (`ext/commahash-native/src/csv.rs`, `CsvSheet`, `CsvNative`):** Stores all cells in a 2-allocation contiguous UTF-8 arena (`arena: String` + compact `CellSpan` table) so off-screen rows in 50k–100k+ row CSVs never allocate QuickJS strings or arrays. Loads disk CSVs straight into Rust via `CsvSheet.fromFile` without allocating multi-MB strings in QuickJS until Source mode or Save. Includes vectorized ASCII search haystacks with incremental prefix narrowing, cached parsed numeric columns, `f64::total_cmp` numeric sorting, case-insensitive natural text sorting, in-place cell/row/column mutations, and single-pass RFC 4180 serialization.
- **Native Rust Markdown & Obsidian engine (`ext/commahash-native/src/markdown.rs`, `MarkdownNative`):** Single-pass UTF-8 implementations for reading statistics, frontmatter extraction, Obsidian callout/comment/pagebreak preprocessing, task checkbox toggling, heading extraction, Reading View section chunking, block + inline AST parsing, and A4 pagination.
- **Native Rust CSV PDF & DOCX builders (`ext/commahash-native/src/export.rs`):** Generates complete OOXML `word/document.xml` and PDF 1.4 A4 page streams directly from `CsvSheet`'s UTF-8 arena with zero intermediate JS cell marshaling.
- **Zero-`unsafe` Rust CI integration:** Added `clippy --all-targets -- -D warnings` gating, Linux GTK 4 dev headers, and Cargo target caching across `.github/workflows/ci.yml` and `.github/workflows/release.yml`.

---

## [v1.2.0] — 2026-12-10

### Round 2 Deep Performance Optimization & Cross-Platform Release

Builds on `v1.1.0` with a second profiling and optimization pass targeting QuickJS hot loops, large-document Reading View virtualization, zero-teardown `Ctrl+E` Source peeks, and 50,000-row CSV scalability — zero removed features, identical UI and UX.

#### Cumulative Benchmark Results (`v1.0.0` → `v1.1.0` → `v1.2.0`)

| Workload / Metric | `v1.0.0` | `v1.1.0` | `v1.2.0` | Total Speedup / Reduction |
| --- | ---: | ---: | ---: | ---: |
| **First frame (`--trace`)** | 98.0 ms | 30.3 ms | **13.4 ms** | **7.3× faster** |
| **Alive view nodes after 3× `Ctrl+E`** | 1,155 (+375/toggle) | 455 (0 leaked) | **455 (0 leaked)** | **−60.6% nodes** |
| **`Ctrl+E` Live ↔ Source round-trip** | full teardown + leak | 253 ops / 22.1 ms | **8 ops / 9.9 ms** | **31× fewer ops** |
| **CSV 10k rows:** numeric sort (`ARR desc`) | 984 ms | 67 ms | **14 ms** | **70.3× faster** |
| **CSV 10k / 25k:** `detectCsvDelimiter` | 146 / 350 ms | 1 / 2 ms | **1 / 2 ms** | **146–175× faster** |
| **CSV 25k rows (2.6 MB):** `parseCsv` | >2,000 ms (killed) | 122 ms | **115 ms** | **>17× faster** |
| **Markdown 232 KB:** `computeDocumentStats` | 172 ms / keystroke | 26 ms | **10 ms** (debounced) | **17.2× faster** |
| **Markdown 80 KB:** Reading View switch | 454 ms | 159 ms | **48 ms** | **9.5× faster** |
| **Markdown 80 KB:** Source Editor switch | — | 70 ms | **22 ms** | **3.2× faster** |
| **CSV 3,001 rows:** A4 Preview (137 pages) | 3,479 ms | 184 ms | **< 20 ms** | **>170× faster** |
| **CSV 50,000 rows (5.2 MB):** open / filter / 2,273-page A4 | unusable | — | **186 ms / 137 ms / 57 ms** | **Smooth at 50k rows** |
| **Export:** 75 KB Markdown → PDF / DOCX | 766 ms / 858 ms | 30 ms / 13 ms | **30 ms / 13 ms** | **25.5× / 66× faster** |
| **Export:** 1,500×12 CSV → PDF / DOCX | >2,000 ms / ~626 ms | 111 ms / 94 ms | **111 ms / 94 ms** | **>18× / ~6.7× faster** |
| **Memory:** 80-edit undo stack (232 KB MD / 2.6 MB CSV) | 37 MB / 416 MB | < 10 KB | **< 10 KB** | **>3,000× lower RAM** |

#### What's New in `v1.2.0`
- **C-native `BigUint64Array` numeric CSV sorting & zero-wrapper index pipeline (`src/lib/csv.ts`, `CsvTableView.tsx`):** Replaced `IndexedCsvRow[]` object arrays with flat `Int32Array` row-index buffers (`filterAndSortCsvIndices`, 4 bytes/row), packed IEEE-754 order-preserving 43-bit float keys + 20-bit indices into `BigUint64Array` sorted natively in C with exact 64-bit tie refinement, added a C-native `Number()` fast path in `parseNumericCell`, batch-lowercased 4,096-row search haystacks with `O(subset)` incremental prefix narrowing while typing, and added a uniform-width single-slice `parseCsv` fast path.
- **Virtualized Reading View & C-native Markdown stats (`src/lib/obsidian.ts`, `MarkdownDocumentView.tsx`):** Added fence-aware `splitMarkdownIntoReadingChunks` (preserving global task checkbox offsets) powering a virtualized `<List>` Reading View for documents > 12 KB, and switched `computeDocumentStats` to C-native `match(/\S+/g)` and `split("\n")`.
- **Lazy per-page CSV slicing in A4 Preview (`A4Preview.tsx`):** Eliminated eager `rows.slice()` allocations across every A4 sheet; each sheet slices only when mounted inside the virtualized `<List>`.
- **Zero-teardown Source peeks (`DocumentWorkspace.tsx`, `MarkdownLiveEditor.tsx`):** Preserves the active tab's non-source surface (`display: "none"`) during Source mode peeks (`Ctrl+E`) and skips redundant `session.setContent(...)` calls when returning to Live mode with an unchanged body.
- **Cross-platform CI stability (`App.test.tsx`, `parsers.test.ts`):** Updated A4 virtualization test assertions for deterministic behavior across smaller virtual displays on Windows/macOS CI runners and added IEEE-754 edge-case unit tests (`-0`, `±1e200`, ties, empty cells, Reading View chunk offsets).

---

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
