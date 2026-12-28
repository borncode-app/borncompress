# Lean FFmpeg third-party components

Facts below come from the pinned source archives downloaded by
`tools/lean-ffmpeg/build.sh` and from the Debian packages installed in the pinned build container.
The lean `ffmpeg.exe` is an experimental binary and is not committed to this repository.

| Component | Version / commit | Source URL | SHA-256 of archive we use | License as stated in source |
| --- | --- | --- | --- | --- |
| FFmpeg | 9.1 (`ffmpeg-9.1` release tarball) | https://ffmpeg.org/releases/ffmpeg-9.1.tar.xz | `1a4d394ae63d190a526cd052eb4415c156b5c5e2df37efab41a7de0b8fde2433` | `LICENSE.md`: LGPL v2.1+ by default; `--enable-gpl` changes FFmpeg's license to GPL v2+. Archive also contains `COPYING.GPLv2`, `COPYING.LGPLv2.1`, `COPYING.GPLv3`, `COPYING.LGPLv3`. |
| x264 | commit `31e19f92f00c7003fa115047ce50978bc98c3a0d` | https://github.com/mirror/x264/archive/31e19f92f00c7003fa115047ce50978bc98c3a0d.tar.gz | `d053c9d86988d6bc78237ca5205865c5ddf99c98ef4cd9927eec8f6d388f6dd9` | `x264.h`: GNU General Public License, version 2 or later ("either version 2 of the License, or (at your option) any later version"); `COPYING` is the GPL v2 text. |
| dav1d | 1.5.5 (`meson.build`), commit `6c7bee685677fd997a431302be4fea8ea4017606` | https://github.com/videolan/dav1d/archive/6c7bee685677fd997a431302be4fea8ea4017606.tar.gz | `725d0ebe5bd19316aaaeee84a170b0f6f3930fc7cf53fa0c5bbe3c86ba1c2b15` | `COPYING`: BSD 2-Clause, Copyright (c) 2018-2025 VideoLAN and dav1d authors. |
| zlib | 1.3.2 (`ZLIB_VERSION` in `zlib.h`), commit `da607da739fa6047df13e66a2af6b8bec7c2a498` | https://github.com/madler/zlib/archive/da607da739fa6047df13e66a2af6b8bec7c2a498.tar.gz | `b9258cf6254e7f7c37f1cd61dba943a1c5ea3cff5718c789834dac359094f5f7` | `LICENSE`: zlib license, Copyright (c) 1995-2026 Jean-loup Gailly and Mark Adler. |
| nv-codec-headers | commit `88fee5c37318c991a8762d423530f91681e32e3a`; `README`: Video Codec SDK 13.0.19, minimum driver 570.0 (Windows and Linux) | https://github.com/FFmpeg/nv-codec-headers/archive/88fee5c37318c991a8762d423530f91681e32e3a.tar.gz | `a5f838f82e6208505102c2ce257673288846b18092f1f66368340b1338cd93f4` | No top-level `LICENSE`/`COPYING` file in archive. Each header carries a per-file MIT-style permission notice: `nvEncodeAPI.h`, `dynlink_cuviddec.h`, `dynlink_nvcuvid.h`: Copyright (c) 2010-2024 NVIDIA Corporation; `dynlink_cuda.h`, `dynlink_loader.h`: Copyright (c) 2016. |
| MinGW runtime (statically linked) | GCC 14.2.0 (`x86_64-w64-mingw32-gcc (GCC) 14-win32`); Debian packages `gcc-mingw-w64-x86-64-win32` / `-runtime` / `gcc-mingw-w64-base` `14.2.0-19+27+b1`, `mingw-w64-x86-64-dev` / `mingw-w64-common` `12.0.0-5` (snapshot `20261218T000000Z`) | GCC 14.2.0 source package `gcc-14` `14.2.0-19`: http://snapshot.debian.org/archive/debian/20261218T000000Z/pool/main/g/gcc-14/gcc-14_14.2.0.orig.tar.gz and http://snapshot.debian.org/archive/debian/20261218T000000Z/pool/main/g/gcc-14/gcc-14_14.2.0-19.debian.tar.xz. MinGW packaging/source: http://snapshot.debian.org/archive/debian/20261218T000000Z/pool/main/g/gcc-mingw-w64/gcc-mingw-w64_27.tar.xz, http://snapshot.debian.org/archive/debian/20261218T000000Z/pool/main/m/mingw-w64/mingw-w64_12.0.0.orig.tar.bz2 and http://snapshot.debian.org/archive/debian/20261218T000000Z/pool/main/m/mingw-w64/mingw-w64_12.0.0-5.debian.tar.xz | Paths and source versions verified against the pinned snapshot (HTTP 200; source package 14.2.0-19 / gcc-mingw-w64 27 / mingw-w64 12.0.0-5). Archives are not downloaded or hashed here; binary packages were installed from the pinned snapshot | Debian package copyright: GCC runtime libraries (libgcc, etc.) GPL v3 or later with GCC Runtime Library Exception 3.1 (Copyright (C) 1986-2019 Free Software Foundation, Inc.); mingw-w64 files ZPL-2.1 (Copyright 2009-2016 the mingw-w64 project), with some files public-domain/Lucent per package copyright. |

Build-only tools (not distributed with the binary) recorded by `build.sh` from the same Debian snapshot:
binutils-mingw-w64-x86-64 `2.44-3+12+b1` (GNU ld 2.44), nasm `2.16.03-1` (NASM
2.16.03), meson `1.7.0-1` (1.7.0).

## Resulting binary license

FFmpeg's `./configure` output for this build reports:

```text
License: GPL version 2 or later
```

The lean `ffmpeg.exe` therefore is a GPL version 2 or later binary (FFmpeg with `--enable-gpl` plus
the GPL v2 or later x264 library). Its `ffmpeg -L` output prints the GNU General Public License
version 2 or later notice. The installer copies `COPYING.GPLv2` from the FFmpeg 9.1 source archive
verbatim as `FFMPEG-COPYING.GPLv2.txt` and the component notices as `THIRD-PARTY-NOTICES.txt` next to
`ffmpeg.exe`.

## Notice generation and compiled-source scan

`tools/lean-ffmpeg/make-notices.py` writes both files in `installer/licenses/` from the pinned
source archives in `build/lean/` and the Debian copyright files from the pinned container. The
committed `THIRD-PARTY-NOTICES.txt` is its exact output. It includes the Independent JPEG Group
credit sentence and an appendix with permissive notices embedded in compiled source files.

The compiled-source scan used the FFmpeg dependency files, the x264 compile lines in the build log,
the dav1d `build.ninja` and the zlib object list:

| Component | Compiled source files scanned | Files with embedded permissive clauses | Distinct notice blocks kept |
| --- | --- | --- | --- |
| FFmpeg 9.1 | 3,283 (2,159 `.c`, 950 `.h`, 174 `.asm`) | 53 | 42 (2 shared with dav1d) |
| x264 | 86 (33 `.c`, 37 `.h`, 16 `.asm`) | 1 (`common/x86/x86inc.asm`) | 1 |
| dav1d | 157 (40 `.c`, 69 `.h`, 48 `.asm`) | 156 | 36 new (2 blocks already listed with FFmpeg) |
| zlib | 26 (15 `.c`, 11 `.h`) | 1 (`zlib.h`, same zlib license as `LICENSE`) | 1 |
| Total | 3,552 | 211 files, 211 blocks | 80 unique blocks |

Identical blocks are reproduced once in the appendix with every source file that carries them;
blocks that differ only in copyright years or attribution stay separate so each copyright notice is
preserved. Non-compiled architecture files (for example `libavcodec/mips/*`, x264 `extras/cl*.h`
for disabled OpenCL), public-domain comments and generated strings were not treated as permissive
notices.
