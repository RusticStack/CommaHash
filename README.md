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
  - **PDF and DOCX Export**: written in Rust without other programs, with styles, links, callouts, code blocks, tables with repeating headers, PNG and JPEG images, and page numbers.

## Architecture

```text
App.tsx                         # Root <Window>, keyboard shortcuts, shell composition
nsh.json                        # App manifest: name, id, version, icons, file types, capabilities, updater
theme.json                      # Light and dark design tokens
sample-vault/                   # Sample workspace (.md, .mdx, .csv, PNG asset)
ext/commahash-native/src/       # Rust: what is large, slow or needs the system
  csv.rs, markdown.rs           # Parsers for tables and notes, A4 pagination
  export.rs                     # PDF and DOCX writers
  word/, workbook/              # Word documents and Excel workbooks
  vault.rs, search.rs           # Folder scan, search in all files, backlinks
  textio.rs, system.rs          # Reading and saving files, default apps
src/
  store.ts                      # Open documents and folders: signals and actions
  settings.ts                   # The user's settings
  updates.ts                    # Automatic updates
  ui/                           # Styled controls over nsh/base, icons, motion
  lib/                          # Files and paths, tables, Obsidian notes, the Live Markdown bridge, find
  features/
    shell/                      # Title bar, tabs, command palette, panes, side panel, settings, status bar
    vault/                      # Sidebar, search, file and folder dialogs
    editor/                     # Live and Source editors, properties, image and link dialogs
    preview/                    # Reading view, A4 preview
    table/                      # CSV tables
    word/                       # Word documents on their pages
    sheet/                      # Excel cells, formulas, charts
    export/                     # Export dialog, calls into the Rust writers
tools/                          # Single-file Windows executable, check of exported files
```

## Setup

1. Install **Native Shell (`nsh` 0.11)**, see [nsh.dev/docs/installation](https://nsh.dev/docs/installation):
   - **Windows (PowerShell):** `irm https://nsh.dev/install.ps1 | iex`
   - **macOS / Linux:** `curl -fsSL https://nsh.dev/install.sh | sh`
   - **Linux libraries:** `sudo apt install libgtk-4-dev libwebkitgtk-6.0-dev` (Debian/Ubuntu 24.04+)
2. Install **Rust** (stable) with [rustup](https://rustup.rs). `nsh` builds `ext/commahash-native` with it; the first build takes some minutes.

## Running, Testing & Packaging

```powershell
nsh run                          # Start the app
nsh check                        # Check the types
nsh build                        # Bundle, and check classes and capabilities
nsh test                         # Headless tests; add --target windows, macos or linux for the real host
cargo test --manifest-path ext/commahash-native/Cargo.toml

nsh package --target windows     # .nsh/out/CommaHash/, .zip, and a setup with Inno Setup
nsh package --target macos       # .nsh/out/CommaHash.app
nsh package --target linux       # .tar.gz; also --format deb, rpm or appimage

# One portable .exe out of the Windows package
python tools/win-single-exe/pack.py --app-dir .nsh/out/CommaHash --out dist/CommaHash.exe --version 1.7.0
```

For every push to `main` and every pull request, [.sentinel.yml](.sentinel.yml) runs the checks, the tests and the packaging on Windows, and [ci.yml](.github/workflows/ci.yml) the same on Linux.

## Updates & Releases

Installed copies look for the newest GitHub release every few hours, download it in the background and install it when the app quits. Settings can turn this off. Copies that cannot replace themselves, such as `.deb` and `.rpm` packages, show a link to the download instead.

To release a version:

1. Set `version` in `nsh.json` and add a section `## [v<version>]` to `CHANGELOG.md`.
2. Push a tag `v<version>` of that commit. [release.yml](.github/workflows/release.yml) builds the setup, portable, disk image and Linux files and publishes them.

It signs `latest.json`, which the installed copies read, with the secret `UPDATE_SIGNING_KEY` of the `release` environment. The app accepts only updates that match the `publicKey` in `nsh.json`.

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
| Search in All Files | `Ctrl+Shift+F` | `Cmd+Shift+F` |
| Outline and Links | `Ctrl+Shift+L` | `Cmd+Shift+L` |
| Two Documents Side by Side | `Ctrl+\` | `Cmd+\` |
| Settings | `Ctrl+,` | `Cmd+,` |
| Find in the Document | `Ctrl+F` | `Cmd+F` |
| Next / Previous Match | `Enter` / `Shift+Enter` | `Enter` / `Shift+Enter` |

## License

MIT — see [LICENSE](LICENSE).
