#!/usr/bin/env python3
"""Generate the FFmpeg license and third-party notices bundled with BornCompress.

Reads the pinned source archives in build/lean/ and the Debian package copyright
files in build/lean/mingw-doc/ (copied from the pinned build image), then writes:

  installer/licenses/FFMPEG-COPYING.GPLv2.txt
  installer/licenses/THIRD-PARTY-NOTICES.txt

The embedded-notice appendix scans the compiled source files listed in
notice-sources.txt (FFmpeg, x264, dav1d, zlib), extracts every comment block with
a permissive-license clause verbatim from the archives, and prints identical
blocks once with all files that carry them.

Usage (from anywhere):

    python tools/lean-ffmpeg/make-notices.py
"""

from pathlib import Path
import re
import tarfile

ROOT = Path(__file__).resolve().parents[2]
BUILD = ROOT / "build" / "lean"
OUTDIR = ROOT / "installer" / "licenses"
OUTDIR.mkdir(parents=True, exist_ok=True)

ARCHIVES = {
    "ffmpeg": ("ffmpeg.tar.xz", "ffmpeg-9.1"),
    "x264": (
        "x264.tar.gz",
        "x264-31e19f92f00c7003fa115047ce50978bc98c3a0d",
    ),
    "dav1d": (
        "dav1d.tar.gz",
        "dav1d-6c7bee685677fd997a431302be4fea8ea4017606",
    ),
    "zlib": (
        "zlib.tar.gz",
        "zlib-da607da739fa6047df13e66a2af6b8bec7c2a498",
    ),
}

CLAUSE_RE = re.compile(
    rb"Permission is hereby granted|Permission to use, copy, modify|"
    rb"Redistribution and use in source and binary forms|Permission is granted|"
    rb"Boost Software License",
    re.I,
)


def tar_bytes(name, member):
    with tarfile.open(BUILD / name, "r:*") as archive:
        return archive.extractfile(member).read()


def section(title):
    return ("\n\n" + "=" * 72 + "\n" + title + "\n" + "=" * 72 + "\n").encode()


def extract_notice_blocks(data):
    """Return comment blocks containing a permissive-license clause, verbatim."""
    lines = data.splitlines(keepends=True)
    blocks = []
    i = 0
    while i < len(lines):
        stripped = lines[i].lstrip()
        if stripped.startswith(b"/*"):
            start = i
            j = i
            while j < len(lines) and b"*/" not in lines[j]:
                j += 1
            if j < len(lines):
                block = b"".join(lines[start : j + 1])
                if CLAUSE_RE.search(block):
                    blocks.append(block)
                i = j + 1
                continue
        elif stripped.startswith(b";"):
            start = i
            j = i
            while j < len(lines) and lines[j].lstrip().startswith(b";"):
                j += 1
            block = b"".join(lines[start:j])
            if CLAUSE_RE.search(block):
                blocks.append(block)
            i = j
            continue
        elif stripped.startswith(b"//"):
            start = i
            j = i
            while j < len(lines) and lines[j].lstrip().startswith(b"//"):
                j += 1
            block = b"".join(lines[start:j])
            if CLAUSE_RE.search(block):
                blocks.append(block)
            i = j
            continue
        i += 1
    return blocks


def notice_key(block):
    """Normalise comment markers and whitespace so identical notices deduplicate."""
    text = block.decode("latin-1")
    text = re.sub(r"^\s*(?:/\*+|\*+|//|;!?\*?)\s?", "", text, flags=re.M)
    text = re.sub(r"\s+", " ", text).strip()
    return text


def read_notice_sources():
    manifest = Path(__file__).resolve().parent / "notice-sources.txt"
    sources = {name: [] for name in ARCHIVES}
    current = None
    for raw in manifest.read_text(encoding="utf-8").splitlines():
        line = raw.strip()
        if not line or line.startswith("#"):
            continue
        if line.startswith("[") and line.endswith("]"):
            current = line[1:-1]
            if current not in sources:
                raise SystemExit(f"unknown project in {manifest}: {current}")
            continue
        if current is None:
            raise SystemExit(f"file outside a [project] section in {manifest}: {line}")
        sources[current].append(line)
    for name, entries in sources.items():
        if not entries:
            raise SystemExit(f"no files listed for [{name}] in {manifest}")
    return sources


def archive_members(project, rel_paths):
    archive_name, prefix = ARCHIVES[project]
    wanted = {f"{prefix}/{rel}": rel for rel in rel_paths}
    found = {}
    with tarfile.open(BUILD / archive_name, "r:*") as archive:
        for member in archive.getmembers():
            if member.isfile() and member.name in wanted:
                found[wanted[member.name]] = archive.extractfile(member).read()
    missing = sorted(set(rel_paths) - set(found))
    if missing:
        raise SystemExit(
            f"missing from {archive_name}: " + ", ".join(missing[:5])
        )
    return found


def collect_embedded_notices():
    notices = {}
    order = []
    counts = {}
    for project, rel_paths in read_notice_sources().items():
        members = archive_members(project, rel_paths)
        blocks_found = 0
        for rel in rel_paths:
            for block in extract_notice_blocks(members[rel]):
                blocks_found += 1
                key = notice_key(block)
                if key not in notices:
                    notices[key] = {"block": block, "sources": []}
                    order.append(key)
                notices[key]["sources"].append(f"{project}/{rel}")
        counts[project] = {"files": len(rel_paths), "blocks": blocks_found}
    return [notices[key] for key in order], counts


ffmpeg_gpl = tar_bytes("ffmpeg.tar.xz", "ffmpeg-9.1/COPYING.GPLv2")
(OUTDIR / "FFMPEG-COPYING.GPLv2.txt").write_bytes(ffmpeg_gpl)

dav1d_copying = tar_bytes(
    "dav1d.tar.gz",
    "dav1d-6c7bee685677fd997a431302be4fea8ea4017606/COPYING",
)
zlib_license = tar_bytes(
    "zlib.tar.gz",
    "zlib-da607da739fa6047df13e66a2af6b8bec7c2a498/LICENSE",
)

nv_members = [
    ("nvEncodeAPI.h", "nv-codec-headers-88fee5c37318c991a8762d423530f91681e32e3a/include/ffnvcodec/nvEncodeAPI.h"),
    ("dynlink_cuviddec.h", "nv-codec-headers-88fee5c37318c991a8762d423530f91681e32e3a/include/ffnvcodec/dynlink_cuviddec.h"),
    ("dynlink_nvcuvid.h", "nv-codec-headers-88fee5c37318c991a8762d423530f91681e32e3a/include/ffnvcodec/dynlink_nvcuvid.h"),
    ("dynlink_cuda.h", "nv-codec-headers-88fee5c37318c991a8762d423530f91681e32e3a/include/ffnvcodec/dynlink_cuda.h"),
    ("dynlink_loader.h", "nv-codec-headers-88fee5c37318c991a8762d423530f91681e32e3a/include/ffnvcodec/dynlink_loader.h"),
]

nv_blocks = []
for display, member in nv_members:
    data = tar_bytes("nv.tar.gz", member)
    end = data.index(b"*/") + 2
    nv_blocks.append(b"-- " + display.encode() + b" --\n" + data[:end] + b"\n")

gcc = (BUILD / "mingw-doc" / "gcc-mingw-w64-base.copyright.txt").read_bytes().splitlines(keepends=True)
gpl3 = (BUILD / "mingw-doc" / "GPL-3.txt").read_bytes()
mingw = (BUILD / "mingw-doc" / "mingw-w64-common.copyright.txt").read_bytes().splitlines(keepends=True)

gcc_statement = b"".join(gcc[86:128])  # lines 87-128: GCC copyright and GCC runtime libraries list
gcc_rle = b"".join(gcc[250:322])       # lines 251-322: GCC Runtime Library Exception 3.1
mingw_sections = b"".join(mingw[4:329]) + b"\n" + b"".join(mingw[933:959]) + b"\n" + b"".join(mingw[1000:1043])

intro = """BornCompress third-party notices
================================

BornCompress itself is licensed under the MIT License.

BornCompress includes ffmpeg.exe as a separate program, not linked into
BornCompress.exe. ffmpeg.exe is licensed under the GNU General Public License,
version 2 or later. The GNU General Public License version 2 text is in the
accompanying file FFMPEG-COPYING.GPLv2.txt.

The FFmpeg DCT code includes work by the Independent JPEG Group. The IJG
license requires the following statement:
"this software is based in part on the work of the Independent JPEG Group"

Components bundled in ffmpeg.exe:

  FFmpeg 9.1
    License: GNU General Public License, version 2 or later (configured with --enable-gpl)
    Source:  https://ffmpeg.org/releases/ffmpeg-9.1.tar.xz
    License text: FFMPEG-COPYING.GPLv2.txt

  x264 (commit 31e19f92f00c7003fa115047ce50978bc98c3a0d)
    License: GNU General Public License, version 2 or later (per x264.h)
    Source:  https://github.com/mirror/x264/archive/31e19f92f00c7003fa115047ce50978bc98c3a0d.tar.gz
    License text: FFMPEG-COPYING.GPLv2.txt

  dav1d 1.5.5 (commit 6c7bee685677fd997a431302be4fea8ea4017606)
    License: BSD 2-Clause (reproduced below)
    Source:  https://github.com/videolan/dav1d/archive/6c7bee685677fd997a431302be4fea8ea4017606.tar.gz

  zlib 1.3.2 (commit da607da739fa6047df13e66a2af6b8bec7c2a498)
    License: zlib License (reproduced below)
    Source:  https://github.com/madler/zlib/archive/da607da739fa6047df13e66a2af6b8bec7c2a498.tar.gz

  nv-codec-headers (Video Codec SDK 13.0.19, commit 88fee5c37318c991a8762d423530f91681e32e3a)
    License: MIT-style per-file notice (reproduced below)
    Source:  https://github.com/FFmpeg/nv-codec-headers/archive/88fee5c37318c991a8762d423530f91681e32e3a.tar.gz

  MinGW runtime: GCC 14.2.0 runtime libraries and mingw-w64 12.0.0 CRT
  (Debian packages gcc-mingw-w64-x86-64-win32-runtime/gcc-mingw-w64-base
  14.2.0-19+27+b1 and mingw-w64-x86-64-dev/mingw-w64-common 12.0.0-5)
    License: GCC runtime GPL v3 or later with GCC Runtime Library Exception 3.1;
             mingw-w64 CRT under ZPL-2.1 and the other licenses reproduced below
    Source:  http://snapshot.debian.org/archive/debian/20261218T000000Z/pool/main/g/gcc-14/gcc-14_14.2.0.orig.tar.gz
             http://snapshot.debian.org/archive/debian/20261218T000000Z/pool/main/g/gcc-14/gcc-14_14.2.0-19.debian.tar.xz
             http://snapshot.debian.org/archive/debian/20261218T000000Z/pool/main/g/gcc-mingw-w64/gcc-mingw-w64_27.tar.xz
             http://snapshot.debian.org/archive/debian/20261218T000000Z/pool/main/m/mingw-w64/mingw-w64_12.0.0.orig.tar.bz2
             http://snapshot.debian.org/archive/debian/20261218T000000Z/pool/main/m/mingw-w64/mingw-w64_12.0.0-5.debian.tar.xz
""".encode()

out = bytearray(intro)
out += section("dav1d 1.5.5 - COPYING")
out += dav1d_copying
if not out.endswith(b"\n"):
    out += b"\n"
out += section("zlib 1.3.2 - LICENSE")
out += zlib_license
if not out.endswith(b"\n"):
    out += b"\n"
out += section("nv-codec-headers - header file notices")
out += b"\n".join(nv_blocks)
out += section("MinGW runtime - GCC 14.2.0 runtime libraries")
out += gcc_statement
out += section("GNU General Public License, version 3")
out += gpl3
if not out.endswith(b"\n"):
    out += b"\n"
out += section("GCC Runtime Library Exception, version 3.1")
out += gcc_rle
if not out.endswith(b"\n"):
    out += b"\n"
out += section("mingw-w64 12.0.0 runtime - copyright and licenses")
out += mingw_sections
if not out.endswith(b"\n"):
    out += b"\n"

embedded, counts = collect_embedded_notices()
out += section("Notices embedded in compiled source files")
out += (
    "The permissive notices below are embedded in source files that were compiled\n"
    "into ffmpeg.exe (FFmpeg, x264, dav1d and zlib). They are reproduced verbatim\n"
    "from the pinned source archives. Identical notice blocks are reproduced once\n"
    "with every compiled file that carries them.\n"
).encode()
for index, entry in enumerate(embedded, 1):
    out += b"\n" + b"-" * 72 + b"\n"
    out += f"Embedded notice {index} of {len(embedded)}\n".encode()
    out += f"Sources ({len(entry['sources'])}):\n".encode()
    for source in entry["sources"]:
        out += f"  {source}\n".encode()
    out += b"-" * 72 + b"\n"
    out += entry["block"]
    if not entry["block"].endswith(b"\n"):
        out += b"\n"

(OUTDIR / "THIRD-PARTY-NOTICES.txt").write_bytes(bytes(out))
print("wrote", OUTDIR / "FFMPEG-COPYING.GPLv2.txt", len(ffmpeg_gpl))
print("wrote", OUTDIR / "THIRD-PARTY-NOTICES.txt", len(out))
for name, count in counts.items():
    print(f"scanned {name}: {count['files']} files, {count['blocks']} notice blocks")
print(f"embedded notices: {len(embedded)} unique blocks")
