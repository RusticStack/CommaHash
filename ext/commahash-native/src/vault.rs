//! Native Rust vault directory scanner and file indexer.
//!
//! Runs recursive `std::fs::read_dir` walks off the UI thread via `blocking(...)`
//! so opening 400–5,000+ file Obsidian vaults finishes in milliseconds with zero
//! QuickJS `fs.readdir` promise storms.

use std::path::Path;

use nsh_core::prelude::*;

use crate::csv::cmp_natural_ci;

/// Deeper folders are left out: each level takes a part of the stack.
const MAX_DEPTH: usize = 64;

/// Single node in a flattened vault directory tree (`parent_idx == -1` for top-level entries).
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct NativeVaultNode {
    /// Display basename.
    pub name: String,
    /// Absolute file or directory path.
    pub path: String,
    /// Whether this node is a folder.
    pub is_directory: bool,
    /// Document kind (`"markdown"`, `"mdx"`, `"csv"`, `"docx"`, `"xlsx"`), or `null` for directories.
    pub kind: Option<String>,
    /// Index of the parent directory inside `nodes`, or `-1` for root-level nodes.
    pub parent_idx: i32,
}

/// Supported document entry returned for Command Palette and quick-open indexing.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct NativeVaultFile {
    /// Absolute document path.
    pub path: String,
    /// File basename.
    pub name: String,
    /// Forward-slash relative path from vault root.
    pub relative_path: String,
    /// Document kind (`"markdown"`, `"mdx"`, `"csv"`, `"docx"` or `"xlsx"`).
    pub kind: String,
}

/// Image asset entry returned for Obsidian `![[embed]]` resolution.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct NativeVaultAsset {
    /// Asset basename.
    pub name: String,
    /// Forward-slash relative path from vault root.
    pub relative_path: String,
    /// Absolute path on disk.
    pub path: String,
}

/// Complete native vault scan payload.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct NativeVaultScanResult {
    /// The path of the vault, as it was given.
    pub root_path: String,
    /// Flattened sorted tree nodes (directories before files, natural case-insensitive order).
    pub nodes: Vec<NativeVaultNode>,
    /// Flat list of all supported documents inside the vault.
    pub all_files: Vec<NativeVaultFile>,
    /// Flat list of all raster/SVG image assets inside the vault.
    pub assets: Vec<NativeVaultAsset>,
}

/// Immediate subdirectory entry for the in-app Folder Browser dialog.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct NativeSubdirEntry {
    /// Directory basename.
    pub name: String,
    /// Absolute directory path.
    pub path: String,
}

/// Folders that tools fill with files of their own: installed packages, and what Cargo builds.
fn is_ignored_dir(path: &Path, name: &str) -> bool {
    name == "node_modules" || name == "target" && path.join("CACHEDIR.TAG").exists()
}

pub(crate) fn classify_doc_ext(name: &str) -> Option<&'static str> {
    let dot = name.rfind('.')?;
    let ext = &name[dot + 1..];
    if ext.eq_ignore_ascii_case("md")
        || ext.eq_ignore_ascii_case("markdown")
        || ext.eq_ignore_ascii_case("mdown")
        || ext.eq_ignore_ascii_case("mkd")
        || ext.eq_ignore_ascii_case("mkdn")
        || ext.eq_ignore_ascii_case("txt")
    {
        Some("markdown")
    } else if ext.eq_ignore_ascii_case("mdx") {
        Some("mdx")
    } else if ext.eq_ignore_ascii_case("csv") || ext.eq_ignore_ascii_case("tsv") {
        Some("csv")
    } else if ext.eq_ignore_ascii_case("docx") || ext.eq_ignore_ascii_case("docm") {
        Some("docx")
    } else if ext.eq_ignore_ascii_case("xlsx") || ext.eq_ignore_ascii_case("xlsm") {
        Some("xlsx")
    } else {
        None
    }
}

fn is_image_file_name(name: &str) -> bool {
    let Some(dot) = name.rfind('.') else {
        return false;
    };
    let ext = &name[dot + 1..];
    ext.eq_ignore_ascii_case("png")
        || ext.eq_ignore_ascii_case("jpg")
        || ext.eq_ignore_ascii_case("jpeg")
        || ext.eq_ignore_ascii_case("gif")
        || ext.eq_ignore_ascii_case("webp")
        || ext.eq_ignore_ascii_case("svg")
        || ext.eq_ignore_ascii_case("bmp")
}

struct TempTreeNode {
    name: String,
    path: String,
    is_directory: bool,
    kind: Option<&'static str>,
    children: Vec<TempTreeNode>,
}

fn walk_dir(
    dir_path: &Path,
    rel_prefix: &str,
    depth: usize,
    all_files: &mut Vec<NativeVaultFile>,
    assets: &mut Vec<NativeVaultAsset>,
) -> Vec<TempTreeNode> {
    if depth > MAX_DEPTH {
        return Vec::new();
    }
    let Ok(read_dir) = std::fs::read_dir(dir_path) else {
        return Vec::new();
    };

    let mut dirs: Vec<TempTreeNode> = Vec::new();
    let mut files: Vec<TempTreeNode> = Vec::new();

    for entry in read_dir.flatten() {
        let os_name = entry.file_name();
        let Some(name) = os_name.to_str() else {
            continue;
        };
        if name.starts_with('.') && name != ".md" {
            continue;
        }
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        let full_path = entry.path();
        let full_str = full_path.to_string_lossy().into_owned();
        let rel_path = if rel_prefix.is_empty() {
            name.to_owned()
        } else {
            format!("{rel_prefix}/{name}")
        };

        if ft.is_dir() {
            if is_ignored_dir(&full_path, name) {
                continue;
            }
            let children = walk_dir(&full_path, &rel_path, depth + 1, all_files, assets);
            if !children.is_empty() {
                dirs.push(TempTreeNode {
                    name: name.to_owned(),
                    path: full_str,
                    is_directory: true,
                    kind: None,
                    children,
                });
            }
        } else if is_image_file_name(name) {
            assets.push(NativeVaultAsset {
                name: name.to_owned(),
                relative_path: rel_path,
                path: full_str,
            });
        } else if let Some(kind) = classify_doc_ext(name) {
            all_files.push(NativeVaultFile {
                path: full_str.clone(),
                name: name.to_owned(),
                relative_path: rel_path,
                kind: kind.to_owned(),
            });
            files.push(TempTreeNode {
                name: name.to_owned(),
                path: full_str,
                is_directory: false,
                kind: Some(kind),
                children: Vec::new(),
            });
        }
    }

    dirs.sort_unstable_by(|a, b| cmp_natural_ci(&a.name, &b.name));
    files.sort_unstable_by(|a, b| cmp_natural_ci(&a.name, &b.name));
    dirs.extend(files);
    dirs
}

fn flatten_tree(tree: Vec<TempTreeNode>, parent_idx: i32, out: &mut Vec<NativeVaultNode>) {
    for node in tree {
        let my_idx = out.len() as i32;
        out.push(NativeVaultNode {
            name: node.name,
            path: node.path,
            is_directory: node.is_directory,
            kind: node.kind.map(str::to_owned),
            parent_idx,
        });
        if !node.children.is_empty() {
            flatten_tree(node.children, my_idx, out);
        }
    }
}

/// Scans `root_path` on this thread.
#[must_use]
pub fn scan_vault_sync_internal(root_path: String) -> NativeVaultScanResult {
    let mut all_files = Vec::new();
    let mut assets = Vec::new();
    let tree = walk_dir(Path::new(&root_path), "", 0, &mut all_files, &mut assets);
    let mut nodes = Vec::with_capacity(all_files.len() + 16);
    flatten_tree(tree, -1, &mut nodes);
    NativeVaultScanResult {
        root_path,
        nodes,
        all_files,
        assets,
    }
}

fn list_subdirs_sync_internal(dir_path: &str) -> Vec<NativeSubdirEntry> {
    let Ok(read_dir) = std::fs::read_dir(dir_path) else {
        return Vec::new();
    };
    let mut dirs = Vec::new();
    for entry in read_dir.flatten() {
        let os_name = entry.file_name();
        let Some(name) = os_name.to_str() else {
            continue;
        };
        if name.starts_with('.') || !entry.file_type().is_ok_and(|ft| ft.is_dir()) {
            continue;
        }
        let path = entry.path();
        if !is_ignored_dir(&path, name) {
            dirs.push(NativeSubdirEntry {
                name: name.to_owned(),
                path: path.to_string_lossy().into_owned(),
            });
        }
    }
    dirs.sort_unstable_by(|a, b| cmp_natural_ci(&a.name, &b.name));
    dirs
}

/// Lists the documents and folders of a vault.
#[module]
pub struct VaultNative;

#[module]
impl VaultNative {
    /// Recursively scans a vault folder on a background OS thread without blocking QuickJS.
    pub async fn scan_directory(root_path: String) -> Result<NativeVaultScanResult, String> {
        blocking(move || scan_vault_sync_internal(root_path))
            .await
            .map_err(|err| format!("Vault scan task failed: {err}"))
    }

    /// Lists visible immediate subdirectories on a background OS thread for the Folder Browser.
    pub async fn list_subdirectories(dir_path: String) -> Result<Vec<NativeSubdirEntry>, String> {
        blocking(move || list_subdirs_sync_internal(&dir_path))
            .await
            .map_err(|err| format!("List subdirectories failed: {err}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scans_sample_vault_and_sorts_dirs_before_files() {
        let sample = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("sample-vault");
        let res = scan_vault_sync_internal(sample.to_string_lossy().into_owned());
        assert!(!res.all_files.is_empty());
        assert!(!res.nodes.is_empty());
        // First top-level entry should be the Notes directory before root files
        assert!(res.nodes[0].is_directory);
        assert_eq!(res.nodes[0].parent_idx, -1);
    }

    #[test]
    fn only_the_folders_of_tools_are_left_out() {
        let root = std::env::temp_dir().join(format!("commahash-vault-{}", std::process::id()));
        let deep = "a/b/c/d/e/f/g/h/i/j/k";
        for folder in [
            "build",
            "dist",
            "target",
            deep,
            "node_modules/x",
            "rust/target/doc",
        ] {
            std::fs::create_dir_all(root.join(folder)).unwrap();
            std::fs::write(root.join(folder).join("note.md"), "x").unwrap();
        }
        std::fs::write(root.join("rust/target/CACHEDIR.TAG"), "").unwrap();

        let found = scan_vault_sync_internal(root.to_string_lossy().into_owned());
        let mut paths: Vec<_> = found
            .all_files
            .iter()
            .map(|f| f.relative_path.as_str())
            .collect();
        paths.sort_unstable();
        let deep_note = format!("{deep}/note.md");
        assert_eq!(
            paths,
            [
                deep_note.as_str(),
                "build/note.md",
                "dist/note.md",
                "target/note.md"
            ]
        );
        assert_eq!(
            list_subdirs_sync_internal(&root.join("rust").to_string_lossy()),
            []
        );
        std::fs::remove_dir_all(&root).unwrap();
    }
}
