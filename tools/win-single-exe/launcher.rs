#![windows_subsystem = "windows"]

use std::env;
use std::ffi::OsStr;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::os::windows::ffi::OsStrExt;
use std::path::{Component, Path, PathBuf};
use std::process::Command;
use std::ptr;
use std::time::Duration;

const FOOTER_MAGIC: &[u8; 8] = b"CHPKEND1";
const PAYLOAD_MAGIC: &[u8; 5] = b"CHPK\x01";
const COMPRESS_RAW: u8 = 0;
const COMPRESS_MSZIP: u8 = 2;

#[link(name = "cabinet")]
extern "system" {
    fn CreateDecompressor(
        algorithm: u32,
        allocation_routines: *const std::ffi::c_void,
        decompressor_handle: *mut *mut std::ffi::c_void,
    ) -> i32;
    fn Decompress(
        decompressor_handle: *mut std::ffi::c_void,
        compressed_data: *const u8,
        compressed_data_size: usize,
        uncompressed_buffer: *mut u8,
        uncompressed_buffer_size: usize,
        uncompressed_data_size: *mut usize,
    ) -> i32;
    fn CloseDecompressor(decompressor_handle: *mut std::ffi::c_void) -> i32;
}

#[link(name = "user32")]
extern "system" {
    fn MessageBoxW(
        hwnd: *mut std::ffi::c_void,
        text: *const u16,
        caption: *const u16,
        utype: u32,
    ) -> i32;
}

fn show_error_dialog(message: &str) {
    let title: Vec<u16> = OsStr::new("CommaHash").encode_wide().chain(Some(0)).collect();
    let body: Vec<u16> = OsStr::new(message).encode_wide().chain(Some(0)).collect();
    unsafe {
        MessageBoxW(ptr::null_mut(), body.as_ptr(), title.as_ptr(), 0x10);
    }
}

fn decompress_mszip(compressed: &[u8], expected_len: usize) -> Result<Vec<u8>, String> {
    let mut handle: *mut std::ffi::c_void = ptr::null_mut();
    let ok = unsafe { CreateDecompressor(2, ptr::null(), &mut handle) };
    if ok == 0 || handle.is_null() {
        return Err("Windows Cabinet.dll CreateDecompressor failed".to_string());
    }

    let mut out = vec![0u8; expected_len];
    let mut actual_len: usize = 0;
    let res = unsafe {
        Decompress(
            handle,
            compressed.as_ptr(),
            compressed.len(),
            out.as_mut_ptr(),
            out.len(),
            &mut actual_len,
        )
    };
    unsafe {
        CloseDecompressor(handle);
    }

    if res == 0 {
        return Err("Failed to decompress embedded CommaHash runtime".to_string());
    }
    out.truncate(actual_len);
    Ok(out)
}

fn read_u32_le(buf: &[u8], pos: &mut usize) -> Result<u32, String> {
    if *pos + 4 > buf.len() {
        return Err("Unexpected end of embedded bundle (u32)".to_string());
    }
    let v = u32::from_le_bytes(buf[*pos..*pos + 4].try_into().unwrap());
    *pos += 4;
    Ok(v)
}

fn read_u64_le(buf: &[u8], pos: &mut usize) -> Result<u64, String> {
    if *pos + 8 > buf.len() {
        return Err("Unexpected end of embedded bundle (u64)".to_string());
    }
    let v = u64::from_le_bytes(buf[*pos..*pos + 8].try_into().unwrap());
    *pos += 8;
    Ok(v)
}

fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write;
        let _ = write!(&mut out, "{:02x}", b);
    }
    out
}

fn is_safe_rel_path(rel: &Path) -> bool {
    if rel.is_absolute() {
        return false;
    }
    for comp in rel.components() {
        match comp {
            Component::Normal(_) => {}
            _ => return false,
        }
    }
    !rel.as_os_str().is_empty()
}

fn runtime_root_dir() -> PathBuf {
    if let Ok(local_app_data) = env::var("LOCALAPPDATA") {
        return PathBuf::from(local_app_data).join("CommaHash").join("runtime");
    }
    env::temp_dir().join("CommaHash-runtime")
}

/// Windows opens the program file of a running process for reading only.
fn is_running(runtime_dir: &Path) -> bool {
    let exe = runtime_dir.join("CommaHash.exe");
    exe.exists() && OpenOptions::new().write(true).open(&exe).is_err()
}

/// Whether the app is there to start. It may be newer than the one in this file: an update replaces the files of
/// `runtime_dir` and keeps its name, so nothing here may depend on a file that only this launcher writes.
fn is_ready(runtime_dir: &Path) -> bool {
    ["CommaHash.exe", "nsh/app.json", "nsh/bundle.nshc"].iter().all(|file| runtime_dir.join(file).exists())
}

/// Puts the extracted runtime in place: of an incomplete one that is there, or beside a launcher that was faster.
fn install_runtime(extracted: &Path, app_dir: &Path) -> Result<(), String> {
    if is_ready(app_dir) {
        let _ = fs::remove_dir_all(extracted);
        return Ok(());
    }
    if app_dir.exists() {
        // Files went missing: cleaned up, quarantined, or removed by another version.
        let _ = fs::remove_dir_all(app_dir);
    }
    if let Err(err) = fs::rename(extracted, app_dir) {
        let _ = fs::remove_dir_all(extracted);
        if !is_ready(app_dir) {
            return Err(format!("Could not finalize runtime extraction: {err}"));
        }
    }
    Ok(())
}

/// Whether another launcher may still be extracting into `dir`. An older one was stopped halfway.
fn is_being_extracted(dir: &fs::DirEntry) -> bool {
    dir.file_name().to_string_lossy().contains(".tmp.")
        && dir
            .metadata()
            .and_then(|meta| meta.modified())
            .is_ok_and(|time| time.elapsed().map_or(true, |age| age < Duration::from_secs(3600)))
}

fn cleanup_old_runtimes(root: &Path, keep_name: &str) {
    if let Ok(entries) = fs::read_dir(root) {
        for entry in entries.flatten() {
            let path = entry.path();
            if entry.file_name() != keep_name && !is_being_extracted(&entry) && !is_running(&path) {
                let _ = fs::remove_dir_all(path);
            }
        }
    }
}

fn extract_bundle(raw_bundle: &[u8], target_dir: &Path) -> Result<(), String> {
    let mut pos = 0usize;
    let file_count = read_u32_le(raw_bundle, &mut pos)?;
    fs::create_dir_all(target_dir)
        .map_err(|e| format!("Could not create runtime directory: {e}"))?;

    for _ in 0..file_count {
        let path_len = read_u32_le(raw_bundle, &mut pos)? as usize;
        if pos + path_len > raw_bundle.len() {
            return Err("Corrupt file path in embedded bundle".to_string());
        }
        let rel_str = std::str::from_utf8(&raw_bundle[pos..pos + path_len])
            .map_err(|_| "Invalid UTF-8 path in embedded bundle".to_string())?;
        pos += path_len;

        let rel_path = Path::new(rel_str);
        if !is_safe_rel_path(rel_path) {
            return Err(format!("Refused unsafe path in bundle: {rel_str}"));
        }

        let data_len = read_u64_le(raw_bundle, &mut pos)? as usize;
        if pos + data_len > raw_bundle.len() {
            return Err("Corrupt file payload in embedded bundle".to_string());
        }
        let data = &raw_bundle[pos..pos + data_len];
        pos += data_len;

        let dest = target_dir.join(rel_path);
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Could not create parent folder: {e}"))?;
        }
        let mut f = File::create(&dest)
            .map_err(|e| format!("Could not write {}: {e}", dest.display()))?;
        f.write_all(data)
            .map_err(|e| format!("Could not flush {}: {e}", dest.display()))?;
    }

    Ok(())
}

fn run() -> Result<(), String> {
    let exe_path = env::current_exe().map_err(|e| format!("Could not locate executable: {e}"))?;
    let mut exe_file = File::open(&exe_path).map_err(|e| format!("Could not open executable: {e}"))?;
    let total_len = exe_file
        .metadata()
        .map_err(|e| format!("Could not inspect executable: {e}"))?
        .len();

    if total_len < 24 {
        return Err("Embedded CommaHash payload is missing.".to_string());
    }

    exe_file
        .seek(SeekFrom::End(-24))
        .map_err(|e| format!("Could not seek footer: {e}"))?;
    let mut footer = [0u8; 24];
    exe_file
        .read_exact(&mut footer)
        .map_err(|e| format!("Could not read footer: {e}"))?;

    if &footer[16..24] != FOOTER_MAGIC {
        return Err("This executable does not contain an embedded CommaHash bundle.".to_string());
    }

    let payload_offset = u64::from_le_bytes(footer[0..8].try_into().unwrap());
    let payload_len = u64::from_le_bytes(footer[8..16].try_into().unwrap());
    if payload_offset + payload_len + 24 != total_len {
        return Err("Embedded CommaHash bundle length mismatch.".to_string());
    }

    // Header inside payload:
    // [0..5]   "CHPK\x01"
    // [5]      compression mode (0 = raw, 2 = MSZIP)
    // [6..22]  16-byte SHA-256 fingerprint
    // [22..30] u64 uncompressed bundle length
    // [30..]   body bytes
    if payload_len < 30 {
        return Err("Embedded CommaHash header is truncated.".to_string());
    }

    exe_file
        .seek(SeekFrom::Start(payload_offset))
        .map_err(|e| format!("Could not seek payload: {e}"))?;
    let mut header = [0u8; 30];
    exe_file
        .read_exact(&mut header)
        .map_err(|e| format!("Could not read payload header: {e}"))?;

    if &header[0..5] != PAYLOAD_MAGIC {
        return Err("Invalid CommaHash payload magic.".to_string());
    }
    let compression = header[5];
    let fingerprint = hex_encode(&header[6..22]);
    let raw_len = u64::from_le_bytes(header[22..30].try_into().unwrap()) as usize;

    let root = runtime_root_dir();
    let app_dir = root.join(&fingerprint);
    let inner_exe = app_dir.join("CommaHash.exe");

    if !is_ready(&app_dir) {
        fs::create_dir_all(&root).map_err(|e| format!("Could not create cache root: {e}"))?;
        let body_len = (payload_len - 30) as usize;
        let mut body = vec![0u8; body_len];
        exe_file
            .read_exact(&mut body)
            .map_err(|e| format!("Could not read embedded payload: {e}"))?;

        let raw_bundle = match compression {
            COMPRESS_RAW => body,
            COMPRESS_MSZIP => decompress_mszip(&body, raw_len)?,
            other => return Err(format!("Unsupported compression mode: {other}")),
        };

        let tmp_dir = root.join(format!("{fingerprint}.tmp.{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp_dir);
        if let Err(err) = extract_bundle(&raw_bundle, &tmp_dir) {
            let _ = fs::remove_dir_all(&tmp_dir);
            return Err(err);
        }

        install_runtime(&tmp_dir, &app_dir)?;
        cleanup_old_runtimes(&root, &fingerprint);
    }

    let mut cmd = Command::new(&inner_exe);
    cmd.args(env::args_os().skip(1));
    cmd.env("COMMAHASH_PORTABLE_EXE", &exe_path);
    if let Ok(cwd) = env::current_dir() {
        cmd.current_dir(cwd);
    }

    cmd.spawn()
        .map_err(|e| format!("Failed to launch CommaHash ({}): {e}", inner_exe.display()))?;
    Ok(())
}

fn main() {
    if let Err(err) = run() {
        show_error_dialog(&err);
        std::process::exit(1);
    }
}
