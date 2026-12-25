# Changelog

All notable changes to **CommaHash** are documented in this file.

## [v1.8.0] — 2026-12-24

### Automatic updates

- CommaHash looks for a new version after it starts and every few hours, downloads it in the background and installs it when you close the app. **Restart to update** in the status bar installs it at once, and asks about unsaved edits first.
- Every update is signed. One that does not carry CommaHash's signature is not installed.
- **Check for updates…** is in the menu and the command palette. Settings turns automatic updates off.
- v1.7.0 and older cannot update themselves: install this version once by hand.

### Your files are safe

- A full disk no longer empties the file that is being saved.
- What is typed while a document is saved, closed or changed by another program is kept.
- CSV tables keep the rows nobody edited exactly as they were.
- Deleting a file for good asks first, and so does an export that would replace a file.
- A checkbox in Reading view changes the line you pressed. Where it is not certain which one that is, nothing changes and the app says so.
- Adding a tag or an alias leaves the rest of the list as it was written, with its comments and quotes.
- A note that a view cannot read no longer takes the whole window down: its tab says so and opens it in Source.

### PDF and Word exports of notes and tables

- Nothing is cut off at the end of a page or in a note's tables, and the columns of a CSV table are as wide as their text needs.
- Letters of every script are in the PDF. A message says so when no font on the computer has a character.
- Comments stay out. Nested lists, callouts, links, footnotes and image sizes come out as the note shows them.
- The A4 preview has the same pages as the PDF, and long notes open in it without a wait. Its zoom makes the text larger too.
- Properties over several lines are exported with all their text.

### Markdown

- Properties take every name Obsidian accepts, and values such as `00123` stay as written.
- Links and embeds find the file nearest the folder's root when several share a name, and links to headings and attachments open them.
- Folders named `build`, `dist` and `target` show in the sidebar.

### Word documents

- Formatting changes exactly what is selected, also with a picture or table cells in it. Text from Word pastes as text.
- Long and zoomed documents show whole. Table cells inside form fields show and are saved.
- Numbers, Arabic letters and page breaks are right in the PDF.
- Changing a header or footer keeps its pictures and page numbers.
- Numbered headings show their numbers, and count anew when headings come and go.
- Long documents are on pages too. They used to be one page without an end.

### Excel workbooks

- Numbers and dates are read the way your system writes them: with a decimal comma, `1,5` is one and a half.
- Pasting, moving, filling, sorting and replacing change only the cells they should, and keep formulas and colors.
- All print areas are printed. Sheets with thousands of hidden rows open quickly.
- Charts are in the PDF of a sheet, each whole on one page where it fits.
- Dates of January and February 1900 are the ones Excel shows, in cells and in formulas.

### Look and keyboard

- Buttons, fields and choices are visible in dark dialogs.
- Shortcuts no longer reach the document under a dialog, and Escape closes the dialog first.
- The active tab stays in sight when there are many.

### Smaller

- Code, icons and settings that nothing used are gone.

---

## [v1.7.0] — 2026-12-23

### Word documents

- `.docx` files open on their pages, with their margins, headers, page breaks, tables and pictures, and are edited there: styles, fonts, sizes, colors, highlights, alignment, spacing, lists, tables, links and pictures.
- Page setup, zoom, find and replace, printing and PDF export work on them. **New document** makes one.
- Comments, tracked changes, footnotes, fields, equations and shapes stay in the file as they are. The app names what it does not show, and asks before a save would lose something.

### Excel workbooks

- `.xlsx` files open as sheets with formulas that recalculate, number formats, fonts, colors, borders, merged cells, frozen rows and columns, links and comments.
- Typing `=` suggests functions and explains their arguments; pressing or selecting cells puts them into the formula.
- Sheets are added, renamed, moved, colored, hidden and deleted by their tabs.
- Column, bar, line, area, pie and scatter charts are made from the selected cells.
- Rows grow with larger, wrapped and multi-line text. A height you set stays, unless text would be cut off.
- Sum, sort, fill, copy and paste with formulas, find and replace, undo and redo, and PDF export of a sheet.
- **Open as Excel workbook** turns a CSV table into one, so that its formulas count.

### Markdown

- Notes open styled, and Live mode styles callouts, wikilinks, tags, footnotes and math as you type.
- The page is white with dark text in both appearances. Settings has its color, the text size and the line width.
- **Search** in the sidebar looks through every folder, Word documents included. The side panel has the outline and the notes that link to the open one.
- Two documents show side by side.

### Folders and tabs

- Several folders open side by side, and the set can be saved as a workspace.
- The documents and folders of the last time open again at startup.

### CSV tables

- Cells are edited in place with Return, Tab, the arrow keys and Escape. Columns are inserted, renamed and deleted from the menu.

### Fixed

- Escape goes to what is being edited while a message shows. It used to close the message.
- Letters with accents, the euro sign and typographic quotes are right in PDFs of notes and CSV tables.
- Columns aligned to the right end where they should in those PDFs, and lists have real bullets.
- The app no longer closes when the cursor is on a link in Live mode.

### Under the hood

- Built with NSH 0.11.0.
- This version is for Windows and Linux. macOS stays on v1.6.0.

---

## [v1.6.0] — 2026-12-23

### Find in every view

- `Ctrl+F` finds text in Live and Reading too, not only in Source. `Enter` or `F3` goes to the next match, with `Shift` to the one before, and `Esc` closes the bar.
- Reading searches the text as it is shown: folded callouts open when the match is in them, and long notes are searched to the end.
- Closing find in Live leaves the match selected, ready to edit.

### Opening files and tabs

- A file has one tab, however it is opened: double-clicked in the file manager, dropped, picked, or named through a link, a mapped drive or another letter case.
- A press in the sidebar opens a file. The arrow keys only move the selection, and Return opens what they reached.
- **Open file…** opens the files themselves. It used to open copies, which **Save** then wrote into the vault.
- Opening a file from the file manager no longer replaces the stored vault.
- Tabs close with a middle click, and their menu renames, shows and copies the path of the file.

### Your text stays as you wrote it

- Live mode rewrites only the lines you edit. Wikilinks, callouts, comments, footnotes, HTML, math and list styles elsewhere in the note stay as they were.
- Files keep their encoding, byte order mark, line endings and final newline, and are written in one step.
- Closing a tab, the window or the app asks about unsaved edits: save, don't save, or cancel.
- A save asks first when another program has changed the file meanwhile.
- Renaming and creating files never replace another file, and deleted files go to the Recycle Bin or Trash.
- Source mode keeps a separate undo history for every tab.
- Undo and redo in Live cover changes to the properties, in turn with changes to the text.
- Saving a table keeps the blank lines of the file.

### Copy, paste and drop

- Tables cut, copy, paste, clear, undo and redo with the usual keys. A block copied from a spreadsheet fills the cells from the selected one on.
- Images dropped or pasted into Live or Source are copied into `assets` under a name of their own and linked with a relative path. Images already in the vault are linked where they are.
- Documents and folders dropped on an editor open.
- **Highlight** and **Underline** work in Live mode.

### Fixed

- `Ctrl+S`, `Ctrl+W`, `Ctrl+P`, `Ctrl+E` and the other app shortcuts work while the cursor is in Live mode. `Ctrl+B` is bold there, and shows or hides the sidebar elsewhere.
- The Windows app repairs its unpacked files when some are missing, and starting a new version leaves a running older one whole.
- The sidebar no longer says a folder is empty while it is still being read.
- File dialogs on Windows take names in every script and open at once.
- Exporting a note with an image or link whose name starts in a non-Latin script no longer fails.
- Links, images and highlights inside callouts work in Reading view.
- Highlighted words in a heading have the size of the heading, and bold or italic text inside a highlight stays so.
- Tables whose separator is written `:---` or `-` are tables in the A4 view and in PDF and DOCX files. They came out as plain text.
- Images whose path has spaces or `%20` show and export.
- Changing a property leaves the comments and nested values of the others alone.
- `Ctrl+E` and `Ctrl+Shift+A` return to the view you came from.

---

## [v1.5.1] — 2026-12-11

### Distinct Explorer File-Type Icons (Blue Markdown & Excel-Green CSV)

Adds dedicated, high-contrast per-format file icons so Markdown and CSV documents are unmistakably distinct at every zoom size (`16×16` through `256×256`) in Windows Explorer:

- **Markdown & Obsidian Icon (`assets/icon-markdown.ico`, `.png`):** Cool-white document sheet with CommaHash Royal Blue `#` glyph, prose lines, and a crisp Royal Blue `MD` ribbon badge (`CommaHash.Markdown`).
- **CSV / TSV Icon (`assets/icon-csv.ico`, `.png`):** Matching document sheet with an Excel-style emerald green 3×4 data grid and Excel-green `CSV` ribbon badge (`CommaHash.CSV`).
- **Windows File Association & Packaging Integration (`ext/commahash-native/src/system.rs`, `tools/win-single-exe/pack.py`, `src/features/shell/DefaultAppsDialog.tsx`):**
  - Embeds both multi-size `.ico` archives safely in `commahash-native` and writes them to `%LOCALAPPDATA%\CommaHash\icons\` when registering defaults, assigning distinct `DefaultIcon` keys to `CommaHash.Markdown` and `CommaHash.CSV` while keeping CommaHash's main squircle app icon for `Applications\CommaHash.exe`.
  - Embeds all three icon resources (`1` app, `2` Markdown, `3` CSV) in the single-file portable `CommaHash.exe` PE resource table and displays miniature Blue `MD` and Green `CSV` previews inside **Default File Associations**.
- **Cold-Launch Duplicate-Tab Guard (`src/store.ts`):** Synchronizes concurrent `openFiles` / second-instance events with cold-launch document commits so double-clicked or multi-argument launches never open duplicate tabs.

---

## [v1.5.0] — 2026-12-11

### Native Multi-Core PDF/DOCX Writers, Zero-Haystack Parallel CSV & Cached `MarkdownDoc` Arena

Moves the entire binary PDF 1.4, ZIP/DOCX, and large-file disk-save pipelines out of QuickJS into off-thread, multi-core native Rust (`std::thread::scope` + `flate2`), replaces CSV's multi-MB lowercase search haystack with zero-allocation streaming ASCII matching, introduces O(N) 11-bit LSD radix sort for numeric columns, adds a cached native `MarkdownDoc` arena class for zero-copy Reading View / A4 preview / export, and slims idle UI shell nodes — delivering **5×–25.6× speedups** across heavy workflows, **0 ms UI stall** and **0 B QuickJS heap** on exports and saves, lifting QuickJS's 8 MiB file-save ceiling, and shrinking the single-file Windows executable to **19.28 MiB** (−520 KB) with zero removed features and identical UI/UX.

#### Benchmark Comparison (`v1.4.1` → `v1.5.0`)

##### End-to-End App, Export, Save & Shell Benchmarks (Headless QuickJS + Native Runtime)

| Workload / Metric | `v1.4.1` | **`v1.5.0`** | **Gain vs `v1.4.1`** |
| --- | ---: | ---: | ---: |
| **CSV 50k rows (4.5 MB):** filter `'Europe'` | 50 ms (~4.5 MB haystack) | **`2 ms`** (**0 B** haystack) | **25.0× faster / −100% haystack RAM** |
| **CSV 50k rows (4.5 MB):** numeric sort (`ARR desc`) | 128 ms | **`5 ms`** (11-bit LSD radix) | **25.6× faster** |
| **CSV 50k rows (4.5 MB):** `fromFileAsync` load | 35 ms | **`10 ms`** (parallel chunk parse) | **3.5× faster** |
| **CSV 10k rows (~455 pages):** export PDF to disk | 182 ms (UI-blocked) | **`22 ms`** (`0 ms` UI stall, `0 B` JS) | **8.3× faster / zero UI freeze** |
| **CSV 10k rows:** export DOCX to disk | 153 ms (UI-blocked) | **`33 ms`** (`0 ms` UI stall, `0 B` JS) | **4.6× faster / zero UI freeze** |
| **Markdown 232 KB + PNG:** export DOCX to disk | 38 ms (UI-blocked) | **`11 ms`** (`0 ms` UI stall, `0 B` JS) | **3.5× faster / zero UI freeze** |
| **Markdown 232 KB + PNG:** export PDF to disk | 48 ms (UI-blocked) | **`24 ms`** (`0 ms` UI stall, `0 B` JS) | **2.0× faster / zero UI freeze** |
| **CSV 50k rows (4.5 MB):** save to disk | 97 ms (4.5 MB JS string) | **`41 ms`** (`0 B` JS, `0 ms` UI stall) | **2.4× faster / zero JS string** |
| **CSV 100k rows (9.05 MB):** save to disk | ❌ Failed (8 MiB JS cap) | **`83 ms`** (direct Rust `BufWriter`) | **Lifts 8 MiB ceiling completely** |
| **Markdown 497 KB (1,600 sections):** 5× queries (`stats+fm+chunks+A4`) | 322 ms | **`35 ms`** (`MarkdownDoc` arena) | **9.2× faster** |
| **UI Icons:** `iconDataUri` × 5,000 calls | 19 ms | **`4 ms`** (bounded memo cache) | **4.8× faster** |

##### Native Rust `--release` (`-O3`) & Packaged Windows Executable Telemetry

| Workload / Metric | `v1.4.1` | **`v1.5.0`** | **Gain vs `v1.4.1`** |
| --- | ---: | ---: | ---: |
| **Windows Exe:** normal warm launch / private RAM | 234 ms / 81.1 MB priv | **`214 ms` / `77.1 MB` priv (`0 ms` idle)** | **−20 ms / −4.0 MB RAM / −10% boot CPU** |
| **Windows Exe:** cold double-click `50k` CSV (`5.5 MB`) | 428 ms / 100.1 MB priv | **`279 ms` / `95.5 MB` priv (`0 ms` idle)** | **1.53× faster / −4.6 MB RAM** |
| **Windows Exe:** cold double-click `~80 KB` Markdown | 289 ms (`77 KB`) | **`276 ms`** (`81 KB`, Reading View) | **Faster + 0 B eager JS copy** |
| **UI Trace:** Frame 1 commit / initial vault+doc mount | 11.6 ms / 30.9–35.9 ms (`662 ops`) | **`9.4 ms` / `18.95 ms` (`591 ops`)** | **1.8× faster mount / −71 ops / −18 nodes per file** |
| **UI Trace:** `Ctrl+E` Live ↔ Source round-trip | 16.7 ms | **`10.3 ms`** (`7 ops`/dir) | **1.6× faster** |
| **Bundle / Exe Size:** prod JS / single-file `.exe` | 174.3 KB / 19.79 MiB | **`170.1 KB` / `19.28 MiB`** | **−4.2 KB JS / −520 KB exe** |
| **CSV 25k / 50k / 100k (`--release`):** arena parse | 2.69 / 5.65 / 10.66 ms | **`1.85` / `3.30` / `7.02 ms`** | **1.5×–1.7× faster (`1.62 GB/s` peak)** |
| **CSV 25k (`--release`):** filter `'Europe'` | 2.90 ms (`2.6 MB` haystack) | **`0.456 ms`** (`0 B` haystack) | **6.4× faster / zero haystack RAM** |
| **CSV 50k (`--release`):** 6-keystroke filter `'E'..'Europe'` | 7.60 ms (`5.3 MB` haystack) | **`1.752 ms`** (`0 B` haystack) | **4.3× faster / zero haystack RAM** |
| **CSV 50k (`--release`):** numeric sort (`ARR desc`) | 4.97 ms | **`1.104 ms`** (parallel parse + LSD radix) | **4.5× faster** |
| **CSV 100k (`--release`):** filter `'Europe'` + sort `ARR desc` | 14.81 ms (`10.7 MB` haystack) | **`2.556 ms`** (`0 B` haystack) | **5.8× faster / zero haystack RAM** |
| **CSV 10k (`--release`):** full binary PDF / DOCX | JS assembly (`182 / 153 ms`) | **`17.11 ms` / `27.53 ms`** (parallel Rust) | **10.6× PDF / 5.6× DOCX** |
| **Markdown 232 KB (`--release`):** full binary PDF / DOCX | JS assembly (`48 / 38 ms`) | **`8.24 ms` / `3.70 ms`** (native Rust) | **5.8× PDF / 10.3× DOCX** |
| **CSV 50k (`--release`):** direct Rust `BufWriter` save | 97 ms (JS serialize + write) | **`5.77 ms`** (`925 MB/s` direct disk) | **16.8× faster / 0 B JS heap** |

#### What's New in `v1.5.0`
- **100% Off-Thread Native Rust Binary PDF 1.4 & DOCX/ZIP Writers (`ext/commahash-native/src/export.rs`, `docxExporter.ts`, `pdfExporter.ts`, `ExportDialog.tsx`):**
  - Replaced `zipBuilder.ts` (deleted) and QuickJS PDF/DOCX binary assembly with a zero-`unsafe` native Rust PKZIP writer (`flate2::write::DeflateEncoder` + IEEE CRC-32, storing already-compressed PNG/JPEG media directly without wasted re-deflate) and a complete PDF 1.4 binary writer with byte-accurate xref tables and native local/vault/base64 image loading.
  - Added fused multi-core parallel CSV PDF layout + zlib compression (`std::thread::scope`) and parallel CSV DOCX row XML formatting, plus off-thread `exportPdfToFileAsync` / `exportDocxToFileAsync` methods writing straight to disk (`0 ms` UI stall, `0 B` QuickJS export buffers, no 8 MiB ceiling).
- **Parallel CSV Parsing, Zero-Haystack Streaming Filter, 11-Bit LSD Radix Sort & Direct Rust Disk Saves (`ext/commahash-native/src/csv.rs`, `src/store.ts`):**
  - Backed `CsvSheet` with copy-on-write `Arc<CsvData>` so background saves and PDF/DOCX exports clone a single pointer in `10 ns` with zero arena copying.
  - Added multi-core newline-aligned chunked CSV parsing (`>= 1.5 MB`) with exact open-quote boundary verification and seamless sequential fallback for cross-chunk multiline quotes (`1.62 GB/s` peak throughput).
  - Deleted `SearchHaystack` (saving `5–10+ MB` RAM on large sheets) in favor of zero-allocation `(b | 0x20)` auto-vectorized ASCII streaming scans over per-row raw byte bounds, parallelized across CPU cores on `>= 16k` rows.
  - Added parallel numeric column extraction and stable O(N) 11-bit LSD radix sort on IEEE-754 order-preserving `u64` keys with automatic zero-diff pass skipping.
  - Added `CsvSheet.saveToFileAsync` streaming RFC 4180 CSV via a 256 KiB `BufWriter` off-thread — lifting QuickJS's 8 MiB `fs.writeFile` limit so 100k+ row sheets save cleanly.
- **Native Rust `MarkdownDoc` Arena Class (`ext/commahash-native/src/markdown.rs`, `src/store.ts`, `MarkdownDocumentView.tsx`, `A4Preview.tsx`, `FrontmatterBar.tsx`):**
  - Owns UTF-8 Markdown source once in `Arc<String>` with cached `stats()`, `rawFrontmatterYaml()`, `headings()`, `readingChunkCount`/`readingChunkAt`, `a4PageCount`/`a4PageAt`, in-place `toggleTask()`, and direct off-thread `saveToFileAsync`, `exportPdfToFileAsync`, and `exportDocxToFileAsync`.
  - Virtualized Reading View and A4 Page Preview now store only lightweight integer page/section stubs and fetch solely the 2–4 visible items from Rust (eliminating eager multi-hundred-page string marshaling into QuickJS).
- **UI Shell Node & Icon Allocation Slimming (`src/ui/Icon.tsx`, `VaultSidebar.tsx`, `TabStrip.tsx`):**
  - Bounded memoization cache for `iconDataUri` eliminates repeated SVG string assembly and `encodeURIComponent` allocations.
  - Replaced per-row and per-tab hidden `<ContextMenu>` subtrees (18 idle nodes per file/tab) with native `DesktopMenu.popup(...)` on `onContextMenu` — cutting initial workspace mount ops by 71 and scaling cleanly to multi-hundred-file vaults.

---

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
