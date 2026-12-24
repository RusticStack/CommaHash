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

pub use csv::{CsvNative, CsvSheet, NativeCsvColumnMeta};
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
