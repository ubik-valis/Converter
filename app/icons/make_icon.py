#!/usr/bin/env python3
"""Draws the app icon (an open book on a rounded square) and writes the
sizes the installers need. Original artwork for this project; needs only the
Python standard library plus macOS `sips` and `iconutil` for the .icns file.

    python3 app/icons/make_icon.py
"""
import os, struct, subprocess, zlib

HERE = os.path.dirname(os.path.abspath(__file__))
N = 1024
BG = (24, 104, 110)
PAGE = (250, 248, 242)
LINE = (24, 104, 110)


def rounded(x, y, x0, y0, x1, y1, r):
    if not (x0 <= x <= x1 and y0 <= y <= y1):
        return False
    cx = min(max(x, x0 + r), x1 - r)
    cy = min(max(y, y0 + r), y1 - r)
    return (x - cx) ** 2 + (y - cy) ** 2 <= r * r


def colour(x, y):
    """Colour at a point in the unit square, or None for transparent."""
    if not rounded(x, y, 0.06, 0.06, 0.94, 0.94, 0.2):
        return None
    # Two pages that dip towards the spine.
    for side in (-1, 1):
        dx = (x - 0.5) * side
        if 0.012 <= dx <= 0.3:
            top = 0.3 + 0.045 * (1 - dx / 0.3) ** 2
            bottom = 0.7 + 0.045 * (1 - dx / 0.3) ** 2
            if top <= y <= bottom:
                # Lines of text.
                for k in range(4):
                    ly = top + 0.085 + k * 0.07
                    if abs(y - ly) <= 0.011 and 0.05 <= dx <= (0.25 if k < 3 else 0.17):
                        return LINE
                return PAGE
    return BG


def render(n, ss=3):
    rows = []
    for py in range(n):
        row = bytearray([0])
        for px in range(n):
            r = g = b = a = 0
            for sy in range(ss):
                for sx in range(ss):
                    c = colour((px + (sx + 0.5) / ss) / n, (py + (sy + 0.5) / ss) / n)
                    if c:
                        r += c[0]; g += c[1]; b += c[2]; a += 1
            if a:
                row += bytes((r // a, g // a, b // a, 255 * a // (ss * ss)))
            else:
                row += b"\0\0\0\0"
        rows.append(bytes(row))
    return b"".join(rows)


def png(path, n, raw):
    def chunk(kind, data):
        body = kind + data
        return struct.pack(">I", len(data)) + body + struct.pack(">I", zlib.crc32(body))
    with open(path, "wb") as f:
        f.write(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", n, n, 8, 6, 0, 0, 0))
                + chunk(b"IDAT", zlib.compress(raw, 9)) + chunk(b"IEND", b""))


def main():
    master = os.path.join(HERE, "icon.png")
    png(master, N, render(N))
    def resized(name, size):
        out = os.path.join(HERE, name)
        subprocess.run(["sips", "-z", str(size), str(size), master, "--out", out], check=True, capture_output=True)
        return out
    resized("32x32.png", 32)
    resized("128x128.png", 128)
    resized("128x128@2x.png", 256)
    # Windows: an .ico file holding one PNG.
    data = open(resized("256.png", 256), "rb").read()
    with open(os.path.join(HERE, "icon.ico"), "wb") as f:
        f.write(struct.pack("<HHH", 0, 1, 1) + struct.pack("<BBBBHHII", 0, 0, 0, 0, 1, 32, len(data), 22) + data)
    os.remove(os.path.join(HERE, "256.png"))
    # macOS
    iconset = os.path.join(HERE, "icon.iconset")
    os.makedirs(iconset, exist_ok=True)
    for size in (16, 32, 128, 256, 512):
        for scale in (1, 2):
            name = f"icon_{size}x{size}{'@2x' if scale == 2 else ''}.png"
            subprocess.run(["sips", "-z", str(size * scale), str(size * scale), master, "--out", os.path.join(iconset, name)], check=True, capture_output=True)
    subprocess.run(["iconutil", "-c", "icns", iconset, "-o", os.path.join(HERE, "icon.icns")], check=True)
    for f in os.listdir(iconset):
        os.remove(os.path.join(iconset, f))
    os.rmdir(iconset)


if __name__ == "__main__":
    main()
