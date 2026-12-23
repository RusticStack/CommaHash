//! Native OS default file-association manager and cold-launch CLI file resolver.
//!
//! Uses only safe Rust (`unsafe_code = "forbid"`):
//! - **Windows:** Per-user `HKCU\Software\Classes` + `HKCU\Software\CommaHash\Capabilities` +
//!   `HKCU\Software\RegisteredApplications` in-process via `winreg` (with distinct embedded
//!   Markdown Blue and CSV Excel-Green `.ico` format icons written to `%LOCALAPPDATA%\CommaHash\icons`)
//!   and official `ms-settings:defaultapps?registeredAppUser=CommaHash` deep link.
//! - **Linux:** `~/.local/share/applications/dev.commahash.desktop.desktop` + `xdg-mime default`.
//! - **macOS:** LaunchServices registration (`lsregister`) + LaunchServices preference inspection.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use nsh_core::prelude::*;

use crate::vault::classify_doc_ext;

/// Supported format metadata entry.
struct FormatDef {
    ext: &'static str,
    label: &'static str,
    group: &'static str,
    default_checked: bool,
}

const FORMAT_DEFS: &[FormatDef] = &[
    FormatDef {
        ext: ".md",
        label: "Markdown (.md)",
        group: "markdown",
        default_checked: true,
    },
    FormatDef {
        ext: ".markdown",
        label: "Markdown (.markdown)",
        group: "markdown",
        default_checked: true,
    },
    FormatDef {
        ext: ".mdx",
        label: "MDX Document (.mdx)",
        group: "markdown",
        default_checked: true,
    },
    FormatDef {
        ext: ".mdown",
        label: "Markdown (.mdown)",
        group: "markdown",
        default_checked: true,
    },
    FormatDef {
        ext: ".mkd",
        label: "Markdown (.mkd)",
        group: "markdown",
        default_checked: true,
    },
    FormatDef {
        ext: ".mkdn",
        label: "Markdown (.mkdn)",
        group: "markdown",
        default_checked: true,
    },
    FormatDef {
        ext: ".csv",
        label: "CSV Table (.csv)",
        group: "csv",
        default_checked: true,
    },
    FormatDef {
        ext: ".tsv",
        label: "TSV Table (.tsv)",
        group: "csv",
        default_checked: true,
    },
    FormatDef {
        ext: ".txt",
        label: "Plain Text (.txt)",
        group: "markdown",
        default_checked: false,
    },
    FormatDef {
        ext: ".docx",
        label: "Word Document (.docx)",
        group: "word",
        default_checked: false,
    },
    FormatDef {
        ext: ".docm",
        label: "Word Document with Macros (.docm)",
        group: "word",
        default_checked: false,
    },
    FormatDef {
        ext: ".xlsx",
        label: "Excel Workbook (.xlsx)",
        group: "excel",
        default_checked: false,
    },
    FormatDef {
        ext: ".xlsm",
        label: "Excel Workbook with Macros (.xlsm)",
        group: "excel",
        default_checked: false,
    },
];

/// OS association status for a single file extension.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct NativeFileFormatStatus {
    /// Dot-prefixed lowercase extension (e.g. `".md"`, `".csv"`).
    pub ext: String,
    /// Human-readable label (e.g. `"Markdown (.md)"`).
    pub label: String,
    /// Visual group (`"markdown"`, `"csv"`, `"word"` or `"excel"`).
    pub group: String,
    /// Whether this format should be pre-selected in the Default Apps dialog.
    pub default_selected: bool,
    /// Whether CommaHash is currently the active OS default handler for this extension.
    pub is_default: bool,
    /// Whether CommaHash is registered as a capable handler for this extension.
    pub is_registered: bool,
    /// Friendly name or ProgID of the current OS default handler (empty if none).
    pub current_handler: String,
    /// Whether the OS requires confirming the switch in System Settings (e.g. Windows 10/11 UserChoice).
    pub needs_os_settings: bool,
}

/// Snapshot of CommaHash's OS file-association state across all supported formats.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct NativeDefaultAppsStatus {
    /// Current host platform (`"windows"`, `"macos"`, or `"linux"`).
    pub platform: String,
    /// Resolved executable path that OS file associations will launch.
    pub executable_path: String,
    /// True when running inside an NSH dev/test runner rather than a packaged CommaHash binary.
    pub is_dev_runtime: bool,
    /// Whether any extension is currently registered by CommaHash.
    pub any_registered: bool,
    /// Per-extension status list.
    pub formats: Vec<NativeFileFormatStatus>,
}

/// Result of applying or removing OS file-association registrations.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct NativeRegisterResult {
    /// Whether registration completed without errors.
    pub ok: bool,
    /// Extensions successfully registered with the OS.
    pub registered_exts: Vec<String>,
    /// Extensions where CommaHash is immediately active as the default app.
    pub default_exts: Vec<String>,
    /// True if Windows 10/11 UserChoice or macOS LaunchServices requires confirming in OS Settings.
    pub needs_os_settings: bool,
    /// Human-readable summary message suitable for toast/inline status display.
    pub message: String,
}

/// Resolves the stable CommaHash executable path (preferring `COMMAHASH_PORTABLE_EXE`
/// when launched from the single-file Windows portable wrapper).
fn resolve_executable_path() -> PathBuf {
    if let Ok(portable) = std::env::var("COMMAHASH_PORTABLE_EXE") {
        let p = PathBuf::from(&portable);
        if !portable.trim().is_empty() && p.exists() {
            return p;
        }
    }
    std::env::current_exe().unwrap_or_default()
}

/// Detects whether the current process is an NSH dev/test host rather than packaged CommaHash.
fn is_dev_or_test_exe(exe: &Path) -> bool {
    let Some(name) = exe.file_name().and_then(|s| s.to_str()) else {
        return true;
    };
    let lower = name.to_ascii_lowercase();
    lower.contains("nsh-windows-host")
        || lower.contains("nsh-macos-host")
        || lower.contains("nsh-linux-host")
        || lower.contains("nsh-test")
        || lower.contains("nsh_test")
        || lower.contains("commahash_native")
        || lower.contains("commahash-native")
        || lower.starts_with("nsh")
}

fn find_format_def(ext: &str) -> Option<&'static FormatDef> {
    let normalized = if ext.starts_with('.') {
        ext.to_ascii_lowercase()
    } else {
        format!(".{}", ext.to_ascii_lowercase())
    };
    FORMAT_DEFS.iter().find(|d| d.ext == normalized)
}

fn is_supported_launch_doc(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| classify_doc_ext(name).is_some())
}

/// Drops the verbatim prefix Windows' `canonicalize` adds (`\\?\C:\a`, `\\?\UNC\server\share`), which other
/// programs do not take.
fn without_verbatim_prefix(path: &str) -> String {
    match path.strip_prefix(r"\\?\UNC\") {
        Some(share) => format!(r"\\{share}"),
        None => path.strip_prefix(r"\\?\").unwrap_or(path).to_owned(),
    }
}

/// The one path of the file `path` names, through links, junctions, mapped drives and letter case; the
/// absolute path itself when there is no such file.
fn canonical_path(path: &Path) -> String {
    let resolved = path
        .canonicalize()
        .or_else(|_| std::path::absolute(path))
        .unwrap_or_else(|_| path.to_path_buf());
    without_verbatim_prefix(&resolved.to_string_lossy())
}

/// The documents among the command-line arguments, as absolute paths written the way they were given
/// (the host reports the same launch with these paths), each file once.
fn launch_documents(args: impl Iterator<Item = String>, cwd: Option<&Path>) -> Vec<String> {
    let mut seen = Vec::new();
    let mut out = Vec::new();
    for arg in args {
        let arg = arg.trim();
        if arg.is_empty() || arg.starts_with('-') {
            continue;
        }
        let path = cwd.map_or_else(|| PathBuf::from(arg), |base| base.join(arg));
        if !path.is_file() || !is_supported_launch_doc(&path) {
            continue;
        }
        let identity = canonical_path(&path);
        if seen.contains(&identity) {
            continue;
        }
        seen.push(identity);
        let absolute = std::path::absolute(&path).unwrap_or(path);
        out.push(absolute.to_string_lossy().into_owned());
    }
    out
}

/// Returns supported document file paths passed on cold launch via OS command-line arguments.
fn collect_launch_file_args() -> Vec<String> {
    let args = std::env::args_os()
        .skip(1)
        .filter_map(|arg| arg.into_string().ok());
    launch_documents(args, std::env::current_dir().ok().as_deref())
}

/* ── File Manager & Recycle Bin ── */

fn run_quietly(command: &mut Command) -> Result<(), String> {
    let output = command
        .stdin(Stdio::null())
        .output()
        .map_err(|e| e.to_string())?;
    if output.status.success() {
        return Ok(());
    }
    let message = String::from_utf8_lossy(&output.stderr).trim().to_owned();
    Err(if message.is_empty() {
        format!("the system command ended with {}", output.status)
    } else {
        message
    })
}

/// Shows the file in the system's file manager, selected in its folder.
fn reveal_in_file_manager(path: &Path) -> Result<(), String> {
    if !path.exists() {
        return Err("The file no longer exists.".to_owned());
    }
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt as _;
        // Explorer reads its command line itself: the quotes go around the path, not around the
        // whole `/select,` argument as `arg` would put them. A Windows path has no quotes in it.
        Command::new("explorer.exe")
            .raw_arg(format!("/select,\"{}\"", path.display()))
            .spawn()
            .map(drop)
            .map_err(|e| e.to_string())
    }
    #[cfg(target_os = "macos")]
    {
        run_quietly(Command::new("open").arg("-R").arg(path))
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        let uri = format!("file://{}", percent_encode_path(&path.to_string_lossy()));
        let shown = run_quietly(Command::new("dbus-send").args([
            "--session",
            "--print-reply",
            "--dest=org.freedesktop.FileManager1",
            "/org/freedesktop/FileManager1",
            "org.freedesktop.FileManager1.ShowItems",
            &format!("array:string:{uri}"),
            "string:",
        ]));
        shown.or_else(|_| run_quietly(Command::new("xdg-open").arg(path.parent().unwrap_or(path))))
    }
}

#[cfg(any(test, not(any(target_os = "windows", target_os = "macos"))))]
fn percent_encode_path(path: &str) -> String {
    let mut out = String::with_capacity(path.len());
    for b in path.bytes() {
        if b.is_ascii_alphanumeric() || b"/-_.~".contains(&b) {
            out.push(char::from(b));
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// Opens the file with the program the system has for it.
fn open_with_system(path: &Path) -> Result<(), String> {
    if !path.exists() {
        return Err("The file no longer exists.".to_owned());
    }
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt as _;
        Command::new("explorer.exe")
            .raw_arg(format!("\"{}\"", path.display()))
            .spawn()
            .map(drop)
            .map_err(|e| e.to_string())
    }
    #[cfg(target_os = "macos")]
    {
        run_quietly(Command::new("open").arg(path))
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        run_quietly(Command::new("xdg-open").arg(path))
    }
}

/// A path for a PDF that is only made to print it, in a folder where those of days before are gone.
fn print_file(title: &str) -> Result<PathBuf, String> {
    let folder = std::env::temp_dir().join("commahash-print");
    std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    for entry in std::fs::read_dir(&folder).into_iter().flatten().flatten() {
        let age = entry.metadata().and_then(|meta| meta.modified()).ok();
        let age = age.and_then(|time| time.elapsed().ok());
        if age.is_some_and(|age| age > std::time::Duration::from_hours(24)) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
    let name: String = title
        .chars()
        .map(|c| if c.is_control() || r#"\/:*?"<>|"#.contains(c) { '_' } else { c })
        .take(80)
        .collect();
    let name = if name.trim().is_empty() { "Document" } else { name.trim() };
    // A program may still have the last print of the same document open.
    (1..1000)
        .map(|n| folder.join(if n == 1 { format!("{name}.pdf") } else { format!("{name} ({n}).pdf") }))
        .find(|path| !path.exists() || std::fs::remove_file(path).is_ok())
        .ok_or_else(|| "The folder for printing is full.".to_owned())
}

/// Moves the file to the Recycle Bin (the Trash), from where it can be restored.
fn move_to_trash(path: &Path) -> Result<(), String> {
    if !path.exists() {
        return Err("The file no longer exists.".to_owned());
    }
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt as _;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        // The path goes through the environment, so no character in it is read as PowerShell.
        run_quietly(
            Command::new("powershell.exe")
                .args([
                    "-NoProfile",
                    "-NonInteractive",
                    "-Command",
                    "$ErrorActionPreference = 'Stop'; Add-Type -AssemblyName Microsoft.VisualBasic; \
                     [Microsoft.VisualBasic.FileIO.FileSystem]::DeleteFile($env:COMMAHASH_TRASH_PATH, \
                     'OnlyErrorDialogs', 'SendToRecycleBin')",
                ])
                .env("COMMAHASH_TRASH_PATH", path)
                .creation_flags(CREATE_NO_WINDOW),
        )
    }
    #[cfg(target_os = "macos")]
    {
        run_quietly(Command::new("osascript").args([
            "-e",
            "on run argv",
            "-e",
            "tell application \"Finder\" to delete (POSIX file (item 1 of argv) as alias)",
            "-e",
            "end run",
            &path.to_string_lossy(),
        ]))
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        run_quietly(Command::new("gio").args(["trash", "--"]).arg(path))
    }
}

/* ── Native File Dialogs ── */

/// A file dialog of the system, which knows the paths of what is picked.
#[cfg(target_os = "windows")]
fn file_dialog(title: &str, directory: &str) -> rfd::FileDialog {
    let dialog = rfd::FileDialog::new().set_title(title);
    if Path::new(directory).is_dir() {
        dialog.set_directory(directory)
    } else {
        dialog
    }
}

#[cfg(target_os = "windows")]
fn pick_documents(directory: &str) -> Vec<String> {
    let extensions = |group: &str| -> Vec<&str> {
        FORMAT_DEFS
            .iter()
            .filter(|d| group.is_empty() || d.group == group)
            .map(|d| d.ext.trim_start_matches('.'))
            .collect()
    };
    file_dialog("Open files", directory)
        .add_filter("Documents and tables", &extensions(""))
        .add_filter("Markdown", &extensions("markdown"))
        .add_filter("Word", &extensions("word"))
        .add_filter("Excel", &extensions("excel"))
        .add_filter("CSV and TSV", &extensions("csv"))
        .pick_files()
        .unwrap_or_default()
        .into_iter()
        .map(|p| p.to_string_lossy().into_owned())
        .collect()
}

#[cfg(target_os = "windows")]
fn pick_folder(directory: &str) -> Option<String> {
    file_dialog("Open vault folder", directory)
        .pick_folder()
        .map(|p| p.to_string_lossy().into_owned())
}

#[cfg(target_os = "windows")]
fn pick_save_path(directory: &str, file_name: &str, extension: &str) -> Option<String> {
    file_dialog("Save as", directory)
        .set_file_name(file_name)
        .add_filter(extension.to_ascii_uppercase(), &[extension])
        .add_filter("All files", &["*"])
        .save_file()
        .map(|p| p.to_string_lossy().into_owned())
}

#[cfg(not(target_os = "windows"))]
fn pick_documents(_directory: &str) -> Vec<String> {
    Vec::new()
}

#[cfg(not(target_os = "windows"))]
fn pick_folder(_directory: &str) -> Option<String> {
    None
}

#[cfg(not(target_os = "windows"))]
fn pick_save_path(_directory: &str, _file_name: &str, _extension: &str) -> Option<String> {
    None
}

/* ── Windows Implementation (instant in-process HKCU via winreg — zero subprocess spawns) ── */

#[cfg(target_os = "windows")]
mod os_impl {
    use std::os::windows::process::CommandExt;
    use std::path::{Path, PathBuf};
    use std::process::Command;

    use winreg::enums::{HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE, REG_NONE};
    use winreg::{RegKey, RegValue};

    use super::{
        FORMAT_DEFS, NativeDefaultAppsStatus, NativeFileFormatStatus, NativeRegisterResult,
        find_format_def, is_dev_or_test_exe, resolve_executable_path,
    };

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    /// A file type of Explorer: formats that share a name and an icon.
    struct FileType {
        group: &'static str,
        prog_id: &'static str,
        description: &'static str,
        icon: &'static [u8],
        icon_file: &'static str,
    }

    const FILE_TYPES: [FileType; 4] = [
        FileType {
            group: "markdown",
            prog_id: "CommaHash.Markdown",
            description: "Markdown Document (CommaHash)",
            icon: include_bytes!("../../../assets/icon-markdown.ico"),
            icon_file: "markdown.ico",
        },
        FileType {
            group: "csv",
            prog_id: "CommaHash.CSV",
            description: "CSV / TSV Table (CommaHash)",
            icon: include_bytes!("../../../assets/icon-csv.ico"),
            icon_file: "csv.ico",
        },
        FileType {
            group: "word",
            prog_id: "CommaHash.Word",
            description: "Word Document (CommaHash)",
            icon: include_bytes!("../../../assets/icon-word.ico"),
            icon_file: "word.ico",
        },
        FileType {
            group: "excel",
            prog_id: "CommaHash.Excel",
            description: "Excel Workbook (CommaHash)",
            icon: include_bytes!("../../../assets/icon-excel.ico"),
            icon_file: "excel.ico",
        },
    ];

    fn format_icons_dir() -> Option<PathBuf> {
        if let Ok(local) = std::env::var("LOCALAPPDATA")
            && !local.trim().is_empty()
        {
            return Some(PathBuf::from(local).join("CommaHash").join("icons"));
        }
        let profile = std::env::var("USERPROFILE").ok()?;
        if profile.trim().is_empty() {
            return None;
        }
        Some(
            PathBuf::from(profile)
                .join("AppData")
                .join("Local")
                .join("CommaHash")
                .join("icons"),
        )
    }

    fn write_icon_if_changed(path: &Path, bytes: &[u8]) -> bool {
        if let Ok(existing) = std::fs::read(path)
            && existing == bytes
        {
            return true;
        }
        std::fs::write(path, bytes).is_ok()
    }

    /// Where Explorer finds the icon of a file type, once it is written there.
    fn install_format_icon(file_type: &FileType) -> Option<PathBuf> {
        let dir = format_icons_dir()?;
        std::fs::create_dir_all(&dir).ok()?;
        let path = dir.join(file_type.icon_file);
        write_icon_if_changed(&path, file_type.icon).then_some(path)
    }

    fn remove_format_icons() {
        let Some(dir) = format_icons_dir() else {
            return;
        };
        for file_type in &FILE_TYPES {
            let _ = std::fs::remove_file(dir.join(file_type.icon_file));
        }
        let _ = std::fs::remove_dir(&dir);
    }

    fn win_prog_id(group: &str) -> &'static str {
        FILE_TYPES
            .iter()
            .find(|file_type| file_type.group == group)
            .map_or(FILE_TYPES[0].prog_id, |file_type| file_type.prog_id)
    }

    fn hkcu_read_str(hkcu: &RegKey, subkey: &str, value_name: &str) -> Option<String> {
        let key = hkcu.open_subkey_with_flags(subkey, KEY_READ).ok()?;
        key.get_value::<String, _>(value_name).ok()
    }

    fn hkcu_has_value(hkcu: &RegKey, subkey: &str, value_name: &str) -> bool {
        let Ok(key) = hkcu.open_subkey_with_flags(subkey, KEY_READ) else {
            return false;
        };
        key.get_raw_value(value_name).is_ok()
    }

    fn hkcu_set_str(hkcu: &RegKey, subkey: &str, value_name: &str, data: &str) -> bool {
        let Ok((key, _)) = hkcu.create_subkey(subkey) else {
            return false;
        };
        key.set_value(value_name, &data).is_ok()
    }

    fn hkcu_set_empty(hkcu: &RegKey, subkey: &str, value_name: &str) -> bool {
        let Ok((key, _)) = hkcu.create_subkey(subkey) else {
            return false;
        };
        let empty = RegValue {
            bytes: Vec::new().into(),
            vtype: REG_NONE,
        };
        key.set_raw_value(value_name, &empty).is_ok()
    }

    fn is_commahash_prog_id(prog_id: &str) -> bool {
        let lower = prog_id.to_ascii_lowercase();
        lower.starts_with("commahash.") || lower.contains("commahash.exe") || lower == "commahash"
    }

    fn friendly_handler_name(prog_id: &str) -> String {
        if prog_id.is_empty() {
            return String::new();
        }
        if is_commahash_prog_id(prog_id) {
            return "CommaHash".to_owned();
        }
        let lower = prog_id.to_ascii_lowercase();
        if lower.contains("vscode") || lower.contains("code.exe") {
            return "VS Code".to_owned();
        }
        if lower.contains("excel") {
            return "Microsoft Excel".to_owned();
        }
        if lower.contains("obsidian") {
            return "Obsidian".to_owned();
        }
        if lower.contains("notepad++") {
            return "Notepad++".to_owned();
        }
        if lower.contains("notepad") || lower == "txtfile" || lower.starts_with("appx") {
            return "Windows Notepad".to_owned();
        }
        if lower.contains("cursor") {
            return "Cursor".to_owned();
        }
        if lower.contains("zed") {
            return "Zed".to_owned();
        }
        if lower.contains("libreoffice") || lower.contains("calc") {
            return "LibreOffice".to_owned();
        }
        if lower.contains("edge") {
            return "Microsoft Edge".to_owned();
        }
        if lower.contains("chrome") {
            return "Google Chrome".to_owned();
        }
        prog_id
            .strip_prefix("Applications\\")
            .unwrap_or(prog_id)
            .to_owned()
    }

    pub fn get_status() -> NativeDefaultAppsStatus {
        let exe = resolve_executable_path();
        let is_dev = is_dev_or_test_exe(&exe);
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let cap_key = hkcu
            .open_subkey_with_flags(
                r"Software\CommaHash\Capabilities\FileAssociations",
                KEY_READ,
            )
            .ok();

        let mut any_registered = false;
        let mut formats = Vec::with_capacity(FORMAT_DEFS.len());

        for def in FORMAT_DEFS {
            let uc_sub = format!(
                r"Software\Microsoft\Windows\CurrentVersion\Explorer\FileExts\{}\UserChoice",
                def.ext
            );
            let user_choice = hkcu_read_str(&hkcu, &uc_sub, "ProgId").unwrap_or_default();

            let ext_sub = format!(r"Software\Classes\{}", def.ext);
            let hkcu_default = hkcu_read_str(&hkcu, &ext_sub, "").unwrap_or_default();

            let owp_sub = format!(r"Software\Classes\{}\OpenWithProgids", def.ext);
            let in_cap = cap_key
                .as_ref()
                .is_some_and(|k| k.get_raw_value(def.ext).is_ok());
            let is_registered = hkcu_has_value(&hkcu, &owp_sub, win_prog_id(def.group))
                || in_cap
                || is_commahash_prog_id(&hkcu_default);
            if is_registered {
                any_registered = true;
            }

            let active_prog_id = if !user_choice.is_empty() {
                user_choice.as_str()
            } else if !hkcu_default.is_empty() {
                hkcu_default.as_str()
            } else {
                ""
            };

            let is_default = is_commahash_prog_id(active_prog_id);
            let needs_os_settings = !user_choice.is_empty() && !is_default;

            formats.push(NativeFileFormatStatus {
                ext: def.ext.to_owned(),
                label: def.label.to_owned(),
                group: def.group.to_owned(),
                default_selected: def.default_checked,
                is_default,
                is_registered,
                current_handler: friendly_handler_name(active_prog_id),
                needs_os_settings,
            });
        }

        NativeDefaultAppsStatus {
            platform: "windows".to_owned(),
            executable_path: exe.to_string_lossy().into_owned(),
            is_dev_runtime: is_dev,
            any_registered,
            formats,
        }
    }

    fn notify_windows_shell() {
        // Refresh Explorer icon & file-association cache cleanly without unsafe FFI
        let _ = Command::new("ie4uinit.exe")
            .arg("-show")
            .creation_flags(CREATE_NO_WINDOW)
            .status();
    }

    pub fn set_defaults(extensions: &[String]) -> NativeRegisterResult {
        let exe = resolve_executable_path();
        if is_dev_or_test_exe(&exe) {
            return NativeRegisterResult {
                ok: false,
                registered_exts: Vec::new(),
                default_exts: Vec::new(),
                needs_os_settings: false,
                message: "Default app registration is disabled in development/test hosts. Run the packaged CommaHash.exe to register file associations.".to_owned(),
            };
        }

        let exe_str = exe.to_string_lossy();
        if !Path::new(exe_str.as_ref()).is_file() {
            return NativeRegisterResult {
                ok: false,
                registered_exts: Vec::new(),
                default_exts: Vec::new(),
                needs_os_settings: false,
                message: format!("Could not locate CommaHash executable at {exe_str}."),
            };
        }

        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let open_cmd = format!("\"{exe_str}\" \"%1\"");
        let app_icon = format!("\"{exe_str}\",0");

        // 1. Register ProgIDs, each with an icon of its own
        for file_type in &FILE_TYPES {
            let icon = install_format_icon(file_type).map_or_else(
                || app_icon.clone(),
                |path| format!("\"{}\",0", path.to_string_lossy()),
            );
            let base = format!(r"Software\Classes\{}", file_type.prog_id);
            hkcu_set_str(&hkcu, &base, "", file_type.description);
            hkcu_set_str(&hkcu, &format!(r"{base}\DefaultIcon"), "", &icon);
            hkcu_set_str(&hkcu, &format!(r"{base}\shell\open\command"), "", &open_cmd);
        }

        // 2. Register Applications\CommaHash.exe for Windows "Open with" (uses main app icon)
        let app_sub = r"Software\Classes\Applications\CommaHash.exe";
        hkcu_set_str(&hkcu, app_sub, "FriendlyAppName", "CommaHash");
        hkcu_set_str(&hkcu, &format!(r"{app_sub}\DefaultIcon"), "", &app_icon);
        hkcu_set_str(
            &hkcu,
            &format!(r"{app_sub}\shell\open\command"),
            "",
            &open_cmd,
        );

        // 3. Register Capabilities + RegisteredApplications for Windows 10/11 Settings -> Default apps
        let cap_sub = r"Software\CommaHash\Capabilities";
        hkcu_set_str(&hkcu, cap_sub, "ApplicationName", "CommaHash");
        hkcu_set_str(
            &hkcu,
            cap_sub,
            "ApplicationDescription",
            "Calm native desktop studio for notes, Word documents, spreadsheets and CSV tables.",
        );
        hkcu_set_str(
            &hkcu,
            r"Software\RegisteredApplications",
            "CommaHash",
            r"Software\CommaHash\Capabilities",
        );

        let mut registered_exts = Vec::new();
        let mut default_exts = Vec::new();
        let mut needs_os_settings = false;

        for raw_ext in extensions {
            let Some(def) = find_format_def(raw_ext) else {
                continue;
            };
            let ext_sub = format!(r"Software\Classes\{}", def.ext);
            let owp_sub = format!(r"{ext_sub}\OpenWithProgids");
            let st_sub = format!(r"{app_sub}\SupportedTypes");
            let cap_assoc = format!(r"{cap_sub}\FileAssociations");
            let prog_id = win_prog_id(def.group);

            let ok1 = hkcu_set_empty(&hkcu, &owp_sub, prog_id);
            let ok2 = hkcu_set_empty(&hkcu, &st_sub, def.ext);
            let ok3 = hkcu_set_str(&hkcu, &cap_assoc, def.ext, prog_id);
            let ok4 = hkcu_set_str(&hkcu, &ext_sub, "", prog_id);

            if ok1 || ok2 || ok3 || ok4 {
                registered_exts.push(def.ext.to_owned());
            }

            let uc_sub = format!(
                r"Software\Microsoft\Windows\CurrentVersion\Explorer\FileExts\{}\UserChoice",
                def.ext
            );
            let uc = hkcu_read_str(&hkcu, &uc_sub, "ProgId").unwrap_or_default();
            if uc.is_empty() || is_commahash_prog_id(&uc) {
                default_exts.push(def.ext.to_owned());
            } else {
                needs_os_settings = true;
            }
        }

        notify_windows_shell();

        let message = if registered_exts.is_empty() {
            "No supported file formats were selected.".to_owned()
        } else if needs_os_settings {
            format!(
                "Registered {} format(s) ({} immediately active). Confirm the remaining locked format(s) in Windows Default Apps.",
                registered_exts.len(),
                default_exts.len()
            )
        } else {
            format!(
                "CommaHash is now the default app for {} format(s).",
                default_exts.len()
            )
        };

        NativeRegisterResult {
            ok: !registered_exts.is_empty(),
            registered_exts,
            default_exts,
            needs_os_settings,
            message,
        }
    }

    pub fn unregister_defaults() -> NativeRegisterResult {
        let exe = resolve_executable_path();
        if is_dev_or_test_exe(&exe) {
            return NativeRegisterResult {
                ok: false,
                registered_exts: Vec::new(),
                default_exts: Vec::new(),
                needs_os_settings: false,
                message: "Unregistration is skipped inside development/test hosts.".to_owned(),
            };
        }

        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        for def in FORMAT_DEFS {
            let ext_sub = format!(r"Software\Classes\{}", def.ext);
            if let Some(cur) = hkcu_read_str(&hkcu, &ext_sub, "")
                && is_commahash_prog_id(&cur)
                && let Ok(key) = hkcu.open_subkey_with_flags(&ext_sub, KEY_SET_VALUE)
            {
                let _ = key.delete_value("");
            }
            let owp_sub = format!(r"{ext_sub}\OpenWithProgids");
            if let Ok(key) = hkcu.open_subkey_with_flags(&owp_sub, KEY_SET_VALUE) {
                let _ = key.delete_value(win_prog_id(def.group));
            }
        }

        for file_type in &FILE_TYPES {
            let _ = hkcu.delete_subkey_all(format!(r"Software\Classes\{}", file_type.prog_id));
        }
        let _ = hkcu.delete_subkey_all(r"Software\Classes\Applications\CommaHash.exe");
        let _ = hkcu.delete_subkey_all(r"Software\CommaHash");
        if let Ok(key) =
            hkcu.open_subkey_with_flags(r"Software\RegisteredApplications", KEY_SET_VALUE)
        {
            let _ = key.delete_value("CommaHash");
        }

        remove_format_icons();
        notify_windows_shell();

        NativeRegisterResult {
            ok: true,
            registered_exts: Vec::new(),
            default_exts: Vec::new(),
            needs_os_settings: false,
            message: "Removed CommaHash file-association registrations for the current user."
                .to_owned(),
        }
    }

    pub fn open_os_settings() -> bool {
        // Deep-link directly into Windows Settings -> Default apps -> CommaHash
        Command::new("cmd.exe")
            .args([
                "/C",
                "start",
                "",
                "ms-settings:defaultapps?registeredAppUser=CommaHash",
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .is_ok()
    }
}

/* ── Linux Implementation (XDG desktop entry + xdg-mime) ── */

#[cfg(target_os = "linux")]
mod os_impl {
    use std::path::PathBuf;
    use std::process::Command;

    use super::{
        FORMAT_DEFS, NativeDefaultAppsStatus, NativeFileFormatStatus, NativeRegisterResult,
        find_format_def, is_dev_or_test_exe, resolve_executable_path,
    };

    const DESKTOP_ID: &str = "dev.commahash.desktop.desktop";

    fn mime_for_ext(ext: &str) -> &'static str {
        match ext {
            ".mdx" => "text/mdx",
            ".csv" => "text/csv",
            ".tsv" => "text/tab-separated-values",
            ".txt" => "text/plain",
            ".docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
            ".docm" => "application/vnd.ms-word.document.macroEnabled.12",
            ".xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
            ".xlsm" => "application/vnd.ms-excel.sheet.macroEnabled.12",
            _ => "text/markdown",
        }
    }

    fn user_applications_dir() -> Option<PathBuf> {
        if let Ok(xdg) = std::env::var("XDG_DATA_HOME")
            && !xdg.trim().is_empty()
        {
            return Some(PathBuf::from(xdg).join("applications"));
        }
        let home = std::env::var("HOME").ok()?;
        Some(PathBuf::from(home).join(".local/share/applications"))
    }

    fn query_xdg_default(mime: &str) -> String {
        let Ok(out) = Command::new("xdg-mime")
            .args(["query", "default", mime])
            .output()
        else {
            return String::new();
        };
        if !out.status.success() {
            return String::new();
        }
        String::from_utf8_lossy(&out.stdout).trim().to_owned()
    }

    pub fn get_status() -> NativeDefaultAppsStatus {
        let exe = resolve_executable_path();
        let is_dev = is_dev_or_test_exe(&exe);
        let desktop_exists = user_applications_dir()
            .map(|d| d.join(DESKTOP_ID).is_file())
            .unwrap_or(false);

        let mut any_registered = desktop_exists;
        let mut formats = Vec::with_capacity(FORMAT_DEFS.len());

        for def in FORMAT_DEFS {
            let cur = query_xdg_default(mime_for_ext(def.ext));
            let is_default = cur.to_ascii_lowercase().contains("commahash");
            if is_default {
                any_registered = true;
            }
            let friendly = if is_default {
                "CommaHash".to_owned()
            } else {
                cur.trim_end_matches(".desktop").to_owned()
            };
            formats.push(NativeFileFormatStatus {
                ext: def.ext.to_owned(),
                label: def.label.to_owned(),
                group: def.group.to_owned(),
                default_selected: def.default_checked,
                is_default,
                is_registered: desktop_exists || is_default,
                current_handler: friendly,
                needs_os_settings: false,
            });
        }

        NativeDefaultAppsStatus {
            platform: "linux".to_owned(),
            executable_path: exe.to_string_lossy().into_owned(),
            is_dev_runtime: is_dev,
            any_registered,
            formats,
        }
    }

    pub fn set_defaults(extensions: &[String]) -> NativeRegisterResult {
        let exe = resolve_executable_path();
        if is_dev_or_test_exe(&exe) {
            return NativeRegisterResult {
                ok: false,
                registered_exts: Vec::new(),
                default_exts: Vec::new(),
                needs_os_settings: false,
                message: "Default app registration is disabled in development/test hosts."
                    .to_owned(),
            };
        }

        let Some(apps_dir) = user_applications_dir() else {
            return NativeRegisterResult {
                ok: false,
                registered_exts: Vec::new(),
                default_exts: Vec::new(),
                needs_os_settings: false,
                message: "Could not resolve ~/.local/share/applications.".to_owned(),
            };
        };

        let mut mimes: Vec<&'static str> = Vec::new();
        let mut selected_exts: Vec<String> = Vec::new();
        for raw in extensions {
            if let Some(def) = find_format_def(raw) {
                selected_exts.push(def.ext.to_owned());
                let mime = mime_for_ext(def.ext);
                if !mimes.contains(&mime) {
                    mimes.push(mime);
                }
            }
        }
        if selected_exts.is_empty() {
            return NativeRegisterResult {
                ok: false,
                registered_exts: Vec::new(),
                default_exts: Vec::new(),
                needs_os_settings: false,
                message: "No supported file formats were selected.".to_owned(),
            };
        }

        let desktop_body = format!(
            "[Desktop Entry]\nType=Application\nName=CommaHash\nComment=Markdown, Obsidian & CSV studio\nExec=\"{}\" %F\nTerminal=false\nCategories=Office;TextEditor;\nMimeType={};\n",
            exe.to_string_lossy(),
            mimes.join(";")
        );
        if std::fs::create_dir_all(&apps_dir).is_ok() {
            let _ = std::fs::write(apps_dir.join(DESKTOP_ID), desktop_body);
            let _ = Command::new("update-desktop-database")
                .arg(&apps_dir)
                .status();
        }

        let mut ok_any = false;
        for mime in &mimes {
            if Command::new("xdg-mime")
                .args(["default", DESKTOP_ID, mime])
                .status()
                .is_ok_and(|s| s.success())
            {
                ok_any = true;
            }
        }

        NativeRegisterResult {
            ok: ok_any,
            registered_exts: selected_exts.clone(),
            default_exts: if ok_any { selected_exts } else { Vec::new() },
            needs_os_settings: false,
            message: if ok_any {
                format!(
                    "Set CommaHash as the default Linux handler for {} MIME type(s).",
                    mimes.len()
                )
            } else {
                "Could not run xdg-mime to register default handlers.".to_owned()
            },
        }
    }

    pub fn unregister_defaults() -> NativeRegisterResult {
        if let Some(apps_dir) = user_applications_dir() {
            let _ = std::fs::remove_file(apps_dir.join(DESKTOP_ID));
            let _ = Command::new("update-desktop-database")
                .arg(&apps_dir)
                .status();
        }
        NativeRegisterResult {
            ok: true,
            registered_exts: Vec::new(),
            default_exts: Vec::new(),
            needs_os_settings: false,
            message: "Removed CommaHash desktop association entry.".to_owned(),
        }
    }

    pub fn open_os_settings() -> bool {
        Command::new("gnome-control-center")
            .arg("default-apps")
            .spawn()
            .or_else(|_| Command::new("systemsettings").spawn())
            .is_ok()
    }
}

/* ── macOS Implementation (LaunchServices registration + Finder guidance) ── */

#[cfg(target_os = "macos")]
mod os_impl {
    use std::path::PathBuf;
    use std::process::Command;

    use super::{
        FORMAT_DEFS, NativeDefaultAppsStatus, NativeFileFormatStatus, NativeRegisterResult,
        find_format_def, is_dev_or_test_exe, resolve_executable_path,
    };

    fn uti_for_ext(ext: &str) -> &'static str {
        match ext {
            ".csv" => "public.comma-separated-values-text",
            ".tsv" => "public.tab-separated-values-text",
            ".txt" => "public.plain-text",
            ".docx" => "org.openxmlformats.wordprocessingml.document",
            ".docm" => "org.openxmlformats.wordprocessingml.document.macroenabled",
            ".xlsx" => "org.openxmlformats.spreadsheetml.sheet",
            ".xlsm" => "org.openxmlformats.spreadsheetml.sheet.macroenabled",
            _ => "net.daringfireball.markdown",
        }
    }

    fn find_app_bundle() -> Option<PathBuf> {
        let exe = resolve_executable_path();
        for anc in exe.ancestors() {
            if anc.extension().and_then(|s| s.to_str()) == Some("app") {
                return Some(anc.to_path_buf());
            }
        }
        None
    }

    fn read_ls_prefs_xml() -> String {
        let Ok(home) = std::env::var("HOME") else {
            return String::new();
        };
        let plist = PathBuf::from(home).join(
            "Library/Preferences/com.apple.LaunchServices/com.apple.launchservices.secure.plist",
        );
        let Ok(out) = Command::new("plutil")
            .args(["-convert", "xml1", "-o", "-", &plist.to_string_lossy()])
            .output()
        else {
            return String::new();
        };
        if out.status.success() {
            String::from_utf8_lossy(&out.stdout).into_owned()
        } else {
            String::new()
        }
    }

    pub fn get_status() -> NativeDefaultAppsStatus {
        let exe = resolve_executable_path();
        let is_dev = is_dev_or_test_exe(&exe);
        let has_bundle = find_app_bundle().is_some();
        let ls_xml = read_ls_prefs_xml().to_ascii_lowercase();
        let commahash_in_ls = ls_xml.contains("dev.commahash.desktop");

        let formats = FORMAT_DEFS
            .iter()
            .map(|def| {
                let is_default = commahash_in_ls && ls_xml.contains(uti_for_ext(def.ext));
                NativeFileFormatStatus {
                    ext: def.ext.to_owned(),
                    label: def.label.to_owned(),
                    group: def.group.to_owned(),
                    default_selected: def.default_checked,
                    is_default,
                    is_registered: has_bundle,
                    current_handler: if is_default {
                        "CommaHash".to_owned()
                    } else {
                        String::new()
                    },
                    needs_os_settings: !is_default,
                }
            })
            .collect();

        NativeDefaultAppsStatus {
            platform: "macos".to_owned(),
            executable_path: exe.to_string_lossy().into_owned(),
            is_dev_runtime: is_dev,
            any_registered: has_bundle,
            formats,
        }
    }

    pub fn set_defaults(extensions: &[String]) -> NativeRegisterResult {
        let selected: Vec<String> = extensions
            .iter()
            .filter_map(|e| find_format_def(e).map(|d| d.ext.to_owned()))
            .collect();
        let Some(bundle) = find_app_bundle() else {
            return NativeRegisterResult {
                ok: false,
                registered_exts: Vec::new(),
                default_exts: Vec::new(),
                needs_os_settings: false,
                message: "Default app registration requires running from CommaHash.app.".to_owned(),
            };
        };

        let _ = Command::new("/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister")
            .args(["-f", &bundle.to_string_lossy()])
            .status();

        NativeRegisterResult {
            ok: true,
            registered_exts: selected,
            default_exts: Vec::new(),
            needs_os_settings: true,
            message: "Registered CommaHash.app with macOS LaunchServices. In Finder, right-click a file → Get Info → Open with → CommaHash → Change All.".to_owned(),
        }
    }

    pub fn unregister_defaults() -> NativeRegisterResult {
        NativeRegisterResult {
            ok: true,
            registered_exts: Vec::new(),
            default_exts: Vec::new(),
            needs_os_settings: true,
            message: "To change defaults on macOS, use Finder → Get Info → Open with → Change All."
                .to_owned(),
        }
    }

    pub fn open_os_settings() -> bool {
        if let Some(bundle) = find_app_bundle() {
            Command::new("open")
                .args(["-R", &bundle.to_string_lossy()])
                .spawn()
                .is_ok()
        } else {
            false
        }
    }
}

/// Native OS integration module (default file associations & cold-launch CLI arguments).
#[module]
pub struct SystemNative;

#[module]
impl SystemNative {
    /// Returns supported Markdown/MDX/CSV file paths passed via CLI arguments at cold launch.
    pub fn launch_file_args() -> Vec<String> {
        collect_launch_file_args()
    }

    /// Queries the current OS default file-association state for all CommaHash formats off the UI thread.
    pub async fn get_default_apps_status() -> Result<NativeDefaultAppsStatus, String> {
        blocking(os_impl::get_status)
            .await
            .map_err(|err| format!("Failed to inspect OS default apps: {err}"))
    }

    /// Registers CommaHash as the default handler for the chosen file extensions off the UI thread.
    pub async fn set_default_apps(extensions: Vec<String>) -> Result<NativeRegisterResult, String> {
        blocking(move || os_impl::set_defaults(&extensions))
            .await
            .map_err(|err| format!("Failed to register default apps: {err}"))
    }

    /// Removes CommaHash's per-user OS file-association registrations off the UI thread.
    pub async fn unregister_default_apps() -> Result<NativeRegisterResult, String> {
        blocking(os_impl::unregister_defaults)
            .await
            .map_err(|err| format!("Failed to remove default app registrations: {err}"))
    }

    /// Opens the native OS Default Apps settings screen (Windows Settings deep-linked to CommaHash).
    pub async fn open_os_default_apps_settings() -> Result<bool, String> {
        blocking(os_impl::open_os_settings)
            .await
            .map_err(|err| format!("Failed to open OS settings: {err}"))
    }

    /// The one path of the file `path` names, through links, mapped drives and letter case, so that two
    /// ways to write a path can be told to be the same file.
    pub async fn canonical_path_async(path: String) -> Result<String, String> {
        blocking(move || canonical_path(Path::new(&path)))
            .await
            .map_err(|err| format!("Failed to resolve the path: {err}"))
    }

    /// Shows a file in Explorer, Finder or the Linux file manager, selected in its folder.
    pub async fn reveal_file(path: String) -> Result<(), String> {
        blocking(move || reveal_in_file_manager(Path::new(&path)))
            .await
            .map_err(|err| format!("Failed to show the file: {err}"))?
    }

    /// Opens a file with the program the system has for it.
    pub async fn open_file(path: String) -> Result<(), String> {
        blocking(move || open_with_system(Path::new(&path)))
            .await
            .map_err(|err| format!("Failed to open the file: {err}"))?
    }

    /// Where to write a PDF that is only made to print it. It is removed after a day.
    pub async fn print_file_path(title: String) -> Result<String, String> {
        blocking(move || print_file(&title).map(|path| path.to_string_lossy().into_owned()))
            .await
            .map_err(|err| format!("Failed to prepare the print: {err}"))?
    }

    /// Copies a file of any size. Fails when `target` exists.
    pub async fn copy_file(source: String, target: String) -> Result<(), String> {
        blocking(move || {
            let mut from = std::fs::File::open(&source)?;
            let mut to = std::fs::File::create_new(&target)?;
            std::io::copy(&mut from, &mut to).map(|_| ())
        })
        .await
        .map_err(|err| format!("Failed to copy the file: {err}"))?
        .map_err(|err| format!("Failed to copy the file: {err}"))
    }

    /// Whether two files hold the same bytes.
    pub async fn same_contents(first: String, second: String) -> Result<bool, String> {
        blocking(move || Ok(std::fs::read(&first)? == std::fs::read(&second)?))
            .await
            .map_err(|err| format!("Failed to compare the files: {err}"))?
            .map_err(|err: std::io::Error| format!("Failed to compare the files: {err}"))
    }

    /// Moves a file to the Recycle Bin or Trash.
    pub async fn trash_file(path: String) -> Result<(), String> {
        blocking(move || move_to_trash(Path::new(&path)))
            .await
            .map_err(|err| format!("Failed to delete the file: {err}"))?
    }

    /// Whether `pickDocuments`, `pickFolder` and `pickSavePath` show a dialog on this system.
    pub fn has_native_dialogs() -> bool {
        cfg!(target_os = "windows")
    }

    /// Asks for documents to open. Resolves with their paths, none when the dialog is cancelled.
    pub async fn pick_documents(directory: String) -> Result<Vec<String>, String> {
        blocking(move || pick_documents(&directory))
            .await
            .map_err(|err| format!("Failed to show the dialog: {err}"))
    }

    /// Asks for a folder. Resolves with `null` when the dialog is cancelled.
    pub async fn pick_folder(directory: String) -> Result<Option<String>, String> {
        blocking(move || pick_folder(&directory))
            .await
            .map_err(|err| format!("Failed to show the dialog: {err}"))
    }

    /// Asks where to save a file; the dialog itself asks before a file is replaced. Resolves with
    /// `null` when it is cancelled.
    pub async fn pick_save_path(
        directory: String,
        file_name: String,
        extension: String,
    ) -> Result<Option<String>, String> {
        blocking(move || pick_save_path(&directory, &file_name, &extension))
            .await
            .map_err(|err| format!("Failed to show the dialog: {err}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_all_supported_format_defs_and_safely_guards_dev_runtime() {
        assert!(find_format_def(".md").is_some());
        assert!(find_format_def("CSV").is_some());
        assert!(find_format_def(".exe").is_none());

        let expected_os = if cfg!(target_os = "windows") {
            "windows"
        } else if cfg!(target_os = "macos") {
            "macos"
        } else {
            "linux"
        };
        let status = os_impl::get_status();
        assert_eq!(status.platform, expected_os);
        assert_eq!(status.formats.len(), FORMAT_DEFS.len());
        // Unit test binary must be classified as dev/test runtime so tests never touch HKCU
        assert!(status.is_dev_runtime);
        let res = os_impl::set_defaults(&[".md".to_owned()]);
        assert!(!res.ok);
    }

    #[test]
    fn launch_arguments_name_each_document_once() {
        let dir = std::env::temp_dir().join(format!("commahash-launch-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let note = dir.join("My Note.md");
        std::fs::write(&note, "# Hi").unwrap();
        std::fs::write(dir.join("program.exe"), "").unwrap();

        let absolute = note.to_string_lossy().into_owned();
        let args = [
            "--flag",
            "My Note.md",
            absolute.as_str(),
            "missing.md",
            "program.exe",
        ];
        let found = launch_documents(args.into_iter().map(str::to_owned), Some(&dir));
        assert_eq!(found, vec![absolute.clone()]);
        assert!(!canonical_path(&note).starts_with(r"\\?\"));
        #[cfg(target_os = "windows")]
        assert_eq!(
            canonical_path(&note),
            canonical_path(Path::new(&absolute.to_ascii_uppercase()))
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_print_gets_a_file_of_its_own() {
        let title = format!("a/b: {}?", std::process::id());
        let first = print_file(&title).unwrap();
        assert!(first.to_string_lossy().ends_with(&format!("a_b_ {}_.pdf", std::process::id())));
        std::fs::write(&first, "x").unwrap();
        assert_eq!(print_file(&title).unwrap(), first);
        assert!(!first.exists());
    }

    #[test]
    fn paths_are_written_the_way_other_programs_take_them() {
        assert_eq!(without_verbatim_prefix(r"\\?\C:\a\b.md"), r"C:\a\b.md");
        assert_eq!(
            without_verbatim_prefix(r"\\?\UNC\server\share\b.md"),
            r"\\server\share\b.md"
        );
        assert_eq!(without_verbatim_prefix("/home/a/b.md"), "/home/a/b.md");
        assert_eq!(percent_encode_path("/a b/ç.md"), "/a%20b/%C3%A7.md");
    }

    #[test]
    fn embedded_format_icons_are_valid_multi_size_ico_archives() {
        const MD_ICO: &[u8] = include_bytes!("../../../assets/icon-markdown.ico");
        const CSV_ICO: &[u8] = include_bytes!("../../../assets/icon-csv.ico");
        const WORD_ICO: &[u8] = include_bytes!("../../../assets/icon-word.ico");
        const EXCEL_ICO: &[u8] = include_bytes!("../../../assets/icon-excel.ico");

        for (label, bytes) in [
            ("markdown", MD_ICO),
            ("csv", CSV_ICO),
            ("word", WORD_ICO),
            ("excel", EXCEL_ICO),
        ] {
            assert!(
                bytes.len() > 22,
                "{label} icon must contain a valid ICO header"
            );
            assert_eq!(
                &bytes[0..4],
                &[0, 0, 1, 0],
                "{label} icon must start with ICO signature"
            );
            let count = u16::from_le_bytes([bytes[4], bytes[5]]);
            assert!(
                count >= 6,
                "{label} icon should embed multi-resolution sizes (16..256px), got {count}"
            );
        }
        assert_ne!(
            MD_ICO, CSV_ICO,
            "Markdown and CSV Explorer icons must be visually distinct"
        );
    }
}
