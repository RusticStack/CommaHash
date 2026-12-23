#!/usr/bin/env python3
"""
Builds a single-file portable Windows executable for CommaHash by:
  1. Packing the NSH-packaged directory (<app_dir>/CommaHash.exe + nsh/*)
     with Windows Cabinet.dll MSZIP compression (zero external pip deps).
  2. Embedding the CommaHash .ico and Win32 VERSIONINFO via Windows SDK rc.exe.
  3. Compiling tools/win-single-exe/launcher.rs with rustc (-O, windows subsystem).
  4. Appending the compressed payload and 24-byte CHPKEND1 footer to the PE binary.
"""

import argparse
import ctypes
import glob
import hashlib
import os
import shutil
import struct
import subprocess
import sys
import tempfile

FOOTER_MAGIC = b"CHPKEND1"
PAYLOAD_MAGIC = b"CHPK\x01"
COMPRESS_RAW = 0
COMPRESS_MSZIP = 2


def compress_mszip(data: bytes) -> bytes:
    cab = ctypes.WinDLL("cabinet")
    handle = ctypes.c_void_p()
    if cab.CreateCompressor(COMPRESS_MSZIP, None, ctypes.byref(handle)) == 0:
        raise RuntimeError("Cabinet.dll CreateCompressor failed")
    try:
        out_len = ctypes.c_size_t(0)
        cab.Compress(handle, data, len(data), None, 0, ctypes.byref(out_len))
        if out_len.value == 0:
            raise RuntimeError("Cabinet.dll Compress size query returned 0")
        buf = ctypes.create_string_buffer(out_len.value)
        if cab.Compress(handle, data, len(data), buf, out_len.value, ctypes.byref(out_len)) == 0:
            raise RuntimeError("Cabinet.dll Compress failed")
        return buf.raw[: out_len.value]
    finally:
        cab.CloseCompressor(handle)


def find_rc_exe() -> str | None:
    on_path = shutil.which("rc.exe") or shutil.which("rc")
    if on_path:
        return on_path
    kits = sorted(
        glob.glob(r"C:\Program Files (x86)\Windows Kits\10\bin\*\x64\rc.exe"),
        reverse=True,
    )
    if kits:
        return kits[0]
    kits_arm = sorted(
        glob.glob(r"C:\Program Files (x86)\Windows Kits\10\bin\*\arm64\rc.exe"),
        reverse=True,
    )
    return kits_arm[0] if kits_arm else None


def pack_directory(app_dir: str) -> tuple[bytes, bytes]:
    entries: list[tuple[str, bytes]] = []
    for root, dirs, files in os.walk(app_dir):
        dirs.sort()
        files.sort()
        for fname in files:
            full = os.path.join(root, fname)
            rel = os.path.relpath(full, app_dir).replace("\\", "/")
            with open(full, "rb") as f:
                entries.append((rel, f.read()))

    if not any(rel.lower() == "commahash.exe" for rel, _ in entries):
        raise RuntimeError(f"CommaHash.exe not found inside {app_dir}")

    chunks = [struct.pack("<I", len(entries))]
    for rel, content in entries:
        rel_bytes = rel.encode("utf-8")
        chunks.append(struct.pack("<I", len(rel_bytes)))
        chunks.append(rel_bytes)
        chunks.append(struct.pack("<Q", len(content)))
        chunks.append(content)

    raw = b"".join(chunks)
    digest = hashlib.sha256(raw).digest()[:16]
    return raw, digest


def parse_version_tuple(version_str: str) -> tuple[int, int, int, int]:
    cleaned = version_str.lstrip("v").split("-", 1)[0]
    parts = [int(p) for p in cleaned.split(".") if p.isdigit()]
    while len(parts) < 4:
        parts.append(0)
    return (parts[0], parts[1], parts[2], parts[3])


def build_resource_obj(
    icon_path: str | None,
    version_str: str,
    tmp_dir: str,
    markdown_icon_path: str | None = None,
    csv_icon_path: str | None = None,
) -> str | None:
    rc_exe = find_rc_exe()
    if not rc_exe:
        print("warn: rc.exe not found; skipping embedded icon/VERSIONINFO resource")
        return None

    v0, v1, v2, v3 = parse_version_tuple(version_str)
    lines = []
    if icon_path and os.path.isfile(icon_path):
        ico_copy = os.path.join(tmp_dir, "app.ico")
        shutil.copyfile(icon_path, ico_copy)
        lines.append('1 ICON "app.ico"')
    if markdown_icon_path and os.path.isfile(markdown_icon_path):
        md_copy = os.path.join(tmp_dir, "icon-markdown.ico")
        shutil.copyfile(markdown_icon_path, md_copy)
        lines.append('2 ICON "icon-markdown.ico"')
    if csv_icon_path and os.path.isfile(csv_icon_path):
        csv_copy = os.path.join(tmp_dir, "icon-csv.ico")
        shutil.copyfile(csv_icon_path, csv_copy)
        lines.append('3 ICON "icon-csv.ico"')

    lines.extend(
        [
            "1 VERSIONINFO",
            f"FILEVERSION {v0},{v1},{v2},{v3}",
            f"PRODUCTVERSION {v0},{v1},{v2},{v3}",
            "FILEOS 0x40004",
            "FILETYPE 0x1",
            "BEGIN",
            '  BLOCK "StringFileInfo"',
            "  BEGIN",
            '    BLOCK "040904B0"',
            "    BEGIN",
            '      VALUE "CompanyName", "RusticStack"',
            '      VALUE "FileDescription", "CommaHash - Markdown, Obsidian & CSV Studio"',
            f'      VALUE "FileVersion", "{v0}.{v1}.{v2}.{v3}"',
            '      VALUE "InternalName", "CommaHash"',
            '      VALUE "OriginalFilename", "CommaHash.exe"',
            '      VALUE "ProductName", "CommaHash"',
            f'      VALUE "ProductVersion", "{version_str}"',
            "    END",
            "  END",
            '  BLOCK "VarFileInfo"',
            "  BEGIN",
            '    VALUE "Translation", 0x0409, 1200',
            "  END",
            "END",
        ]
    )

    rc_file = os.path.join(tmp_dir, "app.rc")
    res_file = os.path.join(tmp_dir, "app.res")
    with open(rc_file, "w", encoding="utf-8") as f:
        f.write("\n".join(lines) + "\n")

    subprocess.run([rc_exe, "/nologo", "/fo", res_file, rc_file], cwd=tmp_dir, check=True)
    return res_file


def main() -> int:
    parser = argparse.ArgumentParser(description="Build single-file Windows portable CommaHash.exe")
    parser.add_argument("--app-dir", required=True, help="Path to NSH packaged CommaHash directory")
    parser.add_argument("--out", required=True, help="Destination path for standalone .exe")
    parser.add_argument("--icon", default=None, help="Optional path to .ico file")
    parser.add_argument("--markdown-icon", default=None, help="Optional path to Markdown .ico file")
    parser.add_argument("--csv-icon", default=None, help="Optional path to CSV .ico file")
    parser.add_argument("--version", default="1.0.0", help="App version string")
    parser.add_argument("--no-compress", action="store_true", help="Store payload uncompressed")
    args = parser.parse_args()

    app_dir = os.path.abspath(args.app_dir)
    out_path = os.path.abspath(args.out)
    script_dir = os.path.dirname(os.path.abspath(__file__))
    repo_root = os.path.abspath(os.path.join(script_dir, "..", ".."))
    icon_path = args.icon or os.path.join(app_dir, "nsh", "icon.ico")
    markdown_icon_path = args.markdown_icon or os.path.join(repo_root, "assets", "icon-markdown.ico")
    csv_icon_path = args.csv_icon or os.path.join(repo_root, "assets", "icon-csv.ico")
    launcher_rs = os.path.join(script_dir, "launcher.rs")

    if not os.path.isdir(app_dir):
        print(f"error: app directory not found: {app_dir}", file=sys.stderr)
        return 1

    raw_bundle, fingerprint = pack_directory(app_dir)
    if args.no_compress:
        comp_mode = COMPRESS_RAW
        body = raw_bundle
    else:
        comp_mode = COMPRESS_MSZIP
        body = compress_mszip(raw_bundle)

    ratio = (len(body) / max(1, len(raw_bundle))) * 100.0
    print(
        f"Packed {app_dir}: raw={len(raw_bundle) / (1024*1024):.2f} MiB -> "
        f"compressed={len(body) / (1024*1024):.2f} MiB ({ratio:.1f}%), hash={fingerprint.hex()}"
    )

    payload = (
        PAYLOAD_MAGIC
        + struct.pack("<B", comp_mode)
        + fingerprint
        + struct.pack("<Q", len(raw_bundle))
        + body
    )

    with tempfile.TemporaryDirectory(prefix="commahash-win-exe-") as tmp_dir:
        res_file = build_resource_obj(
            icon_path,
            args.version,
            tmp_dir,
            markdown_icon_path=markdown_icon_path,
            csv_icon_path=csv_icon_path,
        )
        stub_exe = os.path.join(tmp_dir, "stub.exe")

        cmd = [
            "rustc",
            "--edition",
            "2021",
            "-C",
            "opt-level=3",
            "-C",
            "lto=fat",
            "-C",
            "codegen-units=1",
            "-C",
            "strip=symbols",
            launcher_rs,
            "-o",
            stub_exe,
        ]
        if res_file:
            cmd.extend(["-C", f"link-arg={res_file}"])

        subprocess.run(cmd, check=True)

        with open(stub_exe, "rb") as f:
            stub_bytes = f.read()

        payload_offset = len(stub_bytes)
        footer = struct.pack("<QQ", payload_offset, len(payload)) + FOOTER_MAGIC

        os.makedirs(os.path.dirname(out_path), exist_ok=True)
        with open(out_path, "wb") as f:
            f.write(stub_bytes)
            f.write(payload)
            f.write(footer)

    size_mb = os.path.getsize(out_path) / (1024 * 1024)
    print(f"Wrote single-file executable: {out_path} ({size_mb:.2f} MiB)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
