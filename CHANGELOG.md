# Changelog

All notable changes to **CommaHash** are documented in this file.

## [v1.4.1] — 2026-12-11

### In-App Default File Associations, Zero-Wait Cold Double-Click Launch & Fast Fat-LTO CI/Release

Adds an in-app **Default File Associations** manager (App Menu, native OS menu, and Command Palette) so you can set CommaHash as your default desktop app for Markdown, MDX, Obsidian, CSV, and TSV files — paired with a zero-wait cold-launch file fast path that opens a double-clicked 50,000-row CSV in **~428 ms** and a large 77 KB Markdown document in **~289 ms** from a cold start.

#### Startup, Cold Double-Click & UI Performance (`v1.2.0` → `v1.3.0` → `v1.4.0` → `v1.4.1`)

| Workload / Metric | `v1.2.0` | `v1.3.0` | `v1.4.0` | **`v1.4.1`** |
| --- | ---: | ---: | ---: | ---: |
| **Normal Launch (`CommaHash.exe`):** window / priv RAM | 299 ms / 91.6 MB WS | 367 ms / 117.2 MB | 222 ms / 83.4 MB | **`234 ms` / `81.1 MB` priv (`0 ms` idle)** |
| **Cold Double-Click (50k-row / 4.7 MB CSV):** doc ready | — | — | — | **`428 ms` (`100.1 MB` priv, `0 ms` idle)** |
| **Cold Double-Click (77 KB Markdown):** doc ready | — | — | — | **`289 ms` (virtualized Reading View)** |
| **UI Trace:** Frame 1 commit / initial workspace mount | 13.4 ms | 670 ops / 130 nodes | 416 ops / 53.4 ms | **`414 ops / 76 nodes` (`30.9–35.9 ms` mount)** |
| **UI Trace:** `Ctrl+E` Live ↔ Source round-trip | ~22 ms | 64.1 ms | 18.9 ms | **`16.7 ms` (`7 ops`/dir)** |
| **CSV Table Initial Window:** JS rows bridged on open | 260 rows | 260 rows | 260 rows | **`96 rows` (2.7× fewer initial JS allocs)** |
| **Windows Default Apps Check (8 formats):** | — | — | — | **`< 1 ms` (in-process `winreg`, 0 subprocesses)** |
| **CSV 100k rows (10.7 MB):** native zero-copy parse | ~380 ms | 22.92 ms | 10.66 ms | **`10.66 ms` (`1.005 GB/s`)** |
| **Markdown 75 KB / 232 KB:** native DOCX XML | 13 / ~45 ms | ~13 / ~45 ms | 0.91 / 3.13 ms | **`0.91 / 3.13 ms`** |
| **Markdown 75 KB / 232 KB:** native PDF streams | 30 / ~95 ms | ~30 / ~95 ms | 2.73 / 6.38 ms | **`2.73 / 6.38 ms`** |

#### What's New in `v1.4.1`
- **In-App Default File Associations (`ext/commahash-native/src/system.rs`, `DefaultAppsDialog.tsx`, `TitleBarHeader.tsx`, `CommandPalette.tsx`):**
  - Open **CommaHash Menu → Default File Associations…** or press `Ctrl+K` → **Set CommaHash as Default App…** to choose which formats (`.md`, `.markdown`, `.mdx`, `.mdown`, `.mkd`, `.csv`, `.tsv`, and optional `.txt`) open in CommaHash by default.
  - **Windows:** Zero-`unsafe`, in-process per-user HKCU registration via `winreg` (`< 1 ms`, zero UAC prompts, zero console flashes), registering `CommaHash.Markdown` / `CommaHash.CSV` ProgIDs, `OpenWithProgids`, `Applications\CommaHash.exe`, and `RegisteredApplications` — supporting both installed and single-file portable (`COMMAHASH_PORTABLE_EXE`) builds, plus a 1-click **Windows Default Apps…** deep link (`ms-settings:defaultapps?registeredAppUser=CommaHash`) for extensions previously locked by Windows `UserChoice`.
  - **Linux & macOS:** Writes `~/.local/share/applications/dev.commahash.desktop.desktop` + `xdg-mime default` on Linux, and registers `CommaHash.app` with LaunchServices (`lsregister`) on macOS.
  - Includes a clean **Remove** action to unregister CommaHash cleanly and guards dev/test hosts from ever touching real OS associations.
- **Zero-Wait Cold-Launch Direct-File Fast Path (`src/store.ts`, `App.tsx`, `TitleBarHeader.tsx`, `CsvTableView.tsx`):**
  - Reads OS launch file arguments (`SystemNative.launchFileArgs()`) at millisecond 0 and starts `initializeWorkspace()` at the top of `Root()` so disk I/O overlaps with Win32 window creation.
  - Double-clicking a CSV or Markdown file skips waiting on `Storage`, `Welcome.md`, and vault directory scanning — opening and painting the target document in the very first `batch()`, then populating the parent folder asynchronously in the background.
  - Large Markdown/MDX documents (`> 48 KB`) automatically open in CommaHash's virtualized Reading View (`< 15 ms` paint instead of blocking RichEditor mount), with 1-click switching to Live or Source anytime.
  - Reduced initial CSV sliding window (`260 → 96` rows, `2.7×` fewer initial QuickJS strings) and deferred the native OS application menu build until `workspaceReady()`.
- **Faster Fat-LTO CI & Windows-First Releases (`.github/workflows/ci.yml`, `.github/workflows/release.yml`):**
  - Preserved full Fat LTO (`lto = "fat"`, `codegen-units = 1`) for compact release binaries while parallelizing CI `Test` + `Package`, unifying warm lowercase Cargo caches between `main` and `v*` tags, cross-compiling macOS `x64` on Apple Silicon (`macos-14`), and publishing Windows release artifacts first while macOS, Linux, and `SHA256SUMS.txt` attach progressively.

---

## [v1.4.0] — 2026-12-11

### Zero-Copy 1 GB/s Native CSV, Native Markdown Export/PNG/Vault Engines & Startup/UI Overhaul

Pushes CommaHash's zero-`unsafe` Rust engine (`ext/commahash-native`) and NSH UI shell into a new tier: zero-copy CSV arena parsing crossing **1.0 GB/s**, background OS-thread CSV & vault loading (`0 ms` UI stalls), native Rust Markdown DOCX/PDF/PNG export pipelines, warm-cached `Ctrl+E` Source toggles, lazy modal mounting, and single-batch startup — zero removed features, identical UI and UX, and a further **38 KB smaller** JS bundle (`313.5 KB` dev / `174.3 KB` prod).

#### Benchmark Comparison (`v1.2.0` → `v1.3.0` → `v1.4.0`)

| Workload / Metric | `v1.2.0` | `v1.3.0` | **`v1.4.0`** | **Gain vs `v1.2.0` / `v1.3.0`** |
| --- | ---: | ---: | ---: | ---: |
| **Windows Exe:** warm launch to window | 299 ms | 367 ms | **`222 ms`** | **1.65× faster vs v1.3** |
| **Windows Exe:** private RAM / boot CPU | 91.6 MB WS | 117.2 MB / 375 ms | **`83.4 MB / 281 ms`** | **−28.9% RAM / −25% CPU** |
| **Windows Exe:** idle CPU (3 s settled) | 0.000% | 0.000% | **`0.000%` (`0 ms`)** | **Zero idle wakeups** |
| **UI Trace:** Frame 1 initial commit | 13.4 ms | 670 ops / 130 nodes | **`416 ops / 76 nodes` (`10.1 ms`)** | **−38% ops / −41.5% nodes** |
| **UI Trace:** `Ctrl+E` Live ↔ Source round-trip | ~22 ms | 64.1 ms (2,841 mounts) | **`18.9 ms` (`7 ops`/dir)** | **3.4× faster vs v1.3** |
| **UI Trace:** UI Gallery close | full remount | 49.8 ms (872 ops) | **`7.1 ms` (`163 ops`)** | **7.0× faster / 5.3× fewer ops** |
| **UI Trace:** CSV → A4 Preview (22×8) | ~16 ms | 16.2 ms (+404 nodes) | **`9.2 ms` (`+220 nodes`)** | **1.75× faster / −45.5% nodes** |
| **Bundle Size:** JS (`nsh build` / production) | 380.4 KB | 351.2 KB | **`313.5 KB` (`174.3 KB` prod)** | **−17.6% vs v1.2** |
| **CSV 10k rows:** arena parse (`--release`) | ~38 ms | 2.47 ms | **`1.10 ms`** | **35× vs v1.2 / 2.25× vs v1.3** |
| **CSV 25k rows (2.65 MB):** arena parse | 115 ms | 6.17 ms | **`2.69 ms`** | **43× vs v1.2 / 2.3× vs v1.3** |
| **CSV 50k rows (5.34 MB):** arena parse | 186 ms | 11.20 ms | **`5.65 ms`** | **33× vs v1.2 / 2.0× vs v1.3** |
| **CSV 100k rows (10.71 MB):** arena parse | ~380 ms | 22.92 ms | **`10.66 ms` (`1.005 GB/s`)** | **36× vs v1.2 / 2.15× vs v1.3** |
| **CSV 10k rows:** numeric sort (`cold` / `cached`) | 14 ms | 2.45 / 0.72 ms | **`0.76 / 0.28 ms`** | **18×–50× vs v1.2** |
| **CSV 10k rows:** text sort (`Customer asc`) | ~60 ms | 0.50 ms | **`0.31 ms`** | **192× vs v1.2** |
| **CSV 50k rows:** 6-keystroke filter / `windowRows(0, 260)` | 137 ms / — | 9.64 / 0.44 ms | **`7.60 / 0.21 ms`** | **18× vs v1.2 / 0 off-screen allocs** |
| **CSV 1,500×12:** PDF streams / DOCX XML | 111 / 94 ms | 6.53 / 4.61 ms | **`3.21 / 3.29 ms`** | **35× / 29× vs v1.2** |
| **Markdown 75 KB:** DOCX XML / PDF streams | 13 / 30 ms | ~13 / ~30 ms (JS) | **`0.91 / 2.73 ms`** | **14.3× / 11.0× faster** |
| **Markdown 232 KB:** DOCX XML / PDF streams | ~45 / ~95 ms | ~45 / ~95 ms (JS) | **`3.13 / 6.38 ms`** | **~14×–15× faster** |
| **Live App Export (`Welcome.md` + PNG):** PDF / DOCX | ~22 / ~92 ms | 21.8 / 92.0 ms | **`7.8 / 2.0 ms`** | **2.8× / 45× faster live** |
| **PNG 1200×800 RGBA:** decode & Paeth unfilter | JS loops | JS loops | **`15.66 ms` (Rust)** | **Native `flate2` + `as_chunks`** |
| **Vault Scan (400 nested files, 20 dirs):** | 8.0 ms (JS) | 8.0 ms (JS) | **`1.23 ms` (off-thread)** | **6.5× faster / 0 ms UI stall** |

#### What's New in `v1.4.0`
- **Zero-copy 1 GB/s CSV arena, async off-thread file loading & automatic haystack reclamation (`ext/commahash-native/src/csv.rs`, `src/store.ts`):** Unquoted and simple quoted cells now borrow slices directly inside the owned UTF-8 input string without copying, uniform-width rows reuse `raw_spans` in-place via `copy_within` (eliminating a second multi-MB allocation), and unquoted scanning uses LLVM-vectorized byte scanning (`10.66 ms` for 10.71 MB / 100k rows). Added `CsvSheet.fromFileAsync` via `blocking(...)` so opening large CSVs never stalls the UI thread, and automatically drops the lowercase search haystack when the filter clears.
- **Native Rust Markdown DOCX/PDF export & PNG decoder (`ext/commahash-native/src/export.rs`, `docxExporter.ts`, `pdfExporter.ts`, `imageBytes.ts`):** Added `ExportNative` (`extractMarkdownImageRefs`, `renderMarkdownDocxXml`, `renderMarkdownPdfStreams`, `preparePngForPdf`) powered by `flate2` + bounds-check-free `as_chunks` Paeth/Sub/Up/Average PNG unfiltering and zero-copy Predictor 15 passthrough. Eliminated ~1,040 lines of JS export/PNG code and zero QuickJS block-AST marshaling during export.
- **Native off-thread Vault scanner (`ext/commahash-native/src/vault.rs`, `src/lib/vaultFs.ts`):** Added `VaultNative.scanDirectory` and `VaultNative.listSubdirectories` running recursive `std::fs::read_dir` walks on a background OS thread (`1.23 ms` for 400 nested files).
- **Zero-wipe `Ctrl+E` Source Editor, lazy modal mounting, persistent workspace behind Gallery, flat CSV A4 cells & single-batch startup (`App.tsx`, `SourceEditor.tsx`, `MarkdownLiveEditor.tsx`, `A4Preview.tsx`, `VaultSidebar.tsx`, `DocumentWorkspace.tsx`, `store.ts`):** Fixed `SourceEditor` wiping `<Editor value="">` on hide (cutting `Ctrl+E` round-trips 3.4×), gated all 7 closed modals behind `<If>`, preserved the main workspace via `display: "none"` while viewing the UI Gallery (7.0× faster close), removed redundant per-cell `<View>` wrappers in CSV A4 Preview (−45.5% nodes), and coalesced initial vault scan + welcome tab open into one atomic `batch()` with a 120 ms deferred spinner threshold.

---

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
