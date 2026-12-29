# Lean FFmpeg third-party components

Facts below come from the pinned source archives downloaded by
`tools/lean-ffmpeg/build.sh` and from the Debian packages installed in the pinned build container.
From 1.6.0, the lean `ffmpeg.exe` is the GPL version 2 or later binary shipped with
BornCompress releases. The exact binary shipped in v1.6.1 (`19,942,912` bytes, SHA-256
`02ddaf7e5a589457275b546622d64f365b7f31607e762b08df86daf71b03cf2a`, built by tag run
`52593908442`) is committed at the repository root; `tools/lean-ffmpeg/ffmpeg-pin.txt` pins it to
its matching corresponding-source asset (`124,437,919` bytes, SHA-256
`79878a8e3660f7a947de3d56ed5ebb56d0b4ae00a3cd999de2525ab5a34190d6`). The release workflow verifies
that binary against the pin and downloads and validates the pinned source bundle before Store
submission; it does not rebuild FFmpeg. Each FFmpeg change adds about 19 MB to the repository.
Published `1.5.15` still contains the stock GPL v3 build and has no lean corresponding-source
bundle.

| Component | Version / commit | Source URL | SHA-256 of archive we use | License as stated in source |
| --- | --- | --- | --- | --- |
| FFmpeg | 9.1 (`ffmpeg-9.1` release tarball) | https://ffmpeg.org/releases/ffmpeg-9.1.tar.xz | `1a4d394ae63d190a526cd052eb4415c156b5c5e2df37efab41a7de0b8fde2433` | `LICENSE.md`: LGPL v2.1+ by default; `--enable-gpl` changes FFmpeg's license to GPL v2+. Archive also contains `COPYING.GPLv2`, `COPYING.LGPLv2.1`, `COPYING.GPLv3`, `COPYING.LGPLv3`. |
| x264 | commit `31e19f92f00c7003fa115047ce50978bc98c3a0d` | https://github.com/mirror/x264/archive/31e19f92f00c7003fa115047ce50978bc98c3a0d.tar.gz | `d053c9d86988d6bc78237ca5205865c5ddf99c98ef4cd9927eec8f6d388f6dd9` | `x264.h`: GNU General Public License, version 2 or later ("either version 2 of the License, or (at your option) any later version"); `COPYING` is the GPL v2 text. |
| dav1d | 1.5.5 (`meson.build`), commit `6c7bee685677fd997a431302be4fea8ea4017606` | https://github.com/videolan/dav1d/archive/6c7bee685677fd997a431302be4fea8ea4017606.tar.gz | `725d0ebe5bd19316aaaeee84a170b0f6f3930fc7cf53fa0c5bbe3c86ba1c2b15` | `COPYING`: BSD 2-Clause, Copyright (c) 2018-2025 VideoLAN and dav1d authors. |
| zlib | 1.3.2 (`ZLIB_VERSION` in `zlib.h`), commit `da607da739fa6047df13e66a2af6b8bec7c2a498` | https://github.com/madler/zlib/archive/da607da739fa6047df13e66a2af6b8bec7c2a498.tar.gz | `b9258cf6254e7f7c37f1cd61dba943a1c5ea3cff5718c789834dac359094f5f7` | `LICENSE`: zlib license, Copyright (c) 1995-2026 Jean-loup Gailly and Mark Adler. |
| nv-codec-headers | commit `88fee5c37318c991a8762d423530f91681e32e3a`; `README`: Video Codec SDK 13.0.19, minimum driver 570.0 (Windows and Linux) | https://github.com/FFmpeg/nv-codec-headers/archive/88fee5c37318c991a8762d423530f91681e32e3a.tar.gz | `a5f838f82e6208505102c2ce257673288846b18092f1f66368340b1338cd93f4` | No top-level `LICENSE`/`COPYING` file in archive. Each header carries a per-file MIT-style permission notice: `nvEncodeAPI.h`, `dynlink_cuviddec.h`, `dynlink_nvcuvid.h`: Copyright (c) 2010-2024 NVIDIA Corporation; `dynlink_cuda.h`, `dynlink_loader.h`: Copyright (c) 2016. |
| MinGW runtime (statically linked) | GCC 14.2.0 (`x86_64-w64-mingw32-gcc (GCC) 14-win32`); Debian packages `gcc-mingw-w64-x86-64-win32` / `-runtime` / `gcc-mingw-w64-base` `14.2.0-19+27+b1`, `mingw-w64-x86-64-dev` / `mingw-w64-common` `12.0.0-5` (snapshot `20261218T000000Z`) | Source packages from snapshot.debian.org `20261218T000000Z` (see the pinned Debian sources below) | Pinned and hashed by `make-source-bundle.py` (see below) | Debian package copyright: GCC runtime libraries (libgcc, etc.) GPL v3 or later with GCC Runtime Library Exception 3.1 (Copyright (C) 1986-2019 Free Software Foundation, Inc.); mingw-w64 files ZPL-2.1 (Copyright 2009-2016 the mingw-w64 project), with some files public-domain/Lucent per package copyright. |

Build-only tools (not distributed with the binary) recorded by `build.sh` from the same Debian snapshot:
binutils-mingw-w64-x86-64 `2.44-3+12+b1` (GNU ld 2.44), nasm `2.16.03-1` (NASM
2.16.03), meson `1.7.0-1` (1.7.0).

## Pinned source archives and corresponding source

`tools/lean-ffmpeg/make-source-bundle.py` builds `dist/BornCompress-FFmpeg-source.zip`; the manual
`Lean FFmpeg` workflow uploads it as `lean-ffmpeg-source`. Its SHA-256 and public release asset URL
are pinned in `tools/lean-ffmpeg/ffmpeg-pin.txt`; the release `build` job downloads and validates
that pinned asset before `store_submit`, hands it to `publish` as the `corresponding-source`
artifact, and `publish` uploads it next to the MSI as `BornCompress-FFmpeg-source.zip`. It reuses or
downloads the five upstream archives into `build/lean/`, downloads the eight Debian snapshot files
into `build/lean/debian-sources/`, verifies every pinned SHA-256, and parses each `.dsc`
`Checksums-Sha256` block to assert its archive hashes agree with the pins. A mismatch fails the
bundle.

The update procedure is in `docs/integrations/ffmpeg.md` under **Updating ffmpeg.exe** and at the
top of `.github/workflows/lean-ffmpeg.yml`: run the manual workflow, download both artifacts,
publish the source zip on a dedicated non-`v*` GitHub release, then commit the new binary, updated
`ffmpeg-pin.txt` and any regenerated notices together. Never ship a new binary with an old source
bundle.

The five upstream archives are pinned in `notice_common.py` and `build.sh`; the bundle names them:

- `sources/ffmpeg-9.1.tar.xz` (`1a4d394ae63d190a526cd052eb4415c156b5c5e2df37efab41a7de0b8fde2433`)
- `sources/dav1d-6c7bee685677fd997a431302be4fea8ea4017606.tar.gz` (`725d0ebe5bd19316aaaeee84a170b0f6f3930fc7cf53fa0c5bbe3c86ba1c2b15`)
- `sources/nv-codec-headers-88fee5c37318c991a8762d423530f91681e32e3a.tar.gz` (`a5f838f82e6208505102c2ce257673288846b18092f1f66368340b1338cd93f4`)
- `sources/x264-31e19f92f00c7003fa115047ce50978bc98c3a0d.tar.gz` (`d053c9d86988d6bc78237ca5205865c5ddf99c98ef4cd9927eec8f6d388f6dd9`)
- `sources/zlib-da607da739fa6047df13e66a2af6b8bec7c2a498.tar.gz` (`b9258cf6254e7f7c37f1cd61dba943a1c5ea3cff5718c789834dac359094f5f7`)

The eight Debian snapshot files come from
`http://snapshot.debian.org/archive/debian/20261218T000000Z/pool/main/` and are pinned to the
versions `build.sh` checks against the installed `gcc-14` (`14.2.0-19`), gcc-mingw-w64 (`27`) and
mingw-w64 (`12.0.0-5`) packages:

- `gcc-14_14.2.0.orig.tar.gz` `e162a5ef3f0077ecae598c6556908d2ab80841532df3398072a96a6df6e6aa29`
- `gcc-14_14.2.0-19.debian.tar.xz` `31cbab4bafa48aa1c540497bd8098cbcf98e673778f927651ed944709f687781`
- `gcc-14_14.2.0-19.dsc` `7db1e202cce66617e9134a662c877a3a773de5b612fd52179815877e0ecfb847`
- `gcc-mingw-w64_27.tar.xz` `c1bf57cbe5f952ee5a7fa8b3e91dd031474e5ce61f468628f48b00e5bcbe8e30`
- `gcc-mingw-w64_27.dsc` `492f2ba821e43a3d40817841bd32caa5d49673fe66921bf5ba9c8b81c391dfea`
- `mingw-w64_12.0.0.orig.tar.bz2` `cc41898aac4b6e8dd5cffd7331b9d9515b912df4420a3a612b5ea2955bbeed2f`
- `mingw-w64_12.0.0-5.debian.tar.xz` `27513ca9c5730bc58eadda089022979b40fa1a5c05893ca3e339345d8c832dba`
- `mingw-w64_12.0.0-5.dsc` `534adcd192d222180ebdda13c8efa9270dcc94a560739944e8d91ea8b3f85ea1`

The bundle contains `README.md` (rebuild instructions), `SHA256SUMS.txt` (sha256sum-compatible list of
every other entry), the `tools/lean-ffmpeg/` build/notice/scan/smoke-test/verifier files,
`installer/licenses/FFMPEG-COPYING.GPLv2.txt`, `installer/licenses/THIRD-PARTY-NOTICES.txt`, the five
upstream archives and the eight Debian files under `sources/`. Entries are sorted with fixed timestamps
and written atomically. `make-source-bundle.py --verify <zip>` and
`tools/lean-ffmpeg/verify-source-bundle.ps1 -Path <zip>` (run by the release workflow before Store
submission and again before publishing) check the exact entry list, non-empty entries,
`SHA256SUMS.txt` coverage and every listed hash.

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

`tools/lean-ffmpeg/notice_common.py` is shared by `make-notices.py` and `scan-notice-sources.py`. It
holds the pinned metadata (filename, tar prefix, SHA-256) for all five archived projects including
`nv-codec-headers`, the widened license-notice regex and the verbatim comment-block extractor for C
`/* ... */` blocks, `//` blocks and `;` blocks. `make-notices.py` verifies the SHA-256 of all five
archives and of the three files in `build/lean/mingw-doc/` (`gcc-mingw-w64-base.copyright.txt`
`f891d7e0c56f503a92c7258d540b3d8215852d8387cbca8f1f07c6f4b6e67da6`, `mingw-w64-common.copyright.txt`
`50e5bb66d222c7d4692c2d13670ddcd3664779358e389a026b69a0e0e18e7be5`, `GPL-3.txt`
`3972dc9744f6499f0f9b2dbf76696f2ae7ad8af9b23dde66d6af86c9dfb36986`) before writing either output
file; a missing or changed file fails with instructions to rerun
`tools/lean-ffmpeg/extract-mingw-doc.sh`. `build.sh` calls `extract-mingw-doc.sh` with `ROOT="$ROOT"`
after creating `build/lean/` and tees its complete output to `build/lean/build.log` for the scan.

`tools/lean-ffmpeg/make-notices.py` writes both files in `installer/licenses/` from the pinned source
archives in `build/lean/` and the Debian copyright files extracted into `build/lean/mingw-doc/` by
`extract-mingw-doc.sh` from the pinned builder image. The committed
`installer/licenses/THIRD-PARTY-NOTICES.txt` is its exact output (reproducible byte-for-byte; 87
embedded notice blocks) and includes the Independent JPEG Group credit sentence.

`tools/lean-ffmpeg/scan-notice-sources.py` derives the compiled source set from `build/lean/`, scans
the archive bytes with `tarfile` and the shared extractor, and writes the deterministic
`tools/lean-ffmpeg/notice-sources.txt` (`--check` verifies it without writing):

- FFmpeg: dependency `.d` files under `build/lean/src/ffmpeg` excluding `ffbuild` (plus the x86 asm
  `%include` closure, which adds nothing) -> 3,283 files (2,159 `.c`, 950 `.h`, 174 `.asm`; includes
  16 generated files that are not in the source archive and carry no notice).
- x264: `x86_64-w64-mingw32-gcc` `-c` lines and `nasm` lines in `build/lean/build.log`, plus quoted
  `#include`/`%include` closure (also traversing textually included `rdo.c`/`slicetype.c` for header
  discovery) -> 86 files (33 `.c`, 37 `.h`, 16 `.asm`; excludes non-x86 arch dirs and the disabled
  OpenCL headers `extras/cl.h`/`extras/cl_platform.h`; includes two generated config headers absent
  from the archive).
- dav1d: `compile_commands.json` entries whose output object exists -> 40 C files (excludes disabled
  `tools` entries with no object); `build.ninja` `CUSTOM_COMMAND_DEP` asm edges whose object exists
  -> 47 asm files, plus `%include` closure -> 49 asm (adds `src/x86/filmgrain_common.asm` and
  `src/ext/x86/x86inc.asm`); quoted/angle `#include` closure -> 68 headers (both
  `include/compat/{gcc,msvc}/stdatomic.h`), excluding non-x86 arch dirs and tools/tests/examples.
- zlib: object `.o` stems -> 15 `.c` files plus quoted include closure -> 11 headers (excludes
  `contrib/crc32vx/crc32_vx_hooks.h`, which is not built) = 26 files.

| Component | Compiled source files scanned | Files with embedded permissive clauses | Distinct notice blocks kept |
| --- | --- | --- | --- |
| FFmpeg 9.1 | 3,283 (2,159 `.c`, 950 `.h`, 174 `.asm`) | 61 (61 blocks) | 49 (47 FFmpeg-only + 2 shared with dav1d) |
| x264 | 86 (33 `.c`, 37 `.h`, 16 `.asm`) | 1 (`common/x86/x86inc.asm`) | 1 |
| dav1d | 157 (40 `.c`, 68 `.h`, 49 `.asm`) | 157 (157 blocks) | 38 (36 dav1d-only + 2 shared with FFmpeg) |
| zlib | 26 (15 `.c`, 11 `.h`) | 1 (`zlib.h`, same zlib license as `LICENSE`) | 1 |
| Total | 3,552 | 220 files, 220 blocks | 87 unique blocks |

### Widened notice pattern and attribution rescan

The first scan missed several explicit attribution/license clauses. The shared regex keeps the
existing clauses (`Permission is hereby granted`, `Permission to use, copy, modify`,
`Redistribution and use in source and binary forms`, `Permission is granted`,
`Boost Software License`) and adds:

- `This copyright notice must be maintained` -> `libavfilter/af_chorus.c`,
  `libavfilter/af_earwax.c`
- `based on BSD licensed dsd2pcm` -> `libswresample/dsd2pcm.c`, `libswresample/dsd2pcm.h`
  (one shared block)
- `Distributed under the (new) BSD License` -> `libswscale/filters.c` (Glumpy attribution block)
- `BSD-licensed SHA-2 code` -> `libavutil/sha.c`, `libavutil/sha512.c`
- `Based on MIT licensed` -> `libavfilter/af_atempo.c`

These add eight FFmpeg notice files (seven new unique blocks) to `notice-sources.txt`. The new
dav1d `%include` closure adds `src/x86/filmgrain_common.asm` (its BSD block matches an existing
dav1d block, so it adds a source line but no new unique block).

The attribution-word rescan searched the compiled sets' comment blocks for `based on`, `derived
from`, `BSD`, `MIT` and `copyright notice must`:

- Included: only explicit license/attribution wording listed above, plus the dav1d/x264 asm include
  closures.
- Excluded as not compiled: x264 `extras/cl.h`, `extras/cl_platform.h` (OpenCL disabled) and non-x86
  arch header dirs; dav1d `tools`/`tests`/`examples` (tools objects do not exist and asm edges are
  `src/x86` only) and non-x86 arch headers; zlib `contrib/crc32vx/crc32_vx_hooks.h`; FFmpeg
  non-x86 arch headers are not in the `.d` dependency sets.
- Excluded as not license notices: public-domain remarks (`libavcodec/mjpeg2jpeg.c`,
  `libavcodec/dfpwmdec.c`, `libavcodec/ra144dec.c`), "based on"/"derived from" references to papers,
  specifications, other files or algorithms (for example `libavfilter/ebur128.h` based on
  libebur128), copyright/credit lines without permission wording (for example the BBC credit in
  `libavfilter/vf_w3fdif.c`), BSD function-name or platform references (`libavutil/avstring.h`
  `strlcpy`/`strlcat`, `libavformat/img2dec.c`), the MIT-hosted paper URL in `libavutil/intmath.h`,
  and ordinary GPL/LGPL headers already covered by the main license texts.
  `x264/common/x86/x86inc.asm`'s ISC-style permission block was already in the pre-fix manifest and
  remains included.

Identical blocks are reproduced once in the appendix with every source file that carries them; blocks
that differ only in copyright years or attribution stay separate so each copyright notice is
preserved.
