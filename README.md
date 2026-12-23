# CommaHash

A calm, native desktop application built with **Native Shell (NSH)** (TSX + signals) for **Windows** (Win32 + Direct2D), **macOS** (AppKit), and **Linux** (GTK 4) for writing and editing **Markdown** (`.md`, `.mdx`, Obsidian conventions), **Word documents** (`.docx`), **Excel workbooks** (`.xlsx`) and **CSV / TSV** tables in one app.

## Features

- **Native Cross-Platform Desktop Shell (Windows, macOS, Linux)**
  - Minimal integrated `TitleBar` with inline document tabs, compact app menu, native window caption clearance (`— □ ×` on Windows, traffic lights on macOS, GTK window buttons on Linux), and soft neutral system-aware Dark/Light appearance.
  - Elevated rounded floating document canvas framed inside a quiet recessed shell with hover-only pane resize handle (`ResizablePanelGroup`), low-weight file `Tree`, on-demand inline file filtering, object context menus (Open, Rename, Delete), Recent files, and native OS folder/save pickers (Windows Explorer, macOS Finder, Linux Zenity/KDialog).
  - Command Palette (`Ctrl+Shift+P` / `Cmd+Shift+P` / `Ctrl+K`) and Quick File Switcher (`Ctrl+P` / `Cmd+P`) with zero permanent search chrome.
  - Drag-and-drop support for folders, `.md`, `.mdx`, `.csv`, and image files, plus `singleInstance` file opening.

- **Unified Markdown, MDX & Obsidian Experience**
  - **Live Rich-Text Editor** (`RichEditor`): WYSIWYG headings, inline formatting, links, bullet/ordered/task lists, tables, syntax-highlighted code blocks, contextual selection bubble menu, collapsible Format drawer (hidden by default for distraction-free writing), collapsible soft Obsidian YAML frontmatter bar, and Markdown typing shortcuts.
  - **Reading View** (`TextView`): Soft-tinted Obsidian callouts (all 13 types including foldable `> [!faq]-` callouts), clickable `[[wikilinks]]` and `[[Note|Alias]]`, `![[embeds]]` (both images and vault notes), `==highlights==`, `#tags`, MDX component blocks, interactive task checkboxes, and syntax-highlighted code blocks with copy buttons.
  - **Source Mode** (`Editor`): Virtualized syntax-highlighted raw editor with line numbers, code folding, soft wrap, and inline Find & Replace.
  - **Find in every view** (`Ctrl+F`): Live, Reading, and Source mark all matches and go through them; Reading opens a folded callout that holds one.
  - **Image Support**: Paste images directly from the clipboard (`Ctrl+V` or Insert menu), drag-and-drop image files onto the editor, or insert via file picker / URL — saved automatically into `<vault>/assets/`.

- **Word Documents** (`.docx`)
  - Pages as they print, edited in place: styles, fonts, colors, lists, tables, pictures, links, headers and page setup.
  - What the app does not edit (comments, tracked changes, footnotes, fields, shapes) stays in the file. A save asks before it would lose anything. `.doc` and password-protected files are not supported.

- **Excel Workbooks** (`.xlsx`)
  - Formulas that recalculate, with suggestions and help for their arguments; number formats, borders, merged cells, frozen panes, several sheets, and column, bar, line, area, pie and scatter charts.
  - Pivot tables, sparklines, data validation and conditional formats are kept but not edited. Macros are not run, and `.xls` and password-protected files are not supported.

- **Workspaces**
  - Several folders at once, saved workspaces, documents side by side, search through every folder, an outline and backlinks, and the last documents opened again at startup.

- **Interactive CSV / TSV Data Table**
  - Modern rounded virtualized 2D `DataTable` with clean horizontal hairlines, soft row hover, toggleable Cozy/Compact row density, and contextual-only cell editor strip.
  - Click-to-sort ascending/descending (smart numeric + locale-aware text sorting), drag-to-resize and reorder columns, auto-fit column widths, cell & rectangular range selection, cut, copy & paste with spreadsheets, live row filtering, add/delete rows & columns, and undo/redo.

- **A4 Page Preview & Native Export**
  - **A4 Pages Preview** (`Ctrl+Shift+A`) for both Markdown/MDX and CSV documents, with configurable margins (`15 mm` / `25 mm` / `32 mm`), running header, page numbers, explicit `---pagebreak---` support, and zoom controls.
  - **PDF Export**: Pure TypeScript print-ready A4 PDF 1.4 generator (Flate-compressed streams, proportional typography, Obsidian callouts, code blocks, repeating-header tables, embedded PNG/JPEG images, headers & page numbers) — zero external dependencies.
  - **DOCX Export**: Pure TypeScript Office Open XML (`.docx`) archive generator preserving headings, inline styles, hyperlinks, lists, callouts, code blocks, tables, embedded PNG/JPEG images, A4 margins, and dynamic Word page numbers.

## Architecture

```text
App.tsx                         # Root <Window>, keyboard shortcuts, shell composition
nsh.json                        # NSH app manifest (app name, id, theme, capabilities)
theme.json                      # Semantic Light & Dark design tokens (shadcn cssVars)
sample-vault/                   # Built-in sample workspace (.md, .mdx, .csv, PNG asset)
src/
  store.ts                      # Private signal store with typed accessors & actions
  ui/                           # App-owned design system wrapping nsh/base
    Icon.tsx                    # Lucide-style SVG icon set colored from theme tokens
    motion.ts                   # Motion duration tokens & LayoutAnimation helpers
    Button.tsx                  # Button, IconButton, StatusDot
    Input.tsx                   # Input, Textarea, Field
    Controls.tsx                # Checkbox, Switch, Select, Tabs, Toggle, Toolbar, Badge
    Overlays.tsx                # Dialog, ModalSurface, Sheet, Menu, ContextMenu, Popover, Tooltip, Toast
    DataViews.tsx               # Styled DataTable, Tree, Command, ResizablePanelGroup
    Gallery.tsx                 # Live UI Component Gallery (Help -> UI Component Gallery)
  lib/
    files.ts                    # Document classification, URI/path resolution
    obsidian.ts                 # YAML frontmatter, 13 Obsidian callouts, AST & A4 paginator
    csv.ts                      # RFC 4180 CSV/TSV parser, serializer, numeric analysis, sort/filter
    vaultFs.ts                  # Vault scanner, image asset saver, Windows native dialogs
  features/
    shell/                      # TitleBarHeader, TabStrip, CommandPalette, DocumentWorkspace, StatusBar
    vault/                      # VaultSidebar, OpenFolderDialog, NewFileDialog, RenameFileDialog
    editor/                     # MarkdownLiveEditor, SourceEditor, FrontmatterBar, ImageDialogs
    preview/                    # MarkdownDocumentView (Obsidian/MDX), A4Preview
    table/                      # CsvTableView
    word/                       # WordEditor: .docx on its pages
    sheet/                      # SheetEditor: .xlsx cells, formulas, charts
    export/                     # zipBuilder, imageBytes, docxExporter, pdfExporter, ExportDialog
```

## Prerequisites & Setup

1. Install **Native Shell (`nsh` 0.9+)** — see [nsh.dev/docs/installation](https://nsh.dev/docs/installation):
   - **Windows (PowerShell):** `irm https://nsh.dev/install.ps1 | iex`
   - **macOS / Linux:** `curl -fsSL https://nsh.dev/install.sh | sh`
   - **Linux runtime libraries:** `sudo apt install libgtk-4-1 libwebkitgtk-6.0-4` (Debian/Ubuntu 24.04+) or `sudo dnf install gtk4 webkitgtk6.0` (Fedora)
2. Verify installation:
   ```powershell
   nsh --version
   ```

## Running, Testing & Packaging

```powershell
# Launch CommaHash natively on this OS (Windows Direct2D / macOS AppKit / Linux GTK 4)
nsh run

# Type-check all TSX/TS sources
nsh check

# Bundle and verify Tailwind classes, capabilities & QuickJS bytecode
nsh build

# Run headless hardened automated tests
nsh test

# Run tests on the real native OS host
nsh test --target windows   # Windows
nsh test --target macos     # macOS
nsh test --target linux     # Linux (use xvfb-run headless in CI)

# Package native desktop releases
nsh package --target windows                # .nsh/out/CommaHash/ + .zip + Inno Setup
nsh package --target macos                  # .nsh/out/CommaHash.app
nsh package --target linux --format deb     # .tar.gz + .deb (also --format rpm / appimage)

# Build a standalone single-file Windows portable executable (.exe with embedded icon & runtime)
python tools/win-single-exe/pack.py --app-dir .nsh/out/CommaHash --out dist/CommaHash.exe --version 1.0.0
```

## CI & V1 Releases

- **CI ([.github/workflows/ci.yml](.github/workflows/ci.yml))**: Runs `nsh check`, `nsh build`, headless `nsh test`, native platform tests (`--target windows`, `--target linux`), independent DOCX/PDF export validation (`tools/validate-exports.py`), and cross-platform packaging verification on every push and PR.
- **Releases ([.github/workflows/release.yml](.github/workflows/release.yml))**: Triggered on version tags (`v*`, e.g. `git tag v1.0.0 && git push origin v1.0.0`) or manual workflow dispatch. Builds and publishes for Windows and Linux, and for macOS when the repository variable `BUILD_MACOS` is `true`:
  - **Windows (x64):** single-file portable `.exe`, Inno Setup `-setup.exe` installer, and portable `.zip`
  - **macOS (Apple Silicon `arm64` & Intel `x64`):** `.dmg` disk image and `.zip` app archive
  - **Linux (x64):** `.AppImage`, `.deb`, `.rpm`, and `.tar.gz`
  - **`SHA256SUMS.txt`** checksum manifest for all artifacts

## Keyboard Shortcuts

| Action | Shortcut (Windows / Linux) | Shortcut (macOS) |
| --- | --- | --- |
| Quick Open File | `Ctrl+P` | `Cmd+P` |
| Command Palette | `Ctrl+Shift+P` or `Ctrl+K` | `Cmd+Shift+P` or `Cmd+K` |
| Toggle Sidebar | `Ctrl+B` | `Cmd+B` |
| New Document | `Ctrl+N` | `Cmd+N` |
| Open File | `Ctrl+O` | `Cmd+O` |
| Open Vault Folder | `Ctrl+Shift+O` | `Cmd+Shift+O` |
| Save Document | `Ctrl+S` | `Cmd+S` |
| Close Active Tab | `Ctrl+W` | `Cmd+W` |
| Toggle Source Mode | `Ctrl+E` | `Cmd+E` |
| Toggle A4 Page Preview | `Ctrl+Shift+A` | `Cmd+Shift+A` |
| Export PDF / DOCX | `Ctrl+Shift+E` | `Cmd+Shift+E` |
| Find in Live, Reading, or Source | `Ctrl+F` | `Cmd+F` |
| Next / Previous Match | `Enter` / `Shift+Enter` | `Enter` / `Shift+Enter` |

## License

MIT — see [LICENSE](LICENSE).
