#!/usr/bin/env python3
"""Generate deterministic Notepad-- RS application icons for Linux (.png),
Windows (.ico), and macOS (.iconset -> iconutil .icns) with zero binary blobs in git.
Requires Python 3 standard library only for PNG/ICO generation (no external deps needed)."""

import argparse
import os
import struct
import zlib


def render_rgba(size: int) -> bytes:
    """Render stylized blue-indigo rounded icon with white 'N' and cyan '--'."""
    buf = bytearray(size * size * 4)
    scale = size / 64.0
    for y in range(size):
        ny = y / scale
        for x in range(size):
            nx = x / scale
            idx = (y * size + x) * 4
            dx = abs(nx - 31.5)
            dy = abs(ny - 31.5)
            corner_dist = ((max(dx - 20.0, 0.0) ** 2) + (max(dy - 20.0, 0.0) ** 2)) ** 0.5
            if dx > 28.0 or dy > 28.0 or corner_dist > 8.0:
                continue

            t = ny / 64.0
            r = int(30 + t * 25)
            g = int(95 - t * 20)
            b = int(225 - t * 40)

            in_left = 13.0 <= nx <= 19.0 and 16.0 <= ny <= 48.0
            in_right = 31.0 <= nx <= 37.0 and 16.0 <= ny <= 48.0
            diag = abs((nx - 16.0) * 32.0 - (ny - 16.0) * 18.0) <= 48.0 and 15.0 <= nx <= 35.0 and 16.0 <= ny <= 48.0
            in_m1 = 41.0 <= nx <= 51.0 and 26.0 <= ny <= 30.0
            in_m2 = 41.0 <= nx <= 51.0 and 36.0 <= ny <= 40.0

            if in_left or in_right or diag:
                r, g, b = 255, 255, 255
            elif in_m1 or in_m2:
                r, g, b = 125, 235, 255

            buf[idx] = r
            buf[idx + 1] = g
            buf[idx + 2] = b
            buf[idx + 3] = 255
    return bytes(buf)


def encode_png(size: int, rgba: bytes) -> bytes:
    def chunk(tag: bytes, data: bytes) -> bytes:
        crc = zlib.crc32(tag + data) & 0xFFFFFFFF
        return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", crc)

    raw = bytearray()
    stride = size * 4
    for y in range(size):
        raw.append(0)  # filter type 0 (None)
        raw.extend(rgba[y * stride : (y + 1) * stride])

    ihdr = struct.pack(">IIBBBBB", size, size, 8, 6, 0, 0, 0)
    return (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", ihdr)
        + chunk(b"IDAT", zlib.compress(bytes(raw), 9))
        + chunk(b"IEND", b"")
    )


def write_png(path: str, size: int) -> None:
    os.makedirs(os.path.dirname(os.path.abspath(path)), exist_ok=True)
    with open(path, "wb") as f:
        f.write(encode_png(size, render_rgba(size)))


def write_ico(path: str, sizes=(16, 32, 48, 64, 128, 256)) -> None:
    """Write a PNG-compressed multi-resolution Windows .ico file."""
    os.makedirs(os.path.dirname(os.path.abspath(path)), exist_ok=True)
    pngs = [(sz, encode_png(sz, render_rgba(sz))) for sz in sizes]
    header = struct.pack("<HHH", 0, 1, len(pngs))
    entries = bytearray()
    offset = 6 + 16 * len(pngs)
    for sz, data in pngs:
        dim = 0 if sz >= 256 else sz
        entries.extend(struct.pack("<BBBBHHII", dim, dim, 0, 0, 1, 32, len(data), offset))
        offset += len(data)
    with open(path, "wb") as f:
        f.write(header)
        f.write(entries)
        for _, data in pngs:
            f.write(data)


def write_iconset(dir_path: str) -> None:
    """Write macOS .iconset PNG files ready for `iconutil -c icns`."""
    os.makedirs(dir_path, exist_ok=True)
    specs = [
        ("icon_16x16.png", 16),
        ("icon_16x16@2x.png", 32),
        ("icon_32x32.png", 32),
        ("icon_32x32@2x.png", 64),
        ("icon_128x128.png", 128),
        ("icon_128x128@2x.png", 256),
        ("icon_256x256.png", 256),
        ("icon_256x256@2x.png", 512),
        ("icon_512x512.png", 512),
    ]
    for filename, sz in specs:
        write_png(os.path.join(dir_path, filename), sz)


def main() -> None:
    parser = argparse.ArgumentParser(description="Generate Notepad-- RS icons")
    parser.add_argument("--png", help="Output PNG path")
    parser.add_argument("--size", type=int, default=256, help="PNG size (default 256)")
    parser.add_argument("--ico", help="Output Windows .ico path")
    parser.add_argument("--iconset", help="Output macOS .iconset directory")
    args = parser.parse_args()

    if args.png:
        write_png(args.png, args.size)
    if args.ico:
        write_ico(args.ico)
    if args.iconset:
        write_iconset(args.iconset)


if __name__ == "__main__":
    main()
