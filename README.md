![RustLook cycles through an illustration, a PDF and a Markdown checklist in one Explorer folder](docs/images/browse.gif)

<p align="center"><img src="RustLook.png" width="128" height="128" alt="RustLook logo"></p>

<h1 align="center">RustLook</h1>

<p align="center">
  Select a file in Windows Explorer and press <kbd>Space</kbd> to look inside.<br>
  <a href="#installation"><strong>Install RustLook</strong></a> ·
  <a href="#previews">File types</a> ·
  <a href="#shortcuts">Shortcuts</a> ·
  <a href="#build-from-source">Build from source</a>
</p>

You’re looking for the right PDF in a folder full of photos, notes, and documents. Press <kbd>Space</kbd> once, then use the arrow keys to move through the folder. The preview follows your selection. Press <kbd>Enter</kbd> when you find the file, or <kbd>Esc</kbd> to close the window.

RustLook is a native Windows tray app written in Rust. It also works on the desktop and in standard **Open** and **Save** dialogs. When you’re renaming a file, searching, or typing in the address bar, Space still inserts a space.

> The visuals in this guide illustrate the preview controls with sample files. Window details may differ on your PC.

## One document, three views

Read a Markdown file, check its source, or see both side by side. Click the preview, then press <kbd>Ctrl</kbd> + <kbd>3</kbd> for **Split**. RustLook remembers your choice as you browse other Markdown and HTML files.

![Light theme walkthrough showing the same packing list in Reader, Code and Split views](docs/images/views.gif)

## A closer look

Scroll to zoom a photo. Drag to inspect a detail, then press <kbd>Ctrl</kbd> + <kbd>0</kbd> to fit the whole image again. For PDFs, the wheel turns pages and <kbd>Ctrl</kbd> + wheel zooms.

![An enlarged view of a Nilgiris illustration with the floating zoom controls and the reset shortcut](docs/images/zoom.png)

**Keep a reference handy.** Pin the window while you work in another app. Double-click the title bar to maximize or restore it. Right-click the title bar to choose **Theme → System default**, **Light**, or **Dark**.

## Installation

Choose a Windows x64 package. If you already have RustLook running, right-click its tray icon and choose **Exit** before upgrading.

| Package | How to use it |
| --- | --- |
| **Installer** · `RustLook-1.0.0-Setup.exe` | Run setup for your Windows account. Leave **Start with Windows** checked to enable automatic startup. No administrator privileges are required. |
| **Portable** · `RustLook-1.0.0-Portable.zip` | Extract the ZIP and run `rustlook.exe`. Turn off automatic startup before moving the folder. |

Launch RustLook once and look for its tray icon. From there you can toggle **Start with Windows**, open **Diagnostics**, or **Exit**. To remove an installed copy, exit RustLook and uninstall it from Windows Settings.

> [!NOTE]
> The v1.0.0 build is unsigned. If you have the source checkout, follow [Build from source](#build-from-source) to create both packages locally.

## Previews

| File type | What you can do |
| --- | --- |
| **Images** · PNG, JPEG, BMP, TIFF, GIF, ICO, SVG, WebP, HEIC, AVIF, RAW | Zoom, drag to pan, reset to fit, and play animated GIFs. Small images open enlarged. ICO previews prefer the largest available frame. |
| **PDF** | Turn pages with the wheel or page buttons. Hold <kbd>Ctrl</kbd> while scrolling to zoom. |
| **Markdown and HTML** | Read formatted headings, lists, emphasis, tables, and code. Inspect the source alongside the document in Split view. |
| **Text and source code** · TXT, LOG, CSV, JSON, YAML, XML, Rust, Python, JS, TS and more | Scroll through read-only plain text, check the line count, select text, and copy it. |
| **Office and OpenDocument** · DOCX, XLSX, PPTX, ODT, ODS, ODP | View layouts through installed Windows preview handlers or read a limited text preview for supported documents. |
| **Video** · MP4, MKV, MOV, AVI, WebM, WMV | Play, pause, and resume in the preview window. |
| **Audio** · MP3, WAV, FLAC, AAC, M4A, OGG, Opus | Listen to a track and pause or resume playback. |
| **Archives and packages** · ZIP, ZIP64, 7z, RAR, TAR, TGZ, APK, JAR, EPUB, CBZ, CBR | Inspect contents without extracting files to disk. Gzip text files can also show a text excerpt. |
| **Folders** | Scan a sorted list with folders first, file sizes, and the number of entries shown. |
| **Fonts** · TTF, OTF, TTC | Inspect font names and metrics. |
| **Other files** | RustLook tries readable text, a Windows preview handler, or a thumbnail. The fallback shows file details and the first 512 bytes in hexadecimal and ASCII. |

<details>
<summary><strong>Format limits and Windows dependencies</strong></summary>

- Image and media support depends on installed Windows codecs. Some RAW, HEIF, AVIF, WebP, and video formats require additional codecs.
- The HTML reader ignores CSS, scripts, and external resources. Images appear as alt text. Tables use tab-separated rows.
- SVG previews render shapes against white. They omit text and embedded or linked images. The source limit is 2 MiB.
- Text and document source previews read up to 512 KiB. Folder and archive listings show up to 1,000 entries. TAR and TGZ listings have a 32 MiB read limit.
- Office text previews skip embedded media and do not run macros. They cover up to 30 numbered slides or 8 numbered sheets with up to 1,000 rows per sheet. Legacy binary Office files need a compatible preview handler.
- Windows preview handlers may use their own colors. Custom file pickers, virtual locations, and protected processes may not expose a usable file path.

</details>

## Shortcuts

| Control | Action |
| --- | --- |
| <kbd>Space</kbd> | Show or dismiss the preview |
| <kbd>Esc</kbd> | Close the preview |
| <kbd>←</kbd> <kbd>↑</kbd> <kbd>↓</kbd> <kbd>→</kbd> | Follow the selection in the file list |
| <kbd>Enter</kbd> | Open the selected file in Explorer |
| Mouse wheel | Zoom an image or turn PDF pages |
| <kbd>Ctrl</kbd> + wheel | Zoom a PDF |
| <kbd>Ctrl</kbd> + <kbd>+</kbd> / <kbd>−</kbd> | Zoom in or out |
| <kbd>Ctrl</kbd> + <kbd>0</kbd> | Reset to fit |
| Drag a zoomed preview | Pan an image or PDF |
| <kbd>Ctrl</kbd> + <kbd>1</kbd> / <kbd>2</kbd> / <kbd>3</kbd> | Switch to Reader, Code, or Split |
| Click **?** | Show shortcut help |

Click the preview first to use its Ctrl shortcuts. In an Open or Save dialog, pressing Enter from the preview returns focus to the dialog without confirming the action.

## How it works

RustLook uses Rust and native Windows APIs. The interface runs on Win32, with Windows Imaging Component for raster images, Windows PDF for documents, and Media Foundation for playback. It requires neither Electron nor a .NET runtime.

Explorer selection runs on a separate COM thread. Two background workers share one pending request. When you browse quickly, a new selection replaces queued work and stale results cannot overwrite the current preview. RustLook can show a cached thumbnail or Office text while the full preview loads.

A loading indicator appears after 240 ms. Moving to another file restarts that delay.

<details>
<summary><strong>Memory and cache settings</strong></summary>

The default cache holds up to 12 previews with a combined payload budget of 24 MiB. Individual entries larger than 12 MiB are skipped. Closing the preview releases the session cache once outstanding work returns. Active viewers and decoder memory are separate from this budget.

To reduce the cache to 8 MiB, run this in PowerShell and restart RustLook.

```powershell
[Environment]::SetEnvironmentVariable('RUSTLOOK_CACHE_MB', '8', 'User')
```

Use `0` to disable caching of nonempty previews, or a value up to `96`. To restore the default, remove the variable and restart RustLook.

```powershell
[Environment]::SetEnvironmentVariable('RUSTLOOK_CACHE_MB', $null, 'User')
```

</details>

## Build with GitHub Actions

1. Open **Actions → Build RustLook for Windows → Run workflow** on GitHub. The [workflow](.github/workflows/windows.yml) must be on the default branch.
2. Select a branch and click **Run workflow**. The Windows runner runs tests, builds both packages, verifies the portable files, and checks installation, startup registration, and removal.
3. Open the completed run and download **RustLook-1.0.0-Windows-x64** under **Artifacts**. Extract it to get the installer and portable ZIP.

Only a manual run starts this workflow. It does not publish a release or commit binaries to the repository.

## Build from source

On Windows x64, install [stable Rust](https://rustup.rs/) and [Visual Studio Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/) with **Desktop development with C++**. Install [NSIS 3](https://nsis.sourceforge.io/) if you want to build the installer.

Run these commands in PowerShell from the directory containing `Cargo.toml`.

```powershell
$env:ZIP_SAMPLE = (Resolve-Path sample.zip).Path
cargo test --locked
cargo build --release --locked
.\target\release\rustlook.exe
```

<details>
<summary><strong>Package the installer and portable ZIP</strong></summary>

Exit RustLook from the tray before packaging.

```powershell
Copy-Item .\target\release\rustlook.exe . -Force
$nsis = Join-Path ([Environment]::GetFolderPath('ProgramFilesX86')) 'NSIS\makensis.exe'
& $nsis setup.nsi
Compress-Archive -Path rustlook.exe,README.md,RustLook.png,docs -DestinationPath RustLook-1.0.0-Portable.zip -Force
```

The installer uses the same multi-resolution icon as the app and tray. Keep `assets/` beside `Cargo.toml` when building.

</details>

## Troubleshooting

**Space works on the desktop but not in Explorer.** Click a file in the active tab, then press Space. If nothing appears, open **Diagnostics** from the tray immediately afterward. It shows the latest selection status without storing file paths or keystrokes.

**A Word document shows only text.** Check whether Windows Explorer can preview the same document in its Preview pane. Full layouts depend on a compatible Windows preview handler.

**A video or image will not render.** Check that Windows can decode the file and that the necessary media features and codecs are installed.

## Contributing

For a bug report, include your Windows build, RustLook version, file extension, steps to reproduce, and the Diagnostics message. A small sample file with private information removed is helpful for rendering issues.

For a pull request, run the tests and describe what you checked on Windows. For changes to file selection, try the desktop, two Explorer tabs, and a standard Open dialog. Verify that Space still works while typing in search and rename fields.

## Acknowledgments

The Space-to-preview interaction takes inspiration from macOS Quick Look and [QuickLook for Windows](https://github.com/QL-Win/QuickLook).
