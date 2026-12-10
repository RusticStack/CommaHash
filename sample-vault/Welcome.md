---
title: Welcome to CommaHash
date: 2026-12-10
tags:
  - workspace
  - obsidian
  - guide
aliases:
  - Getting Started
status: active
---

# Welcome to CommaHash

CommaHash is a calm, Windows-first desktop studio for reading and writing **Markdown**, **MDX**, **Obsidian notes**, and **CSV tables** in one unified visual language.

> [!tip] Keyboard-First Studio
> Press `Ctrl+P` to jump to any document in the vault, `Ctrl+Shift+P` for the command palette, `Ctrl+E` to switch between Live and Source mode, and `Ctrl+Shift+A` for A4 Page Preview.

## Connected Vault Documents

Explore the included workspace files using Obsidian wikilinks:

- Inspect financial figures in [[Quarterly Metrics.csv]]
- Read technical architecture notes in [[Architecture Overview.mdx]]
- Review sprint decisions in [[Meeting Notes 2026-12]]

## System Architecture Diagram

![[architecture-overview.png|520]]

## Tasks & Highlights

Key MVP milestones are ==already wired end-to-end== across the native Win32/Direct2D shell #release/v1:

- [x] Resizable vault sidebar with virtualized file tree and recent files
- [x] Rich live-preview editor with formatting toolbar, bubble menu, and image paste
- [x] Interactive virtualized CSV table with sorting, resizing, filtering, and cell editing
- [x] Realistic A4 page preview with configurable margins and headers
- [ ] Export this document to PDF or DOCX (`Ctrl+Shift+E`)

> [!faq]- How does CommaHash keep Markdown and CSV visually unified?
> Every surface — prose paragraphs, Obsidian callouts, Markdown pipe tables, CSV grids, code blocks, and A4 sheets — consumes the exact same semantic tokens from `theme.json`.

---pagebreak---

## Feature & Shortcut Reference

| Capability | Shortcut | Scope |
| --- | --- | --- |
| Quick Open File | `Ctrl+P` | Vault |
| Command Palette | `Ctrl+Shift+P` | Global |
| Toggle Sidebar | `Ctrl+B` | Window |
| Toggle Source Mode | `Ctrl+E` | Active Document |
| Toggle A4 Page Preview | `Ctrl+Shift+A` | Active Document |
| Export PDF / DOCX | `Ctrl+Shift+E` | Active Document |
| Save Document | `Ctrl+S` | Active Document |

## Unified Code Rendering

```ts
import { parseCsv, serializeCsv } from "./src/lib/csv";

const sheet = parseCsv("Region,ARR\nNorth America,2340000\nEurope,1610000");
console.log(sheet.columns.map((c) => `${c.title}:${c.isNumeric ? "num" : "text"}`));
```

> [!note] Print & Export Fidelity
> The A4 page break above is preserved both in **A4 Pages** preview mode and when exporting to **PDF** or **DOCX**.
