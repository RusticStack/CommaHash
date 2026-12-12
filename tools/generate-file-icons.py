#!/usr/bin/env python3
"""
Generates CommaHash's custom Windows Explorer file-type icons:
  - assets/icon-markdown.png & assets/icon-markdown.ico (CommaHash Royal Blue, MD)
  - assets/icon-csv.png      & assets/icon-csv.ico      (Excel-style Emerald Green, CSV)

Uses 2x supersampled rendering with pixel-tuned simplified renders for 16px & 24px
so icons remain razor-sharp in Windows Explorer Details view (16x16) through
Extra Large Icons (256x256) on both Dark and Light Windows themes.
"""

from __future__ import annotations

import io
import os
import struct
from typing import Tuple

import numpy as np
from PIL import Image, ImageDraw, ImageFilter, ImageFont

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), ".."))
ASSETS = os.path.join(ROOT, "assets")
FONT_BOLD = r"C:\Windows\Fonts\segoeuib.ttf"

# Brand & format palettes
BLUE_TOP = (40, 118, 246)     # Matches CommaHash assets/icon.png top-left
BLUE_BOT = (19, 68, 184)      # Matches CommaHash assets/icon.png bottom-right
BLUE_SOFT = (219, 234, 254)   # Soft dog-ear tint
BLUE_LINE = (147, 197, 253)   # Subtle accent line

GREEN_TOP = (33, 163, 102)    # Iconic Excel vibrant emerald (#21A366)
GREEN_BOT = (16, 108, 56)     # Iconic Excel deep green (#106C38)
GREEN_SOFT = (214, 245, 227)  # Soft mint dog-ear tint
GREEN_HDR = (24, 138, 78)     # Table header accent
GREEN_CELL = (232, 248, 239)  # Subtle header/zebra cell tint


def make_linear_gradient(
    w: int,
    h: int,
    c0: Tuple[int, int, int],
    c1: Tuple[int, int, int],
    diagonal: bool = True,
) -> Image.Image:
    y = np.linspace(0.0, 1.0, h, dtype=np.float32)[:, None]
    if diagonal:
        x = np.linspace(0.0, 1.0, w, dtype=np.float32)[None, :]
        t = np.clip(0.55 * y + 0.45 * x, 0.0, 1.0)
    else:
        t = np.broadcast_to(y, (h, w))
    arr = np.empty((h, w, 4), dtype=np.uint8)
    for ch in range(3):
        arr[..., ch] = np.clip(c0[ch] * (1.0 - t) + c1[ch] * t, 0, 255).astype(np.uint8)
    arr[..., 3] = 255
    return Image.fromarray(arr, mode="RGBA")


def rounded_doc_mask(size: int, x0: int, y0: int, x1: int, y1: int, r: int, fold: int) -> Image.Image:
    """Alpha mask for a rounded document with a top-right dog-ear cut."""
    mask = Image.new("L", (size, size), 0)
    d = ImageDraw.Draw(mask)
    d.rounded_rectangle([x0, y0, x1, y1], radius=r, fill=255)
    # Cut off the top-right triangle for the folded corner
    d.polygon([(x1 - fold, y0 - 2), (x1 + 2, y0 - 2), (x1 + 2, y0 + fold)], fill=0)
    return mask


def paste_gradient_masked(
    canvas: Image.Image,
    mask: Image.Image,
    c0: Tuple[int, int, int],
    c1: Tuple[int, int, int],
    diagonal: bool = True,
) -> None:
    grad = make_linear_gradient(canvas.width, canvas.height, c0, c1, diagonal=diagonal)
    canvas.paste(grad, (0, 0), mask)


def draw_slanted_hash(
    canvas: Image.Image,
    cx: float,
    cy: float,
    scale: float,
    c0: Tuple[int, int, int],
    c1: Tuple[int, int, int],
) -> None:
    """Draws CommaHash's signature rounded slanted `#` mark."""
    mask = Image.new("L", canvas.size, 0)
    d = ImageDraw.Draw(mask)
    sw = max(2, int(round(36 * scale)))
    slant = 22 * scale
    half_h = 112 * scale
    half_w = 114 * scale
    col_off = 48 * scale
    row_off = 44 * scale

    def thick_round_line(p0, p1):
        d.line([p0, p1], fill=255, width=sw)
        rad = sw / 2.0
        for px, py in (p0, p1):
            d.ellipse([px - rad, py - rad, px + rad, py + rad], fill=255)

    # Two slanted vertical bars
    for dx in (-col_off, col_off):
        thick_round_line((cx + dx + slant, cy - half_h), (cx + dx - slant, cy + half_h))
    # Two horizontal bars
    for dy in (-row_off, row_off):
        thick_round_line((cx - half_w, cy + dy), (cx + half_w, cy + dy))

    paste_gradient_masked(canvas, mask, c0, c1, diagonal=True)


def draw_csv_grid(
    canvas: Image.Image,
    x0: int,
    y0: int,
    x1: int,
    y1: int,
    c0: Tuple[int, int, int],
    c1: Tuple[int, int, int],
    compact: bool = False,
) -> None:
    """Draws a crisp rounded tabular spreadsheet grid in Excel green."""
    s = canvas.width
    r = max(4, int(round((x1 - x0) * 0.085)))
    w = x1 - x0
    h = y1 - y0
    rows = 3 if compact else 4
    cols = 2 if compact else 3
    row_h = h / rows
    col_w = w / cols

    # Soft tinted interior fill
    inner = Image.new("RGBA", (s, s), (0, 0, 0, 0))
    idraw = ImageDraw.Draw(inner)
    idraw.rounded_rectangle([x0, y0, x1, y1], radius=r, fill=(246, 253, 249, 255))

    # Zebra row shading
    if not compact:
        ry2_top = int(round(y0 + 2 * row_h))
        ry2_bot = int(round(y0 + 3 * row_h))
        idraw.rectangle([x0, ry2_top, x1, ry2_bot], fill=(230, 247, 237, 255))

    # Green solid header row clipped to rounded table shape
    hdr_mask = Image.new("L", (s, s), 0)
    hd = ImageDraw.Draw(hdr_mask)
    hd.rounded_rectangle([x0, y0, x1, y1], radius=r, fill=255)
    clip_hdr = Image.new("L", (s, s), 0)
    chd = ImageDraw.Draw(clip_hdr)
    chd.rectangle([x0, y0, x1, int(round(y0 + row_h))], fill=255)
    hdr_combined = Image.fromarray(np.minimum(np.array(hdr_mask), np.array(clip_hdr)), mode="L")

    # Clip inner to rounded table outline
    table_alpha = Image.new("L", (s, s), 0)
    ImageDraw.Draw(table_alpha).rounded_rectangle([x0, y0, x1, y1], radius=r, fill=255)
    canvas.paste(inner, (0, 0), table_alpha)
    paste_gradient_masked(canvas, hdr_combined, c0, c1, diagonal=True)

    # Crisp interior grid lines + outer border
    stroke = max(2, int(round(s * (0.022 if compact else 0.013))))
    border_w = max(2, int(round(s * (0.028 if compact else 0.017))))
    grid_layer = Image.new("RGBA", (s, s), (0, 0, 0, 0))
    gd = ImageDraw.Draw(grid_layer)

    # Subtle white vertical dividers in header row
    for c in range(1, cols):
        gx = int(round(x0 + c * col_w))
        gd.line([(gx, y0 + border_w), (gx, int(round(y0 + row_h)))], fill=(255, 255, 255, 115), width=stroke)
        gd.line([(gx, int(round(y0 + row_h))), (gx, y1 - border_w)], fill=(26, 138, 80, 135), width=stroke)

    for r_idx in range(1, rows):
        gy = int(round(y0 + r_idx * row_h))
        col_fill = (16, 114, 62, 220) if r_idx == 1 else (26, 138, 80, 135)
        gd.line([(x0 + border_w, gy), (x1 - border_w, gy)], fill=col_fill, width=stroke)

    # Subtle value bars inside body cells for extra tabular crispness (large sizes only)
    if not compact:
        bar_h = max(3, int(round(row_h * 0.24)))
        bar_r = bar_h // 2
        pad_x = int(round(col_w * 0.16))
        widths = [
            [0.58, 0.45, 0.62],
            [0.68, 0.52, 0.48],
            [0.50, 0.64, 0.56],
        ]
        for r_idx in range(1, rows):
            cy = int(round(y0 + (r_idx + 0.5) * row_h))
            for c in range(cols):
                bx0 = int(round(x0 + c * col_w)) + pad_x
                avail = int(round(col_w)) - 2 * pad_x
                bw = int(round(avail * widths[r_idx - 1][c]))
                # Right-align last numeric column like CommaHash's CSV table!
                if c == cols - 1:
                    bx0 = int(round(x0 + (c + 1) * col_w)) - pad_x - bw
                bar_col = (20, 128, 72, 165) if c == cols - 1 else (100, 132, 114, 140)
                gd.rounded_rectangle([bx0, cy - bar_h // 2, bx0 + bw, cy + bar_h // 2], radius=bar_r, fill=bar_col)

    gd.rounded_rectangle([x0, y0, x1, y1], radius=r, outline=(18, 122, 66, 235), width=border_w)
    canvas.alpha_composite(grid_layer)


def render_file_icon(kind: str, out_size: int) -> Image.Image:
    """Renders either `'markdown'` or `'csv'` at exact `out_size x out_size` RGBA."""
    compact = out_size <= 24
    ss = 4 if out_size <= 64 else 2
    s = out_size * ss

    canvas = Image.new("RGBA", (s, s), (0, 0, 0, 0))

    if kind == "markdown":
        c_top, c_bot, c_soft = BLUE_TOP, BLUE_BOT, BLUE_SOFT
        border_col = (164, 186, 218, 255)
        fold_edge = (146, 178, 224, 255)
        badge_text = "MD"
    else:
        c_top, c_bot, c_soft = GREEN_TOP, GREEN_BOT, GREEN_SOFT
        border_col = (158, 206, 179, 255)
        fold_edge = (132, 194, 158, 255)
        badge_text = "CSV"

    # Document sheet geometry
    doc_x0 = int(round(s * (0.17 if not compact else 0.14)))
    doc_y0 = int(round(s * (0.055 if not compact else 0.05)))
    doc_x1 = int(round(s * (0.875 if not compact else 0.89)))
    doc_y1 = int(round(s * (0.945 if not compact else 0.95)))
    doc_r = max(3, int(round(s * (0.068 if not compact else 0.08))))
    fold = int(round(s * (0.195 if not compact else 0.22)))

    # 1. Soft ambient drop shadow behind the document sheet
    if not compact:
        shadow_mask = rounded_doc_mask(s, doc_x0, doc_y0 + int(s * 0.018), doc_x1, doc_y1 + int(s * 0.018), doc_r, fold)
        shadow_img = Image.new("RGBA", (s, s), (10, 18, 32, 0))
        shadow_alpha = shadow_mask.point(lambda a: int(a * 0.24))
        shadow_img.putalpha(shadow_alpha)
        shadow_img = shadow_img.filter(ImageFilter.GaussianBlur(radius=max(1.0, s * 0.022)))
        canvas.alpha_composite(shadow_img)

    # 2. Paper sheet body (subtle bright gradient for dark + light Explorer contrast)
    doc_mask = rounded_doc_mask(s, doc_x0, doc_y0, doc_x1, doc_y1, doc_r, fold)
    paste_gradient_masked(canvas, doc_mask, (255, 255, 255), (239, 244, 250), diagonal=False)

    # Subtle outer outline of paper sheet
    outline_layer = Image.new("RGBA", (s, s), (0, 0, 0, 0))
    od = ImageDraw.Draw(outline_layer)
    ow = max(2, int(round(s * (0.014 if not compact else 0.04))))
    od.rounded_rectangle([doc_x0, doc_y0, doc_x1, doc_y1], radius=doc_r, outline=border_col, width=ow)
    # Mask away the cut corner
    outline_alpha = np.minimum(np.array(outline_layer.getchannel("A")), np.array(doc_mask))
    outline_layer.putalpha(Image.fromarray(outline_alpha, mode="L"))
    canvas.alpha_composite(outline_layer)

    # 3. Folded dog-ear corner (top-right)
    fx0 = doc_x1 - fold
    fy0 = doc_y0
    fx1 = doc_x1
    fy1 = doc_y0 + fold

    # Subtle shadow cast by dog-ear onto paper
    if not compact:
        fsh = Image.new("RGBA", (s, s), (0, 0, 0, 0))
        fsh_d = ImageDraw.Draw(fsh)
        fsh_d.polygon(
            [(fx0, fy0 + int(s * 0.015)), (fx0, fy1 + int(s * 0.022)), (fx1, fy1 + int(s * 0.022))],
            fill=(15, 25, 45, 42),
        )
        fsh = fsh.filter(ImageFilter.GaussianBlur(radius=max(1.0, s * 0.012)))
        fsh_alpha = np.minimum(np.array(fsh.getchannel("A")), np.array(doc_mask))
        fsh.putalpha(Image.fromarray(fsh_alpha, mode="L"))
        canvas.alpha_composite(fsh)

    flap = Image.new("RGBA", (s, s), (0, 0, 0, 0))
    fd = ImageDraw.Draw(flap)
    fold_r = max(2, int(round(doc_r * 0.48)))
    # Draw triangle flap with rounded bottom-left inner corner
    fd.polygon([(fx0, fy0), (fx1, fy1), (fx0 + fold_r, fy1), (fx0, fy1 - fold_r)], fill=c_soft + (255,))
    fd.pieslice([fx0, fy1 - 2 * fold_r, fx0 + 2 * fold_r, fy1], 90, 180, fill=c_soft + (255,))
    # Crisp crease highlight (continuous rounded inner corner)
    fd.line([(fx0, fy0), (fx1, fy1)], fill=fold_edge, width=max(1, ow))
    fd.line([(fx0, fy0), (fx0, fy1 - fold_r)], fill=fold_edge, width=max(1, ow))
    fd.arc([fx0, fy1 - 2 * fold_r, fx0 + 2 * fold_r, fy1], 90, 180, fill=fold_edge, width=max(1, ow))
    fd.line([(fx0 + fold_r, fy1), (fx1, fy1)], fill=fold_edge, width=max(1, ow))
    canvas.alpha_composite(flap)

    # 4. Format-specific central artwork (above the lower ribbon)
    if kind == "markdown":
        if compact:
            # Bold unmistakable royal-blue `#` centered above the ribbon
            draw_slanted_hash(canvas, s * 0.51, s * 0.37, scale=s / 780.0, c0=c_top, c1=c_bot)
        else:
            # Signature slanted CommaHash `#` + refined minimal Markdown prose lines
            draw_slanted_hash(canvas, s * 0.44, s * 0.365, scale=s / 940.0, c0=c_top, c1=c_bot)
            # Subtle document lines to the right and bottom of `#`
            ldraw = ImageDraw.Draw(canvas)
            line_h = max(3, int(round(s * 0.026)))
            lr = line_h // 2
            lx0 = int(round(s * 0.62))
            lx1 = int(round(s * 0.80))
            ldraw.rounded_rectangle([lx0, int(s * 0.31), lx1, int(s * 0.31) + line_h], radius=lr, fill=(148, 163, 184, 185))
            ldraw.rounded_rectangle([lx0, int(s * 0.375), int(s * 0.77), int(s * 0.375) + line_h], radius=lr, fill=(176, 190, 208, 175))
            ldraw.rounded_rectangle([lx0, int(s * 0.44), int(s * 0.74), int(s * 0.44) + line_h], radius=lr, fill=(192, 204, 220, 165))
            # Wide subtle body rule below `#`
            ldraw.rounded_rectangle([int(s * 0.265), int(s * 0.535), int(s * 0.79), int(s * 0.535) + line_h], radius=lr, fill=(182, 198, 220, 170))
    else:
        if compact:
            draw_csv_grid(
                canvas,
                int(round(s * 0.24)),
                int(round(s * 0.20)),
                int(round(s * 0.79)),
                int(round(s * 0.57)),
                c_top,
                c_bot,
                compact=True,
            )
        else:
            draw_csv_grid(
                canvas,
                int(round(s * 0.245)),
                int(round(s * 0.27)),
                int(round(s * 0.80)),
                int(round(s * 0.58)),
                c_top,
                c_bot,
                compact=False,
            )

    # 5. Bold lower format ribbon pill (`MD` in Royal Blue / `CSV` in Excel Green)
    pill_x0 = int(round(s * (0.085 if not compact else 0.06)))
    pill_y0 = int(round(s * (0.625 if not compact else 0.61)))
    pill_x1 = int(round(s * (0.815 if not compact else 0.94)))
    pill_y1 = int(round(s * (0.865 if not compact else 0.90)))
    pill_r = max(3, int(round(s * (0.056 if not compact else 0.075))))

    # Soft shadow under the overhanging ribbon
    if not compact:
        psh = Image.new("RGBA", (s, s), (0, 0, 0, 0))
        ImageDraw.Draw(psh).rounded_rectangle(
            [pill_x0, pill_y0 + int(s * 0.016), pill_x1, pill_y1 + int(s * 0.016)],
            radius=pill_r,
            fill=(10, 22, 40, 68),
        )
        psh = psh.filter(ImageFilter.GaussianBlur(radius=max(1.0, s * 0.018)))
        canvas.alpha_composite(psh)

    pill_mask = Image.new("L", (s, s), 0)
    ImageDraw.Draw(pill_mask).rounded_rectangle([pill_x0, pill_y0, pill_x1, pill_y1], radius=pill_r, fill=255)
    paste_gradient_masked(canvas, pill_mask, c_top, c_bot, diagonal=True)

    # Crisp subtle top specular edge inside the ribbon
    if not compact:
        spec = Image.new("RGBA", (s, s), (0, 0, 0, 0))
        ImageDraw.Draw(spec).rounded_rectangle(
            [pill_x0 + ow, pill_y0 + ow, pill_x1 - ow, pill_y1 - ow],
            radius=max(2, pill_r - ow),
            outline=(255, 255, 255, 42),
            width=max(1, ow),
        )
        canvas.alpha_composite(spec)

    # Ribbon label (`MD` or `CSV`) — skip text at 16px where solid color bar + big symbol reads cleanest
    if out_size >= 24:
        font_size = int(round((pill_y1 - pill_y0) * (0.76 if kind == "markdown" else 0.72)))
        font = ImageFont.truetype(FONT_BOLD, font_size)
        tdraw = ImageDraw.Draw(canvas)
        bbox = tdraw.textbbox((0, 0), badge_text, font=font)
        tw = bbox[2] - bbox[0]
        th = bbox[3] - bbox[1]
        tx = (pill_x0 + pill_x1 - tw) / 2.0 - bbox[0]
        ty = (pill_y0 + pill_y1 - th) / 2.0 - bbox[1] - (pill_y1 - pill_y0) * 0.02
        tdraw.text((tx, ty), badge_text, font=font, fill=(255, 255, 255, 255))

    return canvas.resize((out_size, out_size), Image.Resampling.LANCZOS)


def write_ico(path: str, images: list[Image.Image]) -> None:
    """Writes a standard Windows Vista+ multi-resolution ICO with PNG payloads."""
    png_blobs: list[Tuple[int, int, bytes]] = []
    for img in images:
        buf = io.BytesIO()
        img.save(buf, format="PNG", optimize=True)
        png_blobs.append((img.width, img.height, buf.getvalue()))

    count = len(png_blobs)
    header = struct.pack("<HHH", 0, 1, count)
    offset = 6 + 16 * count
    entries = []
    for w, h, blob in png_blobs:
        bw = 0 if w >= 256 else w
        bh = 0 if h >= 256 else h
        entries.append(struct.pack("<BBBBHHII", bw, bh, 0, 0, 1, 32, len(blob), offset))
        offset += len(blob)

    with open(path, "wb") as f:
        f.write(header)
        for e in entries:
            f.write(e)
        for _, _, blob in png_blobs:
            f.write(blob)


def main() -> int:
    os.makedirs(ASSETS, exist_ok=True)
    ico_sizes = [16, 24, 32, 48, 64, 128, 256]

    for kind in ("markdown", "csv"):
        master = render_file_icon(kind, 512)
        png_path = os.path.join(ASSETS, f"icon-{kind}.png")
        master.save(png_path, format="PNG", optimize=True)

        frames = [render_file_icon(kind, sz) for sz in ico_sizes]
        ico_path = os.path.join(ASSETS, f"icon-{kind}.ico")
        write_ico(ico_path, frames)
        print(
            f"Generated {os.path.basename(png_path)} ({os.path.getsize(png_path)} B) "
            f"& {os.path.basename(ico_path)} ({os.path.getsize(ico_path)} B, {len(frames)} sizes)"
        )

    return 0


if __name__ == "__main__":
    raise SystemExit(main())
