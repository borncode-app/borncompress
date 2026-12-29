# BornCompress — Design System

This document records the UI design of **BornCompress** (v1.6.0), a native WinUI 3 app for Windows 10 and 11.
The brand kit in `assets/brand/` supplies the logo, icons and banner; this file covers how the brand
is applied inside the app and installer.

Source of truth in code:

| What | Where |
| --- | --- |
| Design tokens | WinUI theme resources via `ThemeBrush`, `FontWeight`; brand colour lives in brand art |
| Shared row/feedback helpers | `native/crates/gui/src/main.rs` (`file_row`, `error_view`, `update_banner`) |
| App icon / window icon | `assets/brand/borncompress.ico` (embedded by `native/crates/gui/build.rs`); no margin, and the mark fills the icon at 16-32 px so it matches other menu icons |
| Main window | `native/crates/gui/src/main.rs` (`CompressApp`) |
| Trim screen | `native/crates/gui/src/trim.rs` (`TrimState::view`), playback in `player.rs` |
| Confirmation dialog | `ContentDialog` in `CompressApp::view` |
| Installer screens | `installer/Ui.wxs`; artwork `installer/assets/hero.bmp`, made by `installer/make-art.ps1` |
| Context menu | `shell_extension/CompressVideoExtension.cpp`, `AppxManifest.xml` |

---

## Brand

BornCompress uses **Balanced Blurple**, a product recolour of the approved **BornCode A1 / BornCode**
mark (variant B). The geometry is the published master
[borncode-mark-color.svg](https://borncode.app/assets/brand/borncode-mark-color.svg): three separate
stacked polygons on a transparent `0 0 16 16` viewBox, with no blur, drop shadow or glass gloss. Each
layer keeps its diagonal top-left to bottom-right gradient (`userSpaceOnUse` over the layer) and a
0.5-unit round-joined edge; only the colours differ from the corporate A1 master:

| Layer | Polygon points | Gradient | Edge |
| --- | --- | --- | --- |
| Apex | `7.9,1.2 11.2,7.1 5.25,5.9` | `#A5B4FC` → `#8B96F8` | `#F7F8FF` |
| Middle | `4.8,6.7 11.85,8.05 13.1,10.3 3.15,9.55` | `#8994F7` → `#6D78F3` | `#E5E8FE` |
| Base | `2.55,10.45 13.65,11.3 15.4,14.1 0.55,14.1` | `#7983F5` → `#5865F2` | `#C9CEFC` |

Product accents: deep `#5865F2`, light `#A5B4FC`. Banner rays, the right-hand compress icon and
installer backgrounds keep `#A5B4FC` accents and `#05132E` → `#101F42` backgrounds. The wordmark
has two solid fills and no stroke: `Born` is `#FFFFFF` on dark and `#2D4799` on light; `Compress`
is `#A5B4FC` on dark and `#5865F2` on light. The Balanced Blurple B mark stays as it is.

**Wordmark rule:** The BornCompress wordmark is **Comfortaa SemiBold (600)** converted to outlines
from the Google Fonts source `ofl/comfortaa/Comfortaa[wght].ttf` (SIL Open Font License 1.1,
instanced at `wght=600` with fontTools), matching the BornCode reference
`borncode-a1-color-dark.svg`. It is two filled `<path>` elements (`Born` and `Compress`, sharing
the same Comfortaa outlines and `fill-rule="nonzero"`; no `<text>`, no `font-family`, no stroke)
in the same path coordinate space as that reference: 56.8165 px em
at 1000 upem (`scale 0.0568165`), glyph origin `(148.998324, 368)`, baseline `y=368`, pure
horizontal advances without kerning or tracking, and the exact casing `BornCompress` (capital
`B` and `C` only). The two fills are `#FFFFFF` (`Born`) and `#A5B4FC` (`Compress`) on dark
(`borncompress-logo.svg`, `borncompress-banner.svg`), and `#2D4799` (`Born`) and `#5865F2`
(`Compress`) on light (`borncompress-light.svg`); the old `#f4f8ff` Born fill and the custom
stroked `Compress` letters are retired.

**Overlapping contours:** Comfortaa glyph contours overlap at joins (notably `r`, `n`, `m`, `e`);
never fill the wordmark with `evenodd` because it cuts those overlaps into stray holes. Use the
font's native winding with `fill-rule="nonzero"`, or union overlapping contours first, while
keeping intended counters (`B`, `o`, `p`, `e`). After every regeneration and before release,
inspect the `r`, `n`, `m`, `e` joins at zoom and at actual size in both light and dark variants
across the SVG, PNG banner and installer hero.

The wordmark keeps the existing layouts: on the `680×151` horizontal logo it uses
`translate(71.97 -270.21)` (ink `x=226.65` to `662.66`, baseline `y=97.79`), and on the
`412×88` banner it sits in `translate(19 22) scale(.4)` with `translate(50.97 -291.21)`.
Mark transforms, canvas sizes, banner rays/icon and every other layout detail stay unchanged.
Raster outputs use the same paths and colours: `borncompress-logo.png` and
`borncompress-light.png` at `1360×302` (transparent, mark edge thinned to 0.25),
`borncompress-banner.png` at `1236×264`, `borncompress-banner-412.png` at `412×88`, and
`installer/assets/hero.bmp` made from `borncompress-logo.png` by `installer/make-art.ps1`.
The mark-only icons (`borncompress-icon.*`, `borncompress.ico`, `Square150x150Logo.png`,
`Square44x44Logo.png`) carry no wordmark and stay as they are.

Every SVG in `assets/brand/` keeps the A1 polygons, gradient coordinates and 0.5 stroke width, scaled
only with a `transform`; raster outputs use the same palette and optical-size rule.

**App-side optical-size rule:** raster output at 48 px and up thins the edge to 0.25 units so the mark
keeps a fine rim at large sizes (icon, logo, light and banner PNGs, `.ico` 48/64/256 px,
`Square150x150Logo.png`, and `hero.bmp` through the logo PNG). Raster sizes below 48 px (`.ico` 16-40 px
and `Square44x44Logo.png`) keep the published 0.5 stroke.

`assets/brand/` holds the icon, light and dark logos, banner and `borncompress.ico` (16, 20, 24, 32, 40,
48, 64 and 256 px, no empty margin; at 16-32 px the mark fills about 90% of the height).

The company-wide BornCode design system is the single source of truth for the corporate brand:
<https://borncode.app/DESIGN.md>. Brand artwork backgrounds use its dark tokens: surface `#05132E`,
band `#101F42`, text `#FFFFFF`, line `#FFFFFF33`.

---

## 1. Direction

A small, single-purpose Windows 10/11 utility that looks like it shipped with the OS: one window,
Fluent controls, Mica surface, Windows light/dark theme. The BornCompress identity lives in the
app icon, the installer art and the brand mark/wordmark, not in painted cards or decorative chrome.

Rules that keep it out of the "generated template" look:

- No painted surfaces or cards around groups; the Mica surface is the background.
- One accent (the system Accent button style) used only for the current primary action.
- No taglines, helper paragraphs, or subtitles repeating the control labels.
- No decorative icons, status dots, badges, or entrance animations.
- Every state lives in the same window and replaces the content in place.
- Real product data only (trim range, duration, version availability, download percent).

---

## 2. Colour and Theme

| Role | Token / mechanism |
| --- | --- |
| Window surface | `WindowVisuals::backdrop(SystemBackdrop::Mica)` with a transparent root border |
| Drag-over feedback | Root `Border.background(ThemeBrush::CardBackground)` |
| Primary text | `ThemeBrush::PrimaryText` (WinUI default foreground) |
| Secondary text | Primary text at `opacity(0.72)`; adapts to light/dark |
| Primary action | `ButtonStyle::Accent` (follows the Windows accent and theme states) |
| Secondary action | Default WinUI `Button` |
| Quiet action (`Later`, `Reset`, `Compress another`) | `ButtonStyle::Subtle` |
| Errors | WinUI `InfoBar`, `InfoBarSeverity::Error` |
| Progress | WinUI `ProgressBar` default accent, determinate or indeterminate |
| Trim bar | `CardBackground` + `CardStroke`, 8 px radius; track is `PrimaryText` at 12% |
| Trim selection | `Accent` fill at 30%, 2 px `Accent` top/bottom edges, Accent handles; playhead `PrimaryText` |
| Brand colours (Balanced Blurple: deep `#5865F2` / light `#A5B4FC`; dark surface `#05132E` / band `#101F42`) | Brand assets, installer BMPs and window/installer icons only; never hardcoded in app controls |

`BORNCOMPRESS_THEME=light|dark` is a hidden QA override for screenshots; normal runs use
`WindowTheme::System`. Legacy `BORNCODE_THEME` still works.

---

## 3. Typography

| Role | Style |
| --- | --- |
| UI text | System font (Segoe UI Variable, Windows Thai fallback) |
| Section labels (`Video`, `Save to`, `Trim`) | 12 px, 72% opacity |
| File names / row titles | 16 px semibold, character-ellipsis + full-path tooltip |
| Working / done / empty / trim headings | 18–34 px semibold |
| Trim times (`0:39.5`, `10.0 s`, `0:49.5`) | 14 px; selected duration semibold |
| Details text | 12 px, 72% opacity, selectable, wrapped |

The BornCompress wordmark is outlined Comfortaa SemiBold (600) inside the brand SVG/PNG/BMP assets;
UI text never uses Comfortaa.

---

## 4. Layout and States

- **Window**: `460 × 412` for the main states, `800 × 640` for Trim (minimum `520 × 420`); height grows for an
  error InfoBar (+96, or +148 with `Details`), an update banner (+88 / +108 while downloading or installing; in the Store build the Working screen also grows for the banner), the updated InfoBar (+66) and an applied trim (+20);
  resizable, minimum `436 × 300`. The MSI/GitHub build layout is unchanged.
- **Title bar**: BornCompress icon and name in every state.
- **Version**: `v1.6.0` at the bottom left, 12 px, 60% opacity, in every state except Trim.
- **Feedback**: rounded text button (12 px, 72% opacity) next to the version. Opens `borncode.app/feedback` in the browser.
- **GitHub link**: rounded button at the bottom right, on the same row: GitHub mark, repository name (12 px,
  72% opacity), amber star (`#F5A60B`) and semibold count. The count comes from GitHub and is hidden until known.
- **Root**: 24 px side padding, 20 px top padding, 12 px bottom padding (20 px in Trim), wrapped in a vertical `ScrollViewer`
  (`Auto` scrollbar, horizontal disabled) for large text/DPI safety.
- **Empty**: centered with 44 px top margin: `Drop a video here` (18 px semibold) and Accent
  `Choose video`. No card. Dropping a file anywhere on the window selects it.
- **Selected (idle)**: rows for `Video`, `Save to` with the checkbox `Same folder as the video` under it (checked: the row dims to 60% and `Change` is disabled), `Trim` (`Full video` or `0:02.0 to 0:06.0` +
  `4.0 s`, button `Trim`), full-width Accent
  `Compress to ~19MB`. Each row has a semibold title, secondary size/folder line, right-aligned
  `Change` / `Trim` button with distinct automation names.
- **Trim**: command row (`Cancel` left, `Trim` centred, `Reset` Subtle + `Apply` Accent right), the
  video letterboxed on Mica and filling the window, one bar with Play/Pause, the track,
  Mute/Unmute and a 100 px volume slider, then start time, selected duration and end time. Handles (16 px) sit outside the
  selection and snap to 0.1 s; pressing the track moves the playhead inside the selection. The playhead's
  time (12 px) sits right above it. Dragging a handle shows the frame there but leaves the playhead in place; within
  8 px the handle lands on it, and past it the selection pushes it along. Clicking the video or pressing
  Space anywhere on the screen plays and pauses, so buttons here are pressed with Enter. Playback
  stops at the end handle and returns to the start handle. A `ProgressRing` covers the video while
  it opens. Videos Windows can't play show FFmpeg still frames with Play, Mute and volume disabled.
- **Working**: Store build only: an available Store update banner (if any) sits above the heading with `Install update` disabled. Then `Compressing` (20 px semibold), output file name, percent (32 px semibold),
  `ProgressBar` (indeterminate until the first timestamp), right-aligned `Cancel` / `Cancelling…`.
- **Done**: output file name, size (34 px semibold), `Copy` (Accent, reads `Copied` for 2 s) + `Open video` + `Show in folder`,
  and `Compress another` (Subtle).
- **Long-video confirmation**: `ContentDialog` over the selected state:
  `Compress a {duration} video?` / `Output may look softer.` / `Compress` + `Cancel` (default
  `Cancel`).
- **Error**: InfoBar at the top of the current state; raw stderr in a collapsed `Details`
  Expander (selectable). Closing the InfoBar dismisses it.
- **Update banner** (launch check only, shown in idle, done and Trim, where it sits above the command row and
  the video shrinks instead of the window growing; in the Store build it also appears on Working with
  `Install update` disabled while compression/trim export runs): MSI/GitHub build shows `Version X.Y.Z is
  available`; Store build shows `Update available` (the Store API does not expose a target version). Both
  use `Install update` + `Later`; while downloading `Downloading update… NN%` + progress bar. The Store
  progress banner switches to `Installing update… NN%` from `Deploying` or progress ≥ 0.8 and shows a
  `Cancel` / `Cancelling…` button that calls `operation.Cancel()`; a failed cancel resets `Cancelling...`
  so `Cancel` is enabled again, and Store installs have no fixed timeout during Windows consent dialogs.
  Failures show an InfoBar `Couldn't install the update` with type-specific Store messages (`Charge the
  battery and try again.`, `Use Wi-Fi for this update.`, `Connect to Wi-Fi to install this update.`, or
  `Check your connection, or update from the Microsoft Store.` for other errors) and `Details` (state
  reason, plus `HRESULT 0x…` for other errors); MSI uses `Check your connection, or download the
  installer from GitHub.`. Store compression is disabled while an update install is active.
  Compression and Store install coordinate across windows through `%APPDATA%\BornCompress\activity.lock`
  using std file locks: every encoding window takes a shared lock (`File::try_lock_shared`) and a Store
  install takes an exclusive lock (`File::try_lock`); closing the handle releases the lock, including
  after a crash, so two windows can compress at the same time while an install excludes compression
  (and another install). If the lock file cannot be opened, encoding continues without a lock and the
  Store install is refused with `Couldn't install the update` / `Couldn't access the app data folder.
  Try again.` inside the update banner, keeping the update available for retry. A second
  instance trying to encode while another installs, or trying to install while another encodes, gets
  `BornCompress is busy` / `Try again when the other window finishes.`; for `Install update` it
  appears in the update banner and the pending update is kept so the user can retry; on the Trim
  screen, where there is no separate error area, the same busy InfoBar appears inside the update
  banner. When the over-5-minute confirmation meets a busy lock, the dialog closes so the busy InfoBar
  is visible; the selected video stays and `Compress to ~19MB` retries without choosing it again.
- **After an update**: the app reopens with a closable success InfoBar `Updated to X.Y.Z` (MSI installer, or
  the Store build on any launch when a recorded pre-update version exists and differs from the running
  version, then clears the record once; the notice also appears on Trim above the command row, where the
  video gives up the height like the update banner, so a context-menu launch shows it too. If the recorded
  version matches the running version, no message is shown: the record stays while another window holds
  the exclusive install lock, and stale cleanup takes a shared activity lock so an installer's
  exclusive lock prevents it while encoder shared locks do not), or the error
  InfoBar `Couldn't install the update`. Choosing a video clears either one.

---

### Installer

Every page is the dark hero with the logo (`#05132E` to `#101F42`), one title, at most one short line,
and its buttons at the bottom right. There is no license, folder or feature page. The hero ends where
the text begins, so text never sits on artwork.

---

## 5. Copy Rules (No Botsplaining)

- Labels name controls or actions; no subtitles repeating them.
- No idle status line; no success dialogs; the Done state is the result. The one success InfoBar is `Updated to X.Y.Z`.
- No explanation of internals the user did not ask for (copy vs re-encode, bitrate formulas).
- Errors state what happened + one next step; raw output stays under `Details`.
- Trim copy is data only (`0:39.5`, `10.0 s`).
- Update copy is status + action (`Version 2.0.0 is available` in the GitHub build, `Update available` in
  the Store build, `Install update`, `Later`).

Removed from the earlier builds: the old tagline, `Status: Ready`, prefix `Status:`, `BornCode •`
dialog titles, success/`Copied without re-encoding.` message boxes, the missing-file dialog, raw
stderr modals, and middle-dot punctuation.

See `docs/reference/ui-strings.md` for the full string table.

---

## 6. Motion and Accessibility

- Motion is limited to built-in `ProgressBar` animation and XAML control states.
- Keyboard: `Choose video` takes initial focus; Tab reaches `Change`, `Trim` and the
  primary action; on a trim handle Left/Right move 0.1 s (Shift: 1 s), Home/End jump to the limits; Space plays from anywhere in Trim; `ContentDialog` traps focus and
  closes on Escape.
- Accessible names: `Change` buttons carry distinct automation names (`Change video`,
  `Change save location`, `Trim video`); progress exposes busy state/percent; trim handles are named
  `Trim start, 0:39.5` / `Trim end, 0:49.5`; file names have full-path tooltips.
- Drop is never the only path; `Choose video` is always available.
- Light and dark both use WinUI theme brushes for contrast.

---

## 7. Screenshots

| Shot | File |
| --- | --- |
| Installer: install, progress, done | `docs/demo/installer-welcome.png`, `installer-progress.png`, `installer-done.png` |
| Installer: maintenance, app in use, removed | `docs/demo/installer-maintenance.png`, `installer-in-use.png`, `installer-removed.png` |
| Installer: confirm cancel, cancelled, failed | `docs/demo/installer-cancel-confirm.png`, `installer-cancelled.png`, `installer-failed.png` |
| App: empty, selected, trimmed | `docs/demo/app-empty.png`, `app-selected.png`, `app-trimmed.png` |
| Trim | `docs/demo/app-trim.png` |
| Compressing, done | `docs/demo/app-progress.png`, `app-done.png` |
| Long video, too long, unreadable | `docs/demo/app-long.png`, `app-too-long.png`, `app-error.png` |
| Update available, downloading, updated | `docs/demo/app-update.png`, `app-update-download.png`, `app-updated.png` |
| Light theme | `docs/demo/app-trim-light.png`, `app-trimmed-light.png` |
| Context menu (video) | `docs/demo/context-menu-video.png` |
| Context menu (text file) | `docs/demo/context-menu-non-video.png` |

Design QA (unslop pass): no cards, no icon tiles, no tracked caps, no middle-dot meta, no filler
captions, no status dots. A single accent action per state.
